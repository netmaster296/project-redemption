//! Co-op: two players in one game, each in their own engine, over the network.
//!
//! This is "replica co-op", the model the old in-process DLL proved, rebuilt on the standalone
//! engine:
//!
//! - **The host** plays as usual. Its simulation is the only one that decides anything (AI,
//!   scripts, combat, doors). It listens on a TCP port; a guest that connects first downloads the
//!   host's game as a save (the host writes a save of the moment and streams it), then reconnects
//!   to play and is given one of the host's party members to drive.
//! - **The guest** loads that save and runs it *passively*: its simulation takes paused frames
//!   (no AI, no scripts, no combat rounds), and the host's creatures, doors and fights are copied
//!   in as the host sends them ("the replica"), so the guest's own renderer draws the host's game.
//!   The guest's keys and clicks drive its party member locally; its moves and its client messages
//!   (attack, open, use...) go to the host, which applies them to that creature.
//!
//! The wire format is `tsl_session::coop` (frames, save stream); the transport is
//! `tsl_session::tcp::TcpTransport`. The session is one per process, kept in a thread local: the
//! game's PlayUi is rebuilt when a save is loaded, the session outlives it.
//!
//! What v1 leaves out (each said in the game when it happens): conversations play on the host's
//! screen only; only the host changes areas (the guest's game then reconnects in the new area by
//! itself when started from the menu); triggers fire for the host's character only.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::Vec3;
use tsl_net::ids::{ClientId, PlayerId, ServerId};
use tsl_render::window::Play;
use tsl_session::coop::{self as wire, Frame, JoinKind};
use tsl_session::tcp::{TcpConfig, TcpTransport};
use tsl_session::transport::{Event, Transport};
use tsl_sim::Thing;
use tsl_world::ObjectId;

use crate::playsim::PlaySim;

/// The game process's exit code that asks the menu to join the host again at once (the host
/// changed areas).
pub const REJOIN_EXIT: i32 = 4;
/// The follow action (a party member walking after the leader).
const FOLLOW_ACTION: u32 = 0x3d;
/// k_inc_generic's SW_FLAG_AI_OFF (the party AI leaves a creature with it alone).
const AI_OFF_LOCAL: i32 = 87;
/// Replica frames a second.
const REPLICA_HZ: f32 = 15.0;
/// Guest move frames a second (at most; a guest standing still sends one a second).
const MOVE_HZ: f32 = 20.0;
/// The save stream's piece size.
const SAVE_CHUNK: usize = 256 * 1024;
/// Finite per-peer outbox cap (128 MiB: covers full save streams + replica traffic without unbounded OOM).
const MAX_OUTBOX_BYTES: usize = 128 * 1024 * 1024;
/// Failed password attempts per IP before temporary lockout.
const MAX_AUTH_FAILURES: u32 = 5;
const AUTH_LOCKOUT: Duration = Duration::from_secs(30);
/// How long a guest waits for a host that does not answer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
/// How long a download may go without a byte.
const STALL_TIMEOUT: Duration = Duration::from_secs(45);

/// Default public community Master Lobby Directory (Cloudflare Worker, 45s TTL JSON phonebook).
/// Game traffic remains 100% peer-to-peer over TCP `5121`; players can toggle LAN Only, set a
/// password, or replace this URL with a self-hosted `redemption-lobby` instance at any time.
pub const DEFAULT_DIRECTORY_URL: &str = "https://redemption-lobby.project-redemption.workers.dev";

/// Configuration for hosting a co-op lobby.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostConfig {
    pub port: u16,
    pub lobby_name: String,
    pub password: String,
    pub hotjoin: bool,
    pub public_lobby: bool,
    pub upnp: bool,
    pub directory_url: String,
    pub max_players: u8,
}

impl Default for HostConfig {
    fn default() -> HostConfig {
        HostConfig {
            port: wire::DEFAULT_PORT,
            lobby_name: String::new(),
            password: String::new(),
            hotjoin: true,
            public_lobby: true,
            upnp: true,
            directory_url: DEFAULT_DIRECTORY_URL.to_string(),
            max_players: 3,
        }
    }
}

/// How the process takes part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Listen on this port with lobby/browser settings.
    Host(HostConfig),
    /// Play in the game of the host at this address (`host:port`), with an optional custom
    /// character `.bic` used when the host has no free companion yet, and optional lobby password.
    Guest { address: String, bic: Option<PathBuf>, password: String },
}

/// Where co-op keeps its files: `%LOCALAPPDATA%\ProjectRedemption\coop`.
pub fn coop_dir() -> PathBuf {
    let saves = crate::default_user_saves_dir();
    saves.parent().map(Path::to_path_buf).unwrap_or(saves).join("coop")
}

/// The saves folder a guest's game uses (its own saves never land among the player's).
pub fn guest_saves_dir() -> PathBuf {
    coop_dir().join("guest_saves")
}

/// The guest's saved CharGen character (`.bic`), spawned as an extra party member whenever a
/// host has no free companion yet (e.g. a brand-new game on the Ebon Hawk or Peragus).
pub fn guest_bic_path() -> PathBuf {
    coop_dir().join("guest.bic")
}

/// Reads the display name (`FirstName` + optional `LastName`) from a CharGen `.bic` file.
pub fn guest_character_name(path: &Path) -> Option<String> {
    use tsl_world::gff::Reader;
    let bytes = std::fs::read(path).ok()?;
    let f = tsl_world::gff::File::new(&bytes)?;
    let top = f.top_level().unwrap_or(0);
    let text = |label: &[u8]| {
        f.loc_string(top, label)
            .2
            .into_iter()
            .next()
            .map(|(_, s)| String::from_utf8_lossy(&s).trim().to_string())
            .unwrap_or_default()
    };
    let first = text(b"FirstName");
    let last = text(b"LastName");
    let full = if !first.is_empty() && !last.is_empty() {
        format!("{first} {last}")
    } else if !first.is_empty() {
        first
    } else {
        last
    };
    (!full.is_empty()).then_some(full)
}

/// `host` or `host:port`, the default port added when none is given.
pub fn normalize_address(text: &str) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("no host address".into());
    }
    let with_port = if t.parse::<SocketAddr>().is_ok() || t.rsplit_once(':').is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok()) {
        t.to_string()
    } else if t.contains(':') && !t.starts_with('[') {
        // A bare IPv6 address.
        format!("[{t}]:{}", wire::DEFAULT_PORT)
    } else {
        format!("{t}:{}", wire::DEFAULT_PORT)
    };
    with_port.to_socket_addrs().map_err(|e| format!("{with_port}: {e}"))?.next().ok_or(format!("{with_port}: no address"))?;
    Ok(with_port)
}

/// The engine build both sides print and compare.
pub fn build() -> String {
    format!("redemption {} (coop protocol {})", env!("CARGO_PKG_VERSION"), wire::PROTOCOL)
}

/// The player's name: the preference, else the Windows user name.
pub fn default_name() -> String {
    let prefs = Prefs::load();
    if !prefs.name.trim().is_empty() {
        return prefs.name.trim().to_string();
    }
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "Player".into())
}

// --- the game files both sides must share ------------------------------------------------------------

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// A digest of what decides the game both engines run: dialog.tlk and chitin.key's sizes, the
/// modules folder, and the gameplay files of Override (templates, scripts, dialogues, tables,
/// areas; textures, models and sounds are left out: a different texture pack is harmless).
/// Names and sizes only: reading every file would take seconds on a TSLRCM install.
pub fn fingerprint(game: &Path) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for f in ["dialog.tlk", "chitin.key"] {
        let len = std::fs::metadata(game.join(f)).map_or(0, |m| m.len());
        fnv(&mut h, f.as_bytes());
        fnv(&mut h, &len.to_le_bytes());
    }
    const GAMEPLAY: [&str; 14] = ["2da", "utc", "uti", "utp", "utd", "ute", "utm", "utt", "dlg", "ncs", "git", "are", "ifo", "jrl"];
    for (dir, all) in [("modules", true), ("override", false), ("Override", false)] {
        let Ok(rd) = std::fs::read_dir(game.join(dir)) else { continue };
        let mut entries: Vec<(String, u64)> = rd
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                let ext = name.rsplit_once('.').map(|(_, x)| x.to_string()).unwrap_or_default();
                (all || GAMEPLAY.contains(&ext.as_str())).then(|| (name, e.metadata().map_or(0, |m| m.len())))
            })
            .collect();
        entries.sort();
        entries.dedup();
        for (name, len) in entries {
            fnv(&mut h, name.as_bytes());
            fnv(&mut h, &len.to_le_bytes());
        }
    }
    h
}

// --- preferences -------------------------------------------------------------------------------------

/// What the menu's Co-op screens remember (`coop\coop.ini`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub lobby_name: String,
    pub host_password: String,
    pub hotjoin: bool,
    pub public_lobby: bool,
    pub upnp: bool,
    pub directory_url: String,
    pub max_players: u8,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            name: String::new(),
            address: String::new(),
            port: wire::DEFAULT_PORT,
            lobby_name: String::new(),
            host_password: String::new(),
            hotjoin: true,
            public_lobby: true,
            upnp: true,
            directory_url: DEFAULT_DIRECTORY_URL.to_string(),
            max_players: 3,
        }
    }
}

impl Prefs {
    pub fn path() -> PathBuf {
        coop_dir().join("coop.ini")
    }

    pub fn load() -> Prefs {
        let mut p = Prefs::default();
        let Ok(text) = std::fs::read_to_string(Self::path()) else { return p };
        let parse_bool = |v: &str, fallback: bool| match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => fallback,
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim().to_ascii_lowercase().as_str() {
                "name" => p.name = v.trim().to_string(),
                "address" => p.address = v.trim().to_string(),
                "port" => p.port = v.trim().parse().unwrap_or(wire::DEFAULT_PORT),
                "lobby_name" => p.lobby_name = v.trim().to_string(),
                "host_password" => p.host_password = v.trim().to_string(),
                "hotjoin" => p.hotjoin = parse_bool(v, true),
                "public_lobby" => p.public_lobby = parse_bool(v, true),
                "upnp" => p.upnp = parse_bool(v, true),
                "directory_url" => p.directory_url = v.trim().to_string(),
                "max_players" => p.max_players = v.trim().parse::<u8>().unwrap_or(3).clamp(2, 4),
                _ => {}
            }
        }
        p
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = format!(
            "[Co-op]\nname={}\naddress={}\nport={}\nlobby_name={}\nhost_password={}\nhotjoin={}\npublic_lobby={}\nupnp={}\ndirectory_url={}\nmax_players={}\n",
            self.name,
            self.address,
            self.port,
            self.lobby_name,
            self.host_password,
            u8::from(self.hotjoin),
            u8::from(self.public_lobby),
            u8::from(self.upnp),
            self.directory_url,
            self.max_players.clamp(2, 4),
        );
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Builds a [`HostConfig`] from these saved preferences.
    pub fn host_config(&self) -> HostConfig {
        let player = if self.name.trim().is_empty() { default_name() } else { self.name.trim().to_string() };
        let lobby_name = if self.lobby_name.trim().is_empty() {
            format!("{player}'s Game")
        } else {
            self.lobby_name.trim().to_string()
        };
        HostConfig {
            port: self.port,
            lobby_name,
            password: self.host_password.clone(),
            hotjoin: self.hotjoin,
            public_lobby: self.public_lobby,
            upnp: self.upnp,
            directory_url: self.directory_url.trim().to_string(),
            max_players: self.max_players.clamp(2, 4),
        }
    }
}

