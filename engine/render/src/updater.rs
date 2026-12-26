//! Automatic GitHub Release checker and SHA-256-verified self-updater for Project Redemption.
//!
//! Design goals:
//! - **Zero startup delay:** Runs asynchronously on a background thread after Main Menu boots.
//! - **Zero new crate dependencies:** Pure-Rust SemVer 2.0 comparator, pure-Rust FIPS 180-4 SHA-256,
//!   `coop_net::parse_json` / `json_escape`, and system `curl` (`curl.exe` with `CREATE_NO_WINDOW`).
//! - **Security first:** Enforces HTTPS-only GitHub download URLs (loopback HTTP permitted only
//!   under explicit `REDEMPTION_UPDATE_URL` test overrides), verifies SHA-256 before touching any
//!   installed files, passes all dynamic parameters via JSON (zero script interpolation), and checks
//!   every ZIP entry against zip-slip path traversal.
//! - **Developer-safe:** Automatically skips background checks inside a `.git` checkout or Cargo
//!   workspace unless explicitly invoked via `--check-update`, `--update`, or
//!   `REDEMPTION_FORCE_UPDATE_CHECK=1`.
//! - **Read-in-place safe:** Never touches the user's KOTOR II folder or
//!   `%LOCALAPPDATA%\ProjectRedemption\` saves/settings.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::coop_net::{self, JsonVal, json_escape, parse_json};

/// Compile-time release version embedded from repo-root `VERSION` by `build.rs`.
pub const RELEASE_VERSION: &str = env!("REDEMPTION_RELEASE_VERSION");

/// Compile-time short Git revision embedded by `build.rs`.
pub const GIT_REV: &str = env!("REDEMPTION_GIT_REV");

/// Default GitHub Releases API endpoint for latest published release.
pub const DEFAULT_LATEST_API_URL: &str = "https://api.github.com/repos/netmaster296/project-redemption/releases/latest";

/// Portable Windows x64 release archive asset filename.
pub const WINDOWS_ASSET_NAME: &str = "ProjectRedemption-windows-x64.zip";

/// Checksums asset uploaded alongside the ZIP.
pub const SUMS_ASSET_NAME: &str = "SHA256SUMS.txt";

/// Optional tiny release manifest asset enabling same-tag hotfix detection via `exe_sha256`.
pub const MANIFEST_ASSET_NAME: &str = "release_manifest.json";

/// Receipt file stored beside `redemption.exe` inside portable release bundles.
pub const RELEASE_INFO_FILE: &str = "release_info.json";

const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    "https://github.com/netmaster296/project-redemption/",
    "https://objects.githubusercontent.com/",
    "https://release-assets.githubusercontent.com/",
];

/// Formatted version banner for CLI `--version` and Options -> Mods UI.
pub fn version_banner() -> String {
    format!("Project Redemption v{} ({})", RELEASE_VERSION, GIT_REV)
}

thread_local! {
    static PENDING_MANUAL_UPDATE: RefCell<Option<UpdateOffer>> = const { RefCell::new(None) };
}

/// Queues an accepted manual update (from Options -> Mods -> Check for Updates) so the Main Menu
/// exits cleanly and hands off to the self-updater.
pub fn set_pending_manual_update(offer: UpdateOffer) {
    PENDING_MANUAL_UPDATE.with(|slot| *slot.borrow_mut() = Some(offer));
}

pub fn take_pending_manual_update() -> Option<UpdateOffer> {
    PENDING_MANUAL_UPDATE.with(|slot| slot.borrow_mut().take())
}

// --- SemVer 2.0 parser & ordering -------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreIdent {
    Num(u64),
    Alpha(String),
}

impl Ord for PreIdent {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (PreIdent::Num(a), PreIdent::Num(b)) => a.cmp(b),
            (PreIdent::Num(_), PreIdent::Alpha(_)) => Ordering::Less,
            (PreIdent::Alpha(_), PreIdent::Num(_)) => Ordering::Greater,
            (PreIdent::Alpha(a), PreIdent::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreIdent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// SemVer 2.0 version supporting optional leading `v`, prerelease tags (`0.9.0-preview.2`),
/// and ignored build metadata (`+abc`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    prerelease: Vec<PreIdent>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<SemVer> {
        let s = raw.trim().trim_start_matches(['v', 'V']);
        let s = s.split('+').next().unwrap_or("").trim();
        if s.is_empty() {
            return None;
        }
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut nums = core.split('.');
        let major = nums.next()?.parse::<u64>().ok()?;
        let minor = nums.next().unwrap_or("0").parse::<u64>().ok()?;
        let patch = nums.next().unwrap_or("0").parse::<u64>().ok()?;
        if nums.next().is_some() {
            return None;
        }
        let mut prerelease = Vec::new();
        if let Some(p) = pre {
            for part in p.split('.') {
                if part.is_empty() {
                    return None;
                }
                if part.bytes().all(|b| b.is_ascii_digit()) {
                    prerelease.push(PreIdent::Num(part.parse::<u64>().ok()?));
                } else {
                    prerelease.push(PreIdent::Alpha(part.to_ascii_lowercase()));
                }
            }
        }
        Some(SemVer { major, minor, patch, prerelease })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // 0.9.0 > 0.9.0-preview.9
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.prerelease.iter().zip(other.prerelease.iter()) {
                        let c = a.cmp(b);
                        if c != Ordering::Equal {
                            return c;
                        }
                    }
                    self.prerelease.len().cmp(&other.prerelease.len())
                }
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// --- Pure-Rust FIPS 180-4 SHA-256 -------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64).wrapping_mul(8));
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.h, &block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.h, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finish_hex(mut self) -> String {
        let bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            Self::compress(&mut self.h, &block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bits.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.h, &block);
        let mut out = String::with_capacity(64);
        for word in self.h {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }
}

#[cfg(test)]
pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finish_hex()
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish_hex())
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn normalize_sha256(raw: &str) -> Option<String> {
    let trimmed = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim()).trim();
    if is_valid_sha256_hex(trimmed) {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

// --- Local install & state persistence --------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalBuild {
    pub version: String,
    pub tag: String,
    pub commit: String,
    pub asset_sha256: Option<String>,
    pub exe_sha256: Option<String>,
}

