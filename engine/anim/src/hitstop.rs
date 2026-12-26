//! Phase 4B — Coordinated Hitstop & Grounded Impact Feel (`HitstopCoordinator`).
//!
//! Delivers subtle, tactile KOTOR II impact weight without arcade screen-flashes or pop-up chrome:
//! - **Light hits**: `35–50 ms` (default `42 ms`)
//! - **Heavy / finisher hits**: `65–90 ms` (default `78 ms`, e.g. `rk_juyo_hvy`, `rk_roundhouse`, `rk_knee`)
//! - **Parries / blocks**: `45 ms`
//! - **Synchronized attacker + defender animation clock freeze**: both combatants pause for the
//!   exact same duration (including attached saber trails & dangly cloth) and unfreeze on the exact
//!   same sub-frame remainder — while the camera, VFX particle emitters, audio, and uninvolved
//!   actors continue ticking at full speed!
//! - **Defender-only damped micro-shake**: subtle render-only lateral tremor (`<= 2.4 cm`) that
//!   decays smoothly to zero as the freeze ends, with zero attacker jitter and zero simulation
//!   position drift.

use std::collections::HashMap;
use std::f32::consts::TAU;

use glam::Vec3;

use crate::CombatAnimMode;

/// Identifier for an actor participating in coordinated hitstop (maps cleanly to KOTOR II
/// object IDs or `Scene` instance indices).
pub type ActorId = u64;

/// Grounded light-hit hitstop bounds & default (milliseconds).
pub const LIGHT_HITSTOP_MIN_MS: u32 = 35;
pub const LIGHT_HITSTOP_DEFAULT_MS: u32 = 42;
pub const LIGHT_HITSTOP_MAX_MS: u32 = 50;

/// Grounded heavy/finisher hitstop bounds & default (milliseconds).
pub const HEAVY_HITSTOP_MIN_MS: u32 = 65;
pub const HEAVY_HITSTOP_DEFAULT_MS: u32 = 78;
pub const HEAVY_HITSTOP_MAX_MS: u32 = 140;
/// Minimum hitstop duration (milliseconds) for non-critical lethal killing blows,
/// keeping ordinary kills tactile while staying distinct from [`CRIT_EXECUTION_HITSTOP_MS`] (`145 ms`).
pub const LETHAL_HITSTOP_MIN_MS: u32 = 90;

/// Grounded parry / block clash hitstop duration (milliseconds).
pub const PARRY_HITSTOP_MS: u32 = 45;

/// Bonus hitstop snap (milliseconds) layered onto a strike's base duration on critical hits.
pub const CRIT_HITSTOP_BONUS_MS: u32 = 25;
/// Standalone critical-hit hitstop duration (milliseconds) when triggered directly via [`HitstopTier::Crit`].
pub const CRIT_HITSTOP_DEFAULT_MS: u32 = 85;
/// Dramatic lethal critical strike / execution finisher freeze duration (milliseconds).
pub const CRIT_EXECUTION_HITSTOP_MS: u32 = 145;
/// Crisp, ultra-snappy rapid multi-hit crunch duration (milliseconds) for flurry ticks.
pub const FLURRY_TICK_HITSTOP_MS: u32 = 26;

/// High-level combat hitstop tier extending [`HitstopKind`] with visceral crit, lethal
/// execution, and ultra-snappy flurry-tick profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitstopTier {
    /// Standard light strike (`42 ms`).
    Light,
    /// Heavy strike or finisher (`78 ms`).
    Heavy,
    /// Blade parry clash (`45 ms`).
    Parry,
    /// Guarded block impact (`45 ms`).
    Block,
    /// Critical strike (`+25 ms` bonus snap / `85 ms` standalone with sharper defender tremor).
    Crit,
    /// Dramatic lethal critical strike / execution finisher (`145 ms`).
    CritExecution,
    /// Ultra-snappy rapid multi-hit crunch (`26 ms`, e.g. Juyo flurry ticks).
    FlurryTick,
}

impl From<HitstopKind> for HitstopTier {
    #[inline]
    fn from(kind: HitstopKind) -> Self {
        match kind {
            HitstopKind::LightHit => Self::Light,
            HitstopKind::HeavyHit => Self::Heavy,
            HitstopKind::Parry => Self::Parry,
            HitstopKind::Block => Self::Block,
        }
    }
}