/// The addresses a friend can use to reach this PC: the LAN ones (and a VPN's, Tailscale's
/// 100.x), from `ipconfig`; the primary route's first.
pub fn local_addresses() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0")
        && s.connect("8.8.8.8:80").is_ok()
        && let Ok(a) = s.local_addr()
        && !a.ip().is_loopback()
        && !a.ip().is_unspecified()
    {
        out.push(a.ip().to_string());
    }
    #[cfg(windows)]
    if let Ok(o) = std::process::Command::new("ipconfig").output() {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let l = line.trim();
            if l.starts_with("IPv4") || l.starts_with("IP Address") {
                if let Some((_, ip)) = l.rsplit_once(':') {
                    let ip = ip.trim().trim_end_matches("(Preferred)").trim().to_string();
                    if ip.parse::<std::net::Ipv4Addr>().is_ok_and(|a| !a.is_loopback() && !a.is_link_local()) && !out.contains(&ip) {
                        out.push(ip);
                    }
                }
            }
        }
    }
    out
}

// --- the guest's download (blocking: the menu's thread, or the game before its window) -------------

/// What a download reports as it goes.
pub type Progress<'a> = &'a dyn Fn(&str);

/// What [`download`] brought back from the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloaded {
    pub save: PathBuf,
    /// Free companions currently in the host's party in this area (0 = guest needs a custom
    /// character `.bic` to join as an extra party member until a companion joins).
    pub free_companions: u8,
    pub module: String,
    pub host_name: String,
}

/// Connects to the host, asks for its game, and writes the save it streams into the co-op
/// folder. Returns the save folder and whether the host has a free companion.
pub fn download(game: &Path, address: &str, name: &str, password: &str, progress: Progress) -> Result<Downloaded, String> {
    let address = normalize_address(address)?;
    let hello = wire::encode(&Frame::Hello(wire::Hello {
        protocol: wire::PROTOCOL,
        join: JoinKind::Download,
        name: name.to_string(),
        build: build(),
        fingerprint: fingerprint(game),
        password_hash: wire::password_hash(password),
        bic: Vec::new(),
    }));
    progress(&format!("Connecting to {address}..."));
    let log: tsl_session::tcp::Log = Arc::new(|line: &str| println!("coop: {line}"));
    let mut t = TcpTransport::guest(address.clone(), Box::new(move || vec![hello]), None, TcpConfig { log: Some(log), outbox_limit: MAX_OUTBOX_BYTES, ..TcpConfig::default() }).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut connected = false;
    let mut last_byte = Instant::now();
    let mut receiver = wire_receiver();
    let mut host_name = String::from("the host");
    let mut module = String::new();
    let mut free_companions = 0u8;
    let mut events = Vec::new();
    let mut said = 0u64;
    loop {
        events.clear();
        t.poll(&mut events);
        for e in events.drain(..) {
            match e {
                Event::Connected { peer, .. } => {
                    connected = true;
                    last_byte = Instant::now();
                    progress(&format!("Connected to {peer}. Waiting for the host..."));
                }
                Event::Frame { frame, .. } => {
                    last_byte = Instant::now();
                    if wire::is_coop(&frame) {
                        match wire::decode(&frame) {
                            Ok(Frame::Verdict(v)) if !v.ok => return Err(v.text),
                            Ok(Frame::Verdict(v)) => {
                                host_name = v.host_name.clone();
                                module = v.module.clone();
                                free_companions = v.free_companions;
                                progress(&format!("{} accepted you ({}). Receiving the game...", v.host_name, v.module));
                            }
                            Ok(Frame::Bye(why)) => return Err(why),
                            Ok(_) => {}
                            Err(e) => return Err(format!("the host sent a frame this build can't read ({e}): are you both on the same version?")),
                        }
                        continue;
                    }
                    receiver.frame(&frame)?;
                    if receiver.announced > 0 && receiver.received / (256 * 1024) != said {
                        said = receiver.received / (256 * 1024);
                        progress(&format!("Receiving the game from {host_name}: {}%", receiver.received * 100 / receiver.announced.max(1)));
                    }
                    if receiver.done.is_some() {
                        static DL_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                        let seq = DL_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let base = coop_dir().join("guest_join");
                        let stage = base.join(format!("staging_{}_{seq}", std::process::id()));
                        let dir = base.join("000000 - COOP");
                        let _ = std::fs::remove_dir_all(&stage);
                        std::fs::create_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
                        for (file, bytes, _) in receiver.files() {
                            std::fs::write(stage.join(file), bytes).map_err(|e| format!("{file}: {e}"))?;
                        }
                        let _ = std::fs::remove_dir_all(&dir);
                        if std::fs::rename(&stage, &dir).is_err() {
                            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                            for (file, bytes, _) in receiver.files() {
                                std::fs::write(dir.join(file), bytes).map_err(|e| format!("{file}: {e}"))?;
                            }
                            let _ = std::fs::remove_dir_all(&stage);
                        }
                        progress(&format!("Received {} files ({} KB). Starting...", receiver.files().len(), receiver.received / 1024));
                        return Ok(Downloaded { save: dir, free_companions, module, host_name });
                    }
                }
                Event::Closed { reason, .. } => return Err(format!("the host closed the connection ({reason:?})")),
            }
        }
        if !connected && started.elapsed() > CONNECT_TIMEOUT {
            return Err(format!("no answer from {address}: is the host's game running with co-op hosting on, the port open in its firewall (TCP {}), and the address right?", address.rsplit(':').next().unwrap_or("5121")));
        }
        if connected && last_byte.elapsed() > STALL_TIMEOUT {
            return Err("the host stopped sending".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wire_receiver() -> wire::SaveReceiver {
    wire::SaveReceiver::default()
}

// --- the session ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Host,
    Guest,
}

/// One connected guest, on the host.
struct Guest {
    player: PlayerId,
    /// Remote peer IP (without ephemeral port) for auth rate-limiting.
    peer_ip: String,
    name: String,
    /// What the hello asked for (None: no hello yet).
    join: Option<JoinKind>,
    /// The creature it plays (a play connection, accepted).
    creature: Option<u32>,
    /// True when accepted into the live session as a spectator (e.g. during a canonical solo
    /// section such as 001ebo T3-M4, 103per T3, 303/304nar, 902mal Remote, or after host swaps).
    spectating: bool,
    /// True when `creature` is a temporary custom CharGen character spawned because no party
    /// companion was free yet; automatically hands over when a real companion joins the party.
    is_custom: bool,
    last_move: Option<wire::GuestMove>,
    /// The last move applied (its seq).
    applied: u32,
    inputs: Vec<Vec<u8>>,
    /// Creature ids this guest has (its save's, then those announced).
    known: HashSet<u32>,
}

impl Guest {
    fn in_game(&self) -> bool {
        self.creature.is_some() || self.spectating
    }
}

struct Session {
    role: Role,
    name: String,
    game: PathBuf,
    transport: TcpTransport,
    events: Vec<Event>,
    notices: Vec<String>,
    /// The viewer's pause as the last frame had it, and a toggle owed to the viewer.
    viewer_paused: Option<bool>,
    remote_pause: Option<bool>,
    toggle_owed: bool,
    // host
    guests: Vec<Guest>,
    /// Lowercase names of guests already admitted to this host session; exempt from `!hotjoin`
    /// so locking hotjoin (F8) never bans existing co-op partners on the next area transition.
    admitted_guests: HashSet<String>,
    /// Per-IP failed password attempts `(count, last_attempt)` for brute-force lockout.
    auth_failures: HashMap<String, (u32, Instant)>,
    replica_clock: f32,
    handoff_clock: f32,
    tick: u32,
    combat: wire::Combat,
    /// Raw `.bic` bytes of spawned custom guest creatures by host object id, so any guest
    /// receiving a `Spawn` for that creature spawns the exact same character.
    custom_bics: HashMap<u32, Vec<u8>>,
    password_hash: [u8; 32],
    has_password: bool,
    hotjoin: bool,
    max_players: u8,
    announcer: Option<crate::coop_net::HostAnnouncer>,
    last_announced_module: String,
    last_announced_players: u8,
    // guest
    connected: bool,
    assigned: Option<u32>,
    host_creature: u32,
    host_name: String,
    /// Host id to guest id, where they differ (a creature the guest made itself).
    map: HashMap<u32, u32>,
    move_clock: f32,
    since_heartbeat: f32,
    seq: u32,
    last_sent: Option<(Vec3, f32)>,
    moved_at: Option<Instant>,
    exit_at: Option<(Instant, i32)>,
    /// For the status line every few seconds: replicas taken, moves applied, when last said.
    replicas: u32,
    moves: u32,
    status_at: Option<Instant>,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    SESSION.with(|s| s.borrow_mut().as_mut().map(f))
}

pub fn active() -> bool {
    SESSION.with(|s| s.borrow().is_some())
}

pub fn is_guest() -> bool {
    SESSION.with(|s| s.borrow().as_ref().is_some_and(|s| s.role == Role::Guest))
}

pub fn is_host() -> bool {
    SESSION.with(|s| s.borrow().as_ref().is_some_and(|s| s.role == Role::Host))
}

/// The lines for the player's screen since the last call.
pub fn take_notices() -> Vec<String> {
    with(|s| std::mem::take(&mut s.notices)).unwrap_or_default()
}

/// Cleanly stops the active co-op session (unannouncing from master directory & removing UPnP mapping).
pub fn shutdown() {
    SESSION.with(|s| *s.borrow_mut() = None);
}

/// Toggles hotjoin on a live host (`F8`), returning the new state (`Some(true)` = Open,
/// `Some(false)` = Locked) or `None` when not hosting.
pub fn toggle_hotjoin() -> Option<bool> {
    with(|s| {
        if s.role != Role::Host {
            return None;
        }
        s.hotjoin = !s.hotjoin;
        let on = s.hotjoin;
        if let Some(ann) = &s.announcer {
            ann.update(|st| st.hotjoin = on);
        }
        s.notice(if on {
            "Co-op hotjoin OPEN — friends can join your live game.".into()
        } else {
            "Co-op hotjoin LOCKED — new players cannot join.".into()
        });
        Some(on)
    })
    .flatten()
}

/// Starts the session: the host's listener or the guest's play connection.
pub fn start(launch: &Launch, name: &str, game: &Path) -> Result<(), String> {
    let log: tsl_session::tcp::Log = Arc::new(|line: &str| println!("coop: {line}"));
    let config = TcpConfig { log: Some(log), outbox_limit: MAX_OUTBOX_BYTES, ..TcpConfig::default() };
    let mut password_hash = [0u8; 32];
    let mut has_password = false;
    let mut hotjoin = true;
    let mut max_players = 3u8;
    let mut announcer = None;
    let (role, transport, notice) = match launch {
        Launch::Host(cfg) => {
            let port = cfg.port;
            let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("co-op: can't listen on TCP port {port}: {e} (is another game hosting on it?)"))?;
            let max_guests = u32::from(cfg.max_players.clamp(2, 4).saturating_sub(1)).max(1) + 2;
            let t = TcpTransport::host(listener, Arc::new(move || max_guests), config).map_err(|e| e.to_string())?;
            has_password = !cfg.password.is_empty();
            password_hash = wire::password_hash(&cfg.password);
            hotjoin = cfg.hotjoin;
            max_players = cfg.max_players.clamp(2, 4);
            let lobby_name = if cfg.lobby_name.trim().is_empty() {
                format!("{name}'s Game")
            } else {
                cfg.lobby_name.trim().to_string()
            };
            let lobby_id = crate::coop_net::new_lobby_id(&format!("{name}:{lobby_name}:{port}"));
            let lobby_state = crate::coop_net::HostLobbyState {
                lobby_id,
                tcp_port: port,
                lobby_name: lobby_name.clone(),
                host_name: name.to_string(),
                module: String::new(),
                players: 1,
                max_players,
                has_password,
                hotjoin,
                fingerprint: fingerprint(game),
                build: build(),
                public_lobby: cfg.public_lobby,
                upnp: cfg.upnp,
                directory_url: cfg.directory_url.trim().to_string(),
            };
            announcer = Some(crate::coop_net::HostAnnouncer::start(lobby_state));
            let addrs = local_addresses();
            let flags = format!(
                "{}, hotjoin {}, F8 to toggle",
                if has_password { "password protected" } else { "open lobby" },
                if hotjoin { "ON" } else { "LOCKED" }
            );
            let line = format!(
                "Hosting \"{lobby_name}\" on port {port} ({flags}). Join: {}",
                if addrs.is_empty() { format!("<your IP>:{port}") } else { addrs.iter().map(|a| format!("{a}:{port}")).collect::<Vec<_>>().join("  or  ") }
            );
            println!("coop: {line}");
            (Role::Host, t, line)
        }
        Launch::Guest { address, bic, password } => {
            let address = normalize_address(address)?;
            let bic_bytes = match bic {
                Some(path) => match std::fs::read(path) {
                    Ok(bytes) if bytes.len() <= wire::MAX_BIC => {
                        println!("coop: loaded guest character {} ({} bytes)", path.display(), bytes.len());
                        bytes
                    }
                    Ok(bytes) => {
                        println!("coop: ignoring oversized guest character {} ({} bytes)", path.display(), bytes.len());
                        Vec::new()
                    }
                    Err(e) => {
                        println!("coop: could not read guest character {}: {e}", path.display());
                        Vec::new()
                    }
                },
                None => Vec::new(),
            };
            let hello = wire::encode(&Frame::Hello(wire::Hello {
                protocol: wire::PROTOCOL,
                join: JoinKind::Play,
                name: name.to_string(),
                build: build(),
                fingerprint: fingerprint(game),
                password_hash: wire::password_hash(password),
                bic: bic_bytes,
            }));
            let t = TcpTransport::guest(address.clone(), Box::new(move || vec![hello]), None, config).map_err(|e| e.to_string())?;
            println!("coop: joining {address} as {name}");
            (Role::Guest, t, format!("Joining {address}..."))
        }
    };
    let session = Session {
        role,
        name: name.to_string(),
        game: game.to_path_buf(),
        transport,
        events: Vec::new(),
        notices: vec![notice],
        viewer_paused: None,
        remote_pause: None,
        toggle_owed: false,
        guests: Vec::new(),
        admitted_guests: HashSet::new(),
        auth_failures: HashMap::new(),
        replica_clock: 0.0,
        handoff_clock: 0.0,
        tick: 0,
        combat: wire::Combat::default(),
        custom_bics: HashMap::new(),
        password_hash,
        has_password,
        hotjoin,
        max_players,
        announcer,
        last_announced_module: String::new(),
        last_announced_players: 1,
        connected: false,
        assigned: None,
        host_creature: tsl_nwscript::commands::INVALID,
        host_name: String::new(),
        map: HashMap::new(),
        move_clock: 0.0,
        since_heartbeat: 0.0,
        seq: 0,
        last_sent: None,
        moved_at: None,
        exit_at: None,
        replicas: 0,
        moves: 0,
        status_at: None,
    };
    SESSION.with(|s| *s.borrow_mut() = Some(session));
    Ok(())
}

impl Session {
    fn send(&mut self, to: PlayerId, frame: &Frame) {
        if let Err(e) = self.transport.send(to, wire::encode(frame)) {
            println!("coop: a frame to {to:?} not sent: {e:?}");
        }
    }

    fn broadcast_playing(&mut self, frame: &Frame) {
        let bytes = wire::encode(frame);
        let to: Vec<PlayerId> = self.guests.iter().filter(|g| g.in_game()).map(|g| g.player).collect();
        for p in to {
            let _ = self.transport.send(p, bytes.clone());
        }
    }

    fn notice(&mut self, line: String) {
        println!("coop: {line}");
        self.notices.push(line);
    }

    /// The host id of a guest-side id (the reverse of `map`).
    fn host_id(&self, guest: u32) -> u32 {
        self.map.iter().find(|(_, g)| **g == guest).map_or(guest, |(h, _)| *h)
    }

    /// The guest-side id of a host id.
    fn guest_id(&self, host: u32) -> u32 {
        self.map.get(&host).copied().unwrap_or(host)
    }
}

// --- the pause ------------------------------------------------------------------------------------

/// The viewer's pause this frame (PlayUi's `pause_state`): a change the player made is sent to
/// the others; a change the others asked for and the viewer took is acknowledged.
pub fn viewer_pause_state(paused: bool) {
    with(|s| {
        let before = s.viewer_paused.replace(paused);
        if before.is_none() || before == Some(paused) {
            return;
        }
        if s.remote_pause == Some(paused) {
            // Ours carried out: nothing to send back.
            s.remote_pause = None;
            return;
        }
        s.remote_pause = None;
        let f = Frame::Pause(paused);
        match s.role {
            Role::Host => s.broadcast_playing(&f),
            Role::Guest if s.connected => s.send(PlayerId::HOST, &f),
            Role::Guest => {}
        }
    });
}

/// A toggle of the viewer's pause the others asked for (PlayUi's `take_pause_toggle`).
pub fn take_pause_toggle() -> bool {
    with(|s| std::mem::take(&mut s.toggle_owed)).unwrap_or(false)
}

fn remote_pause(s: &mut Session, on: bool, who: &str) {
    if s.viewer_paused == Some(on) {
        return;
    }
    s.remote_pause = Some(on);
    s.toggle_owed = true;
    s.notice(format!("{who} {} the game", if on { "paused" } else { "unpaused" }));
}

// --- each frame -----------------------------------------------------------------------------------

/// The frame's start (PlayUi::frame, before the simulation): what arrived is handled.
pub fn frame_begin(sim: &mut PlaySim, play: Option<&Play>, dt: f32) {
    SESSION.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(s) = borrow.as_mut() else { return };
        s.events.clear();
        let mut events = std::mem::take(&mut s.events);
        s.transport.poll(&mut events);
        match s.role {
            Role::Host => {
                host_events(s, sim, play, &mut events);
                // Keep the LAN beacon & Public Directory heartbeat synced with live module/players.
                let module = sim.runner.server.module.name.to_ascii_lowercase();
                let players = (1 + s.guests.iter().filter(|g| g.in_game()).count()).min(255) as u8;
                if let Some(ann) = &s.announcer {
                    if module != s.last_announced_module || players != s.last_announced_players {
                        s.last_announced_module = module.clone();
                        s.last_announced_players = players;
                        ann.update(|st| {
                            st.module = module;
                            st.players = players;
                        });
                    }
                    for msg in ann.take_messages() {
                        s.notices.push(msg);
                    }
                }
            }
            Role::Guest => guest_events(s, sim, &mut events),
        }
        s.events = events;
        match s.role {
            Role::Host => host_apply_moves(s, sim),
            Role::Guest => guest_send_move(s, sim, play, dt),
        }
        if s.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
            s.status_at = Some(Instant::now());
            status_line(s, sim);
        }
        if let Some((at, code)) = s.exit_at
            && Instant::now() >= at
        {
            println!("coop: leaving the game (exit code {code})");
            std::process::exit(code);
        }
    });
}

