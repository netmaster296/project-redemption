//! Co-op Server Browser discovery & NAT traversal:
//!
//! 1. **LAN / Virtual-LAN (Radmin / Tailscale) UDP discovery** on port `5122` (`PRCB` beacons &
//!    `PRCQ` queries — zero central server required, also works on `127.0.0.1` loopback).
//! 2. **UPnP IGD automatic port forwarding** (SSDP `M-SEARCH` + SOAP `AddPortMapping` /
//!    `GetExternalIPAddress` / `DeletePortMapping` for TCP co-op port).
//! 3. **Public Internet Master Lobby Directory client** (`POST /api/v1/lobbies`,
//!    `DELETE /api/v1/lobbies/<id>`, `GET /api/v1/lobbies`) using pure-Rust `TcpStream` HTTP/1.1
//!    for `http://` URLs and system `curl` (`--data-binary @-`, no shell) for `https://` URLs.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tsl_session::coop as wire;

/// Where a lobby was discovered from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbySource {
    Lan,
    Online,
}

/// One live co-op lobby visible in the Server Browser.
#[derive(Clone, Debug)]
pub struct DiscoveredLobby {
    pub lobby_id: u64,
    pub source: LobbySource,
    /// Connectable `ip:port` for [`crate::coop::download`] / `--coop-join`.
    pub address: String,
    pub lobby_name: String,
    pub host_name: String,
    pub module: String,
    pub players: u8,
    pub max_players: u8,
    pub has_password: bool,
    pub hotjoin: bool,
    pub fingerprint: u64,
    #[allow(dead_code)]
    pub build: String,
    pub protocol: u16,
    pub last_seen: Instant,
}

impl DiscoveredLobby {
    /// Whether this lobby matches our engine protocol and KOTOR II gameplay/mod fingerprint.
    pub fn compatible(&self, local_fingerprint: u64) -> bool {
        self.protocol == wire::PROTOCOL && (self.fingerprint == 0 || local_fingerprint == 0 || self.fingerprint == local_fingerprint)
    }

    /// Compact single-line label for the KOTOR II Server Browser list box.
    pub fn list_row(&self, local_fingerprint: u64) -> String {
        let src = match self.source {
            LobbySource::Lan => "LAN",
            LobbySource::Online => "NET",
        };
        let lock = if self.has_password { "LOCK" } else { "OPEN" };
        let hj = if self.hotjoin { "" } else { " CLOSED" };
        let compat = if self.protocol != wire::PROTOCOL {
            " VER!"
        } else if !self.compatible(local_fingerprint) {
            " MODS!"
        } else {
            ""
        };
        let name: String = self.lobby_name.chars().take(24).collect();
        let area = if self.module.is_empty() { "menu" } else { &self.module };
        format!("[{src}] {name} | {area} | {}/{} | {lock}{hj}{compat}", self.players, self.max_players)
    }
}

/// Live host state shared between the simulation thread and the background announcer thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostLobbyState {
    pub lobby_id: u64,
    pub tcp_port: u16,
    pub lobby_name: String,
    pub host_name: String,
    pub module: String,
    pub players: u8,
    pub max_players: u8,
    pub has_password: bool,
    pub hotjoin: bool,
    pub fingerprint: u64,
    pub build: String,
    pub public_lobby: bool,
    pub upnp: bool,
    pub directory_url: String,
}

impl HostLobbyState {
    pub fn beacon(&self) -> wire::LobbyBeacon {
        wire::LobbyBeacon {
            protocol: wire::PROTOCOL,
            lobby_id: self.lobby_id,
            tcp_port: self.tcp_port,
            players: self.players,
            max_players: self.max_players,
            has_password: self.has_password,
            hotjoin: self.hotjoin,
            fingerprint: self.fingerprint,
            lobby_name: self.lobby_name.clone(),
            host_name: self.host_name.clone(),
            module: self.module.clone(),
            build: self.build.clone(),
        }
    }
}

/// Generates a reasonably unique non-zero 64-bit lobby ID from wall time + process ID + address entropy.
pub fn new_lobby_id(seed_text: &str) -> u64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let pid = u64::from(std::process::id());
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ nanos ^ pid.rotate_left(17);
    for &b in seed_text.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if h == 0 { 1 } else { h }
}

/// Status updates pushed back from the background announcer thread (UPnP / Master Directory).
#[derive(Clone, Debug, Default)]
pub struct AnnounceStatus {
    pub external_ip: Option<String>,
    pub upnp_message: Option<String>,
    pub directory_message: Option<String>,
}

/// Background host announcer (LAN UDP beacons + query responder + UPnP + Public Master Directory).
pub struct HostAnnouncer {
    state: Arc<Mutex<HostLobbyState>>,
    dirty: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<AnnounceStatus>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl HostAnnouncer {
    pub fn start(initial: HostLobbyState) -> HostAnnouncer {
        let state = Arc::new(Mutex::new(initial));
        let dirty = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(AnnounceStatus::default()));
        let (s2, d2, st2, stat2) = (state.clone(), dirty.clone(), stop.clone(), status.clone());
        let thread = std::thread::Builder::new()
            .name("coop-announce".into())
            .spawn(move || host_announce_loop(s2, d2, st2, stat2))
            .ok();
        HostAnnouncer { state, dirty, stop, status, thread }
    }

