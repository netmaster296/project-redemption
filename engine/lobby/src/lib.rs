//! Project Redemption Co-op Public Master Lobby Directory (`tsl-lobby` / `redemption-lobby`).
//!
//! Zero-dependency pure-Rust HTTP/1.1 lobby registry for Phase 2 internet server browsing:
//!
//! - `GET  /health`                  -> `{"ok":true,"lobbies":N}`
//! - `GET  /api/v1/lobbies`          -> `{"lobbies":[...]}` (prunes stale entries past TTL)
//! - `POST /api/v1/lobbies`          -> registers or refreshes a lobby heartbeat (returns `token` + observed `public_ip`)
//! - `DELETE /api/v1/lobbies/<id>`   -> removes a lobby when authenticated via `X-Lobby-Token`
//!
//! Hosts never send plaintext passwords or password hashes to the directory—only `has_password: bool`.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const MAX_REQUEST_BYTES: usize = 16 * 1024;
const MAX_CONCURRENT_CONNS: usize = 64;
const REQUEST_DEADLINE: Duration = Duration::from_secs(5);
const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(10);
const RATE_LIMIT_MAX: u32 = 120;
const MAX_RATE_IPS: usize = 4096;

#[derive(Clone, Debug)]
pub struct Config {
    /// Seconds without a heartbeat before a lobby expires automatically.
    pub ttl: Duration,
    /// Maximum total active lobbies held in memory.
    pub max_lobbies: usize,
    /// Maximum simultaneous lobbies allowed from one public IP (anti-spam).
    pub max_per_ip: usize,
    /// Trust `CF-Connecting-IP` / `X-Forwarded-For` when running behind a reverse proxy.
    /// Defaults to `false` so unauthenticated peers cannot spoof client IPs.
    pub trust_proxy_headers: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            ttl: Duration::from_secs(45),
            max_lobbies: 500,
            max_per_ip: 4,
            trust_proxy_headers: false,
        }
    }
}

#[derive(Clone, Debug)]
struct LobbyEntry {
    lobby_id: String,
    token: String,
    public_ip: String,
    tcp_port: u16,
    lobby_name: String,
    host_name: String,
    module: String,
    players: u8,
    max_players: u8,
    has_password: bool,
    hotjoin: bool,
    fingerprint: String,
    build: String,
    protocol: u16,
    updated_at: Instant,
}

impl LobbyEntry {
    fn address(&self) -> String {
        if self.public_ip.contains(':') && !self.public_ip.starts_with('[') {
            format!("[{}]:{}", self.public_ip, self.tcp_port)
        } else {
            format!("{}:{}", self.public_ip, self.tcp_port)
        }
    }

    fn to_public_json(&self) -> String {
        format!(
            "{{\"lobby_id\":{},\"address\":{},\"lobby_name\":{},\"host_name\":{},\"module\":{},\"players\":{},\"max_players\":{},\"tcp_port\":{},\"has_password\":{},\"hotjoin\":{},\"fingerprint\":{},\"build\":{},\"protocol\":{}}}",
            json_escape(&self.lobby_id),
            json_escape(&self.address()),
            json_escape(&self.lobby_name),
            json_escape(&self.host_name),
            json_escape(&self.module),
            self.players,
            self.max_players,
            self.tcp_port,
            self.has_password,
            self.hotjoin,
            json_escape(&self.fingerprint),
            json_escape(&self.build),
            self.protocol,
        )
    }
}

struct Store {
    cfg: Config,
    lobbies: Mutex<HashMap<String, LobbyEntry>>,
    rate_limits: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Store {
    fn new(cfg: Config) -> Store {
        Store {
            cfg,
            lobbies: Mutex::new(HashMap::new()),
            rate_limits: Mutex::new(HashMap::new()),
        }
    }

    fn check_rate_limit(&self, ip: &str) -> bool {
        let now = Instant::now();
        let mut map = self.rate_limits.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_RATE_IPS && !map.contains_key(ip) {
            map.retain(|_, (start, _)| now.duration_since(*start) < RATE_LIMIT_WINDOW);
            if map.len() >= MAX_RATE_IPS {
                return false;
            }
        }
        let entry = map.entry(ip.to_string()).or_insert((now, 0));
        if now.duration_since(entry.0) >= RATE_LIMIT_WINDOW {
            *entry = (now, 1);
            true
        } else if entry.1 < RATE_LIMIT_MAX {
            entry.1 += 1;
            true
        } else {
            false
        }
    }

    fn mint_token(&self) -> Result<String, &'static str> {
        let bytes = os_random_bytes()?;
        let mut out = String::with_capacity(32);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        Ok(out)
    }

