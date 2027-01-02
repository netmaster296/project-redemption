//! Clip metadata catalog (`ClipMeta`, `ClipMetadataCatalog`), Jade Empire split active/recovery
//! (`*` + `*tran`) chaining, priority preemption bitmasks (`animpriority.2da`), root-motion
//! curve extraction, and sidecar moveset TOML overrides.

use std::collections::HashMap;

use glam::Vec3;
use toml_edit::{Document, Item, TableLike};
use tsl_formats::mdl::{Animation, Controller, Model};

use crate::event::{
    AnimEventToken, CancelKind, CancelWindow, DEFAULT_BUFFER_CROSSFADE_S, DEFAULT_RECOVERY_CROSSFADE_S, HitWindow,
    TimedEvent,
};
use crate::pose::sample_vec3;
use crate::{AnimError, Result};

/// Animation priority and preemption bitmask derived from Jade Empire's `animpriority.2da`.
///
/// Lower `priority` wins preemption. A candidate animation cannot preempt an active animation
/// if `(candidate.blocked_by & active_type_mask) != 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimPriority {
    pub priority: u16,
    pub overridden_by: u16,
    pub type_id: u32,
    pub blocked_by: u32,
}

impl AnimPriority {
    pub const TYPE_COMBAT_PAUSE: u32 = 0x0000_0400;
    pub const TYPE_COMBAT_ACTION: u32 = 0x0000_0800;
    pub const TYPE_DAMAGE: u32 = 0x0000_1000;
    pub const TYPE_DIE: u32 = 0x0000_2000;
    pub const TYPE_VICTORY_AND_EVADE: u32 = 0x0000_4000;
    pub const TYPE_KNOCKBACK: u32 = 0x0000_8000;
    pub const TYPE_COMBAT_MOVE: u32 = 0x0001_0000;

    pub const DIE: Self = Self { priority: 0, overridden_by: 1000, type_id: Self::TYPE_DIE, blocked_by: 0 };
    pub const KNOCKBACK: Self = Self {
        priority: 10,
        overridden_by: 1000,
        type_id: Self::TYPE_KNOCKBACK,
        blocked_by: Self::TYPE_DIE | Self::TYPE_VICTORY_AND_EVADE,
    };
    pub const DAMAGE: Self = Self {
        priority: 20,
        overridden_by: 1000,
        type_id: Self::TYPE_DAMAGE,
        blocked_by: Self::TYPE_DIE,
    };
    pub const COMBAT_ACTION: Self = Self {
        priority: 30,
        overridden_by: 1000,
        type_id: Self::TYPE_COMBAT_ACTION,
        blocked_by: Self::TYPE_DIE,
    };
    pub const VICTORY_AND_EVADE: Self = Self {
        priority: 30,
        overridden_by: 30,
        type_id: Self::TYPE_VICTORY_AND_EVADE,
        blocked_by: Self::TYPE_DIE | Self::TYPE_VICTORY_AND_EVADE,
    };
    pub const COMBAT_MOVE: Self = Self {
        priority: 40,
        overridden_by: 1000,
        type_id: Self::TYPE_COMBAT_MOVE,
        blocked_by: Self::TYPE_DIE | Self::TYPE_VICTORY_AND_EVADE,
    };
    pub const COMBAT_PAUSE: Self = Self {
        priority: 50,
        overridden_by: 1000,
        type_id: Self::TYPE_COMBAT_PAUSE,
        blocked_by: Self::TYPE_DIE | Self::TYPE_VICTORY_AND_EVADE,
    };

    /// Whether `self` can preempt an active animation carrying `active_priority` and `active_type_mask`.
    ///
    /// Matches Jade Empire's `animpriority.2da`:
    /// - Blocked if `self.blocked_by & active_type_mask != 0` (e.g. `KNOCKBACK` is blocked by
    /// active `VICTORY_AND_EVADE`, granting evade anti-knockback dominance).
    /// - Otherwise succeeds if `self.priority < active_priority.priority` OR equal priority when
    /// `self.priority <= self.overridden_by` (e.g. `VICTORY_AND_EVADE` at prio 30 cancels
    /// `COMBAT_ACTION` at prio 30).
    pub fn can_preempt(&self, active_priority: &AnimPriority, active_type_mask: u32) -> bool {
        if (self.blocked_by & active_type_mask) != 0 {
            return false;
        }
        self.priority < active_priority.priority
            || (self.priority == active_priority.priority && self.priority <= self.overridden_by)
    }
}

impl Default for AnimPriority {
    fn default() -> Self {
        Self::COMBAT_ACTION
    }
}

/// Whether `name` is a custom combat stagger / knockback hit-reaction clip
/// (`rk_echo_stagger` or `*_stagger`).
pub fn is_stagger_clip(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "rk_echo_stagger" || lower.ends_with("_stagger") || lower.starts_with("rk_stagger")
}

/// Teras Kasi unarmed strike clip names (`<= 16` lowercase ASCII ResRefs), ordered
/// from fastest/lightest to heaviest commitment so damage scales monotonically with duration.
pub const TERAS_KASI_SHIN_STRIKE_CLIP: &str = "rk_tk_shinkick";
pub const TERAS_KASI_LOW_KNEE_CLIP: &str = "rk_tk_lowknee";
pub const TERAS_KASI_LEG_KICK_CLIP: &str = "rk_tk_legkick";
pub const TERAS_KASI_HIGH_KNEE_CLIP: &str = "rk_tk_highknee";
pub const TERAS_KASI_HIGH_KICK_CLIP: &str = "rk_tk_highkick";
pub const TERAS_KASI_JUMP_KNEE_CLIP: &str = "rk_tk_jumpknee";
pub const TERAS_KASI_SUPERMAN_CLIP: &str = "rk_tk_superman";