    /// Updates live module / player count / hotjoin state and triggers an immediate re-announce.
    pub fn update(&self, f: impl FnOnce(&mut HostLobbyState)) {
        if let Ok(mut g) = self.state.lock() {
            let before = g.clone();
            f(&mut g);
            if *g != before {
                self.dirty.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Drains any newly arrived UPnP / public directory status lines for host HUD notices.
    pub fn take_messages(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(mut g) = self.status.lock() {
            if let Some(m) = g.upnp_message.take() {
                out.push(m);
            }
            if let Some(m) = g.directory_message.take() {
                out.push(m);
            }
        }
        out
    }
}

impl Drop for HostAnnouncer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn broadcast_targets(port: u16) -> Vec<SocketAddr> {
    let mut out = vec![
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, port)),
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)),
    ];
    for ip_str in crate::coop::local_addresses() {
        if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
            let o = ip.octets();
            let bcast = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(o[0], o[1], o[2], 255), port));
            if !out.contains(&bcast) {
                out.push(bcast);
            }
        }
    }
    out
}

fn host_announce_loop(
    state: Arc<Mutex<HostLobbyState>>,
    dirty: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<AnnounceStatus>>,
) {
    let initial = match state.lock() {
        Ok(g) => g.clone(),
        Err(e) => e.into_inner().clone(),
    };
    // Bind the discovery UDP port (5122) to receive instant browser queries; fall back to an
    // ephemeral port if another local instance already holds 5122.
    let udp = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, wire::DEFAULT_DISCOVERY_PORT))
        .or_else(|_| UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))
        .ok();
    if let Some(sock) = &udp {
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(true);
    }

    // Optional UPnP IGD auto-forward on startup (non-blocking for the game thread).
    let upnp_lease = if initial.upnp {
        match upnp_add_mapping(initial.tcp_port) {
            Ok(lease) => {
                let msg = match &lease.external_ip {
                    Some(ip) => format!("UPnP forwarded TCP {} (public IP {}:{})", lease.external_port, ip, lease.external_port),
                    None => format!("UPnP forwarded TCP {}", lease.external_port),
                };
                println!("coop: {msg}");
                if let Ok(mut s) = status.lock() {
                    s.external_ip = lease.external_ip.clone();
                    s.upnp_message = Some(msg);
                }
                Some(lease)
            }
            Err(e) => {
                println!("coop: UPnP unavailable ({e})");
                None
            }
        }
    } else {
        None
    };

    let targets = broadcast_targets(wire::DEFAULT_DISCOVERY_PORT);
    let mut last_lan = Instant::now() - Duration::from_secs(10);
    let mut last_dir = Instant::now() - Duration::from_secs(60);
    let mut dir_token = String::new();
    let mut dir_announced_once = false;
    let mut dir_error_reported = false;
    let mut buf = [0u8; 256];

    while !stop.load(Ordering::Relaxed) {
        let snap = match state.lock() {
            Ok(g) => g.clone(),
            Err(e) => e.into_inner().clone(),
        };
        let is_dirty = dirty.swap(false, Ordering::Relaxed);
        let now = Instant::now();

        // 1. Answer incoming LAN UDP browser queries immediately.
        if let Some(sock) = &udp {
            let beacon_bytes = wire::encode_beacon(&snap.beacon());
            while let Ok((n, from)) = sock.recv_from(&mut buf) {
                if wire::is_query(&buf[..n]) {
                    let _ = sock.send_to(&beacon_bytes, from);
                }
            }
            // 2. Periodic LAN UDP broadcast every 2 s (or immediately on state change).
            if is_dirty || now.duration_since(last_lan) >= Duration::from_secs(2) {
                last_lan = now;
                for &t in &targets {
                    let _ = sock.send_to(&beacon_bytes, t);
                }
            }
        }

        // 3. Public Master Lobby Directory heartbeat every 15 s (or immediately on state change).
        if snap.public_lobby && !snap.directory_url.trim().is_empty() && (is_dirty || now.duration_since(last_dir) >= Duration::from_secs(15)) {
            last_dir = now;
            match directory_announce(&snap, &dir_token) {
                Ok(ack) => {
                    if !ack.token.is_empty() {
                        dir_token = ack.token;
                    }
                    dir_error_reported = false;
                    if !dir_announced_once {
                        dir_announced_once = true;
                        let msg = if let Some(ip) = &ack.public_ip {
                            format!("Listed in public server browser ({ip}:{})", snap.tcp_port)
                        } else {
                            "Listed in public server browser".to_string()
                        };
                        println!("coop: {msg}");
                        if let Ok(mut s) = status.lock() {
                            if s.external_ip.is_none() {
                                s.external_ip = ack.public_ip;
                            }
                            s.directory_message = Some(msg);
                        }
                    }
                }
                Err(e) => {
                    if !dir_error_reported {
                        dir_error_reported = true;
                        println!("coop: directory announce failed ({}): {e}", snap.directory_url);
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(120));
    }

    // Clean shutdown: remove lobby from public directory and release UPnP port mapping.
    let final_snap = match state.lock() {
        Ok(g) => g.clone(),
        Err(e) => e.into_inner().clone(),
    };
    if !dir_token.is_empty() && !final_snap.directory_url.trim().is_empty() {
        let _ = directory_delete(&final_snap.directory_url, final_snap.lobby_id, &dir_token);
    }
    if let Some(lease) = upnp_lease {
        let _ = upnp_delete_mapping(&lease);
    }
}

// --- Server Browser scanner (LAN + Public Directory) -----------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct BrowserSnapshot {
    pub lobbies: Vec<DiscoveredLobby>,
    pub online_status: String,
}

/// Live background scanner used by the in-game Server Browser screen.
pub struct BrowserScanner {
    snapshot: Arc<Mutex<BrowserSnapshot>>,
    refresh_now: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl BrowserScanner {
    pub fn start(directory_url: String) -> BrowserScanner {
        let snapshot = Arc::new(Mutex::new(BrowserSnapshot::default()));
        let dir = Arc::new(Mutex::new(directory_url));
        let refresh_now = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let (sn2, d2, r2, st2) = (snapshot.clone(), dir, refresh_now.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("coop-browser".into())
            .spawn(move || browser_scan_loop(sn2, d2, r2, st2))
            .ok();
        BrowserScanner { snapshot, refresh_now, stop, thread }
    }

    pub fn refresh(&self) {
        self.refresh_now.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> BrowserSnapshot {
        self.snapshot.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Drop for BrowserScanner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn browser_scan_loop(
    snapshot: Arc<Mutex<BrowserSnapshot>>,
    directory_url: Arc<Mutex<String>>,
    refresh_now: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let udp = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, wire::DEFAULT_DISCOVERY_PORT))
        .or_else(|_| UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))
        .ok();
    if let Some(sock) = &udp {
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(true);
    }
    let targets = broadcast_targets(wire::DEFAULT_DISCOVERY_PORT);
    let query = wire::encode_query();
    let mut lan: HashMap<u64, DiscoveredLobby> = HashMap::new();
    let mut online: Vec<DiscoveredLobby> = Vec::new();
    let mut online_status = String::new();
    let mut last_query = Instant::now() - Duration::from_secs(10);
    let mut last_online = Instant::now() - Duration::from_secs(60);
    let mut buf = [0u8; 2048];

    while !stop.load(Ordering::Relaxed) {
        let force = refresh_now.swap(false, Ordering::Relaxed);
        let now = Instant::now();
        let mut changed = false;

        // 1. Send LAN UDP queries and drain incoming beacons.
        if let Some(sock) = &udp {
            if force || now.duration_since(last_query) >= Duration::from_secs(4) {
                last_query = now;
                for &t in &targets {
                    let _ = sock.send_to(&query, t);
                }
            }
            while let Ok((n, from)) = sock.recv_from(&mut buf) {
                if let Ok(b) = wire::decode_beacon(&buf[..n]) {
                    let ip = match from.ip() {
                        IpAddr::V4(v4) => v4.to_string(),
                        IpAddr::V6(v6) => format!("[{v6}]"),
                    };
                    let entry = DiscoveredLobby {
                        lobby_id: b.lobby_id,
                        source: LobbySource::Lan,
                        address: format!("{ip}:{}", b.tcp_port),
                        lobby_name: b.lobby_name,
                        host_name: b.host_name,
                        module: b.module,
                        players: b.players,
                        max_players: b.max_players,
                        has_password: b.has_password,
                        hotjoin: b.hotjoin,
                        fingerprint: b.fingerprint,
                        build: b.build,
                        protocol: b.protocol,
                        last_seen: now,
                    };
                    lan.insert(b.lobby_id, entry);
                    changed = true;
                }
            }
        }
        let before_lan = lan.len();
        lan.retain(|_, v| now.duration_since(v.last_seen) < Duration::from_secs(10));
        if lan.len() != before_lan {
            changed = true;
        }

        // 2. Poll public master directory if configured.
        let url = directory_url.lock().map(|g| g.trim().to_string()).unwrap_or_default();
        if url.is_empty() {
            if !online.is_empty() || online_status != "LAN only (no master directory URL set)" {
                online.clear();
                online_status = "LAN only (no master directory URL set)".into();
                changed = true;
            }
        } else if force || now.duration_since(last_online) >= Duration::from_secs(8) {
            last_online = now;
            match directory_list(&url) {
                Ok(list) => {
                    let noun = if list.len() == 1 { "lobby" } else { "lobbies" };
                    online_status = format!("Online directory OK ({} {noun})", list.len());
                    online = list;
                }
                Err(e) => {
                    online.clear();
                    online_status = format!("Online directory unreachable: {e}");
                }
            }
            changed = true;
        }

        // 3. Merge LAN + Online (LAN wins on duplicate lobby_id so same-LAN hosts stay local).
        if changed {
            let mut merged: Vec<DiscoveredLobby> = lan.values().cloned().collect();
            for item in &online {
                if !lan.contains_key(&item.lobby_id) {
                    merged.push(item.clone());
                }
            }
            merged.sort_by(|a, b| {
                let src_ord = (a.source == LobbySource::Online).cmp(&(b.source == LobbySource::Online));
                src_ord.then_with(|| a.lobby_name.to_ascii_lowercase().cmp(&b.lobby_name.to_ascii_lowercase()))
            });
            if let Ok(mut g) = snapshot.lock() {
                g.lobbies = merged;
                g.online_status = online_status.clone();
            }
        }

        std::thread::sleep(Duration::from_millis(100));
    }
}

// --- Public Master Directory REST client -----------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct DirectoryAck {
    pub token: String,
    pub public_ip: Option<String>,
}

fn trim_base_url(base: &str) -> String {
    base.trim().trim_end_matches('/').to_string()
}

/// Validates a master directory ownership token strictly as 1..=64 ASCII hex digits so a
/// malicious/corrupt directory response can never inject HTTP headers or curl flags.
fn is_valid_lobby_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 64 && token.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validates an HTTP header name/value pair against CR/LF/NUL/control-character injection.
fn validate_header(k: &str, v: &str) -> Result<(), String> {
    if k.is_empty() || k.bytes().any(|b| b <= 0x20 || b >= 0x7f || b == b':') {
        return Err("invalid HTTP header name".into());
    }
    if v.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0 || (b < 0x20 && b != b'\t') || b == 0x7f) {
        return Err("invalid HTTP header value".into());
    }
    Ok(())
}

/// Announces or heartbeats a live host lobby to `<directory_url>/api/v1/lobbies`.
pub fn directory_announce(snap: &HostLobbyState, prev_token: &str) -> Result<DirectoryAck, String> {
    let url = format!("{}/api/v1/lobbies", trim_base_url(&snap.directory_url));
    let body = format!(
        "{{\"lobby_id\":\"{:016x}\",\"lobby_name\":{},\"host_name\":{},\"module\":{},\"players\":{},\"max_players\":{},\"tcp_port\":{},\"has_password\":{},\"hotjoin\":{},\"fingerprint\":\"{:016x}\",\"build\":{},\"protocol\":{},\"token\":{}}}",
        snap.lobby_id,
        json_escape(&snap.lobby_name),
        json_escape(&snap.host_name),
        json_escape(&snap.module),
        snap.players,
        snap.max_players,
        snap.tcp_port,
        snap.has_password,
        snap.hotjoin,
        snap.fingerprint,
        json_escape(&snap.build),
        wire::PROTOCOL,
        json_escape(prev_token),
    );
    let (status, resp) = http_request("POST", &url, Some(&body), &[("Content-Type", "application/json")])?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}: {}", resp.trim()));
    }
    let val = parse_json(&resp).map_err(|e| format!("bad directory JSON: {e}"))?;
    let token = val.get_str("token").unwrap_or("").to_string();
    if !token.is_empty() && !is_valid_lobby_token(&token) {
        return Err("directory returned invalid token format".into());
    }
    let public_ip = val.get_str("public_ip").filter(|s| !s.is_empty()).map(str::to_string);
    Ok(DirectoryAck { token, public_ip })
}