/// Returns `true` when `dir` looks like a developer source checkout (`.git` or `engine/Cargo.toml`)
/// so automatic startup checks never clobber an engineer's locally compiled `redemption.exe`.
pub fn is_dev_checkout(dir: &Path) -> bool {
    let check = |p: &Path| {
        p.join(".git").exists()
            || (p.join("engine").join("Cargo.toml").is_file() && p.join("tools").join("package_release.ps1").is_file())
    };
    if check(dir) {
        return true;
    }
    // Also detect running straight from `engine/target/release` or `engine/target/debug`.
    let mut cur = dir;
    for _ in 0..4 {
        let Some(parent) = cur.parent() else { break };
        if check(parent) {
            return true;
        }
        cur = parent;
    }
    false
}

/// Reads `release_info.json` next to `install_dir` if present, falling back to compile-time metadata.
pub fn read_local_build(install_dir: &Path) -> LocalBuild {
    let mut build = LocalBuild {
        version: RELEASE_VERSION.to_string(),
        tag: format!("v{}", RELEASE_VERSION.trim_start_matches(['v', 'V'])),
        commit: GIT_REV.to_string(),
        asset_sha256: None,
        exe_sha256: None,
    };
    let info_path = install_dir.join(RELEASE_INFO_FILE);
    if let Ok(text) = fs::read_to_string(&info_path)
        && let Ok(json) = parse_json(&text)
    {
        if let Some(v) = json.get_str("version").map(str::trim).filter(|s| !s.is_empty()) {
            build.version = v.to_string();
        }
        if let Some(t) = json.get_str("tag").map(str::trim).filter(|s| !s.is_empty()) {
            build.tag = t.to_string();
        }
        if let Some(c) = json.get_str("commit").map(str::trim).filter(|s| !s.is_empty()) {
            build.commit = c.to_string();
        }
        if let Some(h) = json.get_str("asset_sha256").and_then(normalize_sha256) {
            build.asset_sha256 = Some(h);
        }
        if let Some(h) = json.get_str("exe_sha256").and_then(normalize_sha256) {
            build.exe_sha256 = Some(h);
        }
    }
    build
}

/// Per-user state file remembering declined update releases outside the install/game folders.
pub fn updater_state_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return PathBuf::from(local).join("ProjectRedemption").join("updater_state.json");
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("project-redemption").join("updater_state.json");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".config").join("project-redemption").join("updater_state.json");
    }
    std::env::temp_dir().join("project-redemption-updater-state.json")
}

fn read_declined_key_at(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let json = parse_json(&text).ok()?;
    json.get_str("declined_key").map(str::to_string).filter(|s| !s.is_empty())
}

fn write_declined_key_at(path: &Path, key: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = format!("{{\n  \"declined_key\": {}\n}}\n", json_escape(key));
    let _ = fs::write(path, body);
}

pub fn is_release_declined(offer: &UpdateOffer) -> bool {
    read_declined_key_at(&updater_state_path()).as_deref() == Some(offer.release_key.as_str())
}

pub fn record_declined(offer: &UpdateOffer) {
    write_declined_key_at(&updater_state_path(), &offer.release_key);
}

pub fn clear_declined() {
    let path = updater_state_path();
    let _ = fs::remove_file(path);
}

// --- Network fetch (bounded HTTPS via curl; loopback HTTP for offline tests) ------------------------

fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let host = rest.split('/').next().unwrap_or("");
    host.starts_with("127.0.0.1:")
        || host == "127.0.0.1"
        || host.starts_with("localhost:")
        || host == "localhost"
        || host.starts_with("[::1]:")
        || host == "[::1]"
}

/// Validates that a release archive download URL is strictly hosted on official GitHub release
/// domains over HTTPS (or loopback HTTP only when `allow_loopback` is true in tests).
pub fn validate_download_url(url: &str, allow_loopback: bool) -> Result<(), String> {
    let u = url.trim();
    if u.is_empty() || u.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("download URL contains invalid characters".into());
    }
    if ALLOWED_DOWNLOAD_PREFIXES.iter().any(|p| u.starts_with(p)) {
        return Ok(());
    }
    if allow_loopback && is_loopback_http(u) {
        return Ok(());
    }
    Err(format!("refusing untrusted update download URL: {u}"))
}