    fn prune(map: &mut HashMap<String, LobbyEntry>, ttl: Duration) {
        let now = Instant::now();
        map.retain(|_, v| now.duration_since(v.updated_at) <= ttl);
    }

    fn health(&self) -> (u16, String) {
        let mut map = self.lobbies.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map, self.cfg.ttl);
        (200, format!("{{\"ok\":true,\"lobbies\":{}}}", map.len()))
    }

    fn list(&self) -> (u16, String) {
        let mut map = self.lobbies.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map, self.cfg.ttl);
        let mut items: Vec<&LobbyEntry> = map.values().collect();
        items.sort_by(|a, b| a.lobby_name.to_ascii_lowercase().cmp(&b.lobby_name.to_ascii_lowercase()));
        let joined: Vec<String> = items.into_iter().map(LobbyEntry::to_public_json).collect();
        (200, format!("{{\"lobbies\":[{}]}}", joined.join(",")))
    }

    fn announce(&self, body: &str, client_ip: &str) -> (u16, String) {
        let Ok(v) = parse_json(body) else {
            return (400, "{\"ok\":false,\"error\":\"invalid JSON\"}".into());
        };
        if !matches!(v, JsonVal::Obj(_)) {
            return (400, "{\"ok\":false,\"error\":\"JSON body must be an object\"}".into());
        }
        let Some(raw_lobby_id) = v.get_str("lobby_id") else {
            return (400, "{\"ok\":false,\"error\":\"missing lobby_id\"}".into());
        };
        if raw_lobby_id.trim().is_empty() {
            return (400, "{\"ok\":false,\"error\":\"missing lobby_id\"}".into());
        }
        let Some(lobby_id) = validate_hex_id(raw_lobby_id) else {
            return (400, "{\"ok\":false,\"error\":\"invalid lobby_id\"}".into());
        };
        let Some(tcp_port) = v.get_u64("tcp_port") else {
            return (400, "{\"ok\":false,\"error\":\"invalid tcp_port\"}".into());
        };
        if !(1..=65535).contains(&tcp_port) {
            return (400, "{\"ok\":false,\"error\":\"invalid tcp_port\"}".into());
        }
        let lobby_name = clamp_text(v.get_str("lobby_name").unwrap_or("Co-op Lobby"), 64);
        let host_name = clamp_text(v.get_str("host_name").unwrap_or("Host"), 48);
        let module = clamp_text(v.get_str("module").unwrap_or(""), 32);
        let build = clamp_text(v.get_str("build").unwrap_or(""), 64);
        let fingerprint = match v.get("fingerprint") {
            None | Some(JsonVal::Null) => "0".to_string(),
            Some(JsonVal::Str(s)) if s.trim().is_empty() => "0".to_string(),
            Some(JsonVal::Str(s)) => match validate_hex_id(s) {
                Some(fp) => fp,
                None => return (400, "{\"ok\":false,\"error\":\"invalid fingerprint\"}".into()),
            },
            _ => return (400, "{\"ok\":false,\"error\":\"invalid fingerprint\"}".into()),
        };
        let max_players = match v.get("max_players") {
            None | Some(JsonVal::Null) => 3u8,
            Some(_) => match v.get_u64("max_players") {
                Some(n) => n.clamp(2, 16) as u8,
                None => return (400, "{\"ok\":false,\"error\":\"invalid max_players\"}".into()),
            },
        };
        let players = match v.get("players") {
            None | Some(JsonVal::Null) => 1u8,
            Some(_) => match v.get_u64("players") {
                Some(n) => n.clamp(1, u64::from(max_players)) as u8,
                None => return (400, "{\"ok\":false,\"error\":\"invalid players\"}".into()),
            },
        };
        let protocol = match v.get("protocol") {
            None | Some(JsonVal::Null) => 3u16,
            Some(_) => match v.get_u64("protocol") {
                Some(n) if (1..=65535).contains(&n) => n as u16,
                _ => return (400, "{\"ok\":false,\"error\":\"invalid protocol\"}".into()),
            },
        };
        let has_password = v.get_bool("has_password").unwrap_or(false);
        let hotjoin = v.get_bool("hotjoin").unwrap_or(true);
        let supplied_token = v.get_str("token").unwrap_or("");

        let mut map = self.lobbies.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map, self.cfg.ttl);

        let token = if let Some(existing) = map.get(&lobby_id) {
            if !constant_time_eq(existing.token.as_bytes(), supplied_token.as_bytes()) {
                return (403, "{\"ok\":false,\"error\":\"lobby_id already registered with another token\"}".into());
            }
            existing.token.clone()
        } else {
            if map.len() >= self.cfg.max_lobbies {
                return (503, "{\"ok\":false,\"error\":\"directory at capacity\"}".into());
            }
            let same_ip = map.values().filter(|e| e.public_ip == client_ip).count();
            if same_ip >= self.cfg.max_per_ip {
                return (429, "{\"ok\":false,\"error\":\"too many lobbies from this IP\"}".into());
            }
            match self.mint_token() {
                Ok(t) => t,
                Err(_) => return (500, "{\"ok\":false,\"error\":\"token generation failed\"}".into()),
            }
        };

        let entry = LobbyEntry {
            lobby_id: lobby_id.clone(),
            token: token.clone(),
            public_ip: client_ip.to_string(),
            tcp_port: tcp_port as u16,
            lobby_name,
            host_name,
            module,
            players,
            max_players,
            has_password,
            hotjoin,
            fingerprint,
            build,
            protocol,
            updated_at: Instant::now(),
        };
        map.insert(lobby_id.clone(), entry);
        (
            200,
            format!(
                "{{\"ok\":true,\"lobby_id\":{},\"token\":{},\"public_ip\":{}}}",
                json_escape(&lobby_id),
                json_escape(&token),
                json_escape(client_ip),
            ),
        )
    }

    fn delete(&self, raw_id: &str, token: &str) -> (u16, String) {
        let Some(lobby_id) = validate_hex_id(raw_id) else {
            return (400, "{\"ok\":false,\"error\":\"invalid lobby_id\"}".into());
        };
        let mut map = self.lobbies.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map, self.cfg.ttl);
        let Some(existing) = map.get(&lobby_id) else {
            return (404, "{\"ok\":false,\"error\":\"lobby not found\"}".into());
        };
        if !constant_time_eq(existing.token.as_bytes(), token.as_bytes()) {
            return (403, "{\"ok\":false,\"error\":\"invalid token\"}".into());
        }
        map.remove(&lobby_id);
        (200, "{\"ok\":true}".into())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    core::hint::black_box(diff) == 0
}