/// Removes a host lobby cleanly from `<directory_url>/api/v1/lobbies/<id>`.
pub fn directory_delete(directory_url: &str, lobby_id: u64, token: &str) -> Result<(), String> {
    if !is_valid_lobby_token(token) {
        return Err("invalid directory token".into());
    }
    let url = format!("{}/api/v1/lobbies/{:016x}", trim_base_url(directory_url), lobby_id);
    let (status, resp) = http_request("DELETE", &url, None, &[("X-Lobby-Token", token)])?;
    if !(200..300).contains(&status) && status != 404 {
        return Err(format!("HTTP {status}: {}", resp.trim()));
    }
    Ok(())
}

/// Fetches the active public lobbies from `<directory_url>/api/v1/lobbies`.
pub fn directory_list(directory_url: &str) -> Result<Vec<DiscoveredLobby>, String> {
    let url = format!("{}/api/v1/lobbies", trim_base_url(directory_url));
    let (status, resp) = http_request("GET", &url, None, &[])?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let root = parse_json(&resp).map_err(|e| format!("bad directory JSON: {e}"))?;
    let arr = match &root {
        JsonVal::Arr(a) => a.as_slice(),
        JsonVal::Obj(_) => root.get_arr("lobbies").ok_or("missing lobbies array")?,
        _ => return Err("unexpected JSON root".into()),
    };
    let now = Instant::now();
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(address) = item.get_str("address").filter(|s| !s.is_empty()) else {
            continue;
        };
        let lobby_id = item
            .get_str("lobby_id")
            .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .or_else(|| item.get_u64("lobby_id"))
            .unwrap_or(0);
        let fingerprint = item
            .get_str("fingerprint")
            .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .or_else(|| item.get_u64("fingerprint"))
            .unwrap_or(0);
        out.push(DiscoveredLobby {
            lobby_id,
            source: LobbySource::Online,
            address: address.to_string(),
            lobby_name: item.get_str("lobby_name").unwrap_or("Co-op Lobby").to_string(),
            host_name: item.get_str("host_name").unwrap_or("Host").to_string(),
            module: item.get_str("module").unwrap_or("").to_string(),
            players: item.get_u64("players").unwrap_or(1).min(255) as u8,
            max_players: item.get_u64("max_players").unwrap_or(3).min(255) as u8,
            has_password: item.get_bool("has_password").unwrap_or(false),
            hotjoin: item.get_bool("hotjoin").unwrap_or(true),
            fingerprint,
            build: item.get_str("build").unwrap_or("").to_string(),
            protocol: item.get_u64("protocol").unwrap_or(u64::from(wire::PROTOCOL)).min(65535) as u16,
            last_seen: now,
        });
    }
    Ok(out)
}

