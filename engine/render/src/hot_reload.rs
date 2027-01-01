//! Graceful live hot-reload sentinel protocol for Project Redemption.
//!
//! Enables zero-corruption live binary updates during an active playthrough:
//! 1. An external deployer (`tools/hot_reload_deploy.ps1`) drops `.pr_hot_reload_request` next to
//!    `redemption.exe` (or in the current working directory).
//! 2. The running engine polls for the sentinel every `0.5 s`:
//!    - On the Main Menu: deletes `.pr_hot_reload_request`, atomically writes
//!      `.pr_hot_reload_ready` (`{"mode":"menu","args":[...]}`), and exits cleanly (`0`).
//!    - In active gameplay: waits cleanly for any in-flight save or transient unsavable moment
//!      (cutscene, movie takeover, loading screen, module transition, arcade minigame), saves to
//!      dedicated isolated slot `000099 - PR_HOTRELOAD` (never touching manual saves or F4
//!      `000000 - QUICKSAVE`), verifies the written slot on disk, deletes `.pr_hot_reload_request`,
//!      atomically writes `.pr_hot_reload_ready`
//!      (`{"mode":"save","save_dir":"...","saves_dir":"...","extra_args":[...]}`), and exits (`0`).
//!    - If saving stays blocked past `RETRY_TIMEOUT` or fails verification: writes
//!      `{"mode":"deferred","reason":"..."}`, removes `.pr_hot_reload_request`, and keeps running
//!      without corrupting saves or crashing.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Sentinel file dropped by the deployer to request a graceful save-and-exit.
pub const REQUEST_FILE: &str = ".pr_hot_reload_request";

/// Atomic JSON receipt written by the engine once state is safely persisted (or deferred).
pub const READY_FILE: &str = ".pr_hot_reload_ready";

/// Wall-clock interval between routine sentinel polls during idle/live gameplay.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Faster retry interval while waiting for a transient block (dialogue/movie/transition) to clear.
pub const RETRY_INTERVAL: Duration = Duration::from_millis(250);

/// Maximum time the engine retries a transiently blocked hot-reload save before deferring cleanly.
pub const RETRY_TIMEOUT: Duration = Duration::from_secs(6);

/// Dedicated isolated slot number for live hot-reload state snapshots.
/// Never collides with `0` (`QUICKSAVE`), `1` (`AUTOSAVE`), or normal manual slots `2..=98`.
pub const HOT_RELOAD_SLOT_NUMBER: u32 = 99;

/// Folder tail and `SAVEGAMENAME` for the dedicated isolated hot-reload slot.
pub const HOT_RELOAD_SLOT_TAIL: &str = "PR_HOTRELOAD";

/// Display name stored in `savenfo.res` (`SAVEGAMENAME`) for the hot-reload slot.
pub const HOT_RELOAD_SLOT_NAME: &str = "PR_HOTRELOAD";

/// Canonical folder name inside the active saves directory (`000099 - PR_HOTRELOAD`).
pub fn slot_folder() -> String {
    format!("{HOT_RELOAD_SLOT_NUMBER:06} - {HOT_RELOAD_SLOT_TAIL}")
}

/// Returns `true` strictly for the dedicated hot-reload slot (`000099 - PR_HOTRELOAD`).
/// A hypothetical manual slot named `000099 - Game98` returns `false`.
pub fn is_hot_reload_slot(number: u32, folder: &str) -> bool {
    number == HOT_RELOAD_SLOT_NUMBER && folder.eq_ignore_ascii_case(&slot_folder())
}

