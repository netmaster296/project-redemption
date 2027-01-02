//! Zero-allocation runtime performance, hitch, and asset-integrity telemetry.
//!
//! Captures per-frame CPU/GPU stage timings, scene/draw/PBR/light counts, active module &
//! player/camera coordinates, automatic hitch classification, and placeable asset-integrity
//! audits without allocating on the hot render path or blocking gameplay on disk I/O.
//!
//! Records are streamed asynchronously as newline-delimited JSON (`.jsonl`) to
//! `%LOCALAPPDATA%\ProjectRedemption\telemetry\perf_telemetry.jsonl` (overridable via
//! `REDEMPTION_TELEMETRY_PATH`), rotated automatically at 8 MiB.
//!
//! Environment controls (cached once via `OnceLock`):
//! - `PR_TELEMETRY=0` / `off` / `false`: disable disk telemetry writer completely.
//! - `PR_TELEMETRY=1` / `on` / `true`: enable hitch capture + 10 s rolling summaries (default).
//! - `PR_TELEMETRY=verbose`: also mirror hitch and summary lines to stderr.
//! - `PR_HITCH_MS=<ms>`: override automatic hitch threshold (default `25.0` ms, range `5.0..=500.0`).
//! - Live hotkey `F9`: dump an immediate manual snapshot and toggle live stderr echo.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Rolling in-memory frame ring capacity (256 frames ~ 2-4 s of live play).
pub const RING_CAPACITY: usize = 256;
/// Default frame-time hitch threshold in milliseconds during normal gameplay.
pub const DEFAULT_HITCH_THRESHOLD_MS: f32 = 25.0;
/// Default periodic rolling summary interval in seconds when telemetry is active.
pub const DEFAULT_SUMMARY_INTERVAL_S: f64 = 10.0;
/// Minimum interval between consecutive automatic hitch log records (rate limit).
pub const HITCH_MIN_INTERVAL_MS: f64 = 250.0;
/// Maximum JSONL file size before rotating to `.prev.jsonl` on open (8 MiB).
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
/// Bounded async channel depth so telemetry can never grow memory or stall frames.
const WRITER_CHANNEL_CAPACITY: usize = 64;
/// Bounded async channel depth for per-session playtest event logging (`logs/sessions/`).
const SESSION_LOG_CHANNEL_CAPACITY: usize = 256;

static SESSION_SEQ_COUNTER: AtomicU32 = AtomicU32::new(1);
static GLOBAL_SESSION_LOGGER: Mutex<Option<SyncSender<SessionWriterMsg>>> = Mutex::new(None);

/// One traceable modifier chip on a [`CombatStrikeEvent`] (feeds BG3 Combat Ledger & crit audits).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatModifierTag {
    pub label: String,
    pub source: String,
    pub value: String,
}

impl CombatModifierTag {
    pub fn new(label: impl Into<String>, source: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            source: source.into(),
            value: value.into(),
        }
    }
}

/// Typed equipment equip/unequip audit event (`type: "equip_attempt"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EquipAttemptEvent {
    pub actor: String,
    pub slot: String,
    pub item_resref: String,
    pub action: String,
    pub allowed: bool,
    pub refusal_reason: String,
    pub module: String,
}

/// Typed combat strike audit event (`type: "combat_strike"`) with d20 roll, crit & modifier trail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CombatStrikeEvent {
    pub attacker: String,
    pub target: String,
    pub weapon: String,
    pub style: String,
    pub d20_roll: i32,
    pub attack_bonus: i32,
    pub target_ac: i32,
    pub threat_min_d20: i32,
    pub hit: bool,
    pub is_crit: bool,
    pub is_heavy: bool,
    pub damage: i32,
    pub crit_mult: f32,
    pub attacker_level: u8,
    pub module: String,
    pub modifiers: Vec<CombatModifierTag>,
}

/// Typed dialogue progression audit event (`type: "dialogue_node"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogueNodeEvent {
    pub dlg_resref: String,
    pub node_index: u32,
    pub speaker: String,
    pub is_reply: bool,
    pub script: String,
    pub module: String,
    pub line_preview: String,
}

/// Typed runtime warning/anomaly event (`type: "warning"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaytestWarningEvent {
    pub subsystem: String,
    pub code: String,
    pub message: String,
    pub module: String,
}

/// Unified typed playtest event written as single-line JSONL to `logs/sessions/playtest_<ts>.jsonl`.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaytestEvent {
    SessionStart { session_id: String, log_path: String },
    EquipAttempt(EquipAttemptEvent),
    CombatStrike(CombatStrikeEvent),
    DialogueNode(DialogueNodeEvent),
    Warning(PlaytestWarningEvent),
}

/// Aggregated combat crit-rate audit summary parsed from a session JSONL log.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CritAuditSummary {
    pub total_strikes: u32,
    pub total_hits: u32,
    pub total_crits: u32,
    pub total_damage: i64,
}

impl CritAuditSummary {
    /// Observed hit rate (`0.0..=1.0`).
    #[inline]
    pub fn hit_rate(&self) -> f32 {
        if self.total_strikes == 0 {
            0.0
        } else {
            self.total_hits as f32 / self.total_strikes as f32
        }
    }

    /// Observed critical hit rate across all strikes (`0.0..=1.0`).
    #[inline]
    pub fn crit_rate_all(&self) -> f32 {
        if self.total_strikes == 0 {
            0.0
        } else {
            self.total_crits as f32 / self.total_strikes as f32
        }
    }

    /// Observed critical hit rate among landed hits (`0.0..=1.0`).
    #[inline]
    pub fn crit_rate_on_hits(&self) -> f32 {
        if self.total_hits == 0 {
            0.0
        } else {
            self.total_crits as f32 / self.total_hits as f32
        }
    }
}

enum SessionWriterMsg {
    Event { unix_ms: u64, event: PlaytestEvent },
    Shutdown,
}

/// Resolves the non-clobbering per-session logs directory (`logs/sessions`, overridable via
/// `REDEMPTION_SESSION_LOG_DIR`, with `%LOCALAPPDATA%\ProjectRedemption\logs\sessions` fallback).
pub fn default_session_logs_dir() -> PathBuf {
    if let Ok(p) = std::env::var("REDEMPTION_SESSION_LOG_DIR")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    if let Ok(cwd) = std::env::current_dir()
        && (cwd.join("logs").is_dir() || cwd.join("pack").is_dir())
    {
        return cwd.join("logs").join("sessions");
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && (dir.join("logs").is_dir() || dir.join("pack").is_dir())
    {
        return dir.join("logs").join("sessions");
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return PathBuf::from(local)
            .join("ProjectRedemption")
            .join("logs")
            .join("sessions");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg)
            .join("project-redemption")
            .join("logs")
            .join("sessions");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("project-redemption")
            .join("logs")
            .join("sessions");
    }
    std::env::temp_dir().join("project-redemption-sessions")
}

/// Converts UNIX epoch seconds into pure-ASCII UTC timestamp `YYYYMMDD_HHMMSS` (Howard Hinnant
/// civil-from-days algorithm, zero external dependencies).
pub fn format_utc_timestamp_compact(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let secs_of_day = unix_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    format!("{year:04}{month:02}{day:02}_{hour:02}{minute:02}{second:02}")
}