// --- UPnP IGD automatic port forwarding (pure std) -------------------------------------------------

#[derive(Clone, Debug)]
struct UpnpLease {
    control_url: String,
    service_type: String,
    external_port: u16,
    external_ip: Option<String>,
}

fn upnp_add_mapping(port: u16) -> Result<UpnpLease, String> {
    let local_ip = primary_local_ipv4().ok_or("no LAN IPv4 address")?;
    let location = upnp_discover_location()?;
    let (status, xml) = http_request("GET", &location, None, &[])?;
    if !(200..300).contains(&status) {
        return Err(format!("IGD description HTTP {status}"));
    }
    let (service_type, raw_control) = parse_upnp_service(&xml).ok_or("no WANIPConnection/WANPPPConnection service in IGD XML")?;
    let control_url = resolve_url(&location, &raw_control)?;

    let add_soap = format!(
        "<?xml version=\"1.0\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body><u:AddPortMapping xmlns:u=\"{service_type}\">\
         <NewRemoteHost></NewRemoteHost>\
         <NewExternalPort>{port}</NewExternalPort>\
         <NewProtocol>TCP</NewProtocol>\
         <NewInternalPort>{port}</NewInternalPort>\
         <NewInternalClient>{local_ip}</NewInternalClient>\
         <NewEnabled>1</NewEnabled>\
         <NewPortMappingDescription>Project Redemption Co-op</NewPortMappingDescription>\
         <NewLeaseDuration>0</NewLeaseDuration>\
         </u:AddPortMapping></s:Body></s:Envelope>"
    );
    let action = format!("\"{service_type}#AddPortMapping\"");
    let (st, resp) = http_request(
        "POST",
        &control_url,
        Some(&add_soap),
        &[("Content-Type", "text/xml; charset=\"utf-8\""), ("SOAPAction", &action)],
    )?;
    if !(200..300).contains(&st) {
        return Err(format!("AddPortMapping HTTP {st}: {}", resp.chars().take(120).collect::<String>()));
    }

    let external_ip = upnp_external_ip(&control_url, &service_type).ok();
    Ok(UpnpLease { control_url, service_type, external_port: port, external_ip })
}