/// Candidate sentinel directories in priority order: executable directory first, then CWD.
pub fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::with_capacity(2);
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
        && !parent.as_os_str().is_empty()
    {
        dirs.push(parent.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir()
        && !cwd.as_os_str().is_empty()
        && !dirs.iter().any(|d| d == &cwd)
    {
        dirs.push(cwd);
    }
    dirs
}

/// Searches `dirs` in priority order and returns the first existing `.pr_hot_reload_request` path.
pub fn find_request_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(REQUEST_FILE);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Checks executable directory and CWD for `.pr_hot_reload_request`.
pub fn find_request() -> Option<PathBuf> {
    find_request_in(&candidate_dirs())
}

/// Removes `.pr_hot_reload_request` if present, ignoring `NotFound`.
pub fn remove_request(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Removes `.pr_hot_reload_ready` in `dir` if present, ignoring `NotFound`.
pub fn remove_ready(dir: &Path) {
    let _ = fs::remove_file(dir.join(READY_FILE));
}

/// Verifies that a written hot-reload save folder contains valid non-empty core save files
/// (`SAVEGAME.sav` and `savenfo.res`) and no `CORRUPT` marker.
pub fn verify_saved_slot(save_dir: &Path) -> Result<(), String> {
    if !save_dir.is_dir() {
        return Err(format!("save directory missing: {}", save_dir.display()));
    }
    if save_dir.join("CORRUPT").exists() {
        return Err(format!("save marked CORRUPT: {}", save_dir.display()));
    }
    for required in ["SAVEGAME.sav", "savenfo.res"] {
        let p = save_dir.join(required);
        let meta = fs::metadata(&p)
            .map_err(|e| format!("missing {required} in {}: {e}", save_dir.display()))?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(format!("empty or invalid {required} in {}", save_dir.display()));
        }
    }
    Ok(())
}

/// Launch configuration captured from the active interactive session so the relaunched binary
/// restores gameplay with 100% identical flags, options, audio, client mode, and Redeemed state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResumeContext {
    pub game: Option<PathBuf>,
    pub saves_dir: PathBuf,
    pub ini: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub sound: bool,
    pub texture_pack: Option<String>,
    pub client: Option<String>,
    pub redeemed_pack: Option<PathBuf>,
    pub no_redeemed: bool,
    pub samples: Option<u32>,
    pub glow: Option<bool>,
    pub soft_shadows: Option<bool>,
    pub fog: Option<String>,
    pub gamma: Option<f32>,
    pub gpu_class: Option<String>,
    pub focus_pause: bool,
    pub no_pad: bool,
    pub no_weather: bool,
    pub no_lightning: bool,
    pub powered: bool,
    pub dx12: bool,
    pub xbox_dev: bool,
    pub swg_dir: Option<PathBuf>,
    pub resources: Vec<PathBuf>,
}

impl ResumeContext {
    /// Builds the `extra_args` list appended after `--save <save_dir> --saves <saves_dir>` when
    /// relaunching into live gameplay.
    ///
    /// `window_size` reflects the live window dimensions (falling back to initial `width`/`height`).
    /// `redeemed_live` reflects the live `F7` / Options -> Mods Redeemed Combat state (`Some(true)`
    /// when currently active, `Some(false)` when loaded in Classic mode, `None` when no pack loaded).
    pub fn extra_args(&self, window_size: (u32, u32), redeemed_live: Option<bool>) -> Vec<String> {
        let mut out = Vec::new();
        out.push("--play".to_string());
        out.push("--scripts".to_string());
        let w = if window_size.0 > 0 { window_size.0 } else { self.width.max(1) };
        let h = if window_size.1 > 0 { window_size.1 } else { self.height.max(1) };
        out.push("--size".to_string());
        out.push(format!("{w}x{h}"));
        if self.sound {
            out.push("--sound".to_string());
        }
        if let Some(game) = &self.game {
            out.push("--game".to_string());
            out.push(game.to_string_lossy().into_owned());
        }
        if let Some(ini) = &self.ini {
            out.push("--ini".to_string());
            out.push(ini.to_string_lossy().into_owned());
        }
        if let Some(pack) = &self.texture_pack {
            out.push("--texture-pack".to_string());
            out.push(pack.clone());
        }
        if let Some(client) = &self.client {
            out.push("--client".to_string());
            out.push(client.clone());
        }
        if self.no_redeemed {
            out.push("--no-redeemed".to_string());
        } else if redeemed_live == Some(true)
            && let Some(pack) = &self.redeemed_pack
        {
            out.push("--redeemed-pack".to_string());
            out.push(pack.to_string_lossy().into_owned());
        }
        if let Some(samples) = self.samples {
            out.push("--samples".to_string());
            out.push(samples.to_string());
        }
        if let Some(glow) = self.glow {
            out.push("--glow".to_string());
            out.push(if glow { "on" } else { "off" }.to_string());
        }
        if let Some(soft) = self.soft_shadows {
            out.push("--soft-shadows".to_string());
            out.push(if soft { "on" } else { "off" }.to_string());
        }
        if let Some(fog) = &self.fog {
            out.push("--fog".to_string());
            out.push(fog.clone());
        }
        if let Some(gamma) = self.gamma
            && gamma.is_finite()
        {
            out.push("--gamma".to_string());
            out.push(format!("{gamma}"));
        }
        if let Some(gpu_class) = &self.gpu_class {
            out.push("--gpu-class".to_string());
            out.push(gpu_class.clone());
        }
        if self.focus_pause {
            out.push("--focus-pause".to_string());
        }
        if self.no_pad {
            out.push("--no-pad".to_string());
        }
        if self.no_weather {
            out.push("--no-weather".to_string());
        }
        if self.no_lightning {
            out.push("--no-lightning".to_string());
        }
        if self.powered {
            out.push("--powered".to_string());
        }
        if self.xbox_dev {
            out.push("--xbox-dev".to_string());
        } else if self.dx12 {
            out.push("--dx12".to_string());
        }
        if let Some(swg_dir) = &self.swg_dir {
            out.push("--swg-dir".to_string());
            out.push(swg_dir.to_string_lossy().into_owned());
        }
        for res_dir in &self.resources {
            out.push("--resources".to_string());
            out.push(res_dir.to_string_lossy().into_owned());
        }
        out.push("--hot-reload-resume".to_string());
        out
    }

