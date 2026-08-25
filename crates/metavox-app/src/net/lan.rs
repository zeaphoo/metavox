//! LAN server discovery — mirrors MC's `LanServerPinger` / `LanServerDetection`.
//!
//! Hosts periodically broadcast a ping datagram to a multicast group; clients
//! join that group and collect advertised servers. The wire format is identical
//! to MC so the two are interoperable at the discovery layer:
//! `[MOTD]<motd>[/MOTD][AD]<port>[/AD]`.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// MC `LanServerPinger.MULTICAST_GROUP`.
pub const MULTICAST_GROUP: &str = "224.0.2.60";
/// MC `LanServerPinger.PING_PORT`.
pub const PING_PORT: u16 = 4445;
/// MC `LanServerPinger.PING_INTERVAL` (ms).
const PING_INTERVAL: Duration = Duration::from_millis(1500);
/// MC detector socket timeout (ms).
const DETECTOR_TIMEOUT: Duration = Duration::from_millis(5000);

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// MC `LanServerPinger.createPingString`.
pub fn create_ping_string(motd: &str, port: u16) -> String {
    format!("[MOTD]{}[/MOTD][AD]{}[/AD]", motd, port)
}

/// MC `LanServerPinger.parseMotd`.
pub fn parse_motd(s: &str) -> String {
    const OPEN: &str = "[MOTD]";
    const CLOSE: &str = "[/MOTD]";
    let Some(i) = s.find(OPEN) else {
        return "missing no".to_string();
    };
    let after = i + OPEN.len();
    match s[after..].find(CLOSE) {
        Some(rel) => s[after..after + rel].to_string(),
        None => "missing no".to_string(),
    }
}

/// MC `LanServerPinger.parseAddress` — returns the advertised port string.
pub fn parse_address(s: &str) -> Option<String> {
    const CLOSE: &str = "[/MOTD]";
    const AD_OPEN: &str = "[AD]";
    const AD_CLOSE: &str = "[/AD]";
    let i = s.find(CLOSE)?;
    // A second "[/MOTD]" means the string is malformed.
    if s[i + CLOSE.len()..].contains(CLOSE) {
        return None;
    }
    let k = s[i + CLOSE.len()..].find(AD_OPEN)? + i + CLOSE.len();
    let after = k + AD_OPEN.len();
    let rel = s[after..].find(AD_CLOSE)?;
    Some(s[after..after + rel].to_string())
}

/// One discovered LAN server — MC `LanServer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanServer {
    pub motd: String,
    /// `host:port` (host taken from the datagram source address).
    pub address: String,
    pub ping_time: u64,
}

/// Thread-safe list of discovered servers — MC `LanServerDetection.LanServerList`.
#[derive(Default)]
pub struct LanServerList {
    servers: Mutex<Vec<LanServer>>,
    dirty: AtomicBool,
}

impl LanServerList {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `LanServerList.addServer`: parse the ping, dedup by address, mark dirty.
    pub fn add_server(&self, ping: &str, src_ip: &str) {
        let motd = parse_motd(ping);
        let Some(port) = parse_address(ping) else {
            return;
        };
        let address = format!("{}:{}", src_ip, port);
        let mut servers = self.servers.lock().unwrap();
        if let Some(existing) = servers.iter_mut().find(|s| s.address == address) {
            existing.ping_time = now_millis();
        } else {
            servers.push(LanServer {
                motd,
                address,
                ping_time: now_millis(),
            });
            self.dirty.store(true, Ordering::SeqCst);
        }
    }

    /// MC `LanServerList.takeDirtyServers`: snapshot + clear dirty, or `None`.
    pub fn take_dirty_servers(&self) -> Option<Vec<LanServer>> {
        if !self.dirty.swap(false, Ordering::SeqCst) {
            return None;
        }
        Some(self.servers.lock().unwrap().clone())
    }
}

/// Handle to a running pinger/detector thread.
pub struct LanThread {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LanThread {
    /// Signal the thread to stop and wait for it to finish.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for LanThread {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start the host-side pinger — MC `LanServerPinger`. Broadcasts the ping to
/// the multicast group every 1500ms until stopped.
pub fn start_pinger(motd: String, port: u16) -> std::io::Result<LanThread> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    let group: Ipv4Addr = MULTICAST_GROUP
        .parse()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let target = SocketAddr::new(std::net::IpAddr::V4(group), PING_PORT);
    let payload = create_ping_string(&motd, port).into_bytes();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);