fn upnp_external_ip(control_url: &str, service_type: &str) -> Result<String, String> {
    let soap = format!(
        "<?xml version=\"1.0\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body><u:GetExternalIPAddress xmlns:u=\"{service_type}\"/></s:Body></s:Envelope>"
    );
    let action = format!("\"{service_type}#GetExternalIPAddress\"");
    let (st, resp) = http_request(
        "POST",
        control_url,
        Some(&soap),
        &[("Content-Type", "text/xml; charset=\"utf-8\""), ("SOAPAction", &action)],
    )?;
    if !(200..300).contains(&st) {
        return Err(format!("HTTP {st}"));
    }
    let ip = xml_tag_value(&resp, "NewExternalIPAddress").ok_or("no NewExternalIPAddress")?;
    if ip.is_empty() || ip == "0.0.0.0" {
        return Err("empty external IP".into());
    }
    Ok(ip)
}

fn upnp_delete_mapping(lease: &UpnpLease) -> Result<(), String> {
    let soap = format!(
        "<?xml version=\"1.0\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
         <s:Body><u:DeletePortMapping xmlns:u=\"{}\">\
         <NewRemoteHost></NewRemoteHost>\
         <NewExternalPort>{}</NewExternalPort>\
         <NewProtocol>TCP</NewProtocol>\
         </u:DeletePortMapping></s:Body></s:Envelope>",
        lease.service_type, lease.external_port
    );
    let action = format!("\"{}#DeletePortMapping\"", lease.service_type);
    let _ = http_request(
        "POST",
        &lease.control_url,
        Some(&soap),
        &[("Content-Type", "text/xml; charset=\"utf-8\""), ("SOAPAction", &action)],
    )?;
    Ok(())
}

fn primary_local_ipv4() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_unspecified() => Some(v4.to_string()),
        _ => None,
    }
}

const ALLOWED_UPNP_SERVICES: [&str; 4] = [
    "urn:schemas-upnp-org:service:WANIPConnection:1",
    "urn:schemas-upnp-org:service:WANIPConnection:2",
    "urn:schemas-upnp-org:service:WANPPPConnection:1",
    "urn:schemas-upnp-org:service:WANPPPConnection:2",
];

fn is_private_lan_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_private() && !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() && !ip.is_broadcast() && !ip.is_multicast()
}

/// Extracts a literal IPv4 host from a plain `http://` URL (rejecting `https://`, userinfo `@`,
/// hostnames, IPv6, and control/whitespace chars) to prevent SSDP/UPnP SSRF.
fn http_url_ipv4(url: &str) -> Option<Ipv4Addr> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((h, p)) => {
            p.parse::<u16>().ok()?;
            h
        }
        None => authority,
    };
    host.parse::<Ipv4Addr>().ok()
}

fn upnp_discover_location() -> Result<String, String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    sock.set_read_timeout(Some(Duration::from_millis(900))).map_err(|e| e.to_string())?;
    let mcast = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
    for st in [
        "urn:schemas-upnp-org:service:WANIPConnection:1",
        "urn:schemas-upnp-org:service:WANIPConnection:2",
        "urn:schemas-upnp-org:service:WANPPPConnection:1",
        "urn:schemas-upnp-org:device:InternetGatewayDevice:1",
    ] {
        let req = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {st}\r\n\r\n"
        );
        let _ = sock.send_to(req.as_bytes(), mcast);
    }
    let mut buf = [0u8; 2048];
    let deadline = Instant::now() + Duration::from_millis(1400);
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, src)) => {
                // Only trust SSDP responses originating from a private RFC 1918 LAN IPv4 gateway,
                // and require LOCATION's host to match that exact responder IP (anti-SSRF).
                let IpAddr::V4(src_ip) = src.ip() else { continue };
                if !is_private_lan_ipv4(src_ip) {
                    continue;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("location")
                    {
                        let loc = v.trim();
                        if http_url_ipv4(loc) == Some(src_ip) {
                            return Ok(loc.to_string());
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }
    Err("no UPnP gateway responded".into())
}

fn parse_upnp_service(xml: &str) -> Option<(String, String)> {
    let mut rest = xml;
    while let Some(start) = rest.find("<service>") {
        rest = &rest[start + 9..];
        let end = rest.find("</service>")?;
        let block = &rest[..end];
        if let (Some(st), Some(ctrl)) = (xml_tag_value(block, "serviceType"), xml_tag_value(block, "controlURL"))
            && ALLOWED_UPNP_SERVICES.contains(&st.as_str())
            && !ctrl.is_empty()
            && !ctrl.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Some((st, ctrl));
        }
        rest = &rest[end + 10..];
    }
    None
}

fn xml_tag_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(xml[start..start + end].trim().to_string())
}