fn status_line(s: &Session, sim: &PlaySim) {
    let at = |id: u32| sim.runner.creature_of(id).map(|c| c.data.object.position()).map_or("-".to_string(), |p| format!("{:.2},{:.2}", p[0], p[1]));
    match s.role {
        Role::Host => {
            for g in s.guests.iter().filter(|g| g.creature.is_some()) {
                let c = g.creature.unwrap_or(0);
                println!("coop: status: {} drives {c:#x} at {} (moves applied {}, last seq {}, busy {}), host pc {:#x} at {}", g.name, at(c), s.moves, g.applied, busy(sim, c), sim.pc, at(sim.pc));
            }
        }
        Role::Guest => {
            let own = s.assigned.unwrap_or(0);
            println!("coop: status: own {own:#x} at {}, host pc {:#x} at {}, {} replicas taken, {} ids paired differently, sent seq {}", at(own), s.host_creature, at(s.host_creature), s.replicas, s.map.len(), s.seq);
        }
    }
}

/// Inside PlaySim::frame, after the simulation's frame and before the scene mirrors it: the
/// host's fight is copied out for the guests, the guests' creatures put back where they drive
/// them, and the replica sent on its clock.
pub fn after_runner_frame(sim: &mut PlaySim, dt: f32) {
    SESSION.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(s) = borrow.as_mut() else { return };
        if s.role != Role::Host {
            return;
        }
        let playing = s.guests.iter().any(|g| g.in_game());
        if !playing {
            return;
        }
        // Reconcile solo-section deletions (`SwitchPlayerCharacter`, `RemovePartyMember`) and
        // host leader swaps (`Tab` / `SetPartyLeader`) BEFORE placing guest creatures so we never
        // fight over `host_pc` or strand guests on deleted creatures.
        host_reconcile_guests(s, sim);
        let host_pc = sim.runner.server.party.controlled_creature();
        // The guests' creatures: no following the host's leader; where their players have them
        // unless the host's simulation is acting for them.
        for g in &s.guests {
            let Some(c) = g.creature else { continue };
            if c == host_pc || sim.runner.creature_of(c).is_none() {
                continue;
            }
            if let Some(st) = sim.runner.server.state(c)
                && st.actions.nodes.iter().any(|n| n.kind == FOLLOW_ACTION)
            {
                sim.runner.server.state_mut(c).actions.nodes.retain(|n| n.kind != FOLLOW_ACTION);
            }
            if !busy(sim, c)
                && let Some(m) = g.last_move
            {
                place(sim, c, m.position, m.facing);
                let st = sim.runner.server.state_mut(c);
                st.motion.running = m.running;
            }
        }
        // The fight this frame.
        let server = &sim.runner.server;
        let c = &mut s.combat;
        c.picks.extend(server.client_attacks.iter().copied());
        c.rounds.extend(server.client_combat.rounds.iter().map(|r| wire::Round { attacker: r.attacker, animation: r.animation, attacks: r.attacks.clone() }));
        c.shots.extend(server.client_combat.shots.iter().map(|s| wire::Shot {
            attacker: s.attacker,
            target: s.target,
            origin: s.origin,
            point: s.point,
            travel: s.travel,
            result: s.result,
            hand: s.hand,
            ammunition: s.ammunition,
            sniper: s.sniper,
            onward: s.onward,
        }));
        c.notes.extend(server.client_notes.iter().copied());
        if !s.combat.is_empty() {
            let f = Frame::Combat(std::mem::take(&mut s.combat));
            s.broadcast_playing(&f);
        }
        s.replica_clock += dt;
        if s.replica_clock >= 1.0 / REPLICA_HZ {
            s.replica_clock = 0.0;
            send_replica(s, sim);
        }
        s.handoff_clock += dt;
        if s.handoff_clock >= 0.5 {
            s.handoff_clock = 0.0;
            host_check_companion_handoff(s, sim);
        }
    });
}

