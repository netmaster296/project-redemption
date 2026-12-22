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

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_REQUEST_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct Config {
    /// Seconds without a heartbeat before a lobby expires automatically.
    pub ttl: Duration,
    /// Maximum total active lobbies held in memory.
    pub max_lobbies: usize,
    /// Maximum simultaneous lobbies allowed from one public IP (anti-spam).
    pub max_per_ip: usize,
    /// Trust `CF-Connecting-IP` / `X-Forwarded-For` when running behind a reverse proxy.
    pub trust_proxy_headers: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            ttl: Duration::from_secs(45),
            max_lobbies: 500,
            max_per_ip: 4,
            trust_proxy_headers: true,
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
    seq: AtomicU64,
}

impl Store {
    fn new(cfg: Config) -> Store {
        Store { cfg, lobbies: Mutex::new(HashMap::new()), seq: AtomicU64::new(1) }
    }

    fn mint_token(&self, ip: &str, lobby_id: &str) -> String {
        let n = self.seq.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let mut h1 = 0xcbf2_9ce4_8422_2325u64 ^ nanos ^ n.rotate_left(21);
        let mut h2 = 0x9e37_79b9_7f4a_7c15u64 ^ nanos.rotate_right(13) ^ u64::from(std::process::id());
        for &b in ip.as_bytes().iter().chain(lobby_id.as_bytes()) {
            h1 ^= u64::from(b);
            h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
            h2 = h2.wrapping_mul(0x94d0_49bb_1331_11eb) ^ u64::from(b);
        }
        format!("{h1:016x}{h2:016x}")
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
        let lobby_id = sanitize_hex_id(v.get_str("lobby_id").unwrap_or(""));
        if lobby_id.is_empty() {
            return (400, "{\"ok\":false,\"error\":\"missing lobby_id\"}".into());
        }
        let tcp_port = v.get_u64("tcp_port").unwrap_or(0);
        if !(1..=65535).contains(&tcp_port) {
            return (400, "{\"ok\":false,\"error\":\"invalid tcp_port\"}".into());
        }
        let lobby_name = clamp_text(v.get_str("lobby_name").unwrap_or("Co-op Lobby"), 64);
        let host_name = clamp_text(v.get_str("host_name").unwrap_or("Host"), 48);
        let module = clamp_text(v.get_str("module").unwrap_or(""), 32);
        let build = clamp_text(v.get_str("build").unwrap_or(""), 64);
        let fingerprint = sanitize_hex_id(v.get_str("fingerprint").unwrap_or("0"));
        let players = v.get_u64("players").unwrap_or(1).clamp(1, 16) as u8;
        let max_players = v.get_u64("max_players").unwrap_or(3).clamp(2, 16) as u8;
        let has_password = v.get_bool("has_password").unwrap_or(false);
        let hotjoin = v.get_bool("hotjoin").unwrap_or(true);
        let protocol = v.get_u64("protocol").unwrap_or(3).min(65535) as u16;
        let supplied_token = v.get_str("token").unwrap_or("");

        let mut map = self.lobbies.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map, self.cfg.ttl);

        let token = if let Some(existing) = map.get(&lobby_id) {
            if existing.token != supplied_token {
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
            self.mint_token(client_ip, &lobby_id)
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
        let lobby_id = sanitize_hex_id(raw_id);
        let mut map = self.lobbies.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map, self.cfg.ttl);
        let Some(existing) = map.get(&lobby_id) else {
            return (404, "{\"ok\":false,\"error\":\"lobby not found\"}".into());
        };
        if existing.token != token {
            return (403, "{\"ok\":false,\"error\":\"invalid token\"}".into());
        }
        map.remove(&lobby_id);
        (200, "{\"ok\":true}".into())
    }
}

/// A running HTTP lobby directory server.
pub struct LobbyServer {
    listener: TcpListener,
    store: Arc<Store>,
}

impl LobbyServer {
    pub fn bind(addr: &str, cfg: Config) -> std::io::Result<LobbyServer> {
        let listener = TcpListener::bind(addr)?;
        Ok(LobbyServer { listener, store: Arc::new(Store::new(cfg)) })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Runs the accept loop forever (blocking).
    pub fn serve_forever(self) -> std::io::Result<()> {
        for stream in self.listener.incoming() {
            let Ok(stream) = stream else { continue };
            let store = self.store.clone();
            let _ = std::thread::Builder::new().name("lobby-req".into()).spawn(move || {
                handle_connection(stream, &store);
            });
        }
        Ok(())
    }

    /// Spawns the server on a background thread (used for embedded / test runs); stops cleanly on Drop.
    pub fn spawn(self) -> RunningServer {
        let addr = self.listener.local_addr().expect("local_addr");
        let _ = self.listener.set_nonblocking(true);
        let stop = Arc::new(AtomicBool::new(false));
        let st2 = stop.clone();
        let store = self.store;
        let listener = self.listener;
        let handle = std::thread::Builder::new()
            .name("lobby-server".into())
            .spawn(move || {
                while !st2.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let s = store.clone();
                            let _ = std::thread::spawn(move || handle_connection(stream, &s));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => break,
                    }
                }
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

fn handle_connection(mut stream: TcpStream, store: &Store) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
    let peer_ip = stream.peer_addr().map_or_else(|_| "127.0.0.1".to_string(), |a| a.ip().to_string());

    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let mut header_end = None;
    let mut content_len = 0usize;

    loop {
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
                    for line in head.lines().skip(1) {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse().unwrap_or(0).min(MAX_REQUEST_BYTES);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + 4 + content_len
                {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let Some(end) = header_end else {
        write_response(&mut stream, 400, "{\"ok\":false,\"error\":\"malformed request\"}");
        return;
    };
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
    let body_slice = &buf[end + 4..(end + 4 + content_len).min(buf.len())];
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
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: application/json\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, X-Lobby-Token\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn sanitize_hex_id(s: &str) -> String {
    s.trim().chars().filter(|c| c.is_ascii_hexdigit()).take(32).collect::<String>().to_ascii_lowercase()
}

fn clamp_text(s: &str, max_chars: usize) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(max_chars).collect()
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
            JsonVal::Num(n) if *n >= 0.0 && n.is_finite() => Some(*n as u64),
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
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or("esc")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self.bytes.get(self.pos..self.pos + 4).ok_or("u")?;
                            self.pos += 4;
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
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'"' && self.bytes[self.pos] != b'\\' {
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
        Ok(JsonVal::Num(s.parse::<f64>().map_err(|_| "num")?))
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
}