/// All 7 Teras Kasi unarmed moveset expansion clips in ascending damage/duration order.
pub const TERAS_KASI_CLIPS: [&str; 7] = [
    TERAS_KASI_SHIN_STRIKE_CLIP,
    TERAS_KASI_LOW_KNEE_CLIP,
    TERAS_KASI_LEG_KICK_CLIP,
    TERAS_KASI_HIGH_KNEE_CLIP,
    TERAS_KASI_HIGH_KICK_CLIP,
    TERAS_KASI_JUMP_KNEE_CLIP,
    TERAS_KASI_SUPERMAN_CLIP,
];

/// Whether `name` is one of the custom Teras Kasi unarmed moveset expansion clips (`rk_tk_*`).
pub fn is_teras_kasi_clip(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("rk_tk_")
}

/// Jade Empire split active (`*`) + recovery (`*tran`) chaining configuration for a clip.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitClipChain {
    /// Optional recovery tail clip (e.g. `"m1tran"` for `"m1"`, `"rk_jabtran"` for `"rk_jab"`).
    pub recovery_clip: Option<String>,
    /// Input buffer window (seconds) during which a buffered combo input skips `recovery_clip`.
    pub time_buffer_s: f32,
    /// Crossfade duration (seconds) when chaining a buffered follow-up (default `0.040 s` / 40 ms).
    pub buffer_crossfade_s: f32,
    /// Crossfade duration (seconds) when returning to stance idle after recovery (default `0.250 s`).
    pub recovery_crossfade_s: f32,
}

impl Default for SplitClipChain {
    fn default() -> Self {
        Self {
            recovery_clip: None,
            time_buffer_s: 0.208,
            buffer_crossfade_s: DEFAULT_BUFFER_CROSSFADE_S,
            recovery_crossfade_s: DEFAULT_RECOVERY_CROSSFADE_S,
        }
    }
}

/// Outcome of resolving what plays when an active clip reaches its handoff point.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipTransition {
    /// Buffered follow-up accepted: skip `*tran` and blend directly over `crossfade_s` (40 ms).
    BufferedCombo { next_clip: String, crossfade_s: f32 },
    /// No buffered follow-up: play the `*tran` recovery tail (cancelable into block/evade/style).
    PlayRecovery { recovery_clip: String, crossfade_s: f32 },
    /// Return directly to stance idle over `crossfade_s`.
    ReturnToStance { crossfade_s: f32 },
}

impl SplitClipChain {
    /// Resolves the next clip transition at the end of the active clip.
    pub fn resolve_next(&self, buffered_combo_clip: Option<&str>) -> ClipTransition {
        if let Some(next) = buffered_combo_clip {
            return ClipTransition::BufferedCombo {
                next_clip: next.to_string(),
                crossfade_s: self.buffer_crossfade_s,
            };
        }
        if let Some(tran) = &self.recovery_clip {
            return ClipTransition::PlayRecovery {
                recovery_clip: tran.clone(),
                crossfade_s: self.buffer_crossfade_s,
            };
        }
        ClipTransition::ReturnToStance { crossfade_s: self.recovery_crossfade_s }
    }
}

/// How a clip drives planar root translation during combat.
#[derive(Clone, Debug, PartialEq)]
pub enum RootMotionSpec {
    /// No planar root motion extracted.
    None,
    /// Extracted directly from the clip's `rootdummy` (`#2`) position controller.
    RootDummy(RootMotionCurve),
    /// Parametric forward lunge curve over normalized or second-based `[start_s, end_s]`.
    ParametricCurve { distance: f32, start_s: f32, end_s: f32 },
}

/// Sampled `rootdummy` (`#2`) translation track extracted from an MDL animation.
#[derive(Clone, Debug, PartialEq)]
pub struct RootMotionCurve {
    pub times: Vec<f32>,
    pub offsets: Vec<Vec3>,
    /// Net planar `(dx, dy)` displacement from start key to end key.
    pub net_delta_xy: [f32; 2],
    /// Total planar distance `hypot(dx, dy)` between first and last key.
    pub total_xy_distance: f32,
    /// Maximum planar travel along the curve from the initial position.
    pub max_xy_reach: f32,
    /// Peak vertical Z offset (`max_z - start_z`).
    pub peak_z: f32,
}

impl RootMotionCurve {
    /// Extracts a [`RootMotionCurve`] from the `rootdummy` node of `anim`, if present and keyed.
    pub fn extract(anim: &Animation) -> Option<Self> {
        let rootdummy = anim.nodes.iter().find(|n| n.name.eq_ignore_ascii_case("rootdummy"))?;
        let ctrl = rootdummy.controller(Controller::POSITION)?;
        let keys = ctrl.keys();
        if keys == 0 {
            return None;
        }
        let mut times = Vec::with_capacity(keys);
        let mut offsets = Vec::with_capacity(keys);
        for i in 0..keys {
            let t = ctrl.times[i];
            let p = sample_vec3(ctrl, t).unwrap_or(Vec3::ZERO);
            times.push(t);
            offsets.push(p);
        }
        let first = offsets[0];
        let last = *offsets.last().unwrap_or(&first);
        let dx = last.x - first.x;
        let dy = last.y - first.y;
        let total_xy_distance = (dx * dx + dy * dy).sqrt();
        let mut max_xy_reach = 0.0f32;
        let mut peak_z = 0.0f32;
        for &p in &offsets {
            let rx = p.x - first.x;
            let ry = p.y - first.y;
            let r = (rx * rx + ry * ry).sqrt();
            if r > max_xy_reach {
                max_xy_reach = r;
            }
            let dz = p.z - first.z;
            if dz > peak_z {
                peak_z = dz;
            }
        }
        Some(Self {
            times,
            offsets,
            net_delta_xy: [dx, dy],
            total_xy_distance,
            max_xy_reach,
            peak_z,
        })
    }