fn resolve_url(base: &str, rel: &str) -> Result<String, String> {
    let base = base.trim();
    let rel = rel.trim();
    if rel.is_empty() || rel.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("invalid UPnP controlURL".into());
    }
    let base_ip = http_url_ipv4(base).filter(|&ip| is_private_lan_ipv4(ip)).ok_or("UPnP base URL must target a private LAN IPv4")?;
    if rel.starts_with("https://") || rel.starts_with("//") {
        return Err("UPnP controlURL must stay on http:// gateway LAN IP".into());
    }
    if rel.starts_with("http://") {
        let rel_ip = http_url_ipv4(rel).ok_or("UPnP controlURL must use a literal IPv4 host")?;
        if rel_ip != base_ip {
            return Err("UPnP controlURL host mismatch (SSRF blocked)".into());
        }
        return Ok(rel.to_string());
    }
    let rest = base.strip_prefix("http://").ok_or("non-http UPnP URL")?;
    let authority = rest.split('/').next().ok_or("bad UPnP URL")?;
    if rel.starts_with('/') {
        Ok(format!("http://{authority}{rel}"))
    } else {
        Ok(format!("http://{authority}/{rel}"))
    }
}

// --- Zero-dependency HTTP/HTTPS client -------------------------------------------------------------

/// Performs an HTTP or HTTPS request with short timeouts.
/// - `http://`: pure-Rust `TcpStream` HTTP/1.1 client (works offline/localhost & everywhere).
/// - `https://`: invokes system `curl` (`curl.exe` on Windows with `CREATE_NO_WINDOW`) passing
///   the optional body over stdin so secrets never appear in command-line arguments.
pub fn http_request(method: &str, url: &str, body: Option<&str>, headers: &[(&str, &str)]) -> Result<(u16, String), String> {
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("invalid HTTP method".into());
    }
    let url = url.trim();
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("invalid characters in URL".into());
    }
    for &(k, v) in headers {
        validate_header(k, v)?;
    }
    if let Some(rest) = url.strip_prefix("http://") {
        http_plain(method, rest, body, headers)
    } else if url.starts_with("https://") {
        http_via_curl(method, url, body, headers)
    } else {
        Err("URL must start with http:// or https://".into())
    }
}