fn fetch_text_bounded(url: &str, allow_loopback: bool) -> Result<(u16, String), String> {
    let url = url.trim();
    if url.is_empty() || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("invalid URL".into());
    }
    let ua = format!("ProjectRedemption-Updater/{RELEASE_VERSION}");
    let headers = [
        ("User-Agent", ua.as_str()),
        ("Accept", "application/vnd.github+json"),
    ];
    if is_loopback_http(url) {
        if !allow_loopback {
            return Err("loopback HTTP update endpoint not permitted".into());
        }
        return coop_net::http_request("GET", url, None, &headers);
    }
    if !url.starts_with("https://") {
        return Err("update endpoint must use https://".into());
    }

    const MAX_RESP: usize = 512 * 1024;
    let bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut cmd = Command::new(bin);
    cmd.args([
        "--silent",
        "--show-error",
        "--location",
        "--max-redirs",
        "5",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "4",
        "--max-time",
        "10",
        "--max-filesize",
        "524288",
        "-w",
        "\n%{http_code}",
    ]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    cmd.stdin(Stdio::null())
        .arg("--")
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("failed to run {bin}: {e}"))?;
    let mut out_bytes = Vec::new();
    let mut truncated = false;
    if let Some(stdout) = child.stdout.take() {
        let mut limited = stdout.take((MAX_RESP + 65) as u64);
        let _ = limited.read_to_end(&mut out_bytes);
        if out_bytes.len() > MAX_RESP + 64 {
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
        return Err("update metadata exceeded 512 KB cap".into());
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

// --- GitHub Release parsing & update evaluation -----------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRelease {
    pub tag_name: String,
    pub name: String,
    pub body: String,
    pub zip_url: String,
    pub zip_size: u64,
    pub zip_digest: Option<String>,
    pub zip_updated_at: String,
    pub sums_url: Option<String>,
    pub manifest_url: Option<String>,
}

/// Parses a GitHub `/releases/latest` JSON payload into a [`RemoteRelease`].
pub fn parse_github_release_json(text: &str) -> Result<RemoteRelease, String> {
    let val = parse_json(text)?;
    if val.get_bool("draft") == Some(true) {
        return Err("latest release is a draft".into());
    }
    let tag_name = val
        .get_str("tag_name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("release JSON missing tag_name")?
        .to_string();
    let name = val
        .get_str("name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_string();
    let body = val.get_str("body").unwrap_or("").to_string();
    let assets = val.get_arr("assets").ok_or("release JSON missing assets")?;

    let mut zip_asset: Option<&JsonVal> = None;
    let mut sums_url: Option<String> = None;
    let mut manifest_url: Option<String> = None;
    for asset in assets {
        let Some(aname) = asset.get_str("name") else { continue };
        let url = asset.get_str("browser_download_url").map(str::trim).filter(|s| !s.is_empty());
        if aname.eq_ignore_ascii_case(WINDOWS_ASSET_NAME) {
            zip_asset = Some(asset);
        } else if aname.eq_ignore_ascii_case(SUMS_ASSET_NAME) {
            sums_url = url.map(str::to_string);
        } else if aname.eq_ignore_ascii_case(MANIFEST_ASSET_NAME) {
            manifest_url = url.map(str::to_string);
        }
    }
    let zip = zip_asset.ok_or_else(|| format!("release {tag_name} has no {WINDOWS_ASSET_NAME} asset"))?;
    let zip_url = zip
        .get_str("browser_download_url")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("zip asset missing browser_download_url")?
        .to_string();
    let zip_size = zip.get_u64("size").unwrap_or(0);
    let zip_digest = zip.get_str("digest").and_then(normalize_sha256);
    let zip_updated_at = zip.get_str("updated_at").unwrap_or("").trim().to_string();

    Ok(RemoteRelease {
        tag_name,
        name,
        body,
        zip_url,
        zip_size,
        zip_digest,
        zip_updated_at,
        sums_url,
        manifest_url,
    })
}

/// Parses a `SHA256SUMS.txt` file and extracts the lowercase 64-hex SHA-256 for `filename`.
pub fn parse_sha256sums_for(text: &str, filename: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let clean_name = name.trim_start_matches('*');
        if clean_name.eq_ignore_ascii_case(filename) {
            return normalize_sha256(hash);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteManifest {
    pub version: Option<String>,
    pub commit: Option<String>,
    pub zip_sha256: Option<String>,
    pub exe_sha256: Option<String>,
}

pub fn parse_remote_manifest_json(text: &str) -> Result<RemoteManifest, String> {
    let val = parse_json(text)?;
    Ok(RemoteManifest {
        version: val.get_str("version").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        commit: val.get_str("commit").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        zip_sha256: val.get_str("zip_sha256").and_then(normalize_sha256),
        exe_sha256: val.get_str("exe_sha256").and_then(normalize_sha256),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateReason {
    NewVersion,
    SameTagHotfix,
    Forced,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOffer {
    pub local_version: String,
    pub remote_version: String,
    pub remote_tag: String,
    pub remote_name: String,
    pub remote_commit: String,
    pub download_url: String,
    pub zip_sha256: String,
    pub zip_size: u64,
    pub asset_updated_at: String,
    pub reason: UpdateReason,
    /// Stable identifier (`"<tag>|<zip_sha256>"`) used to remember declined prompts.
    pub release_key: String,
    /// True only when an explicit loopback `REDEMPTION_UPDATE_URL` override was active (tests).
    pub allow_loopback: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate { local_version: String, latest_tag: String },
    Available(UpdateOffer),
}

/// Pure update comparison logic (fully testable offline without network).
pub fn evaluate_update(
    local: &LocalBuild,
    current_exe_sha256: Option<&str>,
    remote: &RemoteRelease,
    resolved_zip_sha256: Option<&str>,
    remote_manifest: Option<&RemoteManifest>,
    force: bool,
    allow_loopback: bool,
) -> Result<CheckOutcome, String> {
    validate_download_url(&remote.zip_url, allow_loopback)?;

    let local_ver = SemVer::parse(&local.version);
    let remote_ver_str = remote.tag_name.trim_start_matches(['v', 'V']).to_string();
    let remote_ver = SemVer::parse(&remote.tag_name);

    let reason = if force {
        Some(UpdateReason::Forced)
    } else {
        match (local_ver, remote_ver) {
            (Some(lv), Some(rv)) => match rv.cmp(&lv) {
                Ordering::Greater => Some(UpdateReason::NewVersion),
                Ordering::Less => None,
                Ordering::Equal => {
                    // Same version tag: detect refreshed hotfix builds cleanly via exe_sha256
                    // (from release_manifest.json) or recorded zip asset_sha256.
                    let hotfix_by_exe = remote_manifest
                        .and_then(|m| m.exe_sha256.as_deref())
                        .zip(current_exe_sha256.or(local.exe_sha256.as_deref()))
                        .is_some_and(|(rem, loc)| !rem.eq_ignore_ascii_case(loc));
                    let hotfix_by_zip = resolved_zip_sha256
                        .zip(local.asset_sha256.as_deref())
                        .is_some_and(|(rem, loc)| !rem.eq_ignore_ascii_case(loc));
                    if hotfix_by_exe || hotfix_by_zip {
                        Some(UpdateReason::SameTagHotfix)
                    } else {
                        None
                    }
                }
            },
            _ => {
                // Fallback string mismatch if a custom non-SemVer tag is ever published.
                if !remote_ver_str.eq_ignore_ascii_case(local.version.trim_start_matches(['v', 'V'])) {
                    Some(UpdateReason::NewVersion)
                } else {
                    None
                }
            }
        }
    };

    let Some(reason) = reason else {
        return Ok(CheckOutcome::UpToDate {
            local_version: local.version.clone(),
            latest_tag: remote.tag_name.clone(),
        });
    };

    let zip_sha256 = resolved_zip_sha256
        .and_then(normalize_sha256)
        .ok_or_else(|| format!("release {} lacks a verified SHA-256 checksum; refusing automatic install", remote.tag_name))?;
    let remote_commit = remote_manifest
        .and_then(|m| m.commit.clone())
        .unwrap_or_else(|| "release".to_string());
    let release_key = format!("{}|{}", remote.tag_name, zip_sha256);

    Ok(CheckOutcome::Available(UpdateOffer {
        local_version: local.version.clone(),
        remote_version: remote_ver_str,
        remote_tag: remote.tag_name.clone(),
        remote_name: remote.name.clone(),
        remote_commit,
        download_url: remote.zip_url.clone(),
        zip_sha256,
        zip_size: remote.zip_size,
        asset_updated_at: remote.zip_updated_at.clone(),
        reason,
        release_key,
        allow_loopback,
    }))
}

fn active_api_url() -> (String, bool) {
    if let Ok(custom) = std::env::var("REDEMPTION_UPDATE_URL")
        && !custom.trim().is_empty()
    {
        let u = custom.trim().to_string();
        let loopback = is_loopback_http(&u);
        return (u, loopback);
    }
    (DEFAULT_LATEST_API_URL.to_string(), false)
}

/// Synchronously checks the latest GitHub release against the currently running install directory.
pub fn check_latest_for(exe_path: &Path, force: bool) -> Result<CheckOutcome, String> {
    let install_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    let local = read_local_build(install_dir);
    let (api_url, allow_loopback) = active_api_url();
    let (status, body) = fetch_text_bounded(&api_url, allow_loopback)?;
    if status != 200 {
        return Err(format!("GitHub release check returned HTTP {status}"));
    }
    let remote = parse_github_release_json(&body)?;

    // Fetch optional tiny release_manifest.json if present on the release.
    let remote_manifest = if let Some(ref murl) = remote.manifest_url
        && validate_download_url(murl, allow_loopback).is_ok()
        && let Ok((200, mbody)) = fetch_text_bounded(murl, allow_loopback)
    {
        parse_remote_manifest_json(&mbody).ok()
    } else {
        None
    };

    // Resolve SHA-256 of ProjectRedemption-windows-x64.zip:
    // 1. GitHub API asset `digest` (`sha256:...`)
    // 2. `release_manifest.json` `zip_sha256`
    // 3. `SHA256SUMS.txt` asset
    let mut zip_sha256 = remote
        .zip_digest
        .clone()
        .or_else(|| remote_manifest.as_ref().and_then(|m| m.zip_sha256.clone()));
    if zip_sha256.is_none()
        && let Some(ref surl) = remote.sums_url
        && validate_download_url(surl, allow_loopback).is_ok()
        && let Ok((200, sbody)) = fetch_text_bounded(surl, allow_loopback)
    {
        zip_sha256 = parse_sha256sums_for(&sbody, WINDOWS_ASSET_NAME);
    }

    // Only hash the local executable when same-tag manifest check needs it (keeps normal checks < 200 ms).
    let needs_exe_hash = remote_manifest.as_ref().and_then(|m| m.exe_sha256.as_ref()).is_some()
        && SemVer::parse(&local.version) == SemVer::parse(&remote.tag_name);
    let current_exe_sha = if needs_exe_hash && exe_path.is_file() {
        sha256_file(exe_path).ok()
    } else {
        None
    };

    evaluate_update(
        &local,
        current_exe_sha.as_deref(),
        &remote,
        zip_sha256.as_deref(),
        remote_manifest.as_ref(),
        force,
        allow_loopback,
    )
}

/// Checks the latest release for the currently executing `redemption.exe`.
pub fn check_latest(force: bool) -> Result<CheckOutcome, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    check_latest_for(&exe, force)
}

/// Whether automatic startup background update checks should run for the current executable.
pub fn should_auto_check_on_startup() -> bool {
    if std::env::var_os("REDEMPTION_NO_UPDATE").is_some() {
        return false;
    }
    if std::env::var("REDEMPTION_FORCE_UPDATE_CHECK").ok().as_deref() == Some("1") {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(dir) = exe.parent() else { return false };
    !is_dev_checkout(dir)
}

/// Non-blocking handle for an in-flight background update check.
pub struct BackgroundCheck {
    rx: Receiver<Result<CheckOutcome, String>>,
    finished: bool,
}

impl BackgroundCheck {
    pub fn spawn() -> BackgroundCheck {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("pr-update-check".into())
            .spawn(move || {
                let _ = tx.send(check_latest(false));
            });
        BackgroundCheck { rx, finished: false }
    }

    /// Polls once without blocking. Returns `Some(result)` exactly once when complete.
    pub fn poll(&mut self) -> Option<Result<CheckOutcome, String>> {
        if self.finished {
            return None;
        }
        match self.rx.try_recv() {
            Ok(res) => {
                self.finished = true;
                Some(res)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.finished = true;
                Some(Err("update check thread ended unexpectedly".into()))
            }
        }
    }
}

/// Prompts the player with a native confirmation dialog when an update is available.
pub fn prompt_user_for_update(offer: &UpdateOffer) -> bool {
    let size_text = if offer.zip_size > 0 {
        format!(" ({:.1} MB)", offer.zip_size as f64 / (1024.0 * 1024.0))
    } else {
        String::new()
    };
    let kind_line = match offer.reason {
        UpdateReason::SameTagHotfix => format!(
            "An updated hotfix build for {} is available!{size_text}",
            offer.remote_tag
        ),
        _ => format!(
            "A new version of Project Redemption is available!{size_text}\n\nInstalled: v{}\nAvailable: {}",
            offer.local_version.trim_start_matches(['v', 'V']),
            offer.remote_tag,
        ),
    };
    let message = format!(
        "{kind_line}\n\n\
         Download, verify (SHA-256), and install the update now?\n\
         Project Redemption will restart automatically when ready.\n\n\
         (Your saves, settings, and KOTOR II folder will not be touched.)"
    );
    tsl_render::show_confirm_dialog("Project Redemption — Update Available", &message)
}

// --- Windows self-update staging & atomic swap script -----------------------------------------------

/// Static PowerShell self-updater script. Reads all dynamic values from `update_job.json` via
/// `ConvertFrom-Json` (zero string interpolation / command-injection surface), enforces SHA-256
/// verification before modifying any file, guards every ZIP entry against zip-slip traversal,
/// backs up `redemption.exe` with automatic rollback on failure, writes `release_info.json`,
/// and relaunches the updated binary.
pub const WINDOWS_APPLY_UPDATE_PS1: &str = r#"param(
    [Parameter(Mandatory = $true)]
    [string]$JobFile
)
$ErrorActionPreference = 'Stop'

Write-Host '====================================================================' -ForegroundColor Cyan
Write-Host '  Project Redemption -- Automatic Updater' -ForegroundColor Cyan
Write-Host '====================================================================' -ForegroundColor Cyan
Write-Host ''

$job = Get-Content -LiteralPath $JobFile -Raw -Encoding UTF8 | ConvertFrom-Json
$workDir = Split-Path -Parent $JobFile
$zipPath = Join-Path $workDir 'update.zip'
$extractDir = Join-Path $workDir 'extracted'
$installDir = [System.IO.Path]::GetFullPath([string]$job.install_dir)
$expectedSha = ([string]$job.zip_sha256).Trim().ToLowerInvariant()
$downloadUrl = [string]$job.download_url
$waitPid = [int]$job.wait_pid
$relaunch = [bool]$job.relaunch
$allowLoopback = [bool]$job.allow_loopback

if ($expectedSha -notmatch '^[0-9a-f]{64}$') {
    throw "Invalid expected SHA-256 checksum in update job."
}

Write-Host ("Target Version: {0}" -f $job.remote_tag)
Write-Host ("Install Folder: {0}" -f $installDir)
Write-Host ''

# 1. Wait for exiting redemption.exe to release file handles
if ($waitPid -gt 0) {
    Write-Host 'Waiting for Project Redemption to close...'
    for ($i = 0; $i -lt 80; $i++) {
        $proc = Get-Process -Id $waitPid -ErrorAction SilentlyContinue
        if (-not $proc) { break }
        Start-Sleep -Milliseconds 250
    }
    $still = Get-Process -Id $waitPid -ErrorAction SilentlyContinue
    if ($still) {
        Write-Host 'Closing previous process cleanly...'
        Stop-Process -Id $waitPid -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 500
    }
}

# 2. Download update archive
Write-Host ("Downloading {0}..." -f $downloadUrl)
if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
$curl = Get-Command 'curl.exe' -ErrorAction SilentlyContinue
if ($curl) {
    $curlArgs = @('--location', '--fail', '--retry', '2', '--progress-bar', '--output', $zipPath)
    if (-not $allowLoopback) {
        $curlArgs += @('--proto', '=https', '--proto-redir', '=https')
    }
    $curlArgs += @('--', $downloadUrl)
    & $curl.Source @curlArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Download failed (curl exited with code $LASTEXITCODE)."
    }
} else {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $wc = New-Object System.Net.WebClient
    $wc.Headers.Add('User-Agent', 'ProjectRedemption-Updater')
    $wc.DownloadFile($downloadUrl, $zipPath)
}

# Helper: pure-.NET SHA-256 (avoids Microsoft.PowerShell.Utility module issues under Windows PowerShell 5.1)
function Get-FileSha256Hex([string]$FilePath) {
    $sha256 = [System.Security.Cryptography.SHA256]::Create()
    try {
        $stream = [System.IO.File]::OpenRead($FilePath)
        try {
            $hashBytes = $sha256.ComputeHash($stream)
        } finally {
            $stream.Dispose()
        }
        return ([System.BitConverter]::ToString($hashBytes) -replace '-', '').ToLowerInvariant()
    } finally {
        $sha256.Dispose()
    }
}

# 3. Verify SHA-256 BEFORE touching any installed files
Write-Host 'Verifying SHA-256 integrity...'
$actualSha = Get-FileSha256Hex $zipPath
if ($actualSha -ne $expectedSha) {
    Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue
    throw "SHA-256 verification FAILED!`n  Expected: $expectedSha`n  Actual:   $actualSha`nUpdate aborted; your existing installation was not modified."
}
Write-Host ("SHA-256 verified: {0}" -f $actualSha) -ForegroundColor Green

# 4. Extract ZIP with strict zip-slip path traversal guard
Write-Host 'Extracting update bundle...'
if (Test-Path -LiteralPath $extractDir) { Remove-Item -LiteralPath $extractDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null
$extractRoot = [System.IO.Path]::GetFullPath($extractDir)
if (-not $extractRoot.EndsWith('\')) { $extractRoot = $extractRoot + '\' }

Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
try {
    foreach ($entry in $archive.Entries) {
        $rel = $entry.FullName.Replace('/', '\').TrimStart('\')
        if ([string]::IsNullOrWhiteSpace($rel)) { continue }
        $destPath = [System.IO.Path]::GetFullPath((Join-Path $extractRoot $rel))
        if (-not $destPath.StartsWith($extractRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "Blocked unsafe archive entry (zip-slip): $($entry.FullName)"
        }
        if ($entry.FullName.EndsWith('/') -or $entry.FullName.EndsWith('\')) {
            New-Item -ItemType Directory -Force -Path $destPath | Out-Null
        } else {
            $parent = Split-Path -Parent $destPath
            if ($parent) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $destPath, $true)
        }
    }
} finally {
    $archive.Dispose()
}

# 5. Sanity-check extracted bundle before overwriting install directory
$newExe = Join-Path $extractDir 'redemption.exe'
$newPack = Join-Path $extractDir 'pack\redeemed_anim.toml'
if (-not (Test-Path -LiteralPath $newExe) -or -not (Test-Path -LiteralPath $newPack)) {
    throw 'Extracted archive is missing redemption.exe or pack\redeemed_anim.toml; aborting update.'
}

# 6. Install with executable backup + automatic rollback on error
Write-Host 'Installing updated files...'
$curExe = Join-Path $installDir 'redemption.exe'
$bakExe = Join-Path $installDir 'redemption.exe.bak'
if (Test-Path -LiteralPath $bakExe) { Remove-Item -LiteralPath $bakExe -Force -ErrorAction SilentlyContinue }
$backedUp = $false
if (Test-Path -LiteralPath $curExe) {
    Move-Item -LiteralPath $curExe -Destination $bakExe -Force
    $backedUp = $true
}

try {
    Get-ChildItem -LiteralPath $extractDir -Recurse -File -Force | ForEach-Object {
        $relPath = $_.FullName.Substring($extractRoot.Length)
        $target = Join-Path $installDir $relPath
        $targetParent = Split-Path -Parent $target
        if ($targetParent) { New-Item -ItemType Directory -Force -Path $targetParent | Out-Null }
        [System.IO.File]::Copy($_.FullName, $target, $true)
    }
    if ($backedUp -and (Test-Path -LiteralPath $bakExe)) {
        Remove-Item -LiteralPath $bakExe -Force -ErrorAction SilentlyContinue
    }
} catch {
    if ($backedUp -and (Test-Path -LiteralPath $bakExe) -and -not (Test-Path -LiteralPath $curExe)) {
        Move-Item -LiteralPath $bakExe -Destination $curExe -Force -ErrorAction SilentlyContinue
    }
    throw
}

# 7. Record updated release_info.json receipt beside redemption.exe
$newExeSha = Get-FileSha256Hex $curExe
$infoObj = [ordered]@{
    version          = [string]$job.remote_version
    tag              = [string]$job.remote_tag
    commit           = [string]$job.remote_commit
    asset_sha256     = $actualSha
    exe_sha256       = $newExeSha
    asset_updated_at = [string]$job.asset_updated_at
}
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $installDir 'release_info.json'), ($infoObj | ConvertTo-Json -Depth 4), $utf8NoBom)

# 8. Cleanup temporary staging
Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $extractDir -Recurse -Force -ErrorAction SilentlyContinue

Write-Host ''
Write-Host ("Update to {0} complete!" -f $job.remote_tag) -ForegroundColor Green

if ($relaunch -and (Test-Path -LiteralPath $curExe)) {
    Write-Host 'Relaunching Project Redemption...'
    Start-Process -FilePath $curExe -ArgumentList @('--gui', 'mainmenu', '--sound', '--no-intro', '--no-update') -WorkingDirectory $installDir
}
"#;

/// Writes the update job JSON and static PowerShell script into `staging_dir` and returns
/// `(script_path, job_path)`.
pub fn write_windows_update_job(
    staging_dir: &Path,
    install_dir: &Path,
    offer: &UpdateOffer,
    wait_pid: u32,
    relaunch: bool,
) -> Result<(PathBuf, PathBuf), String> {
    validate_download_url(&offer.download_url, offer.allow_loopback)?;
    if !is_valid_sha256_hex(&offer.zip_sha256) {
        return Err("refusing update without valid 64-hex SHA-256".into());
    }
    fs::create_dir_all(staging_dir).map_err(|e| format!("{}: {e}", staging_dir.display()))?;
    let script_path = staging_dir.join("apply_update.ps1");
    let job_path = staging_dir.join("update_job.json");

    let job_json = format!(
        "{{\n\
         \x20 \"install_dir\": {},\n\
         \x20 \"download_url\": {},\n\
         \x20 \"zip_sha256\": {},\n\
         \x20 \"remote_version\": {},\n\
         \x20 \"remote_tag\": {},\n\
         \x20 \"remote_commit\": {},\n\
         \x20 \"asset_updated_at\": {},\n\
         \x20 \"wait_pid\": {wait_pid},\n\
         \x20 \"relaunch\": {},\n\
         \x20 \"allow_loopback\": {}\n\
         }}\n",
        json_escape(&install_dir.to_string_lossy()),
        json_escape(&offer.download_url),
        json_escape(&offer.zip_sha256),
        json_escape(&offer.remote_version),
        json_escape(&offer.remote_tag),
        json_escape(&offer.remote_commit),
        json_escape(&offer.asset_updated_at),
        if relaunch { "true" } else { "false" },
        if offer.allow_loopback { "true" } else { "false" },
    );
    fs::write(&job_path, job_json).map_err(|e| format!("{}: {e}", job_path.display()))?;
    fs::write(&script_path, WINDOWS_APPLY_UPDATE_PS1).map_err(|e| format!("{}: {e}", script_path.display()))?;
    Ok((script_path, job_path))
}

/// Launches the external Windows PowerShell updater window to replace the running installation
/// and automatically relaunch `redemption.exe` once finished.
#[cfg(windows)]
pub fn launch_self_update(offer: &UpdateOffer) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let install_dir = exe.parent().ok_or("executable has no parent directory")?;
    let staging = std::env::temp_dir().join(format!("ProjectRedemptionUpdate-{}", std::process::id()));
    let (script_path, job_path) = write_windows_update_job(&staging, install_dir, offer, std::process::id(), true)?;

    clear_declined();

    // Launch visible PowerShell console so the user sees live download progress and SHA-256 verification.
    // On failure the wrapper pauses so any error message stays readable.
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    let wrapper = format!(
        "try {{ & '{}' -JobFile '{}' }} catch {{ Write-Host ''; Write-Host ('UPDATE ERROR: ' + $_.Exception.Message) -ForegroundColor Red; Write-Host ''; Read-Host 'Press Enter to close' }}",
        script_path.to_string_lossy().replace('\'', "''"),
        job_path.to_string_lossy().replace('\'', "''"),
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &wrapper])
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map_err(|e| format!("failed to launch updater window: {e}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_self_update(offer: &UpdateOffer) -> Result<(), String> {
    Err(format!(
        "Automatic binary self-update is currently supported on Windows x64 portable bundles. \
         Download {} manually from: {}",
        offer.remote_tag, offer.download_url
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_handles_prereleases_and_numeric_identifiers() {
        let v = |s| SemVer::parse(s).expect(s);
        assert!(v("v0.9.0-preview.2") > v("0.9.0-preview.1"));
        assert!(v("0.9.0-preview.10") > v("0.9.0-preview.2"));
        assert!(v("0.9.0") > v("0.9.0-preview.99"));
        assert!(v("v0.10.0-preview.1") > v("v0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.9.0-preview.1+abc"), v("0.9.0-preview.1"));
        assert!(SemVer::parse("not-a-version").is_none());
    }

    #[test]
    fn sha256_matches_nist_test_vectors() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_bytes(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parses_github_release_and_evaluates_new_version_hotfix_and_security() {
        let zip_hash = "158b9a15e8afefba0d6a4ca2f6c29ddc1dc34f9d80a25d659955e06ef6a8cbee";
        let payload = format!(
            r#"{{
              "tag_name": "v0.9.0-preview.2",
              "name": "Project Redemption v0.9.0-preview.2 (Windows x64)",
              "draft": false,
              "body": "Added Telos TSF Ambush and auto-updater.",
              "assets": [
                {{
                  "name": "ProjectRedemption-windows-x64.zip",
                  "size": 455561436,
                  "updated_at": "2026-12-26T00:18:20Z",
                  "digest": "sha256:{zip_hash}",
                  "browser_download_url": "https://github.com/netmaster296/project-redemption/releases/download/v0.9.0-preview.2/ProjectRedemption-windows-x64.zip"
                }},
                {{
                  "name": "SHA256SUMS.txt",
                  "browser_download_url": "https://github.com/netmaster296/project-redemption/releases/download/v0.9.0-preview.2/SHA256SUMS.txt"
                }}
              ]
            }}"#
        );
        let remote = parse_github_release_json(&payload).expect("parse github release");
        assert_eq!(remote.tag_name, "v0.9.0-preview.2");
        assert_eq!(remote.zip_digest.as_deref(), Some(zip_hash));

        // 1. Newer SemVer triggers NewVersion update.
        let local_old = LocalBuild {
            version: "0.9.0-preview.1".into(),
            tag: "v0.9.0-preview.1".into(),
            commit: "ba03dd9".into(),
            asset_sha256: None,
            exe_sha256: None,
        };
        let out = evaluate_update(&local_old, None, &remote, Some(zip_hash), None, false, false).expect("eval");
        match out {
            CheckOutcome::Available(o) => {
                assert_eq!(o.reason, UpdateReason::NewVersion);
                assert_eq!(o.remote_tag, "v0.9.0-preview.2");
                assert_eq!(o.zip_sha256, zip_hash);
            }
            other => panic!("expected Available, got {other:?}"),
        }

        // 2. Same SemVer with matching exe_sha256 is UpToDate.
        let exe_hash_a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let exe_hash_b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let local_same = LocalBuild {
            version: "0.9.0-preview.2".into(),
            tag: "v0.9.0-preview.2".into(),
            commit: "ba03dd9".into(),
            asset_sha256: Some(zip_hash.into()),
            exe_sha256: Some(exe_hash_a.into()),
        };
        let manifest_same = RemoteManifest {
            version: Some("0.9.0-preview.2".into()),
            commit: Some("ba03dd9".into()),
            zip_sha256: Some(zip_hash.into()),
            exe_sha256: Some(exe_hash_a.into()),
        };
        let up = evaluate_update(&local_same, Some(exe_hash_a), &remote, Some(zip_hash), Some(&manifest_same), false, false).expect("eval");
        assert!(matches!(up, CheckOutcome::UpToDate { .. }));

        // 3. Same SemVer with different exe_sha256 triggers SameTagHotfix.
        let manifest_hotfix = RemoteManifest { exe_sha256: Some(exe_hash_b.into()), ..manifest_same };
        let hf = evaluate_update(&local_same, Some(exe_hash_a), &remote, Some(zip_hash), Some(&manifest_hotfix), false, false).expect("eval");
        assert!(matches!(hf, CheckOutcome::Available(o) if o.reason == UpdateReason::SameTagHotfix));

        // 4. Local newer version never downgrades.
        let local_newer = LocalBuild { version: "0.9.0-preview.5".into(), ..local_same.clone() };
        let no_down = evaluate_update(&local_newer, None, &remote, Some(zip_hash), None, false, false).expect("eval");
        assert!(matches!(no_down, CheckOutcome::UpToDate { .. }));

        // 5. Untrusted download domain is rejected.
        assert!(validate_download_url("https://evil.example/ProjectRedemption-windows-x64.zip", false).is_err());
        assert!(validate_download_url("http://github.com/netmaster296/project-redemption/x.zip", false).is_err());
        assert!(validate_download_url("https://github.com/netmaster296/project-redemption/releases/download/v1/x.zip", false).is_ok());

        // 6. Missing SHA-256 refuses auto-update.
        assert!(evaluate_update(&local_old, None, &remote, None, None, false, false).is_err());

        // 7. SHA256SUMS.txt parsing works with standard spacing and binary '*' marker.
        let sums = format!("{zip_hash}  ProjectRedemption-windows-x64.zip\n");
        assert_eq!(parse_sha256sums_for(&sums, WINDOWS_ASSET_NAME).as_deref(), Some(zip_hash));
        let sums_star = format!("{zip_hash} *ProjectRedemption-windows-x64.zip\n");
        assert_eq!(parse_sha256sums_for(&sums_star, WINDOWS_ASSET_NAME).as_deref(), Some(zip_hash));
    }

    #[cfg(windows)]
    #[test]
    fn windows_apply_update_script_downloads_verifies_sha256_and_swaps_install_atomically() {
        use std::io::Write;
        use std::net::TcpListener;

        let base = std::env::temp_dir().join(format!("pr-updater-e2e-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let install_dir = base.join("install");
        let bundle_src = base.join("new_bundle");
        let staging_dir = base.join("staging");
        let zip_file = base.join("ProjectRedemption-windows-x64.zip");

        fs::create_dir_all(install_dir.join("pack").join("models")).unwrap();
        fs::write(install_dir.join("redemption.exe"), b"OLD_BINARY_V1").unwrap();
        fs::write(install_dir.join("pack").join("redeemed_anim.toml"), b"version = 1\n").unwrap();
        fs::write(install_dir.join("pack").join("models").join("a.glb"), b"OLD_GLB").unwrap();
        fs::write(install_dir.join("user_custom_notes.txt"), b"keep me").unwrap();

        fs::create_dir_all(bundle_src.join("pack").join("models")).unwrap();
        fs::write(bundle_src.join("redemption.exe"), b"NEW_BINARY_V2_UPDATED").unwrap();
        fs::write(bundle_src.join("pack").join("redeemed_anim.toml"), b"version = 2\n").unwrap();
        fs::write(bundle_src.join("pack").join("models").join("a.glb"), b"NEW_GLB_V2").unwrap();

        // Build synthetic ZIP using .NET ZipFile (same format as tools/package_release.ps1).
        let zip_cmd = format!(
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::CreateFromDirectory('{}', '{}')",
            bundle_src.to_string_lossy().replace('\'', "''"),
            zip_file.to_string_lossy().replace('\'', "''"),
        );
        let zip_out = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &zip_cmd])
            .output()
            .expect("create test zip");
        assert!(zip_out.status.success(), "{}", String::from_utf8_lossy(&zip_out.stderr));

        let zip_bytes = fs::read(&zip_file).unwrap();
        let zip_sha = sha256_bytes(&zip_bytes);

        // Serve the synthetic ZIP over a local one-shot loopback HTTP server.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = zip_bytes.clone();
        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req = [0u8; 1024];
                let _ = stream.read(&mut req);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    served.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&served);
            }
        });

        let offer = UpdateOffer {
            local_version: "0.9.0-preview.1".into(),
            remote_version: "0.9.0-preview.2".into(),
            remote_tag: "v0.9.0-preview.2".into(),
            remote_name: "Test v0.9.0-preview.2".into(),
            remote_commit: "deadbee".into(),
            download_url: format!("http://127.0.0.1:{port}/ProjectRedemption-windows-x64.zip"),
            zip_sha256: zip_sha.clone(),
            zip_size: zip_bytes.len() as u64,
            asset_updated_at: "2026-12-26T01:00:00Z".into(),
            reason: UpdateReason::NewVersion,
            release_key: format!("v0.9.0-preview.2|{zip_sha}"),
            allow_loopback: true,
        };

        let (script_path, job_path) = write_windows_update_job(&staging_dir, &install_dir, &offer, 0, false).unwrap();
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
                "-JobFile",
                &job_path.to_string_lossy(),
            ])
            .output()
            .expect("run apply_update.ps1");
        let _ = server.join();
        assert!(
            out.status.success(),
            "apply_update.ps1 failed:\nSTDOUT:\n{}\nSTDERR:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );

        // Verify files swapped cleanly, nested dirs merged without double-nesting, user files preserved, backup cleaned, and receipt written.
        assert_eq!(fs::read(install_dir.join("redemption.exe")).unwrap(), b"NEW_BINARY_V2_UPDATED");
        assert_eq!(fs::read(install_dir.join("pack").join("redeemed_anim.toml")).unwrap(), b"version = 2\n");
        assert_eq!(fs::read(install_dir.join("pack").join("models").join("a.glb")).unwrap(), b"NEW_GLB_V2");
        assert!(!install_dir.join("pack").join("pack").exists(), "must not double-nest pack/");
        assert_eq!(fs::read(install_dir.join("user_custom_notes.txt")).unwrap(), b"keep me");
        assert!(!install_dir.join("redemption.exe.bak").exists());

        let receipt = read_local_build(&install_dir);
        assert_eq!(receipt.version, "0.9.0-preview.2");
        assert_eq!(receipt.tag, "v0.9.0-preview.2");
        assert_eq!(receipt.asset_sha256.as_deref(), Some(zip_sha.as_str()));
        assert_eq!(receipt.exe_sha256.as_deref(), Some(sha256_bytes(b"NEW_BINARY_V2_UPDATED").as_str()));

        let _ = fs::remove_dir_all(&base);
    }
}