    /// Samples local `rootdummy` offset at time `t` (linear interpolation, clamped to ends).
    pub fn sample(&self, t: f32) -> Vec3 {
        if self.offsets.is_empty() {
            return Vec3::ZERO;
        }
        if self.offsets.len() == 1 || t <= self.times[0] {
            return self.offsets[0];
        }
        let last = self.offsets.len() - 1;
        if t >= self.times[last] {
            return self.offsets[last];
        }
        let i = self.times.partition_point(|&k| k <= t).saturating_sub(1).min(last - 1);
        let (t0, t1) = (self.times[i], self.times[i + 1]);
        let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        self.offsets[i].lerp(self.offsets[i + 1], f)
    }

    /// Incremental planar `(dx, dy)` step between `t_prev` and `t_now`, scaled by `animation_scale`.
    pub fn delta_xy(&self, t_prev: f32, t_now: f32, animation_scale: f32) -> [f32; 2] {
        let a = self.sample(t_prev);
        let b = self.sample(t_now);
        [(b.x - a.x) * animation_scale, (b.y - a.y) * animation_scale]
    }
}

/// Complete gameplay + animation metadata for one clip, shared between `tsl-sim` and `tsl-render`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipMeta {
    pub name: String,
    pub length_s: f32,
    pub transition_s: f32,
    /// Playback tempo multiplier (`1.0` = authored speed, not stretched to 1500 ms).
    pub tempo: f32,
    /// All parsed MDL events sorted by timestamp.
    pub events: Vec<TimedEvent>,
    /// All discrete `hit` / `hit:<n>` timestamps in seconds (preserves multi-hit flurries!).
    pub hit_times_s: Vec<f32>,
    /// Active hitbox sweep windows derived from `hit_on` / `hit_off` pairs.
    pub hit_windows: Vec<HitWindow>,
    /// Cancel windows derived from `cc:*` / `ce:*` events and/or sidecar moveset TOML.
    pub cancel_windows: Vec<CancelWindow>,
    /// Optional hitstop freeze override in milliseconds (`hs:<ms>` or sidecar TOML).
    pub hitstop_ms: Option<u32>,
    /// Parametric lunge hints `(event_time_s, distance, duration_s)` from `lg:<dist>:<dur>`.
    pub lunge_hints: Vec<(f32, f32, f32)>,
    /// Root-motion source (`rootdummy` curve or parametric curve).
    pub root_motion: RootMotionSpec,
    /// Jade Empire split active/recovery (`*` + `*tran`) chaining settings.
    pub split_chain: SplitClipChain,
    /// Animation preemption priority and bitmask.
    pub priority: AnimPriority,
}

impl ClipMeta {
    /// Extracts [`ClipMeta`] directly from a parsed MDL [`Animation`].
    pub fn from_animation(anim: &Animation) -> Self {
        let mut events: Vec<TimedEvent> = anim
            .events
            .iter()
            .map(|e| TimedEvent { time: e.time, raw: e.name.clone(), token: AnimEventToken::parse(&e.name) })
            .collect();
        events.sort_by(|a, b| a.time.total_cmp(&b.time));

        let mut hit_times_s = Vec::new();
        let mut open_hit_windows: HashMap<u16, f32> = HashMap::new();
        let mut hit_windows = Vec::new();
        let mut open_cancels: HashMap<CancelKind, f32> = HashMap::new();
        let mut cancel_windows = Vec::new();
        let mut hitstop_ms = None;
        let mut lunge_hints = Vec::new();

        for ev in &events {
            match &ev.token {
                AnimEventToken::Hit { .. } => hit_times_s.push(ev.time),
                AnimEventToken::HitOn { index } => {
                    open_hit_windows.insert(*index, ev.time);
                }
                AnimEventToken::HitOff { index } => {
                    if let Some(start_s) = open_hit_windows.remove(index) {
                        hit_windows.push(HitWindow { index: *index, start_s, end_s: ev.time.max(start_s) });
                    }
                }
                AnimEventToken::CancelOpen(kind) => {
                    open_cancels.insert(kind.clone(), ev.time);
                }
                AnimEventToken::CancelEnd(kind) => {
                    if let Some(start_s) = open_cancels.remove(kind) {
                        cancel_windows.push(CancelWindow { kind: kind.clone(), start_s, end_s: ev.time.max(start_s) });
                    }
                }
                AnimEventToken::Hitstop { ms } => {
                    hitstop_ms = Some(*ms);
                }
                AnimEventToken::Lunge { distance, duration_s } => {
                    lunge_hints.push((ev.time, *distance, *duration_s));
                }
                _ => {}
            }
        }
        // Any unclosed `hit_on` or `cc:*` extends cleanly to the end of the clip (matching
        // Jade Empire's active clips where `HitOn` stays active until `*` hands over to `*tran`).
        for (index, start_s) in open_hit_windows {
            hit_windows.push(HitWindow { index, start_s, end_s: anim.length.max(start_s) });
        }
        hit_windows.sort_by(|a, b| a.start_s.total_cmp(&b.start_s).then_with(|| a.index.cmp(&b.index)));
        for (kind, start_s) in open_cancels {
            cancel_windows.push(CancelWindow { kind, start_s, end_s: anim.length.max(start_s) });
        }
        cancel_windows.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));

        let root_motion = match RootMotionCurve::extract(anim) {
            Some(curve) if curve.max_xy_reach > 1e-4 => RootMotionSpec::RootDummy(curve),
            _ => match lunge_hints.first().copied() {
                Some((t0, distance, duration_s)) => {
                    RootMotionSpec::ParametricCurve { distance, start_s: t0, end_s: t0 + duration_s }
                }
                None => RootMotionSpec::None,
            },
        };

        let lower_name = anim.name.to_ascii_lowercase();
        let priority = if is_stagger_clip(&lower_name)
            || events.iter().any(|e| matches!(e.token, AnimEventToken::EchoStaggerOn))
        {
            AnimPriority::KNOCKBACK
        } else {
            AnimPriority::COMBAT_ACTION
        };

        ClipMeta {
            name: lower_name,
            length_s: anim.length,
            transition_s: anim.transition,
            tempo: 1.0,
            events,
            hit_times_s,
            hit_windows,
            cancel_windows,
            hitstop_ms,
            lunge_hints,
            root_motion,
            split_chain: SplitClipChain::default(),
            priority,
        }
    }

    /// Authored clip duration scaled by `tempo`.
    pub fn effective_duration_s(&self) -> f32 {
        self.length_s / self.tempo.max(1e-4)
    }

    /// Events firing as playback advances from `t_prev` to `t_now`.
    /// Includes frame-0 events (`event.time == 0.0`) when `t_prev == 0.0 && t_now >= 0.0`.
    pub fn events_in_step(&self, t_prev: f32, t_now: f32) -> impl Iterator<Item = &TimedEvent> {
        self.events.iter().filter(move |ev| {
            if t_prev <= 0.0 && ev.time <= 0.0 {
                t_now >= 0.0
            } else {
                ev.time > t_prev && ev.time <= t_now
            }
        })
    }

    /// Whether any `hit_on..hit_off` sweep window is active at clip time `t`.
    pub fn is_hitbox_active(&self, t: f32) -> bool {
        self.hit_windows.iter().any(|w| w.contains(t))
    }

    /// Whether a cancel of `kind` is open at clip time `t`.
    pub fn can_cancel(&self, kind: &CancelKind, t: f32) -> bool {
        self.cancel_windows.iter().any(|w| &w.kind == kind && w.contains(t))
    }
}