/// The host's simulation acts for the creature (it walks to a door, fights): anything queued but
/// following the leader.
fn busy(sim: &PlaySim, id: u32) -> bool {
    sim.runner.server.state(id).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind != FOLLOW_ACTION))
}

fn place(sim: &mut PlaySim, id: u32, position: [f32; 3], facing: f32) {
    if !position.iter().all(|v| v.is_finite()) || !facing.is_finite() {
        return;
    }
    sim.runner.set_position(id, position);
    if let Some(t) = sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
        t.object_mut().set_orientation([facing.cos(), facing.sin(), 0.0].map(f32::to_bits));
    }
}

fn facing_of(o: [f32; 3]) -> f32 {
    if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) }
}

fn creature_ids(sim: &PlaySim) -> Vec<u32> {
    sim.runner.server.area.as_ref().map(|a| a.objects.iter().filter_map(|(id, t)| matches!(t, Thing::Creature(_)).then_some(id.0)).collect()).unwrap_or_default()
}

/// What a guest needs to pair one of the host's creatures with its own, or make it.
fn spawn_info(s: &Session, sim: &PlaySim, id: u32) -> Option<wire::SpawnInfo> {
    let c = sim.runner.server.area.as_ref()?.creature(ObjectId(id))?;
    let template = sim.runner.server.spawned_templates.get(&id).map(|t| String::from_utf8_lossy(t).trim_end_matches('\0').to_string()).unwrap_or_default();
    let bic = s.custom_bics.get(&id).cloned().unwrap_or_default();
    Some(wire::SpawnInfo {
        id,
        template,
        tag: String::from_utf8_lossy(&c.data.object.tag).into_owned(),
        position: c.data.object.position(),
        facing: facing_of(c.data.object.orientation()).to_degrees(),
        faction: c.data.stats.faction,
        bic,
    })
}

/// First living, unclaimed real party companion currently in the host's area.
fn free_companion(s: &Session, sim: &PlaySim) -> Option<u32> {
    let taken: Vec<u32> = s.guests.iter().filter_map(|g| g.creature).collect();
    let host_pc = sim.runner.server.party.controlled_creature();
    let area = creature_ids(sim);
    sim.runner
        .server
        .party
        .creatures
        .iter()
        .copied()
        .find(|&c| c != host_pc && !taken.contains(&c) && !s.custom_bics.contains_key(&c) && area.contains(&c) && !sim.runner.get_dead(c))
}

fn free_companion_count(s: &Session, sim: &PlaySim) -> u8 {
    let taken: Vec<u32> = s.guests.iter().filter_map(|g| g.creature).collect();
    let host_pc = sim.runner.server.party.controlled_creature();
    let area = creature_ids(sim);
    sim.runner
        .server
        .party
        .creatures
        .iter()
        .copied()
        .filter(|&c| c != host_pc && !taken.contains(&c) && !s.custom_bics.contains_key(&c) && area.contains(&c) && !sim.runner.get_dead(c))
        .count()
        .min(u8::MAX as usize) as u8
}

/// Computes a position ~1.4 m behind/beside `host_pc` for spawning a guest's custom character.
fn guest_spawn_spot(sim: &PlaySim, host_pc: u32, slot: u32) -> ([f32; 3], f32) {
    let Some(c) = sim.runner.creature_of(host_pc) else {
        return ([0.0; 3], 0.0);
    };
    let p = c.data.object.position();
    let facing = facing_of(c.data.object.orientation());
    // Place behind and slightly offset left/right per guest slot.
    let side = if slot % 2 == 1 { 0.8 } else { -0.8 };
    let (sin, cos) = facing.sin_cos();
    let spot = [p[0] - cos * 1.4 - sin * side, p[1] - sin * 1.4 + cos * side, p[2]];
    (spot, facing)
}

fn name_of(sim: &PlaySim, id: u32) -> String {
    sim.runner
        .creature_of(id)
        .map(|c| {
            let first = c.data.stats.first_name.strings.first().map(|s| String::from_utf8_lossy(&s.1).into_owned()).unwrap_or_default();
            if first.trim().is_empty() { String::from_utf8_lossy(&c.data.object.tag).into_owned() } else { first }
        })
        .unwrap_or_else(|| format!("{id:#x}"))
}

// --- the host ---------------------------------------------------------------------------------------

/// Canonical KOTOR II solo-only droid / stealth / split modules where spawning an unauthorized
/// human CharGen party member would break scripting/aggro; guests enter Spectator mode instead.
fn is_solo_only_module(module: &str) -> bool {
    matches!(
        module.to_ascii_lowercase().as_str(),
        "001ebo" | "103per" | "303nar" | "304nar" | "902mal"
    )
}

/// Extracts the IP address (without ephemeral port) from a peer socket string.
fn peer_ip_of(peer: &str) -> String {
    if let Ok(addr) = peer.parse::<SocketAddr>() {
        return addr.ip().to_string();
    }
    if let Some(rest) = peer.strip_prefix('[')
        && let Some((ip, _)) = rest.split_once(']')
    {
        return ip.to_string();
    }
    peer.rsplit_once(':').map_or_else(|| peer.to_string(), |(ip, _)| ip.to_string())
}

/// Moves any loot, non-starter gear, and gold carried by a temporary custom co-op creature
/// (`pr_coop_pN`) into the shared party inventory/credits before the creature is destroyed so
/// progression and loot are never silently wiped on handoff, transition, or disconnect.
fn salvage_custom_guest_inventory(sim: &mut PlaySim, custom_id: u32) {
    let mut salvaged: Vec<tsl_world::Item> = Vec::new();
    let mut gold = 0u32;
    if let Some(Thing::Creature(c)) = sim
        .runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(custom_id)))
    {
        gold = c.data.gold;
        c.data.gold = 0;
        salvaged.append(&mut c.data.inventory);
        let equip = std::mem::take(&mut c.data.equipment);
        for (slot, item) in equip {
            if matches!(slot, 0x4000 | 0x8000 | 0x1_0000 | 0x2_0000) {
                continue;
            }
            if slot == 0x02 && item.object.tag.eq_ignore_ascii_case(b"g_a_clothes01") && item.stack_size <= 1 {
                continue;
            }
            salvaged.push(item);
        }
    }
    if gold > 0
        && let Some(t) = sim.runner.server.party.table.as_mut()
    {
        t.credits = t.credits.saturating_add(i64::from(gold));
    }
    for mut item in salvaged {
        item.possessor = ObjectId(tsl_nwscript::commands::INVALID);
        sim.runner.server.party.items.push(item);
    }
}

/// Strict allowlist of safe gameplay client-to-server messages that a remote guest may submit.
/// Explicitly rejects dialogue hijack (`20/3`, `6/8`), cheats (`15/*`), module save/load/kick
/// (`3/*`), server shutdown (`0x2f/*`), admin/rest (`6/0x18`, `6/0x19`), and oversized frames.
fn guest_input_allowed(frame: &[u8]) -> bool {
    if frame.len() < 3 || frame.len() > 4096 || frame[0] != tsl_net::toserver::PLAYER_TO_SERVER {
        return false;
    }
    matches!(
        (frame[1], frame[2]),
        (6, 2)
            | (6, 3)
            | (6, 6)
            | (6, 7)
            | (6, 9)
            | (6, 0x0a)
            | (6, 0x0b)
            | (6, 0x0c)
            | (6, 0x12)
            | (6, 0x21)
            | (6, 0x24)
            | (6, 0x25)
            | (6, 0x26)
            | (12, 1)
            | (12, 7)
            | (13, 1)
            | (25, 2)
    )
}

fn host_events(s: &mut Session, sim: &mut PlaySim, play: Option<&Play>, events: &mut Vec<Event>) {
    for e in events.drain(..) {
        match e {
            Event::Connected { player, peer } => {
                println!("coop: {peer} connected as player {player:?}");
                let peer_ip = peer_ip_of(&peer);
                s.guests.retain(|g| g.player != player);
                s.guests.push(Guest {
                    player,
                    peer_ip,
                    name: peer,
                    join: None,
                    creature: None,
                    spectating: false,
                    is_custom: false,
                    last_move: None,
                    applied: 0,
                    inputs: Vec::new(),
                    known: HashSet::new(),
                });
            }
            Event::Frame { player, frame } => {
                let decoded = wire::decode(&frame);
                match decoded {
                    Ok(Frame::Hello(h)) => host_hello(s, sim, play, player, h),
                    Ok(Frame::Move(m)) => {
                        if let Some(g) = s.guests.iter_mut().find(|g| g.player == player) {
                            g.last_move = Some(m);
                        }
                    }
                    Ok(Frame::Input(f)) => {
                        if let Some(g) = s.guests.iter_mut().find(|g| g.player == player) {
                            g.inputs.push(f);
                        }
                    }
                    Ok(Frame::Pause(on)) => {
                        let who = s.guests.iter().find(|g| g.player == player).map_or_else(|| "Your friend".to_string(), |g| g.name.clone());
                        remote_pause(s, on, &who);
                        // The other guests follow too.
                        let f = Frame::Pause(on);
                        let others: Vec<PlayerId> = s.guests.iter().filter(|g| g.player != player && g.in_game()).map(|g| g.player).collect();
                        for p in others {
                            s.send(p, &f);
                        }
                    }
                    Ok(Frame::Ping { seq, echo: false, ms }) => s.send(player, &Frame::Ping { seq, echo: true, ms }),
                    Ok(Frame::Bye(why)) => println!("coop: player {player:?} says goodbye: {why}"),
                    Ok(other) => println!("coop: player {player:?} sent {other:?}, which a host does not take"),
                    Err(e) => println!("coop: player {player:?} sent a frame not read: {e}"),
                }
            }
            Event::Closed { player, reason, .. } => {
                if let Some(i) = s.guests.iter().position(|g| g.player == player) {
                    let g = s.guests.remove(i);
                    if let Some(c) = g.creature {
                        release_creature(sim, c);
                        if g.is_custom {
                            salvage_custom_guest_inventory(sim, c);
                            s.custom_bics.remove(&c);
                            sim.runner.destroy(c);
                        }
                        s.notice(format!("{} left the game ({reason:?})", g.name));
                    } else if g.spectating {
                        s.notice(format!("{} stopped spectating ({reason:?})", g.name));
                    } else {
                        println!("coop: player {player:?} ({}) closed: {reason:?}", g.name);
                    }
                }
            }
        }
    }
}

fn refuse(s: &mut Session, player: PlayerId, text: String, module: &str) {
    println!("coop: player {player:?} refused: {text}");
    let host_name = s.name.clone();
    s.send(player, &Frame::Verdict(wire::Verdict { ok: false, text, host_name, module: module.to_string(), free_companions: 0 }));
    s.transport.close(player);
}

