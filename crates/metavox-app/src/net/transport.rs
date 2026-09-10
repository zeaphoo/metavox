//! TCP transport — mirrors MC's `net.minecraft.network` connection layer.
//!
//! Server side: each accepted socket is a [`ServerConn`] that walks the MC
//! connection phases (Handshaking → Login → Configuration → Play); the transport
//! handles framing and phase transitions and surfaces serverbound packets as
//! [`NetEvent::Command`].
//!
//! Client side: [`RemoteServer`] connects to a host, runs the mirror-image phase
//! machine on a reader thread, and maintains a [`ClientLevel`] (chunks + entities
//! + player state) that it assembles into a `ClientSnapshot` for rendering.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use metavox_core::block::{BlockId, BlockState};
use metavox_entity::PlayerInventory;
use metavox_render::chunk::{ChunkColumn, ChunkSection};
use metavox_render::snapshot::EntitySnapshot;

use crate::net::codec::{read_frame, write_frame, FrameReader};
use crate::net::protocol::{C2S, ChunkData, Intent, Phase, S2C, SpawnInfo, PROTOCOL_VERSION};

/// MC sends a keep-alive every ~15 s and drops the connection if no reply
/// arrives within ~30 s. We track the same cadence in ticks (20 TPS).
const KEEPALIVE_INTERVAL_TICKS: u64 = 20 * 15;
const KEEPALIVE_TIMEOUT_TICKS: u64 = 20 * 30;

/// A single accepted client connection and its protocol state.
pub struct ServerConn {
    /// Connection id (index-stable within a [`NetServer`] run).
    pub id: usize,
    stream: TcpStream,
    reader: FrameReader,
    /// Current connection phase (MC `ConnectionProtocol`).
    pub phase: Phase,
    /// Player slot assigned at login (MC entity id for this client).
    pub player_id: i32,
    /// Profile name from the Hello packet.
    pub name: String,
    /// Outbound bytes not yet flushed to the socket.
    pending_write: Vec<u8>,
    /// Monotonic keep-alive challenge id (MC `keepAliveChallenge`).
    keepalive_id: i64,
    /// Tick of the last keep-alive we sent.
    last_keepalive_sent: u64,
    /// Tick of the last keep-alive reply (for timeout detection).
    last_keepalive_reply: u64,
    /// Whether a keep-alive is currently awaiting a reply.
    awaiting_keepalive: bool,
    /// Set when the socket has errored / been closed; reaped by the server.
    dead: bool,
}

impl ServerConn {
    /// Queue an [`S2C`] packet for this connection.
    pub fn send(&mut self, packet: &S2C) -> io::Result<()> {
        if self.dead {
            return Ok(());
        }
        write_frame(&mut self.pending_write, packet)?;
        self.flush()
    }

    /// Push queued bytes to the socket, tolerating `WouldBlock`.
    fn flush(&mut self) -> io::Result<()> {
        while !self.pending_write.is_empty() {
            match self.stream.write(&self.pending_write) {
                Ok(0) => {
                    self.dead = true;
                    return Err(io::Error::new(io::ErrorKind::WriteZero, "closed"));
                }
                Ok(n) => self.pending_write.drain(..n),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    self.dead = true;
                    return Err(e);
                }
            };
        }
        Ok(())
    }

    /// Read and buffer any available bytes; returns `false` on EOF/error.
    fn pump_read(&mut self) -> bool {
        let mut buf = [0u8; 8192];
        loop {
            match self.stream.read(&mut buf) {
                Ok(0) => {
                    self.dead = true;
                    return false;
                }
                Ok(n) => self.reader.feed(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return true,
                Err(_) => {
                    self.dead = true;
                    return false;
                }
            }
        }
    }
}

/// Events surfaced to the simulation each poll.
#[derive(Debug)]
pub enum NetEvent {
    /// A connection completed the handshake and entered Play.
    Joined { conn: usize, player_id: i32, name: String },
    /// A Play-phase serverbound packet to translate into a `ServerCommand`.
    Command { conn: usize, packet: C2S },
    /// A connection was closed or timed out.
    Disconnected { conn: usize, player_id: i32 },
}

/// Server-list status data served to `Intent::Status` connections — MC
/// `ServerStatus` (MOTD + player counts + optional base64 favicon). Shared
/// behind a mutex so the simulation can update it after `Open to LAN`.
pub struct StatusInfo {
    pub motd: String,
    pub players: i32,
    pub max_players: i32,
    /// Raw favicon pixels (base64 PNG in MC; the engine has no icon asset).
    pub icon: Option<Vec<u8>>,
}

impl Default for StatusInfo {
    fn default() -> Self {
        StatusInfo {
            motd: "A metavox server".to_string(),
            players: 1,
            max_players: 1,
            icon: None,
        }
    }
}

/// Non-blocking TCP server hosting LAN games — MC `ServerConnectionListener`.
pub struct NetServer {
    listener: TcpListener,
    conns: Vec<Option<ServerConn>>,
    next_conn_id: usize,
    next_player_id: i32,
    tick: u64,
    /// Server-list status (MC `ServerStatus`), read by status connections.
    pub status: Arc<Mutex<StatusInfo>>,
}