/// Sidecar form moveset declaration (`[form.<slug>]` in `movesets/*.toml`).
#[derive(Clone, Debug, PartialEq)]
pub struct FormMoveset {
    pub slug: String,
    pub spell_id: u16,
    pub stance_1h: Vec<String>,
    pub stance_2h: Vec<String>,
    pub stance_dw: Vec<String>,
    pub tempo_mult: f32,
    pub combo_light: Vec<String>,
    pub combo_heavy: Vec<String>,
    pub parry_counter: Option<String>,
}

/// Shared catalog of [`ClipMeta`] and [`FormMoveset`] entries used by both `tsl-sim` and `tsl-render`.
#[derive(Clone, Debug, Default)]
pub struct ClipMetadataCatalog {
    clips: HashMap<String, ClipMeta>,
    forms: HashMap<u16, FormMoveset>,
}

impl ClipMetadataCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a catalog from all animations inside `model` and automatically pairs
    /// split active/recovery clips (`<name>` + `<name>tran`).
    pub fn from_model(model: &Model) -> Self {
        let mut cat = Self::new();
        cat.ingest_model(model);
        cat
    }

    /// Ingests every animation from `model`, updating existing entries and auto-linking `*tran` pairs.
    pub fn ingest_model(&mut self, model: &Model) {
        for anim in &model.animations {
            let meta = ClipMeta::from_animation(anim);
            self.clips.insert(meta.name.clone(), meta);
        }
        self.link_split_recovery_clips();
    }

    /// Automatically wires `split_chain.recovery_clip = Some("<clip>tran")` whenever both
    /// `<clip>` and `<clip>tran` exist in the catalog (Jade Empire's `*` + `*tran` convention).
    pub fn link_split_recovery_clips(&mut self) {
        let names: Vec<String> = self.clips.keys().cloned().collect();
        for name in names {
            if name.ends_with("tran") {
                continue;
            }
            let tran = format!("{name}tran");
            if self.clips.contains_key(&tran)
                && let Some(meta) = self.clips.get_mut(&name)
                && meta.split_chain.recovery_clip.is_none()
            {
                meta.split_chain.recovery_clip = Some(tran);
            }
        }
    }

    /// Applies sidecar `movesets/*.toml` overrides (`[clip."<name>"]` and `[form.<slug>]`).
    pub fn apply_moveset_toml(&mut self, toml_str: &str) -> Result<()> {
        let doc = Document::parse(toml_str).map_err(|e| AnimError::Toml(e.to_string()))?;
        let root = doc.as_table();

        if let Some(clip_item) = root.get("clip") {
            let clip_table = clip_item
                .as_table_like()
                .ok_or_else(|| AnimError::Validation("moveset `[clip]` must be a table".into()))?;
            for (clip_name, spec_item) in clip_table.iter() {
                let spec = spec_item
                    .as_table_like()
                    .ok_or_else(|| AnimError::Validation(format!("clip {clip_name:?} entry must be a table")))?;
                let key = clip_name.to_ascii_lowercase();
                let entry = self.clips.entry(key.clone()).or_insert_with(|| ClipMeta {
                    name: key,
                    length_s: 0.0,
                    transition_s: 0.15,
                    tempo: 1.0,
                    events: Vec::new(),
                    hit_times_s: Vec::new(),
                    hit_windows: Vec::new(),
                    cancel_windows: Vec::new(),
                    hitstop_ms: None,
                    lunge_hints: Vec::new(),
                    root_motion: RootMotionSpec::None,
                    split_chain: SplitClipChain::default(),
                    priority: AnimPriority::COMBAT_ACTION,
                });
                apply_clip_override(entry, spec)?;
            }
        }

        if let Some(form_item) = root.get("form") {
            let form_table = form_item
                .as_table_like()
                .ok_or_else(|| AnimError::Validation("moveset `[form]` must be a table".into()))?;
            for (slug, spec_item) in form_table.iter() {
                let spec = spec_item
                    .as_table_like()
                    .ok_or_else(|| AnimError::Validation(format!("form {slug:?} entry must be a table")))?;
                let form = parse_form_moveset(slug, spec)?;
                self.forms.insert(form.spell_id, form);
            }
        }

        self.link_split_recovery_clips();
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&ClipMeta> {
        self.clips.get(&name.to_ascii_lowercase())
    }

    pub fn form_moveset(&self, form_id: u16) -> Option<&FormMoveset> {
        self.forms.get(&form_id)
    }

    pub fn len(&self) -> usize {
        self.clips.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    pub fn clip_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.clips.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }
}