    /// Builds the `ReadyPayload::Save` receipt for a verified save in `save_dir`.
    pub fn build_save_payload(
        &self,
        save_dir: &Path,
        window_size: (u32, u32),
        redeemed_live: Option<bool>,
    ) -> ReadyPayload {
        ReadyPayload::Save {
            save_dir: save_dir.to_string_lossy().into_owned(),
            saves_dir: self.saves_dir.to_string_lossy().into_owned(),
            extra_args: self.extra_args(window_size, redeemed_live),
        }
    }

    /// Full argument list (`--save <save_dir> --saves <saves_dir> <extra_args...>`) matching
    /// what `tools/hot_reload_deploy.ps1` passes to the relaunched `redemption.exe`.
    pub fn full_launch_args(
        &self,
        save_dir: &Path,
        window_size: (u32, u32),
        redeemed_live: Option<bool>,
    ) -> Vec<String> {
        let mut out = vec![
            "--save".to_string(),
            save_dir.to_string_lossy().into_owned(),
            "--saves".to_string(),
            self.saves_dir.to_string_lossy().into_owned(),
        ];
        out.extend(self.extra_args(window_size, redeemed_live));
        out
    }
}

/// JSON payload written to `.pr_hot_reload_ready`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadyPayload {
    /// Engine was on the Main Menu (not in an active gameplay session); relaunch with `args`.
    Menu { args: Vec<String> },
    /// Engine saved active gameplay cleanly to `save_dir` under `saves_dir`; relaunch with resume args.
    Save {
        save_dir: String,
        saves_dir: String,
        extra_args: Vec<String>,
    },
    /// Engine could not safely save right now (e.g., active cutscene/arcade/chargen); stayed running.
    Deferred { reason: String },
}

impl ReadyPayload {
    /// Serializes this receipt as strict ASCII JSON.
    pub fn to_json(&self) -> String {
        match self {
            ReadyPayload::Menu { args } => {
                format!("{{\"mode\":\"menu\",\"args\":{}}}", json_string_array(args))
            }
            ReadyPayload::Save { save_dir, saves_dir, extra_args } => format!(
                "{{\"mode\":\"save\",\"save_dir\":\"{}\",\"saves_dir\":\"{}\",\"extra_args\":{}}}",
                json_escape(save_dir),
                json_escape(saves_dir),
                json_string_array(extra_args),
            ),
            ReadyPayload::Deferred { reason } => {
                format!("{{\"mode\":\"deferred\",\"reason\":\"{}\"}}", json_escape(reason))
            }
        }
    }