impl HitstopTier {
    /// Standalone freeze duration (milliseconds) for this tier.
    #[inline]
    pub fn default_ms(self) -> u32 {
        match self {
            Self::Light => LIGHT_HITSTOP_DEFAULT_MS,
            Self::Heavy => HEAVY_HITSTOP_DEFAULT_MS,
            Self::Parry | Self::Block => PARRY_HITSTOP_MS,
            Self::Crit => CRIT_HITSTOP_DEFAULT_MS,
            Self::CritExecution => CRIT_EXECUTION_HITSTOP_MS,
            Self::FlurryTick => FLURRY_TICK_HITSTOP_MS,
        }
    }

    /// Additive bonus freeze (milliseconds) when this tier augments a base strike duration.
    #[inline]
    pub fn bonus_ms(self) -> u32 {
        match self {
            Self::Crit => CRIT_HITSTOP_BONUS_MS,
            _ => 0,
        }
    }

    /// Render-only defender micro-shake amplitude (meters) for this impact tier.
    #[inline]
    pub fn defender_shake_amp_m(self) -> f32 {
        match self {
            Self::Light => 0.012,
            Self::Heavy => 0.022,
            Self::Parry | Self::Block => 0.010,
            Self::Crit => 0.028,
            Self::CritExecution => 0.036,
            Self::FlurryTick => 0.009,
        }
    }

    /// Defender tremor oscillation frequency (Hz) for this impact tier.
    #[inline]
    pub fn defender_shake_freq_hz(self) -> f32 {
        match self {
            Self::Light => 52.0,
            Self::Heavy => 58.0,
            Self::Parry | Self::Block => 64.0,
            Self::Crit => 72.0,
            Self::CritExecution => 68.0,
            Self::FlurryTick => 76.0,
        }
    }

    /// Maps this tier back to its closest coarse [`HitstopKind`].
    #[inline]
    pub fn as_kind(self) -> HitstopKind {
        match self {
            Self::Light | Self::FlurryTick => HitstopKind::LightHit,
            Self::Heavy | Self::Crit | Self::CritExecution => HitstopKind::HeavyHit,
            Self::Parry => HitstopKind::Parry,
            Self::Block => HitstopKind::Block,
        }
    }
}

/// Resolves the final `(HitstopTier, duration_ms)` from a base strike duration and crit/lethal flags:
/// - `is_crit && is_lethal` -> [`HitstopTier::CritExecution`] (`>= 145 ms`)
/// - `is_crit` -> [`HitstopTier::Crit`] (`base_ms + 25 ms`, or `85 ms` standalone when `base_ms == 0`)
/// - `is_lethal` -> [`HitstopTier::Heavy`] (`max(base_ms, 90 ms)`)
/// - normal -> [`HitstopTier::FlurryTick`] / [`HitstopTier::Light`] / [`HitstopTier::Heavy`] at `base_ms`.
#[inline]
pub fn resolve_crit_hitstop(base_ms: u32, is_crit: bool, is_lethal: bool) -> (HitstopTier, u32) {
    if is_crit && is_lethal {
        let ms = CRIT_EXECUTION_HITSTOP_MS.max(base_ms.saturating_add(CRIT_HITSTOP_BONUS_MS));
        (HitstopTier::CritExecution, ms)
    } else if is_crit {
        let ms = if base_ms == 0 {
            CRIT_HITSTOP_DEFAULT_MS
        } else {
            base_ms.saturating_add(CRIT_HITSTOP_BONUS_MS)
        };
        (HitstopTier::Crit, ms)
    } else if is_lethal {
        (HitstopTier::Heavy, base_ms.max(LETHAL_HITSTOP_MIN_MS))
    } else if base_ms == 0 {
        (HitstopTier::Light, 0)
    } else if base_ms <= FLURRY_TICK_HITSTOP_MS {
        (HitstopTier::FlurryTick, base_ms)
    } else if base_ms >= HEAVY_HITSTOP_MIN_MS {
        (HitstopTier::Heavy, base_ms)
    } else {
        (HitstopTier::Light, base_ms)
    }
}