/// Creates a guaranteed-unique, non-clobbering session file (`playtest_<ts>_p<pid>_s<seq>.jsonl`)
/// inside `dir` using `create_new(true)` so prior playtest sessions are NEVER overwritten!
fn create_unique_session_file(dir: &Path) -> Option<(PathBuf, String, File)> {
    fs::create_dir_all(dir).ok()?;
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let ts = format_utc_timestamp_compact(now_s);
    let pid = std::process::id();
    for _ in 0..1024 {
        let seq = SESSION_SEQ_COUNTER.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("{ts}_p{pid}_s{seq:03}");
        let path = dir.join(format!("playtest_{session_id}.jsonl"));
        match OpenOptions::new().create_new(true).write(true).open(&path) {
            Ok(file) => return Some((path, session_id, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Serializes any [`PlaytestEvent`] to a single valid pure-ASCII JSONL line (never panics).
pub fn serialize_playtest_event_jsonl(unix_ms: u64, event: &PlaytestEvent) -> String {
    let mut out = String::with_capacity(320);
    match event {
        PlaytestEvent::SessionStart { session_id, log_path } => {
            let _ = write!(out, "{{\"type\":\"session_start\",\"ts_ms\":{unix_ms},\"session_id\":");
            push_json_str(&mut out, session_id);
            out.push_str(",\"log_path\":");
            push_json_str(&mut out, log_path);
            out.push('}');
        }
        PlaytestEvent::EquipAttempt(e) => {
            let _ = write!(out, "{{\"type\":\"equip_attempt\",\"ts_ms\":{unix_ms},\"module\":");
            push_json_str(&mut out, &e.module);
            out.push_str(",\"actor\":");
            push_json_str(&mut out, &e.actor);
            out.push_str(",\"slot\":");
            push_json_str(&mut out, &e.slot);
            out.push_str(",\"item\":");
            push_json_str(&mut out, &e.item_resref);
            out.push_str(",\"action\":");
            push_json_str(&mut out, &e.action);
            let _ = write!(out, ",\"allowed\":{},\"refusal\":", e.allowed);
            push_json_str(&mut out, &e.refusal_reason);
            out.push('}');
        }
        PlaytestEvent::CombatStrike(c) => {
            let _ = write!(out, "{{\"type\":\"combat_strike\",\"ts_ms\":{unix_ms},\"module\":");
            push_json_str(&mut out, &c.module);
            out.push_str(",\"attacker\":");
            push_json_str(&mut out, &c.attacker);
            out.push_str(",\"target\":");
            push_json_str(&mut out, &c.target);
            out.push_str(",\"weapon\":");
            push_json_str(&mut out, &c.weapon);
            out.push_str(",\"style\":");
            push_json_str(&mut out, &c.style);
            let _ = write!(
                out,
                ",\"d20\":{},\"ab\":{},\"ac\":{},\"threat_min\":{},\"hit\":{},\"crit\":{},\"heavy\":{},\"damage\":{},\"crit_mult\":{:.2},\"level\":{},\"modifiers\":[",
                c.d20_roll,
                c.attack_bonus,
                c.target_ac,
                c.threat_min_d20,
                c.hit,
                c.is_crit,
                c.is_heavy,
                c.damage,
                sanitize_f32(c.crit_mult),
                c.attacker_level,
            );
            for (i, m) in c.modifiers.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"label\":");
                push_json_str(&mut out, &m.label);
                out.push_str(",\"source\":");
                push_json_str(&mut out, &m.source);
                out.push_str(",\"value\":");
                push_json_str(&mut out, &m.value);
                out.push('}');
            }
            out.push_str("]}");
        }
        PlaytestEvent::DialogueNode(d) => {
            let _ = write!(out, "{{\"type\":\"dialogue_node\",\"ts_ms\":{unix_ms},\"module\":");
            push_json_str(&mut out, &d.module);
            out.push_str(",\"dlg\":");
            push_json_str(&mut out, &d.dlg_resref);
            let _ = write!(out, ",\"node\":{},\"is_reply\":{},\"speaker\":", d.node_index, d.is_reply);
            push_json_str(&mut out, &d.speaker);
            out.push_str(",\"script\":");
            push_json_str(&mut out, &d.script);
            out.push_str(",\"preview\":");
            push_json_str(&mut out, &d.line_preview);
            out.push('}');
        }
        PlaytestEvent::Warning(w) => {
            let _ = write!(out, "{{\"type\":\"warning\",\"ts_ms\":{unix_ms},\"module\":");
            push_json_str(&mut out, &w.module);
            out.push_str(",\"subsystem\":");
            push_json_str(&mut out, &w.subsystem);
            out.push_str(",\"code\":");
            push_json_str(&mut out, &w.code);
            out.push_str(",\"message\":");
            push_json_str(&mut out, &w.message);
            out.push('}');
        }
    }
    out
}

/// Parses `combat_strike` lines from a session JSONL log to audit hit rate, crit rate, and damage.
pub fn summarize_crit_audit_from_jsonl(jsonl: &str) -> CritAuditSummary {
    let mut out = CritAuditSummary::default();
    for line in jsonl.lines() {
        if !line.contains("\"type\":\"combat_strike\"") {
            continue;
        }
        out.total_strikes = out.total_strikes.saturating_add(1);
        if line.contains("\"hit\":true") {
            out.total_hits = out.total_hits.saturating_add(1);
        }
        if line.contains("\"crit\":true") {
            out.total_crits = out.total_crits.saturating_add(1);
        }
        if let Some(pos) = line.find("\"damage\":") {
            let rest = &line[pos + "\"damage\":".len()..];
            let end = rest
                .find(|ch: char| !ch.is_ascii_digit() && ch != '-')
                .unwrap_or(rest.len());
            if let Ok(dmg) = rest[..end].parse::<i64>() {
                out.total_damage = out.total_damage.saturating_add(dmg);
            }
        }
    }
    out
}

/// Lightweight, non-blocking, non-clobbering per-session playtest JSONL event writer.
pub struct SessionEventLogger {
    path: PathBuf,
    session_id: String,
    sender: Option<SyncSender<SessionWriterMsg>>,
    worker: Option<JoinHandle<()>>,
    registered_global: bool,
}

impl SessionEventLogger {
    /// Starts a new per-session JSONL event log inside `dir` (never overwrites existing files).
    pub fn in_dir(dir: &Path) -> Option<Self> {
        let (path, session_id, file) = create_unique_session_file(dir)?;
        let (tx, rx) = mpsc::sync_channel::<SessionWriterMsg>(SESSION_LOG_CHANNEL_CAPACITY);
        let worker = thread::Builder::new()
            .name("pr-session-log".into())
            .spawn(move || session_writer_loop(file, rx))
            .ok()?;
        let logger = Self {
            path: path.clone(),
            session_id: session_id.clone(),
            sender: Some(tx),
            worker: Some(worker),
            registered_global: false,
        };
        logger.record(PlaytestEvent::SessionStart {
            session_id,
            log_path: path.display().to_string(),
        });
        Some(logger)
    }

    /// Registers this session logger as the active process-global target for [`record_playtest_event`]
    /// and its typed helpers (`record_equip_attempt`, `record_combat_strike`, etc.).
    pub fn register_global(&mut self) {
        if let Some(tx) = &self.sender
            && let Ok(mut guard) = GLOBAL_SESSION_LOGGER.lock()
        {
            *guard = Some(tx.clone());
            self.registered_global = true;
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Enqueues a typed [`PlaytestEvent`] without blocking gameplay frames.
    pub fn record(&self, event: PlaytestEvent) {
        if let Some(tx) = &self.sender {
            let _ = tx.try_send(SessionWriterMsg::Event {
                unix_ms: unix_now_ms(),
                event,
            });
        }
    }

    pub fn record_equip_attempt(&self, event: EquipAttemptEvent) {
        self.record(PlaytestEvent::EquipAttempt(event));
    }

    pub fn record_combat_strike(&self, event: CombatStrikeEvent) {
        self.record(PlaytestEvent::CombatStrike(event));
    }

    pub fn record_dialogue_node(&self, event: DialogueNodeEvent) {
        self.record(PlaytestEvent::DialogueNode(event));
    }

    pub fn record_warning(&self, event: PlaytestWarningEvent) {
        self.record(PlaytestEvent::Warning(event));
    }

    /// Flushes and cleanly stops the session writer thread (safe to call multiple times).
    pub fn flush_and_shutdown(&mut self) {
        if self.registered_global {
            if let Ok(mut guard) = GLOBAL_SESSION_LOGGER.lock() {
                *guard = None;
            }
            self.registered_global = false;
        }
        if let Some(tx) = self.sender.take() {
            let _ = tx.send(SessionWriterMsg::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SessionEventLogger {
    fn drop(&mut self) {
        self.flush_and_shutdown();
    }
}

fn session_writer_loop(file: File, rx: mpsc::Receiver<SessionWriterMsg>) {
    let mut writer = BufWriter::with_capacity(16 * 1024, file);
    for msg in rx {
        match msg {
            SessionWriterMsg::Event { unix_ms, event } => {
                let line = serialize_playtest_event_jsonl(unix_ms, &event);
                if writeln!(writer, "{line}").is_ok() {
                    let _ = writer.flush();
                }
            }
            SessionWriterMsg::Shutdown => break,
        }
    }
    let _ = writer.flush();
}

/// Records a typed [`PlaytestEvent`] into the currently active live playtest session log (no-op if disabled).
pub fn record_playtest_event(event: PlaytestEvent) {
    let tx = GLOBAL_SESSION_LOGGER.lock().ok().and_then(|g| g.clone());
    if let Some(tx) = tx {
        let _ = tx.try_send(SessionWriterMsg::Event {
            unix_ms: unix_now_ms(),
            event,
        });
    }
}

/// Records an equipment equip/unequip attempt & refusal reason into the active session log.
pub fn record_equip_attempt(event: EquipAttemptEvent) {
    record_playtest_event(PlaytestEvent::EquipAttempt(event));
}

/// Records a combat strike (d20 roll, hit/crit, damage, modifiers) into the active session log.
pub fn record_combat_strike(event: CombatStrikeEvent) {
    record_playtest_event(PlaytestEvent::CombatStrike(event));
}

/// Records a dialogue node/script transition into the active session log.
pub fn record_dialogue_node(event: DialogueNodeEvent) {
    record_playtest_event(PlaytestEvent::DialogueNode(event));
}

/// Records a runtime warning/anomaly into the active session log.
pub fn record_playtest_warning(event: PlaytestWarningEvent) {
    record_playtest_event(PlaytestEvent::Warning(event));
}

/// Fixed-capacity stack UTF-8 string (`Copy`, zero heap allocations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedStr<const N: usize> {
    buf: [u8; N],
    len: u8,
}

impl<const N: usize> Default for FixedStr<N> {
    fn default() -> Self {
        Self { buf: [0u8; N], len: 0 }
    }
}

impl<const N: usize> FixedStr<N> {
    pub fn from_str_trunc(s: &str) -> Self {
        let mut out = Self::default();
        out.set(s);
        out
    }

    pub fn set(&mut self, s: &str) {
        let cap = N.min(u8::MAX as usize);
        let bytes = s.as_bytes();
        let mut n = bytes.len().min(cap);
        while n > 0 && !s.is_char_boundary(n) {
            n -= 1;
        }
        self.buf[..n].copy_from_slice(&bytes[..n]);
        self.len = n as u8;
    }

    pub fn as_str(&self) -> &str {
        let n = (self.len as usize).min(N);
        std::str::from_utf8(&self.buf[..n]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Mutually exclusive top-level frame stage buckets used to identify the slowest stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StageKind {
    #[default]
    Unknown,
    Pathfind,
    Script,
    SimOther,
    ClientPump,
    UiHud,
    SceneUpdate,
    GpuPrep,
    Skinning,
    GpuUniforms,
    PbrPrepare,
    ShadowPass,
    MainPass,
    Submit,
    GuiPass,
    Present,
}

impl StageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Pathfind => "pathfind",
            Self::Script => "script",
            Self::SimOther => "sim_other",
            Self::ClientPump => "client_pump",
            Self::UiHud => "ui_hud",
            Self::SceneUpdate => "scene_update",
            Self::GpuPrep => "gpu_prep",
            Self::Skinning => "skinning",
            Self::GpuUniforms => "gpu_uniforms",
            Self::PbrPrepare => "pbr_prepare",
            Self::ShadowPass => "shadow_pass",
            Self::MainPass => "main_pass",
            Self::Submit => "submit",
            Self::GuiPass => "gui_pass",
            Self::Present => "present",
        }
    }
}

/// Zero-allocation bitmask classifying hitch causes on a single frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitchCauses(pub u32);

impl HitchCauses {
    pub const NONE: u32 = 0;
    pub const SIM_SPIKE: u32 = 1 << 0;
    pub const PATHFIND_SPIKE: u32 = 1 << 1;
    pub const SCRIPT_SPIKE: u32 = 1 << 2;
    pub const UI_SIM_SPIKE: u32 = 1 << 3;
    pub const SCENE_UPDATE_SPIKE: u32 = 1 << 4;
    pub const GPU_CPU_SPIKE: u32 = 1 << 5;
    pub const PBR_PREP_SPIKE: u32 = 1 << 6;
    pub const SHADOW_SPIKE: u32 = 1 << 7;
    pub const SKINNING_SPIKE: u32 = 1 << 8;
    pub const GUI_DRAW_SPIKE: u32 = 1 << 9;
    pub const GPU_STALL: u32 = 1 << 10;
    pub const DYNAMIC_PBR_MOUNT: u32 = 1 << 11;
    pub const PSO_COMPILE: u32 = 1 << 12;
    pub const TEXTURE_UPLOAD: u32 = 1 << 13;
    pub const CREATURE_REBUILD: u32 = 1 << 14;
    pub const AREA_LOAD: u32 = 1 << 15;

    #[inline]
    pub const fn has(self, flag: u32) -> bool {
        (self.0 & flag) != 0
    }

    #[inline]
    pub fn set(&mut self, flag: u32) {
        self.0 |= flag;
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Writes cause tag names as a JSON string array into `out` without intermediate `Vec`s.
    pub fn write_json_array(self, out: &mut String) {
        const LABELS: &[(u32, &str)] = &[
            (HitchCauses::AREA_LOAD, "area_load"),
            (HitchCauses::DYNAMIC_PBR_MOUNT, "dynamic_pbr_mount"),
            (HitchCauses::PSO_COMPILE, "pso_compile"),
            (HitchCauses::TEXTURE_UPLOAD, "texture_upload"),
            (HitchCauses::CREATURE_REBUILD, "creature_rebuild"),
            (HitchCauses::PATHFIND_SPIKE, "pathfind_spike"),
            (HitchCauses::SCRIPT_SPIKE, "script_spike"),
            (HitchCauses::SIM_SPIKE, "sim_spike"),
            (HitchCauses::UI_SIM_SPIKE, "ui_sim_spike"),
            (HitchCauses::SCENE_UPDATE_SPIKE, "scene_update_spike"),
            (HitchCauses::PBR_PREP_SPIKE, "pbr_prep_spike"),
            (HitchCauses::SHADOW_SPIKE, "shadow_spike"),
            (HitchCauses::SKINNING_SPIKE, "skinning_spike"),
            (HitchCauses::GPU_CPU_SPIKE, "gpu_cpu_spike"),
            (HitchCauses::GUI_DRAW_SPIKE, "gui_draw_spike"),
            (HitchCauses::GPU_STALL, "gpu_stall"),
        ];
        out.push('[');
        let mut first = true;
        for &(bit, label) in LABELS {
            if self.has(bit) {
                if !first {
                    out.push(',');
                }
                first = false;
                out.push('"');
                out.push_str(label);
                out.push('"');
            }
        }
        out.push(']');
    }
}

/// Compact per-frame render/scene counters (`Copy`, zero allocations).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCounters {
    pub instances: u32,
    pub items: u32,
    pub lights: u32,
    pub emitters: u32,
    pub vanilla_draws: u32,
    pub vanilla_tris: u32,
    pub pbr_draws: u32,
    pub pbr_tris: u32,
    pub shadow_draws: u32,
    pub shadow_tris: u32,
    pub pbr_instances: u32,
    pub pbr_skinned_instances: u32,
    pub pbr_skinned_verts: u32,
    pub path_calls: u32,
    pub dynamic_pbr_mounts: u16,
    pub pso_compiles: u16,
    pub texture_uploads: u16,
    pub creature_rebuilds: u16,
}

/// Lightweight per-frame snapshot captured inside `Gpu::render` (always populated at ~150 ns cost).
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuFrameTelemetry {
    pub gpu_cpu_ms: f32,
    pub prep_ms: f32,
    pub skin_ms: f32,
    pub unif_ms: f32,
    pub pbr_prep_ms: f32,
    pub pbr_skin_ms: f32,
    pub pbr_lights_ms: f32,
    pub upload_ms: f32,
    pub enc_shadow_ms: f32,
    pub enc_scene_ms: f32,
    pub enc_post_ms: f32,
    pub submit_ms: f32,
    pub vanilla_draws: u32,
    pub vanilla_tris: u32,
    pub vanilla_shadow_draws: u32,
    pub vanilla_shadow_tris: u32,
    pub pbr_draws: u32,
    pub pbr_tris: u32,
    pub pbr_shadow_draws: u32,
    pub pbr_shadow_tris: u32,
    pub pbr_instances: u32,
    pub pbr_skinned_instances: u32,
    pub pbr_skinned_verts: u32,
    pub dynamic_pbr_mounts: u16,
    pub pso_compiles: u16,
    pub texture_uploads: u16,
}

/// Lightweight per-frame simulation breakdown passed across `Overlay` -> `Viewer`.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayFrameTelemetry {
    pub sim_ms: f32,
    pub ai_update_ms: f32,
    pub path_ms: f32,
    pub path_calls: u32,
    pub script_ms: f32,
    pub client_pump_ms: f32,
    pub hud_sync_ms: f32,
    pub creature_rebuilds: u16,
    pub slow_entity: FixedStr<32>,
    pub slow_script: FixedStr<32>,
}

/// One complete frame record stored in [`FrameRingBuffer`] (`Copy`, zero heap allocations).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameSample {
    pub frame_index: u64,
    pub elapsed_s: f64,
    pub module: FixedStr<32>,
    pub player_xy: [f32; 2],
    pub camera_xyz: [f32; 3],
    pub camera_yaw: f32,
    pub fps_limit: u32,
    pub redeemed_combat: bool,

    pub total_ms: f32,
    pub ui_sim_ms: f32,
    pub sim_ms: f32,
    pub ai_update_ms: f32,
    pub path_ms: f32,
    pub script_ms: f32,
    pub client_pump_ms: f32,
    pub hud_sync_ms: f32,
    pub play_ms: f32,
    pub scene_update_ms: f32,
    pub gpu_cpu_ms: f32,
    pub gpu_prep_ms: f32,
    pub gpu_skin_ms: f32,
    pub gpu_unif_ms: f32,
    pub pbr_prepare_ms: f32,
    pub pbr_skin_ms: f32,
    pub pbr_lights_ms: f32,
    pub shadow_pass_ms: f32,
    pub main_pass_ms: f32,
    pub submit_ms: f32,
    pub gui_pass_ms: f32,
    pub present_ms: f32,

    pub counters: FrameCounters,
    pub causes: HitchCauses,
    pub top_stage: StageKind,
    pub slow_entity: FixedStr<32>,
    pub slow_script: FixedStr<32>,
}

/// Classifies hitch causes and selects the dominant slow stage for `sample`.
pub fn classify_frame(sample: &mut FrameSample, area_load_grace: bool) {
    let mut causes = HitchCauses::default();
    if area_load_grace {
        causes.set(HitchCauses::AREA_LOAD);
    }
    if sample.counters.dynamic_pbr_mounts > 0 {
        causes.set(HitchCauses::DYNAMIC_PBR_MOUNT);
    }
    if sample.counters.pso_compiles > 0 {
        causes.set(HitchCauses::PSO_COMPILE);
    }
    if sample.counters.texture_uploads > 0 {
        causes.set(HitchCauses::TEXTURE_UPLOAD);
    }
    if sample.counters.creature_rebuilds > 0 {
        causes.set(HitchCauses::CREATURE_REBUILD);
    }
    if sample.path_ms >= 4.0 {
        causes.set(HitchCauses::PATHFIND_SPIKE);
    }
    if sample.script_ms >= 4.0 {
        causes.set(HitchCauses::SCRIPT_SPIKE);
    }
    if sample.sim_ms >= 6.0 {
        causes.set(HitchCauses::SIM_SPIKE);
    }
    let ui_non_sim = (sample.ui_sim_ms - sample.sim_ms).max(0.0);
    if ui_non_sim >= 5.0 {
        causes.set(HitchCauses::UI_SIM_SPIKE);
    }
    if sample.scene_update_ms >= 4.0 || sample.play_ms >= 5.0 {
        causes.set(HitchCauses::SCENE_UPDATE_SPIKE);
    }
    if sample.pbr_prepare_ms >= 3.5 {
        causes.set(HitchCauses::PBR_PREP_SPIKE);
    }
    if sample.shadow_pass_ms >= 2.5 {
        causes.set(HitchCauses::SHADOW_SPIKE);
    }
    if (sample.gpu_skin_ms + sample.pbr_skin_ms) >= 3.0 {
        causes.set(HitchCauses::SKINNING_SPIKE);
    }
    if sample.gpu_cpu_ms >= 8.0 {
        causes.set(HitchCauses::GPU_CPU_SPIKE);
    }
    if sample.gui_pass_ms >= 3.5 {
        causes.set(HitchCauses::GUI_DRAW_SPIKE);
    }
    if sample.present_ms >= 10.0 {
        causes.set(HitchCauses::GPU_STALL);
    }
    sample.causes = causes;

    // Pick the single largest mutually exclusive bucket.
    let sim_other = (sample.sim_ms - sample.path_ms - sample.script_ms).max(0.0);
    let ui_hud = (sample.ui_sim_ms - sample.sim_ms - sample.client_pump_ms).max(sample.hud_sync_ms).max(0.0);
    let scene_upd = sample.scene_update_ms.max(sample.play_ms);
    let skinning = sample.gpu_skin_ms + sample.pbr_skin_ms;
    let pbr_non_skin = (sample.pbr_prepare_ms - sample.pbr_skin_ms).max(0.0);

    let buckets = [
        (StageKind::Pathfind, sample.path_ms),
        (StageKind::Script, sample.script_ms),
        (StageKind::SimOther, sim_other),
        (StageKind::ClientPump, sample.client_pump_ms),
        (StageKind::UiHud, ui_hud),
        (StageKind::SceneUpdate, scene_upd),
        (StageKind::GpuPrep, sample.gpu_prep_ms),
        (StageKind::Skinning, skinning),
        (StageKind::GpuUniforms, sample.gpu_unif_ms),
        (StageKind::PbrPrepare, pbr_non_skin),
        (StageKind::ShadowPass, sample.shadow_pass_ms),
        (StageKind::MainPass, sample.main_pass_ms),
        (StageKind::Submit, sample.submit_ms),
        (StageKind::GuiPass, sample.gui_pass_ms),
        (StageKind::Present, sample.present_ms),
    ];
    let mut best_kind = StageKind::Unknown;
    let mut best_ms = 0.0f32;
    for (kind, ms) in buckets {
        if ms.is_finite() && ms > best_ms {
            best_ms = ms;
            best_kind = kind;
        }
    }
    sample.top_stage = best_kind;
}

/// Fixed-size zero-allocation ring buffer of recent [`FrameSample`]s.
pub struct FrameRingBuffer {
    buf: Box<[FrameSample; RING_CAPACITY]>,
    head: usize,
    len: usize,
}

impl Default for FrameRingBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameRingBuffer {
    pub fn new() -> Self {
        Self {
            buf: Box::new([FrameSample::default(); RING_CAPACITY]),
            head: 0,
            len: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, sample: FrameSample) {
        self.buf[self.head] = sample;
        self.head = (self.head + 1) % RING_CAPACITY;
        if self.len < RING_CAPACITY {
            self.len += 1;
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    pub fn latest(&self) -> Option<&FrameSample> {
        if self.len == 0 {
            return None;
        }
        let idx = (self.head + RING_CAPACITY - 1) % RING_CAPACITY;
        Some(&self.buf[idx])
    }

    /// Computes exact rolling percentiles and per-stage averages/maxes across stored frames.
    pub fn summarize(&self, hitch_threshold_ms: f32) -> RollingSummary {
        let mut s = RollingSummary::default();
        if self.len == 0 {
            return s;
        }
        let mut totals = [0.0f32; RING_CAPACITY];
        let n = self.len;
        let start = if self.len == RING_CAPACITY { self.head } else { 0 };
        let mut sum_total = 0.0f64;
        let mut sum_ui_sim = 0.0f64;
        let mut sum_sim = 0.0f64;
        let mut sum_path = 0.0f64;
        let mut sum_play = 0.0f64;
        let mut sum_gpu_cpu = 0.0f64;
        let mut sum_pbr = 0.0f64;
        let mut sum_shadow = 0.0f64;
        let mut sum_gui = 0.0f64;
        let mut sum_present = 0.0f64;
        let mut min_ms = f32::INFINITY;
        let mut max_ms = 0.0f32;

        for k in 0..n {
            let f = &self.buf[(start + k) % RING_CAPACITY];
            let t = sanitize_f32(f.total_ms);
            totals[k] = t;
            sum_total += f64::from(t);
            sum_ui_sim += f64::from(sanitize_f32(f.ui_sim_ms));
            sum_sim += f64::from(sanitize_f32(f.sim_ms));
            sum_path += f64::from(sanitize_f32(f.path_ms));
            sum_play += f64::from(sanitize_f32(f.play_ms));
            sum_gpu_cpu += f64::from(sanitize_f32(f.gpu_cpu_ms));
            sum_pbr += f64::from(sanitize_f32(f.pbr_prepare_ms));
            sum_shadow += f64::from(sanitize_f32(f.shadow_pass_ms));
            sum_gui += f64::from(sanitize_f32(f.gui_pass_ms));
            sum_present += f64::from(sanitize_f32(f.present_ms));
            if t < min_ms {
                min_ms = t;
            }
            if t > max_ms {
                max_ms = t;
            }
            if t > hitch_threshold_ms {
                s.hitches += 1;
            }
            s.max_ui_sim_ms = s.max_ui_sim_ms.max(sanitize_f32(f.ui_sim_ms));
            s.max_path_ms = s.max_path_ms.max(sanitize_f32(f.path_ms));
            s.max_play_ms = s.max_play_ms.max(sanitize_f32(f.play_ms));
            s.max_gpu_cpu_ms = s.max_gpu_cpu_ms.max(sanitize_f32(f.gpu_cpu_ms));
            s.max_gui_ms = s.max_gui_ms.max(sanitize_f32(f.gui_pass_ms));
            s.max_present_ms = s.max_present_ms.max(sanitize_f32(f.present_ms));
        }

        totals[..n].sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| -> f32 {
            let idx = ((n as f64 - 1.0) * p).round().clamp(0.0, (n - 1) as f64) as usize;
            totals[idx]
        };

        let last = self.latest().copied().unwrap_or_default();
        let nf = n as f64;
        let avg_ms = (sum_total / nf) as f32;
        s.frames = n as u32;
        s.module = last.module;
        s.player_xy = last.player_xy;
        s.camera_xyz = last.camera_xyz;
        s.avg_ms = avg_ms;
        s.avg_fps = if avg_ms > 1e-4 { 1000.0 / avg_ms } else { 0.0 };
        s.min_ms = if min_ms.is_finite() { min_ms } else { 0.0 };
        s.p50_ms = pct(0.50);
        s.p95_ms = pct(0.95);
        s.p99_ms = pct(0.99);
        s.max_ms = max_ms;
        s.avg_ui_sim_ms = (sum_ui_sim / nf) as f32;
        s.avg_sim_ms = (sum_sim / nf) as f32;
        s.avg_path_ms = (sum_path / nf) as f32;
        s.avg_play_ms = (sum_play / nf) as f32;
        s.avg_gpu_cpu_ms = (sum_gpu_cpu / nf) as f32;
        s.avg_pbr_ms = (sum_pbr / nf) as f32;
        s.avg_shadow_ms = (sum_shadow / nf) as f32;
        s.avg_gui_ms = (sum_gui / nf) as f32;
        s.avg_present_ms = (sum_present / nf) as f32;
        s.counters = last.counters;
        s
    }
}

/// Aggregated statistics across the rolling frame window.
#[derive(Clone, Copy, Debug, Default)]
pub struct RollingSummary {
    pub frames: u32,
    pub hitches: u32,
    pub module: FixedStr<32>,
    pub player_xy: [f32; 2],
    pub camera_xyz: [f32; 3],
    pub avg_ms: f32,
    pub avg_fps: f32,
    pub min_ms: f32,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub max_ms: f32,
    pub avg_ui_sim_ms: f32,
    pub avg_sim_ms: f32,
    pub avg_path_ms: f32,
    pub avg_play_ms: f32,
    pub avg_gpu_cpu_ms: f32,
    pub avg_pbr_ms: f32,
    pub avg_shadow_ms: f32,
    pub avg_gui_ms: f32,
    pub avg_present_ms: f32,
    pub max_ui_sim_ms: f32,
    pub max_path_ms: f32,
    pub max_play_ms: f32,
    pub max_gpu_cpu_ms: f32,
    pub max_gui_ms: f32,
    pub max_present_ms: f32,
    pub counters: FrameCounters,
}

/// Record of a single placeable whose resolved PBR key disagrees with its `model.name`/`template`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceableMismatch {
    pub instance_idx: usize,
    pub object_id: Option<u32>,
    pub model_name: String,
    pub placed_template: String,
    pub resolved_pbr_key: String,
    pub position: [f32; 3],
}

/// Result of an asset-integrity scan on module load or dynamic PBR mount.
#[derive(Clone, Debug, Default)]
pub struct AssetIntegrityReport {
    pub module: String,
    pub reason: String,
    pub mounted_pbr_templates: usize,
    pub pbr_vram_mb: f32,
    pub placeable_count: usize,
    pub pbr_matched_placeables: usize,
    pub mismatches: Vec<PlaceableMismatch>,
}

/// Returns `true` when `resolved_pbr_key` is a legitimate match for a placeable with
/// `model_name` and `placed_template`.
///
/// Intentional `pr_*` room-replacement / bespoke scene assets (e.g. `pr_tel_atrium_tree_a`)
/// match when their own model/template matches or starts with `pr_`, whereas standard placeables
/// (`plc_*`, `plant_*`, etc.) MUST match either `model_name` or `placed_template` case-insensitively.
pub fn placeable_pbr_key_is_consistent(
    model_name: &str,
    placed_template: &str,
    resolved_pbr_key: &str,
) -> bool {
    let key = resolved_pbr_key.trim();
    if key.is_empty() {
        return true;
    }
    let m = model_name.trim();
    let t = placed_template.trim();
    if (!m.is_empty() && key.eq_ignore_ascii_case(m))
        || (!t.is_empty() && key.eq_ignore_ascii_case(t))
    {
        return true;
    }
    // Intentional custom `pr_*` room/prop replacements keyed on a `pr_*` model or template.
    if key.len() >= 3
        && key[..3].eq_ignore_ascii_case("pr_")
        && ((m.len() >= 3 && m[..3].eq_ignore_ascii_case("pr_"))
            || (t.len() >= 3 && t[..3].eq_ignore_ascii_case("pr_")))
    {
        return true;
    }
    false
}

/// Area-load / module-transition timing & census summary event.
#[derive(Clone, Debug, Default)]
pub struct AreaLoadEvent {
    pub module: String,
    pub reason: String,
    pub load_ms: f32,
    pub load_module_ms: f32,
    pub pbr_mount_ms: f32,
    pub gpu_load_ms: f32,
    pub autosave_ms: f32,
    pub instances: usize,
    pub items: usize,
    pub lights: usize,
    pub emitters: usize,
    pub mounted_pbr_templates: usize,
    pub pbr_vram_mb: f32,
    pub gpu_adapter: String,
}

/// Per-stage timing breakdown of a manual save, quicksave, or transition autosave.
#[derive(Clone, Debug, Default)]
pub struct SaveTimingEvent {
    pub mode: String,
    pub module: String,
    pub ok: bool,
    pub screenshot_ms: f32,
    pub env_open_ms: f32,
    pub load_base_ms: f32,
    pub sim_save_ms: f32,
    pub write_disk_ms: f32,
    pub total_ms: f32,
    pub sav_bytes: u64,
    pub modules_count: u32,
    pub files_count: u32,
}

static LAST_SAVE_STAGES: Mutex<Option<SaveTimingEvent>> = Mutex::new(None);

/// Stores the inner save stage breakdown (`env_open`, `load_base`, `sim_save`, `write_disk`)
/// recorded by `savegame::write` so `Viewer` can attach it to its outer `SaveTimingEvent`.
pub fn set_last_save_stage_timings(event: SaveTimingEvent) {
    if let Ok(mut guard) = LAST_SAVE_STAGES.lock() {
        *guard = Some(event);
    }
}

/// Takes the latest inner save stage breakdown written by `savegame::write`.
pub fn take_last_save_stage_timings() -> Option<SaveTimingEvent> {
    LAST_SAVE_STAGES.lock().ok().and_then(|mut g| g.take())
}

/// Event sent to the non-blocking background JSONL writer thread.
enum TelemetryEvent {
    Hitch {
        unix_ms: u64,
        threshold_ms: f32,
        suppressed_in_window: u32,
        sample: FrameSample,
    },
    Summary {
        unix_ms: u64,
        kind: &'static str,
        summary: RollingSummary,
    },
    AreaLoad {
        unix_ms: u64,
        event: AreaLoadEvent,
    },
    Save {
        unix_ms: u64,
        event: SaveTimingEvent,
    },
    AssetIntegrity {
        unix_ms: u64,
        report: AssetIntegrityReport,
    },
    Shutdown,
}

/// Default telemetry JSONL log path: `%LOCALAPPDATA%\ProjectRedemption\telemetry\perf_telemetry.jsonl`.
pub fn default_telemetry_path() -> PathBuf {
    if let Ok(p) = std::env::var("REDEMPTION_TELEMETRY_PATH")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.is_empty()
    {
        return PathBuf::from(local)
            .join("ProjectRedemption")
            .join("telemetry")
            .join("perf_telemetry.jsonl");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg)
            .join("project-redemption")
            .join("telemetry")
            .join("perf_telemetry.jsonl");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("project-redemption")
            .join("telemetry")
            .join("perf_telemetry.jsonl");
    }
    std::env::temp_dir().join("project-redemption-perf-telemetry.jsonl")
}

#[derive(Clone, Copy, Debug)]
struct EnvConfig {
    enabled: bool,
    verbose_stderr: bool,
    hitch_threshold_ms: f32,
    summary_interval_s: f64,
}

fn env_config() -> EnvConfig {
    static CFG: OnceLock<EnvConfig> = OnceLock::new();
    *CFG.get_or_init(|| {
        let raw = std::env::var("PR_TELEMETRY").unwrap_or_default();
        let norm = raw.trim().to_ascii_lowercase();
        let enabled = !matches!(norm.as_str(), "0" | "off" | "false" | "no");
        let verbose_stderr = matches!(norm.as_str(), "verbose" | "2" | "stderr")
            || std::env::var("PR_PROFILE_FRAME").is_ok_and(|v| !v.is_empty() && v != "0");
        let hitch_threshold_ms = std::env::var("PR_HITCH_MS")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(5.0, 500.0))
            .unwrap_or(DEFAULT_HITCH_THRESHOLD_MS);
        let summary_interval_s = if matches!(norm.as_str(), "1" | "on" | "true" | "verbose" | "2") {
            DEFAULT_SUMMARY_INTERVAL_S
        } else {
            15.0
        };
        EnvConfig { enabled, verbose_stderr, hitch_threshold_ms, summary_interval_s }
    })
}

/// Live runtime performance & asset-integrity telemetry controller owned by `Viewer`.
pub struct PerfTelemetry {
    enabled: bool,
    verbose_stderr: bool,
    hitch_threshold_ms: f32,
    summary_interval_s: f64,
    started_at: Instant,
    frame_counter: u64,
    area_load_grace_frames: u8,
    last_hitch_log_s: f64,
    suppressed_hitches: u32,
    last_summary_s: f64,
    ring: FrameRingBuffer,
    path: PathBuf,
    sender: Option<SyncSender<TelemetryEvent>>,
    worker: Option<JoinHandle<()>>,
    session_log: Option<SessionEventLogger>,
}

impl Default for PerfTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl PerfTelemetry {
    /// Creates a telemetry instance configured from environment variables (`PR_TELEMETRY`,
    /// `PR_HITCH_MS`, `REDEMPTION_TELEMETRY_PATH`, `REDEMPTION_SESSION_LOG_DIR`) and automatically
    /// opens a non-clobbering per-session playtest event log (`logs/sessions/playtest_<ts>.jsonl`).
    pub fn new() -> Self {
        let cfg = env_config();
        Self::with_config_and_session_dir(
            default_telemetry_path(),
            Some(default_session_logs_dir()),
            cfg.enabled,
            cfg.verbose_stderr,
            cfg.hitch_threshold_ms,
            cfg.summary_interval_s,
        )
    }

    /// Creates a telemetry instance targeting an explicit path & thresholds (for tests & tools).
    pub fn with_config(
        path: PathBuf,
        enabled: bool,
        verbose_stderr: bool,
        hitch_threshold_ms: f32,
        summary_interval_s: f64,
    ) -> Self {
        Self::with_config_and_session_dir(
            path,
            None,
            enabled,
            verbose_stderr,
            hitch_threshold_ms,
            summary_interval_s,
        )
    }

    /// Creates a telemetry instance with both a perf JSONL path and an optional per-session event
    /// log directory (`logs/sessions/`).
    pub fn with_config_and_session_dir(
        path: PathBuf,
        session_dir: Option<PathBuf>,
        enabled: bool,
        verbose_stderr: bool,
        hitch_threshold_ms: f32,
        summary_interval_s: f64,
    ) -> Self {
        let (sender, worker) = if enabled {
            let (tx, rx) = mpsc::sync_channel::<TelemetryEvent>(WRITER_CHANNEL_CAPACITY);
            let writer_path = path.clone();
            let handle = thread::Builder::new()
                .name("pr-perf-telemetry".into())
                .spawn(move || writer_loop(&writer_path, rx))
                .ok();
            if handle.is_some() { (Some(tx), handle) } else { (None, None) }
        } else {
            (None, None)
        };
        let session_log = if enabled {
            session_dir.and_then(|dir| {
                let mut log = SessionEventLogger::in_dir(&dir)?;
                log.register_global();
                Some(log)
            })
        } else {
            None
        };
        Self {
            enabled,
            verbose_stderr,
            hitch_threshold_ms: hitch_threshold_ms.clamp(5.0, 500.0),
            summary_interval_s: summary_interval_s.max(1.0),
            started_at: Instant::now(),
            frame_counter: 0,
            area_load_grace_frames: 2,
            last_hitch_log_s: -10.0,
            suppressed_hitches: 0,
            last_summary_s: 0.0,
            ring: FrameRingBuffer::new(),
            path,
            sender,
            worker,
            session_log,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Path to the active non-clobbering per-session playtest event log, if enabled.
    pub fn session_log_path(&self) -> Option<&Path> {
        self.session_log.as_ref().map(SessionEventLogger::path)
    }

    /// Writes a typed [`PlaytestEvent`] directly to this instance's per-session JSONL log.
    pub fn record_playtest_event(&self, event: PlaytestEvent) {
        if let Some(log) = &self.session_log {
            log.record(event);
        }
    }

    pub fn hitch_threshold_ms(&self) -> f32 {
        self.hitch_threshold_ms
    }

    pub fn ring(&self) -> &FrameRingBuffer {
        &self.ring
    }

    /// Marks the next 2 frames as post-load warm-up frames (`area_load` tagged) and logs an
    /// `area_load` record asynchronously.
    pub fn record_area_load(&mut self, event: AreaLoadEvent) {
        self.area_load_grace_frames = 2;
        if self.verbose_stderr {
            eprintln!(
                "[telemetry][area_load] module={} reason={} total={:.1}ms (mod={:.1} pbr={:.1} gpu={:.1} autosave={:.1}) insts={} items={} lights={} emitters={} pbr_tmpl={} pbr_vram={:.1}MB",
                event.module,
                event.reason,
                event.load_ms,
                event.load_module_ms,
                event.pbr_mount_ms,
                event.gpu_load_ms,
                event.autosave_ms,
                event.instances,
                event.items,
                event.lights,
                event.emitters,
                event.mounted_pbr_templates,
                event.pbr_vram_mb,
            );
        }
        if let Some(tx) = &self.sender {
            let _ = tx.try_send(TelemetryEvent::AreaLoad { unix_ms: unix_now_ms(), event });
        }
    }

    /// Records a manual save, quicksave, or transition autosave stage breakdown asynchronously.
    pub fn record_save(&mut self, event: SaveTimingEvent) {
        if self.verbose_stderr {
            eprintln!(
                "[telemetry][save] mode={} module={} ok={} total={:.1}ms (shot={:.1} env={:.1} load={:.1} sim={:.1} disk={:.1}) sav_bytes={} modules={} files={}",
                event.mode,
                event.module,
                event.ok,
                event.total_ms,
                event.screenshot_ms,
                event.env_open_ms,
                event.load_base_ms,
                event.sim_save_ms,
                event.write_disk_ms,
                event.sav_bytes,
                event.modules_count,
                event.files_count,
            );
        }
        if !event.ok
            && let Some(log) = &self.session_log
        {
            log.record_warning(PlaytestWarningEvent {
                subsystem: "save".into(),
                code: "save_failed".into(),
                message: format!("save mode={} failed in module={}", event.mode, event.module),
                module: event.module.clone(),
            });
        }
        if let Some(tx) = &self.sender {
            let _ = tx.try_send(TelemetryEvent::Save { unix_ms: unix_now_ms(), event });
        }
    }

    /// Records an asset-integrity audit result, printing an immediate loud warning whenever any
    /// `ObjectKind::Placeable` resolves to a mismatched PBR key.
    pub fn record_asset_integrity(&mut self, report: AssetIntegrityReport) {
        if !report.mismatches.is_empty() {
            eprintln!(
                "[telemetry][ASSET-MISMATCH] module={} reason={} mismatches={}/{} (mounted_pbr={})",
                report.module,
                report.reason,
                report.mismatches.len(),
                report.placeable_count,
                report.mounted_pbr_templates,
            );
            for m in report.mismatches.iter().take(8) {
                eprintln!(
                    "  [asset-mismatch] inst={} id={:?} model='{}' tpl='{}' -> resolved_pbr='{}' at ({:.1},{:.1},{:.1})",
                    m.instance_idx,
                    m.object_id,
                    m.model_name,
                    m.placed_template,
                    m.resolved_pbr_key,
                    m.position[0],
                    m.position[1],
                    m.position[2],
                );
            }
        } else if self.verbose_stderr {
            eprintln!(
                "[telemetry][asset_integrity] module={} reason={} ok: placeables={} pbr_matched={} mounted_tmpl={} vram={:.1}MB",
                report.module,
                report.reason,
                report.placeable_count,
                report.pbr_matched_placeables,
                report.mounted_pbr_templates,
                report.pbr_vram_mb,
            );
        }
        if !report.mismatches.is_empty()
            && let Some(log) = &self.session_log
        {
            log.record_warning(PlaytestWarningEvent {
                subsystem: "asset_integrity".into(),
                code: "pbr_mismatch".into(),
                message: format!(
                    "{}/{} placeables mismatched (reason={})",
                    report.mismatches.len(),
                    report.placeable_count,
                    report.reason
                ),
                module: report.module.clone(),
            });
        }
        if let Some(tx) = &self.sender {
            let _ = tx.try_send(TelemetryEvent::AssetIntegrity { unix_ms: unix_now_ms(), report });
        }
    }

    /// Records one completed gameplay frame (zero heap allocations on normal steady-state frames!).
    pub fn record_frame(&mut self, mut sample: FrameSample) {
        self.frame_counter = self.frame_counter.wrapping_add(1);
        let now_s = self.started_at.elapsed().as_secs_f64();
        sample.frame_index = self.frame_counter;
        sample.elapsed_s = now_s;
        let grace = self.area_load_grace_frames > 0;
        if self.area_load_grace_frames > 0 {
            self.area_load_grace_frames -= 1;
        }
        classify_frame(&mut sample, grace);
        self.ring.push(sample);

        if !self.enabled {
            return;
        }

        // Automatic rate-limited hitch capture (skip area-load first frame unless severe > 2x threshold).
        let is_hitch = sample.total_ms > self.hitch_threshold_ms
            && (!grace || sample.total_ms > self.hitch_threshold_ms * 2.0);
        if is_hitch {
            if (now_s - self.last_hitch_log_s) * 1000.0 >= HITCH_MIN_INTERVAL_MS {
                let suppressed = self.suppressed_hitches;
                self.suppressed_hitches = 0;
                self.last_hitch_log_s = now_s;
                if self.verbose_stderr {
                    let mut tags = String::with_capacity(64);
                    sample.causes.write_json_array(&mut tags);
                    eprintln!(
                        "[telemetry][hitch] mod={} pos=({:.1},{:.1}) tot={:.2}ms top={} causes={} | ui_sim={:.2}(sim={:.2} path={:.2}/{} scr={:.2}) play={:.2} gpu={:.2}(pbr={:.2} sh={:.2} sc={:.2}) gui={:.2} pres={:.2} | entity='{}' script='{}'",
                        sample.module.as_str(),
                        sample.player_xy[0],
                        sample.player_xy[1],
                        sample.total_ms,
                        sample.top_stage.as_str(),
                        tags,
                        sample.ui_sim_ms,
                        sample.sim_ms,
                        sample.path_ms,
                        sample.counters.path_calls,
                        sample.script_ms,
                        sample.play_ms,
                        sample.gpu_cpu_ms,
                        sample.pbr_prepare_ms,
                        sample.shadow_pass_ms,
                        sample.main_pass_ms,
                        sample.gui_pass_ms,
                        sample.present_ms,
                        sample.slow_entity.as_str(),
                        sample.slow_script.as_str(),
                    );
                }
                if let Some(tx) = &self.sender {
                    let _ = tx.try_send(TelemetryEvent::Hitch {
                        unix_ms: unix_now_ms(),
                        threshold_ms: self.hitch_threshold_ms,
                        suppressed_in_window: suppressed,
                        sample,
                    });
                }
            } else {
                self.suppressed_hitches = self.suppressed_hitches.saturating_add(1);
            }
        }

        // Periodic rolling summary every `summary_interval_s` seconds (only when frames exist).
        if now_s - self.last_summary_s >= self.summary_interval_s && self.ring.len() >= 10 {
            self.last_summary_s = now_s;
            let summary = self.ring.summarize(self.hitch_threshold_ms);
            if self.verbose_stderr {
                eprintln!(
                    "[telemetry][summary] mod={} pos=({:.1},{:.1}) n={} avg={:.2}ms ({:.0} fps) p50={:.2} p95={:.2} p99={:.2} max={:.2} hitches={} | ui_sim={:.2} path={:.2} play={:.2} gpu={:.2}(pbr={:.2} sh={:.2}) gui={:.2} pres={:.2} | draws={}/{} tris={}/{} lights={}",
                    summary.module.as_str(),
                    summary.player_xy[0],
                    summary.player_xy[1],
                    summary.frames,
                    summary.avg_ms,
                    summary.avg_fps,
                    summary.p50_ms,
                    summary.p95_ms,
                    summary.p99_ms,
                    summary.max_ms,
                    summary.hitches,
                    summary.avg_ui_sim_ms,
                    summary.avg_path_ms,
                    summary.avg_play_ms,
                    summary.avg_gpu_cpu_ms,
                    summary.avg_pbr_ms,
                    summary.avg_shadow_ms,
                    summary.avg_gui_ms,
                    summary.avg_present_ms,
                    summary.counters.vanilla_draws + summary.counters.pbr_draws,
                    summary.counters.shadow_draws,
                    summary.counters.vanilla_tris + summary.counters.pbr_tris,
                    summary.counters.shadow_tris,
                    summary.counters.lights,
                );
            }
            if let Some(tx) = &self.sender {
                let _ = tx.try_send(TelemetryEvent::Summary {
                    unix_ms: unix_now_ms(),
                    kind: "summary",
                    summary,
                });
            }
        }
    }

    /// Hotkey (`F9`) action: dumps an immediate manual telemetry snapshot and toggles live
    /// stderr echo on/off, returning a human-readable one-line status string.
    pub fn trigger_manual_snapshot_and_toggle_echo(&mut self) -> String {
        self.verbose_stderr = !self.verbose_stderr;
        let summary = self.ring.summarize(self.hitch_threshold_ms);
        if let Some(tx) = &self.sender {
            let _ = tx.try_send(TelemetryEvent::Summary {
                unix_ms: unix_now_ms(),
                kind: "manual_snapshot",
                summary,
            });
        }
        format!(
            "telemetry (F9): echo={} | mod={} avg={:.2}ms ({:.0} fps) p95={:.2} p99={:.2} max={:.2} hitches={} | ui_sim={:.2} play={:.2} gpu={:.2}(pbr={:.2} sh={:.2}) gui={:.2} | log={}",
            if self.verbose_stderr { "ON" } else { "OFF" },
            summary.module.as_str(),
            summary.avg_ms,
            summary.avg_fps,
            summary.p95_ms,
            summary.p99_ms,
            summary.max_ms,
            summary.hitches,
            summary.avg_ui_sim_ms,
            summary.avg_play_ms,
            summary.avg_gpu_cpu_ms,
            summary.avg_pbr_ms,
            summary.avg_shadow_ms,
            summary.avg_gui_ms,
            self.path.display(),
        )
    }

    /// Cleanly flushes and shuts down the background writer threads (safe to call multiple times).
    pub fn flush_and_shutdown(&mut self) {
        if let Some(mut log) = self.session_log.take() {
            log.flush_and_shutdown();
        }
        if let Some(tx) = self.sender.take() {
            let _ = tx.send(TelemetryEvent::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PerfTelemetry {
    fn drop(&mut self) {
        self.flush_and_shutdown();
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as u64
}

#[inline]
fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serializes a hitch frame sample to a single valid JSON line (never panics).
pub fn serialize_hitch_jsonl(
    unix_ms: u64,
    threshold_ms: f32,
    suppressed_in_window: u32,
    s: &FrameSample,
) -> String {
    let mut out = String::with_capacity(640);
    let _ = write!(
        out,
        "{{\"type\":\"hitch\",\"ts_ms\":{unix_ms},\"frame\":{},\"elapsed_s\":{:.3},\"module\":",
        s.frame_index,
        sanitize_f64(s.elapsed_s),
    );
    push_json_str(&mut out, s.module.as_str());
    let _ = write!(
        out,
        ",\"threshold_ms\":{:.2},\"suppressed\":{suppressed_in_window},\"top_stage\":\"{}\",\"causes\":",
        sanitize_f32(threshold_ms),
        s.top_stage.as_str(),
    );
    s.causes.write_json_array(&mut out);
    let _ = write!(
        out,
        ",\"player_xy\":[{:.2},{:.2}],\"camera_xyz\":[{:.2},{:.2},{:.2}],\"camera_yaw\":{:.1},\"fps_limit\":{},\"redeemed_combat\":{},",
        sanitize_f32(s.player_xy[0]),
        sanitize_f32(s.player_xy[1]),
        sanitize_f32(s.camera_xyz[0]),
        sanitize_f32(s.camera_xyz[1]),
        sanitize_f32(s.camera_xyz[2]),
        sanitize_f32(s.camera_yaw),
        s.fps_limit,
        s.redeemed_combat,
    );
    let _ = write!(
        out,
        "\"ms\":{{\"total\":{:.2},\"ui_sim\":{:.2},\"sim\":{:.2},\"ai\":{:.2},\"path\":{:.2},\"script\":{:.2},\"client_pump\":{:.2},\"hud_sync\":{:.2},\"play\":{:.2},\"scene_update\":{:.2},\"gpu_cpu\":{:.2},\"gpu_prep\":{:.2},\"gpu_skin\":{:.2},\"gpu_unif\":{:.2},\"pbr_prepare\":{:.2},\"pbr_skin\":{:.2},\"pbr_lights\":{:.2},\"shadow_pass\":{:.2},\"main_pass\":{:.2},\"submit\":{:.2},\"gui_pass\":{:.2},\"present\":{:.2}}},",
        sanitize_f32(s.total_ms),
        sanitize_f32(s.ui_sim_ms),
        sanitize_f32(s.sim_ms),
        sanitize_f32(s.ai_update_ms),
        sanitize_f32(s.path_ms),
        sanitize_f32(s.script_ms),
        sanitize_f32(s.client_pump_ms),
        sanitize_f32(s.hud_sync_ms),
        sanitize_f32(s.play_ms),
        sanitize_f32(s.scene_update_ms),
        sanitize_f32(s.gpu_cpu_ms),
        sanitize_f32(s.gpu_prep_ms),
        sanitize_f32(s.gpu_skin_ms),
        sanitize_f32(s.gpu_unif_ms),
        sanitize_f32(s.pbr_prepare_ms),
        sanitize_f32(s.pbr_skin_ms),
        sanitize_f32(s.pbr_lights_ms),
        sanitize_f32(s.shadow_pass_ms),
        sanitize_f32(s.main_pass_ms),
        sanitize_f32(s.submit_ms),
        sanitize_f32(s.gui_pass_ms),
        sanitize_f32(s.present_ms),
    );
    let c = &s.counters;
    let _ = write!(
        out,
        "\"counts\":{{\"insts\":{},\"items\":{},\"lights\":{},\"emitters\":{},\"van_draws\":{},\"van_tris\":{},\"pbr_draws\":{},\"pbr_tris\":{},\"sh_draws\":{},\"sh_tris\":{},\"pbr_insts\":{},\"pbr_skinned\":{},\"pbr_skinned_verts\":{},\"path_calls\":{},\"dyn_pbr_mounts\":{},\"pso_compiles\":{},\"tex_uploads\":{},\"creature_rebuilds\":{}}},\"slow_entity\":",
        c.instances,
        c.items,
        c.lights,
        c.emitters,
        c.vanilla_draws,
        c.vanilla_tris,
        c.pbr_draws,
        c.pbr_tris,
        c.shadow_draws,
        c.shadow_tris,
        c.pbr_instances,
        c.pbr_skinned_instances,
        c.pbr_skinned_verts,
        c.path_calls,
        c.dynamic_pbr_mounts,
        c.pso_compiles,
        c.texture_uploads,
        c.creature_rebuilds,
    );
    push_json_str(&mut out, s.slow_entity.as_str());
    out.push_str(",\"slow_script\":");
    push_json_str(&mut out, s.slow_script.as_str());
    out.push('}');
    out
}

/// Serializes a rolling summary or manual snapshot to a single valid JSON line.
pub fn serialize_summary_jsonl(unix_ms: u64, kind: &str, s: &RollingSummary) -> String {
    let mut out = String::with_capacity(512);
    out.push_str("{\"type\":");
    push_json_str(&mut out, kind);
    let _ = write!(out, ",\"ts_ms\":{unix_ms},\"module\":");
    push_json_str(&mut out, s.module.as_str());
    let c = &s.counters;
    let _ = write!(
        out,
        ",\"frames\":{},\"hitches\":{},\"avg_fps\":{:.1},\"frame_ms\":{{\"avg\":{:.2},\"min\":{:.2},\"p50\":{:.2},\"p95\":{:.2},\"p99\":{:.2},\"max\":{:.2}}},\"stage_avg_ms\":{{\"ui_sim\":{:.2},\"sim\":{:.2},\"path\":{:.2},\"play\":{:.2},\"gpu_cpu\":{:.2},\"pbr\":{:.2},\"shadow\":{:.2},\"gui\":{:.2},\"present\":{:.2}}},\"stage_max_ms\":{{\"ui_sim\":{:.2},\"path\":{:.2},\"play\":{:.2},\"gpu_cpu\":{:.2},\"gui\":{:.2},\"present\":{:.2}}},\"player_xy\":[{:.2},{:.2}],\"camera_xyz\":[{:.2},{:.2},{:.2}],\"counts\":{{\"insts\":{},\"lights\":{},\"emitters\":{},\"main_draws\":{},\"main_tris\":{},\"sh_draws\":{},\"sh_tris\":{},\"pbr_insts\":{},\"pbr_skinned_verts\":{}}}}}",
        s.frames,
        s.hitches,
        sanitize_f32(s.avg_fps),
        sanitize_f32(s.avg_ms),
        sanitize_f32(s.min_ms),
        sanitize_f32(s.p50_ms),
        sanitize_f32(s.p95_ms),
        sanitize_f32(s.p99_ms),
        sanitize_f32(s.max_ms),
        sanitize_f32(s.avg_ui_sim_ms),
        sanitize_f32(s.avg_sim_ms),
        sanitize_f32(s.avg_path_ms),
        sanitize_f32(s.avg_play_ms),
        sanitize_f32(s.avg_gpu_cpu_ms),
        sanitize_f32(s.avg_pbr_ms),
        sanitize_f32(s.avg_shadow_ms),
        sanitize_f32(s.avg_gui_ms),
        sanitize_f32(s.avg_present_ms),
        sanitize_f32(s.max_ui_sim_ms),
        sanitize_f32(s.max_path_ms),
        sanitize_f32(s.max_play_ms),
        sanitize_f32(s.max_gpu_cpu_ms),
        sanitize_f32(s.max_gui_ms),
        sanitize_f32(s.max_present_ms),
        sanitize_f32(s.player_xy[0]),
        sanitize_f32(s.player_xy[1]),
        sanitize_f32(s.camera_xyz[0]),
        sanitize_f32(s.camera_xyz[1]),
        sanitize_f32(s.camera_xyz[2]),
        c.instances,
        c.lights,
        c.emitters,
        c.vanilla_draws + c.pbr_draws,
        c.vanilla_tris + c.pbr_tris,
        c.shadow_draws,
        c.shadow_tris,
        c.pbr_instances,
        c.pbr_skinned_verts,
    );
    out
}

/// Serializes an `area_load` event to JSONL.
pub fn serialize_area_load_jsonl(unix_ms: u64, e: &AreaLoadEvent) -> String {
    let mut out = String::with_capacity(320);
    let _ = write!(out, "{{\"type\":\"area_load\",\"ts_ms\":{unix_ms},\"module\":");
    push_json_str(&mut out, &e.module);
    out.push_str(",\"reason\":");
    push_json_str(&mut out, &e.reason);
    let _ = write!(
        out,
        ",\"load_ms\":{:.2},\"stages_ms\":{{\"load_module\":{:.2},\"pbr_mount\":{:.2},\"gpu_load\":{:.2},\"autosave\":{:.2}}},\"insts\":{},\"items\":{},\"lights\":{},\"emitters\":{},\"pbr_templates\":{},\"pbr_vram_mb\":{:.1},\"gpu\":",
        sanitize_f32(e.load_ms),
        sanitize_f32(e.load_module_ms),
        sanitize_f32(e.pbr_mount_ms),
        sanitize_f32(e.gpu_load_ms),
        sanitize_f32(e.autosave_ms),
        e.instances,
        e.items,
        e.lights,
        e.emitters,
        e.mounted_pbr_templates,
        sanitize_f32(e.pbr_vram_mb),
    );
    push_json_str(&mut out, &e.gpu_adapter);
    out.push('}');
    out
}

/// Serializes a `save` timing event to JSONL.
pub fn serialize_save_jsonl(unix_ms: u64, e: &SaveTimingEvent) -> String {
    let mut out = String::with_capacity(256);
    let _ = write!(out, "{{\"type\":\"save\",\"ts_ms\":{unix_ms},\"mode\":");
    push_json_str(&mut out, &e.mode);
    out.push_str(",\"module\":");
    push_json_str(&mut out, &e.module);
    let _ = write!(
        out,
        ",\"ok\":{},\"ms\":{{\"total\":{:.2},\"screenshot\":{:.2},\"env_open\":{:.2},\"load_base\":{:.2},\"sim_save\":{:.2},\"write_disk\":{:.2}}},\"sav_bytes\":{},\"modules\":{},\"files\":{}}}",
        e.ok,
        sanitize_f32(e.total_ms),
        sanitize_f32(e.screenshot_ms),
        sanitize_f32(e.env_open_ms),
        sanitize_f32(e.load_base_ms),
        sanitize_f32(e.sim_save_ms),
        sanitize_f32(e.write_disk_ms),
        e.sav_bytes,
        e.modules_count,
        e.files_count,
    );
    out
}

/// Serializes an `asset_integrity` audit report to JSONL.
pub fn serialize_asset_integrity_jsonl(unix_ms: u64, r: &AssetIntegrityReport) -> String {
    let mut out = String::with_capacity(256 + r.mismatches.len() * 128);
    let _ = write!(out, "{{\"type\":\"asset_integrity\",\"ts_ms\":{unix_ms},\"module\":");
    push_json_str(&mut out, &r.module);
    out.push_str(",\"reason\":");
    push_json_str(&mut out, &r.reason);
    let _ = write!(
        out,
        ",\"pbr_templates\":{},\"pbr_vram_mb\":{:.1},\"placeables\":{},\"pbr_matched\":{},\"mismatch_count\":{},\"mismatches\":[",
        r.mounted_pbr_templates,
        sanitize_f32(r.pbr_vram_mb),
        r.placeable_count,
        r.pbr_matched_placeables,
        r.mismatches.len(),
    );
    for (idx, m) in r.mismatches.iter().take(32).enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"inst\":{},\"id\":", m.instance_idx);
        match m.object_id {
            Some(id) => {
                let _ = write!(out, "{id}");
            }
            None => out.push_str("null"),
        }
        out.push_str(",\"model\":");
        push_json_str(&mut out, &m.model_name);
        out.push_str(",\"tpl\":");
        push_json_str(&mut out, &m.placed_template);
        out.push_str(",\"pbr_key\":");
        push_json_str(&mut out, &m.resolved_pbr_key);
        let _ = write!(
            out,
            ",\"pos\":[{:.2},{:.2},{:.2}]}}",
            sanitize_f32(m.position[0]),
            sanitize_f32(m.position[1]),
            sanitize_f32(m.position[2]),
        );
    }
    out.push_str("]}");
    out
}

fn open_rotated_writer(path: &Path) -> Option<BufWriter<File>> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).ok()?;
    }
    if let Ok(meta) = fs::metadata(path)
        && meta.len() >= MAX_LOG_BYTES
    {
        let prev = path.with_extension("prev.jsonl");
        let _ = fs::remove_file(&prev);
        let _ = fs::rename(path, &prev);
    }
    let file = OpenOptions::new().create(true).append(true).open(path).ok()?;
    Some(BufWriter::with_capacity(16 * 1024, file))
}

fn writer_loop(path: &Path, rx: mpsc::Receiver<TelemetryEvent>) {
    let mut writer: Option<BufWriter<File>> = None;
    for ev in rx {
        let line = match ev {
            TelemetryEvent::Hitch { unix_ms, threshold_ms, suppressed_in_window, sample } => {
                serialize_hitch_jsonl(unix_ms, threshold_ms, suppressed_in_window, &sample)
            }
            TelemetryEvent::Summary { unix_ms, kind, summary } => {
                serialize_summary_jsonl(unix_ms, kind, &summary)
            }
            TelemetryEvent::AreaLoad { unix_ms, event } => serialize_area_load_jsonl(unix_ms, &event),
            TelemetryEvent::Save { unix_ms, event } => serialize_save_jsonl(unix_ms, &event),
            TelemetryEvent::AssetIntegrity { unix_ms, report } => {
                serialize_asset_integrity_jsonl(unix_ms, &report)
            }
            TelemetryEvent::Shutdown => break,
        };
        if writer.is_none() {
            writer = open_rotated_writer(path);
        }
        if let Some(w) = writer.as_mut() {
            if writeln!(w, "{line}").is_ok() {
                let _ = w.flush();
            } else {
                writer = None;
            }
        }
    }
    if let Some(mut w) = writer {
        let _ = w.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_wraps_and_computes_exact_percentiles() {
        let mut ring = FrameRingBuffer::new();
        assert!(ring.is_empty());
        // Push 300 frames (wraps 256-slot ring; retains frames 45..=300, i.e. 1..=256 shifted).
        for i in 1..=300u32 {
            let mut s = FrameSample::default();
            s.module = FixedStr::from_str_trunc("203tel");
            s.total_ms = if i == 300 { 42.0 } else { (i % 10 + 1) as f32 };
            s.ui_sim_ms = 1.5;
            s.gpu_cpu_ms = 3.0;
            ring.push(s);
        }
        assert_eq!(ring.len(), RING_CAPACITY);
        let summary = ring.summarize(25.0);
        assert_eq!(summary.frames, RING_CAPACITY as u32);
        assert_eq!(summary.module.as_str(), "203tel");
        assert_eq!(summary.hitches, 1);
        assert!((summary.max_ms - 42.0).abs() < 1e-4);
        assert!((summary.min_ms - 1.0).abs() < 1e-4);
        assert!(summary.p95_ms >= summary.p50_ms && summary.p99_ms >= summary.p95_ms);
        assert!(summary.avg_fps > 100.0);
    }

    #[test]
    fn hitch_classification_identifies_pathfind_and_gpu_and_dynamic_events() {
        let mut s = FrameSample::default();
        s.total_ms = 132.0;
        s.ui_sim_ms = 128.0;
        s.sim_ms = 127.0;
        s.path_ms = 125.5;
        s.gpu_cpu_ms = 3.0;
        s.counters.path_calls = 1;
        s.slow_entity = FixedStr::from_str_trunc("0x1a:common");
        classify_frame(&mut s, false);
        assert_eq!(s.top_stage, StageKind::Pathfind);
        assert!(s.causes.has(HitchCauses::PATHFIND_SPIKE));
        assert!(s.causes.has(HitchCauses::SIM_SPIKE));
        assert!(!s.causes.has(HitchCauses::GPU_STALL));

        let mut g = FrameSample::default();
        g.total_ms = 38.0;
        g.gpu_cpu_ms = 11.2;
        g.pbr_prepare_ms = 4.2;
        g.pbr_skin_ms = 3.5;
        g.shadow_pass_ms = 3.1;
        g.present_ms = 18.0;
        g.counters.dynamic_pbr_mounts = 2;
        g.counters.pso_compiles = 1;
        g.counters.texture_uploads = 4;
        g.counters.creature_rebuilds = 1;
        classify_frame(&mut g, true);
        assert_eq!(g.top_stage, StageKind::Present);
        assert!(g.causes.has(HitchCauses::AREA_LOAD));
        assert!(g.causes.has(HitchCauses::DYNAMIC_PBR_MOUNT));
        assert!(g.causes.has(HitchCauses::PSO_COMPILE));
        assert!(g.causes.has(HitchCauses::TEXTURE_UPLOAD));
        assert!(g.causes.has(HitchCauses::CREATURE_REBUILD));
        assert!(g.causes.has(HitchCauses::PBR_PREP_SPIKE));
        assert!(g.causes.has(HitchCauses::SHADOW_SPIKE));
        assert!(g.causes.has(HitchCauses::SKINNING_SPIKE));
        assert!(g.causes.has(HitchCauses::GPU_CPU_SPIKE));
        assert!(g.causes.has(HitchCauses::GPU_STALL));
    }

    #[test]
    fn jsonl_serialization_is_zero_panic_on_special_chars_and_non_finite_floats() {
        let mut s = FrameSample::default();
        s.module = FixedStr::from_str_trunc("204tel\"\\\n\t");
        s.slow_entity = FixedStr::from_str_trunc("bad\"ent\r\x07");
        s.slow_script = FixedStr::from_str_trunc("k_204tel_\"test\"");
        s.total_ms = f32::NAN;
        s.gpu_cpu_ms = f32::INFINITY;
        s.present_ms = f32::NEG_INFINITY;
        s.elapsed_s = f64::NAN;
        classify_frame(&mut s, false);

        let line = serialize_hitch_jsonl(1_700_000_000_000, 25.0, 3, &s);
        assert!(!line.contains('\n'));
        assert!(!line.contains("NaN"));
        assert!(!line.contains("inf"));
        assert!(line.starts_with("{\"type\":\"hitch\","));
        assert!(line.ends_with('}'));
        assert!(line.contains("\\\""));
        assert!(line.contains("\\u0007"));
    }

    #[test]
    fn async_telemetry_writer_records_hitch_area_load_and_asset_integrity_to_disk() {
        let tmp = std::env::temp_dir().join(format!(
            "pr_perf_telemetry_test_{}_{}.jsonl",
            std::process::id(),
            unix_now_ms()
        ));
        let _ = fs::remove_file(&tmp);
        {
            let mut t = PerfTelemetry::with_config(tmp.clone(), true, false, 20.0, 60.0);
            t.record_area_load(AreaLoadEvent {
                module: "204tel".into(),
                reason: "travel".into(),
                load_ms: 412.5,
                load_module_ms: 120.0,
                pbr_mount_ms: 180.0,
                gpu_load_ms: 82.5,
                autosave_ms: 30.0,
                instances: 217,
                items: 1138,
                lights: 228,
                emitters: 57,
                mounted_pbr_templates: 23,
                pbr_vram_mb: 184.9,
                gpu_adapter: "TestGPU".into(),
            });
            t.record_save(SaveTimingEvent {
                mode: "autosave".into(),
                module: "204tel".into(),
                ok: true,
                screenshot_ms: 12.0,
                env_open_ms: 0.0,
                load_base_ms: 35.0,
                sim_save_ms: 28.0,
                write_disk_ms: 41.0,
                total_ms: 116.0,
                sav_bytes: 11_405_209,
                modules_count: 20,
                files_count: 5,
            });
            t.record_asset_integrity(AssetIntegrityReport {
                module: "204tel".into(),
                reason: "module_load".into(),
                mounted_pbr_templates: 23,
                pbr_vram_mb: 184.9,
                placeable_count: 166,
                pbr_matched_placeables: 97,
                mismatches: vec![PlaceableMismatch {
                    instance_idx: 42,
                    object_id: Some(0x123),
                    model_name: "plc_bench".into(),
                    placed_template: "plc_bench".into(),
                    resolved_pbr_key: "plc_bed1".into(),
                    position: [1.0, 2.0, 0.0],
                }],
            });
            // Drain the 2 area-load grace frames cleanly.
            for _ in 0..3 {
                let mut ok = FrameSample::default();
                ok.module = FixedStr::from_str_trunc("204tel");
                ok.total_ms = 6.0;
                t.record_frame(ok);
            }
            // Emit one hitch frame.
            let mut hitch = FrameSample::default();
            hitch.module = FixedStr::from_str_trunc("204tel");
            hitch.total_ms = 34.5;
            hitch.path_ms = 28.0;
            hitch.sim_ms = 29.0;
            hitch.ui_sim_ms = 30.0;
            hitch.counters.path_calls = 1;
            t.record_frame(hitch);
            let msg = t.trigger_manual_snapshot_and_toggle_echo();
            assert!(msg.contains("204tel"));
            t.flush_and_shutdown();
        }
        let body = fs::read_to_string(&tmp).expect("telemetry file written");
        let _ = fs::remove_file(&tmp);
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines.len(), 5, "expected area_load + save + asset_integrity + hitch + manual_snapshot; got:\n{body}");
        assert!(lines[0].contains("\"type\":\"area_load\"") && lines[0].contains("\"stages_ms\""));
        assert!(lines[1].contains("\"type\":\"save\"") && lines[1].contains("\"sav_bytes\":11405209"));
        assert!(lines[2].contains("\"type\":\"asset_integrity\"") && lines[2].contains("\"mismatch_count\":1"));
        assert!(lines[3].contains("\"type\":\"hitch\"") && lines[3].contains("\"pathfind_spike\""));
        assert!(lines[4].contains("\"type\":\"manual_snapshot\""));
    }

    #[test]
    fn placeable_pbr_integrity_catches_scrambled_keys_and_allows_exact_and_room_replacements() {
        assert!(placeable_pbr_key_is_consistent("plc_bench", "bench01", "plc_bench"));
        assert!(placeable_pbr_key_is_consistent("plc_invis", "plant_tel002", "plant_tel002"));
        assert!(placeable_pbr_key_is_consistent("pr_tel_atrium_tree_a", "pr_tel_atrium_tree_a", "pr_tel_atrium_tree_a"));
        assert!(placeable_pbr_key_is_consistent("plc_desk1", "plc_desk1", ""));
        assert!(!placeable_pbr_key_is_consistent("plc_bench", "bench01", "plc_bed1"));
        assert!(!placeable_pbr_key_is_consistent("plc_fntnmrbl", "fntnmrbl", "plc_armoire"));
    }

    #[test]
    fn session_event_logger_is_non_clobbering_grepable_and_audits_crit_rates() {
        let dir = std::env::temp_dir().join(format!(
            "pr_session_log_test_{}_{}",
            std::process::id(),
            unix_now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);

        // 1. Two back-to-back sessions in the exact same directory MUST produce distinct files
        //    and NEVER overwrite each other!
        let p1: PathBuf;
        let p2: PathBuf;
        {
            let mut s1 = SessionEventLogger::in_dir(&dir).expect("session 1");
            p1 = s1.path().to_path_buf();
            s1.record_equip_attempt(EquipAttemptEvent {
                actor: "exile".into(),
                slot: "armor".into(),
                item_resref: "".into(),
                action: "unequip".into(),
                allowed: false,
                refusal_reason: "spacesuit_locked_105per".into(),
                module: "105per".into(),
            });
            s1.record_dialogue_node(DialogueNodeEvent {
                dlg_resref: "101atton".into(),
                node_index: 14,
                speaker: "atton".into(),
                is_reply: false,
                script: "pr_e_wi_a1".into(),
                module: "101per".into(),
                line_preview: "Blame the protocol droid first.".into(),
            });
            s1.record_warning(PlaytestWarningEvent {
                subsystem: "combat".into(),
                code: "overheat".into(),
                message: "blaster hit 100% thermal lockout".into(),
                module: "101per".into(),
            });
            s1.flush_and_shutdown();

            let mut s2 = SessionEventLogger::in_dir(&dir).expect("session 2");
            p2 = s2.path().to_path_buf();
            for i in 0..20 {
                let d20 = i + 1;
                let hit = d20 >= 8;
                let is_crit = d20 == 20;
                s2.record_combat_strike(CombatStrikeEvent {
                    attacker: "exile".into(),
                    target: "mining_droid_mk2".into(),
                    weapon: "unarmed".into(),
                    style: "echani_boxing".into(),
                    d20_roll: d20,
                    attack_bonus: 5,
                    target_ac: 13,
                    threat_min_d20: 20,
                    hit,
                    is_crit,
                    is_heavy: false,
                    damage: if !hit { 0 } else if is_crit { 14 } else { 7 },
                    crit_mult: if is_crit { 2.0 } else { 1.0 },
                    attacker_level: 2,
                    module: "101per".into(),
                    modifiers: vec![
                        CombatModifierTag::new("STR", "Attribute", "+2 AB / +2 Dmg"),
                        CombatModifierTag::new("Echani Boxing", "Style", "+2 AB / +2 Dmg"),
                    ],
                });
            }
            s2.flush_and_shutdown();
        }

        assert_ne!(p1, p2, "Consecutive sessions must NEVER overwrite prior session logs!");
        assert!(p1.file_name().unwrap().to_string_lossy().starts_with("playtest_"));
        assert!(p2.file_name().unwrap().to_string_lossy().starts_with("playtest_"));

        let b1 = fs::read_to_string(&p1).expect("read session 1");
        let b2 = fs::read_to_string(&p2).expect("read session 2");
        assert!(b1.contains("\"type\":\"session_start\""));
        assert!(b1.contains("\"type\":\"equip_attempt\"") && b1.contains("spacesuit_locked_105per"));
        assert!(b1.contains("\"type\":\"dialogue_node\"") && b1.contains("101atton"));
        assert!(b1.contains("\"type\":\"warning\"") && b1.contains("overheat"));

        let audit = summarize_crit_audit_from_jsonl(&b2);
        assert_eq!(audit.total_strikes, 20);
        assert_eq!(audit.total_hits, 13);
        assert_eq!(audit.total_crits, 1);
        assert!((audit.crit_rate_all() - 0.05).abs() < 1e-4, "Starter unarmed crit rate must be 5%");
        assert!(b2.contains("\"modifiers\":[{\"label\":\"STR\""));

        // 2. Live PerfTelemetry integration: global helpers & AssetIntegrity mismatches route into session log!
        let perf_path = dir.join("perf.jsonl");
        let session_path: PathBuf;
        {
            let mut pt = PerfTelemetry::with_config_and_session_dir(
                perf_path.clone(),
                Some(dir.clone()),
                true,
                false,
                25.0,
                60.0,
            );
            session_path = pt.session_log_path().expect("session log active").to_path_buf();
            record_equip_attempt(EquipAttemptEvent {
                actor: "exile".into(),
                slot: "right_hand".into(),
                item_resref: "w_blaste_01".into(),
                action: "equip".into(),
                allowed: true,
                refusal_reason: String::new(),
                module: "101per".into(),
            });
            pt.record_asset_integrity(AssetIntegrityReport {
                module: "101per".into(),
                reason: "load".into(),
                mounted_pbr_templates: 1,
                pbr_vram_mb: 10.0,
                placeable_count: 2,
                pbr_matched_placeables: 1,
                mismatches: vec![PlaceableMismatch {
                    instance_idx: 0,
                    object_id: None,
                    model_name: "a".into(),
                    placed_template: "a".into(),
                    resolved_pbr_key: "b".into(),
                    position: [0.0; 3],
                }],
            });
            pt.flush_and_shutdown();
        }
        let b3 = fs::read_to_string(&session_path).expect("read perf-backed session log");
        assert!(b3.contains("\"type\":\"equip_attempt\"") && b3.contains("w_blaste_01"));
        assert!(b3.contains("\"type\":\"warning\"") && b3.contains("pbr_mismatch"));

        // 3. UTC compact timestamp format sanity (2027-01-01 00:00:00 UTC = 1798761600).
        assert_eq!(format_utc_timestamp_compact(1_798_761_600), "20270101_000000");

        // 4. Adversarial serialization: quotes/newlines/NaN never panic or break single-line JSONL.
        let weird = serialize_playtest_event_jsonl(
            42,
            &PlaytestEvent::CombatStrike(CombatStrikeEvent {
                attacker: "exile\"\\bad\n".into(),
                crit_mult: f32::NAN,
                ..Default::default()
            }),
        );
        assert!(!weird.contains('\n') && !weird.contains("NaN") && weird.contains("\\\""));

        let _ = fs::remove_dir_all(&dir);
    }
}