fn opt_f32(table: &dyn TableLike, key: &str) -> Option<f32> {
    table.get(key).and_then(|i| i.as_float().or_else(|| i.as_integer().map(|v| v as f64))).map(|v| v as f32)
}

fn parse_window_pair(arr: &toml_edit::Array, key: &str, clip_len: f32) -> Result<(f32, f32)> {
    if arr.len() != 2 {
        return Err(AnimError::Validation(format!("{key}: expected 2-element array, got {}", arr.len())));
    }
    let a = arr
        .get(0)
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .ok_or_else(|| AnimError::Validation(format!("{key}[0]: expected number")))? as f32;
    let b = arr
        .get(1)
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .ok_or_else(|| AnimError::Validation(format!("{key}[1]: expected number")))? as f32;
    // Interpret values in [0, 1] on a known-length clip as normalized fractions if clip_len > 0
    // and both endpoints <= 1.0, or direct seconds otherwise.
    let (start_s, end_s) = if clip_len > 0.0 && a >= 0.0 && b <= 1.0 && b >= a {
        (a * clip_len, b * clip_len)
    } else {
        (a, b)
    };
    Ok((start_s, end_s.max(start_s)))
}

fn opt_window(table: &dyn TableLike, key: &str, clip_len: f32) -> Result<Option<(f32, f32)>> {
    let Some(item) = table.get(key) else { return Ok(None) };
    let arr = item
        .as_array()
        .ok_or_else(|| AnimError::Validation(format!("{key}: expected 2-element array [start, end]")))?;
    Ok(Some(parse_window_pair(arr, key, clip_len)?))
}

fn opt_windows(table: &dyn TableLike, key: &str, clip_len: f32) -> Result<Option<Vec<(f32, f32)>>> {
    let Some(item) = table.get(key) else { return Ok(None) };
    let outer = item
        .as_array()
        .ok_or_else(|| AnimError::Validation(format!("{key}: expected array of [start, end] pairs")))?;
    let mut out = Vec::with_capacity(outer.len());
    for (idx, elem) in outer.iter().enumerate() {
        let pair = elem.as_array().ok_or_else(|| {
            AnimError::Validation(format!("{key}[{idx}]: expected 2-element array [start, end]"))
        })?;
        out.push(parse_window_pair(pair, &format!("{key}[{idx}]"), clip_len)?);
    }
    Ok(Some(out))
}

fn event_tie_rank(tok: &AnimEventToken) -> u8 {
    match tok {
        AnimEventToken::HitOn { .. } => 0,
        AnimEventToken::Hit { .. } => 1,
        AnimEventToken::HitOff { .. } => 2,
        _ => 1,
    }
}