/// Impact class driving grounded hitstop duration and subtle defender micro-shake amplitude.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitstopKind {
    LightHit,
    HeavyHit,
    Parry,
    Block,
}

impl HitstopKind {
    /// Grounded default freeze duration (milliseconds) for this impact class.
    pub fn default_ms(self) -> u32 {
        match self {
            Self::LightHit => LIGHT_HITSTOP_DEFAULT_MS,
            Self::HeavyHit => HEAVY_HITSTOP_DEFAULT_MS,
            Self::Parry | Self::Block => PARRY_HITSTOP_MS,
        }
    }

    /// Subtle render-only defender micro-shake amplitude (meters). Kept understated to preserve
    /// KOTOR II's grounded, melancholic tone (`<= 2.4 cm`).
    pub fn defender_shake_amp_m(self) -> f32 {
        match self {
            Self::LightHit => 0.012,
            Self::HeavyHit => 0.022,
            Self::Parry | Self::Block => 0.010,
        }
    }

    /// Subtle tremor oscillation frequency (Hz) on the struck defender.
    pub fn defender_shake_freq_hz(self) -> f32 {
        match self {
            Self::LightHit => 52.0,
            Self::HeavyHit => 58.0,
            Self::Parry | Self::Block => 64.0,
        }
    }

    /// Classifies a Redeemed combat clip and resolves a grounded duration (ms), honoring any
    /// authored `hs:<ms>` event within KOTOR II's grounded impact bounds.
    pub fn for_clip(clip_name: &str, authored_hs_ms: Option<u32>) -> (Self, u32) {
        let lower = clip_name.to_ascii_lowercase();
        let is_heavy = matches!(
            lower.as_str(),
            "rk_juyo_hvy" | "rk_roundhouse" | "rk_knee" | "rk_sor_hvy" | "rk_juyo_spin" | "rk_low_sweep"
        ) || lower.contains("hvy")
            || lower.contains("heavy")
            || lower.contains("finisher");

        if is_heavy {
            let ms = match authored_hs_ms {
                Some(raw) => raw.clamp(HEAVY_HITSTOP_MIN_MS, HEAVY_HITSTOP_MAX_MS),
                None => match lower.as_str() {
                    "rk_juyo_hvy" => 85,
                    "rk_roundhouse" => 80,
                    "rk_knee" => 72,
                    "rk_sor_hvy" => 78,
                    "rk_juyo_spin" => 70,
                    _ => HEAVY_HITSTOP_DEFAULT_MS,
                },
            };
            (Self::HeavyHit, ms)
        } else {
            let ms = match authored_hs_ms {
                Some(raw) => raw.clamp(LIGHT_HITSTOP_MIN_MS, LIGHT_HITSTOP_MAX_MS),
                None => LIGHT_HITSTOP_DEFAULT_MS,
            };
            (Self::LightHit, ms)
        }
    }
}

/// Per-actor impact freeze state stored inside [`HitstopCoordinator`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorHitstop {
    pub remaining_s: f32,
    pub total_duration_s: f32,
    /// Animation clock scale during freeze (`0.0` = crisp full freeze).
    pub time_scale: f32,
    /// Render-only micro-shake amplitude in meters (`0.0` for attacker, subtle for defender).
    pub shake_amp_m: f32,
    /// Micro-shake frequency in Hz (~52–64 Hz).
    pub shake_freq_hz: f32,
    /// Unit lateral axis for defender micro-shake (in world or local space).
    pub shake_axis: Vec3,
    /// Whether this actor is the struck defender (receives micro-shake).
    pub is_defender: bool,
}

impl ActorHitstop {
    /// Current render-only damped micro-shake offset (`Vec3::ZERO` for attackers or once unfrozen).
    pub fn shake_offset(&self) -> Vec3 {
        if !self.is_defender || self.shake_amp_m <= 0.0 || self.remaining_s <= 0.0 || self.total_duration_s <= 0.0 {
            return Vec3::ZERO;
        }
        let elapsed = (self.total_duration_s - self.remaining_s).max(0.0);
        // Smooth linear-quadratic decay so tremor settles naturally to zero at unfreeze.
        let frac = (self.remaining_s / self.total_duration_s).clamp(0.0, 1.0);
        let decay = frac * frac;
        let wave = (elapsed * self.shake_freq_hz * TAU).sin();
        self.shake_axis * (wave * self.shake_amp_m * decay)
    }
}