fn host_hello(s: &mut Session, sim: &mut PlaySim, play: Option<&Play>, player: PlayerId, h: wire::Hello) {
    let module = sim.runner.server.module.name.to_ascii_lowercase();
    if h.protocol != wire::PROTOCOL {
        return refuse(s, player, format!("The host runs co-op protocol {} and you run {}: update both games to the same Project Redemption build.", wire::PROTOCOL, h.protocol), &module);
    }
    let peer_ip = s.guests.iter().find(|g| g.player == player).map(|g| g.peer_ip.clone()).unwrap_or_default();
    if s.has_password {
        if let Some(&(fails, last)) = s.auth_failures.get(&peer_ip) {
            if fails >= MAX_AUTH_FAILURES && last.elapsed() < AUTH_LOCKOUT {
                return refuse(s, player, "Too many failed password attempts. Try again in a moment.".into(), &module);
            }
            if last.elapsed() >= AUTH_LOCKOUT {
                s.auth_failures.remove(&peer_ip);
            }
        }
        if !wire::constant_time_eq(&h.password_hash, &s.password_hash) {
            let entry = s.auth_failures.entry(peer_ip).or_insert((0, Instant::now()));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = Instant::now();
            return refuse(s, player, "Wrong lobby password.".into(), &module);
        }
        s.auth_failures.remove(&peer_ip);
    }
    let guest_key = h.name.trim().to_ascii_lowercase();
    let returning_guest = !guest_key.is_empty() && s.admitted_guests.contains(&guest_key);
    if !s.hotjoin && !returning_guest {
        return refuse(s, player, "Hotjoin is locked by the host.".into(), &module);
    }
    let active_guests = s.guests.iter().filter(|g| g.in_game()).count();
    if 1 + active_guests >= usize::from(s.max_players) {
        return refuse(s, player, format!("Lobby is full ({}/{} players).", 1 + active_guests, s.max_players), &module);
    }
    let ours = fingerprint(&s.game);
    // Reject fingerprint == 0 whenever host has a real fingerprint so mismatched mod installs cannot bypass verification.
    if ours != 0 && h.fingerprint != ours {
        return refuse(
            s,
            player,
            "Your game files differ from the host's (a different game version, or mods such as TSLRCM installed on one PC only). Both players need the same install and the same mods.".into(),
            &module,
        );
    }
    let Some(i) = s.guests.iter().position(|g| g.player == player) else { return };
    s.guests[i].name = if h.name.trim().is_empty() { format!("Player {}", player.0) } else { h.name.trim().to_string() };
    s.guests[i].join = Some(h.join);
    let name = s.guests[i].name.clone();
    s.admitted_guests.insert(name.to_ascii_lowercase());
    let free_count = free_companion_count(s, sim);
    match h.join {
        JoinKind::Download => {
            let Some(play) = play else {
                return refuse(s, player, "The host's game is not ready (still loading). Try again in a moment.".into(), &module);
            };
            let host_name = s.name.clone();
            s.send(player, &Frame::Verdict(wire::Verdict { ok: true, text: format!("Welcome, {name}."), host_name, module: module.clone(), free_companions: free_count }));
            match stream_save(s, sim, play, player) {
                Ok(line) => {
                    println!("coop: {name}: {line}");
                    s.notice(format!("{name} is joining..."));
                }
                Err(e) => refuse(s, player, format!("The host could not save its game to send it: {e}"), &module),
            }
        }
        JoinKind::Play => {
            let host_pc = sim.runner.server.party.controlled_creature();
            let solo_zone = is_solo_only_module(&module);
            let (creature_opt, is_custom, spectating) = if let Some(comp) = free_companion(s, sim) {
                (Some(comp), false, false)
            } else if !h.bic.is_empty() && !solo_zone {
                let (spot, facing) = guest_spawn_spot(sim, host_pc, player.0);
                let tag = format!("pr_coop_p{}", player.0);
                match tsl_sim::create::spawn_bic_creature(&mut sim.runner, &h.bic, spot, facing, tag.as_bytes()) {
                    Ok(id) => {
                        s.custom_bics.insert(id, h.bic.clone());
                        (Some(id), true, false)
                    }
                    Err(e) => return refuse(s, player, format!("The host could not spawn your custom character: {e}"), &module),
                }
            } else {
                // Canonical solo section (001ebo T3-M4, 103per T3, 303/304nar, 902mal Remote) or
                // no free companion + no guest.bic: enter Spectator mode cleanly instead of kicking
                // the guest or injecting an unauthorized combatant into solo scripting.
                (None, false, true)
            };
            if let Some(creature) = creature_opt {
                take_creature(sim, creature);
            }
            let area = creature_ids(sim);
            let host_name = s.name.clone();
            // Every creature of the area first, so the guest can pair its own with the host's
            // (and spawn any custom guest characters via their embedded `.bic` bytes).
            let roster: Vec<wire::SpawnInfo> = area.iter().filter_map(|&id| spawn_info(s, sim, id)).collect();
            s.send(player, &Frame::Spawn(roster));
            let g = &mut s.guests[i];
            g.creature = creature_opt;
            g.spectating = spectating;
            g.is_custom = is_custom;
            g.applied = 0;
            g.known = area.iter().copied().collect();
            let assign_id = creature_opt.unwrap_or(tsl_nwscript::commands::INVALID);
            let welcome = match creature_opt {
                Some(creature) if is_custom => {
                    let who = name_of(sim, creature);
                    format!("Welcome, {name}. You joined as {who} (custom character until a companion joins).")
                }
                Some(creature) => {
                    let who = name_of(sim, creature);
                    format!("Welcome, {name}. You play {who}.")
                }
                None if solo_zone => format!("Welcome, {name}. Solo section ({module}) — spectating until companions return."),
                None => format!("Welcome, {name}. No free companion yet — spectating until a companion joins."),
            };
            s.send(player, &Frame::Verdict(wire::Verdict { ok: true, text: welcome, host_name, module: module.clone(), free_companions: free_count }));
            s.send(player, &Frame::Assign(wire::Assign { creature: assign_id, host_creature: host_pc, module }));
            if s.viewer_paused == Some(true) {
                s.send(player, &Frame::Pause(true));
            }
            match creature_opt {
                Some(creature) if is_custom => {
                    let who = name_of(sim, creature);
                    s.notice(format!("{name} joined as {who} (extra party member)"));
                }
                Some(creature) => {
                    let who = name_of(sim, creature);
                    s.notice(format!("{name} joined the game as {who}"));
                }
                None => s.notice(format!("{name} joined in spectator mode")),
            }
            send_replica(s, sim);
        }
    }
}

/// Reconciles live guest assignments against solo-section creature deletions (`SwitchPlayerCharacter`,
/// `RemovePartyMember`) and host party leader switches (`Tab` / `SetPartyLeader`).
fn host_reconcile_guests(s: &mut Session, sim: &mut PlaySim) {
    let host_pc = sim.runner.server.party.controlled_creature();
    let module = sim.runner.server.module.name.to_ascii_lowercase();
    let indices: Vec<usize> = (0..s.guests.len()).collect();
    for idx in indices {
        let Some(c) = s.guests[idx].creature else { continue };
        let deleted = sim.runner.creature_of(c).is_none();
        let claimed_by_host = c == host_pc;
        if !deleted && !claimed_by_host {
            continue;
        }
        let player = s.guests[idx].player;
        let guest_name = s.guests[idx].name.clone();
        let was_custom = s.guests[idx].is_custom;
        release_creature(sim, c);
        if was_custom {
            if !deleted {
                salvage_custom_guest_inventory(sim, c);
                sim.runner.destroy(c);
            }
            s.custom_bics.remove(&c);
        }
        s.guests[idx].creature = None;
        s.guests[idx].is_custom = false;
        s.guests[idx].last_move = None;
        s.guests[idx].applied = 0;

        if let Some(comp) = free_companion(s, sim) {
            let need_spawn = !s.guests[idx].known.contains(&comp);
            let comp_spawn = need_spawn.then(|| spawn_info(s, sim, comp)).flatten();
            take_creature(sim, comp);
            s.guests[idx].creature = Some(comp);
            s.guests[idx].spectating = false;
            s.guests[idx].known.insert(comp);
            let who = name_of(sim, comp);
            if let Some(info) = comp_spawn {
                s.send(player, &Frame::Spawn(vec![info]));
            }
            s.send(player, &Frame::Assign(wire::Assign { creature: comp, host_creature: host_pc, module: module.clone() }));
            s.send(player, &Frame::Notice(format!("Reassigned to {who}")));
            s.notice(format!("{guest_name} reassigned to {who}"));
        } else {
            s.guests[idx].spectating = true;
            s.send(player, &Frame::Assign(wire::Assign { creature: tsl_nwscript::commands::INVALID, host_creature: host_pc, module: module.clone() }));
            let reason = if claimed_by_host {
                "Host took control of the party leader — spectating until a companion is free."
            } else {
                "Solo section — spectating host until a companion returns."
            };
            s.send(player, &Frame::Notice(reason.into()));
            s.notice(format!("{guest_name} entered spectator mode"));
        }
    }
}

/// Hands any guest currently playing a temporary custom character (or spectating) over to a newly
/// available party companion as soon as one is in the area and no conversation is active.
fn host_check_companion_handoff(s: &mut Session, sim: &mut PlaySim) {
    let dlg = &sim.runner.server.dialogue;
    if dlg.gui_owner != 0 && dlg.gui_owner != tsl_nwscript::commands::INVALID {
        return;
    }
    let host_pc = sim.runner.server.party.controlled_creature();
    let module = sim.runner.server.module.name.to_ascii_lowercase();
    let eligible: Vec<usize> = s
        .guests
        .iter()
        .enumerate()
        .filter(|(_, g)| (g.is_custom && g.creature.is_some()) || g.spectating)
        .map(|(i, _)| i)
        .collect();
    for idx in eligible {
        let Some(comp) = free_companion(s, sim) else { break };
        let old = s.guests[idx].creature;
        let was_custom = s.guests[idx].is_custom;
        let player = s.guests[idx].player;
        let guest_name = s.guests[idx].name.clone();
        // Announce the companion before assigning it if the guest doesn't know about it yet.
        let need_spawn = !s.guests[idx].known.contains(&comp);
        let comp_spawn = need_spawn.then(|| spawn_info(s, sim, comp)).flatten();
        take_creature(sim, comp);
        if let Some(old_id) = old {
            release_creature(sim, old_id);
            if was_custom {
                salvage_custom_guest_inventory(sim, old_id);
                s.custom_bics.remove(&old_id);
                sim.runner.destroy(old_id);
            }
        }
        {
            let g = &mut s.guests[idx];
            g.creature = Some(comp);
            g.spectating = false;
            g.is_custom = false;
            g.applied = 0;
            g.last_move = None;
            g.known.insert(comp);
            if let Some(old_id) = old {
                g.known.remove(&old_id);
            }
        }
        let who = name_of(sim, comp);
        if let Some(info) = comp_spawn {
            s.send(player, &Frame::Spawn(vec![info]));
        }
        s.send(player, &Frame::Assign(wire::Assign { creature: comp, host_creature: host_pc, module: module.clone() }));
        if let Some(old_id) = old {
            s.send(player, &Frame::Gone(vec![old_id]));
        }
        s.send(player, &Frame::Notice(format!("{who} joined the party — you are now playing {who}")));
        s.notice(format!("{guest_name} took over {who}"));
    }
}