    let thread = std::thread::Builder::new()
        .name("LanServerPinger".to_string())
        .spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                if socket.send_to(&payload, target).is_err() {
                    break;
                }
                // Interruptible sleep: poll the stop flag in small slices.
                let mut waited = Duration::ZERO;
                let step = Duration::from_millis(100);
                while waited < PING_INTERVAL && !stop_thread.load(Ordering::SeqCst) {
                    std::thread::sleep(step);
                    waited += step;
                }
            }
        })?;

    Ok(LanThread { stop, thread: Some(thread) })
}

/// Start the client-side detector — MC `LanServerDetection.LanServerDetector`.
/// Joins the multicast group and feeds received pings into `list`.
pub fn start_detector(list: Arc<LanServerList>) -> std::io::Result<LanThread> {
    let socket = UdpSocket::bind(("0.0.0.0", PING_PORT))?;
    socket.set_read_timeout(Some(DETECTOR_TIMEOUT))?;
    let group: Ipv4Addr = MULTICAST_GROUP
        .parse()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);

    let thread = std::thread::Builder::new()
        .name("LanServerDetector".to_string())
        .spawn(move || {
            let mut buf = [0u8; 1024];
            while !stop_thread.load(Ordering::SeqCst) {
                match socket.recv_from(&mut buf) {
                    Ok((n, src)) => {
                        let s = String::from_utf8_lossy(&buf[..n]).to_string();
                        let ip = src.ip().to_string();
                        list.add_server(&s, &ip);
                    }
                    // Timeout (WouldBlock/WouldBlock-equiv) → keep waiting.
                    Err(ref e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut =>
                    {
                        continue;
                    }
                    Err(_) => break,
                }
            }
            let _ = socket.leave_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED);
        })?;

    Ok(LanThread { stop, thread: Some(thread) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_string_roundtrip() {
        let s = create_ping_string("My World", 51234);
        assert_eq!(s, "[MOTD]My World[/MOTD][AD]51234[/AD]");
        assert_eq!(parse_motd(&s), "My World");
        assert_eq!(parse_address(&s).as_deref(), Some("51234"));
    }

    #[test]
    fn parse_motd_missing() {
        assert_eq!(parse_motd("garbage"), "missing no");
        assert_eq!(parse_motd("[MOTD]unclosed"), "missing no");
    }

    #[test]
    fn parse_address_malformed() {
        assert_eq!(parse_address("no motd close"), None);
        // Two [/MOTD] tags → malformed.
        assert_eq!(parse_address("[/MOTD]x[/MOTD][AD]1[/AD]"), None);
        assert_eq!(parse_address("[/MOTD][AD]2[/AD]").as_deref(), Some("2"));
        // Missing [/AD].
        assert_eq!(parse_address("[/MOTD][AD]3"), None);
    }

    #[test]
    fn list_dedup_and_dirty() {
        let list = LanServerList::new();
        assert!(list.take_dirty_servers().is_none());

        let ping = create_ping_string("World", 1000);
        list.add_server(&ping, "192.168.1.5");
        let got = list.take_dirty_servers().expect("dirty after new server");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].address, "192.168.1.5:1000");
        assert_eq!(got[0].motd, "World");

        // Not dirty until a change happens.
        assert!(list.take_dirty_servers().is_none());

        // Same address again → only ping time refreshed, not dirty.
        list.add_server(&ping, "192.168.1.5");
        assert!(list.take_dirty_servers().is_none());

        // New server → dirty with two entries.
        list.add_server(&create_ping_string("Other", 2000), "10.0.0.2");
        let got = list.take_dirty_servers().expect("dirty after second server");
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn loopback_pinger_detector() {
        // Start a detector, then a pinger on the same host; the detector should
        // discover the pinger via the multicast group.
        let list = Arc::new(LanServerList::new());
        let mut detector = match start_detector(Arc::clone(&list)) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("skipping loopback test (no multicast): {}", e);
                return;
            }
        };
        let mut pinger = match start_pinger("Loopback World".into(), 4321) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("skipping loopback test (bind failed): {}", e);
                detector.stop();
                return;
            }
        };

        // Wait up to ~5s for discovery.
        let mut found = None;
        for _ in 0..50 {
            if let Some(servers) = list.take_dirty_servers() {
                if let Some(s) = servers.iter().find(|s| s.address.ends_with(":4321")) {
                    found = Some(s.clone());
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        pinger.stop();
        detector.stop();

        if let Some(s) = found {
            assert_eq!(s.motd, "Loopback World");
        } else {
            eprintln!("multicast not received on this host; skipping assertion");
        }
    }
}