/// Coordinates synchronized attacker + defender animation freezes, saber-trail/dangly freeze
/// queries, and defender-only micro-shake decay while keeping camera/VFX/audio clocks unpaused.
#[derive(Clone, Debug)]
pub struct HitstopCoordinator {
    mode: CombatAnimMode,
    actors: HashMap<ActorId, ActorHitstop>,
    /// Per-frame effective `dt` computed by the most recent [`Self::step`] call for each affected
    /// actor (handles exact sub-frame unfreeze remainders so attacker & defender never drift).
    last_effective_dt: HashMap<ActorId, f32>,
    last_world_dt: f32,
}

impl Default for HitstopCoordinator {
    fn default() -> Self {
        Self::new(CombatAnimMode::Vanilla)
    }
}

impl HitstopCoordinator {
    /// Creates a coordinator gated on `mode` (`CombatAnimMode::Vanilla` is a complete no-op).
    pub fn new(mode: CombatAnimMode) -> Self {
        Self {
            mode,
            actors: HashMap::new(),
            last_effective_dt: HashMap::new(),
            last_world_dt: 0.0,
        }
    }

    pub fn mode(&self) -> CombatAnimMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: CombatAnimMode) {
        self.mode = mode;
        if mode.is_vanilla() {
            self.clear();
        }
    }

    /// Clears all active impact freezes immediately.
    pub fn clear(&mut self) {
        self.actors.clear();
        self.last_effective_dt.clear();
    }

    /// Triggers a synchronized impact freeze on both `attacker` and `defender` using the default
    /// duration and subtle defender-only micro-shake for `kind`.
    ///
    /// `impact_dir` (optional horizontal direction from attacker to defender) orients the
    /// defender's subtle lateral tremor perpendicular to the blow (defaults to `+X`).
    /// No-op when `mode == CombatAnimMode::Vanilla`.
    pub fn trigger_impact(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        kind: HitstopKind,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        self.trigger_impact_ms(attacker, defender, kind, kind.default_ms(), impact_dir)
    }

    /// Triggers a synchronized impact freeze derived from a clip name + optional authored `hs:<ms>`.
    pub fn trigger_for_clip(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        clip_name: &str,
        authored_hs_ms: Option<u32>,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        let (kind, ms) = HitstopKind::for_clip(clip_name, authored_hs_ms);
        self.trigger_impact_ms(attacker, defender, kind, ms, impact_dir)
    }

    /// Triggers a synchronized impact freeze for an explicit duration in milliseconds.
    ///
    /// Both `attacker` and `defender` receive the exact same freeze timer; ONLY `defender`
    /// receives subtle decaying micro-shake. Returns the applied duration in ms (`0` in Vanilla mode).
    pub fn trigger_impact_ms(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        kind: HitstopKind,
        duration_ms: u32,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        self.trigger_tier_ms(attacker, defender, HitstopTier::from(kind), duration_ms, impact_dir)
    }

    /// Triggers a synchronized impact freeze using a [`HitstopTier`]'s standalone duration and
    /// defender tremor profile (`Crit`, `CritExecution`, `FlurryTick`, etc.).
    pub fn trigger_tier(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        tier: HitstopTier,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        self.trigger_tier_ms(attacker, defender, tier, tier.default_ms(), impact_dir)
    }

    /// Triggers an ultra-snappy `26 ms` rapid multi-hit crunch ([`HitstopTier::FlurryTick`]).
    pub fn trigger_flurry_tick(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        self.trigger_tier(attacker, defender, HitstopTier::FlurryTick, impact_dir)
    }

    /// Triggers a synchronized hitstop freeze applying `+25 ms` crit bonus snap (`85 ms` when
    /// `base_ms == 0`) or `145 ms` [`HitstopTier::CritExecution`] when both `is_crit` and
    /// `is_lethal` are true.
    ///
    /// Returns the applied duration in milliseconds (`0` in `CombatAnimMode::Vanilla`).
    pub fn trigger_with_crit_bonus(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        base_ms: u32,
        is_crit: bool,
        is_lethal: bool,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        let (tier, ms) = resolve_crit_hitstop(base_ms, is_crit, is_lethal);
        self.trigger_tier_ms(attacker, defender, tier, ms, impact_dir)
    }

    /// Triggers a synchronized impact freeze using `tier`'s defender tremor profile for an
    /// explicit `duration_ms`.
    pub fn trigger_tier_ms(
        &mut self,
        attacker: ActorId,
        defender: ActorId,
        tier: HitstopTier,
        duration_ms: u32,
        impact_dir: Option<Vec3>,
    ) -> u32 {
        if self.mode.is_vanilla() || duration_ms == 0 {
            return 0;
        }
        let duration_s = (duration_ms as f32) / 1000.0;
        let shake_axis = lateral_shake_axis(impact_dir);

        // Attacker: frozen in lockstep, ZERO jitter!
        self.apply_actor_freeze(
            attacker,
            ActorHitstop {
                remaining_s: duration_s,
                total_duration_s: duration_s,
                time_scale: 0.0,
                shake_amp_m: 0.0,
                shake_freq_hz: 0.0,
                shake_axis: Vec3::ZERO,
                is_defender: false,
            },
        );

        // Defender: frozen for the EXACT same duration + tier-tuned decaying micro-shake!
        if defender != attacker {
            self.apply_actor_freeze(
                defender,
                ActorHitstop {
                    remaining_s: duration_s,
                    total_duration_s: duration_s,
                    time_scale: 0.0,
                    shake_amp_m: tier.defender_shake_amp_m(),
                    shake_freq_hz: tier.defender_shake_freq_hz(),
                    shake_axis,
                    is_defender: true,
                },
            );
        }

        duration_ms
    }

    fn apply_actor_freeze(&mut self, actor: ActorId, incoming: ActorHitstop) {
        match self.actors.get_mut(&actor) {
            Some(existing) => {
                // Keep the stronger remaining freeze so rapid multi-hits never shorten an active heavy hitstop.
                if incoming.remaining_s >= existing.remaining_s {
                    *existing = incoming;
                } else if incoming.is_defender && incoming.shake_amp_m > existing.shake_amp_m {
                    existing.is_defender = true;
                    existing.shake_amp_m = incoming.shake_amp_m;
                    existing.shake_freq_hz = incoming.shake_freq_hz;
                    existing.shake_axis = incoming.shake_axis;
                }
            }
            None => {
                self.actors.insert(actor, incoming);
            }
        }
    }

    /// Advances all active hitstop timers by real-time `world_dt` seconds and computes exact
    /// per-actor effective animation `dt` (including sub-frame unfreeze remainders).
    ///
    /// Camera, VFX emitters, audio, and uninvolved actors ALWAYS receive the unmodified `world_dt`.
    pub fn step(&mut self, world_dt: f32) {
        let dt = if world_dt.is_finite() && world_dt > 0.0 { world_dt } else { 0.0 };
        self.last_world_dt = dt;
        self.last_effective_dt.clear();

        if self.mode.is_vanilla() || dt <= 0.0 {
            return;
        }

        let mut finished = Vec::new();
        for (&actor, state) in &mut self.actors {
            if state.remaining_s <= 0.0 {
                finished.push(actor);
                continue;
            }
            if dt < state.remaining_s {
                state.remaining_s -= dt;
                self.last_effective_dt.insert(actor, dt * state.time_scale);
            } else {
                // Exact sub-frame unfreeze: frozen portion scaled by time_scale, remainder runs at 1.0x!
                let frozen_part = state.remaining_s;
                let free_part = (dt - frozen_part).max(0.0);
                state.remaining_s = 0.0;
                self.last_effective_dt.insert(actor, frozen_part * state.time_scale + free_part);
                finished.push(actor);
            }
        }
        for actor in finished {
            self.actors.remove(&actor);
        }
    }

    /// Effective animation clock delta for `actor` on the current stepped frame:
    /// - `0.0` while frozen
    /// - Exact unfrozen remainder on the frame hitstop expires (attacker & defender stay 100% synced!)
    /// - Full `fallback_world_dt` for uninvolved actors or in `CombatAnimMode::Vanilla`.
    pub fn actor_dt(&self, actor: ActorId, fallback_world_dt: f32) -> f32 {
        if self.mode.is_vanilla() {
            return fallback_world_dt;
        }
        if let Some(&eff) = self.last_effective_dt.get(&actor) {
            return eff;
        }
        if let Some(state) = self.actors.get(&actor)
            && state.remaining_s > 0.0
        {
            return fallback_world_dt * state.time_scale;
        }
        fallback_world_dt
    }

    /// World / camera / VFX / audio clock delta — NEVER frozen by combat hitstop.
    #[inline]
    pub fn world_dt(&self, world_dt: f32) -> f32 {
        world_dt
    }

    /// Whether `actor` is currently frozen in hitstop.
    #[inline]
    pub fn is_frozen(&self, actor: ActorId) -> bool {
        self.mode.is_redeemed() && self.actors.get(&actor).is_some_and(|s| s.remaining_s > 0.0)
    }

    /// Remaining hitstop freeze time (seconds) for `actor`, or `0.0` if active.
    pub fn remaining_s(&self, actor: ActorId) -> f32 {
        if self.mode.is_vanilla() {
            return 0.0;
        }
        self.actors.get(&actor).map_or(0.0, |s| s.remaining_s.max(0.0))
    }

    /// Whether attached lightsaber blade trails for `actor` should freeze (`running = false`).
    #[inline]
    pub fn freeze_saber_trail(&self, actor: ActorId) -> bool {
        self.is_frozen(actor)
    }

    /// Whether attached dangly cloth/hair meshes for `actor` should pause during impact freeze.
    #[inline]
    pub fn freeze_dangly(&self, actor: ActorId) -> bool {
        self.is_frozen(actor)
    }

    /// Subtle render-only micro-shake offset for `actor` (`Vec3::ZERO` for attackers, bystanders,
    /// unfrozen actors, or `CombatAnimMode::Vanilla`).
    pub fn defender_shake_offset(&self, actor: ActorId) -> Vec3 {
        if self.mode.is_vanilla() {
            return Vec3::ZERO;
        }
        self.actors.get(&actor).map_or(Vec3::ZERO, ActorHitstop::shake_offset)
    }

    /// Number of actors currently in hitstop.
    pub fn active_count(&self) -> usize {
        self.actors.len()
    }
}