/// The creature a guest drives: the party AI leaves it alone, the combat rules count it as a
/// player's.
fn take_creature(sim: &mut PlaySim, c: u32) {
    use tsl_nwscript::commands::globals::Kind;
    use tsl_nwscript::commands::locals;
    sim.runner.clear_all_actions(c, true);
    let _ = locals::set(&mut sim.runner.server.state_mut(c).locals, AI_OFF_LOCAL, 1, Kind::Boolean);
    if !sim.runner.server.coop_players.contains(&c) {
        sim.runner.server.coop_players.push(c);
    }
}

fn release_creature(sim: &mut PlaySim, c: u32) {
    use tsl_nwscript::commands::globals::Kind;
    use tsl_nwscript::commands::locals;
    let _ = locals::set(&mut sim.runner.server.state_mut(c).locals, AI_OFF_LOCAL, 0, Kind::Boolean);
    sim.runner.server.coop_players.retain(|&x| x != c);
}

/// The host's game saved now and streamed to `player`, then the connection closed (the guest
/// reconnects to play once it has loaded it).
fn stream_save(s: &mut Session, sim: &PlaySim, play: &Play, player: PlayerId) -> Result<String, String> {
    let out = coop_dir().join("host_stream").join(format!("p{}_000000 - COOP", player.0));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let module = sim.runner.server.module.name.to_ascii_lowercase();
    let line = crate::savegame::write(&s.game, sim.save_dir(), &out, play, Some(&sim.runner.server), Some(&module), None, "Co-op")?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for e in std::fs::read_dir(&out).map_err(|e| e.to_string())?.filter_map(Result::ok) {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            let name = e.file_name().to_string_lossy().into_owned();
            if wire::safe_name(&name) {
                files.push((name, std::fs::read(e.path()).map_err(|err| err.to_string())?));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&out);
    let total: usize = files.iter().map(|f| f.1.len()).sum();
    for (name, bytes) in &files {
        for f in wire::save_file_frames(name, bytes, SAVE_CHUNK) {
            s.transport.send(player, f).map_err(|e| format!("{e:?}"))?;
        }
    }
    s.transport.send(player, tsl_session::bnx::small::encode_save_done(files.len() as u32)).map_err(|e| format!("{e:?}"))?;
    s.transport.close(player);
    Ok(format!("{line}; streamed {} files, {} KB", files.len(), total / 1024))
}

/// Each playing guest's last move and messages, on its creature.
fn host_apply_moves(s: &mut Session, sim: &mut PlaySim) {
    host_reconcile_guests(s, sim);
    let host_pc = sim.runner.server.party.controlled_creature();
    for g in &mut s.guests {
        let Some(c) = g.creature else {
            g.inputs.clear();
            continue;
        };
        if c == host_pc || sim.runner.creature_of(c).is_none() {
            g.inputs.clear();
            continue;
        }
        if let Some(m) = g.last_move
            && m.seq != g.applied
        {
            g.applied = m.seq;
            s.moves += 1;
            if m.moving && busy(sim, c) {
                // The player steers: whatever the host was doing with the creature stops, as a
                // player's own walk interrupts its actions.
                sim.runner.clear_all_actions(c, false);
            }
            if !busy(sim, c) {
                place(sim, c, m.position, m.facing);
                let st = sim.runner.server.state_mut(c);
                st.motion.running = m.running;
            }
        }
        for frame in std::mem::take(&mut g.inputs) {
            let major = frame.get(1).copied().unwrap_or(0);
            let minor = frame.get(2).copied().unwrap_or(0);
            if !guest_input_allowed(&frame) {
                println!("coop: rejected disallowed guest message {major}/{minor:#x} from {}", g.name);
                continue;
            }
            let out = sim.runner.handle_client_frame(crate::play_input::PLAYER, c, &frame);
            println!(
                "coop: {}'s message {major}/{minor:#x} on {c:#x}: {}",
                g.name,
                match &out.handled {
                    Ok(h) => format!("returned {:?}", h.ret),
                    Err(e) => format!("declined: {e:?}"),
                }
            );
        }
    }
}

fn send_replica(s: &mut Session, sim: &PlaySim) {
    let Some(area) = sim.runner.server.area.as_ref() else { return };
    s.tick = s.tick.wrapping_add(1);
    let party = &sim.runner.server.party.creatures;
    let mut creatures = Vec::new();
    let mut doors = Vec::new();
    for (id, t) in &area.objects {
        match t {
            Thing::Creature(c) => {
                let o = &c.data.object;
                let st = sim.runner.server.state(id.0);
                let mut flags = 0;
                if sim.runner.get_dead(id.0) {
                    flags |= wire::flag::DEAD;
                }
                if busy(sim, id.0) {
                    flags |= wire::flag::BUSY;
                }
                if st.is_some_and(|s| s.motion.running) {
                    flags |= wire::flag::RUNNING;
                }
                if tsl_sim::combat::in_combat(&sim.runner, id.0) {
                    flags |= wire::flag::COMBAT;
                }
                if party.contains(&id.0) {
                    flags |= wire::flag::PARTY;
                }
                creatures.push(wire::ReplicaEntry {
                    id: id.0,
                    flags,
                    position: o.position(),
                    facing: facing_of(o.orientation()),
                    motion_animation: st.map_or(o.animation, |s| s.motion.animation),
                    object_animation: o.animation,
                    anim_serial: st.map_or(0, |s| s.motion.anim_serial),
                    movement_state: st.map_or(1, |s| s.motion.movement_state),
                    current_hp: o.current_hp,
                    max_hp: o.max_hp,
                    bonus_hp: o.bonus_hp,
                });
            }
            Thing::Door(d) => doors.push(wire::DoorState { id: id.0, state: d.current_open_state }),
            _ => {}
        }
    }
    let present: HashSet<u32> = creatures.iter().map(|e| e.id).collect();
    let replica = Frame::Replica(wire::Replica { tick: s.tick, creatures, doors });
    let bytes = wire::encode(&replica);
    let mut sends: Vec<(PlayerId, Vec<Vec<u8>>)> = Vec::new();
    let custom_bics = &s.custom_bics;
    for g in &mut s.guests {
        if !g.in_game() {
            continue;
        }
        let mut frames = Vec::new();
        // What the guest lacks: made from their templates or custom `.bic` (a creature without
        // either is skipped).
        let new: Vec<wire::SpawnInfo> = present
            .iter()
            .filter(|id| !g.known.contains(id))
            .filter_map(|&id| {
                let c = area.creature(ObjectId(id))?;
                let template = sim.runner.server.spawned_templates.get(&id).map(|t| String::from_utf8_lossy(t).trim_end_matches('\0').to_string()).unwrap_or_default();
                let bic = custom_bics.get(&id).cloned().unwrap_or_default();
                Some(wire::SpawnInfo {
                    id,
                    template,
                    tag: String::from_utf8_lossy(&c.data.object.tag).into_owned(),
                    position: c.data.object.position(),
                    facing: facing_of(c.data.object.orientation()).to_degrees(),
                    faction: c.data.stats.faction,
                    bic,
                })
            })
            .collect();
        if !new.is_empty() {
            g.known.extend(new.iter().map(|n| n.id));
            frames.push(wire::encode(&Frame::Spawn(new)));
        }
        let gone: Vec<u32> = g.known.iter().copied().filter(|id| !present.contains(id)).collect();
        if !gone.is_empty() {
            for id in &gone {
                g.known.remove(id);
            }
            frames.push(wire::encode(&Frame::Gone(gone)));
        }
        frames.push(bytes.clone());
        sends.push((g.player, frames));
    }
    for (p, frames) in sends {
        for f in frames {
            let _ = s.transport.send(p, f);
        }
    }
}

/// The host leaves for another module (PlaySim::take_transition): the guests are told and let
/// go; started from the menu, their games come back by themselves once the host has arrived.
pub fn host_travelling(sim: &mut PlaySim, module: &str) {
    with(|s| {
        if s.role != Role::Host {
            return;
        }
        let f = Frame::Travel(module.to_string());
        let playing: Vec<(PlayerId, Option<u32>, bool, String)> = s
            .guests
            .iter()
            .filter(|g| g.in_game())
            .map(|g| (g.player, g.creature, g.is_custom, g.name.clone()))
            .collect();
        for (p, c_opt, is_custom, name) in playing {
            s.admitted_guests.insert(name.to_ascii_lowercase());
            s.send(p, &f);
            s.transport.close(p);
            if let Some(c) = c_opt {
                release_creature(sim, c);
                if is_custom {
                    salvage_custom_guest_inventory(sim, c);
                    s.custom_bics.remove(&c);
                    sim.runner.destroy(c);
                }
            }
        }
        s.guests.retain(|g| !g.in_game());
        s.notice(format!("Travelling to {module}: your friends will rejoin when you arrive"));
    });
}

/// Notifies connected guests when the host loads a save (Quickload F5 or Load Game menu) so
/// stale creature/object IDs are cleared and guests cleanly re-download and rejoin the loaded save.
pub fn host_reloaded_save(sim: Option<&mut PlaySim>, module: &str) {
    with(|s| {
        if s.role != Role::Host {
            return;
        }
        let label = if module.is_empty() { "loaded save" } else { module };
        let f = Frame::Travel(label.to_string());
        let playing: Vec<(PlayerId, Option<u32>, bool, String)> = s
            .guests
            .iter()
            .filter(|g| g.in_game())
            .map(|g| (g.player, g.creature, g.is_custom, g.name.clone()))
            .collect();
        let mut sim = sim;
        for (p, c_opt, is_custom, name) in playing {
            s.admitted_guests.insert(name.to_ascii_lowercase());
            s.send(p, &f);
            s.transport.close(p);
            if let (Some(sim_ref), Some(c)) = (sim.as_deref_mut(), c_opt) {
                release_creature(sim_ref, c);
                if is_custom {
                    salvage_custom_guest_inventory(sim_ref, c);
                    sim_ref.runner.destroy(c);
                }
            }
        }
        s.guests.retain(|g| !g.in_game());
        s.custom_bics.clear();
        s.combat = wire::Combat::default();
        s.notice(format!("Loaded save ({label}): connected friends will resync and rejoin"));
    });
}

// --- the guest --------------------------------------------------------------------------------------

fn guest_events(s: &mut Session, sim: &mut PlaySim, events: &mut Vec<Event>) {
    for e in events.drain(..) {
        match e {
            Event::Connected { peer, .. } => {
                s.connected = true;
                println!("coop: connected to {peer}");
            }
            Event::Frame { frame, .. } => match wire::decode(&frame) {
                Ok(Frame::Verdict(v)) if !v.ok => {
                    s.notice(format!("The host refused: {}", v.text));
                    s.exit_at = Some((Instant::now() + Duration::from_secs(6), crate::newgame::MAIN_MENU_EXIT));
                }
                Ok(Frame::Verdict(v)) => {
                    s.host_name = v.host_name.clone();
                    s.notice(v.text);
                }
                Ok(Frame::Assign(a)) => guest_assign(s, sim, a),
                Ok(Frame::Replica(r)) => guest_replica(s, sim, &r),
                Ok(Frame::Spawn(list)) => guest_spawn(s, sim, &list),
                Ok(Frame::Gone(ids)) => {
                    for id in ids {
                        let g = s.guest_id(id);
                        if Some(g) == s.assigned {
                            s.assigned = None;
                        }
                        if sim.runner.creature_of(g).is_some() {
                            sim.runner.destroy(g);
                        }
                        s.map.remove(&id);
                    }
                }
                Ok(Frame::Combat(c)) => guest_combat(s, sim, c),
                Ok(Frame::Pause(on)) => {
                    let who = if s.host_name.is_empty() { "The host".to_string() } else { s.host_name.clone() };
                    remote_pause(s, on, &who);
                }
                Ok(Frame::Notice(t)) => s.notice(t),
                Ok(Frame::Travel(m)) => {
                    s.notice(format!("The host is travelling to {m}. Rejoining when they arrive..."));
                    s.exit_at = Some((Instant::now() + Duration::from_secs(2), REJOIN_EXIT));
                }
                Ok(Frame::Ping { .. }) => {}
                Ok(Frame::Bye(why)) => s.notice(format!("The host ended the session: {why}")),
                Ok(other) => println!("coop: the host sent {other:?}, which a guest does not take"),
                Err(e) => println!("coop: a frame from the host not read: {e}"),
            },
            Event::Closed { reason, .. } => {
                if s.exit_at.is_none() {
                    s.notice(format!("Lost the connection to the host ({reason:?}). Returning to the main menu..."));
                    s.exit_at = Some((Instant::now() + Duration::from_secs(4), crate::newgame::MAIN_MENU_EXIT));
                }
                s.connected = false;
            }
        }
    }
}

fn guest_assign(s: &mut Session, sim: &mut PlaySim, a: wire::Assign) {
    s.host_creature = s.guest_id(a.host_creature);
    if a.creature == tsl_nwscript::commands::INVALID {
        // Spectator mode (canonical solo section or waiting for a companion): follow the host PC.
        s.assigned = None;
        if s.host_creature != tsl_nwscript::commands::INVALID && sim.runner.creature_of(s.host_creature).is_some() {
            sim.runner.server.party.controlled = Some(s.host_creature);
            sim.runner.server.party.client_slots = vec![s.host_creature];
        }
        sim.runner.server.party.client_follow.on = false;
        let host_pc = name_of(sim, s.host_creature);
        s.notice(format!("Spectating {host_pc} — you will automatically take control when a companion joins"));
        return;
    }
    let mine = s.guest_id(a.creature);
    if sim.runner.creature_of(mine).is_none() {
        s.notice(format!("The host gave you a creature ({:#x}) this game doesn't have: are you in the same area?", a.creature));
        return;
    }
    s.assigned = Some(mine);
    sim.runner.clear_all_actions(mine, true);
    sim.runner.server.party.controlled = Some(mine);
    // Put the guest's assigned character into slot 0 of the guest's client HUD party slots so the
    // main portrait, HP/FP bar, action bar, Force powers, and click targeting reflect the guest's
    // own character rather than the host's.
    let mut slots = vec![mine];
    if s.host_creature != tsl_nwscript::commands::INVALID && s.host_creature != mine && sim.runner.creature_of(s.host_creature).is_some() {
        slots.push(s.host_creature);
    }
    for &c in &sim.runner.server.party.creatures {
        if slots.len() >= 3 {
            break;
        }
        if !slots.contains(&c) && sim.runner.creature_of(c).is_some() {
            slots.push(c);
        }
    }
    sim.runner.server.party.client_slots = slots;
    // The guest's own party doesn't follow anyone: the host moves them.
    sim.runner.server.party.client_follow.on = false;
    let who = name_of(sim, mine);
    let host_pc = name_of(sim, s.host_creature);
    s.notice(format!("You are playing {who}, alongside {host_pc}"));
}

fn guest_replica(s: &mut Session, sim: &mut PlaySim, r: &wire::Replica) {
    s.replicas += 1;
    let own = s.assigned;
    let steering = s.moved_at.is_some_and(|t| t.elapsed() < Duration::from_millis(400));
    for e in &r.creatures {
        let id = s.guest_id(e.id);
        if sim.runner.creature_of(id).is_none() {
            continue;
        }
        let is_own = Some(id) == own;
        if !is_own || (e.flags & wire::flag::BUSY != 0 && !steering) {
            place(sim, id, e.position, e.facing);
        }
        if let Some(Thing::Creature(c)) = sim.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            let o = &mut c.data.object;
            o.current_hp = e.current_hp;
            o.max_hp = e.max_hp;
            o.bonus_hp = e.bonus_hp;
            if !is_own || e.flags & wire::flag::BUSY != 0 {
                o.animation = e.object_animation;
            }
        }
        if !is_own {
            let st = sim.runner.server.state_mut(id);
            st.motion.animation = e.motion_animation;
            st.motion.anim_serial = e.anim_serial;
            st.motion.movement_state = e.movement_state;
            st.motion.running = e.flags & wire::flag::RUNNING != 0;
        }
    }
    for d in &r.doors {
        let id = s.guest_id(d.id);
        let Some(area) = sim.runner.server.area.as_mut() else { break };
        let differs = matches!(area.objects.get(&ObjectId(id)), Some(Thing::Door(door)) if door.current_open_state != d.state);
        if differs {
            if let Some(Thing::Door(door)) = area.objects.get_mut(&ObjectId(id)) {
                door.set_open_state(d.state, true);
            }
            area.commit_door(ObjectId(id));
        }
    }
}

