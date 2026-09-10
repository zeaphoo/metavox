//! Network protocol — connection phases and packet definitions.
//!
//! Mirrors MC's `ConnectionProtocol` (HANDSHAKING → LOGIN → CONFIGURATION → PLAY)
//! and its clientbound/serverbound packet set. Packet *semantics and ordering*
//! follow MC 1.21.11; the wire encoding is bincode length-prefixed frames
//! (see [`super::codec`]) rather than MC's `FriendlyByteBuf`.

use metavox_entity::PlayerInventory;
use metavox_render::snapshot::EntitySnapshot;
use serde::{Deserialize, Serialize};

/// Current protocol version advertised in the handshake (MC `SharedConstants`).
pub const PROTOCOL_VERSION: i32 = 1;

/// Connection phase — MC `ConnectionProtocol`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Handshaking,
    Status,
    Login,
    Configuration,
    Play,
}

/// Client intent in the handshake — MC `ClientIntent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Intent {
    Status = 1,
    Login = 2,
}

/// World/dimension descriptor sent at login — MC `CommonPlayerSpawnInfo` (subset).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpawnInfo {
    /// Dimension identifier, e.g. `"minecraft:overworld"`.
    pub dimension: String,
    /// World seed (for client-side reference / parity checks).
    pub seed: u64,
    /// Game type id (0 Survival, 1 Creative, 2 Adventure, 3 Spectator).
    pub game_type: u8,
    /// Sea level (MC `seaLevel`).
    pub sea_level: i32,
}

/// Chunk column payload — metavox analogue of MC's section `buffer`.
///
/// MC encodes 16³ sections with paletted containers; metavox stores a whole
/// column as a flat array of block ids indexed by `(y * 16 + ly) * 256 + lz * 16 + lx`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkData {
    pub x: i32,
    pub z: i32,
    /// Block ids for the column (length = height * 256).
    pub blocks: Vec<u16>,
    /// Column base Y (minimum build height).
    pub base_y: i32,
    /// Column height in blocks.
    pub height: i32,
}