fn apply_clip_override(entry: &mut ClipMeta, spec: &dyn TableLike) -> Result<()> {
    if let Some(tempo) = opt_f32(spec, "tempo")
        && tempo > 0.0
    {
        entry.tempo = tempo;
    }
    if let Some(ms) = spec.get("hitstop_ms").and_then(Item::as_integer)
        && ms > 0
    {
        entry.hitstop_ms = Some(ms as u32);
    }
    if let Some(xfade) = opt_f32(spec, "buffer_crossfade_s")
        && xfade >= 0.0
    {
        entry.split_chain.buffer_crossfade_s = xfade;
    }
    if let Some(rxfade) = opt_f32(spec, "recovery_crossfade_s")
        && rxfade >= 0.0
    {
        entry.split_chain.recovery_crossfade_s = rxfade;
    }
    if let Some(tbuf) = opt_f32(spec, "time_buffer_s")
        && tbuf >= 0.0
    {
        entry.split_chain.time_buffer_s = tbuf;
    }
    if let Some(tran) = spec.get("recovery_clip").and_then(Item::as_str) {
        entry.split_chain.recovery_clip = Some(tran.to_ascii_lowercase());
    }
    if let Some(prio_item) = spec.get("priority") {
        let prio_tbl = prio_item
            .as_table_like()
            .ok_or_else(|| AnimError::Validation(format!("clip {}: `priority` must be a table", entry.name)))?;
        let parse_u16 = |k: &str, default: u16| -> Result<u16> {
            match prio_tbl.get(k) {
                Some(item) => {
                    let v = item
                        .as_integer()
                        .ok_or_else(|| AnimError::Validation(format!("clip {}: priority.{k} must be integer", entry.name)))?;
                    u16::try_from(v)
                        .map_err(|_| AnimError::Validation(format!("clip {}: priority.{k} out of u16 range ({v})", entry.name)))
                }
                None => Ok(default),
            }
        };
        let parse_u32 = |k: &str, default: u32| -> Result<u32> {
            match prio_tbl.get(k) {
                Some(item) => {
                    let v = item
                        .as_integer()
                        .ok_or_else(|| AnimError::Validation(format!("clip {}: priority.{k} must be integer", entry.name)))?;
                    u32::try_from(v)
                        .map_err(|_| AnimError::Validation(format!("clip {}: priority.{k} out of u32 range ({v})", entry.name)))
                }
                None => Ok(default),
            }
        };
        entry.priority = AnimPriority {
            priority: parse_u16("priority", entry.priority.priority)?,
            overridden_by: parse_u16("overridden_by", entry.priority.overridden_by)?,
            type_id: parse_u32("type_id", entry.priority.type_id)?,
            blocked_by: parse_u32("blocked_by", entry.priority.blocked_by)?,
        };
    }
    for (key, kind) in [
        ("cancel_combo", CancelKind::Combo),
        ("cancel_dodge", CancelKind::Dodge),
        ("cancel_parry", CancelKind::Parry),
        ("cancel_move", CancelKind::Move),
        ("cancel_guard", CancelKind::Guard),
    ] {
        if let Some((start_s, end_s)) = opt_window(spec, key, entry.length_s)? {
            entry.cancel_windows.retain(|w| w.kind != kind);
            entry.cancel_windows.push(CancelWindow { kind, start_s, end_s });
        }
    }
    let parsed_hit_windows = if let Some(list) = opt_windows(spec, "hit_windows", entry.length_s)? {
        Some(list)
    } else {
        opt_window(spec, "hit_window", entry.length_s)?.map(|pair| vec![pair])
    };
    if let Some(windows) = parsed_hit_windows {
        entry.hit_windows.clear();
        entry.events.retain(|e| {
            !matches!(e.token, AnimEventToken::HitOn { .. } | AnimEventToken::HitOff { .. })
        });
        for (idx, (start_s, end_s)) in windows.into_iter().enumerate() {
            let index = (idx + 1) as u16;
            entry.hit_windows.push(HitWindow { index, start_s, end_s });
            let on_raw = if index == 1 { "hit_on".to_string() } else { format!("hit_on:{index}") };
            let off_raw = if index == 1 { "hit_off".to_string() } else { format!("hit_off:{index}") };
            entry.events.push(TimedEvent {
                time: start_s,
                raw: on_raw,
                token: AnimEventToken::HitOn { index },
            });
            entry.events.push(TimedEvent {
                time: end_s,
                raw: off_raw,
                token: AnimEventToken::HitOff { index },
            });
        }
        entry
            .hit_windows
            .sort_by(|a, b| a.start_s.total_cmp(&b.start_s).then_with(|| a.index.cmp(&b.index)));
        entry
            .events
            .sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| event_tie_rank(&a.token).cmp(&event_tie_rank(&b.token))));
    }
    if let Some(rm_item) = spec.get("root_motion")
        && let Some(rm) = rm_item.as_table_like()
    {
        let mode = rm.get("mode").and_then(Item::as_str).unwrap_or("none");
        if mode.eq_ignore_ascii_case("curve") {
            let distance = opt_f32(rm, "distance").unwrap_or(0.0);
            let (start_s, end_s) = opt_window(rm, "window", entry.length_s)?.unwrap_or((0.0, entry.length_s));
            entry.root_motion = RootMotionSpec::ParametricCurve { distance, start_s, end_s };
        } else if mode.eq_ignore_ascii_case("none") {
            entry.root_motion = RootMotionSpec::None;
        }
    }
    Ok(())
}

fn string_list(table: &dyn TableLike, key: &str) -> Result<Vec<String>> {
    let Some(item) = table.get(key) else { return Ok(Vec::new()) };
    let arr = item
        .as_array()
        .ok_or_else(|| AnimError::Validation(format!("{key}: expected string array")))?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr.iter() {
        let s = v.as_str().ok_or_else(|| AnimError::Validation(format!("{key}: array elements must be strings")))?;
        out.push(s.to_ascii_lowercase());
    }
    Ok(out)
}