fn guest_spawn(s: &mut Session, sim: &mut PlaySim, list: &[wire::SpawnInfo]) {
    let tag_of = |sim: &PlaySim, id: u32| sim.runner.creature_of(id).map(|c| String::from_utf8_lossy(&c.data.object.tag).to_ascii_lowercase());
    // The guest's creatures already paired with one of the host's.
    let mut claimed: HashSet<u32> = s.map.values().copied().collect();
    let mut unpaired = Vec::new();
    // First the same id with the same tag (what the save kept).
    for info in list {
        let mine = s.guest_id(info.id);
        if !claimed.contains(&mine) && tag_of(sim, mine).is_some_and(|t| t == info.tag.to_ascii_lowercase()) {
            claimed.insert(mine);
            continue;
        }
        unpaired.push(info);
    }
    // Then the nearest creature with the tag (a party member the load made again, under a new id).
    let here = creature_ids(sim);
    for info in unpaired {
        let want = info.tag.to_ascii_lowercase();
        let at = Vec3::from(info.position);
        let best = here
            .iter()
            .copied()
            .filter(|id| !claimed.contains(id) && tag_of(sim, *id).is_some_and(|t| t == want))
            .min_by(|a, b| {
                let d = |id: u32| sim.runner.creature_of(id).map_or(f32::MAX, |c| Vec3::from(c.data.object.position()).distance(at));
                d(*a).total_cmp(&d(*b))
            });
        if let Some(mine) = best {
            claimed.insert(mine);
            s.map.insert(info.id, mine);
            if mine != info.id {
                println!("coop: the host's {} {:#x} is {mine:#x} here", info.tag, info.id);
            }
            continue;
        }
        // Nothing here stands for it (yet): its id must not reach another creature of this game.
        s.map.insert(info.id, tsl_nwscript::commands::INVALID);
        if !info.bic.is_empty() {
            match tsl_sim::create::spawn_bic_creature(&mut sim.runner, &info.bic, info.position, info.facing.to_radians(), info.tag.as_bytes()) {
                Ok(id) => {
                    s.map.insert(info.id, id);
                    println!("coop: made custom guest {} {:#x} here as {id:#x}", info.tag, info.id);
                }
                Err(e) => println!("coop: custom guest {} ({:#x}) could not be made here: {e}", info.tag, info.id),
            }
            continue;
        }
        if info.template.is_empty() {
            println!("coop: the host's {} ({:#x}) has no template known; not shown", info.tag, info.id);
            continue;
        }
        let spawn = tsl_nwscript::scriptlog::Spawn { template: info.template.clone(), position: info.position, facing: info.facing, faction: Some(info.faction), id: info.id };
        match tsl_sim::create::spawn(&mut sim.runner, &spawn) {
            Some(id) if id != tsl_nwscript::commands::INVALID => {
                s.map.insert(info.id, id);
                println!("coop: made the host's {} {:#x} here as {id:#x}", info.template, info.id);
            }
            other => println!("coop: the host's {} ({}) could not be made here: {other:?}", info.tag, info.template),
        }
    }
}

fn guest_combat(s: &mut Session, sim: &mut PlaySim, c: wire::Combat) {
    let map_client = |id: ClientId| -> ClientId {
        let server = ServerId::from(id).0;
        ClientId::from(ServerId(s.guest_id(server)))
    };
    let server = &mut sim.runner.server;
    server.client_attacks.extend(c.picks.iter().map(|&(a, row, ms)| (s.guest_id(a), row, ms)));
    for r in c.rounds {
        let attacks = r.attacks.into_iter().map(|mut a| {
            a.target = map_client(a.target);
            a
        });
        server.client_combat.rounds.push(tsl_sim::client_combat::ClientRound { attacker: s.guest_id(r.attacker), animation: r.animation, attacks: attacks.collect() });
    }
    for sh in c.shots {
        server.client_combat.shots.push(tsl_sim::client_combat::ClientShot {
            attacker: s.guest_id(sh.attacker),
            target: s.guest_id(sh.target),
            origin: sh.origin,
            point: sh.point,
            travel: sh.travel,
            result: sh.result,
            hand: sh.hand,
            ammunition: sh.ammunition,
            sniper: sh.sniper,
            onward: sh.onward,
        });
    }
    for (object, kind, value) in c.notes {
        let o = map_client(ClientId(object)).0;
        server.client_notes.push((o, kind, value));
    }
    for v in [server.client_attacks.len()] {
        if v > 512 {
            server.client_attacks.drain(..v - 512);
        }
    }
}

fn guest_send_move(s: &mut Session, sim: &PlaySim, play: Option<&Play>, dt: f32) {
    let Some(own) = s.assigned else { return };
    if !s.connected {
        return;
    }
    s.move_clock += dt;
    s.since_heartbeat += dt;
    if s.move_clock < 1.0 / MOVE_HZ {
        return;
    }
    let interval = s.move_clock;
    s.move_clock = 0.0;
    let (pos, facing) = match (play, sim.runner.creature_of(own)) {
        (Some(p), _) if sim.pc == own => (p.player.pos, p.player.facing),
        (_, Some(c)) => (Vec3::from(c.data.object.position()), facing_of(c.data.object.orientation())),
        _ => return,
    };
    let (moved, speed) = match s.last_sent {
        Some((p, f)) => {
            let d = p.distance(pos);
            (d > 0.02 || (f - facing).abs() > 0.05, d / interval.max(1e-3))
        }
        None => (true, 0.0),
    };
    if !moved && s.since_heartbeat < 1.0 {
        return;
    }
    if moved {
        s.moved_at = Some(Instant::now());
    }
    s.since_heartbeat = 0.0;
    s.last_sent = Some((pos, facing));
    s.seq = s.seq.wrapping_add(1);
    let m = wire::GuestMove { seq: s.seq, position: pos.to_array(), facing, running: speed > 3.2, moving: moved };
    s.send(PlayerId::HOST, &Frame::Move(m));
}