fn lateral_shake_axis(impact_dir: Option<Vec3>) -> Vec3 {
    if let Some(dir) = impact_dir {
        let planar = Vec3::new(-dir.y, dir.x, 0.0);
        if planar.length_squared() > 1e-6 {
            return planar.normalize();
        }
    }
    Vec3::X
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grounded_durations_match_light_heavy_and_parry_specs() {
        assert!((LIGHT_HITSTOP_MIN_MS..=LIGHT_HITSTOP_MAX_MS).contains(&HitstopKind::LightHit.default_ms()));
        assert!((HEAVY_HITSTOP_MIN_MS..=HEAVY_HITSTOP_MAX_MS).contains(&HitstopKind::HeavyHit.default_ms()));
        assert_eq!(HitstopKind::Parry.default_ms(), 45);
        assert_eq!(HitstopKind::Block.default_ms(), 45);

        // Clip classification for heavy finishers (rk_juyo_hvy, rk_roundhouse, rk_knee) vs light strikes.
        for clip in ["rk_juyo_hvy", "rk_roundhouse", "rk_knee"] {
            let (kind, ms) = HitstopKind::for_clip(clip, None);
            assert_eq!(kind, HitstopKind::HeavyHit);
            assert!((65..=90).contains(&ms), "{clip} heavy hitstop {ms}ms outside 65..=90");
        }
        // Authored hs:150 on rk_juyo_hvy clamps cleanly into grounded 65..=140 ms range.
        let (kind, clamped_ms) = HitstopKind::for_clip("rk_juyo_hvy", Some(150));
        assert_eq!(kind, HitstopKind::HeavyHit);
        assert_eq!(clamped_ms, HEAVY_HITSTOP_MAX_MS);

        for clip in ["rk_jab", "rk_cross", "rk_sor_l1", "rk_juyo_l1"] {
            let (kind, ms) = HitstopKind::for_clip(clip, None);
            assert_eq!(kind, HitstopKind::LightHit);
            assert!((35..=50).contains(&ms), "{clip} light hitstop {ms}ms outside 35..=50");
        }
    }

    #[test]
    fn synchronized_attacker_and_defender_freeze_with_defender_only_shake_and_live_world_clock() {
        let mut coord = HitstopCoordinator::new(CombatAnimMode::Redeemed);
        let attacker: ActorId = 101;
        let defender: ActorId = 202;
        let bystander: ActorId = 303;

        let ms = coord.trigger_for_clip(attacker, defender, "rk_roundhouse", None, Some(Vec3::Y));
        assert_eq!(ms, 80);
        assert!(coord.is_frozen(attacker));
        assert!(coord.is_frozen(defender));
        assert!(coord.freeze_saber_trail(attacker));
        assert!(coord.freeze_dangly(defender));
        assert!(!coord.is_frozen(bystander));

        // Step 5 frames at 20 ms = 100 ms total: first 4 frames (80 ms) fully frozen for both
        // attacker & defender; 5th frame (20 ms) unfrozen; bystander & world clock tick all 100 ms!
        let mut attacker_anim_t = 0.0f32;
        let mut defender_anim_t = 0.0f32;
        let mut bystander_anim_t = 0.0f32;
        let mut world_t = 0.0f32;
        let mut saw_defender_shake = false;

        for frame in 0..6 {
            let dt = 0.016; // 62.5 Hz -> unfreezes mid-frame on frame 4 (5*16=80ms)!
            coord.step(dt);
            world_t += coord.world_dt(dt);
            attacker_anim_t += coord.actor_dt(attacker, dt);
            defender_anim_t += coord.actor_dt(defender, dt);
            bystander_anim_t += coord.actor_dt(bystander, dt);

            // Attacker NEVER shakes!
            assert_eq!(coord.defender_shake_offset(attacker), Vec3::ZERO);
            assert_eq!(coord.defender_shake_offset(bystander), Vec3::ZERO);

            let def_shake = coord.defender_shake_offset(defender);
            if frame < 4 && def_shake.length() > 1e-4 {
                saw_defender_shake = true;
                assert!(def_shake.length() <= 0.025, "shake must stay grounded <= 2.5cm: {def_shake:?}");
            }
        }

        assert!(saw_defender_shake, "defender must exhibit subtle micro-shake during freeze");
        // Attacker & defender animation clocks stayed 100% synchronized to the microsecond!
        assert!((attacker_anim_t - defender_anim_t).abs() < 1e-6);
        // Total real time = 96 ms; freeze = 80 ms -> both advanced exactly 16 ms!
        assert!((attacker_anim_t - 0.016).abs() < 1e-4, "expected 16ms unfrozen advance, got {attacker_anim_t}");
        // World / camera / VFX / bystander never froze!
        assert!((world_t - 0.096).abs() < 1e-5);
        assert!((bystander_anim_t - 0.096).abs() < 1e-5);
        // After unfreeze, shake decays cleanly back to zero.
        assert!(!coord.is_frozen(attacker));
        assert!(!coord.is_frozen(defender));
        assert_eq!(coord.defender_shake_offset(defender), Vec3::ZERO);
    }

    #[test]
    fn vanilla_mode_is_completely_inert() {
        let mut coord = HitstopCoordinator::default();
        assert!(coord.mode().is_vanilla());
        assert_eq!(coord.trigger_impact(1, 2, HitstopKind::HeavyHit, None), 0);
        assert_eq!(coord.trigger_tier(1, 2, HitstopTier::Crit, None), 0);
        assert_eq!(coord.trigger_with_crit_bonus(1, 2, 78, true, true, None), 0);
        assert_eq!(coord.trigger_flurry_tick(1, 2, None), 0);
        assert!(!coord.is_frozen(1));
        assert!(!coord.is_frozen(2));
        coord.step(0.016);
        assert_eq!(coord.actor_dt(1, 0.016), 0.016);
        assert_eq!(coord.actor_dt(2, 0.016), 0.016);
        assert_eq!(coord.defender_shake_offset(2), Vec3::ZERO);
    }

    #[test]
    fn crit_execution_and_flurry_hitstop_tiers_and_bonus_helper() {
        // Standalone tier durations & sharper defender tremor than HeavyHit.
        assert_eq!(HitstopTier::Crit.default_ms(), 85);
        assert_eq!(HitstopTier::Crit.bonus_ms(), 25);
        assert_eq!(HitstopTier::CritExecution.default_ms(), 145);
        assert_eq!(HitstopTier::FlurryTick.default_ms(), 26);
        assert!(HitstopTier::Crit.defender_shake_amp_m() > HitstopTier::Heavy.defender_shake_amp_m());
        assert!(HitstopTier::CritExecution.defender_shake_amp_m() > HitstopTier::Crit.defender_shake_amp_m());
        assert!(HitstopTier::Crit.defender_shake_freq_hz() > HitstopTier::Heavy.defender_shake_freq_hz());

        // Resolution matrix for trigger_with_crit_bonus.
        assert_eq!(resolve_crit_hitstop(42, false, false), (HitstopTier::Light, 42));
        assert_eq!(resolve_crit_hitstop(42, true, false), (HitstopTier::Crit, 67));
        assert_eq!(resolve_crit_hitstop(78, true, false), (HitstopTier::Crit, 103));
        assert_eq!(resolve_crit_hitstop(0, true, false), (HitstopTier::Crit, 85));
        assert_eq!(resolve_crit_hitstop(42, true, true), (HitstopTier::CritExecution, 145));
        assert_eq!(resolve_crit_hitstop(78, true, true), (HitstopTier::CritExecution, 145));
        assert_eq!(resolve_crit_hitstop(42, false, true), (HitstopTier::Heavy, LETHAL_HITSTOP_MIN_MS));
        assert_eq!(resolve_crit_hitstop(42, false, true).1, 90);
        assert_eq!(resolve_crit_hitstop(105, false, true), (HitstopTier::Heavy, 105));
        assert_eq!(resolve_crit_hitstop(26, false, false), (HitstopTier::FlurryTick, 26));

        // 1. FlurryTick: ultra-snappy 26 ms freeze synchronized across attacker & defender.
        let mut coord = HitstopCoordinator::new(CombatAnimMode::Redeemed);
        assert_eq!(coord.trigger_flurry_tick(10, 20, Some(Vec3::Y)), 26);
        assert!((coord.remaining_s(10) - 0.026).abs() < 1e-5);
        assert!((coord.remaining_s(20) - 0.026).abs() < 1e-5);
        coord.step(0.030);
        assert!(!coord.is_frozen(10));
        assert!(!coord.is_frozen(20));
        assert!((coord.actor_dt(10, 0.030) - 0.004).abs() < 1e-4);
        assert!((coord.actor_dt(20, 0.030) - 0.004).abs() < 1e-4);

        // 2. Crit (+25 ms bonus on 78 ms heavy = 103 ms) with sharper defender tremor & zero attacker jitter.
        let crit_ms = coord.trigger_with_crit_bonus(10, 20, HEAVY_HITSTOP_DEFAULT_MS, true, false, Some(Vec3::X));
        assert_eq!(crit_ms, 103);
        // A rapid FlurryTick during an active Crit must NOT shorten the active 103 ms freeze!
        assert_eq!(coord.trigger_flurry_tick(10, 20, Some(Vec3::X)), 26);
        assert!((coord.remaining_s(10) - 0.103).abs() < 1e-5);
        coord.step(0.004);
        assert_eq!(coord.defender_shake_offset(10), Vec3::ZERO);
        assert!(coord.defender_shake_offset(20).length() > 0.005);

        // 3. CritExecution (145 ms) upgrades/overrides active shorter freeze cleanly and unfreezes in sync!
        let exec_ms = coord.trigger_with_crit_bonus(10, 20, 78, true, true, Some(Vec3::Y));
        assert_eq!(exec_ms, 145);
        assert!((coord.remaining_s(10) - 0.145).abs() < 1e-5);
        assert!((coord.remaining_s(20) - 0.145).abs() < 1e-5);
        coord.step(0.150);
        assert!(!coord.is_frozen(10));
        assert!(!coord.is_frozen(20));
        assert!((coord.actor_dt(10, 0.150) - 0.005).abs() < 1e-4);
        assert!((coord.actor_dt(20, 0.150) - 0.005).abs() < 1e-4);
    }
}