    /// Parses a `.pr_hot_reload_ready` JSON receipt.
    pub fn from_json(raw: &str) -> Result<Self, String> {
        let mut parser = JsonParser::new(raw);
        let entries = parser.parse_object()?;
        parser.skip_ws();
        if !parser.is_eof() {
            return Err("trailing characters after JSON object".to_string());
        }
        let mode = find_string(&entries, "mode")?;
        match mode.as_str() {
            "menu" => {
                let args = find_string_array(&entries, "args")?;
                Ok(ReadyPayload::Menu { args })
            }
            "save" => {
                let save_dir = find_string(&entries, "save_dir")?;
                let saves_dir = find_string(&entries, "saves_dir")?;
                let extra_args = find_string_array(&entries, "extra_args")?;
                Ok(ReadyPayload::Save { save_dir, saves_dir, extra_args })
            }
            "deferred" => {
                let reason = find_string(&entries, "reason")?;
                Ok(ReadyPayload::Deferred { reason })
            }
            other => Err(format!("unknown hot-reload ready mode: {other:?}")),
        }
    }
}

/// Atomically writes `.pr_hot_reload_ready` inside `dir` via temp-file + rename so readers never
/// observe a partially written JSON file.
pub fn write_ready(dir: &Path, payload: &ReadyPayload) -> Result<PathBuf, String> {
    let target = dir.join(READY_FILE);
    let tmp = dir.join(format!("{READY_FILE}.tmp"));
    let body = format!("{}\n", payload.to_json());
    fs::write(&tmp, body.as_bytes()).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    fs::rename(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename {} -> {}: {e}", tmp.display(), target.display())
    })?;
    Ok(target)
}

/// Reads and parses a `.pr_hot_reload_ready` JSON receipt from `path`.
pub fn read_ready(path: &Path) -> Result<ReadyPayload, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    ReadyPayload::from_json(&raw)
}

// --- Pure-Rust strict ASCII JSON encoder & parser (zero dependencies) ----------------------------

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c if c.is_ascii() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out
}

fn json_string_array(items: &[String]) -> String {
    let mut out = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&json_escape(item));
        out.push('"');
    }
    out.push(']');
    out
}

enum JsonFieldVal {
    Str(String),
    StrArray(Vec<String>),
}