/// A client message the guest's input made (PlaySim::send_input): to the host, for the guest's
/// creature. False when there is no guest session to take it.
pub fn guest_input(frame: &[u8]) -> bool {
    with(|s| {
        if s.role != Role::Guest {
            return false;
        }
        if !s.connected || s.assigned.is_none() {
            s.notice("Not connected to the host yet".into());
            return true;
        }
        // The ids in the message are this game's; the host's differ only for creatures made here.
        let mut f = frame.to_vec();
        if !s.map.is_empty() {
            remap_ids(&mut f, |id| s.host_id(id));
        }
        s.send(PlayerId::HOST, &Frame::Input(f));
        true
    })
    .unwrap_or(false)
}

/// Remaps typed object ID fields inside a client-to-server message from guest IDs to host IDs
/// using `tsl_net::toserver::client::Message::read`/`write` so negative IEEE-754 float coordinates
/// (`UseSkill`, `UseItem`, `Cast`) and arbitrary payloads can never be corrupted by byte scanning.
fn remap_ids(frame: &mut [u8], host_of: impl Fn(u32) -> u32) {
    let map_id = |id: u32| -> u32 {
        if id & 0x8000_0000 != 0 {
            let raw = id & 0x7fff_ffff;
            let h = host_of(raw);
            if h != raw { h | 0x8000_0000 } else { id }
        } else {
            id
        }
    };
    if let Some(mut msg) = tsl_net::toserver::client::Message::read(frame) {
        use tsl_net::toserver::client::Message;
        match &mut msg {
            Message::Attack { target, .. }
            | Message::Talk { target }
            | Message::Use { target }
            | Message::Input25 { target } => *target = map_id(*target),
            Message::OpenDoor { door, .. } => *door = map_id(*door),
            Message::UseSkill { target, .. } => *target = map_id(*target),
            Message::UseItem { item, target, .. } => {
                *item = map_id(*item);
                if let Some(t) = target {
                    *t = map_id(*t);
                }
            }
            Message::Unlock { target, item } => {
                *target = map_id(*target);
                *item = map_id(*item);
            }
            Message::Cast { target, .. } => {
                if let Some(t) = target {
                    *t = map_id(*t);
                }
            }
            Message::GiveItem { from, item, to, .. } => {
                *from = map_id(*from);
                *item = map_id(*item);
                *to = map_id(*to);
            }
            Message::Input26 { object, .. } => *object = map_id(*object),
            Message::Equip { item, .. } => *item = map_id(*item),
            Message::Unequip { item, to } => {
                *item = map_id(*item);
                *to = map_id(*to);
            }
            Message::DialogReply { owner, .. } => *owner = map_id(*owner),
            Message::ContainerClose { container, .. } => *container = map_id(*container),
            _ => {}
        }
        let rewritten = msg.write();
        if rewritten.len() == frame.len() {
            frame.copy_from_slice(&rewritten);
        }
        return;
    }
    // Fallback for unrecognized/synthetic frames only.
    let mut i = 3;
    while i + 4 <= frame.len() {
        let v = u32::from_le_bytes([frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]);
        if v & 0x8000_0000 != 0 {
            let raw = v & 0x7fff_ffff;
            let h = host_of(raw);
            if h != raw {
                frame[i..i + 4].copy_from_slice(&(h | 0x8000_0000).to_le_bytes());
                i += 4;
                continue;
            }
        }
        i += 1;
    }
}

/// A headless drive's frame, held to the wall clock while a co-op session runs (the other
/// engine's frames are real time).
pub fn pace_headless(dt: f32) {
    thread_local! {
        static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }
    if !active() {
        return;
    }
    LAST.with(|last| {
        let now = Instant::now();
        if let Some(prev) = last.get() {
            let want = Duration::from_secs_f32(dt.max(0.0));
            let spent = now.saturating_duration_since(prev);
            if spent < want {
                std::thread::sleep(want - spent);
            }
        }
        last.set(Some(Instant::now()));
    });
}

/// A transition the guest's game took (a trigger, a door to another module): only the host
/// changes areas.
pub fn guest_transition_refused(module: &str) {
    with(|s| s.notice(format!("Only the host can travel to {module}")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_the_default_port() {
        assert_eq!(normalize_address("127.0.0.1").unwrap(), "127.0.0.1:5121");
        assert_eq!(normalize_address(" 127.0.0.1:7777 ").unwrap(), "127.0.0.1:7777");
        assert_eq!(normalize_address("localhost").unwrap(), "localhost:5121");
        assert!(normalize_address("").is_err());
    }

    #[test]
    fn only_the_mapped_ids_are_rewritten() {
        let mut f = vec![b'p', 6, 2];
        f.extend_from_slice(&(0x8000_0450u32).to_le_bytes());
        f.extend_from_slice(&(0x8000_0010u32).to_le_bytes());
        f.extend_from_slice(&0u16.to_le_bytes());
        remap_ids(&mut f, |id| if id == 0x450 { 0x460 } else { id });
        assert_eq!(u32::from_le_bytes(f[3..7].try_into().unwrap()), 0x8000_0460);
        assert_eq!(u32::from_le_bytes(f[7..11].try_into().unwrap()), 0x8000_0010);
    }

    #[test]
    fn typed_remap_ids_does_not_corrupt_negative_float_coordinates() {
        use tsl_net::toserver::client::Message;
        // Choose a negative float whose IEEE-754 bits have bit 31 set and low 31 bits == 0x450:
        // 0x8000_0450 is a negative subnormal float; also test normal negative float bits.
        let evil_bits = 0xc120_0000u32; // -10.0f32 (low 31 bits = 0x4120_0000)
        let msg = Message::Cast {
            spell: 7,
            a: 0,
            b: 0,
            c: 0,
            last: false,
            target: Some(0x8000_0450),
            location: Some([evil_bits, 0x8000_0450, 0.0f32.to_bits()]),
        };
        let mut frame = msg.write();
        remap_ids(&mut frame, |id| match id {
            0x450 => 0x999,
            0x4120_0000 => 0x777,
            _ => id,
        });
        let decoded = Message::read(&frame).expect("valid Cast message");
        match decoded {
            Message::Cast { target, location, .. } => {
                assert_eq!(target, Some(0x8000_0999), "typed target object ID must remap");
                assert_eq!(location, Some([evil_bits, 0x8000_0450, 0]), "float coordinates must NEVER be rewritten");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn guest_input_allowlist_blocks_dialogue_cheats_and_admin_frames() {
        use tsl_net::toserver::client::Message;
        assert!(guest_input_allowed(&Message::Attack { target: 1, feat: 0 }.write()));
        assert!(guest_input_allowed(&Message::OpenDoor { door: 1, kind: 0x2725 }.write()));
        assert!(guest_input_allowed(&Message::Cast { spell: 1, a: 0, b: 0, c: 0, last: false, target: None, location: None }.write()));
        assert!(guest_input_allowed(&Message::Equip { item: 1, slot: 2 }.write()));
        // Disallowed: dialogue hijack, talk, cheats, module save/load, shutdown, oversized.
        assert!(!guest_input_allowed(&Message::DialogReply { owner: 1, link: 0, abort: 1, entry: 0 }.write()));
        assert!(!guest_input_allowed(&Message::Talk { target: 1 }.write()));
        assert!(!guest_input_allowed(&Message::Cheat2.write()));
        assert!(!guest_input_allowed(&Message::Cheat4.write()));
        assert!(!guest_input_allowed(&Message::ModuleSave { number: 1, name: b"x".to_vec(), other: b"y".to_vec() }.write()));
        assert!(!guest_input_allowed(&Message::ModuleLoad { number: 1, name: b"x".to_vec(), module: b"m".to_vec() }.write()));
        assert!(!guest_input_allowed(&[b'p', 0x2f, 0]));
        assert!(!guest_input_allowed(&[b'p', 6, 0x18]));
        assert!(!guest_input_allowed(&[b'p', 6, 0x19]));
        assert!(!guest_input_allowed(&vec![b'p'; 5000]));
    }

    #[test]
    fn solo_only_modules_and_peer_ip_parsing() {
        assert!(is_solo_only_module("001EBO"));
        assert!(is_solo_only_module("103per"));
        assert!(is_solo_only_module("304nar"));
        assert!(is_solo_only_module("902mal"));
        assert!(!is_solo_only_module("203tel"));
        assert_eq!(peer_ip_of("192.168.1.42:54321"), "192.168.1.42");
        assert_eq!(peer_ip_of("[::1]:5121"), "::1");
    }

    #[test]
    fn a_download_from_a_fake_host_writes_the_save() {
        // A host that answers the hello with a verdict and a two-file save.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut host = TcpTransport::host(listener, Arc::new(|| 1), TcpConfig::default()).unwrap();
        let game = std::env::temp_dir().join("redemption-coop-test-game");
        let _ = std::fs::create_dir_all(&game);
        let g2 = game.clone();
        let guest = std::thread::spawn(move || download(&g2, &format!("127.0.0.1:{port}"), "Tester", "secret42", &|l| println!("{l}")));
        let mut events = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut served = false;
        while !served && Instant::now() < deadline {
            host.poll(&mut events);
            for e in events.drain(..) {
                if let Event::Frame { player, frame } = e {
                    let Ok(Frame::Hello(h)) = wire::decode(&frame) else { continue };
                    assert_eq!(h.join, JoinKind::Download);
                    assert_eq!(h.name, "Tester");
                    assert_eq!(h.password_hash, wire::password_hash("secret42"));
                    host.send(player, wire::encode(&Frame::Verdict(wire::Verdict { ok: true, text: "hi".into(), host_name: "Host".into(), module: "203tel".into(), free_companions: 1 }))).unwrap();
                    for f in wire::save_file_frames("SAVEGAME.sav", &[7u8; 300_000], SAVE_CHUNK) {
                        host.send(player, f).unwrap();
                    }
                    for f in wire::save_file_frames("savenfo.res", b"nfo", SAVE_CHUNK) {
                        host.send(player, f).unwrap();
                    }
                    host.send(player, tsl_session::bnx::small::encode_save_done(2)).unwrap();
                    served = true;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let dl = guest.join().unwrap().expect("the download");
        assert_eq!(dl.free_companions, 1);
        assert_eq!(dl.module, "203tel");
        assert_eq!(std::fs::read(dl.save.join("SAVEGAME.sav")).unwrap().len(), 300_000);
        assert_eq!(std::fs::read(dl.save.join("savenfo.res")).unwrap(), b"nfo");
    }

    #[test]
    fn a_refusal_reaches_the_guest_as_its_text() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut host = TcpTransport::host(listener, Arc::new(|| 1), TcpConfig::default()).unwrap();
        let game = std::env::temp_dir();
        let guest = std::thread::spawn(move || download(&game, &format!("127.0.0.1:{port}"), "Tester", "", &|_| {}));
        let mut events = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut done = false;
        while !done && Instant::now() < deadline {
            host.poll(&mut events);
            for e in events.drain(..) {
                if let Event::Frame { player, .. } = e {
                    host.send(player, wire::encode(&Frame::Verdict(wire::Verdict { ok: false, text: "no room".into(), host_name: "Host".into(), module: String::new(), free_companions: 0 }))).unwrap();
                    done = true;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(guest.join().unwrap().unwrap_err(), "no room");
    }
}