fn parse_form_moveset(slug: &str, spec: &dyn TableLike) -> Result<FormMoveset> {
    let spell_i64 = spec
        .get("spell_id")
        .and_then(Item::as_integer)
        .ok_or_else(|| AnimError::Validation(format!("form.{slug}: missing integer `spell_id`")))?;
    let spell_id = u16::try_from(spell_i64)
        .map_err(|_| AnimError::Validation(format!("form.{slug}: invalid spell_id {spell_i64}")))?;
    Ok(FormMoveset {
        slug: slug.to_ascii_lowercase(),
        spell_id,
        stance_1h: string_list(spec, "stance_1h")?,
        stance_2h: string_list(spec, "stance_2h")?,
        stance_dw: string_list(spec, "stance_dw")?,
        tempo_mult: opt_f32(spec, "tempo_mult").unwrap_or(1.0),
        combo_light: string_list(spec, "combo_light")?,
        combo_heavy: string_list(spec, "combo_heavy")?,
        parry_counter: spec.get("parry_counter").and_then(Item::as_str).map(str::to_ascii_lowercase),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Event, Game, NODE_HEADER, Node, Part};

    fn make_anim(name: &str, length: f32, events: &[(&str, f32)], rootdummy_y: Option<(f32, f32)>) -> Animation {
        let mut nodes = Vec::new();
        if let Some((y0, y1)) = rootdummy_y {
            nodes.push(Node {
                flags: NODE_HEADER,
                supernode: 2,
                name_index: 2,
                name: "rootdummy".into(),
                parent: Some(1),
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: vec![Controller {
                    kind: Controller::POSITION,
                    target: 0x10,
                    columns: 3,
                    times: vec![0.0, length],
                    values: vec![0.0, y0, 0.0, 0.0, y1, 0.15],
                    packed_words: Vec::new(),
                }],
                part: Part::None,
            });
        }
        Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: name.into(),
            length,
            transition: 0.15,
            root: "s_redeemed_combat".into(),
            node_count: 1,
            events: events.iter().map(|&(n, t)| Event { time: t, name: n.into() }).collect(),
            nodes,
        }
    }

    #[test]
    fn jade_empire_priority_preemption_rules() {
        // Evade (prio 30, overridden_by 30) cancels Combat Action (prio 30).
        assert!(AnimPriority::VICTORY_AND_EVADE.can_preempt(&AnimPriority::COMBAT_ACTION, AnimPriority::TYPE_COMBAT_ACTION));
        // Knockback (prio 10) is structurally blocked by active Evade (blocked_by includes 0x4000)!
        assert!(!AnimPriority::KNOCKBACK.can_preempt(&AnimPriority::VICTORY_AND_EVADE, AnimPriority::TYPE_VICTORY_AND_EVADE));
        // Damage (prio 20) interrupts Combat Action (prio 30), but Die (prio 0) blocks Damage.
        assert!(AnimPriority::DAMAGE.can_preempt(&AnimPriority::COMBAT_ACTION, AnimPriority::TYPE_COMBAT_ACTION));
        assert!(!AnimPriority::DAMAGE.can_preempt(&AnimPriority::DIE, AnimPriority::TYPE_DIE));
        // Die (prio 0, blocked_by 0) preempts everything including Evade.
        assert!(AnimPriority::DIE.can_preempt(&AnimPriority::VICTORY_AND_EVADE, AnimPriority::TYPE_VICTORY_AND_EVADE));
    }

    #[test]
    fn split_active_and_tran_recovery_with_40ms_buffer_crossfade() {
        let model = Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_redeemed_combat".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: Some("s_female02".into()),
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_redeemed_combat".into()],
            nodes: Vec::new(),
            animations: vec![
                make_anim(
                    "m1",
                    0.458,
                    &[
                        ("hit_on", 0.167),
                        ("hit_off", 0.333),
                        ("cc:combo", 0.300),
                        ("hs:45", 0.167),
                    ],
                    Some((0.0, 0.33)),
                ),
                make_anim("m1tran", 0.542, &[], None),
                make_anim("m1b", 0.250, &[("hit_on", 0.0), ("hit:1", 0.125), ("hit:2", 0.220)], Some((0.0, 0.40))),
            ],
        };

        let cat = ClipMetadataCatalog::from_model(&model);
        let m1 = cat.get("m1").unwrap();
        assert_eq!(m1.split_chain.recovery_clip.as_deref(), Some("m1tran"));
        assert!((m1.split_chain.buffer_crossfade_s - 0.040).abs() < 1e-6);
        assert_eq!(m1.hitstop_ms, Some(45));
        assert!(m1.is_hitbox_active(0.200));
        assert!(!m1.is_hitbox_active(0.400));
        assert!(m1.can_cancel(&CancelKind::Combo, 0.350));

        // Buffered follow-up skips m1tran and crossfades in 40 ms!
        assert_eq!(
            m1.split_chain.resolve_next(Some("m1b")),
            ClipTransition::BufferedCombo { next_clip: "m1b".into(), crossfade_s: 0.040 }
        );
        // Unbuffered plays m1tran recovery.
        assert_eq!(
            m1.split_chain.resolve_next(None),
            ClipTransition::PlayRecovery { recovery_clip: "m1tran".into(), crossfade_s: 0.040 }
        );

        // Root-motion curve extracted from rootdummy.
        let RootMotionSpec::RootDummy(curve) = &m1.root_motion else {
            panic!("expected rootdummy curve");
        };
        assert!((curve.total_xy_distance - 0.33).abs() < 1e-4);
        assert!((curve.peak_z - 0.15).abs() < 1e-4);
        let step = curve.delta_xy(0.0, 0.229, 1.06);
        assert!((step[1] - 0.165 * 1.06).abs() < 1e-3);

        // Multi-hit + frame-0 event firing on m1b.
        let m1b = cat.get("m1b").unwrap();
        assert_eq!(m1b.hit_times_s.len(), 2);
        let frame0: Vec<_> = m1b.events_in_step(0.0, 0.016).collect();
        assert_eq!(frame0.len(), 1);
        assert_eq!(frame0[0].token, AnimEventToken::HitOn { index: 1 });
    }

    #[test]
    fn merges_sidecar_moveset_toml_overrides() {
        let mut cat = ClipMetadataCatalog::new();
        let toml = r#"
[clip."f2a2a"]
tempo = 1.15
cancel_combo = [0.62, 0.95]
cancel_dodge = [0.55, 1.00]
hitstop_ms = 45
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.120
root_motion = { mode = "curve", distance = 0.85, window = [0.05, 0.35] }
priority = { priority = 30, overridden_by = 30, type_id = 0x4000, blocked_by = 0x6000 }

[form.makashi]
spell_id = 0x103
stance_1h = ["g2r2", "g2r1"]
stance_2h = ["g3r2", "g2r2", "g3r1"]
stance_dw = ["g4r2", "g2r2", "g4r1"]
tempo_mult = 1.08
combo_light = ["rk_mak_1h_l1", "rk_mak_1h_l2", "rk_mak_1h_l3"]
combo_heavy = ["rk_mak_1h_h1"]
parry_counter = "rk_mak_1h_riposte"
"#;
        cat.apply_moveset_toml(toml).unwrap();
        let clip = cat.get("f2a2a").unwrap();
        assert!((clip.tempo - 1.15).abs() < 1e-5);
        assert_eq!(clip.hitstop_ms, Some(45));
        assert!((clip.split_chain.recovery_crossfade_s - 0.120).abs() < 1e-5);
        assert_eq!(clip.priority, AnimPriority::VICTORY_AND_EVADE);
        assert!(clip.can_cancel(&CancelKind::Combo, 0.70));
        assert!(clip.can_cancel(&CancelKind::Dodge, 0.60));
        assert!(matches!(clip.root_motion, RootMotionSpec::ParametricCurve { distance, .. } if (distance - 0.85).abs() < 1e-5));

        let makashi = cat.form_moveset(0x103).unwrap();
        assert_eq!(makashi.slug, "makashi");
        assert_eq!(makashi.stance_2h, ["g3r2", "g2r2", "g3r1"]);
        assert_eq!(makashi.parry_counter.as_deref(), Some("rk_mak_1h_riposte"));
    }

    #[test]
    fn hit_window_and_hit_windows_overrides_synthesize_events_for_cursor() {
        use crate::HitCursor;

        let model = Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "s_female02".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[0.0; 3]; 2],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: Some(0),
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["s_female02".into()],
            nodes: Vec::new(),
            animations: vec![
                make_anim("g2a1", 1.467, &[("Hit", 0.50)], None),
                make_anim("f2a2a", 1.467, &[("Hit", 0.20), ("Hit", 0.53), ("Hit", 0.80)], None),
            ],
        };
        let mut cat = ClipMetadataCatalog::from_model(&model);
        let toml = r#"