/// Serverbound packets (client → server).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum C2S {
    // ── Handshaking ────────────────────────────────────────────────
    /// MC `ClientIntentionPacket`.
    Intention {
        protocol_version: i32,
        host: String,
        port: u16,
        intent: Intent,
    },

    // ── Login ──────────────────────────────────────────────────────
    /// MC `ServerboundHelloPacket`.
    Hello { name: String, profile_id: u128 },
    /// MC `ServerboundLoginAcknowledgedPacket`.
    LoginAcknowledged,

    // ── Configuration ──────────────────────────────────────────────
    /// MC `ServerboundFinishConfigurationPacket`.
    FinishConfiguration,

    // ── Play ───────────────────────────────────────────────────────
    /// Movement/input state (metavox `SetInput` semantics).
    SetInput {
        forward: bool,
        back: bool,
        left: bool,
        right: bool,
        jump: bool,
        sneak: bool,
        sprint: bool,
        yaw: f32,
        pitch: f32,
        /// Use button held state (MC release detection for bows/shields).
        use_held: bool,
    },
    /// MC `ServerboundPlayerActionPacket` (start/finish digging) → break block.
    PlayerAction { pos: [i32; 3] },
    /// MC `ServerboundUseItemOnPacket` → place block. `clicked_pos`/`face`
    /// identify the block the player aimed at (MC hit result), `pos` is the
    /// resulting placement cell.
    UseItemOn { pos: [i32; 3], block_id: u16, clicked_pos: [i32; 3], face: u8, inside_block: bool },
    /// MC `ServerboundInteractPacket` — `attack` selects the ATTACK action
    /// (melee); otherwise the INTERACT action (right-click interaction).
    InteractEntity { id: u64, attack: bool },
    /// MC `ServerboundUseItemPacket` → use/eat held item.
    UseItem,
    /// MC `useWithoutItem` on a block (cake eating — `CakeBlock`).
    UseBlock { clicked_pos: [i32; 3] },
    /// MC `ServerboundSetCarriedItemPacket`.
    SetCarriedSlot { slot: u16 },
    /// Write back full inventory (metavox container UI close).
    SetInventory { inv: PlayerInventory },
    /// MC `ServerboundAcceptTeleportationPacket`.
    AcceptTeleportation { id: i32 },
    /// MC `ServerboundKeepAlivePacket`.
    KeepAlive { id: i64 },
    /// MC `ServerboundChatPacket`.
    Chat { message: String },
    /// MC `ServerboundEditBookPacket` — `title: Some` signs the writable
    /// book in `slot` (hotbar 0-8 or offhand 40), `None` saves the pages.
    EditBook {
        slot: u16,
        pages: Vec<String>,
        title: Option<String>,
    },
    /// MC `ServerboundContainerClickPacket`-equivalent for the LecternMenu:
    /// turn the lectern at `pos` to page `page` (redstone + page-turn sound).
    LecternPage { pos: [i32; 3], page: u16 },
    /// MC `ServerboundContainerButtonClickPacket` (button 3) for the
    /// LecternMenu: take the book out of the lectern at `pos`.
    TakeLecternBook { pos: [i32; 3] },

    // ── Status ──────────────────────────────────────────────────────
    /// MC `ServerboundStatusRequestPacket`.
    StatusRequest,
    /// MC `ServerboundPingRequestPacket` — echoed back as `S2C::Pong`.
    PingRequest { time: i64 },

    // ── Login ──────────────────────────────────────────────────────
    /// MC `ServerboundCustomQueryAnswerPacket` — plugin-message reply
    /// (the engine sends no queries, but the packet is defined for parity).
    LoginCustomAnswer { query_id: i32, data: Option<Vec<u8>> },

    // ── Play (expanded) ─────────────────────────────────────────────
    /// MC `ServerboundSwingPacket` — arm swing animation.
    Swing { hand: u8 },
    /// MC `ServerboundContainerClickPacket` — slot click in a container
    /// menu (container_id 0 = player inventory).
    ContainerClick {
        container_id: u8,
        /// MC `ServerboundContainerClickPacket.stateId` — the last state the
        /// client saw; a mismatch makes the server resend full content.
        state_id: i32,
        slot: i16,
        button: i8,
        /// MC `ClickType` ordinal (PICKUP/QUICK_MOVE/SWAP/CLONE/THROW/
        /// QUICK_CRAFT/PICKUP_ALL).
        click_type: u8,
        carried: metavox_core::item::ItemStack,
    },
    /// Client opened a menu screen (metavox addition: MC opens menus
    /// server-side via `player.openMenu`; here the client requests the menu
    /// backing the screen it opened).
    OpenMenu { kind: String, pos: Option<[i32; 3]> },
    /// MC `ServerboundContainerClosePacket`.
    ContainerClose { container_id: u8 },
    /// MC `ServerboundPlaceRecipePacket` — recipe-book fill.
    PlaceRecipe { grid: Vec<Option<metavox_core::item::ItemStack>> },
    /// MC `ServerboundContainerButtonClickPacket` (generic button).
    ContainerButton { container_id: u8, button: u8 },
    /// MC `ServerboundSelectTradePacket` — pick a villager trade.
    SelectTrade { slot: i32 },
    /// MC `ServerboundSetBeaconPacket` — primary/secondary effect slots.
    SetBeacon { primary: Option<i32>, secondary: Option<i32> },
    /// MC `ServerboundClientCommandPacket` — 0 = perform respawn,
    /// 1 = request statistics.
    ClientCommand { command: u8 },
    /// MC `ServerboundChatCommandPacket` — a chat message that starts
    /// with `/` (MC splits command vs plain chat).
    ChatCommand { command: String },
    /// MC `ServerboundMoveVehiclePacket`.
    MoveVehicle { pos: [f64; 3], yaw: f32, pitch: f32 },
    /// MC `ServerboundPaddleBoatPacket`.
    PaddleBoat { left: bool, right: bool },
    /// MC `ServerboundSignUpdatePacket` — 4 sign lines.
    SignUpdate { pos: [i32; 3], lines: [String; 4] },
    /// MC `ServerboundSetCommandBlockPacket` — the command text for a
    /// command block (redstone execution reads it).
    SetCommandBlock { pos: [i32; 3], command: String },
    /// MC `ServerboundRenameItemPacket` — anvil rename.
    RenameItem { name: String },
    /// MC `ServerboundSeenAdvancementsPacket` — 0 = opened tab,
    /// 1 = closed screen.
    SeenAdvancements { action: u8, tab: Option<String> },
    /// MC `ServerboundTeleportToEntityPacket` — `/tp` UI (spectator).
    TeleportToEntity { target: u64 },
    /// MC `ServerboundPickItemPacket` — middle-click pickup.
    PickItem { slot: i32 },
    /// MC `ServerboundSetCreativeModeSlotPacket`.
    SetCreativeModeSlot { slot: i16, item: metavox_core::item::ItemStack },
    /// MC `ServerboundPlayerCommandPacket` — 0 press-shift, 1 release-shift,
    /// 2 stop-sleeping, 3 start-sprint, 4 stop-sprint, 5 start-riding-jump,
    /// 6 stop-riding-jump, 7 open-inventory.
    PlayerCommand { action: u8 },
}