impl NetServer {
    /// Bind `0.0.0.0:port` and begin accepting (MC `startTcpServerListener`).
    pub fn bind(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            conns: Vec::new(),
            next_conn_id: 0,
            next_player_id: 1,
            tick: 0,
            status: Arc::new(Mutex::new(StatusInfo::default())),
        })
    }

    /// Local port the listener is bound to (useful when binding port 0).
    pub fn local_port(&self) -> io::Result<u16> {
        self.listener.local_addr().map(|a| a.port())
    }

    /// Number of live connections.
    pub fn connection_count(&self) -> usize {
        self.conns.iter().filter(|c| c.is_some()).count()
    }

    /// Advance one tick: accept, read/transition, keep-alive, and reap.
    pub fn poll(&mut self) -> Vec<NetEvent> {
        self.tick = self.tick.wrapping_add(1);
        let mut events = Vec::new();

        // 1. Accept new connections (phase = Handshaking).
        loop {
            match self.listener.accept() {
                Ok((stream, _addr)) => {
                    let _ = stream.set_nonblocking(true);
                    let id = self.next_conn_id;
                    self.next_conn_id += 1;
                    let conn = ServerConn {
                        id,
                        stream,
                        reader: FrameReader::new(),
                        phase: Phase::Handshaking,
                        player_id: 0,
                        name: String::new(),
                        pending_write: Vec::new(),
                        keepalive_id: 0,
                        last_keepalive_sent: self.tick,
                        last_keepalive_reply: self.tick,
                        awaiting_keepalive: false,
                        dead: false,
                    };
                    self.conns.push(Some(conn));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        // 2. Read + phase transitions for each live connection.
        let status = self.status.lock().unwrap();
        let Self {
            conns,
            next_player_id,
            tick,
            ..
        } = self;
        for slot in 0..conns.len() {
            let alive = {
                let conn = match conns[slot].as_mut() {
                    Some(c) => c,
                    None => continue,
                };
                conn.pump_read();
                Self::drain_packets(next_player_id, conn, *tick, &status, &mut events);
                Self::keepalive(conn, *tick);
                !conn.dead
            };
            if !alive {
                let conn = conns[slot].take().unwrap();
                if conn.phase == Phase::Play {
                    events.push(NetEvent::Disconnected {
                        conn: conn.id,
                        player_id: conn.player_id,
                    });
                }
            }
        }

        events
    }

    /// Decode all buffered frames for a connection, driving the phase machine.
    fn drain_packets(
        next_player_id: &mut i32,
        conn: &mut ServerConn,
        tick: u64,
        status: &StatusInfo,
        events: &mut Vec<NetEvent>,
    ) {
        loop {
            let packet: Option<C2S> = match conn.reader.try_next() {
                Ok(p) => p,
                Err(_) => {
                    conn.dead = true;
                    return;
                }
            };
            let packet = match packet {
                Some(p) => p,
                None => break,
            };
            Self::handle_packet(next_player_id, conn, tick, status, packet, events);
            if conn.dead {
                return;
            }
        }
    }

    /// Apply one serverbound packet to the connection's phase state.
    fn handle_packet(
        next_player_id: &mut i32,
        conn: &mut ServerConn,
        tick: u64,
        status: &StatusInfo,
        packet: C2S,
        events: &mut Vec<NetEvent>,
    ) {
        match conn.phase {
            Phase::Handshaking => {
                if let C2S::Intention { intent, .. } = packet {
                    if intent == Intent::Login {
                        conn.phase = Phase::Login;
                    } else {
                        // MC `ServerConnectionListener`: STATUS intent enters
                        // the status protocol (ServerStatusPacketListenerImpl).
                        conn.phase = Phase::Status;
                    }
                }
            }
            Phase::Status => match packet {
                // MC `ServerStatusPacketListenerImpl.handleStatusRequest` —
                // reply with the server-list payload (a second request would
                // disconnect; the LAN client never sends one).
                C2S::StatusRequest => {
                    let _ = conn.send(&S2C::StatusResponse {
                        motd: status.motd.clone(),
                        players: status.players,
                        max_players: status.max_players,
                        icon: status.icon.clone(),
                    });
                }
                // MC `handlePingRequest` — echo the ping, then close.
                C2S::PingRequest { time } => {
                    let _ = conn.send(&S2C::Pong { time });
                    conn.dead = true;
                }
                _ => {}
            },
            Phase::Login => {
                if let C2S::Hello { name, profile_id } = packet {
                    conn.name = name.clone();
                    conn.player_id = *next_player_id;
                    *next_player_id += 1;
                    // MC: reply LoginFinished, then await LoginAcknowledged.
                    let _ = conn.send(&S2C::LoginFinished { profile_id, name });
                } else if packet == C2S::LoginAcknowledged {
                    conn.phase = Phase::Configuration;
                    // MC: send finish-configuration; client echoes it to enter Play.
                    let _ = conn.send(&S2C::FinishConfiguration);
                }
            }
            Phase::Configuration => {
                if packet == C2S::FinishConfiguration {
                    conn.phase = Phase::Play;
                    conn.last_keepalive_reply = tick;
                    conn.last_keepalive_sent = tick;
                    events.push(NetEvent::Joined {
                        conn: conn.id,
                        player_id: conn.player_id,
                        name: conn.name.clone(),
                    });
                }
            }
            Phase::Play => match packet {
                C2S::KeepAlive { id } => {
                    if id == conn.keepalive_id {
                        conn.awaiting_keepalive = false;
                        conn.last_keepalive_reply = tick;
                    }
                }
                other => events.push(NetEvent::Command {
                    conn: conn.id,
                    packet: other,
                }),
            },
        }
    }

    /// Periodic keep-alive send + timeout disconnect (MC `tickKeepAlive`).
    fn keepalive(conn: &mut ServerConn, tick: u64) {
        if conn.phase != Phase::Play || conn.dead {
            return;
        }
        if conn.awaiting_keepalive
            && tick.wrapping_sub(conn.last_keepalive_sent) >= KEEPALIVE_TIMEOUT_TICKS
        {
            conn.dead = true;
            return;
        }
        if !conn.awaiting_keepalive
            && tick.wrapping_sub(conn.last_keepalive_reply) >= KEEPALIVE_INTERVAL_TICKS
        {
            conn.keepalive_id = conn.keepalive_id.wrapping_add(1);
            conn.awaiting_keepalive = true;
            conn.last_keepalive_sent = tick;
            let _ = conn.send(&S2C::KeepAlive { id: conn.keepalive_id });
        }
    }

    /// Send a packet to one Play-phase connection.
    pub fn send_to(&mut self, conn_id: usize, packet: &S2C) {
        if let Some(Some(conn)) = self.conns.get_mut(conn_id) {
            if conn.phase == Phase::Play {
                let _ = conn.send(packet);
            }
        }
    }

    /// Broadcast a packet to every Play-phase connection.
    pub fn broadcast(&mut self, packet: &S2C) {
        for slot in self.conns.iter_mut().flatten() {
            if slot.phase == Phase::Play {
                let _ = slot.send(packet);
            }
        }
    }

    /// Disconnect and reap a specific connection.
    pub fn disconnect(&mut self, conn_id: usize) {
        if conn_id < self.conns.len() {
            self.conns[conn_id] = None;
        }
    }

    /// Flush any buffered writes on all connections.
    pub fn flush_all(&mut self) {
        for conn in self.conns.iter_mut().flatten() {
            let _ = conn.flush();
        }
    }
}

// ── Client side ─────────────────────────────────────────────────────────────

/// MC `ServerPinger`-equivalent: query a server's status over the metavox
/// protocol. Connects to `addr` (`host` or `host:port`, default port 25565),
/// performs the Status handshake (`Intention{Status}` + `StatusRequest`) and
/// waits up to 2s for the `StatusResponse`. Returns (MOTD, players, max
/// players) or `None` on any failure (unreachable / timeout / bad reply).
pub fn ping_server(addr: &str) -> Option<(String, i32, i32)> {
    let (host, port) = split_host_port(addr);
    let stream = TcpStream::connect_timeout(
        &std::net::SocketAddr::new(host.parse().ok()?, port),
        Duration::from_secs(2),
    )
    .ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut stream = stream;

    // MC `ServerPinger.pingServer`: status handshake + status request.
    write_frame(
        &mut stream,
        &C2S::Intention {
            protocol_version: PROTOCOL_VERSION,
            host: host.clone(),
            port,
            intent: Intent::Status,
        },
    )
    .ok()?;
    write_frame(&mut stream, &C2S::StatusRequest).ok()?;
    match read_frame::<_, S2C>(&mut stream).ok()?? {
        S2C::StatusResponse { motd, players, max_players, .. } => {
            Some((motd, players, max_players))
        }
        _ => None,
    }
}

/// Split `host:port` (MC `ServerAddress.parseString`): default port 25565.
fn split_host_port(addr: &str) -> (String, u16) {
    if let Some((host, port)) = addr.rsplit_once(':') {
        if let Ok(port) = port.parse::<u16>() {
            return (host.to_string(), port);
        }
    }
    (addr.to_string(), 25565)
}

/// Remote world state assembled from server packets — MC `ClientLevel` (subset).
pub struct ClientLevel {
    pub spawn: Option<SpawnInfo>,
    pub player_id: i32,
    /// Received chunks keyed by (cx, cz) (MC `ClientChunkCache`).
    pub chunks: HashMap<(i32, i32), ChunkData>,
    /// Per-chunk generation counter, bumped on every full `LevelChunk` packet.
    /// The renderer compares against its last-applied generation to detect new
    /// or replaced columns (MC `ClientChunkCache.replaceWithPacketData`).
    chunk_gen: HashMap<(i32, i32), u64>,
    /// Chunks needing a full mesh (re)build this drain cycle.
    dirty: Vec<(i32, i32)>,
    /// Incremental block edits `(world_pos, block_id)` since the last drain
    /// (MC `ClientboundBlockUpdatePacket` → `setServerVerifiedBlockState`).
    block_edits: Vec<([i32; 3], u16)>,
    /// Chunk columns the server told us to unload (MC `ForgetLevelChunk`).
    forgotten: Vec<(i32, i32)>,
    /// Entities keyed by packed entity id.
    pub entities: HashMap<u64, EntitySnapshot>,
    pub player_pos: [f64; 3],
    pub player_prev_pos: [f64; 3],
    pub player_yaw: f32,
    pub health: f32,
    pub max_health: f32,
    pub food: i32,
    pub saturation: f32,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub inventory: PlayerInventory,
    pub day_time: f64,
    pub game_time: u64,
    pub feedback: Vec<String>,
    /// Maps merged by id from `S2C::MapData` (MC `ClientPacketListener`
    /// hands `ClientboundMapItemDataPacket` to `MapTextureManager`).
    pub maps: HashMap<i32, crate::server::maps::ClientMapData>,
    /// Lecterns merged by position from `S2C::LecternState` (MC
    /// `ClientboundContainerSetDataPacket` for the LecternMenu).
    pub lecterns: HashMap<[i32; 3], crate::server::ClientLecternState>,
    /// Lectern screen the server opened (`S2C::OpenLectern` → MC
    /// `Player.openMenu`); surfaced once via `read_snapshot`.
    pub pending_lectern_screen: Option<crate::server::LecternScreenData>,
    /// Sign the server opened for editing (MC `SignEditScreen`). NOTE: the
    /// wire protocol has no `S2C::OpenSignEdit` packet yet (protocol.rs is
    /// untouched), so remote LAN clients see `None` — the local integrated
    /// server fills it from `SimState.pending_sign_edit`.
    pub pending_sign_edit: Option<([i32; 3], [String; 4])>,
    /// All sign texts (MC `SignBlockEntity` data) — block position → 4
    /// lines, rendered by the client's `SignRenderer` text pass. NOTE: the
    /// wire protocol has no sign-sync packet yet (protocol.rs is untouched),
    /// so remote LAN clients see an empty map — the local integrated server
    /// fills it from `SimState.sign_texts`.
    pub sign_texts: HashMap<[i32; 3], [String; 4]>,
    /// Piston block moves (MC `LevelRenderer` piston animation): (from,
    /// to, start tick). NOTE: no wire packet yet (protocol.rs is untouched),
    /// so remote LAN clients see an empty list — the local integrated server
    /// fills it from `SimState.piston_animations`.
    pub piston_animations: Vec<([i32; 3], [i32; 3], u64)>,
    /// Door/trapdoor swings (MC `DoorBlock.setOpen` animation): (pos, start
    /// tick, dir). NOTE: no wire packet yet, so remote LAN clients see an
    /// empty list — the local integrated server fills it from
    /// `SimState.door_swings`.
    pub door_swings: Vec<([i32; 3], u64, u8)>,
    /// Block-container inventories (hopper/dispenser/dropper) keyed by block
    /// position. NOTE: the wire protocol has no packet for these yet
    /// (protocol.rs is untouched), so remote LAN clients see an empty map —
    /// the local integrated server fills it from `SimState.block_inventories`.
    pub container_inventories: HashMap<[i32; 3], Vec<metavox_core::item::ItemStack>>,
    /// Merchant offers mirrored by the server (`ServerCommand::SetMerchantOffers`).
    /// Remote clients see an empty list until a packet is added.
    pub merchant_offers: Vec<(String, i32, String, i32, i32, i32)>,
    /// Horse inventory opened by the server (MC `HorseInventoryMenu`). Remote
    /// clients see None until a packet is added.
    pub horse_inventory: Option<(Vec<metavox_core::item::ItemStack>, bool)>,
    /// Active title (MC `ClientboundSetTitleTextPacket` + subtitle +
    /// animation times): (main, sub, fade_in, stay, fade_out). Empty main/sub
    /// = no title. `clear` resets to empty.
    pub title: (String, String, i32, i32, i32),
    /// Title display ticks remaining/total, tracked from wall-clock time at
    /// 20 TPS so `read_snapshot` can feed the HUD fade (MC title timings).
    pub title_ticks_left: i32,
    pub title_ticks_total: i32,
    /// Instant the current title arrived (drives the tick countdown).
    title_shown_at: Option<Instant>,
    /// Scoreboard sidebar (MC `Gui.renderScoreboardSidebar`): objective
    /// display name + top-15 rows, recomputed from the stored objectives/
    /// scores/teams when any scoreboard packet arrives.
    pub sidebar: Option<(String, Vec<(String, String, Option<String>)>)>,
    /// Scoreboard state mirrored from `S2C::Objective`: name → (display,
    /// number format override).
    objectives: std::collections::HashMap<String, (String, Option<String>)>,
    /// `S2C::SetScore`: (objective, holder) → value.
    scores: std::collections::HashMap<(String, String), i32>,
    /// `S2C::PlayerTeam`: name → (display, color, prefix, suffix, members).
    teams: std::collections::HashMap<String, (String, Option<String>, String, String, Vec<String>)>,
    /// `S2C::DisplayObjective`: slot → objective name (absent = cleared).
    display_slots: std::collections::HashMap<u8, String>,
    /// `S2C::Explode` events since the last drain (MC `ClientExplosionTracker`).
    pub explosions: Vec<crate::server::ExplosionEvent>,
    /// Block positions destroyed by explosions needing a client remesh.
    pub remesh_requests: Vec<[i32; 3]>,
    /// `S2C::LevelParticles` events since the last drain.
    pub particle_events: Vec<crate::server::ParticleEvent>,
    /// `S2C::Sound` events since the last drain: (sound id, pos, volume, pitch).
    pub sound_events: Vec<(String, [f64; 3], f32, f32)>,
    /// `S2C::UpdateAdvancements` grants (advancement id, criterion).
    pub advancement_grants: Vec<(String, String)>,
    /// `S2C::RecipeBookAdd` unlocks.
    pub recipe_unlocks: Vec<String>,
    /// World border (MC `ClientboundInitializeBorderPacket` etc.):
    /// (center_x, center_z, size, lerp_target, lerp_time, warning_blocks,
    /// warning_time). Default = full map.
    pub border: (f64, f64, f64, f64, i64, i32, i32),
    /// `S2C::PlayerInfo` rows: (name, ping, team).
    pub player_info: Vec<(String, i32, Option<String>)>,
    /// `S2C::Disconnect` reason (play-phase kick).
    pub disconnect_reason: Option<String>,
    /// `S2C::StatusResponse` payload for a future server-list UI.
    pub status: Option<(String, i32, i32, Option<Vec<u8>>)>,
    /// `S2C::Pong` echo of the ping time for a future server-list UI.
    pub pong_time: Option<i64>,
    /// Wall-clock of the last position update (drives interpolation alpha).
    pub last_update: Instant,
}

impl Default for ClientLevel {
    fn default() -> Self {
        Self {
            spawn: None,
            player_id: 0,
            chunks: HashMap::new(),
            chunk_gen: HashMap::new(),
            dirty: Vec::new(),
            block_edits: Vec::new(),
            forgotten: Vec::new(),
            entities: HashMap::new(),
            player_pos: [0.0; 3],
            player_prev_pos: [0.0; 3],
            player_yaw: 0.0,
            health: 20.0,
            max_health: 20.0,
            food: 20,
            saturation: 5.0,
            xp_level: 0,
            xp_progress: 0.0,
            inventory: PlayerInventory::new(),
            day_time: 6000.0,
            game_time: 0,
            feedback: Vec::new(),
            maps: HashMap::new(),
            lecterns: HashMap::new(),
            pending_lectern_screen: None,
            pending_sign_edit: None,
            sign_texts: HashMap::new(),
            piston_animations: Vec::new(),
            door_swings: Vec::new(),
            container_inventories: HashMap::new(),
            merchant_offers: Vec::new(),
            horse_inventory: None,
            title: (String::new(), String::new(), 10, 70, 20),
            title_ticks_left: 0,
            title_ticks_total: 0,
            title_shown_at: None,
            sidebar: None,
            objectives: std::collections::HashMap::new(),
            scores: std::collections::HashMap::new(),
            teams: std::collections::HashMap::new(),
            display_slots: std::collections::HashMap::new(),
            explosions: Vec::new(),
            remesh_requests: Vec::new(),
            particle_events: Vec::new(),
            sound_events: Vec::new(),
            advancement_grants: Vec::new(),
            recipe_unlocks: Vec::new(),
            border: (
                0.0,
                0.0,
                metavox_core::world_border::MAX_SIZE,
                metavox_core::world_border::MAX_SIZE,
                0,
                5,
                15,
            ),
            player_info: Vec::new(),
            disconnect_reason: None,
            status: None,
            pong_time: None,
            last_update: Instant::now(),
        }
    }
}

/// A connection to a remote LAN server — MC `ClientPacketListener` + its
/// `ClientLevel`. Implements [`crate::server::ServerBackend`] so `game.rs` can
/// drive it identically to the local [`crate::server::IntegratedServer`].
pub struct RemoteServer {
    out_tx: Option<mpsc::Sender<C2S>>,
    level: Arc<Mutex<ClientLevel>>,
    connected: Arc<AtomicBool>,
}

impl RemoteServer {
    /// Connect to `addr` ("host:port") and run the login handshake
    /// (MC `Connection.initiateServerboundPlayConnection`).
    pub fn connect(addr: &str, name: &str) -> io::Result<Self> {
        let stream = TcpStream::connect(addr)?;
        stream.set_nodelay(true)?;
        let (mut reader, writer) = stream.try_clone().map(|w| (stream, w))?;

        let connected = Arc::new(AtomicBool::new(true));
        let level = Arc::new(Mutex::new(ClientLevel::default()));

        // Writer thread: drain queued serverbound packets to the socket.
        let (out_tx, out_rx) = mpsc::channel::<C2S>();
        let w_connected = connected.clone();
        std::thread::spawn(move || {
            let mut w = writer;
            while let Ok(pkt) = out_rx.recv() {
                if write_frame(&mut w, &pkt).is_err() {
                    break;
                }
            }
            w_connected.store(false, Ordering::SeqCst);
        });

        // Kick off the handshake: Intention(Login) → Hello.
        let _ = out_tx.send(C2S::Intention {
            protocol_version: PROTOCOL_VERSION,
            host: addr.to_string(),
            port: 0,
            intent: Intent::Login,
        });
        let _ = out_tx.send(C2S::Hello {
            name: name.to_string(),
            profile_id: 0,
        });

        // Reader thread: phase machine + ClientLevel updates.
        let r_connected = connected.clone();
        let r_level = level.clone();
        let r_tx = out_tx.clone();
        std::thread::spawn(move || {
            let mut phase = Phase::Login;
            loop {
                let packet: Option<S2C> = match read_frame(&mut reader) {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let Some(packet) = packet else { break };
                match packet {
                    S2C::LoginFinished { .. } => {
                        // MC: enter Configuration, acknowledge login.
                        phase = Phase::Configuration;
                        let _ = r_tx.send(C2S::LoginAcknowledged);
                    }
                    S2C::FinishConfiguration => {
                        if phase == Phase::Configuration {
                            // MC: echo finish → enter Play.
                            let _ = r_tx.send(C2S::FinishConfiguration);
                            phase = Phase::Play;
                        }
                    }
                    S2C::KeepAlive { id } => {
                        let _ = r_tx.send(C2S::KeepAlive { id });
                    }
                    other => {
                        let mut lvl = r_level.lock().unwrap();
                        apply_s2c(&mut lvl, other, &r_tx);
                    }
                }
            }
            r_connected.store(false, Ordering::SeqCst);
        });

        Ok(Self { out_tx: Some(out_tx), level, connected })
    }

    /// Seed from the login `SpawnInfo`, if the handshake has completed. The
    /// renderer uses it to build its mesh pool with correct biome tinting.
    pub fn spawn_seed(&self) -> Option<u64> {
        self.level.lock().unwrap().spawn.as_ref().map(|s| s.seed)
    }

    /// Last `S2C::StatusResponse` payload (motd, players, max players, icon).
    pub fn status(&self) -> Option<(String, i32, i32, Option<Vec<u8>>)> {
        self.level.lock().unwrap().status.clone()
    }

    /// Last `S2C::Pong` echo of the client's ping time.
    pub fn pong_time(&self) -> Option<i64> {
        self.level.lock().unwrap().pong_time
    }

    /// Play-phase disconnect reason (`S2C::Disconnect`), if received.
    pub fn disconnect_reason(&self) -> Option<String> {
        self.level.lock().unwrap().disconnect_reason.clone()
    }

    /// Drain pending world updates for the renderer (MC `ClientChunkCache`
    /// apply step): full column (re)builds with their generation, incremental
    /// block edits, and columns to unload.
    pub fn take_chunk_updates(
        &self,
    ) -> (Vec<((i32, i32), ChunkColumn, u64)>, Vec<([i32; 3], u16)>, Vec<(i32, i32)>) {
        let mut lvl = self.level.lock().unwrap();
        let mut columns = Vec::new();
        for key in std::mem::take(&mut lvl.dirty) {
            if let (Some(data), Some(&gen)) = (lvl.chunks.get(&key), lvl.chunk_gen.get(&key)) {
                columns.push((key, chunk_data_to_column(data), gen));
            }
        }
        // Drop edits whose chunk is being fully rebuilt anyway.
        let rebuilt: std::collections::HashSet<(i32, i32)> = columns.iter().map(|c| c.0).collect();
        let edits: Vec<([i32; 3], u16)> = std::mem::take(&mut lvl.block_edits)
            .into_iter()
            .filter(|(pos, _)| {
                !rebuilt.contains(&(pos[0].div_euclid(16), pos[2].div_euclid(16)))
            })
            .collect();
        let forgotten = std::mem::take(&mut lvl.forgotten);
        (columns, edits, forgotten)
    }
}

/// Apply one Play-phase clientbound packet to the [`ClientLevel`].
fn apply_s2c(lvl: &mut ClientLevel, packet: S2C, tx: &mpsc::Sender<C2S>) {
    match packet {
        S2C::Login { player_id, spawn } => {
            lvl.player_id = player_id;
            lvl.spawn = Some(spawn);
        }
        S2C::PlayerPosition { pos, yaw, .. } => {
            lvl.player_prev_pos = lvl.player_pos;
            lvl.player_pos = pos;
            lvl.player_yaw = yaw;
            lvl.last_update = Instant::now();
            // MC requires the client to ack the teleport.
            let _ = tx.send(C2S::AcceptTeleportation { id: 0 });
        }
        S2C::LevelChunk { data } => {
            let key = (data.x, data.z);
            lvl.chunks.insert(key, data);
            let gen = lvl.chunk_gen.entry(key).or_insert(0);
            *gen += 1;
            lvl.dirty.push(key);
        }
        S2C::ForgetChunk { x, z } => {
            lvl.chunks.remove(&(x, z));
            lvl.chunk_gen.remove(&(x, z));
            lvl.forgotten.push((x, z));
        }
        S2C::BlockUpdate { pos, block_id } => {
            let cx = pos[0].div_euclid(16);
            let cz = pos[2].div_euclid(16);
            if let Some(chunk) = lvl.chunks.get_mut(&(cx, cz)) {
                if apply_block_edit(chunk, pos, block_id) {
                    lvl.block_edits.push((pos, block_id));
                }
            }
        }
        S2C::AddEntity { snap } => {
            lvl.entities.insert(snap.id, snap);
        }
        S2C::EntitySnapshot { snap } => {
            lvl.entities.insert(snap.id, snap);
        }
        S2C::MoveEntity { id, pos, prev_pos, body_rot, .. } => {
            if let Some(e) = lvl.entities.get_mut(&id) {
                e.prev_pos = prev_pos;
                e.pos = pos;
                e.body_rot = body_rot;
            }
            lvl.last_update = Instant::now();
        }
        S2C::RemoveEntity { id } => {
            lvl.entities.remove(&id);
        }
        S2C::SetHealth { health, food, saturation } => {
            lvl.health = health;
            lvl.food = food;
            lvl.saturation = saturation;
        }
        S2C::SetExperience { level, progress } => {
            lvl.xp_level = level;
            lvl.xp_progress = progress;
        }
        S2C::SetInventory { inv } => {
            lvl.inventory = inv;
        }
        S2C::SetTime { day_time, game_time } => {
            lvl.day_time = day_time;
            lvl.game_time = game_time;
        }
        S2C::MapData { maps } => {
            // Merge by id; out-of-order/stale packets carry a lower version.
            for m in maps {
                let replace = match lvl.maps.get(&m.id) {
                    Some(old) => old.version <= m.version,
                    None => true,
                };
                if replace {
                    lvl.maps.insert(m.id, m);
                }
            }
        }
        S2C::LecternState { lecterns } => {
            // Merge by position; out-of-order/stale packets carry a lower
            // version (MC LecternMenu container-data sync).
            for l in lecterns {
                let replace = match lvl.lecterns.get(&l.pos) {
                    Some(old) => old.version <= l.version,
                    None => true,
                };
                if replace {
                    lvl.lecterns.insert(l.pos, l);
                }
            }
        }
        S2C::OpenLectern { pos, book, page } => {
            lvl.pending_lectern_screen = Some(crate::server::LecternScreenData {
                pos,
                book,
                page,
            });
        }
        S2C::SystemMessage { text } => {
            lvl.feedback.push(text);
        }
        S2C::SetTitle { main, sub, fade_in, stay, fade_out, clear } => {
            // MC title packets: full state per message. `clear` resets.
            if clear {
                lvl.title = (String::new(), String::new(), fade_in, stay, fade_out);
                lvl.title_ticks_left = 0;
                lvl.title_ticks_total = 0;
                lvl.title_shown_at = None;
            } else {
                lvl.title = (main, sub, fade_in, stay, fade_out);
                lvl.title_ticks_left = stay;
                lvl.title_ticks_total = stay;
                lvl.title_shown_at = Some(Instant::now());
            }
        }
        S2C::Objective { name, display, action } => {
            // MC `ClientboundSetObjectivePacket` — 0 add, 1 remove, 2 update.
            match action {
                0 | 2 => {
                    lvl.objectives.insert(name, (display, None));
                }
                _ => {
                    lvl.objectives.remove(&name);
                    lvl.scores.retain(|(obj, _), _| *obj != name);
                    lvl.display_slots.retain(|_, n| *n != name);
                }
            }
            rebuild_sidebar(lvl);
        }
        S2C::SetScore { objective, holder, value, remove } => {
            // MC `ClientboundSetScorePacket` (remove = ResetScore semantics).
            if remove {
                lvl.scores.remove(&(objective, holder));
            } else {
                lvl.scores.insert((objective, holder), value);
            }
            rebuild_sidebar(lvl);
        }
        S2C::DisplayObjective { slot, name } => {
            // MC `ClientboundSetDisplayObjectivePacket` — None clears.
            match name {
                Some(n) => {
                    lvl.display_slots.insert(slot, n);
                }
                None => {
                    lvl.display_slots.remove(&slot);
                }
            }
            rebuild_sidebar(lvl);
        }
        S2C::PlayerTeam { name, action, display, color, prefix, suffix, members } => {
            // MC `ClientboundSetPlayerTeamPacket` — 0 create, 1 remove,
            // 2 update, 3 add members, 4 remove members.
            match action {
                0 => {
                    lvl.teams.insert(name, (display, color, prefix, suffix, members));
                }
                1 => {
                    lvl.teams.remove(&name);
                }
                2 => {
                    if let Some(team) = lvl.teams.get_mut(&name) {
                        *team = (display, color, prefix, suffix, team.4.clone());
                    }
                }
                3 => {
                    if let Some(team) = lvl.teams.get_mut(&name) {
                        for m in members {
                            if !team.4.contains(&m) {
                                team.4.push(m);
                            }
                        }
                    }
                }
                _ => {
                    if let Some(team) = lvl.teams.get_mut(&name) {
                        team.4.retain(|m| !members.contains(m));
                    }
                }
            }
            rebuild_sidebar(lvl);
        }
        S2C::Explode { center, radius, blocks } => {
            // MC `ClientboundExplodePacket` → `ClientExplosionTracker`: the
            // destroyed positions are remeshed; the event drives the flash
            // and debris particles (reuse the engine's ExplosionEvent).
            lvl.remesh_requests.extend(blocks.iter().copied());
            lvl.explosions.push(crate::server::ExplosionEvent {
                center,
                radius,
                block_count: blocks.len() as i32,
                // MC `ServerExplosion.isSmall`: `radius < 2.0F || !interactsWithBlocks()`.
                small: radius < 2.0 || blocks.is_empty(),
            });
        }
        S2C::LevelParticles { id, pos, delta, speed, count, block_state } => {
            // MC `ClientboundLevelParticlesPacket` → ParticleEngine.
            lvl.particle_events.push(crate::server::ParticleEvent {
                id,
                pos,
                delta,
                speed,
                count,
                block_state,
            });
        }
        S2C::Sound { id, pos, volume, pitch } => {
            lvl.sound_events.push((id, pos, volume, pitch));
        }
        S2C::StopSound { .. } => {
            // MC `ClientboundStopSoundPacket` — the engine's event queue has
            // no per-sound cancel; nothing to stop.
        }
        S2C::ContainerContent { container_id, state_id: _, slots } => {
            // MC `ClientboundContainerSetContentPacket`. The wire carries a
            // container id (MC menu id); the engine's container UI is keyed
            // by block position, so merge under a synthetic position derived
            // from the id (outside the world border, so it can't collide with
            // real containers). Clicks round-trip the same id back to the
            // server via `C2S::ContainerClick`.
            let pos = [container_id as i32, -29_999_984, -29_999_984];
            lvl.container_inventories.insert(pos, slots);
        }
        S2C::ContainerSetSlot { container_id, state_id: _, slot, item } => {
            let pos = [container_id as i32, -29_999_984, -29_999_984];
            if let Some(slots) = lvl.container_inventories.get_mut(&pos) {
                let idx = slot.max(0) as usize;
                if idx < slots.len() {
                    slots[idx] = item;
                }
            }
        }
        S2C::UpdateAdvancements { reset, grants } => {
            // MC `ClientboundUpdateAdvancementsPacket` — criteria grants.
            if reset {
                lvl.advancement_grants.clear();
            }
            lvl.advancement_grants.extend(grants);
        }
        S2C::RecipeBookAdd { ids } => {
            lvl.recipe_unlocks.extend(ids);
        }
        S2C::RecipeBookRemove { ids } => {
            lvl.recipe_unlocks.retain(|id| !ids.contains(id));
        }
        S2C::PlayerInfo { name, ping, team } => {
            // MC `ClientboundPlayerInfoUpdatePacket` — add/update the row.
            if let Some(row) = lvl.player_info.iter_mut().find(|(n, _, _)| *n == name) {
                *row = (name, ping, team);
            } else {
                lvl.player_info.push((name, ping, team));
            }
        }
        S2C::PlayerInfoRemove { name } => {
            lvl.player_info.retain(|(n, _, _)| *n != name);
        }
        S2C::Border { center, size, lerp_target, lerp_time, warning_blocks, warning_time } => {
            lvl.border = (
                center[0],
                center[1],
                size,
                lerp_target,
                lerp_time,
                warning_blocks,
                warning_time,
            );
        }
        S2C::Chat { sender, message } => {
            // MC `ClientboundPlayerChatPacket` — plain text rendering.
            lvl.feedback.push(format!("{}: {}", sender, message));
        }
        S2C::Disconnect { reason } => {
            // MC `ClientboundDisconnectPacket` (play phase) — the server
            // closes the socket right after, which flips `connected()`.
            lvl.disconnect_reason = Some(reason);
        }
        S2C::StatusResponse { motd, players, max_players, icon } => {
            lvl.status = Some((motd, players, max_players, icon));
        }
        S2C::Pong { time } => {
            lvl.pong_time = Some(time);
        }
        // Handshake/configuration packets are handled in the reader loop.
        _ => {}
    }
}

/// Recompute the scoreboard sidebar from the mirrored objective/score/team
/// state — a port of the server's `snap.sidebar` computation (MC
/// `Gui.renderScoreboardSidebar`): the player's team-color slot wins over the
/// plain sidebar slot, rows sort value desc / owner asc, truncate 15, prefix
/// + suffix formatting with the team color carried separately.
fn rebuild_sidebar(lvl: &mut ClientLevel) {
    let team_color = lvl
        .teams
        .values()
        .find(|t| t.4.iter().any(|m| m == "Player"))
        .and_then(|t| t.1.clone());
    let slot = team_color
        .as_deref()
        .and_then(metavox_core::scoreboard::DisplaySlot::team_color_to_slot)
        .unwrap_or(metavox_core::scoreboard::DisplaySlot::Sidebar);
    let obj_name = lvl.display_slots.get(&(slot.id() as u8)).cloned();
    lvl.sidebar = obj_name.and_then(|name| {
        let (display, number_format) = lvl.objectives.get(&name).cloned()?;
        let mut entries: Vec<(String, i32, String, String, Option<String>)> = lvl
            .scores
            .iter()
            .filter(|((obj, owner), _)| *obj == name && !owner.starts_with('#'))
            .map(|((_, owner), value)| {
                let display_name = owner.clone();
                let (formatted, color) = lvl
                    .teams
                    .values()
                    .find(|t| t.4.contains(owner))
                    .map(|t| {
                        (
                            format!("{}{}{}", t.2, display_name, t.3),
                            t.1.clone(),
                        )
                    })
                    .unwrap_or_else(|| (display_name.clone(), None));
                let value_text = match number_format.as_deref() {
                    None | Some("styled") => format!("{}", value),
                    Some("blank") => String::new(),
                    Some(f) => f
                        .strip_prefix("fixed:")
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{}", value)),
                };
                (owner.clone(), *value, formatted, value_text, color)
            })
            .collect();
        entries.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        entries.truncate(15);
        Some((
            display,
            entries
                .into_iter()
                .map(|(_, _, name, value, color)| (name, value, color))
                .collect(),
        ))
    });
}

/// Apply a single block edit to a stored [`ChunkData`]'s flat array. Returns
/// `false` if the position falls outside the column's vertical range.
fn apply_block_edit(chunk: &mut ChunkData, pos: [i32; 3], block_id: u16) -> bool {
    let lx = pos[0].rem_euclid(16) as usize;
    let lz = pos[2].rem_euclid(16) as usize;
    let ly = (pos[1] - chunk.base_y) as usize;
    let idx = (ly * 16 + lz) * 16 + lx;
    if idx < chunk.blocks.len() {
        chunk.blocks[idx] = block_id;
        true
    } else {
        false
    }
}

/// Rebuild a renderable [`ChunkColumn`] from the wire [`ChunkData`], inverting
/// the server's `serialize_column` flattening. Each 16-block vertical slice
/// becomes one [`ChunkSection`] (MC client building `LevelChunk` sections from
/// the chunk packet buffer).
pub fn chunk_data_to_column(data: &ChunkData) -> ChunkColumn {
    let nsec = (data.height as usize).div_ceil(16);
    let mut sections = Vec::with_capacity(nsec);
    for si in 0..nsec {
        let origin = [data.x * 16, data.base_y + si as i32 * 16, data.z * 16];
        let mut sec = ChunkSection::filled(BlockState::AIR, origin);
        for ly in 0..16usize {
            let y = si * 16 + ly;
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let idx = (y * 16 + lz) * 16 + lx;
                    let id = data.blocks.get(idx).copied().unwrap_or(0);
                    if id != 0 {
                        sec.blocks[lx + lz * 16 + ly * 256] =
                            BlockState::new(BlockId(id), 0);
                    }
                }
            }
        }
        sections.push(sec);
    }
    ChunkColumn::new(sections, data.x, data.z)
}

impl crate::server::ServerBackend for RemoteServer {
    fn send(&self, cmd: crate::server::ServerCommand) {
        use crate::server::ServerCommand;
        let packet = match cmd {
            ServerCommand::SetInput { forward, back, left, right, jump, sneak, sprint, yaw, pitch, use_held } => {
                C2S::SetInput { forward, back, left, right, jump, sneak, sprint, yaw, pitch, use_held }
            }
            ServerCommand::BreakBlock(pos) => C2S::PlayerAction { pos },
            ServerCommand::Attack(id) => C2S::InteractEntity { id, attack: true },
            ServerCommand::InteractEntity(id) => C2S::InteractEntity { id, attack: false },
            ServerCommand::PlaceBlock(pos, block_id, clicked_pos, face, inside_block) => {
                C2S::UseItemOn { pos, block_id, clicked_pos, face, inside_block }
            }
            ServerCommand::UseItem => C2S::UseItem,
            ServerCommand::UseBlock(pos) => C2S::UseBlock { clicked_pos: pos },
            ServerCommand::SelectSlot(slot) => C2S::SetCarriedSlot { slot: slot as u16 },
            ServerCommand::SetInventory(inv) => C2S::SetInventory { inv },
            ServerCommand::OpenMenu { kind, pos } => C2S::OpenMenu { kind, pos },
            ServerCommand::ContainerClick {
                menu_id,
                state_id,
                slot,
                button,
                click_type,
            } => C2S::ContainerClick {
                container_id: menu_id,
                state_id,
                slot,
                button,
                click_type,
                carried: metavox_core::item::ItemStack::empty(),
            },
            ServerCommand::ContainerClose { menu_id } => {
                C2S::ContainerClose { container_id: menu_id }
            }
            ServerCommand::PlaceRecipe { grid } => C2S::PlaceRecipe { grid },
            ServerCommand::Chat(msg) => C2S::Chat { message: msg },
            ServerCommand::EditBook { slot, pages, title } => C2S::EditBook {
                slot: slot as u16,
                pages,
                title,
            },
            ServerCommand::LecternPage { pos, page } => C2S::LecternPage {
                pos,
                page: page as u16,
            },
            ServerCommand::TakeLecternBook { pos } => C2S::TakeLecternBook { pos },
            ServerCommand::SetCommandBlock { pos, command } => {
                C2S::SetCommandBlock { pos, command }
            }
            ServerCommand::SignUpdate { pos, lines } => C2S::SignUpdate { pos, lines },
            ServerCommand::ToggleFly => return, // local-only (Creative double-tap jump)
            // Local-only commands have no remote equivalent.
            ServerCommand::SetGameMode(_)
            | ServerCommand::Respawn
            | ServerCommand::PublishLan { .. }
            | ServerCommand::CraftResult { .. }
            | ServerCommand::OpenUi { .. }
            | ServerCommand::DropSelected
            | ServerCommand::LeaveGame
            | ServerCommand::Stop
            | ServerCommand::SetBlockContainer { .. }
            | ServerCommand::SetHorseInventory { .. }
            | ServerCommand::SetMerchantOffers(_)
            | ServerCommand::AddXp { .. }
            | ServerCommand::TakeXpLevels { .. }
            // Structure/jigsaw editing is local-server only (no C2S
            // equivalents — MC's ServerboundSetStructureBlockPacket /
            // ServerboundSetJigsawBlockPacket are not wired over LAN).
            | ServerCommand::StructureSave { .. }
            | ServerCommand::StructureLoad { .. }
            | ServerCommand::StructureUpdate { .. }
            | ServerCommand::JigsawUpdate { .. } => return,
        };
        let _ = self.out_tx.as_ref().map(|tx| tx.send(packet));
    }

    fn read_snapshot(&self) -> crate::server::ClientSnapshot {
        let mut lvl = self.level.lock().unwrap();
        let feedback = std::mem::take(&mut lvl.feedback);

        // Title tick countdown at 20 TPS from wall-clock time (the reader
        // thread has no tick loop). At expiry the text clears, like the
        // integrated server's `title_ticks_left` decrement.
        let mut title_main = lvl.title.0.clone();
        let mut title_sub = lvl.title.1.clone();
        let mut title_ticks_left = lvl.title_ticks_left;
        let title_ticks_total = lvl.title_ticks_total;
        if let Some(at) = lvl.title_shown_at {
            let elapsed = (at.elapsed().as_secs_f64() * 20.0) as i32;
            title_ticks_left = (title_ticks_total - elapsed).max(0);
            if title_ticks_left == 0 {
                title_main.clear();
                title_sub.clear();
                lvl.title_shown_at = None;
            }
        }

        // Border derived state (MC `WorldBorder` accessors on the client).
        let (b_cx, b_cz, b_size, b_target, b_time, b_warn_blocks, b_warn_time) = lvl.border;
        let b_speed = if b_time > 0 && b_target != b_size {
            (b_target - b_size).abs() / b_time as f64
        } else {
            0.0
        };
        let b_color = if b_target > b_size {
            metavox_core::world_border::BorderStatus::Growing.color()
        } else if b_target < b_size {
            metavox_core::world_border::BorderStatus::Shrinking.color()
        } else {
            metavox_core::world_border::BorderStatus::Stationary.color()
        };

        crate::server::ClientSnapshot {
            entities: lvl.entities.values().cloned().collect(),
            player_pos: lvl.player_pos,
            player_prev_pos: lvl.player_prev_pos,
            player_health: lvl.health,
            player_max_health: lvl.max_health,
            player_food: lvl.food,
            player_saturation: lvl.saturation,
            player_xp_level: lvl.xp_level,
            player_xp_progress: lvl.xp_progress,
            inventory: lvl.inventory.clone(),
            player_effects: Vec::new(),
            player_fire_ticks: 0,
            use_item: None,
            use_item_remaining: 0,
            use_item_total: 0,
            player_cooldowns: Vec::new(),
            attack_strength: 1.0,
            player_sleeping: false,
            player_sleeping_yaw: 0.0,
            entity_count: lvl.entities.len(),
            day_time: lvl.day_time,
            raining: false,
            thundering: false,
            rain_level: 0.0,
            o_rain_level: 0.0,
            thunder_level: 0.0,
            o_thunder_level: 0.0,
            game_time: lvl.game_time,
            tick_rate: 20.0,
            tick_frozen: false,
            feedback,
            remesh_requests: std::mem::take(&mut lvl.remesh_requests),
            entity_sounds: Vec::new(),
            sound_events: Vec::new(),
            explosions: std::mem::take(&mut lvl.explosions),
            title_main,
            title_sub,
            title_ticks_left,
            title_ticks_total,
            raid_bar: None,
            border_center_x: b_cx,
            border_center_z: b_cz,
            border_size: b_size,
            border_lerp_target: b_target,
            border_lerp_time: b_time as i32,
            border_lerp_speed: b_speed,
            border_status_color: b_color,
            border_warning_blocks: b_warn_blocks,
            border_warning_time: b_warn_time,
            gateway_beams: Vec::new(),
            portal_blocks: Vec::new(),
            stats: Vec::new(),
            maps: lvl.maps.values().cloned().collect(),
            sidebar: lvl.sidebar.clone(),
            bossbars: Vec::new(),
            particle_events: std::mem::take(&mut lvl.particle_events),
            playsounds: std::mem::take(&mut lvl.sound_events),
            advancement_grants: std::mem::take(&mut lvl.advancement_grants),
            recipe_unlocks: std::mem::take(&mut lvl.recipe_unlocks),
            telemetry: Vec::new(),
            lecterns: lvl.lecterns.values().cloned().collect(),
            lectern_screen: std::mem::take(&mut lvl.pending_lectern_screen),
            sign_edit: std::mem::take(&mut lvl.pending_sign_edit),
            sign_texts: lvl.sign_texts.clone(),
            piston_animations: Vec::new(),
            door_swings: Vec::new(),
            container_inventories: lvl.container_inventories.clone(),
            container_menu: None,
            merchant_offers: lvl.merchant_offers.clone(),
            horse_inventory: lvl.horse_inventory.clone(),
            in_end: false,
            command_block_edit: None,
            // Remote LAN: structure/jigsaw edit screens are local-server
            // only (no C2S equivalents yet).
            structure_edit: None,
            jigsaw_edit: None,
        }
    }

    fn alpha(&self) -> f64 {
        let lvl = self.level.lock().unwrap();
        (lvl.last_update.elapsed().as_secs_f64() / 0.05).clamp(0.0, 1.0)
    }

    fn connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn is_local(&self) -> bool {
        false
    }

    fn stop(&mut self) {
        self.connected.store(false, Ordering::SeqCst);
        // Dropping the sender closes the channel; the writer thread then exits
        // and closes the socket, which unblocks the reader thread.
        self.out_tx = None;
    }

    fn take_chunk_updates(
        &self,
    ) -> (
        Vec<((i32, i32), metavox_render::chunk::ChunkColumn, u64)>,
        Vec<([i32; 3], u16)>,
        Vec<(i32, i32)>,
    ) {
        RemoteServer::take_chunk_updates(self)
    }

    fn spawn_seed(&self) -> Option<u64> {
        RemoteServer::spawn_seed(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::codec::read_frame;
    use crate::net::protocol::{SpawnInfo, PROTOCOL_VERSION};

    /// Drive a blocking fake client through the full handshake and verify the
    /// server reaches Play and surfaces a `Joined` event.
    #[test]
    fn loopback_handshake_to_play() {
        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();

        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client.set_nonblocking(false).unwrap();

        // Client → full handshake sequence up front.
        write_frame(
            &mut client,
            &C2S::Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "localhost".into(),
                port,
                intent: Intent::Login,
            },
        )
        .unwrap();
        write_frame(&mut client, &C2S::Hello { name: "Tester".into(), profile_id: 99 }).unwrap();
        write_frame(&mut client, &C2S::LoginAcknowledged).unwrap();
        write_frame(&mut client, &C2S::FinishConfiguration).unwrap();

        // Poll until the server reports the connection reached Play.
        let mut joined = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && joined.is_none() {
            for ev in server.poll() {
                if let NetEvent::Joined { conn, player_id, .. } = ev {
                    joined = Some((conn, player_id));
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let (conn_id, player_id) = joined.expect("connection should reach Play");
        assert_eq!(player_id, 1);

        // Client should have received LoginFinished + FinishConfiguration.
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut reader = client.try_clone().unwrap();
        let lf: Option<S2C> = read_frame(&mut reader).unwrap();
        assert!(matches!(lf, Some(S2C::LoginFinished { .. })));
        let fc: Option<S2C> = read_frame(&mut reader).unwrap();
        assert_eq!(fc, Some(S2C::FinishConfiguration));

        // Server broadcasts a Login packet; client receives it.
        server.send_to(
            conn_id,
            &S2C::Login {
                player_id,
                spawn: SpawnInfo {
                    dimension: "minecraft:overworld".into(),
                    seed: 1,
                    game_type: 0,
                    sea_level: 63,
                },
            },
        );
        server.flush_all();
        let login: Option<S2C> = read_frame(&mut reader).unwrap();
        assert!(matches!(login, Some(S2C::Login { .. })));
    }

    /// Play-phase serverbound packets surface as `Command` events.
    #[test]
    fn play_commands_surface() {
        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();

        write_frame(
            &mut client,
            &C2S::Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "h".into(),
                port,
                intent: Intent::Login,
            },
        )
        .unwrap();
        write_frame(&mut client, &C2S::Hello { name: "P".into(), profile_id: 1 }).unwrap();
        write_frame(&mut client, &C2S::LoginAcknowledged).unwrap();
        write_frame(&mut client, &C2S::FinishConfiguration).unwrap();
        write_frame(&mut client, &C2S::PlayerAction { pos: [1, 2, 3] }).unwrap();
        write_frame(&mut client, &C2S::Chat { message: "hi".into() }).unwrap();

        let mut got_action = false;
        let mut got_chat = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !(got_action && got_chat) {
            for ev in server.poll() {
                if let NetEvent::Command { packet, .. } = ev {
                    match packet {
                        C2S::PlayerAction { .. } => got_action = true,
                        C2S::Chat { .. } => got_chat = true,
                        _ => {}
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(got_action && got_chat);
    }

    /// Status phase (MC `ServerStatusPacketListenerImpl`): `Intent::Status`
    /// connections are answered with StatusResponse + Pong and then closed.
    #[test]
    fn status_phase_responds_and_closes() {
        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client.set_nonblocking(false).unwrap();

        write_frame(
            &mut client,
            &C2S::Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "h".into(),
                port,
                intent: Intent::Status,
            },
        )
        .unwrap();
        write_frame(&mut client, &C2S::StatusRequest).unwrap();
        write_frame(&mut client, &C2S::PingRequest { time: 4242 }).unwrap();

        // Poll until the server has handled everything.
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let _ = server.poll();
            if server.connection_count() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }

        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut reader = client.try_clone().unwrap();
        let sr: Option<S2C> = read_frame(&mut reader).unwrap();
        match sr {
            Some(S2C::StatusResponse { motd, players, max_players, .. }) => {
                assert_eq!(motd, "A metavox server");
                assert_eq!(players, 1);
                assert_eq!(max_players, 1);
            }
            other => panic!("expected StatusResponse, got {:?}", other),
        }
        let pong: Option<S2C> = read_frame(&mut reader).unwrap();
        assert_eq!(pong, Some(S2C::Pong { time: 4242 }));
        // The server closes the connection after the ping.
        let after: Option<S2C> = read_frame(&mut reader).unwrap();
        assert!(after.is_none());
    }

    /// `C2S::EditBook` (MC ServerboundEditBookPacket) surfaces as a Command
    /// event with slot/pages/title intact.
    #[test]
    fn edit_book_packet_surfaces() {
        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();

        write_frame(
            &mut client,
            &C2S::Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "h".into(),
                port,
                intent: Intent::Login,
            },
        )
        .unwrap();
        write_frame(&mut client, &C2S::Hello { name: "P".into(), profile_id: 1 }).unwrap();
        write_frame(&mut client, &C2S::LoginAcknowledged).unwrap();
        write_frame(&mut client, &C2S::FinishConfiguration).unwrap();
        write_frame(
            &mut client,
            &C2S::EditBook {
                slot: 2,
                pages: vec!["p1".into(), "p2".into()],
                title: Some("Diary".into()),
            },
        )
        .unwrap();

        let mut got = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !got {
            for ev in server.poll() {
                if let NetEvent::Command { packet, .. } = ev {
                    match packet {
                        C2S::EditBook { slot, pages, title } => {
                            assert_eq!(slot, 2);
                            assert_eq!(pages, vec!["p1".to_string(), "p2".to_string()]);
                            assert_eq!(title.as_deref(), Some("Diary"));
                            got = true;
                        }
                        _ => {}
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(got, "EditBook packet should surface as a Command event");
    }

    /// A client that disconnects mid-Play yields a `Disconnected` event.
    #[test]
    fn disconnect_event() {
        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();
        let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut w = client.try_clone().unwrap();

        write_frame(
            &mut w,
            &C2S::Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "h".into(),
                port,
                intent: Intent::Login,
            },
        )
        .unwrap();
        write_frame(&mut w, &C2S::Hello { name: "P".into(), profile_id: 1 }).unwrap();
        write_frame(&mut w, &C2S::LoginAcknowledged).unwrap();
        write_frame(&mut w, &C2S::FinishConfiguration).unwrap();

        // Wait until joined, then drop the socket.
        let mut joined = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !joined {
            for ev in server.poll() {
                if matches!(ev, NetEvent::Joined { .. }) {
                    joined = true;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(joined);
        drop(client);
        drop(w);

        let mut disconnected = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !disconnected {
            for ev in server.poll() {
                if matches!(ev, NetEvent::Disconnected { .. }) {
                    disconnected = true;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(disconnected);
    }

    /// A [`RemoteServer`] client connects to a [`NetServer`], completes the
    /// handshake, and applies login/position/chunk packets to its ClientLevel.
    #[test]
    fn remote_server_loopback() {
        use crate::server::ServerBackend;

        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();

        let mut client = RemoteServer::connect(&format!("127.0.0.1:{}", port), "Remote").unwrap();

        // Drive the server until the client reaches Play.
        let mut joined_conn = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && joined_conn.is_none() {
            for ev in server.poll() {
                if let NetEvent::Joined { conn, .. } = ev {
                    joined_conn = Some(conn);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let conn = joined_conn.expect("remote client should reach Play");

        // Server → Login + PlayerPosition + one chunk.
        server.send_to(
            conn,
            &S2C::Login {
                player_id: 1,
                spawn: SpawnInfo {
                    dimension: "minecraft:overworld".into(),
                    seed: 42,
                    game_type: 0,
                    sea_level: 63,
                },
            },
        );
        server.send_to(conn, &S2C::PlayerPosition { id: 0, pos: [8.0, 65.0, 8.0], yaw: 1.0 });
        server.send_to(
            conn,
            &S2C::LevelChunk {
                data: ChunkData {
                    x: 0,
                    z: 0,
                    blocks: vec![1; 256],
                    base_y: 0,
                    height: 16,
                },
            },
        );
        server.flush_all();

        // Wait for the client to apply the packets.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let lvl = client.level.lock().unwrap();
            if lvl.spawn.is_some() && lvl.player_pos[1] == 65.0 && lvl.chunks.contains_key(&(0, 0)) {
                break;
            }
            drop(lvl);
            assert!(Instant::now() < deadline, "client did not apply login state");
            std::thread::sleep(Duration::from_millis(2));
        }

        // A client command surfaces on the server as a Command event.
        client.send(crate::server::ServerCommand::Chat("hello".into()));
        let mut got_chat = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !got_chat {
            for ev in server.poll() {
                if let NetEvent::Command { packet: C2S::Chat { .. }, .. } = ev {
                    got_chat = true;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(got_chat);

        client.stop();
    }

    /// World sync: received chunks convert to renderable columns, block updates
    /// surface as incremental edits, and forgets surface as unloads. Exercises
    /// the MC `ClientChunkCache` apply path the renderer drives.
    #[test]
    fn world_sync_chunks_blocks_forget() {
        use crate::server::ServerBackend;

        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();
        let mut client = RemoteServer::connect(&format!("127.0.0.1:{}", port), "Remote").unwrap();

        let mut joined_conn = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && joined_conn.is_none() {
            for ev in server.poll() {
                if let NetEvent::Joined { conn, .. } = ev {
                    joined_conn = Some(conn);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let conn = joined_conn.expect("remote client should reach Play");

        // Login + a 16-tall chunk whose bottom layer (y=0) is stone (id 1).
        server.send_to(
            conn,
            &S2C::Login {
                player_id: 1,
                spawn: SpawnInfo {
                    dimension: "minecraft:overworld".into(),
                    seed: 7,
                    game_type: 0,
                    sea_level: 63,
                },
            },
        );
        server.send_to(
            conn,
            &S2C::LevelChunk {
                data: ChunkData { x: 0, z: 0, blocks: vec![1; 256], base_y: 0, height: 16 },
            },
        );
        server.flush_all();

        // The chunk drains as a full column rebuild at generation 1.
        let deadline = Instant::now() + Duration::from_secs(3);
        let column = loop {
            let (mut cols, _, _) = client.take_chunk_updates();
            if let Some(((0, 0), col, gen)) = cols.pop() {
                assert_eq!(gen, 1);
                break col;
            }
            assert!(Instant::now() < deadline, "no chunk update received");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(column.cx(), 0);
        assert_eq!(column.cz(), 0);
        assert_eq!(column.sections().len(), 1);
        // Bottom layer is stone; the layer above is air.
        assert_eq!(column.block_at(0, 0, 0).block_id.0, 1);
        assert_eq!(column.block_at(5, 0, 9).block_id.0, 1);
        assert!(column.block_at(0, 1, 0).is_air());

        // A block update surfaces as an incremental edit and mutates the chunk.
        server.send_to(conn, &S2C::BlockUpdate { pos: [3, 0, 4], block_id: 2 });
        server.flush_all();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let (_, edits, _) = client.take_chunk_updates();
            if edits.iter().any(|&(p, id)| p == [3, 0, 4] && id == 2) {
                break;
            }
            assert!(Instant::now() < deadline, "no block edit received");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            client.level.lock().unwrap().chunks[&(0, 0)].blocks[(0 * 16 + 4) * 16 + 3],
            2
        );

        // Forgetting the chunk surfaces as an unload and drops it.
        server.send_to(conn, &S2C::ForgetChunk { x: 0, z: 0 });
        server.flush_all();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let (_, _, forgotten) = client.take_chunk_updates();
            if forgotten.contains(&(0, 0)) {
                break;
            }
            assert!(Instant::now() < deadline, "no forget received");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!client.level.lock().unwrap().chunks.contains_key(&(0, 0)));

        client.stop();
    }

    /// Map sync: `S2C::MapData` merges into the client level by id and
    /// surfaces through `read_snapshot().maps`; stale packets (lower
    /// revision) are ignored.
    #[test]
    fn map_data_sync_merges_by_version() {
        use crate::server::maps::{ClientMapData, ClientMapDecoration};
        use crate::server::ServerBackend;

        let mut server = NetServer::bind(0).unwrap();
        let port = server.local_port().unwrap();
        let mut client = RemoteServer::connect(&format!("127.0.0.1:{}", port), "Remote").unwrap();

        let mut joined_conn = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && joined_conn.is_none() {
            for ev in server.poll() {
                if let NetEvent::Joined { conn, .. } = ev {
                    joined_conn = Some(conn);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let conn = joined_conn.expect("remote client should reach Play");

        let map = |id: i32, version: u64, color: u8| ClientMapData {
            id,
            scale: 0,
            locked: false,
            version,
            colors_dirty: true,
            colors: vec![color; 16384],
            decorations_dirty: true,
            decorations: vec![ClientMapDecoration {
                type_key: "player".into(),
                x: 32,
                y: 32,
                rot: 0,
                name: Some("Remote".into()),
            }],
        };

        server.send_to(conn, &S2C::MapData { maps: vec![map(1, 5, 11), map(2, 3, 12)] });
        server.flush_all();

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let snap = client.read_snapshot();
            if snap.maps.len() == 2 {
                let m1 = snap.maps.iter().find(|m| m.id == 1).unwrap();
                let m2 = snap.maps.iter().find(|m| m.id == 2).unwrap();
                assert_eq!(m1.version, 5);
                assert_eq!(m1.colors[0], 11);
                assert_eq!(m1.decorations[0].type_key, "player");
                assert_eq!(m2.version, 3);
                break;
            }
            assert!(Instant::now() < deadline, "map data not applied");
            std::thread::sleep(Duration::from_millis(2));
        }

        // A stale (lower-version) packet for map 1 is ignored; a newer one wins.
        server.send_to(conn, &S2C::MapData { maps: vec![map(1, 3, 99)] });
        server.send_to(conn, &S2C::MapData { maps: vec![map(1, 7, 42)] });
        server.flush_all();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let snap = client.read_snapshot();
            let m1 = snap.maps.iter().find(|m| m.id == 1).unwrap();
            if m1.version == 7 {
                assert_eq!(m1.colors[0], 42);
                break;
            }
            assert!(Instant::now() < deadline, "newer map version not applied");
            std::thread::sleep(Duration::from_millis(2));
        }

        client.stop();
    }
}