fn http_plain(method: &str, rest: &str, body: Option<&str>, headers: &[(&str, &str)]) -> Result<(u16, String), String> {
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = if let Some(bracket) = authority.strip_prefix('[') {
        let end = bracket.find(']').ok_or("bad IPv6 host")?;
        let h = &bracket[..end];
        let p = bracket[end + 1..].strip_prefix(':').and_then(|s| s.parse::<u16>().ok()).unwrap_or(80);
        (h.to_string(), p)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h.to_string(), p.parse::<u16>().map_err(|_| "bad port")?)
    } else {
        (authority.to_string(), 80)
    };
    let addr = format!("{host}:{port}")
        .to_socket_addrs()
        .map_err(|e| format!("{host}:{port}: {e}"))?
        .next()
        .ok_or("host resolved to no address")?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let body_bytes = body.unwrap_or("").as_bytes();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if body.is_some() {
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).map_err(|e| e.to_string())?;
    }
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    const MAX_RESP: usize = 512 * 1024;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len() + n > MAX_RESP {
                    return Err("HTTP response exceeded 512 KB cap".into());
                }
                raw.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("malformed HTTP response")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("missing HTTP status")?;
    let chunked = head.lines().any(|l| {
        l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked"))
    });
    let payload = &raw[split + 4..];
    let body_out = if chunked { decode_chunked(payload) } else { payload.to_vec() };
    Ok((status, String::from_utf8_lossy(&body_out).into_owned()))
}

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = data.windows(2).position(|w| w == b"\r\n") {
        let len_str = String::from_utf8_lossy(&data[..pos]);
        let hex = len_str.split(';').next().unwrap_or("").trim();
        let Ok(n) = usize::from_str_radix(hex, 16) else { break };
        data = &data[pos + 2..];
        if n == 0 || data.len() < n {
            break;
        }
        out.extend_from_slice(&data[..n]);
        data = &data[n..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}

fn http_via_curl(method: &str, url: &str, body: Option<&str>, headers: &[(&str, &str)]) -> Result<(u16, String), String> {
    use std::process::{Command, Stdio};
    const MAX_CURL_RESP: usize = 512 * 1024;
    let bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut cmd = Command::new(bin);
    cmd.args([
        "--silent",
        "--show-error",
        "--connect-timeout",
        "5",
        "--max-time",
        "8",
        "--max-filesize",
        "524288",
        "-X",
        method,
        "-w",
        "\n%{http_code}",
    ]);
    for (k, v) in headers {
        validate_header(k, v)?;
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    if body.is_some() {
        cmd.args(["--data-binary", "@-"]);
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.arg("--").arg(url).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("failed to run {bin}: {e}"))?;
    if let (Some(text), Some(mut stdin)) = (body, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
    }
    // Bound stdout read to prevent OOM if a hostile HTTPS directory streams chunked output
    // without a Content-Length header.
    let mut out_bytes = Vec::new();
    let mut truncated = false;
    if let Some(stdout) = child.stdout.take() {
        let mut limited = stdout.take((MAX_CURL_RESP + 65) as u64);
        let _ = limited.read_to_end(&mut out_bytes);
        if out_bytes.len() > MAX_CURL_RESP + 64 {
            truncated = true;
            let _ = child.kill();
        }
    }
    let mut err_bytes = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(4096).read_to_end(&mut err_bytes);
    }
    let _ = child.wait();
    if truncated {
        return Err("HTTPS response exceeded 512 KB cap".into());
    }
    let stdout = String::from_utf8_lossy(&out_bytes);
    let (resp_body, code_str) = stdout.rsplit_once('\n').unwrap_or(("", stdout.trim()));
    let status = code_str.trim().parse::<u16>().map_err(|_| {
        let err = String::from_utf8_lossy(&err_bytes);
        if err.trim().is_empty() { "HTTPS request failed".to_string() } else { err.trim().to_string() }
    })?;
    if status == 0 {
        let err = String::from_utf8_lossy(&err_bytes);
        return Err(err.trim().to_string());
    }
    Ok((status, resp_body.to_string()))
}

// --- Tiny zero-dependency JSON encoder / parser ----------------------------------------------------

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        let JsonVal::Obj(entries) = self else { return None };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn get_u64(&self, key: &str) -> Option<u64> {
        match self.get(key)? {
            JsonVal::Num(n) if *n >= 0.0 && n.is_finite() => Some(*n as u64),
            _ => None,
        }
    }
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn get_arr(&self, key: &str) -> Option<&[JsonVal]> {
        match self.get(key)? {
            JsonVal::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
}

pub fn parse_json(input: &str) -> Result<JsonVal, String> {
    let mut p = JsonParser { bytes: input.as_bytes(), pos: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.pos != p.bytes.len() {
        return Err("trailing data".into());
    }
    Ok(v)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn value(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 32 {
            return Err("nesting too deep".into());
        }
        self.ws();
        match self.peek().ok_or("unexpected EOF")? {
            b'"' => self.string().map(JsonVal::Str),
            b'{' => self.object(depth + 1),
            b'[' => self.array(depth + 1),
            b't' => self.lit(b"true", JsonVal::Bool(true)),
            b'f' => self.lit(b"false", JsonVal::Bool(false)),
            b'n' => self.lit(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.number(),
            c => Err(format!("unexpected byte {c:#x}")),
        }
    }
    fn lit(&mut self, want: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes[self.pos..].starts_with(want) {
            self.pos += want.len();
            Ok(val)
        } else {
            Err("invalid literal".into())
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("expected '\"'".into());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or("unterminated escape")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self.bytes.get(self.pos..self.pos + 4).ok_or("short \\u")?;
                            self.pos += 4;
                            let code = u32::from_str_radix(std::str::from_utf8(hex).map_err(|_| "bad \\u")?, 16).map_err(|_| "bad \\u")?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        _ => return Err("invalid escape".into()),
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'"' && self.bytes[self.pos] != b'\\' {
                        self.pos += 1;
                    }
                    let slice = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "invalid UTF-8")?;
                    out.push_str(slice);
                }
            }
        }
        Err("unterminated string".into())
    }
    fn number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "bad number")?;
        let n = s.parse::<f64>().map_err(|_| "bad number")?;
        Ok(JsonVal::Num(n))
    }
    fn array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut out = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(out));
        }
        loop {
            out.push(self.value(depth)?);
            self.ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err("expected ',' or ']'".into()),
            }
        }
    }
    fn object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut out = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(out));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return Err("expected ':'".into());
            }
            self.pos += 1;
            let val = self.value(depth)?;
            out.push((key, val));
            self.ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(out));
                }
                _ => return Err("expected ',' or '}'".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_and_escapes() {
        let s = format!("{{\"name\":{},\"players\":2,\"locked\":true,\"arr\":[1,\"a\\nb\"]}}", json_escape("Jack's \"Run\" \\ 001"));
        let v = parse_json(&s).unwrap();
        assert_eq!(v.get_str("name"), Some("Jack's \"Run\" \\ 001"));
        assert_eq!(v.get_u64("players"), Some(2));
        assert_eq!(v.get_bool("locked"), Some(true));
        assert_eq!(v.get_arr("arr").unwrap().len(), 2);
    }

    #[test]
    fn upnp_xml_extracts_wan_ip_service() {
        let xml = "<root><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service></serviceList></device></root>";
        assert_eq!(
            parse_upnp_service(xml),
            Some(("urn:schemas-upnp-org:service:WANIPConnection:1".into(), "/ctl/IPConn".into()))
        );
        assert_eq!(resolve_url("http://192.168.1.1:5000/rootDesc.xml", "/ctl/IPConn").unwrap(), "http://192.168.1.1:5000/ctl/IPConn");
    }

    #[test]
    fn http_header_crlf_and_upnp_ssrf_are_blocked() {
        // CRLF / NUL / control-char header and lobby token injection must fail before connecting.
        assert!(!is_valid_lobby_token(""));
        assert!(!is_valid_lobby_token("deadbeef\r\nX-Injected: 1"));
        assert!(!is_valid_lobby_token("not-hex-xyz"));
        assert!(is_valid_lobby_token("0123456789abcdefABCDEF"));
        assert!(directory_delete("http://127.0.0.1:9", 1, "abc\r\nHost: evil").is_err());
        assert!(http_request("GET", "http://127.0.0.1:9/", None, &[("X-Test", "ok\r\nEvil: 1")]).is_err());
        assert!(http_request("GET", "http://127.0.0.1:9/", None, &[("Bad:Key", "val")]).is_err());

        // UPnP SSRF: reject loopback, link-local metadata, external hosts, https://, //, and userinfo.
        assert!(resolve_url("http://127.0.0.1:5000/desc.xml", "/ctl").is_err());
        assert!(resolve_url("http://169.254.169.254/latest", "/meta-data").is_err());
        assert!(resolve_url("http://192.168.1.1:5000/desc.xml", "https://evil.example/ctl").is_err());
        assert!(resolve_url("http://192.168.1.1:5000/desc.xml", "http://127.0.0.1:8080/admin").is_err());
        assert!(resolve_url("http://192.168.1.1:5000/desc.xml", "http://192.168.1.2:5000/ctl").is_err());
        assert!(resolve_url("http://192.168.1.1:5000/desc.xml", "//127.0.0.1/ctl").is_err());
        assert_eq!(http_url_ipv4("http://192.168.1.1@127.0.0.1/desc.xml"), None);

        // UPnP SOAP/XML injection in serviceType must be rejected by strict allowlist.
        let evil_xml = "<service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1\"/><evil/></serviceType><controlURL>/ctl</controlURL></service>";
        assert_eq!(parse_upnp_service(evil_xml), None);
    }

    #[test]
    fn lobby_row_formats_status_badges() {
        let l = DiscoveredLobby {
            lobby_id: 1,
            source: LobbySource::Online,
            address: "1.2.3.4:5121".into(),
            lobby_name: "Dark Side Co-op".into(),
            host_name: "Exile".into(),
            module: "001ebo".into(),
            players: 1,
            max_players: 3,
            has_password: true,
            hotjoin: true,
            fingerprint: 0xabcd,
            build: "0.1.0".into(),
            protocol: wire::PROTOCOL,
            last_seen: Instant::now(),
        };
        assert_eq!(l.list_row(0xabcd), "[NET] Dark Side Co-op | 001ebo | 1/3 | LOCK");
        assert_eq!(l.list_row(0x1234), "[NET] Dark Side Co-op | 001ebo | 1/3 | LOCK MODS!");
    }

    #[test]
    fn lan_announcer_and_browser_scanner_discover_loopback() {
        let state = HostLobbyState {
            lobby_id: 0x51a7_c009_0000_0042,
            tcp_port: 5197,
            lobby_name: "Loopback Test Run".into(),
            host_name: "Exile".into(),
            module: "001ebo".into(),
            players: 1,
            max_players: 3,
            has_password: true,
            hotjoin: true,
            fingerprint: 0x1234_5678,
            build: "test".into(),
            public_lobby: false,
            upnp: false,
            directory_url: String::new(),
        };
        let announcer = HostAnnouncer::start(state);
        // Give the host thread a brief moment to bind UDP 5122 before the scanner queries.
        std::thread::sleep(Duration::from_millis(80));
        let scanner = BrowserScanner::start(String::new());

        let mut found = None;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let snap = scanner.snapshot();
            if let Some(l) = snap.lobbies.into_iter().find(|l| l.lobby_id == 0x51a7_c009_0000_0042) {
                found = Some(l);
                break;
            }
            scanner.refresh();
            std::thread::sleep(Duration::from_millis(60));
        }
        let l = found.expect("BrowserScanner must discover loopback HostAnnouncer via LAN UDP");
        assert_eq!(l.source, LobbySource::Lan);
        assert_eq!(l.lobby_name, "Loopback Test Run");
        assert_eq!(l.host_name, "Exile");
        assert_eq!(l.module, "001ebo");
        assert_eq!(l.players, 1);
        assert_eq!(l.max_players, 3);
        assert!(l.has_password);
        assert!(l.hotjoin);

        // Live state update (hotjoin locked + player count 2 + area transition) propagates on next refresh.
        announcer.update(|s| {
            s.module = "003ebo".into();
            s.players = 2;
            s.hotjoin = false;
        });
        let mut updated = None;
        let deadline2 = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline2 {
            scanner.refresh();
            std::thread::sleep(Duration::from_millis(70));
            let snap = scanner.snapshot();
            if let Some(l) = snap.lobbies.into_iter().find(|l| l.lobby_id == 0x51a7_c009_0000_0042 && !l.hotjoin && l.players == 2) {
                updated = Some(l);
                break;
            }
        }
        let u = updated.expect("Live announcer update must propagate to BrowserScanner");
        assert_eq!(u.module, "003ebo");
        assert_eq!(u.players, 2);
        assert!(!u.hotjoin);
        drop(scanner);
        drop(announcer);
    }
}