/// Clientbound packets (server → client).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum S2C {
    // ── Login ──────────────────────────────────────────────────────
    /// MC `ClientboundLoginFinishedPacket`.
    LoginFinished { profile_id: u128, name: String },

    // ── Configuration ──────────────────────────────────────────────
    /// MC `ClientboundFinishConfigurationPacket`.
    FinishConfiguration,

    // ── Play ───────────────────────────────────────────────────────
    /// MC `ClientboundLoginPacket` (join game).
    Login { player_id: i32, spawn: SpawnInfo },
    /// MC `ClientboundPlayerPositionPacket` (initial spawn coords; client acks).
    PlayerPosition { id: i32, pos: [f64; 3], yaw: f32 },
    /// MC `ClientboundLevelChunkWithLightPacket`.
    LevelChunk { data: ChunkData },
    /// MC `ClientboundForgetLevelChunkPacket`.
    ForgetChunk { x: i32, z: i32 },
    /// MC `ClientboundBlockUpdatePacket`.
    BlockUpdate { pos: [i32; 3], block_id: u16 },
    /// MC `ClientboundAddEntityPacket` (+ initial metadata).
    AddEntity { snap: EntitySnapshot },
    /// MC `ClientboundMoveEntityPacket` (position delta / absolute).
    MoveEntity {
        id: u64,
        pos: [f64; 3],
        prev_pos: [f64; 3],
        body_rot: f32,
        on_ground: bool,
    },
    /// MC `ClientboundRemoveEntitiesPacket`.
    RemoveEntity { id: u64 },
    /// Full entity snapshot refresh (metavox convenience).
    EntitySnapshot { snap: EntitySnapshot },
    /// MC `ClientboundSetHealthPacket`.
    SetHealth { health: f32, food: i32, saturation: f32 },
    /// MC `ClientboundSetExperiencePacket`.
    SetExperience { level: i32, progress: f32 },
    /// MC `ClientboundContainerSetContentPacket` (player inventory).
    SetInventory { inv: PlayerInventory },
    /// MC `ClientboundSetTimePacket`.
    SetTime { day_time: f64, game_time: u64 },
    /// MC `ClientboundMapItemDataPacket` — map saved data sync. Each entry
    /// carries full colors; clients merge by id and ignore stale versions.
    MapData { maps: Vec<crate::server::maps::ClientMapData> },
    /// MC `ClientboundContainerSetDataPacket` (LecternMenu) — lectern
    /// block-entity sync (book stack + page). Clients merge by position and
    /// ignore stale versions.
    LecternState { lecterns: Vec<crate::server::ClientLecternState> },
    /// MC `Player.openMenu` (LecternMenu) — the server opens the lectern
    /// book screen for the player.
    OpenLectern {
        pos: [i32; 3],
        book: metavox_core::item::ItemStack,
        page: i32,
    },
    /// MC `ClientboundSystemChatPacket`.
    SystemMessage { text: String },
    /// MC `ClientboundKeepAlivePacket`.
    KeepAlive { id: i64 },

    // ── Status ──────────────────────────────────────────────────────
    /// MC `ClientboundStatusResponsePacket` — server-list ping reply
    /// (MOTD + player counts + optional base64 icon).
    StatusResponse {
        motd: String,
        players: i32,
        max_players: i32,
        icon: Option<Vec<u8>>,
    },
    /// MC `ClientboundPongResponsePacket` — echoes `PingRequest.time`.
    Pong { time: i64 },

    // ── Login ──────────────────────────────────────────────────────
    /// MC `ClientboundLoginDisconnectPacket`.
    LoginDisconnect { reason: String },
    /// MC `ClientboundCustomQueryPacket` — login plugin query (the engine
    /// never sends one; defined for wire parity).
    LoginCustomQuery { query_id: i32, data: Vec<u8> },

    // ── Configuration ──────────────────────────────────────────────
    /// MC `ClientboundCustomPayloadPacket` (brand, etc.).
    CustomPayload { channel: String, data: Vec<u8> },
    /// MC `ClientboundUpdateTagsPacket` — tag registry sync (no-op here).
    UpdateTags,

    // ── Play (expanded) ─────────────────────────────────────────────
    /// MC `ClientboundSetTitleTextPacket` + `SetSubtitleTextPacket` +
    /// `SetTitleAnimationTimesPacket` + `ClearTitlesPacket` — one message
    /// carrying the full title state (`clear` resets everything).
    SetTitle {
        main: String,
        sub: String,
        fade_in: i32,
        stay: i32,
        fade_out: i32,
        clear: bool,
    },
    /// MC `ClientboundSetObjectivePacket` — action 0 add, 1 remove,
    /// 2 update display name.
    Objective { name: String, display: String, action: u8 },
    /// MC `ClientboundSetScorePacket` — `remove` = scoreboard reset.
    SetScore {
        objective: String,
        holder: String,
        value: i32,
        remove: bool,
    },
    /// MC `ClientboundSetDisplayObjectivePacket` — slot 1 = sidebar,
    /// 0 = list, 2 = below-name; `name: None` clears the slot.
    DisplayObjective { slot: u8, name: Option<String> },
    /// MC `ClientboundSetPlayerTeamPacket` — action 0 create, 1 remove,
    /// 2 update, 3 add members, 4 remove members.
    PlayerTeam {
        name: String,
        action: u8,
        display: String,
        color: Option<String>,
        prefix: String,
        suffix: String,
        members: Vec<String>,
    },
    /// MC `ClientboundExplodePacket`.
    Explode { center: [f64; 3], radius: f32, blocks: Vec<[i32; 3]> },
    /// MC `ClientboundLevelParticlesPacket`.
    LevelParticles {
        id: String,
        pos: [f64; 3],
        delta: [f64; 3],
        speed: f64,
        count: i32,
        block_state: i32,
    },
    /// MC `ClientboundSoundPacket` — named sound at a position.
    Sound { id: String, pos: [f64; 3], volume: f32, pitch: f32 },
    /// MC `ClientboundStopSoundPacket` — `source`/`id` may be None (any).
    StopSound { source: Option<String>, id: Option<String> },
    /// MC `ClientboundSetDefaultSpawnPositionPacket`.
    SetDefaultSpawn { pos: [i32; 3] },
    /// MC `ClientboundContainerSetContentPacket` — full container content.
    ContainerContent { container_id: u8, state_id: i32, slots: Vec<metavox_core::item::ItemStack> },
    /// MC `ClientboundContainerSetSlotPacket`.
    ContainerSetSlot {
        container_id: u8,
        state_id: i32,
        slot: i16,
        item: metavox_core::item::ItemStack,
    },
    /// MC `ClientboundContainerSetDataPacket` (furnace burn/cook, brewing).
    ContainerSetData { container_id: u8, data: i16, value: i16 },
    /// MC `ClientboundContainerClosePacket`.
    ContainerClose { container_id: u8 },
    /// MC `ClientboundHorseScreenOpenPacket` — horse inventory + chest flag.
    HorseScreenOpen {
        slots: Vec<metavox_core::item::ItemStack>,
        has_chest: bool,
    },
    /// MC `ClientboundMerchantOffersPacket` — villager trades.
    MerchantOffers {
        offers: Vec<(String, i32, String, i32, i32, i32)>,
        level: i32,
        xp: i32,
    },
    /// MC `ClientboundUpdateAdvancementsPacket` — criteria grants/revokes.
    UpdateAdvancements {
        reset: bool,
        grants: Vec<(String, String)>,
    },
    /// MC `ClientboundRecipePacket` (action add/remove).
    RecipeBookAdd { ids: Vec<String> },
    RecipeBookRemove { ids: Vec<String> },
    /// MC `ClientboundPlayerInfoUpdatePacket` / `PlayerInfoRemovePacket`.
    PlayerInfo {
        name: String,
        ping: i32,
        team: Option<String>,
    },
    PlayerInfoRemove { name: String },
    /// MC `ClientboundInitializeBorderPacket` + `SetBorderCenterPacket` +
    /// `SetBorderSizePacket` + `SetBorderLerpSizePacket` +
    /// `SetBorderWarningDelayPacket` + `SetBorderWarningDistancePacket`.
    Border {
        center: [f64; 2],
        size: f64,
        lerp_target: f64,
        lerp_time: i64,
        warning_blocks: i32,
        warning_time: i32,
    },
    /// MC `ClientboundGameEventPacket` — level event id + param.
    GameEvent { kind: u8, param: f32 },
    /// MC `ClientboundHurtAnimationPacket`.
    HurtAnimation { id: u64, yaw: f32 },
    /// MC `ClientboundDamageEventPacket` — damage type id + amount.
    DamageEvent { id: u64, kind: String, amount: f32 },
    /// MC `ClientboundSetCarriedItemPacket` — held hotbar slot.
    SetCarriedItem { slot: u8 },
    /// MC `ClientboundDisconnectPacket` (play phase).
    Disconnect { reason: String },
    /// MC `ClientboundChatPacket` — a chat message from a named sender
    /// (player chat; `SystemMessage` stays for server feedback).
    Chat { sender: String, message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c2s_roundtrip() {
        let packets = vec![
            C2S::Intention {
                protocol_version: PROTOCOL_VERSION,
                host: "localhost".into(),
                port: 25565,
                intent: Intent::Login,
            },
            C2S::Hello { name: "Player".into(), profile_id: 42 },
            C2S::SetInput {
                forward: true,
                back: false,
                left: false,
                right: true,
                jump: true,
                sneak: false,
                sprint: true,
                yaw: 1.5,
                pitch: -45.0,
                use_held: true,
            },
            C2S::PlayerAction { pos: [1, 64, -3] },
            C2S::KeepAlive { id: 12345 },
            C2S::EditBook {
                slot: 40,
                pages: vec!["hello".into(), "world".into()],
                title: Some("My Book".into()),
            },
            C2S::LecternPage { pos: [10, 64, -3], page: 2 },
            C2S::TakeLecternBook { pos: [10, 64, -3] },
        ];
        for p in packets {
            let bytes = bincode::serialize(&p).unwrap();
            let back: C2S = bincode::deserialize(&bytes).unwrap();
            assert_eq!(p, back);
        }
    }

    #[test]
    fn s2c_roundtrip() {
        let spawn = SpawnInfo {
            dimension: "minecraft:overworld".into(),
            seed: 999,
            game_type: 0,
            sea_level: 63,
        };
        let packets = vec![
            S2C::LoginFinished { profile_id: 7, name: "Host".into() },
            S2C::Login { player_id: 1, spawn },
            S2C::PlayerPosition { id: 0, pos: [8.0, 65.0, 8.0], yaw: 0.0 },
            S2C::BlockUpdate { pos: [0, 1, 0], block_id: 5 },
            S2C::KeepAlive { id: -1 },
        ];
        for p in packets {
            let bytes = bincode::serialize(&p).unwrap();
            let back: S2C = bincode::deserialize(&bytes).unwrap();
            assert_eq!(p, back);
        }
    }

    #[test]
    fn chunk_data_roundtrip() {
        let data = ChunkData {
            x: 3,
            z: -2,
            blocks: vec![1, 2, 3, 4, 5],
            base_y: -64,
            height: 384,
        };
        let bytes = bincode::serialize(&data).unwrap();
        let back: ChunkData = bincode::deserialize(&bytes).unwrap();
        assert_eq!(data, back);
    }
}