fn os_random_bytes() -> Result<[u8; 16], &'static str> {
    let mut buf = [0u8; 16];
    #[cfg(windows)]
    {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(h_algorithm: *mut core::ffi::c_void, pb_buffer: *mut u8, cb_buffer: u32, dw_flags: u32) -> i32;
        }
        // SAFETY: `buf` is a valid 16-byte writable buffer and `h_algorithm` is null with BCRYPT_USE_SYSTEM_PREFERRED_RNG.
        let status = unsafe { BCryptGenRandom(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status < 0 {
            return Err("BCryptGenRandom failed");
        }
        Ok(buf)
    }
    #[cfg(unix)]
    {
        let mut file = std::fs::File::open("/dev/urandom").map_err(|_| "open /dev/urandom failed")?;
        file.read_exact(&mut buf).map_err(|_| "read /dev/urandom failed")?;
        Ok(buf)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = &mut buf;
        Err("OS CSPRNG unavailable")
    }
}

struct PoolState {
    queue: VecDeque<TcpStream>,
    active: usize,
    workers: usize,
    closed: bool,
}

struct WorkerPool {
    state: Arc<(Mutex<PoolState>, Condvar)>,
    store: Arc<Store>,
    max_conns: usize,
    deadline: Duration,
    handles: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl WorkerPool {
    fn new(store: Arc<Store>, max_conns: usize, deadline: Duration) -> WorkerPool {
        WorkerPool {
            state: Arc::new((
                Mutex::new(PoolState {
                    queue: VecDeque::new(),
                    active: 0,
                    workers: 0,
                    closed: false,
                }),
                Condvar::new(),
            )),
            store,
            max_conns: max_conns.max(1),
            deadline,
            handles: Mutex::new(Vec::new()),
        }
    }

    fn submit(&self, mut stream: TcpStream) {
        let mut need_worker = false;
        {
            let (lock, cv) = &*self.state;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed || st.active + st.queue.len() >= self.max_conns {
                drop(st);
                let _ = stream.set_nonblocking(true);
                write_response(&mut stream, 503, "{\"ok\":false,\"error\":\"server busy\"}");
                return;
            }
            st.queue.push_back(stream);
            if st.workers < self.max_conns && st.active + st.queue.len() > st.workers {
                st.workers += 1;
                need_worker = true;
            }
            cv.notify_one();
        }
        if need_worker {
            let state = self.state.clone();
            let store = self.store.clone();
            let deadline = self.deadline;
            if let Ok(h) = std::thread::Builder::new().name("lobby-worker".into()).spawn(move || {
                loop {
                    let stream = {
                        let (lock, cv) = &*state;
                        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if let Some(s) = st.queue.pop_front() {
                                st.active += 1;
                                break Some(s);
                            }
                            if st.closed {
                                st.workers = st.workers.saturating_sub(1);
                                break None;
                            }
                            st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let Some(stream) = stream else { break };
                    handle_connection(stream, &store, deadline);
                    let (lock, _) = &*state;
                    let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                    st.active = st.active.saturating_sub(1);
                }
            }) {
                self.handles.lock().unwrap_or_else(|e| e.into_inner()).push(h);
            } else {
                let (lock, _) = &*self.state;
                let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                st.workers = st.workers.saturating_sub(1);
            }
        }
    }

    fn shutdown(&self) {
        {
            let (lock, cv) = &*self.state;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.closed = true;
            st.queue.clear();
            cv.notify_all();
        }
        let handles = std::mem::take(&mut *self.handles.lock().unwrap_or_else(|e| e.into_inner()));
        for h in handles {
            let _ = h.join();
        }
    }
}

/// A running HTTP lobby directory server.
pub struct LobbyServer {
    listener: TcpListener,
    store: Arc<Store>,
    max_conns: usize,
    deadline: Duration,
}

impl LobbyServer {
    pub fn bind(addr: &str, cfg: Config) -> std::io::Result<LobbyServer> {
        let listener = TcpListener::bind(addr)?;
        Ok(LobbyServer {
            listener,
            store: Arc::new(Store::new(cfg)),
            max_conns: MAX_CONCURRENT_CONNS,
            deadline: REQUEST_DEADLINE,
        })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Runs the accept loop forever (blocking) over a bounded worker pool.
    pub fn serve_forever(self) -> std::io::Result<()> {
        let pool = WorkerPool::new(self.store, self.max_conns, self.deadline);
        for stream in self.listener.incoming() {
            let Ok(stream) = stream else { continue };
            pool.submit(stream);
        }
        pool.shutdown();
        Ok(())
    }

    /// Spawns the server on a background thread (used for embedded / test runs); stops cleanly on Drop.
    pub fn spawn(self) -> RunningServer {
        let addr = self.listener.local_addr().expect("local_addr");
        let _ = self.listener.set_nonblocking(true);
        let stop = Arc::new(AtomicBool::new(false));
        let st2 = stop.clone();
        let pool = Arc::new(WorkerPool::new(self.store, self.max_conns, self.deadline));
        let pool2 = pool.clone();
        let listener = self.listener;
        let handle = std::thread::Builder::new()
            .name("lobby-server".into())
            .spawn(move || {
                while !st2.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => pool2.submit(stream),
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => break,
                    }
                }
                pool2.shutdown();
            })
            .expect("spawn lobby server");
        RunningServer { addr, stop, handle: Some(handle) }
    }
}

pub struct RunningServer {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn handle_connection(mut stream: TcpStream, store: &Store, deadline: Duration) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(deadline));
    let peer_ip = stream.peer_addr().map_or_else(|_| "127.0.0.1".to_string(), |a| a.ip().to_string());
    let deadline_at = Instant::now() + deadline;

    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let mut header_end = None;
    let mut content_len = 0usize;
    let mut timed_out = false;