fn find_string(entries: &[(String, JsonFieldVal)], key: &str) -> Result<String, String> {
    entries
        .iter()
        .find_map(|(k, v)| match (k.as_str() == key, v) {
            (true, JsonFieldVal::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .ok_or_else(|| format!("missing string field {key:?}"))
}

fn find_string_array(entries: &[(String, JsonFieldVal)], key: &str) -> Result<Vec<String>, String> {
    entries
        .iter()
        .find_map(|(k, v)| match (k.as_str() == key, v) {
            (true, JsonFieldVal::StrArray(a)) => Some(a.clone()),
            _ => None,
        })
        .ok_or_else(|| format!("missing string array field {key:?}"))
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input);
        Self { bytes: trimmed.as_bytes(), pos: 0 }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        match self.peek() {
            Some(b) if b == ch => {
                self.pos += 1;
                Ok(())
            }
            other => Err(format!("expected {:?}, got {:?}", ch as char, other.map(|b| b as char))),
        }
    }

    fn parse_object(&mut self) -> Result<Vec<(String, JsonFieldVal)>, String> {
        self.expect(b'{')?;
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            let key = self.parse_string()?;
            self.expect(b':')?;
            self.skip_ws();
            let val = match self.peek() {
                Some(b'"') => JsonFieldVal::Str(self.parse_string()?),
                Some(b'[') => JsonFieldVal::StrArray(self.parse_string_array()?),
                other => return Err(format!("unexpected JSON value for {key:?}: {:?}", other.map(|b| b as char))),
            };
            out.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                other => return Err(format!("expected ',' or '}}', got {:?}", other.map(|b| b as char))),
            }
        }
        Ok(out)
    }

    fn parse_string_array(&mut self) -> Result<Vec<String>, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(items);
        }
        loop {
            items.push(self.parse_string()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                other => return Err(format!("expected ',' or ']', got {:?}", other.map(|b| b as char))),
            }
        }
        Ok(items)
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\uXXXX escape".to_string());
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid UTF-8 in \\uXXXX".to_string())?;
        let val = u16::from_str_radix(hex, 16)
            .map_err(|_| format!("invalid hex in \\u{hex}"))?;
        self.pos += 4;
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or("truncated escape")?;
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
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return Err("unpaired high surrogate in JSON string".to_string());
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("invalid low surrogate in JSON string".to_string());
                                }
                                let cp = 0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                                let ch = char::from_u32(cp).ok_or("invalid Unicode scalar")?;
                                out.push(ch);
                            } else {
                                let ch = char::from_u32(u32::from(code)).ok_or("invalid \\uXXXX code")?;
                                out.push(ch);
                            }
                        }
                        other => return Err(format!("invalid JSON escape \\{}", other as char)),
                    }
                }
                c if c < 0x80 => out.push(c as char),
                _ => {
                    let start = self.pos - 1;
                    let rest = std::str::from_utf8(&self.bytes[start..])
                        .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                    let ch = rest.chars().next().ok_or("unexpected EOF in UTF-8")?;
                    self.pos = start + ch.len_utf8();
                    out.push(ch);
                }
            }
        }
        Err("unterminated JSON string".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pr-hot-reload-test-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn sentinel_round_trip_menu_save_and_deferred_and_cleanup() {
        let dir = temp_dir("roundtrip");
        let req = dir.join(REQUEST_FILE);
        fs::write(&req, b"requested").expect("write request");
        assert_eq!(find_request_in(&[dir.clone()]), Some(req.clone()));
        remove_request(&req);
        assert_eq!(find_request_in(&[dir.clone()]), None);

        // 1. Menu payload round-trip (bare launch empty args and explicit args)
        let menu_bare = ReadyPayload::Menu { args: Vec::new() };
        let ready_path = write_ready(&dir, &menu_bare).expect("write menu bare");
        assert_eq!(read_ready(&ready_path).expect("read menu bare"), menu_bare);

        let menu_args = ReadyPayload::Menu {
            args: vec!["--gui".into(), "mainmenu".into(), "--sound".into(), "--no-intro".into()],
        };
        let ready_path = write_ready(&dir, &menu_args).expect("write menu args");
        assert_eq!(read_ready(&ready_path).expect("read menu args"), menu_args);

        // 2. Save payload round-trip with Windows backslashes and spaces in paths
        let save_payload = ReadyPayload::Save {
            save_dir: r"C:\Users\Jack\AppData\Local\ProjectRedemption\saves\000099 - PR_HOTRELOAD".into(),
            saves_dir: r"C:\Users\Jack\AppData\Local\ProjectRedemption\saves".into(),
            extra_args: vec![
                "--play".into(),
                "--scripts".into(),
                "--size".into(),
                "1920x1080".into(),
                "--sound".into(),
                "--game".into(),
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II".into(),
                "--hot-reload-resume".into(),
            ],
        };
        let json = save_payload.to_json();
        assert!(json.is_ascii(), "JSON receipt must be pure ASCII: {json}");
        let ready_path = write_ready(&dir, &save_payload).expect("write save payload");
        assert_eq!(read_ready(&ready_path).expect("read save payload"), save_payload);
        assert!(!dir.join(format!("{READY_FILE}.tmp")).exists(), "temp file must not remain");

        // 3. Deferred payload round-trip
        let deferred = ReadyPayload::Deferred {
            reason: "dialogue or cutscene active".into(),
        };
        let ready_path = write_ready(&dir, &deferred).expect("write deferred");
        assert_eq!(read_ready(&ready_path).expect("read deferred"), deferred);

        remove_ready(&dir);
        assert!(!ready_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hot_reload_slot_99_never_collides_with_quicksave_autosave_or_manual_slots() {
        assert_eq!(HOT_RELOAD_SLOT_NUMBER, 99);
        assert_eq!(slot_folder(), "000099 - PR_HOTRELOAD");
        assert!(is_hot_reload_slot(99, "000099 - PR_HOTRELOAD"));
        assert!(is_hot_reload_slot(99, "000099 - pr_hotreload"));

        // Never collides with QUICKSAVE (0), AUTOSAVE (1), or manual slots 2..=98
        assert!(!is_hot_reload_slot(0, "000000 - QUICKSAVE"));
        assert!(!is_hot_reload_slot(1, "000001 - AUTOSAVE"));
        for n in 2..=98u32 {
            let folder = format!("{n:06} - Game{}", n - 1);
            assert!(!is_hot_reload_slot(n, &folder), "collided with manual slot {folder}");
        }
        // Even a hypothetical 99th manual slot has a distinct folder tail ("Game98")
        assert!(!is_hot_reload_slot(99, "000099 - Game98"));
    }

    #[test]
    fn verify_saved_slot_requires_non_empty_core_files_and_no_corrupt_marker() {
        let dir = temp_dir("verify");
        assert!(verify_saved_slot(&dir).is_err(), "empty folder must fail");
        fs::write(dir.join("SAVEGAME.sav"), b"").unwrap();
        fs::write(dir.join("savenfo.res"), b"nfo").unwrap();
        assert!(verify_saved_slot(&dir).is_err(), "zero-byte SAVEGAME.sav must fail");
        fs::write(dir.join("SAVEGAME.sav"), b"sav-bytes").unwrap();
        assert!(verify_saved_slot(&dir).is_ok(), "valid slot passes");
        fs::write(dir.join("CORRUPT"), b"1").unwrap();
        assert!(verify_saved_slot(&dir).is_err(), "CORRUPT marker must fail");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_context_builds_exact_launch_args_for_redeemed_classic_and_vanilla() {
        let save_dir = PathBuf::from(r"C:\Saves\000099 - PR_HOTRELOAD");
        let base = ResumeContext {
            game: Some(PathBuf::from(r"C:\KOTOR2")),
            saves_dir: PathBuf::from(r"C:\Saves"),
            ini: Some(PathBuf::from(r"C:\AppData\swkotor2.ini")),
            width: 1280,
            height: 720,
            sound: true,
            redeemed_pack: Some(PathBuf::from(r"C:\PR\pack\redeemed_anim.toml")),
            ..ResumeContext::default()
        };

        // 1. Redeemed Action Combat live ON -> forwards --redeemed-pack + --play --scripts --sound
        let args_on = base.full_launch_args(&save_dir, (1920, 1080), Some(true));
        assert_eq!(
            args_on,
            vec![
                "--save",
                r"C:\Saves\000099 - PR_HOTRELOAD",
                "--saves",
                r"C:\Saves",
                "--play",
                "--scripts",
                "--size",
                "1920x1080",
                "--sound",
                "--game",
                r"C:\KOTOR2",
                "--ini",
                r"C:\AppData\swkotor2.ini",
                "--redeemed-pack",
                r"C:\PR\pack\redeemed_anim.toml",
                "--hot-reload-resume",
            ]
        );

        // 2. Classic mode (F7 toggled OFF) -> omits --redeemed-pack so INI pref starts Classic while F7 stays available
        let args_classic = base.full_launch_args(&save_dir, (1280, 720), Some(false));
        assert!(!args_classic.iter().any(|a| a == "--redeemed-pack"));
        assert!(!args_classic.iter().any(|a| a == "--no-redeemed"));
        assert!(args_classic.iter().any(|a| a == "--play"));
        assert!(args_classic.iter().any(|a| a == "--scripts"));
        assert!(args_classic.iter().any(|a| a == "--sound"));

        // 3. Strict vanilla (--no-redeemed + --client messages) -> preserves both flags
        let mut vanilla = base.clone();
        vanilla.no_redeemed = true;
        vanilla.client = Some("messages".into());
        let args_vanilla = vanilla.full_launch_args(&save_dir, (1280, 720), None);
        assert!(args_vanilla.windows(2).any(|w| w == ["--client", "messages"]));
        assert!(args_vanilla.iter().any(|a| a == "--no-redeemed"));
        assert!(!args_vanilla.iter().any(|a| a == "--redeemed-pack"));
    }
}