[clip."g2a1"]
tempo = 1.38
hit_window = [0.24, 0.42]
cancel_combo = [0.46, 1.00]

[clip."f2a2a"]
tempo = 1.42
hit_windows = [[0.08, 0.20], [0.29, 0.42], [0.48, 0.60]]
cancel_combo = [0.64, 1.00]
"#;
        cat.apply_moveset_toml(toml).unwrap();

        let g2a1 = cat.get("g2a1").unwrap();
        assert_eq!(g2a1.hit_windows.len(), 1);
        assert!(g2a1.is_hitbox_active(0.50));
        assert!(!g2a1.is_hitbox_active(0.10));
        assert!(!g2a1.is_hitbox_active(0.90));

        let mut cur = HitCursor::for_clip(g2a1, false);
        cur.advance_clip(g2a1, 0.40);
        assert_eq!(cur.active_hit_windows(), &[1]);
        cur.advance_clip(g2a1, 0.30);
        assert!(cur.active_hit_windows().is_empty());

        let f2a2a = cat.get("f2a2a").unwrap();
        assert_eq!(f2a2a.hit_windows.len(), 3);
        let mut cur_flurry = HitCursor::for_clip(f2a2a, false);
        cur_flurry.advance_clip(f2a2a, 0.20);
        assert_eq!(cur_flurry.active_hit_windows(), &[1]);
        cur_flurry.advance_clip(f2a2a, 0.33); // 0.53s -> inside 2nd hit window [0.425..0.616]
        assert_eq!(cur_flurry.active_hit_windows(), &[2]);
        cur_flurry.advance_clip(f2a2a, 0.27); // 0.80s -> inside 3rd hit window [0.704..0.880]
        assert_eq!(cur_flurry.active_hit_windows(), &[3]);
        cur_flurry.advance_clip(f2a2a, 0.20); // 1.00s -> closed!
        assert!(cur_flurry.active_hit_windows().is_empty());
    }

    #[test]
    fn echo_stagger_clip_gets_knockback_priority_and_evade_cancel_window() {
        assert!(is_stagger_clip("rk_echo_stagger"));
        assert!(is_stagger_clip("RK_ECHO_STAGGER"));
        assert!(!is_stagger_clip("rk_dwm_l1"));

        let anim = make_anim(
            "rk_echo_stagger",
            0.767,
            &[("hit_off", 0.0), ("echo_stagger_on", 0.0), ("cc:evade", 0.567)],
            Some((0.0, -0.16)),
        );
        let meta = ClipMeta::from_animation(&anim);
        assert_eq!(meta.priority, AnimPriority::KNOCKBACK);
        assert!(meta.priority.can_preempt(&AnimPriority::COMBAT_ACTION, AnimPriority::TYPE_COMBAT_ACTION));
        assert!(!meta.priority.can_preempt(&AnimPriority::VICTORY_AND_EVADE, AnimPriority::TYPE_VICTORY_AND_EVADE));
        assert!(!meta.can_cancel(&CancelKind::Dodge, 0.40));
        assert!(meta.can_cancel(&CancelKind::Dodge, 0.60));
        assert!(meta.events.iter().any(|e| matches!(e.token, AnimEventToken::EchoStaggerOn)));
    }

    #[test]
    fn teras_kasi_clip_constants_are_valid_16_char_resrefs() {
        assert_eq!(TERAS_KASI_CLIPS.len(), 7);
        let mut seen = std::collections::HashSet::new();
        for clip in TERAS_KASI_CLIPS {
            assert!(clip.len() <= 16, "{clip} exceeds 16-byte ResRef limit");
            assert!(clip.is_ascii() && clip == clip.to_ascii_lowercase(), "{clip} not lowercase ASCII");
            assert!(is_teras_kasi_clip(clip), "{clip} must satisfy is_teras_kasi_clip");
            assert!(seen.insert(clip), "duplicate clip {clip}");
        }
        assert!(!is_teras_kasi_clip("rk_jab"));
    }
}