    loop {
        let Some(remaining) = deadline_at.checked_duration_since(Instant::now()) else {
            timed_out = true;
            break;
        };
        if remaining.is_zero() {
            timed_out = true;
            break;
        }
        let _ = stream.set_read_timeout(Some(remaining));
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > MAX_REQUEST_BYTES {
                    write_response(&mut stream, 413, "{\"ok\":false,\"error\":\"request too large\"}");
                    return;
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos);
                    let head = String::from_utf8_lossy(&buf[..pos]);
                    let mut seen_cl: Option<usize> = None;
                    for line in head.lines().skip(1) {
                        if let Some((k, v)) = line.split_once(':') {
                            let key = k.trim();
                            let val = v.trim();
                            if key.eq_ignore_ascii_case("transfer-encoding") {
                                write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"transfer-encoding not supported\"}");
                                return;
                            }
                            if key.eq_ignore_ascii_case("content-length") {
                                let Ok(parsed) = val.parse::<usize>() else {
                                    write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"invalid content-length\"}");
                                    return;
                                };
                                if let Some(prev) = seen_cl
                                    && prev != parsed
                                {
                                    write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"conflicting content-length\"}");
                                    return;
                                }
                                seen_cl = Some(parsed);
                                content_len = parsed;
                            }
                        }
                    }
                    if pos.checked_add(4).and_then(|h| h.checked_add(content_len)).is_none_or(|tot| tot > MAX_REQUEST_BYTES) {
                        write_response(&mut stream, 413, "{\"ok\":false,\"error\":\"request too large\"}");
                        return;
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + 4 + content_len
                {
                    break;
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {
                timed_out = true;
                break;
            }
            Err(_) => break,
        }
    }

    if timed_out {
        write_response(&mut stream, 408, "{\"ok\":false,\"error\":\"request timeout\"}");
        return;
    }
    let Some(end) = header_end else {
        write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"malformed request\"}");
        return;
    };
    if buf.len() < end + 4 + content_len {
        write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"incomplete request body\"}");
        return;
    }
    let head = String::from_utf8_lossy(&buf[..end]);
    let mut lines = head.lines();
    let Some(req_line) = lines.next() else {
        write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"empty request\"}");
        return;
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    let mut token = String::new();
    let mut forwarded_ip: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("x-lobby-token") {
                token = val.to_string();
            } else if store.cfg.trust_proxy_headers && key.eq_ignore_ascii_case("cf-connecting-ip") {
                if val.parse::<IpAddr>().is_ok() {
                    forwarded_ip = Some(val.to_string());
                }
            } else if store.cfg.trust_proxy_headers && key.eq_ignore_ascii_case("x-forwarded-for") && forwarded_ip.is_none() {
                if let Some(first) = val.split(',').next().map(str::trim)
                    && first.parse::<IpAddr>().is_ok()
                {
                    forwarded_ip = Some(first.to_string());
                }
            }
        }
    }
    let client_ip = forwarded_ip.unwrap_or(peer_ip);
    if method != "OPTIONS" && !store.check_rate_limit(&client_ip) {
        write_response(&mut stream, 429, "{\"ok\":false,\"error\":\"rate limit exceeded\"}");
        return;
    }
    let body_slice = &buf[end + 4..end + 4 + content_len];
    let body = String::from_utf8_lossy(body_slice);

    let (status, resp) = match (method, path) {
        ("OPTIONS", _) => (204, String::new()),
        ("GET", "/health") => store.health(),
        ("GET", "/api/v1/lobbies") => store.list(),
        ("POST", "/api/v1/lobbies") => store.announce(&body, &client_ip),
        ("DELETE", p) if p.starts_with("/api/v1/lobbies/") => {
            let id = &p["/api/v1/lobbies/".len()..];
            store.delete(id, &token)
        }
        _ => (404, "{\"ok\":false,\"error\":\"not found\"}".into()),
    };
    write_response(&mut stream, status, &resp);
}

fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: application/json\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, X-Lobby-Token\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

fn validate_hex_id(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > 32 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn clamp_text(s: &str, max_chars: usize) -> String {
    s.trim().chars().filter(|&c| !c.is_control() && !is_bidi_control(c)).take(max_chars).collect()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        let JsonVal::Obj(entries) = self else { return None };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn get_u64(&self, key: &str) -> Option<u64> {
        match self.get(key)? {
            JsonVal::Num(n) if *n >= 0.0 && n.is_finite() && n.fract() == 0.0 && *n <= 9_007_199_254_740_991.0 => Some(*n as u64),
            _ => None,
        }
    }
    fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

fn parse_json(input: &str) -> Result<JsonVal, String> {
    let mut p = JsonParser { bytes: input.as_bytes(), pos: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.pos != p.bytes.len() {
        return Err("trailing".into());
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
        if depth > 16 {
            return Err("deep".into());
        }
        self.ws();
        match self.peek().ok_or("eof")? {
            b'"' => self.string().map(JsonVal::Str),
            b'{' => self.object(depth + 1),
            b'[' => self.array(depth + 1),
            b't' => self.lit(b"true", JsonVal::Bool(true)),
            b'f' => self.lit(b"false", JsonVal::Bool(false)),
            b'n' => self.lit(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err("bad".into()),
        }
    }
    fn lit(&mut self, want: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes[self.pos..].starts_with(want) {
            self.pos += want.len();
            Ok(val)
        } else {
            Err("lit".into())
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("str".into());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                0x00..=0x1f => return Err("ctrl".into()),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or("esc")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let end = self.pos.checked_add(4).ok_or("u")?;
                            let hex = self.bytes.get(self.pos..end).ok_or("u")?;
                            self.pos = end;
                            let code = u32::from_str_radix(std::str::from_utf8(hex).map_err(|_| "u")?, 16).map_err(|_| "u")?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        _ => return Err("esc".into()),
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'"' && self.bytes[self.pos] != b'\\' && self.bytes[self.pos] >= 0x20 {
                        self.pos += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "utf8")?);
                }
            }
        }
        Err("unterm".into())
    }
    fn number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "num")?;
        let n = s.parse::<f64>().map_err(|_| "num")?;
        if !n.is_finite() {
            return Err("num".into());
        }
        Ok(JsonVal::Num(n))
    }
    fn array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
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
                _ => return Err("arr".into()),
            }
        }
    }
    fn object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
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
                return Err("colon".into());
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
                _ => return Err("obj".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(addr: SocketAddr, method: &str, path: &str, body: &str, extra_header: Option<&str>) -> (u16, String) {
        let mut s = TcpStream::connect(addr).unwrap();
        let mut raw = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
        if let Some(h) = extra_header {
            raw.push_str(h);
            raw.push_str("\r\n");
        }
        if !body.is_empty() {
            raw.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        s.write_all(raw.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        let (head, payload) = resp.split_once("\r\n\r\n").unwrap();
        let code = head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        (code, payload.to_string())
    }

    #[test]
    fn announce_list_refresh_delete_and_token_guard() {
        let srv = LobbyServer::bind("127.0.0.1:0", Config { ttl: Duration::from_secs(30), max_lobbies: 10, max_per_ip: 2, trust_proxy_headers: true }).unwrap().spawn();

        let (code, body) = req(srv.addr, "GET", "/health", "", None);
        assert_eq!(code, 200);
        assert!(body.contains("\"lobbies\":0"));

        let payload = r#"{"lobby_id":"abcd1234","lobby_name":"Ebon Hawk Co-op","host_name":"Jack","module":"001ebo","players":1,"max_players":3,"tcp_port":5121,"has_password":true,"hotjoin":true,"fingerprint":"deadbeef","build":"0.1.0","protocol":3,"token":""}"#;
        let (code, body) = req(srv.addr, "POST", "/api/v1/lobbies", payload, None);
        assert_eq!(code, 200);
        let ack = parse_json(&body).unwrap();
        let token = ack.get_str("token").unwrap().to_string();
        assert!(!token.is_empty());
        assert_eq!(ack.get_str("public_ip"), Some("127.0.0.1"));

        // List shows the lobby and never exposes the token.
        let (code, body) = req(srv.addr, "GET", "/api/v1/lobbies", "", None);
        assert_eq!(code, 200);
        assert!(body.contains("Ebon Hawk Co-op"));
        assert!(body.contains("127.0.0.1:5121"));
        assert!(!body.contains(&token));

        // Wrong token cannot hijack or delete.
        let hijack = payload.replace("\"token\":\"\"", "\"token\":\"wrong\"");
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", &hijack, None).0, 403);
        assert_eq!(req(srv.addr, "DELETE", "/api/v1/lobbies/abcd1234", "", Some("X-Lobby-Token: wrong")).0, 403);

        // Matching token refreshes players to 2 and then deletes cleanly.
        let refresh = payload.replace("\"players\":1", "\"players\":2").replace("\"token\":\"\"", &format!("\"token\":\"{token}\""));
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", &refresh, None).0, 200);
        let (_, list_body) = req(srv.addr, "GET", "/api/v1/lobbies", "", None);
        assert!(list_body.contains("\"players\":2"));

        assert_eq!(req(srv.addr, "DELETE", "/api/v1/lobbies/abcd1234", "", Some(&format!("X-Lobby-Token: {token}"))).0, 200);
        let (_, empty_body) = req(srv.addr, "GET", "/api/v1/lobbies", "", None);
        assert_eq!(empty_body, "{\"lobbies\":[]}");
    }

    #[test]
    fn expired_lobbies_are_pruned_and_spam_is_capped() {
        let srv = LobbyServer::bind("127.0.0.1:0", Config { ttl: Duration::from_millis(80), max_lobbies: 10, max_per_ip: 1, trust_proxy_headers: false }).unwrap().spawn();
        let a = r#"{"lobby_id":"aaaa","lobby_name":"First","host_name":"A","module":"001ebo","players":1,"max_players":3,"tcp_port":5121,"has_password":false,"hotjoin":true,"fingerprint":"1","build":"0.1.0","protocol":3,"token":""}"#;
        let b = a.replace("aaaa", "bbbb").replace("First", "Second");
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", a, None).0, 200);
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", &b, None).0, 429);
        std::thread::sleep(Duration::from_millis(120));
        let (code, body) = req(srv.addr, "GET", "/api/v1/lobbies", "", None);
        assert_eq!(code, 200);
        assert_eq!(body, "{\"lobbies\":[]}");
    }

    fn req_full(addr: SocketAddr, method: &str, path: &str, body: &str, extra_headers: &[&str]) -> (u16, String, String) {
        let mut s = TcpStream::connect(addr).unwrap();
        let mut raw = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
        for h in extra_headers {
            raw.push_str(h);
            raw.push_str("\r\n");
        }
        if !body.is_empty() {
            raw.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        s.write_all(raw.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        let (head, payload) = resp.split_once("\r\n\r\n").unwrap();
        let code = head.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        (code, head.to_string(), payload.to_string())
    }

    #[test]
    fn default_config_ignores_spoofed_proxy_headers_and_sends_security_headers() {
        assert!(!Config::default().trust_proxy_headers);
        let srv = LobbyServer::bind("127.0.0.1:0", Config::default()).unwrap().spawn();
        let payload = r#"{"lobby_id":"deadbeef1234","lobby_name":"Test\u202e<script>","host_name":"Host","module":"001ebo","players":1,"max_players":3,"tcp_port":5121,"has_password":false,"hotjoin":true,"fingerprint":"0","build":"0.1.0","protocol":3,"token":""}"#;
        let (code, head, body) = req_full(
            srv.addr,
            "POST",
            "/api/v1/lobbies",
            payload,
            &["CF-Connecting-IP: 203.0.113.5", "X-Forwarded-For: 198.51.100.9"],
        );
        assert_eq!(code, 200);
        assert!(head.contains("X-Content-Type-Options: nosniff"), "{head}");
        assert!(head.contains("Content-Security-Policy: default-src 'none'"), "{head}");
        let ack = parse_json(&body).unwrap();
        assert_eq!(ack.get_str("public_ip"), Some("127.0.0.1"), "must ignore spoofed proxy headers by default");

        // BiDi override stripped and HTML chars escaped in JSON output.
        let (_, _, list_body) = req_full(srv.addr, "GET", "/api/v1/lobbies", "", &[]);
        assert!(!list_body.contains('\u{202e}'));
        assert!(!list_body.contains("<script>"));
        assert!(list_body.contains("\\u003cscript\\u003e"));
    }

    #[test]
    fn rejects_invalid_lobby_ids_null_json_floats_and_oversized_content_length() {
        let srv = LobbyServer::bind("127.0.0.1:0", Config::default()).unwrap().spawn();
        // Non-hex lobby_id must be rejected, not silently stripped into hex garbage.
        let bad_id = r#"{"lobby_id":"hello-world!","tcp_port":5121}"#;
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", bad_id, None).0, 400);
        assert_eq!(req(srv.addr, "DELETE", "/api/v1/lobbies/../../abcd", "", Some("X-Lobby-Token: x")).0, 400);
        // Non-object JSON bodies (null, array, primitive).
        for body in ["null", "[]", "42", "\"str\""] {
            assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", body, None).0, 400, "body={body}");
        }
        // Floating-point port / players / max_players / protocol rejected.
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", r#"{"lobby_id":"abcd","tcp_port":5121.5}"#, None).0, 400);
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", r#"{"lobby_id":"abcd","tcp_port":5121,"players":1.5}"#, None).0, 400);
        assert_eq!(req(srv.addr, "POST", "/api/v1/lobbies", r#"{"lobby_id":"abcd","tcp_port":5121,"fingerprint":"not_hex!"}"#, None).0, 400);
        // Oversized Content-Length rejected with 413.
        let (code, _, _) = req_full(srv.addr, "POST", "/api/v1/lobbies", "", &["Content-Length: 9999999"]);
        assert_eq!(code, 413);
    }

    #[test]
    fn tokens_use_csprng_and_are_unique_32_hex_chars() {
        let store = Store::new(Config::default());
        let mut seen = std::collections::HashSet::new();
        for _ in 0..64 {
            let tok = store.mint_token().expect("CSPRNG token");
            assert_eq!(tok.len(), 32);
            assert!(tok.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
            assert!(seen.insert(tok), "duplicate token minted");
        }
        assert!(constant_time_eq(b"abcdef", b"abcdef"));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abcdef", b"abcde"));
    }

    #[test]
    fn slowloris_stalled_request_hits_absolute_deadline_and_pool_caps_connections() {
        let mut srv_builder = LobbyServer::bind("127.0.0.1:0", Config::default()).unwrap();
        srv_builder.deadline = Duration::from_millis(200);
        srv_builder.max_conns = 2;
        let srv = srv_builder.spawn();

        // Trickle 1 byte every 50ms up to 150ms (keeps socket active, never finishes headers),
        // then wait for the 200ms absolute wall-clock deadline to fire with 408.
        let mut slow = TcpStream::connect(srv.addr).unwrap();
        slow.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        slow.write_all(b"GET /he").unwrap();
        for b in b"alt" {
            std::thread::sleep(Duration::from_millis(50));
            let _ = slow.write_all(&[*b]);
        }
        let mut resp = String::new();
        let _ = slow.read_to_string(&mut resp);
        assert!(resp.starts_with("HTTP/1.1 408"), "expected 408 timeout, got: {resp:?}");

        // Fill max_conns = 2 with idle connections; a 3rd connection must get fast 503.
        let _c1 = TcpStream::connect(srv.addr).unwrap();
        let _c2 = TcpStream::connect(srv.addr).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let (code, _, _) = req_full(srv.addr, "GET", "/health", "", &[]);
        assert_eq!(code, 503);
    }
}
