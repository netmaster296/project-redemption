//! Real Military Mercenary Tactical Combat AI for Telos IV Surface (`231tel` & `233tel` Exterior).
//!
//! Turns the entire Telos Surface Restoration Zone journey (`231tel` Plateau/Beach -> `233tel`
//! Czerka Site Blockades & Mercenary Encampment) into the player's first genuine tactical test
//! against seasoned military veterans -- replacing vanilla's single-file clumping statues with:
//!
//! 1. **Squad Crossfire Positioning (Flanking & Firing Arcs):**
//!    Fireteams coordinate around the live party centroid, splitting ranged veterans onto opposite
//!    flanks (`60-140 deg` angular separation at optimal `8-16 m` rifle range), validated against
//!    the area walkmesh, offshore deep-ocean bounds, active mine hazards, line-of-sight, and
//!    minimum squad spacing, with commitment timers and hysteresis to prevent oscillation.
//! 2. **Smart Ranged Kiting:**
//!    Ranged-spec veterans (blaster rifles, carbines, disruptors, heavy repeaters, pistols)
//!    actively evaluate closing melee threats (`4.5-7.0 m`), scoring multi-ray walkmesh-clear
//!    backpedal and lateral kite vectors to preserve firing distance while firing moving bursts.
//! 3. **Dynamic Close-Range Melee Weapon Swap (Visual + Mechanical):**
//!    When cornered against cliffs/water/mines (`<= 4.6 m`) or rushed into strict CQC
//!    (`<= 3.3 m`), veterans dynamically draw a close-range vibroblade / vibrosword -- updating
//!    BOTH the live character model's right-hand attachment + weapon stance/audio
//!    (`Scene::equip_hands` + `Scene::client_draw`) AND simulation/combat weapon mechanics
//!    (slot `0x10` equipment swap + melee damage/range/clip profile), switching back once the
//!    target disengages past `7.4 m` with a strict `3.5 s` anti-thrash cooldown.
//! 4. **Opportunistic Swoop Bike Mounting Handoff (`swoop_driveby.rs` Contract):**
//!    Unengaged humanoid mercenaries (no hostile within `5.0 m`, not Force-interrupted, quest-safe
//!    exclusion of `rod_killer`/`dev_killer` & bosses) within `14.0 m` of an unclaimed parked swoop
//!    reserve it, sprint to mount proximity (`<= 2.2 m`), and hand off cleanly via
//!    [`SwoopMountBridge`] / [`SwoopMountRequest`], resuming ground tactics upon Force Push/dismount.
//! 5. **Escalating `231tel` -> `233tel` Campaign Encounters:**
//!    - **3 Patrol Groups + Sentry Droid Alert Propagation:** If a patrolling sentry droid spots
//!      the party and survives returning to its parent merc group, ALL THREE patrol groups enter
//!      coordinated **Search & Hunt** mode! Destroying the sentry before it reports prevents the alarm.
//!    - **Droid Master Lady & Combat Droids (`233_mercdm`, `233_warbot*`):** Rear-cover tactical
//!      controller periodically issuing combat overdrive / shield-boost orders to her advancing droid
//!      screen (counterable by stunning or eliminating her first!).
//!    - **Super-Tough TSF Bounty Criminals (`rod_killer`, `dev_killer`, escaped criminals):**
//!      Hardened mini-boss tuning, aggressive flanking/melee swaps, 100% quest-safe ground combat.
//!    - **Uphill Minefield Ambush:** High-ground ridge shooters hold the summit pouring plunging
//!      crossfire down into the minefield and explicitly refuse to walk into their own active mines.
//!    - **Alerted Encampment + Elites + Iconic Mercenary Leader (`233_mercc`):** Camp-wide full alert,
//!      overlapping elite crossfire + swoops, and a terrifying two-phase Mercenary Leader commander
//!      with command aura & Phase-2 Veteran Surge (100% fair, Force-interruptible, and quest-safe!).

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{Vec2, Vec3};
use tsl_anim::WalkmeshClamp;
use tsl_world::ObjectId;

use crate::anim_runtime::TslWalkmeshClamp;
use crate::scene::Scene;
use crate::sound_calls;
use crate::window::{ClosedDoorObb, SimSolidObstacle};

// ============================================================================
// 0. Portable Tier-2 Engine Core (Entry #107: Post-Peragus Scaling & Anti-Turtle)
// ============================================================================

/// Re-exported portable Tier-2 combat scaling & squad anti-turtle coordination core.
///
/// KOTOR II campaign mapping:
/// - `Lv 1..=5` (Peragus): `1.00x` HP across all tiers (preserves `2-3` Mk I / `3-4` Mk II balance).
/// - `Lv 6..=11` (Telos Citadel / Surface `231tel`/`233tel` / Military Base `232tel` / Polar):
///   smooth `+0.03/level` ramp (`1.00x -> 1.15x` elites, `1.05x -> 1.20x` bosses).
/// - `Lv 12+` (Post-Telos Four Worlds / 3-Layer Form Stacking active):
///   hard-capped `1.20x` elites / `1.25x` bosses (never spongy).
pub use core::{
    ANTI_TURTLE_FLANK_TRIGGER_S, ANTI_TURTLE_FLUSH_COOLDOWN_S, ANTI_TURTLE_FLUSH_TRIGGER_S,
    ANTI_TURTLE_MOVE_EPSILON_M, AntiTurtleState, BOSS_LATE_HP_MULT, BOSS_MID_RAMP_MAX_HP_MULT,
    BOSS_MID_RAMP_MIN_HP_MULT, COUNTER_PARRY_MIN_REACTION_S, EARLY_GAME_FLAT_MAX_LEVEL,
    ELITE_LATE_HP_MULT, ELITE_MID_RAMP_MAX_HP_MULT, ELITE_MID_RAMP_MIN_HP_MULT, EnemyScalingTier,
    LATE_GAME_STACKING_LEVEL, MAX_FAIR_STAGGER_WINDUP_S, MID_GAME_RAMP_END_LEVEL,
    MID_GAME_RAMP_START_LEVEL, MIN_FAIR_STAGGER_WINDUP_S, SquadFlushDecision, SquadPressureRole,
    StaggerThreatArchetype, TelosSkillExpressionProfile, post_peragus_hp_scale,
    sanitize_stagger_window_s, scale_hit_points,
};

/// Pure, game-agnostic Tier-2 combat balance & squad coordination core (Entry #107).
///
/// Contains zero game-specific resource identifiers, external vector math crates, or simulation
/// bindings so the level-banded HP scaling curve, fair stagger telegraph windowing, and
/// anti-turtle flank-and-flush timers can be extracted cleanly into `pr-action-combat-core`.
pub mod core {
    /// Early-game flat band upper bound (Lv `1..=5` stays strictly `1.00x` HP).
    pub const EARLY_GAME_FLAT_MAX_LEVEL: u8 = 5;
    /// Mid-game calibrated ramp start level (Lv `6`).
    pub const MID_GAME_RAMP_START_LEVEL: u8 = 6;
    /// Mid-game calibrated ramp end level (Lv `11`).
    pub const MID_GAME_RAMP_END_LEVEL: u8 = 11;
    /// Late-game 3-layer stacking threshold (Lv `12+`, hard-capped).
    pub const LATE_GAME_STACKING_LEVEL: u8 = 12;

    /// Mid-game elite HP multiplier start (`Lv 6`) and peak (`Lv 11`).
    pub const ELITE_MID_RAMP_MIN_HP_MULT: f32 = 1.00;
    pub const ELITE_MID_RAMP_MAX_HP_MULT: f32 = 1.15;
    /// Mid-game boss HP multiplier start (`Lv 6`) and peak (`Lv 11`).
    pub const BOSS_MID_RAMP_MIN_HP_MULT: f32 = 1.05;
    pub const BOSS_MID_RAMP_MAX_HP_MULT: f32 = 1.20;
    /// Hard-capped late-game (`Lv 12+`) elite and boss HP multipliers (never spongy).
    pub const ELITE_LATE_HP_MULT: f32 = 1.20;
    pub const BOSS_LATE_HP_MULT: f32 = 1.25;

    /// Hard fair readability floor and ceiling (seconds) for telegraphed stagger threats.
    pub const MIN_FAIR_STAGGER_WINDUP_S: f32 = 0.45;
    pub const MAX_FAIR_STAGGER_WINDUP_S: f32 = 0.85;
    /// Minimum counter-parry reaction window (seconds) guaranteed on every parryable stagger threat.
    pub const COUNTER_PARRY_MIN_REACTION_S: f32 = 0.24;

    /// Displacement radius (meters) below which a defender is considered camping / holding guard.
    pub const ANTI_TURTLE_MOVE_EPSILON_M: f32 = 1.35;
    /// Seconds of camping before flanking units widen crossfire pinch and vanguards crack guard.
    pub const ANTI_TURTLE_FLANK_TRIGGER_S: f32 = 1.60;
    /// Seconds of camping before a squad grenadier gets coordinated flush priority.
    pub const ANTI_TURTLE_FLUSH_TRIGGER_S: f32 = 2.40;
    /// Per-target cooldown (seconds) after a coordinated flush grenade to prevent grenade spam.
    pub const ANTI_TURTLE_FLUSH_COOLDOWN_S: f32 = 6.50;

    /// Game-agnostic combatant durability tier driving post-early-game HP scaling.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum EnemyScalingTier {
        /// Rank-and-file troopers/droids -- strictly `1.00x` at all levels.
        Standard,
        /// Squad veterans, heavy weapons specialists, ridge marksmen, and elites.
        Elite,
        /// Named encounter commanders, mini-bosses, and act bosses.
        Boss,
    }

    /// Game-agnostic squad pressure archetype coordinating stagger, flanking, and cover flushes.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum SquadPressureRole {
        /// Heavy melee vanguard applying close-range guard-break stagger pressure.
        VanguardStagger,
        /// Ranged flankers maintaining suppressing crossfire and pinching campers.
        FlankSuppress,
        /// Tactical officer/specialist executing coordinated anti-turtle grenade flushes.
        GrenadeFlush,
        /// Boss/commander anchor combining high-pressure flanks, cleaves, and cover flushes.
        CommandAnchor,
    }

    /// Game-agnostic stagger threat archetype mapping onto readable telegraph timing windows.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum StaggerThreatArchetype {
        /// Heavy repeating suppressive burst (parry/deflect or weave-dodge).
        HeavyBurst,
        /// Close-range heavy melee guard-break cleave (parry/Perfect-Parry reversible or dodge).
        HeavyMeleeCleave,
        /// High-arc concussion flush grenade (non-parryable AoE, weave-dodge out of blast ring).
        FlushGrenade,
        /// High-speed ram / charge shockwave (parryable or dodgeable).
        ChargeImpact,
    }

    impl StaggerThreatArchetype {
        /// Canonical baseline readable windup (seconds), strictly inside `0.45..=0.85 s`.
        #[inline]
        pub const fn base_windup_s(self) -> f32 {
            match self {
                Self::ChargeImpact => 0.45,
                Self::HeavyMeleeCleave => 0.55,
                Self::HeavyBurst => 0.65,
                Self::FlushGrenade => 0.80,
            }
        }

        /// True if a timed parry/deflect can negate (and on perfect parry reverse) this threat.
        #[inline]
        pub const fn parryable(self) -> bool {
            !matches!(self, Self::FlushGrenade)
        }
    }

    /// Pure level-banded HP multiplier curve calibrated against multi-layer combat form stacking:
    /// - `level <= 5` (early-game tutorial band): strictly `1.00x` across all tiers (0% change).
    /// - `level 6..=11` (mid-game skill-expression ramp):
    ///   smooth `+0.03/level` ramp (`1.00x -> 1.15x` elites, `1.05x -> 1.20x` bosses).
    /// - `level >= 12` (late-game multi-layer stacking band):
    ///   hard-capped `1.20x` elites / `1.25x` bosses (never spongy).
    /// - `EnemyScalingTier::Standard` remains strictly `1.00x` at all levels.
    pub fn post_peragus_hp_scale(level: u8, tier: EnemyScalingTier) -> f32 {
        match tier {
            EnemyScalingTier::Standard => 1.0,
            EnemyScalingTier::Elite => {
                if level <= EARLY_GAME_FLAT_MAX_LEVEL {
                    1.0
                } else if level >= LATE_GAME_STACKING_LEVEL {
                    ELITE_LATE_HP_MULT
                } else {
                    let span = f32::from(MID_GAME_RAMP_END_LEVEL - MID_GAME_RAMP_START_LEVEL);
                    let t = f32::from(level - MID_GAME_RAMP_START_LEVEL) / span;
                    let raw = ELITE_MID_RAMP_MIN_HP_MULT
                        + (ELITE_MID_RAMP_MAX_HP_MULT - ELITE_MID_RAMP_MIN_HP_MULT) * t;
                    (raw * 100.0).round() / 100.0
                }
            }
            EnemyScalingTier::Boss => {
                if level <= EARLY_GAME_FLAT_MAX_LEVEL {
                    1.0
                } else if level >= LATE_GAME_STACKING_LEVEL {
                    BOSS_LATE_HP_MULT
                } else {
                    let span = f32::from(MID_GAME_RAMP_END_LEVEL - MID_GAME_RAMP_START_LEVEL);
                    let t = f32::from(level - MID_GAME_RAMP_START_LEVEL) / span;
                    let raw = BOSS_MID_RAMP_MIN_HP_MULT
                        + (BOSS_MID_RAMP_MAX_HP_MULT - BOSS_MID_RAMP_MIN_HP_MULT) * t;
                    (raw * 100.0).round() / 100.0
                }
            }
        }
    }

    /// Applies [`post_peragus_hp_scale`] to `base_hp` with strict zero-NaN, zero-negative, and
    /// zero-`i32`-overflow guarantees (`base_hp <= 0` returns `0`).
    pub fn scale_hit_points(base_hp: i32, level: u8, tier: EnemyScalingTier) -> i32 {
        if base_hp <= 0 {
            return 0;
        }
        let mult = post_peragus_hp_scale(level, tier);
        let scaled = (f64::from(base_hp) * f64::from(mult)).round();
        scaled.clamp(1.0, f64::from(i32::MAX)) as i32
    }

    /// Sanitizes any candidate stagger windup duration into a finite, readable window strictly
    /// bounded inside `[MIN_FAIR_STAGGER_WINDUP_S, MAX_FAIR_STAGGER_WINDUP_S]` (`0.45..=0.85 s`).
    #[inline]
    pub fn sanitize_stagger_window_s(raw_s: f32, fallback_s: f32) -> f32 {
        let candidate = if raw_s.is_finite() {
            raw_s
        } else if fallback_s.is_finite() {
            fallback_s
        } else {
            MIN_FAIR_STAGGER_WINDUP_S
        };
        candidate.clamp(MIN_FAIR_STAGGER_WINDUP_S, MAX_FAIR_STAGGER_WINDUP_S)
    }

    /// Calibrated skill-expression combat profile governing HP scaling, counter-parry telegraph
    /// windows, and coordinated anti-turtle flank-and-flush timers for an active squad combatant.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct TelosSkillExpressionProfile {
        pub encounter_level: u8,
        pub tier: EnemyScalingTier,
        pub pressure_role: SquadPressureRole,
        pub hp_scale_mult: f32,
        /// Readable stagger telegraph duration (seconds, guaranteed inside `0.45..=0.85 s`).
        pub stagger_window_s: f32,
        /// Fair counter-parry reaction window (seconds, `>= 0.24 s` for parryable threats; `0.0` for AoE grenades).
        pub counter_parry_window_s: f32,
        /// Extra angular spread (degrees) flankers add when pinching a camping/turtling defender.
        pub anti_turtle_flank_bonus_deg: f32,
        /// Camping delay (seconds) before flanking pinch & vanguard guard-break activate.
        pub flank_pinch_delay_s: f32,
        /// Camping delay (seconds) before coordinated cover-flush grenade triggers.
        pub grenade_flush_delay_s: f32,
        /// Reuse cooldown multiplier (`<= 1.0`) for stagger abilities (anti-stunlock floor still enforced).
        pub stagger_cadence_mult: f32,
    }

    impl TelosSkillExpressionProfile {
        /// Builds a calibrated skill-expression profile for `encounter_level`, `tier`, and `pressure_role`.
        pub fn for_level_and_tier(
            encounter_level: u8,
            tier: EnemyScalingTier,
            pressure_role: SquadPressureRole,
        ) -> Self {
            let hp_scale_mult = post_peragus_hp_scale(encounter_level, tier);
            let default_archetype = match pressure_role {
                SquadPressureRole::VanguardStagger | SquadPressureRole::CommandAnchor => {
                    StaggerThreatArchetype::HeavyMeleeCleave
                }
                SquadPressureRole::FlankSuppress => StaggerThreatArchetype::HeavyBurst,
                SquadPressureRole::GrenadeFlush => StaggerThreatArchetype::FlushGrenade,
            };
            let stagger_window_s = sanitize_stagger_window_s(
                default_archetype.base_windup_s(),
                MIN_FAIR_STAGGER_WINDUP_S,
            );
            let (anti_turtle_flank_bonus_deg, flank_pinch_delay_s, grenade_flush_delay_s) =
                match pressure_role {
                    SquadPressureRole::CommandAnchor => (
                        20.0,
                        (ANTI_TURTLE_FLANK_TRIGGER_S - 0.20).max(1.20),
                        (ANTI_TURTLE_FLUSH_TRIGGER_S - 0.30).max(1.80),
                    ),
                    SquadPressureRole::GrenadeFlush => (
                        16.0,
                        ANTI_TURTLE_FLANK_TRIGGER_S,
                        (ANTI_TURTLE_FLUSH_TRIGGER_S - 0.20).max(1.80),
                    ),
                    SquadPressureRole::FlankSuppress => (
                        18.0,
                        ANTI_TURTLE_FLANK_TRIGGER_S,
                        ANTI_TURTLE_FLUSH_TRIGGER_S,
                    ),
                    SquadPressureRole::VanguardStagger => (
                        12.0,
                        (ANTI_TURTLE_FLANK_TRIGGER_S - 0.15).max(1.20),
                        ANTI_TURTLE_FLUSH_TRIGGER_S,
                    ),
                };
            let stagger_cadence_mult = if encounter_level <= EARLY_GAME_FLAT_MAX_LEVEL {
                1.0f32
            } else {
                let tier_mult: f32 = match tier {
                    EnemyScalingTier::Standard => 1.0,
                    EnemyScalingTier::Elite => 0.92,
                    EnemyScalingTier::Boss => 0.85,
                };
                let late_step: f32 = if encounter_level >= LATE_GAME_STACKING_LEVEL {
                    0.95
                } else {
                    1.0
                };
                (tier_mult * late_step).clamp(0.75, 1.0)
            };
            let mut profile = Self {
                encounter_level,
                tier,
                pressure_role,
                hp_scale_mult,
                stagger_window_s,
                counter_parry_window_s: 0.0,
                anti_turtle_flank_bonus_deg,
                flank_pinch_delay_s,
                grenade_flush_delay_s,
                stagger_cadence_mult,
            };
            profile.counter_parry_window_s = profile
                .resolve_counter_parry_window_s(stagger_window_s, default_archetype.parryable());
            profile
        }

        /// Resolves the live readable windup duration (`0.45..=0.85 s`) for `archetype`.
        ///
        /// Preserves baseline windups (`0.45 / 0.55 / 0.65 / 0.80 s`) on normal Phase-1 openings,
        /// and sharpens telegraph cadence during anti-turtle flush pressure or Boss Phase-2 surge
        /// while strictly obeying the `>= 0.45 s` fair reaction floor.
        pub fn resolve_stagger_window_s(
            &self,
            archetype: StaggerThreatArchetype,
            anti_turtle_active: bool,
            phase_two: bool,
        ) -> f32 {
            let base = archetype.base_windup_s();
            let turtle_trim = if anti_turtle_active {
                match archetype {
                    StaggerThreatArchetype::FlushGrenade => 0.08,
                    StaggerThreatArchetype::HeavyBurst => 0.05,
                    StaggerThreatArchetype::HeavyMeleeCleave => 0.04,
                    StaggerThreatArchetype::ChargeImpact => 0.0,
                }
            } else {
                0.0
            };
            let phase_trim = if phase_two { 0.05 } else { 0.0 };
            let late_trim = if self.encounter_level >= LATE_GAME_STACKING_LEVEL
                && (anti_turtle_active || phase_two)
            {
                0.02
            } else {
                0.0
            };
            sanitize_stagger_window_s(base - turtle_trim - phase_trim - late_trim, base)
        }

        /// Resolves the fair counter-parry reaction window (seconds) for a resolved `stagger_window_s`.
        /// Non-parryable AoE threats (concussion grenades) return `0.0` (weave-dodge reaction only).
        pub fn resolve_counter_parry_window_s(
            &self,
            stagger_window_s: f32,
            parryable: bool,
        ) -> f32 {
            if !parryable {
                return 0.0;
            }
            let clean = sanitize_stagger_window_s(stagger_window_s, self.stagger_window_s);
            (clean * 0.55).clamp(COUNTER_PARRY_MIN_REACTION_S, clean)
        }
    }

    /// Coordinated anti-turtle squad decision evaluated per active target each tick.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct SquadFlushDecision {
        /// True once the target has camped long enough for flankers to widen crossfire pinch.
        pub flank_pinch_active: bool,
        /// True once the target has camped in cover/guard long enough for a coordinated grenade flush.
        pub grenade_flush_ready: bool,
        /// True once vanguards should prioritize heavy guard-break stagger cleaves against camping.
        pub vanguard_guard_break_active: bool,
        /// Effective accumulated camping/cover-hold duration (seconds, finite and `>= 0.0`).
        pub turtle_duration_s: f32,
    }

    /// Per-target anti-turtle tracker detecting cover camping & stationary guard holding.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct AntiTurtleState {
        pub anchor_xy: [f32; 2],
        pub stationary_s: f32,
        pub cover_hold_s: f32,
        pub flush_cooldown_s: f32,
    }

    impl AntiTurtleState {
        /// Creates a fresh anti-turtle tracker anchored at `anchor_xy` (NaN-safe).
        pub fn new(anchor_xy: [f32; 2]) -> Self {
            let clean_anchor = if anchor_xy[0].is_finite() && anchor_xy[1].is_finite() {
                anchor_xy
            } else {
                [0.0, 0.0]
            };
            Self {
                anchor_xy: clean_anchor,
                stationary_s: 0.0,
                cover_hold_s: 0.0,
                flush_cooldown_s: 0.0,
            }
        }

        /// Advances anti-turtle timers for one tick and returns the coordinated flank/flush decision.
        ///
        /// Non-finite or non-positive `dt` and non-finite positions never corrupt state or emit NaN.
        /// Repositioning further than `ANTI_TURTLE_MOVE_EPSILON_M` immediately rewards active movement
        /// by re-anchoring and slashing accumulated turtle duration.
        pub fn step(
            &mut self,
            current_xy: [f32; 2],
            in_cover_no_los: bool,
            dt: f32,
            flank_delay_s: f32,
            flush_delay_s: f32,
        ) -> SquadFlushDecision {
            let flank_delay = if flank_delay_s.is_finite() {
                flank_delay_s.clamp(0.5, 10.0)
            } else {
                ANTI_TURTLE_FLANK_TRIGGER_S
            };
            let flush_delay = if flush_delay_s.is_finite() {
                flush_delay_s.clamp(flank_delay, 12.0)
            } else {
                ANTI_TURTLE_FLUSH_TRIGGER_S.max(flank_delay)
            };

            if !current_xy[0].is_finite() || !current_xy[1].is_finite() {
                return SquadFlushDecision::default();
            }

            if dt.is_finite() && dt > 0.0 {
                let step_dt = dt.min(0.25);
                self.flush_cooldown_s = (self.flush_cooldown_s - step_dt).max(0.0);
                let dx = current_xy[0] - self.anchor_xy[0];
                let dy = current_xy[1] - self.anchor_xy[1];
                let dist_sq = dx * dx + dy * dy;
                if dist_sq <= ANTI_TURTLE_MOVE_EPSILON_M * ANTI_TURTLE_MOVE_EPSILON_M {
                    self.stationary_s = (self.stationary_s + step_dt).min(30.0);
                    if in_cover_no_los {
                        self.cover_hold_s = (self.cover_hold_s + step_dt).min(30.0);
                    } else {
                        self.cover_hold_s = (self.cover_hold_s - step_dt * 1.5).max(0.0);
                    }
                } else {
                    self.anchor_xy = current_xy;
                    self.stationary_s = (self.stationary_s * 0.25).min(0.5);
                    self.cover_hold_s = 0.0;
                }
            }

            let effective_turtle_s = (self.stationary_s + self.cover_hold_s * 0.25).clamp(0.0, 30.0);
            let flank_pinch_active = effective_turtle_s >= flank_delay;
            let grenade_flush_ready =
                effective_turtle_s >= flush_delay && self.flush_cooldown_s <= 0.0;
            SquadFlushDecision {
                flank_pinch_active,
                grenade_flush_ready,
                vanguard_guard_break_active: flank_pinch_active,
                turtle_duration_s: effective_turtle_s,
            }
        }

        /// Consumes a coordinated cover-flush grenade slot and arms a fair anti-spam cooldown.
        pub fn consume_flush(&mut self, cooldown_s: f32) {
            let clean = if cooldown_s.is_finite() {
                cooldown_s.clamp(3.5, 20.0)
            } else {
                ANTI_TURTLE_FLUSH_COOLDOWN_S
            };
            self.flush_cooldown_s = self.flush_cooldown_s.max(clean);
            self.cover_hold_s = 0.0;
        }
    }
}

// ============================================================================
// 1. Telos Surface Module, Geography & Verified Roster Metadata (@scout #21/#23)
// ============================================================================

/// Ground-truth module / roster / coordinate constants for Telos Surface (`231tel` & `233tel`).
///
/// Verified against KOTOR II `231tel.mod` / `233tel` extraction (`@scout` #21/#23). Note that
/// `232tel` is 100% subterranean Military Base interior (owned by `telos_base_deathtrap.rs` /
/// `telos_tank_boss.rs`) and is intentionally excluded here!
pub mod telos_roster {
    /// Active Telos Surface exterior modules where military veteran tactics engage.
    /// `231tel` = Restoration Zone Part 1 (Plateau, Ramp, Valley/Beach);
    /// `233tel` = Restoration Zone Part 2 (Czerka Site: Droid Master, Criminals, Minefield, Camp).
    pub const TACTICAL_MODULES: &[&str] = &["231tel", "233tel"];

    /// Verified `231tel` shallow coastal wading bay water surface Z (`mat 13` `Puddles`, `Y=293.9..324.9`).
    pub const TEL231_SHALLOW_WATER_Z: f32 = 94.12;
    /// Verified `231tel` offshore deep ocean boundary (`Y > 325.5`, where `Plane02new` drops offshore).
    /// Note: inland Camp #2 grass valley (`Y=230..275`) legitimately dips to `Z=92.45..93.57`, so
    /// deep-water avoidance checks offshore `Y` + walkmesh `walk(mat)==0`, never a global Z floor!
    pub const TEL231_DEEP_OCEAN_MIN_Y: f32 = 325.5;
    /// Verified `231tel` Plateau Outpost #1 vs Lower Valley elevation split (`231telA` Z~110.6 vs `231telC/D`).
    pub const TEL231_PLATEAU_MIN_Z: f32 = 106.5;

    /// Verified `231tel` Camp #1 (Upper Plateau Outpost) & Camp #2 (Lower Valley/Beach) rally anchors.
    pub const TEL231_GROUP1_ANCHOR: [f32; 3] = [250.80, 198.37, 110.61];
    pub const TEL231_GROUP2_ANCHOR: [f32; 3] = [297.00, 248.48, 101.84];
    pub const TEL231_GROUP3_ANCHOR: [f32; 3] = [377.52, 249.71, 93.48];

    /// Verified `231tel` boulder cylinder keep-outs (`231telD.Cylinder01`, `Cylinder03`) `(x, y, radius)`.
    pub const TEL231_BOULDERS: [([f32; 2], f32); 2] = [
        ([368.3, 232.3], 8.2),
        ([397.0, 247.0], 7.2),
    ];

    /// `baseitems.2da` row IDs for authentic KOTOR II weapons used by Telos mercenaries.
    pub const BASE_ITEM_VIBROSWORD: u32 = 3;         // 2d6, 19-20 x2, single-hand melee (w_vbrswrd_001)
    pub const BASE_ITEM_VIBROBLADE: u32 = 5;         // 1d10, 19-20 x2, single-hand melee (w_vbroshort_001)
    pub const BASE_ITEM_DOUBLE_BLADE: u32 = 7;       // 2d8, 19-20 x2, double-bladed melee
    pub const BASE_ITEM_BLASTER_PISTOL: u32 = 12;    // 1d6, 20 x2, wield 4
    pub const BASE_ITEM_HEAVY_BLASTER: u32 = 13;     // 1d8, 20 x2, wield 4
    pub const BASE_ITEM_BLASTER_CARBINE: u32 = 18;   // 1d8, 20 x2, wield 5 (`propbc05`)
    pub const BASE_ITEM_BLASTER_RIFLE: u32 = 20;     // 1d8, 20 x2, wield 5 (`propbr01`)
    pub const BASE_ITEM_DISRUPTOR_RIFLE: u32 = 22;   // 1d8, 18-20 x2, wield 5 (`propdr01`)
    pub const BASE_ITEM_REPEATING_BLASTER: u32 = 23; // 1d10, 20 x2, wield 6
    pub const BASE_ITEM_HEAVY_REPEATER: u32 = 24;    // 1d10, 20 x2, wield 6
    pub const BASE_ITEM_FORCE_PIKE: u32 = 93;        // 2d6, double-wield melee (`w_melee_14`)

    /// Equipment slot bitmasks matching `creature_equip::SLOTS` and `tsl-world`.
    pub const SLOT_BODY: u32 = 0x2;
    pub const SLOT_RIGHT_HAND: u32 = 0x10;
    pub const SLOT_LEFT_HAND: u32 = 0x20;
    pub const SLOT_RIGHT_HAND_SET2: u32 = 0x4_0000;
    pub const SLOT_LEFT_HAND_SET2: u32 = 0x8_0000;

    /// Verified iconic `231tel` / `233tel` creature tags from `@scout` #23 & #31.
    pub const TAG_MERC_LEADER: &[&str] = &["233_mercc", "231_mercc", "mercc", "merc_leader", "mercleader"];
    pub const TAG_DROID_MASTER: &[&str] = &["233_mercdm", "231_mercdm", "mercdm", "droidmaster", "droid_master"];
    pub const TAG_WAR_DROIDS: &[&str] = &["233_warbot", "233_warbot2", "231_warbot", "231_warbot2", "warbot"];
    pub const TAG_TSF_CRIMINALS: &[&str] = &[
        "rod_killer",
        "dev_killer",
        "231_crim",
        "233_crim",
        "esc_crim",
        "escaped_crim",
        "bounty_crim",
        "tsf_crim",
        "criminal",
    ];
    pub const TAG_SENTRY_DROIDS: &[&str] = &[
        "231_d_sentrycut",
        "231_d_sentryb",
        "233_d_sentryd",
        "233_d_sentry",
        "d_sentry",
    ];
    /// Verified `231tel` uphill minefield (`231telD/E`, 13x `g_t_trap004` at X=438.8..455.2, Y=195.8..213.5).
    pub const TEL231_MINEFIELD_RIDGE_MIN_Z: f32 = 101.2;
    /// Verified `233tel` Droid Master approach crest (`233_mercdm` at Z=109.57 behind 4x `g_t_trap004`).
    pub const TEL233_DROID_MASTER_RIDGE_MIN_Z: f32 = 108.5;

    /// Verified `233tel` Commander's Elite Guard (`233_merc01a/02a/03a`) & officer tag fragments.
    pub const ELITE_OR_OFFICER_TOKENS: &[&str] = &[
        "233_merc01a",
        "233_merc02a",
        "233_merc03a",
        "231_merce02",
        "231_merce",
        "231_merc01a",
        "231_merc02a",
        "231_merc03a",
        "233_merce",
        "merclead",
        "merc_lead",
        "merc_capt",
        "cmdr",
        "commander",
        "captain",
        "sergeant",
        "officer",
        "veteran",
        "elite",
    ];

    /// Standard mercenary tag/resref tokens eligible for military fireteam AI (and swoop mounting).
    pub const MERC_TAG_TOKENS: &[&str] = &[
        "233_merc",
        "231_merc",
        "231_cmerc",
        "merc_rep",
        "g_mandalor",
        "merc",
        "mandalor",
        "commando",
        "trooper",
        "soldier",
        "sniper",
        "gunner",
        "czerka",
        "assault",
    ];

    /// Tags explicitly EXCLUDED from swoop mounting (quest-death scripts like `k_killers_death`, bosses, droids).
    pub const SWOOP_EXCLUDED_TAGS: &[&str] = &[
        "rod_killer",
        "dev_killer",
        "233_mercc",
        "231_mercc",
        "233_mercdm",
        "231_mercdm",
        "233_warbot",
        "231_warbot",
        "233_d_sentry",
        "231_d_sentry",
        "baodur",
        "remote",
    ];

    /// Non-combat / quest-critical civilian & beast tags that must NEVER enter mercenary tactical AI.
    pub const EXCLUDED_NON_MERC_TOKENS: &[&str] = &[
        "baodur",
        "bao_dur",
        "remote",
        "atton",
        "kreia",
        "t3m4",
        "handmaiden",
        "cannok",
        "boma",
        "kinrath",
        "turret",
        "ithoriandead",
        "ithorian",
    ];
}

/// Returns `true` when `module` is a Telos Surface exterior tactical combat module (`231tel` or `233tel`).
#[inline]
pub fn is_telos_surface_tactical_module(module: &str) -> bool {
    let lower = module.trim().to_ascii_lowercase();
    telos_roster::TACTICAL_MODULES.iter().any(|&m| lower == m)
}

/// Returns `true` when `module` belongs to the Telos Surface skill-expression stagger gauntlet
/// (`231tel` Restoration Zone Part 1, `233tel` Czerka Site Exterior, or `232tel` Military Base).
#[inline]
pub fn is_telos_stagger_gauntlet_module(module: &str) -> bool {
    let lower = module.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "231tel" | "233tel" | "232tel")
}

/// Tactical encounter group on the Telos Surface (`231tel` -> `233tel`) driving alert propagation & escalation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MercGroupId {
    /// `231telA` Upper Crash Plateau Outpost (`231_merc01` x2 + `231_merce03` + parked `swpbike002`).
    PatrolGroup1,
    /// `231telC` Cliff Ramp Ambush (`merc_rep1..3`).
    PatrolGroup2,
    /// `231telD` Lower Coastal Valley / Beach Merc Camp (`231_merc01` x2, `231_cmerc03` x2, `231_merce02`).
    PatrolGroup3,
    /// `233tel` Droid Master Blockade (`233_mercdm` + `233_warbot`, `233_warbot2`).
    DroidMasterBlockade,
    /// Escaped TSF Bounty Criminals (`rod_killer`, `dev_killer`, and/or `233tel` criminal blockade).
    BountyCriminalSquad,
    /// `231tel`/`233tel` Uphill Minefield High-Ground Ambush (shooters holding crest above minefield).
    MinefieldRidge,
    /// `233tel` Main Mercenary Encampment (Elites `233_merc01a..03a` + Iconic Mercenary Leader `233_mercc`).
    AlertedEncampment,
}

impl MercGroupId {
    /// True for the 3 forward `231tel` patrol groups linked to the sentry-droid Search/Hunt alarm network.
    #[inline]
    pub fn is_forward_patrol_group(self) -> bool {
        matches!(self, Self::PatrolGroup1 | Self::PatrolGroup2 | Self::PatrolGroup3)
    }
}

/// Infers a creature's [`MercGroupId`] from module, tag, role, and world position using `@scout` #23 coords.
pub fn infer_merc_group(module: &str, tag: &str, pos: Vec3, role: MercCombatRole) -> MercGroupId {
    let tag_lo = tag.trim().to_ascii_lowercase();
    match role {
        MercCombatRole::DroidMaster | MercCombatRole::CombatDroid => return MercGroupId::DroidMasterBlockade,
        MercCombatRole::TsfBountyCriminal => return MercGroupId::BountyCriminalSquad,
        MercCombatRole::RidgeMarksman => return MercGroupId::MinefieldRidge,
        MercCombatRole::MercenaryLeader | MercCombatRole::CampElite => return MercGroupId::AlertedEncampment,
        _ => {}
    }
    if tag_lo.starts_with("merc_rep") {
        return MercGroupId::PatrolGroup2;
    }
    if tag_lo.starts_with("231_cmerc") || tag_lo == "231_merce02" {
        return MercGroupId::PatrolGroup3;
    }
    if tag_lo == "231_merce03" {
        return MercGroupId::PatrolGroup1;
    }
    if module.eq_ignore_ascii_case("231tel") {
        if pos.z >= telos_roster::TEL231_PLATEAU_MIN_Z || pos.x < 280.0 {
            MercGroupId::PatrolGroup1
        } else if pos.x < 325.0 {
            MercGroupId::PatrolGroup2
        } else {
            MercGroupId::PatrolGroup3
        }
    } else {
        // Default for `233tel` exterior encampment units unless specifically tagged to a blockade.
        MercGroupId::AlertedEncampment
    }
}

/// Military specialization of a Telos Surface enemy driving crossfire range, kiting, weapon swaps,
/// boss tuning, and specialized blockade behaviors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MercCombatRole {
    /// Blaster rifle / carbine infantry (`231_merc01`, `231_cmerc03`, `merc_rep1..3`): flanks 60-140 deg, kites, draws Vibroblade.
    Rifleman,
    /// Heavy repeating blaster specialist: holds suppressive firing arc, draws Vibrosword when cornered/rushed.
    HeavyGunner,
    /// Agile blaster pistol / dual-pistol skirmisher: widest flanking arcs, fast kite, highest swoop affinity.
    Skirmisher,
    /// Veteran fireteam officer / grenadier (`231_merce02` w/ Disruptor + shield): directs crossfire, draws Vibrosword.
    SquadLeader,
    /// Dedicated melee shock trooper (`231_merce03` w/ Force Pike + shield): pushes in to pin party inside crossfire.
    VanguardMelee,
    /// `233tel` Droid Master Lady (`233_mercdm`): holds rear cover, periodically buffs/directs her combat droids!
    DroidMaster,
    /// Combat warbot (`233_warbot`, `233_warbot2`): advancing shielded screen controlled by the Droid Master.
    CombatDroid,
    /// Escaped TSF Bounty Criminals (`rod_killer`, `dev_killer`, etc.): SUPER TOUGH mini-bosses!
    TsfBountyCriminal,
    /// Uphill minefield high-ground shooter: holds crest, pours plunging fire, NEVER charges into own mines!
    RidgeMarksman,
    /// Alerted encampment veteran elite (`233_merc01a..03a`): upgraded stats, crisp crossfire, swoop-capable.
    CampElite,
    /// Iconic Telos Mercenary Leader (`233_mercc`): terrifying two-phase boss commander with camp aura!
    MercenaryLeader,
}

impl MercCombatRole {
    /// True for ranged-primary combatants who form crossfire arcs, kite, and swap to melee in CQC.
    #[inline]
    pub fn is_ranged_primary(self) -> bool {
        !matches!(self, Self::VanguardMelee)
    }

    /// True if this unit is allowed to perform dynamic CQC vibroblade/vibrosword weapon swaps.
    #[inline]
    pub fn supports_melee_weapon_swap(self) -> bool {
        !matches!(self, Self::VanguardMelee | Self::CombatDroid)
    }

    /// Optimal stand-off range `(min_m, ideal_m, max_m)` for ranged engagements.
    #[inline]
    pub fn optimal_range_band(self) -> (f32, f32, f32) {
        match self {
            Self::Rifleman | Self::CampElite => (8.5, 12.0, 15.8),
            Self::HeavyGunner => (10.0, 13.8, 16.0),
            Self::Skirmisher => (7.8, 10.2, 13.5),
            Self::SquadLeader | Self::MercenaryLeader => (8.5, 11.5, 15.0),
            Self::DroidMaster => (11.5, 14.2, 16.5),
            Self::CombatDroid => (5.8, 7.8, 10.5),
            Self::TsfBountyCriminal => (7.0, 9.8, 13.8),
            Self::RidgeMarksman => (10.5, 14.0, 18.0),
            Self::VanguardMelee => (1.6, 2.1, 2.6),
        }
    }

    /// Distance at which a closing melee party member triggers active tactical kiting.
    #[inline]
    pub fn kite_trigger_distance(self, cfg: &TelosMercConfig) -> f32 {
        match self {
            Self::Rifleman | Self::SquadLeader | Self::CampElite => cfg.kite_trigger_dist_m,
            Self::Skirmisher | Self::DroidMaster => cfg.kite_trigger_dist_m + 0.45,
            Self::RidgeMarksman => cfg.kite_trigger_dist_m + 0.25,
            Self::HeavyGunner => (cfg.kite_trigger_dist_m - 0.6).max(cfg.cqc_swap_dist_m + 1.4),
            Self::TsfBountyCriminal | Self::MercenaryLeader => cfg.kite_trigger_dist_m - 0.4,
            Self::CombatDroid | Self::VanguardMelee => 0.0,
        }
    }

    /// Base tactical movement speed (m/s) for flanking, kiting, hunting, and swoop sprints.
    #[inline]
    pub fn run_speed_mps(self) -> f32 {
        match self {
            Self::MercenaryLeader => 4.85,
            Self::TsfBountyCriminal => 4.75,
            Self::Skirmisher => 4.70,
            Self::CampElite => 4.55,
            Self::VanguardMelee => 4.60,
            Self::SquadLeader => 4.40,
            Self::Rifleman | Self::DroidMaster | Self::RidgeMarksman => 4.25,
            Self::HeavyGunner => 3.85,
            Self::CombatDroid => 3.50,
        }
    }

    /// Default close-range melee sidearm `(base_item, model_variation)` paired with this role.
    #[inline]
    pub fn default_melee_sidearm(self) -> (u32, u8) {
        match self {
            Self::MercenaryLeader
            | Self::TsfBountyCriminal
            | Self::CampElite
            | Self::SquadLeader
            | Self::HeavyGunner
            | Self::VanguardMelee => (telos_roster::BASE_ITEM_VIBROSWORD, 1),
            Self::Rifleman | Self::Skirmisher | Self::DroidMaster | Self::RidgeMarksman => {
                (telos_roster::BASE_ITEM_VIBROBLADE, 1)
            }
            Self::CombatDroid => (u32::MAX, 1),
        }
    }

    /// Priority weight when selecting which unengaged merc sprints to a nearby parked swoop bike (`0.0` = never).
    #[inline]
    pub fn swoop_mount_priority(self) -> f32 {
        match self {
            Self::Skirmisher => 1.35,
            Self::CampElite => 1.25,
            Self::Rifleman => 1.15,
            Self::SquadLeader => 0.90,
            Self::VanguardMelee => 0.85,
            Self::HeavyGunner => 0.70,
            // Bosses, quest-scripted criminals, Droid Master, droids, and ridge snipers stay grounded!
            Self::DroidMaster
            | Self::CombatDroid
            | Self::TsfBountyCriminal
            | Self::RidgeMarksman
            | Self::MercenaryLeader => 0.0,
        }
    }

    /// Maps this KOTOR II Telos mercenary role onto the portable Tier-2 durability scaling tier.
    #[inline]
    pub const fn scaling_tier(self) -> EnemyScalingTier {
        match self {
            Self::MercenaryLeader | Self::TsfBountyCriminal | Self::DroidMaster => {
                EnemyScalingTier::Boss
            }
            Self::CampElite
            | Self::SquadLeader
            | Self::VanguardMelee
            | Self::HeavyGunner
            | Self::RidgeMarksman => EnemyScalingTier::Elite,
            Self::Rifleman | Self::Skirmisher | Self::CombatDroid => EnemyScalingTier::Standard,
        }
    }

    /// Maps this KOTOR II Telos mercenary role onto the portable Tier-2 squad pressure role.
    #[inline]
    pub const fn pressure_role(self) -> SquadPressureRole {
        match self {
            Self::VanguardMelee => SquadPressureRole::VanguardStagger,
            Self::SquadLeader | Self::RidgeMarksman | Self::DroidMaster => {
                SquadPressureRole::GrenadeFlush
            }
            Self::MercenaryLeader | Self::TsfBountyCriminal => SquadPressureRole::CommandAnchor,
            Self::Rifleman | Self::HeavyGunner | Self::Skirmisher | Self::CampElite | Self::CombatDroid => {
                SquadPressureRole::FlankSuppress
            }
        }
    }

    /// Optional baseline hardened mini-boss / boss combat tuning profile before post-Peragus HP scaling.
    pub fn boss_tuning(self) -> Option<BossEncounterTuning> {
        match self {
            Self::MercenaryLeader => Some(BossEncounterTuning::mercenary_leader()),
            Self::TsfBountyCriminal => Some(BossEncounterTuning::tsf_bounty_criminal()),
            Self::CampElite => Some(BossEncounterTuning::camp_elite()),
            Self::DroidMaster => Some(BossEncounterTuning::droid_master()),
            _ => None,
        }
    }

    /// Resolves the live post-Peragus HP-scaled [`BossEncounterTuning`] for `encounter_level`:
    /// - `encounter_level <= 5` (Peragus): preserves `1.00x` HP (baseline boss tuning only, `None` for non-bosses).
    /// - `encounter_level >= 6` (Telos Surface & Post-Telos Four Worlds): scales bosses & elites via
    ///   [`post_peragus_hp_scale`] so `telos_runtime.rs` boosts HP live against 3-layer form stacking.
    pub fn scaled_boss_tuning(self, encounter_level: u8) -> Option<BossEncounterTuning> {
        let tier = self.scaling_tier();
        if let Some(base) = self.boss_tuning() {
            return Some(base.with_post_peragus_scale(encounter_level, tier));
        }
        if tier == EnemyScalingTier::Elite {
            let mult = post_peragus_hp_scale(encounter_level, tier);
            return BossEncounterTuning::post_peragus_elite_hp_only(mult);
        }
        None
    }
}

/// Fair, formidable boss / mini-boss stat & behavior modifiers for iconic Telos Surface encounters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossEncounterTuning {
    /// Multiplier applied over baseline enemy HP (`1.0` = unchanged).
    pub hp_scale_mult: f32,
    /// Bonus Armor Class (grit/military armor mastery).
    pub ac_bonus: i32,
    /// Bonus Attack Roll modifier.
    pub attack_bonus: i32,
    /// Outgoing damage multiplier (`1.0` = baseline).
    pub damage_mult: f32,
    /// Bonus to Fortitude/Reflex/Will saves against Force powers (still 100% interruptible!).
    pub save_bonus: i32,
    /// Personal energy shield absorb HP.
    pub energy_shield_hp: i32,
    /// Burst cooldown multiplier (`< 1.0` = faster, deadlier volleys).
    pub burst_cadence_mult: f32,
    /// Expanded CQC aggression (closes aggressively with Vibrosword once inside mid-close range).
    pub aggressive_cqc: bool,
    /// HP fraction (`0.0..1.0`) triggering Phase-2 Veteran Surge (`0.0` = single-phase).
    pub enrage_hp_ratio: f32,
}

impl BossEncounterTuning {
    /// Applies [`post_peragus_hp_scale`] onto `self.hp_scale_mult` while keeping all non-HP modifiers intact.
    pub fn with_post_peragus_scale(mut self, encounter_level: u8, tier: EnemyScalingTier) -> Self {
        let scale = post_peragus_hp_scale(encounter_level, tier);
        self.hp_scale_mult *= scale;
        self
    }

    /// Creates a pure HP-only post-Peragus elite tuning envelope (`None` when `hp_scale_mult <= 1.0001`
    /// so Peragus Lv `<= 5` units remain untouched).
    pub fn post_peragus_elite_hp_only(hp_scale_mult: f32) -> Option<Self> {
        if !hp_scale_mult.is_finite() || hp_scale_mult <= 1.0001 {
            return None;
        }
        Some(Self {
            hp_scale_mult,
            ac_bonus: 0,
            attack_bonus: 0,
            damage_mult: 1.0,
            save_bonus: 0,
            energy_shield_hp: 0,
            burst_cadence_mult: 1.0,
            aggressive_cqc: false,
            enrage_hp_ratio: 0.0,
        })
    }

    /// Iconic Telos Mercenary Leader (`233_mercc`) -- terrifying, unforgettable boss-tier commander!
    pub const fn mercenary_leader() -> Self {
        Self {
            hp_scale_mult: 2.85,
            ac_bonus: 5,
            attack_bonus: 5,
            damage_mult: 1.40,
            save_bonus: 4,
            energy_shield_hp: 120,
            burst_cadence_mult: 0.72,
            aggressive_cqc: true,
            enrage_hp_ratio: 0.50,
        }
    }

    /// Escaped TSF Bounty Criminals (`rod_killer`, `dev_killer`, etc.) -- SUPER TOUGH hardened mini-bosses!
    pub const fn tsf_bounty_criminal() -> Self {
        Self {
            hp_scale_mult: 2.15,
            ac_bonus: 4,
            attack_bonus: 4,
            damage_mult: 1.30,
            save_bonus: 3,
            energy_shield_hp: 75,
            burst_cadence_mult: 0.80,
            aggressive_cqc: true,
            enrage_hp_ratio: 0.45,
        }
    }

    /// Alerted Encampment Elites (`233_merc01a..03a`, `231_merce*`) -- veteran military elites.
    pub const fn camp_elite() -> Self {
        Self {
            hp_scale_mult: 1.55,
            ac_bonus: 2,
            attack_bonus: 2,
            damage_mult: 1.18,
            save_bonus: 2,
            energy_shield_hp: 45,
            burst_cadence_mult: 0.88,
            aggressive_cqc: false,
            enrage_hp_ratio: 0.0,
        }
    }

    /// Droid Master Lady (`233_mercdm`) -- tactical rear-line robotics officer.
    pub const fn droid_master() -> Self {
        Self {
            hp_scale_mult: 1.65,
            ac_bonus: 2,
            attack_bonus: 3,
            damage_mult: 1.15,
            save_bonus: 3,
            energy_shield_hp: 80,
            burst_cadence_mult: 0.92,
            aggressive_cqc: false,
            enrage_hp_ratio: 0.0,
        }
    }
}

/// Returns `true` if a creature is 100% quest-safe and eligible to mount a parked swoop bike.
///
/// Explicitly excludes `rod_killer`/`dev_killer` (`k_killers_death`), Mercenary Leader, Droid Master,
/// war droids, sentry droids, ridge snipers, and companions per `@scout` #23.
pub fn is_swoop_mount_eligible_actor(tag: &str, resref: &str, role: MercCombatRole) -> bool {
    if role.swoop_mount_priority() <= 0.0 {
        return false;
    }
    let tag_lo = tag.trim().to_ascii_lowercase();
    let res_lo = resref.trim().to_ascii_lowercase();
    if telos_roster::SWOOP_EXCLUDED_TAGS
        .iter()
        .any(|ex| tag_lo.contains(ex) || res_lo.contains(ex))
    {
        return false;
    }
    true
}

/// Classifies a live hostile creature in `231tel` / `233tel` into a [`MercCombatRole`].
///
/// Returns `None` for beasts (Cannoks), stationary turrets, cutscene droids, plot-invulnerable
/// dialogue NPCs, or excluded party/civilian actors so quest progression stays 100% untouched.
#[allow(clippy::too_many_arguments)]
pub fn classify_telos_mercenary(
    tag: &str,
    name: &str,
    is_humanoid: bool,
    is_droid: bool,
    is_beast: bool,
    is_turret: bool,
    is_plot: bool,
    primary_base_item: u32,
    offhand_base_item: Option<u32>,
) -> Option<MercCombatRole> {
    if is_beast || is_turret || is_plot {
        return None;
    }
    let tag_lo = tag.trim().to_ascii_lowercase();
    let name_lo = name.trim().to_ascii_lowercase();
    let hay = format!("{tag_lo} {name_lo}");
    if telos_roster::EXCLUDED_NON_MERC_TOKENS
        .iter()
        .any(|tok| hay.contains(tok))
    {
        return None;
    }

    // Allied military combat droids controlled by the Droid Master (`233_warbot`, `233_warbot2`).
    if is_droid {
        if telos_roster::TAG_WAR_DROIDS
            .iter()
            .any(|tok| tag_lo.contains(tok) || name_lo.contains("war droid") || name_lo.contains("warbot"))
        {
            return Some(MercCombatRole::CombatDroid);
        }
        return None;
    }

    if !is_humanoid {
        return None;
    }

    // Iconic named/tagged encounter roles first (exact `@scout` #23 + `#20` matches).
    if telos_roster::TAG_MERC_LEADER
        .iter()
        .any(|tok| tag_lo == *tok || tag_lo.contains(tok))
        || name_lo.contains("mercenary leader")
        || name_lo.contains("merc leader")
    {
        return Some(MercCombatRole::MercenaryLeader);
    }
    if telos_roster::TAG_DROID_MASTER
        .iter()
        .any(|tok| tag_lo == *tok || tag_lo.contains(tok))
        || name_lo.contains("droid master")
    {
        return Some(MercCombatRole::DroidMaster);
    }
    if telos_roster::TAG_TSF_CRIMINALS
        .iter()
        .any(|tok| tag_lo.contains(tok) || name_lo.contains(tok))
        || name_lo.contains("bounty")
    {
        return Some(MercCombatRole::TsfBountyCriminal);
    }

    let is_camp_elite = matches!(
        tag_lo.as_str(),
        "233_merc01a"
            | "233_merc02a"
            | "233_merc03a"
            | "231_merc01a"
            | "231_merc02a"
            | "231_merc03a"
            | "233_merce01"
            | "233_merce02"
    ) || name_lo.contains("elite");
    if is_camp_elite {
        return Some(MercCombatRole::CampElite);
    }

    let is_officer = telos_roster::ELITE_OR_OFFICER_TOKENS
        .iter()
        .any(|tok| hay.contains(tok));
    let is_heavy = matches!(primary_base_item, 23 | 24) || hay.contains("heavy") || hay.contains("repeat");
    let is_rifle = matches!(primary_base_item, 18..=22 | 77);
    let is_pistol = matches!(primary_base_item, 12..=17)
        || offhand_base_item.is_some_and(|b| matches!(b, 12..=17));
    let is_melee = matches!(primary_base_item, 0..=10 | 78..=84 | 93);

    if is_officer && (is_rifle || is_pistol || is_heavy) {
        return Some(MercCombatRole::SquadLeader);
    }
    if is_heavy {
        return Some(MercCombatRole::HeavyGunner);
    }
    if is_rifle {
        return Some(MercCombatRole::Rifleman);
    }
    if is_pistol {
        return Some(MercCombatRole::Skirmisher);
    }
    if is_melee {
        return Some(MercCombatRole::VanguardMelee);
    }

    if telos_roster::MERC_TAG_TOKENS.iter().any(|tok| hay.contains(tok)) {
        return Some(if is_officer {
            MercCombatRole::SquadLeader
        } else {
            MercCombatRole::Rifleman
        });
    }
    None
}

// ============================================================================
// 2. Configuration & Escalation Input Types (Sentry Droids & Minefield Hazards)
// ============================================================================

/// Live snapshot of a patrolling sentry droid (`231_D_SentryCut`, `231_D_SentryB`, `233_D_SentryD`).
#[derive(Clone, Debug)]
pub struct SentryDroidSnapshot {
    pub sim_id: u32,
    pub tag: String,
    pub pos: Vec3,
    pub alive: bool,
    /// True ONLY once vanilla triggers (`tr_hint_mercs`, `tr_hint_sentry`) or spawn faction set `HOSTILE (1)`.
    pub is_faction_hostile: bool,
    pub home_group: MercGroupId,
    /// True if currently locked in a scripted cutscene beat.
    pub is_cutscene_only: bool,
}

/// FSM state of one patrolling sentry droid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SentryAlertState {
    Patrolling,
    ReturningToReport {
        home_group: MercGroupId,
        spotted_party_pos: Vec3,
        rally_pos: Vec3,
    },
    ReportedAlarm,
    DestroyedBeforeReport,
}

/// Per-sentry output directive emitted by [`TelosMercTacticsController::tick_campaign`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SentryDroidDirective {
    pub sim_id: u32,
    pub state: SentryAlertState,
    pub move_target: Option<Vec3>,
    pub move_speed_mps: f32,
    /// True strictly on the frame the sentry survives back to its merc group and sounds the 3-group alarm!
    pub alarm_triggered_this_tick: bool,
}

/// One active mine placed in the uphill minefield ambush (shooters strictly stay clear of active mines!).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MineHazard {
    pub id: u32,
    pub pos: Vec3,
    /// Detonation trigger radius (m); mercs maintain `trigger_radius_m + mine_safety_margin_m` clearance.
    pub trigger_radius_m: f32,
    pub active: bool,
}

/// Uphill minefield high-ground defensive ridge configuration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MinefieldRidgeZone {
    /// Minimum Z elevation of the upper defensive ridge (m). Shooters refuse to descend below this
    /// while the party is still below the ridge fighting through the mines!
    pub ridge_min_z: f32,
    /// Active mines on the uphill slope that ridge shooters explicitly avoid stepping onto.
    pub mines: Vec<MineHazard>,
}

/// Tactical overdrive / shield-boost order issued by the Droid Master (`233_mercdm`) to her living droids.
#[derive(Clone, Debug, PartialEq)]
pub struct DroidMasterBuffOrder {
    pub master_sim_id: u32,
    pub target_droid_ids: Vec<u32>,
    pub focus_target_id: u32,
    pub attack_bonus: i32,
    pub shield_recharge_hp: i32,
    pub speed_mult: f32,
    pub duration_s: f32,
}

/// Live escalation status across `231tel` / `233tel` returned every tick for HUD/VFX/sim sync.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CampaignAlertStatus {
    /// True once a sentry droid escaped back to its merc group, putting ALL 3 patrol groups into Search & Hunt!
    pub patrol_search_hunt_active: bool,
    /// True once forward patrol groups have been hit and the Droid Master / Criminals / Minefield tighten.
    pub blockades_prepared: bool,
    /// True once the main Mercenary Encampment (`233tel`) is on full combat alert with elites + Leader ready.
    pub camp_full_alert: bool,
    /// True while the Mercenary Leader (`233_mercc`) is alive and un-stunned, buffing nearby elites.
    pub leader_command_aura_active: bool,
    /// True once the Mercenary Leader drops below 50% HP and enters Phase-2 Veteran Surge.
    pub leader_phase_two_active: bool,
    /// True while the Droid Master (`233_mercdm`) is alive and un-stunned, empowering her war droids.
    pub droid_master_overdrive_active: bool,
    /// True when the squad has escalated into coordinated anti-turtle flank-and-flush pressure.
    pub anti_turtle_flush_active: bool,
}

/// Tunable tactical parameters for Telos Surface military fireteams & escalating blockades.
#[derive(Clone, Debug, PartialEq)]
pub struct TelosMercConfig {
    pub optimal_rifle_min_m: f32,
    pub optimal_rifle_ideal_m: f32,
    pub optimal_rifle_max_m: f32,
    pub crossfire_min_spread_deg: f32,
    pub crossfire_max_spread_deg: f32,
    pub min_squadmate_spacing_m: f32,
    pub flank_commit_s: f32,
    pub flank_arrival_deadzone_m: f32,
    pub party_shift_replan_m: f32,
    pub max_engagement_range_m: f32,
    pub kite_trigger_dist_m: f32,
    pub kite_safe_exit_dist_m: f32,
    pub kite_step_probe_m: f32,
    pub kite_min_gain_m: f32,
    pub kite_commit_s: f32,
    pub cqc_swap_dist_m: f32,
    pub cqc_cornered_swap_dist_m: f32,
    pub ranged_restore_dist_m: f32,
    pub weapon_swap_cooldown_s: f32,
    pub melee_min_commit_s: f32,
    pub swoop_unengaged_threat_min_m: f32,
    pub swoop_abort_threat_dist_m: f32,
    pub swoop_mount_detect_range_m: f32,
    pub swoop_mount_trigger_dist_m: f32,
    pub swoop_bike_threat_clearance_m: f32,
    pub swoop_max_concurrent_riders: usize,
    pub swoop_remount_cooldown_s: f32,
    pub swoop_dismount_recovery_s: f32,
    pub swoop_mount_reject_cooldown_s: f32,
    /// Sight range (m) at which a sentry droid spots the party and sprints back to alert its merc group.
    pub sentry_detect_range_m: f32,
    /// Distance (m) from a living parent-group merc at which a returning sentry droid triggers the 3-group alarm.
    pub sentry_report_radius_m: f32,
    /// Speed (m/s) of a fleeing sentry droid racing back to warn the mercs.
    pub sentry_retreat_speed_mps: f32,
    /// Cooldown (s) between Droid Master (`233_mercdm`) droid overdrive/shield boost orders.
    pub droid_master_buff_cooldown_s: f32,
    /// Extra safety buffer (m) ridge shooters keep away from active mine trigger radii.
    pub mine_safety_margin_m: f32,
    pub max_simultaneous_ranged_bursts: usize,
    pub max_simultaneous_melee_attackers: usize,
    pub callout_merc_cooldown_s: f32,
    pub callout_squad_cooldown_s: f32,
    pub max_step_z_delta_m: f32,
    /// Optional offshore Y cutoff rejecting deep ocean beyond shallow wading bay (`231tel`: `Some(325.5)`).
    pub offshore_deep_water_min_y: Option<f32>,
    /// Optional absolute Z floor below which terrain is treated as unwalkable deep water (disabled by default
    /// for `231tel` because inland Camp #2 sits at `Z=93.3` below coastal bay `Z=94.12`!).
    pub deep_water_floor_z: Option<f32>,
    pub actor_radius_m: f32,
    pub eye_height_m: f32,
}

impl Default for TelosMercConfig {
    fn default() -> Self {
        Self {
            optimal_rifle_min_m: 8.0,
            optimal_rifle_ideal_m: 12.0,
            optimal_rifle_max_m: 16.0,
            crossfire_min_spread_deg: 60.0,
            crossfire_max_spread_deg: 140.0,
            min_squadmate_spacing_m: 2.6,
            flank_commit_s: 2.8,
            flank_arrival_deadzone_m: 1.5,
            party_shift_replan_m: 4.2,
            max_engagement_range_m: 34.0,
            kite_trigger_dist_m: 6.8,
            kite_safe_exit_dist_m: 8.6,
            kite_step_probe_m: 3.8,
            kite_min_gain_m: 1.15,
            kite_commit_s: 1.35,
            cqc_swap_dist_m: 3.3,
            cqc_cornered_swap_dist_m: 4.6,
            ranged_restore_dist_m: 7.4,
            weapon_swap_cooldown_s: 3.5,
            melee_min_commit_s: 2.0,
            swoop_unengaged_threat_min_m: 5.0,
            swoop_abort_threat_dist_m: 4.5,
            swoop_mount_detect_range_m: 14.0,
            swoop_mount_trigger_dist_m: 2.2,
            swoop_bike_threat_clearance_m: 3.5,
            swoop_max_concurrent_riders: 3,
            swoop_remount_cooldown_s: 12.0,
            swoop_dismount_recovery_s: 0.6,
            swoop_mount_reject_cooldown_s: 4.0,
            sentry_detect_range_m: 16.5,
            sentry_report_radius_m: 6.0,
            sentry_retreat_speed_mps: 5.0,
            droid_master_buff_cooldown_s: 7.5,
            mine_safety_margin_m: 1.25,
            max_simultaneous_ranged_bursts: 3,
            max_simultaneous_melee_attackers: 2,
            callout_merc_cooldown_s: 6.5,
            callout_squad_cooldown_s: 3.2,
            max_step_z_delta_m: 1.35,
            offshore_deep_water_min_y: Some(telos_roster::TEL231_DEEP_OCEAN_MIN_Y),
            deep_water_floor_z: None,
            actor_radius_m: 0.42,
            eye_height_m: 1.45,
        }
    }
}

// ============================================================================
// 3. Walkmesh & Line-of-Sight Abstraction (+ Real Engine Adapters)
// ============================================================================

/// Terrain walkability, direct path clearance, and firing-lane line-of-sight interface.
pub trait TacticalWalkmesh {
    /// Returns `Some(ground_z)` if `(x, y)` lies on a walkable, non-cliff, non-deep-water surface
    /// within safe vertical reach of `ref_z`.
    fn sample_walkable(&self, x: f32, y: f32, ref_z: f32) -> Option<f32>;

    /// Returns `true` if a creature of radius `actor_radius` can move cleanly along `from -> to`
    /// without hitting cliffs, void edges, deep water, closed doors, or solid props.
    fn is_direct_path_clear(&self, from: Vec3, to: Vec3, actor_radius: f32) -> bool;

    /// Returns `true` if `from_eye -> to_eye` has an unobstructed sightline for blaster fire.
    fn has_clear_los(&self, from_eye: Vec3, to_eye: Vec3) -> bool;
}

/// Real engine adapter bridging `&tsl_walkmesh::Area` (from `tsl-sim` / `Area::load`) onto [`TacticalWalkmesh`].
pub struct AreaWalkmeshAdapter<'a> {
    pub area: &'a tsl_walkmesh::Area,
    /// Optional offshore deep-ocean Y cutoff (`231tel`: `Some(325.5)`).
    pub offshore_deep_water_min_y: Option<f32>,
    /// Optional Z floor below which terrain is deep water.
    pub deep_water_floor_z: Option<f32>,
    /// `surfacemat.2da` material IDs treated as unwalkable deep water (note: `mat 13` is walkable shallows!).
    pub deep_water_materials: &'a [u32],
    pub max_step_z_delta: f32,
}

impl<'a> AreaWalkmeshAdapter<'a> {
    pub fn new(area: &'a tsl_walkmesh::Area) -> Self {
        Self {
            area,
            offshore_deep_water_min_y: Some(telos_roster::TEL231_DEEP_OCEAN_MIN_Y),
            deep_water_floor_z: None,
            deep_water_materials: &[],
            max_step_z_delta: 1.35,
        }
    }

    pub fn with_deep_water(
        mut self,
        offshore_min_y: Option<f32>,
        floor_z: Option<f32>,
        materials: &'a [u32],
    ) -> Self {
        self.offshore_deep_water_min_y = offshore_min_y;
        self.deep_water_floor_z = floor_z;
        self.deep_water_materials = materials;
        self
    }

    fn face_walkable(&self, p: [f32; 3], ref_z: f32) -> Option<f32> {
        if let Some(max_y) = self.offshore_deep_water_min_y
            && p[1] > max_y
        {
            return None;
        }
        let (height, found) = tsl_walkmesh::compute_height(self.area, p, true, None).ok()?;
        let room_idx = found.room?;
        if !height.is_finite() || (height - ref_z).abs() > self.max_step_z_delta {
            return None;
        }
        if let Some(floor_z) = self.deep_water_floor_z
            && height < floor_z
        {
            return None;
        }
        if let Some(room) = self.area.rooms.get(room_idx)
            && let Some(wm) = room.walkmesh.as_ref()
            && let Some(&mat) = wm.materials.get(found.face as usize)
        {
            if self.area.materials.walk(mat) == 0 || self.deep_water_materials.contains(&mat) {
                return None;
            }
        }
        Some(height)
    }
}

impl TacticalWalkmesh for AreaWalkmeshAdapter<'_> {
    fn sample_walkable(&self, x: f32, y: f32, ref_z: f32) -> Option<f32> {
        self.face_walkable([x, y, ref_z + 0.5], ref_z)
    }

    fn is_direct_path_clear(&self, from: Vec3, to: Vec3, actor_radius: f32) -> bool {
        let delta = (to - from).truncate();
        let dist = delta.length();
        if !dist.is_finite() {
            return false;
        }
        if dist < 1e-3 {
            return self.sample_walkable(to.x, to.y, from.z).is_some();
        }
        let dir = delta / dist;
        let side = Vec2::new(-dir.y, dir.x) * actor_radius.max(0.25);
        let step_len = (actor_radius * 1.15).clamp(0.35, 0.75);
        let steps = ((dist / step_len).ceil() as usize).clamp(1, 32);
        let mut prev_z = from.z;
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let xy = from.truncate() + delta * t;
            let Some(center_z) = self.sample_walkable(xy.x, xy.y, prev_z) else {
                return false;
            };
            if self.sample_walkable(xy.x + side.x, xy.y + side.y, center_z).is_none()
                || self.sample_walkable(xy.x - side.x, xy.y - side.y, center_z).is_none()
            {
                return false;
            }
            prev_z = center_z;
        }
        true
    }

    fn has_clear_los(&self, from_eye: Vec3, to_eye: Vec3) -> bool {
        tsl_walkmesh::clear_line_of_sight(
            self.area,
            [from_eye.x, from_eye.y, from_eye.z],
            [to_eye.x, to_eye.y, to_eye.z],
            true,
            None,
        )
        .ok()
        .is_some_and(|(clear, _)| clear)
    }
}

/// Real engine adapter bridging Redeemed Action Combat's [`TslWalkmeshClamp`], closed door slabs,
/// and solid placeables onto [`TacticalWalkmesh`].
pub struct ClampWalkmeshAdapter<'a> {
    pub clamp: &'a TslWalkmeshClamp,
    pub closed_doors: &'a [ClosedDoorObb],
    pub solid_obstacles: &'a [SimSolidObstacle],
    pub offshore_deep_water_min_y: Option<f32>,
    pub deep_water_floor_z: Option<f32>,
    pub max_step_z_delta: f32,
}

impl<'a> ClampWalkmeshAdapter<'a> {
    pub fn new(
        clamp: &'a TslWalkmeshClamp,
        closed_doors: &'a [ClosedDoorObb],
        solid_obstacles: &'a [SimSolidObstacle],
    ) -> Self {
        Self {
            clamp,
            closed_doors,
            solid_obstacles,
            offshore_deep_water_min_y: Some(telos_roster::TEL231_DEEP_OCEAN_MIN_Y),
            deep_water_floor_z: None,
            max_step_z_delta: 1.35,
        }
    }

    pub fn with_deep_water(mut self, offshore_min_y: Option<f32>, floor_z: Option<f32>) -> Self {
        self.offshore_deep_water_min_y = offshore_min_y;
        self.deep_water_floor_z = floor_z;
        self
    }

    fn blocked_by_closed_door(&self, xy: Vec2, z: f32, radius: f32) -> bool {
        for d in self.closed_doors {
            if !d.is_valid() {
                continue;
            }
            let (z0, z1) = d.world_z_bounds();
            if z + 1.8 < z0 || z > z1 + 0.25 {
                continue;
            }
            let lp = d.world_to_local_xy(xy);
            if lp.x >= d.local_min[0] - radius
                && lp.x <= d.local_max[0] + radius
                && lp.y >= d.local_min[1] - radius
                && lp.y <= d.local_max[1] + radius
            {
                return true;
            }
        }
        false
    }

    fn blocked_by_obstacle(&self, xy: Vec2, z: f32, radius: f32) -> bool {
        for obs in self.solid_obstacles {
            if z + 1.8 < obs.min[2] || z > obs.max[2] + 0.25 {
                continue;
            }
            if xy.x < obs.min[0] - radius
                || xy.x > obs.max[0] + radius
                || xy.y < obs.min[1] - radius
                || xy.y > obs.max[1] + radius
            {
                continue;
            }
            for &(a, b, c) in &obs.tris {
                if point_in_or_near_tri_2d(xy, Vec2::from(a), Vec2::from(b), Vec2::from(c), radius) {
                    return true;
                }
            }
        }
        false
    }
}

impl TacticalWalkmesh for ClampWalkmeshAdapter<'_> {
    fn sample_walkable(&self, x: f32, y: f32, ref_z: f32) -> Option<f32> {
        if let Some(max_y) = self.offshore_deep_water_min_y
            && y > max_y
        {
            return None;
        }
        let z = self.clamp.ground_height_near(x, y, ref_z, self.max_step_z_delta)?;
        if !z.is_finite() || (z - ref_z).abs() > self.max_step_z_delta {
            return None;
        }
        if let Some(floor_z) = self.deep_water_floor_z
            && z < floor_z
        {
            return None;
        }
        let xy = Vec2::new(x, y);
        if self.blocked_by_closed_door(xy, z, 0.35) || self.blocked_by_obstacle(xy, z, 0.35) {
            return None;
        }
        Some(z)
    }

    fn is_direct_path_clear(&self, from: Vec3, to: Vec3, actor_radius: f32) -> bool {
        let delta = to - from;
        let flat_dist = delta.truncate().length();
        if !flat_dist.is_finite() {
            return false;
        }
        if flat_dist < 1e-3 {
            return self.sample_walkable(to.x, to.y, from.z).is_some();
        }
        let steps = ((flat_dist / 0.65).ceil() as usize).clamp(1, 24);
        let mut cur = from;
        for s in 1..=steps {
            let next_target = from.lerp(to, s as f32 / steps as f32);
            let step_delta = Vec3::new(next_target.x - cur.x, next_target.y - cur.y, 0.0);
            let res = self.clamp.clamp_move(cur, step_delta, actor_radius);
            if res.hit_wall {
                return false;
            }
            let Some(gz) = self.sample_walkable(res.position.x, res.position.y, cur.z) else {
                return false;
            };
            cur = Vec3::new(res.position.x, res.position.y, gz);
        }
        true
    }

    fn has_clear_los(&self, from_eye: Vec3, to_eye: Vec3) -> bool {
        let dist = from_eye.distance(to_eye);
        if !dist.is_finite() || dist < 0.25 {
            return true;
        }
        let steps = ((dist / 0.85).ceil() as usize).clamp(1, 32);
        for s in 1..steps {
            let p = from_eye.lerp(to_eye, s as f32 / steps as f32);
            if self.blocked_by_closed_door(p.truncate(), p.z - 1.2, 0.12) {
                return false;
            }
            if let Some(gz) = self.clamp.ground_height(p.x, p.y)
                && gz > p.z + 0.15
            {
                return false;
            }
        }
        true
    }
}

fn point_in_or_near_tri_2d(p: Vec2, a: Vec2, b: Vec2, c: Vec2, r: f32) -> bool {
    let v0 = c - a;
    let v1 = b - a;
    let v2 = p - a;
    let dot00 = v0.dot(v0);
    let dot01 = v0.dot(v1);
    let dot02 = v0.dot(v2);
    let dot11 = v1.dot(v1);
    let dot12 = v1.dot(v2);
    let denom = dot00 * dot11 - dot01 * dot01;
    if denom.abs() > 1e-8 {
        let inv = 1.0 / denom;
        let u = (dot11 * dot02 - dot01 * dot12) * inv;
        let v = (dot00 * dot12 - dot01 * dot02) * inv;
        if u >= 0.0 && v >= 0.0 && (u + v) <= 1.0 {
            return true;
        }
    }
    let r2 = r * r;
    seg_dist_sq_2d(p, a, b) <= r2 || seg_dist_sq_2d(p, b, c) <= r2 || seg_dist_sq_2d(p, c, a) <= r2
}

fn seg_dist_sq_2d(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-8 {
        return p.distance_squared(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance_squared(a + ab * t)
}

// ============================================================================
// 4. Opportunistic Swoop Bike Mount Handoff Contract (1:1 with swoop_driveby.rs)
// ============================================================================

/// Read-only view of an unclaimed parked swoop bike (1:1 with `swoop_driveby::ParkedSwoopRef`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParkedSwoopSlot {
    pub bike_index: usize,
    pub placeable_inst: Option<usize>,
    pub position: Vec3,
    pub facing: f32,
}

/// Emitted when an unengaged mercenary reaches an available parked swoop bike and requests mounting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoopMountRequest {
    pub sim_id: u32,
    pub creature_inst: usize,
    pub bike_index: usize,
    pub creature_pos: Vec3,
}

/// Decoupled mount-handoff bridge matching `swoop_driveby::SwoopDrivebyState` (board #11 / #14).
pub trait SwoopMountBridge {
    fn available_parked_swoops(&self) -> Vec<ParkedSwoopSlot>;
    fn is_creature_mounted(&self, sim_id: u32) -> bool;
    fn try_request_mount(
        &mut self,
        sim_id: u32,
        creature_inst: usize,
        bike_index: usize,
        creature_pos: Vec3,
    ) -> bool;
}

/// No-op swoop bridge for encounters/tests without parked swoop bikes.
#[derive(Clone, Copy, Debug, Default)]
pub struct NullSwoopBridge;

impl SwoopMountBridge for NullSwoopBridge {
    fn available_parked_swoops(&self) -> Vec<ParkedSwoopSlot> {
        Vec::new()
    }
    fn is_creature_mounted(&self, _sim_id: u32) -> bool {
        false
    }
    fn try_request_mount(&mut self, _sim_id: u32, _creature_inst: usize, _bike_index: usize, _creature_pos: Vec3) -> bool {
        false
    }
}

// ============================================================================
// 5. Dynamic Weapon Swap: Loadout, Visual Equip, & Mechanical Sim/Combat Sync
// ============================================================================

/// Which weapon kit a mercenary currently wields in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActiveWeaponMode {
    Ranged,
    Melee,
}

/// Complete ranged + close-range melee sidearm loadout for a Telos mercenary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MercWeaponLoadout {
    pub ranged_base_item: u32,
    pub ranged_model_var: u8,
    pub ranged_item_id: Option<u32>,
    pub ranged_offhand: Option<(u32, u8, Option<u32>)>,
    pub melee_base_item: u32,
    pub melee_model_var: u8,
    pub melee_item_id: Option<u32>,
    pub body_base_item: Option<u32>,
    pub appearance_row: usize,
    pub gender: u8,
    pub unarmed_style: bool,
}

impl MercWeaponLoadout {
    pub fn for_role(role: MercCombatRole, primary_base_item: u32, primary_var: u8) -> Self {
        let (melee_base, melee_var) = role.default_melee_sidearm();
        let is_ranged_item = matches!(primary_base_item, 12..=24 | 77);
        let (ranged_base, ranged_var, actual_melee_base, actual_melee_var) = if is_ranged_item {
            (primary_base_item, primary_var.max(1), melee_base, melee_var)
        } else if role == MercCombatRole::VanguardMelee {
            (u32::MAX, 1, primary_base_item, primary_var.max(1))
        } else if role == MercCombatRole::CombatDroid {
            (telos_roster::BASE_ITEM_BLASTER_CARBINE, 1, u32::MAX, 1)
        } else {
            (telos_roster::BASE_ITEM_BLASTER_RIFLE, 1, melee_base, melee_var)
        };
        Self {
            ranged_base_item: ranged_base,
            ranged_model_var: ranged_var,
            ranged_item_id: None,
            ranged_offhand: None,
            melee_base_item: actual_melee_base,
            melee_model_var: actual_melee_var,
            melee_item_id: None,
            body_base_item: None,
            appearance_row: 0,
            gender: 0,
            unarmed_style: false,
        }
    }

    /// Reads an authentic loadout directly from a live `tsl-sim` creature, automatically binding any
    /// real melee sidearm already in its inventory or weapon set 2 (`0x40000`).
    pub fn from_sim_creature(creature: &tsl_world::Creature, role: MercCombatRole) -> Self {
        let slot_item = |mask: u32| {
            creature
                .equipment
                .iter()
                .find(|(m, _)| *m == mask)
                .map(|(_, it)| it)
        };
        let right = slot_item(telos_roster::SLOT_RIGHT_HAND);
        let left = slot_item(telos_roster::SLOT_LEFT_HAND);
        let right2 = slot_item(telos_roster::SLOT_RIGHT_HAND_SET2);
        let body = slot_item(telos_roster::SLOT_BODY);

        let is_ranged_base = |b: u32| matches!(b, 12..=24 | 77);
        let is_melee_base = |b: u32| matches!(b, 0..=10 | 78..=84 | 93);

        let (def_melee_base, def_melee_var) = role.default_melee_sidearm();
        let mut ranged_base_item = u32::MAX;
        let mut ranged_model_var = 1u8;
        let mut ranged_item_id = None;
        let mut ranged_offhand = None;
        let mut melee_base_item = def_melee_base;
        let mut melee_model_var = def_melee_var;
        let mut melee_item_id = None;

        if let Some(r) = right {
            if is_ranged_base(r.base_item) {
                ranged_base_item = r.base_item;
                ranged_model_var = r.model_variation.max(1);
                ranged_item_id = Some(r.object.id.0);
            } else if is_melee_base(r.base_item) {
                melee_base_item = r.base_item;
                melee_model_var = r.model_variation.max(1);
                melee_item_id = Some(r.object.id.0);
            }
        }
        if let Some(l) = left
            && is_ranged_base(l.base_item)
        {
            ranged_offhand = Some((l.base_item, l.model_variation.max(1), Some(l.object.id.0)));
        }

        for it in right2.into_iter().chain(creature.inventory.iter()) {
            if melee_item_id.is_none() && is_melee_base(it.base_item) {
                melee_base_item = it.base_item;
                melee_model_var = it.model_variation.max(1);
                melee_item_id = Some(it.object.id.0);
            }
            if ranged_item_id.is_none() && is_ranged_base(it.base_item) {
                ranged_base_item = it.base_item;
                ranged_model_var = it.model_variation.max(1);
                ranged_item_id = Some(it.object.id.0);
            }
        }

        Self {
            ranged_base_item,
            ranged_model_var,
            ranged_item_id,
            ranged_offhand,
            melee_base_item,
            melee_model_var,
            melee_item_id,
            body_base_item: body.map(|b| b.base_item),
            appearance_row: creature.stats.appearance_type as usize,
            gender: creature.stats.gender,
            unarmed_style: creature.stats.rules.feats.contains(&207),
        }
    }

    #[inline]
    pub fn has_ranged(&self) -> bool {
        matches!(self.ranged_base_item, 12..=24 | 77)
    }

    #[inline]
    pub fn has_melee(&self) -> bool {
        matches!(self.melee_base_item, 0..=10 | 78..=84 | 93)
    }

    pub fn hand_variations(&self, mode: ActiveWeaponMode) -> (Option<(u32, u8)>, Option<(u32, u8)>) {
        match mode {
            ActiveWeaponMode::Ranged if self.has_ranged() => (
                Some((self.ranged_base_item, self.ranged_model_var)),
                self.ranged_offhand.map(|(b, v, _)| (b, v)),
            ),
            _ if self.has_melee() => (Some((self.melee_base_item, self.melee_model_var)), None),
            _ => (None, None),
        }
    }

    pub fn active_combat_stats(&self, mode: ActiveWeaponMode) -> ActiveWeaponCombatStats {
        let effective_mode = if mode == ActiveWeaponMode::Ranged && self.has_ranged() {
            ActiveWeaponMode::Ranged
        } else if self.has_melee() {
            ActiveWeaponMode::Melee
        } else {
            ActiveWeaponMode::Ranged
        };
        match effective_mode {
            ActiveWeaponMode::Ranged => {
                let b = self.ranged_base_item;
                let dual = self.ranged_offhand.is_some();
                let (num_dice, die_sides, crit_threat, ideal, max_r, stance, idle, atk) = match b {
                    23 | 24 => (1, 10, 1, 13.8, 22.0, 9, "g9r1", "b9a1"),
                    22 => (1, 8, 3, 12.5, 22.0, 7, "g7r1", "b7a1"),
                    18..=21 | 77 => (1, 8, 1, 12.0, 22.0, 7, "g7r1", "b7a1"),
                    17 => (
                        1,
                        6,
                        3,
                        10.0,
                        18.0,
                        if dual { 6 } else { 5 },
                        if dual { "g6r1" } else { "g5r1" },
                        if dual { "b6a1" } else { "b5a1" },
                    ),
                    13 => (
                        1,
                        8,
                        1,
                        10.2,
                        18.0,
                        if dual { 6 } else { 5 },
                        if dual { "g6r1" } else { "g5r1" },
                        if dual { "b6a1" } else { "b5a1" },
                    ),
                    _ => (
                        1,
                        6,
                        1,
                        10.0,
                        18.0,
                        if dual { 6 } else { 5 },
                        if dual { "g6r1" } else { "g5r1" },
                        if dual { "b6a1" } else { "b5a1" },
                    ),
                };
                ActiveWeaponCombatStats {
                    mode: ActiveWeaponMode::Ranged,
                    base_item: b,
                    model_var: self.ranged_model_var,
                    ideal_range_m: ideal,
                    max_range_m: max_r,
                    num_dice,
                    die_sides,
                    crit_threat,
                    crit_mult: 2,
                    anim_stance: stance,
                    idle_clip: idle,
                    attack_clip: atk,
                }
            }
            ActiveWeaponMode::Melee => {
                let b = self.melee_base_item;
                let (num_dice, die_sides, crit_threat, stance, idle, atk) = match b {
                    telos_roster::BASE_ITEM_DOUBLE_BLADE | 6 | telos_roster::BASE_ITEM_FORCE_PIKE => {
                        (2, 8, 2, 3, "g3r1", "g3a1")
                    }
                    telos_roster::BASE_ITEM_VIBROSWORD => (2, 6, 2, 2, "g2r1", "g2a1"),
                    telos_roster::BASE_ITEM_VIBROBLADE => (1, 10, 2, 2, "g2r1", "g2a1"),
                    2 => (1, 12, 1, 2, "g2r1", "g2a1"),
                    _ => (1, 8, 2, 2, "g2r1", "g2a1"),
                };
                ActiveWeaponCombatStats {
                    mode: ActiveWeaponMode::Melee,
                    base_item: b,
                    model_var: self.melee_model_var,
                    ideal_range_m: 2.05,
                    max_range_m: 2.65,
                    num_dice,
                    die_sides,
                    crit_threat,
                    crit_mult: 2,
                    anim_stance: stance,
                    idle_clip: idle,
                    attack_clip: atk,
                }
            }
        }
    }
}

/// Mechanical combat statistics & animation stance matching the mercenary's currently drawn weapon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveWeaponCombatStats {
    pub mode: ActiveWeaponMode,
    pub base_item: u32,
    pub model_var: u8,
    pub ideal_range_m: f32,
    pub max_range_m: f32,
    pub num_dice: u8,
    pub die_sides: u8,
    pub crit_threat: u8,
    pub crit_mult: u8,
    pub anim_stance: u8,
    pub idle_clip: &'static str,
    pub attack_clip: &'static str,
}

/// Concrete weapon swap event emitted when a mercenary draws their blade or returns to their blaster.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponSwapEvent {
    pub sim_id: u32,
    pub creature_inst: Option<usize>,
    pub from: ActiveWeaponMode,
    pub to: ActiveWeaponMode,
    pub new_stats: ActiveWeaponCombatStats,
}

/// Applies the visual weapon model + anim stance + audio swap directly onto a live [`Scene`] creature.
pub fn apply_visual_weapon_swap(
    scene: &mut Scene,
    creature_inst: usize,
    sim_id: u32,
    to_mode: ActiveWeaponMode,
    loadout: &MercWeaponLoadout,
) {
    let (right_var, left_var) = loadout.hand_variations(to_mode);
    scene.equip_hands(
        creature_inst,
        sim_id,
        loadout.appearance_row,
        loadout.gender,
        loadout.unarmed_style,
        right_var,
        left_var,
        loadout.body_base_item,
    );
    scene.client_draw(creature_inst);
    if to_mode == ActiveWeaponMode::Melee {
        sound_calls::push(sound_calls::Call::Swing {
            object: sim_id,
            event: "SwingTwirl",
            digit: 0,
        });
    }
}

/// Applies the mechanical weapon swap inside `tsl-sim`'s authoritative `Creature::equipment` slots.
pub fn apply_sim_weapon_swap(
    runner: &mut tsl_sim::script::Runner,
    sim_id: u32,
    to_mode: ActiveWeaponMode,
    loadout: &mut MercWeaponLoadout,
) -> bool {
    if to_mode == ActiveWeaponMode::Melee && !loadout.has_melee() {
        return false;
    }
    let want_ranged = to_mode == ActiveWeaponMode::Ranged && loadout.has_ranged();
    let is_ranged_base = |b: u32| matches!(b, 12..=24 | 77);
    let is_melee_base = |b: u32| matches!(b, 0..=10 | 78..=84 | 93);

    let current_matches = runner
        .creature_of(sim_id)
        .and_then(|c| {
            c.data
                .equipment
                .iter()
                .find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND)
                .map(|(_, it)| {
                    if want_ranged {
                        is_ranged_base(it.base_item)
                    } else {
                        is_melee_base(it.base_item)
                    }
                })
        })
        .unwrap_or(false);
    if current_matches {
        return false;
    }

    let needs_synth_melee = !want_ranged
        && runner.creature_of(sim_id).is_some_and(|c| {
            !c.data
                .equipment
                .iter()
                .any(|(m, it)| *m == telos_roster::SLOT_RIGHT_HAND_SET2 && is_melee_base(it.base_item))
                && !c.data.inventory.iter().any(|it| is_melee_base(it.base_item))
        });
    let synth_id = needs_synth_melee.then(|| runner.server.ids.allocate(false));

    let Some(area) = runner.server.area.as_mut() else {
        return false;
    };
    let Some(tsl_sim::area::Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(sim_id)) else {
        return false;
    };
    let c = &mut cr.data;
    if c.object.current_hit_points() <= 0 {
        return false;
    }

    let mut target_item: Option<tsl_world::Item> = None;
    if let Some(pos) = c.equipment.iter().position(|(m, it)| {
        *m == telos_roster::SLOT_RIGHT_HAND_SET2
            && if want_ranged { is_ranged_base(it.base_item) } else { is_melee_base(it.base_item) }
    }) {
        target_item = Some(c.equipment.remove(pos).1);
    } else if let Some(pos) = c.inventory.iter().position(|it| {
        if want_ranged { is_ranged_base(it.base_item) } else { is_melee_base(it.base_item) }
    }) {
        target_item = Some(c.inventory.remove(pos));
    } else if let Some(new_id) = synth_id {
        let mut blade = tsl_world::Item::new(new_id);
        blade.base_item = loadout.melee_base_item;
        blade.model_variation = loadout.melee_model_var.max(1);
        blade.possessor = ObjectId(sim_id);
        blade.flags |= tsl_world::item::flags::IDENTIFIED;
        blade.flags &= !(tsl_world::item::flags::DROPABLE | tsl_world::item::flags::PICKPOCKETABLE);
        let (tag, label): (&[u8], &[u8]) = if blade.base_item == telos_roster::BASE_ITEM_VIBROSWORD {
            (b"pr_merc_vswd", b"Mercenary Vibrosword")
        } else {
            (b"pr_merc_vbld", b"Mercenary Vibroblade")
        };
        blade.object.tag = tag.to_vec();
        blade.localized_name = tsl_world::loc::Loc {
            strref: u32::MAX,
            strings: vec![(0, label.to_vec())],
            fetched: false,
        };
        loadout.melee_item_id = Some(new_id.0);
        target_item = Some(blade);
    }

    let Some(mut incoming) = target_item else {
        return false;
    };
    incoming.possessor = ObjectId(sim_id);

    if let Some(pos) = c
        .equipment
        .iter()
        .position(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND)
    {
        let (_, mut prev_right) = c.equipment.remove(pos);
        prev_right.possessor = ObjectId(sim_id);
        c.equipment.push((telos_roster::SLOT_RIGHT_HAND_SET2, prev_right));
    }

    if !want_ranged {
        if let Some(pos) = c
            .equipment
            .iter()
            .position(|(m, _)| *m == telos_roster::SLOT_LEFT_HAND)
        {
            let (_, mut prev_left) = c.equipment.remove(pos);
            prev_left.possessor = ObjectId(sim_id);
            c.equipment.push((telos_roster::SLOT_LEFT_HAND_SET2, prev_left));
        }
    } else if let Some(pos) = c
        .equipment
        .iter()
        .position(|(m, _)| *m == telos_roster::SLOT_LEFT_HAND_SET2)
    {
        let (_, mut restore_left) = c.equipment.remove(pos);
        restore_left.possessor = ObjectId(sim_id);
        c.equipment.push((telos_roster::SLOT_LEFT_HAND, restore_left));
    }

    if want_ranged {
        loadout.ranged_item_id = Some(incoming.object.id.0);
    } else {
        loadout.melee_item_id = Some(incoming.object.id.0);
    }
    c.equipment.push((telos_roster::SLOT_RIGHT_HAND, incoming));
    true
}

// ============================================================================
// 6. Force Power Interruption Detection (Stun / Whirlwind / Push / Horror / etc.)
// ============================================================================

/// Active Force crowd-control / incapacitation flags interrupting kiting, flanking, swaps, and swoop sprints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForceInterruptFlags {
    pub stunned: bool,
    pub whirlwind: bool,
    pub pushed_or_knocked_down: bool,
    pub horrified_or_feared: bool,
    pub mind_tricked: bool,
    pub choked_or_paralyzed: bool,
}

impl ForceInterruptFlags {
    #[inline]
    pub fn is_interrupted(self) -> bool {
        self.stunned
            || self.whirlwind
            || self.pushed_or_knocked_down
            || self.horrified_or_feared
            || self.mind_tricked
            || self.choked_or_paralyzed
    }

    pub fn from_sim_creature(runner: &tsl_sim::script::Runner, sim_id: u32) -> Self {
        let mut flags = Self::default();
        if tsl_sim::creature_stats::debilitated(runner, sim_id, true).unwrap_or(false) {
            flags.stunned = true;
        }
        let Some(cr) = runner.creature_of(sim_id) else {
            return flags;
        };
        for eff in &cr.data.effects {
            match eff.kind {
                8 | 9 => {
                    let st = eff.ints.as_ref().and_then(|v| v.first()).copied().unwrap_or(0);
                    match st {
                        2 | 8 => flags.horrified_or_feared = true,
                        4 | 6 => flags.stunned = true,
                        5 => flags.choked_or_paralyzed = true,
                        9 | 0xe => flags.pushed_or_knocked_down = true,
                        0x12 => flags.mind_tricked = true,
                        0x0a..=0x0d | 0x11 => flags.whirlwind = true,
                        _ if st > 1 && st != 0x10 => flags.stunned = true,
                        _ => {}
                    }
                }
                0x12 => flags.stunned = true,
                0x14 | 0x3c => flags.pushed_or_knocked_down = true,
                _ => {}
            }
        }
        flags
    }

    #[inline]
    pub fn from_redeemed_timers(
        stun_s: f32,
        insanity_s: f32,
        knockback_s: f32,
        knockback_flinch_s: f32,
        mind_tricked_s: f32,
        stagger_s: f32,
    ) -> Self {
        Self {
            stunned: stun_s > 0.0,
            whirlwind: knockback_flinch_s > 0.0,
            pushed_or_knocked_down: knockback_s > 0.0 || stagger_s > 0.25,
            horrified_or_feared: insanity_s > 0.0,
            mind_tricked: mind_tricked_s > 0.0,
            choked_or_paralyzed: false,
        }
    }
}

// ============================================================================
// 6b. Universal Combat Movement & Anti-Skate Rules (0.40x Backwards + Run Anim)
// ============================================================================

/// Universal backwards combat movement speed multiplier for enemies retreating/kiting away
/// from the player (`40%` speed -- mirrors `redeemed_playtest::ENEMY_BACKPEDAL_SPEED_MULT`).
pub const ENEMY_BACKPEDAL_SPEED_MULT: f32 = 0.40;
/// Duration (s) a Forward Dodge + Light (`X`) lunging strike pins an enemy against moving backwards.
pub const FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S: f32 = 2.6;
/// Dot-product threshold (`dot(move_dir, to_player) < -0.25`) classifying movement as backwards/retreating.
pub const BACKWARD_MOVE_DOT_THRESHOLD: f32 = -0.25;
/// Authoritative KOTOR II combat-ready stance animation ID.
pub const SIM_ANIM_READY: u16 = 0x2711;
/// Authoritative KOTOR II walk animation ID.
pub const SIM_ANIM_WALK: u16 = 0x2712;
/// Authoritative KOTOR II run animation ID (mandatory for all non-thruster moving combat enemies).
pub const SIM_ANIM_RUN: u16 = 0x2714;

/// Explicit combat locomotion animation hint enforcing **NO SKATING IN COMBAT**:
/// every moving non-thruster mercenary or legged warbot MUST drive a speed-matched run clip
/// (`run` / `crun` / `runss`) whenever translating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatMoveAnimHint {
    /// Ordered animation clip candidates (`&["run", "crun", "runss"]`, `&["crun", "run", "runss"]`,
    /// or `&["runss", "run", "crun"]` for non-thruster combatants).
    pub clip_candidates: &'static [&'static str],
    /// Speed-matched animation playback rate clamped to prevent skating/foot-sliding.
    pub playback_rate: f32,
    /// Authoritative `tsl-sim` locomotion animation ID (`0x2714` = `run` for non-thruster combatants).
    pub sim_anim_id: u16,
    /// True ONLY for thruster-powered or floating/hover droids exempted from legged run clips.
    pub thruster_glide_exempt: bool,
}

/// Returns `true` when `move_dir` moves away from the player beyond [`BACKWARD_MOVE_DOT_THRESHOLD`]
/// (`dot(move_dir, to_player) < -0.25`).
#[inline]
pub fn is_moving_backwards_from_player(move_dir: Vec2, to_player_dir: Vec2) -> bool {
    let dir = move_dir.normalize_or_zero();
    let to_p = to_player_dir.normalize_or_zero();
    dir.length_squared() > 1e-6
        && to_p.length_squared() > 1e-6
        && dir.dot(to_p) < BACKWARD_MOVE_DOT_THRESHOLD
}

/// Applies the universal combat enemy backwards-movement rules:
/// 1. When `backpedal_lock_s > 0.0` (pinned by Forward Dodge + `X`), any backwards move
///    (`dot(move_dir, to_player) < -0.25`) is completely suppressed (`(Vec2::ZERO, 0.0, true)`).
/// 2. Otherwise, any backwards move (`dot(move_dir, to_player) < -0.25`) is strictly scaled to
///    `40%` speed (`base_speed_mps * ENEMY_BACKPEDAL_SPEED_MULT`).
/// 3. Forward and lateral flanking moves (`dot >= -0.25`) retain full `base_speed_mps`.
#[inline]
pub fn apply_enemy_backpedal_movement_rules(
    move_dir: Vec2,
    to_player_dir: Vec2,
    base_speed_mps: f32,
    backpedal_lock_s: f32,
) -> (Vec2, f32, bool) {
    let dir = move_dir.normalize_or_zero();
    if dir.length_squared() < 1e-6 || base_speed_mps <= 0.0 {
        return (Vec2::ZERO, 0.0, false);
    }
    let backwards = is_moving_backwards_from_player(dir, to_player_dir);
    if backwards {
        if backpedal_lock_s > 0.0 {
            return (Vec2::ZERO, 0.0, true);
        }
        return (dir, base_speed_mps * ENEMY_BACKPEDAL_SPEED_MULT, true);
    }
    (dir, base_speed_mps, false)
}

/// Returns `true` ONLY for thruster-powered or floating/hover droids that legitimately glide
/// instead of running on legs (mirrors `redeemed_playtest::is_thruster_or_hover_droid` 1:1).
///
/// Humanoid mercenaries, legged war droids (`C_DrdWar` / `233_warbot*`), and legged sentry droids
/// (`C_DrdSentry` / `231_D_Sentry*` / `233_D_SentryD` / `g_drdtelsentr001`, which have `crun`/`foot`
/// bones in retail KOTOR II `models.bif`) ALWAYS return `false` so zero legged droids skate.
pub fn is_thruster_or_hover_droid(tag: &str, resref: &str, name: &str, is_droid: bool) -> bool {
    if !is_droid {
        return false;
    }
    let hay = format!(
        "{} {} {}",
        tag.to_ascii_lowercase(),
        resref.to_ascii_lowercase(),
        name.to_ascii_lowercase()
    );
    hay.contains("probe")
        || hay.contains("astro")
        || hay.contains("t3m4")
        || hay.contains("g0t0")
        || hay.contains("remote")
        || hay.contains("float")
        || hay.contains("hover")
        || hay.contains("thruster")
        || hay.contains("turret")
        || hay.contains("drdrem")
        || hay.contains("furnace")
}

/// Computes the mandatory speed-matched run animation hint for a moving combat actor
/// (enforcing **NO SKATING IN COMBAT** unless `is_thruster_or_hover_droid` is true).
///
/// The lower clamp (`0.35`) tracks `0.40x` backwards movement 1:1 so retreating combatants never
/// treadmill-skate at 2.5x foot speed while moving at 40% ground velocity.
pub fn combat_move_anim_hint(
    tag: &str,
    resref: &str,
    name: &str,
    role: MercCombatRole,
    move_speed_mps: f32,
    is_floating_saber: bool,
) -> CombatMoveAnimHint {
    let is_droid = role == MercCombatRole::CombatDroid;
    if is_thruster_or_hover_droid(tag, resref, name, is_droid) {
        return CombatMoveAnimHint {
            clip_candidates: &["cwalk", "walk", "run"],
            playback_rate: (move_speed_mps / 3.00).clamp(0.35, 1.50),
            sim_anim_id: SIM_ANIM_WALK,
            thruster_glide_exempt: true,
        };
    }
    if is_floating_saber {
        CombatMoveAnimHint {
            clip_candidates: &["runss", "run", "crun"],
            playback_rate: (move_speed_mps / 3.80).clamp(0.35, 1.55),
            sim_anim_id: SIM_ANIM_RUN,
            thruster_glide_exempt: false,
        }
    } else if is_droid {
        CombatMoveAnimHint {
            clip_candidates: &["crun", "run", "runss"],
            playback_rate: (move_speed_mps / 3.10).clamp(0.35, 1.65),
            sim_anim_id: SIM_ANIM_RUN,
            thruster_glide_exempt: false,
        }
    } else {
        CombatMoveAnimHint {
            clip_candidates: &["run", "crun", "runss"],
            playback_rate: (move_speed_mps / 4.20).clamp(0.35, 1.55),
            sim_anim_id: SIM_ANIM_RUN,
            thruster_glide_exempt: false,
        }
    }
}

/// Concrete speed-matched locomotion parameters resolved from a [`MercTacticalDirective`] for both
/// `tsl-sim` (`state.motion`) and live `Scene` / `RedeemedPlaytest` combat animation clocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppliedCombatLocomotion {
    pub sim_anim_id: u16,
    pub running: bool,
    pub playback_rate: f32,
    pub clip_candidates: &'static [&'static str],
    pub thruster_glide_exempt: bool,
}

/// Resolves exact locomotion animation ID, `running` flag, and speed-matched `playback_rate`
/// for a translating directive (returns `None` when stationary or suppressed).
#[inline]
pub fn applied_locomotion_state(directive: &MercTacticalDirective) -> Option<AppliedCombatLocomotion> {
    if directive.suppress_ground_ai
        || directive.move_target.is_none()
        || directive.move_speed_mps <= 0.01
    {
        return None;
    }
    let hint = directive.move_anim.unwrap_or_else(|| {
        combat_move_anim_hint("", "", "", directive.role, directive.move_speed_mps, false)
    });
    if hint.thruster_glide_exempt {
        Some(AppliedCombatLocomotion {
            sim_anim_id: hint.sim_anim_id,
            running: directive.move_speed_mps >= 3.2,
            playback_rate: hint.playback_rate,
            clip_candidates: hint.clip_candidates,
            thruster_glide_exempt: true,
        })
    } else {
        Some(AppliedCombatLocomotion {
            sim_anim_id: SIM_ANIM_RUN,
            running: true,
            playback_rate: hint.playback_rate,
            clip_candidates: hint.clip_candidates,
            thruster_glide_exempt: false,
        })
    }
}

// ============================================================================
// 6c. Telos Surface Skill-Expression Save-Gated Stagger Threats (Spec 7.6)
// ============================================================================

/// Minimum readable windup telegraph duration (seconds) for Telos Surface stagger threats.
pub const TELOS_STAGGER_MIN_WINDUP_S: f32 = 0.45;
/// Maximum readable windup telegraph duration (seconds) for Telos Surface stagger threats.
pub const TELOS_STAGGER_MAX_WINDUP_S: f32 = 0.85;
/// Fair per-target anti-stunlock immunity cooldown (seconds) applied strictly after a defender
/// fails a stagger saving throw (resisted hits never arm this cooldown).
pub const TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S: f32 = 3.5;
/// Canonical Echo Stagger animation clip name matching Lane A's `engine/rules/src/stagger.rs`.
pub const TELOS_STAGGER_CLIP_NAME: &str = "rk_echo_stagger";
/// Full playback duration of `rk_echo_stagger` (seconds), aligned 1:1 with Lane A's exported clip.
pub const TELOS_STAGGER_DURATION_S: f32 = 0.767;
/// Recovery timestamp (seconds) at which a staggered defender may cancel with an Evade.
pub const TELOS_STAGGER_EVADE_CANCEL_AT_S: f32 = 0.567;
/// Punish recovery lock duration (seconds) imposed on a mercenary whose heavy threat is perfect-parried.
pub const TELOS_PERFECT_PARRY_PUNISH_WINDOW_S: f32 = 1.4;
/// Rule 7 maximum bloom-safe RGB channel ceiling for world / HUD telegraph glow tints.
pub const TELOS_TELEGRAPH_MAX_BLOOM_RGB: f32 = 0.76;
/// Hard upper bound on queued undrained [`TelosStaggerThreat`] events (oldest entries dropped first).
pub const MAX_PENDING_STAGGER_EVENTS: usize = 64;

const _: () = {
    assert!(TELOS_STAGGER_CLIP_NAME.len() <= 16);
    assert!(TELOS_STAGGER_MIN_WINDUP_S >= 0.45);
    assert!(TELOS_STAGGER_MAX_WINDUP_S <= 0.85);
    assert!(TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S >= 3.5);
    assert!(TELOS_STAGGER_EVADE_CANCEL_AT_S < TELOS_STAGGER_DURATION_S);
    assert!(TELOS_PERFECT_PARRY_PUNISH_WINDOW_S >= 1.0);
    assert!(TELOS_TELEGRAPH_MAX_BLOOM_RGB <= 0.76);
    assert!(MAX_PENDING_STAGGER_EVENTS == 64);
};

/// KOTOR II d20 saving throw category used by Telos Surface save-gated stagger threats,
/// matching Lane A's `engine/rules/src/stagger.rs` and `tsl_rules::Save` 1:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StaggerSaveKind {
    Fortitude,
    Reflex,
    Will,
    /// Higher of `Reflex` or `Fortitude` (preferring `Reflex` on ties), matching Lane A's
    /// `SwoopChargeImpact` rule in `engine/rules/src/stagger.rs`.
    ReflexOrFortitude,
}

impl StaggerSaveKind {
    /// Pure-ASCII HUD / combat-log label for this saving throw.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fortitude => "Fortitude",
            Self::Reflex => "Reflex",
            Self::Will => "Will",
            Self::ReflexOrFortitude => "Reflex or Fortitude",
        }
    }

    /// Converts to the primary `tsl_rules::Save` (`ReflexOrFortitude` uses `Reflex` as tie-break
    /// primary; prefer [`Self::resolve_save_for_bonuses`] when defender bonuses are known).
    #[inline]
    pub const fn as_rules_save(self) -> tsl_rules::Save {
        match self {
            Self::Fortitude => tsl_rules::Save::Fort,
            Self::Reflex | Self::ReflexOrFortitude => tsl_rules::Save::Reflex,
            Self::Will => tsl_rules::Save::Will,
        }
    }

    /// Resolves the exact `tsl_rules::Save` and matching save bonus for a defender, honoring
    /// higher-of-`Reflex`/`Fortitude` (preferring `Reflex` on ties) for `ReflexOrFortitude`
    /// to match Lane A `engine/rules/src/stagger.rs` 1:1.
    #[inline]
    pub const fn resolve_save_for_bonuses(
        self,
        fort_bonus: i32,
        reflex_bonus: i32,
        will_bonus: i32,
    ) -> (tsl_rules::Save, i32) {
        match self {
            Self::Fortitude => (tsl_rules::Save::Fort, fort_bonus),
            Self::Reflex => (tsl_rules::Save::Reflex, reflex_bonus),
            Self::Will => (tsl_rules::Save::Will, will_bonus),
            Self::ReflexOrFortitude => {
                if fort_bonus > reflex_bonus {
                    (tsl_rules::Save::Fort, fort_bonus)
                } else {
                    (tsl_rules::Save::Reflex, reflex_bonus)
                }
            }
        }
    }
}

impl From<tsl_rules::Save> for StaggerSaveKind {
    #[inline]
    fn from(save: tsl_rules::Save) -> Self {
        match save {
            tsl_rules::Save::Fort => Self::Fortitude,
            tsl_rules::Save::Reflex => Self::Reflex,
            tsl_rules::Save::Will => Self::Will,
        }
    }
}

impl From<StaggerSaveKind> for tsl_rules::Save {
    #[inline]
    fn from(kind: StaggerSaveKind) -> Self {
        kind.as_rules_save()
    }
}

/// Canonical Telos Surface (`231tel`/`233tel`/`232tel`) telegraphed stagger threat archetypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TelosStaggerThreatKind {
    /// Heavy Repeater / Repeating Blaster suppressive focus burst (`Reflex` DC 14 base, 0.65 s windup).
    HeavyRepeaterFocusBurst,
    /// Mercenary Veteran / Commander close-range heavy melee cleave (`Fortitude` DC 16 base, 0.55 s windup).
    VeteranHeavyMeleeCleave,
    /// Uphill minefield / blockade concussion grenade volley (`Reflex` DC 15 base, 0.80 s windup).
    ConcussionGrenadeVolley,
    /// Swoop bike ram / low-pass strafe shockwave impact (higher of `Reflex` or `Fortitude` DC 16
    /// base, preferring `Reflex` on ties; 0.45 s windup; ram negated and reversed onto the rider
    /// on perfect parry).
    SwoopRamShockwave,
}

impl TelosStaggerThreatKind {
    /// All four canonical Telos Surface stagger threat archetypes.
    pub const ALL: [Self; 4] = [
        Self::HeavyRepeaterFocusBurst,
        Self::VeteranHeavyMeleeCleave,
        Self::ConcussionGrenadeVolley,
        Self::SwoopRamShockwave,
    ];

    /// Primary KOTOR II d20 saving throw resisting this threat.
    #[inline]
    pub const fn save_kind(self) -> StaggerSaveKind {
        match self {
            Self::HeavyRepeaterFocusBurst | Self::ConcussionGrenadeVolley => StaggerSaveKind::Reflex,
            Self::VeteranHeavyMeleeCleave => StaggerSaveKind::Fortitude,
            Self::SwoopRamShockwave => StaggerSaveKind::ReflexOrFortitude,
        }
    }

    /// Baseline d20 Difficulty Class on Telos Surface before role / Phase-2 / high-ground scaling.
    #[inline]
    pub const fn base_dc(self) -> i32 {
        match self {
            Self::HeavyRepeaterFocusBurst => 14,
            Self::ConcussionGrenadeVolley => 15,
            Self::VeteranHeavyMeleeCleave | Self::SwoopRamShockwave => 16,
        }
    }

    /// Maps this KOTOR II stagger threat onto the portable Tier-2 [`StaggerThreatArchetype`].
    #[inline]
    pub const fn as_core_archetype(self) -> StaggerThreatArchetype {
        match self {
            Self::HeavyRepeaterFocusBurst => StaggerThreatArchetype::HeavyBurst,
            Self::VeteranHeavyMeleeCleave => StaggerThreatArchetype::HeavyMeleeCleave,
            Self::ConcussionGrenadeVolley => StaggerThreatArchetype::FlushGrenade,
            Self::SwoopRamShockwave => StaggerThreatArchetype::ChargeImpact,
        }
    }

    /// Readable windup telegraph duration in seconds (strictly inside `0.45..=0.85 s`).
    #[inline]
    pub const fn windup_s(self) -> f32 {
        self.as_core_archetype().base_windup_s()
    }

    /// True if a timed parry / saber deflect can negate (and on perfect parry reverse) this threat.
    #[inline]
    pub const fn parryable(self) -> bool {
        self.as_core_archetype().parryable()
    }

    /// True if an evade roll or moving outside impact reach negates this threat cleanly.
    #[inline]
    pub const fn dodgeable(self) -> bool {
        true
    }

    /// Threat impact radius (metres) used for AoE/reach dodge validation and ground telegraph rings.
    #[inline]
    pub const fn radius_m(self) -> f32 {
        match self {
            Self::HeavyRepeaterFocusBurst => 1.80,
            Self::SwoopRamShockwave => 2.65,
            Self::VeteranHeavyMeleeCleave => 3.20,
            Self::ConcussionGrenadeVolley => 4.20,
        }
    }

    /// Verified retail KOTOR II `chitin.key` (`sounds.bif`) telegraph audio cue ResRef.
    #[inline]
    pub const fn telegraph_sfx(self) -> &'static str {
        match self {
            Self::HeavyRepeaterFocusBurst => "cb_sh_hvybl1",
            Self::VeteranHeavyMeleeCleave => "cb_sw_bldlrg1",
            Self::ConcussionGrenadeVolley => "cs_grenbeep",
            Self::SwoopRamShockwave => "mgs_accelpad",
        }
    }

    /// Distinct bloom-safe (`<= 0.76` per channel per Rule 7) telegraph glow RGB tint for HUD / world cues.
    #[inline]
    pub const fn telegraph_color_rgb(self) -> [f32; 3] {
        match self {
            Self::HeavyRepeaterFocusBurst => [0.76, 0.28, 0.10],
            Self::VeteranHeavyMeleeCleave => [0.76, 0.54, 0.14],
            Self::ConcussionGrenadeVolley => [0.24, 0.62, 0.76],
            Self::SwoopRamShockwave => [0.76, 0.50, 0.11],
        }
    }

    /// Pure-ASCII combat callout bark warning the player during windup.
    #[inline]
    pub const fn bark_text(self) -> &'static str {
        match self {
            Self::HeavyRepeaterFocusBurst => "Heavy repeater spooling -- suppress them!",
            Self::VeteranHeavyMeleeCleave => "Heavy cleave incoming -- break their guard!",
            Self::ConcussionGrenadeVolley => "Concussion volley out -- scatter!",
            Self::SwoopRamShockwave => "Swoop charge inbound -- brace or parry!",
        }
    }

    /// Per-attacker reuse cooldown (seconds) so individual mercs pace heavy stagger threats fairly.
    #[inline]
    pub const fn attacker_reuse_cooldown_s(self) -> f32 {
        match self {
            Self::HeavyRepeaterFocusBurst => 6.5,
            Self::VeteranHeavyMeleeCleave => 6.0,
            Self::ConcussionGrenadeVolley => 8.5,
            Self::SwoopRamShockwave => 7.5,
        }
    }

    /// Matching `StaggerSource` tag for Lane A's `engine/rules/src/stagger.rs` drop-in hook.
    #[inline]
    pub const fn lane_a_stagger_source_tag(self) -> &'static str {
        match self {
            Self::HeavyRepeaterFocusBurst | Self::VeteranHeavyMeleeCleave => "EnemyHeavyHit",
            Self::ConcussionGrenadeVolley => "GrenadeBlast",
            Self::SwoopRamShockwave => "SwoopChargeImpact",
        }
    }
}

/// Lifecycle phase of a [`TelosStaggerThreat`] event emitted on the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TelosStaggerThreatPhase {
    /// Readable windup telegraph active (`0.45..=0.85 s`); parry/dodge windows are open.
    Telegraphing,
    /// Impact resolved cleanly against an unprotected target; caller runs Save-vs-DC check.
    Impact,
    /// Threat was cleanly negated by a standard parry / saber deflect (zero stagger).
    NegatedByParry,
    /// Threat was negated by a Perfect Parry AND reversed back onto the attacker!
    ReversedOnPerfectParry,
    /// Threat was cleanly avoided via dodge i-frames or moving out of the telegraphed impact zone.
    NegatedByDodge,
    /// Threat impact landed inside the target's `>= 3.5 s` anti-stunlock grace window (no stagger).
    SuppressedByCooldown,
}

/// Computes the fair, skill-expression d20 Save DC for a Telos Surface stagger threat based on
/// threat archetype, enemy tier, boss Phase-2 surge, and high-ground / Commander aura advantage.
#[inline]
pub const fn compute_telos_stagger_dc(
    kind: TelosStaggerThreatKind,
    role: MercCombatRole,
    phase_two: bool,
    high_ground_or_aura: bool,
) -> i32 {
    let base = kind.base_dc();
    let role_bonus = match role {
        MercCombatRole::Rifleman
        | MercCombatRole::Skirmisher
        | MercCombatRole::HeavyGunner
        | MercCombatRole::CombatDroid => 0,
        MercCombatRole::SquadLeader
        | MercCombatRole::VanguardMelee
        | MercCombatRole::RidgeMarksman
        | MercCombatRole::DroidMaster
        | MercCombatRole::CampElite => 1,
        MercCombatRole::TsfBountyCriminal | MercCombatRole::MercenaryLeader => 2,
    };
    let surge_bonus = if phase_two { 1 } else { 0 };
    let tactical_bonus = if high_ground_or_aura { 1 } else { 0 };
    let raw = base + role_bonus + surge_bonus + tactical_bonus;
    if raw < 14 {
        14
    } else if raw > 20 {
        20
    } else {
        raw
    }
}

/// Nominal Telos Surface attacker level used when bridging [`TelosStaggerThreat`] into
/// Lane A's `tsl_rules::stagger::StaggerRequest`.
#[inline]
pub const fn telos_role_stagger_level(role: MercCombatRole, phase_two: bool) -> (u8, i32) {
    let (lvl, stat_mod) = match role {
        MercCombatRole::Rifleman | MercCombatRole::Skirmisher => (7, 1),
        MercCombatRole::HeavyGunner | MercCombatRole::CombatDroid => (8, 2),
        MercCombatRole::SquadLeader
        | MercCombatRole::VanguardMelee
        | MercCombatRole::RidgeMarksman
        | MercCombatRole::DroidMaster
        | MercCombatRole::CampElite => (9, 2),
        MercCombatRole::TsfBountyCriminal => (10, 3),
        MercCombatRole::MercenaryLeader => (11, 3),
    };
    (lvl, stat_mod + if phase_two { 1 } else { 0 })
}

/// Pure-Rust save-gated stagger threat event emitted by [`TelosMercTacticsController`] and
/// [`crate::swoop_driveby::SwoopDrivebyState`], ready for direct consumption by Lane A's
/// `engine/rules/src/stagger.rs` resolver and combat HUD telegraphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TelosStaggerThreat {
    pub threat_id: u64,
    pub kind: TelosStaggerThreatKind,
    pub phase: TelosStaggerThreatPhase,
    pub attacker_sim_id: u32,
    pub target_sim_id: u32,
    pub origin_pos: Vec3,
    pub impact_pos: Vec3,
    pub radius_m: f32,
    pub save_kind: StaggerSaveKind,
    pub save_dc: i32,
    pub attacker_level: u8,
    pub attacker_stat_mod: i32,
    pub windup_total_s: f32,
    pub time_to_impact_s: f32,
    pub parryable: bool,
    pub dodgeable: bool,
    /// True strictly when a Perfect Parry reversed this threat back onto `attacker_sim_id`.
    pub reversed_onto_attacker: bool,
    pub anti_stunlock_cooldown_s: f32,
    pub stagger_clip: &'static str,
    pub stagger_duration_s: f32,
    pub evade_cancel_at_s: f32,
    pub telegraph_sfx: &'static str,
    pub telegraph_color_rgb: [f32; 3],
    pub bark_text: &'static str,
}

impl TelosStaggerThreat {
    /// Constructs a canonical [`TelosStaggerThreat`] with verified windup bounds (`0.45..=0.85 s`),
    /// anti-stunlock floor (`>= 3.5 s`), retail telegraph audio cue, and pure-ASCII bark text.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        threat_id: u64,
        kind: TelosStaggerThreatKind,
        phase: TelosStaggerThreatPhase,
        attacker_sim_id: u32,
        target_sim_id: u32,
        origin_pos: Vec3,
        impact_pos: Vec3,
        save_dc: i32,
        attacker_level: u8,
        attacker_stat_mod: i32,
        time_to_impact_s: f32,
    ) -> Self {
        let windup_total_s = kind
            .windup_s()
            .clamp(TELOS_STAGGER_MIN_WINDUP_S, TELOS_STAGGER_MAX_WINDUP_S);
        let reversed_onto_attacker = phase == TelosStaggerThreatPhase::ReversedOnPerfectParry;
        Self {
            threat_id,
            kind,
            phase,
            attacker_sim_id,
            target_sim_id,
            origin_pos,
            impact_pos,
            radius_m: kind.radius_m(),
            save_kind: kind.save_kind(),
            save_dc: save_dc.max(1),
            attacker_level,
            attacker_stat_mod,
            windup_total_s,
            time_to_impact_s: time_to_impact_s.clamp(0.0, windup_total_s),
            parryable: kind.parryable(),
            dodgeable: kind.dodgeable(),
            reversed_onto_attacker,
            anti_stunlock_cooldown_s: TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S,
            stagger_clip: TELOS_STAGGER_CLIP_NAME,
            stagger_duration_s: TELOS_STAGGER_DURATION_S,
            evade_cancel_at_s: TELOS_STAGGER_EVADE_CANCEL_AT_S,
            telegraph_sfx: kind.telegraph_sfx(),
            telegraph_color_rgb: kind.telegraph_color_rgb(),
            bark_text: kind.bark_text(),
        }
    }

    /// Applies a resolved skill-expression windup window (`0.45..=0.85 s`, NaN-safe) onto this
    /// threat event while keeping `time_to_impact_s` clamped safely inside `[0.0, windup_total_s]`.
    #[inline]
    pub fn with_stagger_window(mut self, window_s: f32) -> Self {
        let clean = sanitize_stagger_window_s(window_s, self.kind.windup_s());
        self.windup_total_s = clean;
        self.time_to_impact_s = if self.time_to_impact_s.is_finite() {
            self.time_to_impact_s.clamp(0.0, clean)
        } else {
            0.0
        };
        self
    }

    /// True while this threat is actively telegraphing and accepting a parry / saber deflect.
    #[inline]
    pub fn is_parry_window_open(&self) -> bool {
        self.phase == TelosStaggerThreatPhase::Telegraphing
            && self.parryable
            && self.time_to_impact_s > 0.0
            && self.time_to_impact_s <= self.windup_total_s
    }

    /// True while this threat is actively telegraphing and can be dodged cleanly.
    #[inline]
    pub fn is_dodge_window_open(&self) -> bool {
        self.phase == TelosStaggerThreatPhase::Telegraphing
            && self.dodgeable
            && self.time_to_impact_s > 0.0
            && self.time_to_impact_s <= self.windup_total_s
    }

    /// True when this event requires a d20 Save-vs-DC check against `target_sim_id`.
    #[inline]
    pub fn is_save_check_due(&self) -> bool {
        self.phase == TelosStaggerThreatPhase::Impact && !self.reversed_onto_attacker
    }

    /// Deterministic KOTOR II d20 Save-vs-DC preview helper matching Lane A's `stagger.rs`
    /// (`1` always fails unless immune, `20` always saves, otherwise `roll + bonus < save_dc`).
    /// Returns `true` iff `target_sim_id` is staggered.
    #[inline]
    pub fn resolve_deterministic_save(
        &self,
        defender_save_bonus: i32,
        d20_roll: u8,
        defender_immune: bool,
    ) -> bool {
        if !self.is_save_check_due() || defender_immune {
            return false;
        }
        let roll = d20_roll.clamp(1, 20);
        if roll == 1 {
            return true;
        }
        if roll == 20 {
            return false;
        }
        i32::from(roll).saturating_add(defender_save_bonus) < self.save_dc
    }

    /// Deterministic KOTOR II d20 Save-vs-DC helper that resolves `ReflexOrFortitude` using the
    /// defender's higher of `Reflex` / `Fortitude` (preferring `Reflex` on ties), matching Lane A
    /// `engine/rules/src/stagger.rs` 1:1.
    /// Returns `(chosen_save, staggered)`.
    #[inline]
    pub fn resolve_deterministic_save_with_bonuses(
        &self,
        fort_bonus: i32,
        reflex_bonus: i32,
        will_bonus: i32,
        d20_roll: u8,
        defender_immune: bool,
    ) -> (tsl_rules::Save, bool) {
        let (save, bonus) = self
            .save_kind
            .resolve_save_for_bonuses(fort_bonus, reflex_bonus, will_bonus);
        let staggered = self.resolve_deterministic_save(bonus, d20_roll, defender_immune);
        (save, staggered)
    }
}

/// Pure-Rust per-target anti-stunlock cooldown tracker and bounded outbound [`TelosStaggerThreat`]
/// event queue shared by [`TelosMercTacticsController`] and [`crate::swoop_driveby::SwoopDrivebyState`].
#[derive(Clone, Debug, Default)]
pub struct TelosStaggerThreatQueue {
    next_id: u64,
    per_target_cooldown_s: HashMap<u32, f32>,
    events: Vec<TelosStaggerThreat>,
}

impl TelosStaggerThreatQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Allocates a strictly positive monotonic threat identifier linking Telegraph -> Resolution.
    pub fn next_threat_id(&mut self) -> u64 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    /// Advances all per-target anti-stunlock cooldown timers by `dt` seconds.
    /// Non-finite (`NaN` / `INFINITY`) or non-positive `dt` values are safely ignored so active
    /// anti-stunlock immunity timers can never be wiped or poisoned.
    pub fn tick(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.per_target_cooldown_s.retain(|_, rem| {
            if !rem.is_finite() {
                return false;
            }
            *rem = (*rem - dt).max(0.0);
            *rem > 0.0
        });
    }

    /// Returns `true` while `target_sim_id` is protected by the `>= 3.5 s` anti-stunlock grace window.
    #[inline]
    pub fn is_target_on_stagger_cooldown(&self, target_sim_id: u32) -> bool {
        self.per_target_cooldown_s
            .get(&target_sim_id)
            .is_some_and(|&rem| rem.is_finite() && rem > 0.0)
    }

    /// Returns remaining anti-stunlock immunity time (seconds) for `target_sim_id`.
    #[inline]
    pub fn target_cooldown_remaining_s(&self, target_sim_id: u32) -> f32 {
        self.per_target_cooldown_s
            .get(&target_sim_id)
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0)
    }

    /// Arms or extends `target_sim_id`'s anti-stunlock cooldown (strictly floored at `>= 3.5 s`).
    /// Call strictly after a defender **fails** a stagger save (resisted hits must NOT arm this).
    /// Non-finite `cooldown_s` inputs fall back safely to [`TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S`].
    pub fn record_target_stagger_cooldown(&mut self, target_sim_id: u32, cooldown_s: f32) {
        let sanitized = if cooldown_s.is_finite() {
            cooldown_s
        } else {
            TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S
        };
        let clamped = sanitized.max(TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S);
        let entry = self.per_target_cooldown_s.entry(target_sim_id).or_insert(0.0);
        *entry = if entry.is_finite() {
            entry.max(clamped)
        } else {
            clamped
        };
    }

    /// Resolves a deterministic d20 save for `threat` and arms `target_sim_id`'s `>= 3.5 s`
    /// anti-stunlock cooldown **strictly when the save fails** (resisted or immune hits leave
    /// cooldown unarmed, matching Lane A `engine/rules/src/stagger.rs`).
    ///
    /// Returns `(chosen_save, staggered)`.
    pub fn resolve_save_and_record_cooldown(
        &mut self,
        threat: &TelosStaggerThreat,
        fort_bonus: i32,
        reflex_bonus: i32,
        will_bonus: i32,
        d20_roll: u8,
        defender_immune: bool,
    ) -> (tsl_rules::Save, bool) {
        let (save, staggered) = threat.resolve_deterministic_save_with_bonuses(
            fort_bonus,
            reflex_bonus,
            will_bonus,
            d20_roll,
            defender_immune,
        );
        if staggered {
            self.record_target_stagger_cooldown(
                threat.target_sim_id,
                threat.anti_stunlock_cooldown_s,
            );
        }
        (save, staggered)
    }

    /// Pushes an arbitrary [`TelosStaggerThreat`] event onto the bounded outbound queue.
    /// Enforces [`MAX_PENDING_STAGGER_EVENTS`] (`64`) by dropping oldest entries on overflow so
    /// undrained queues can never grow unboundedly.
    pub fn push(&mut self, threat: TelosStaggerThreat) {
        if self.events.len() >= MAX_PENDING_STAGGER_EVENTS {
            let excess = self.events.len() - MAX_PENDING_STAGGER_EVENTS + 1;
            self.events.drain(..excess);
        }
        self.events.push(threat);
    }

    /// Emits an impact event while respecting active anti-stunlock cooldowns:
    /// - If `target_sim_id` is already within its `>= 3.5 s` cooldown (from a prior **failed**
    ///   save), emits `SuppressedByCooldown` (never stunlocking the defender!).
    /// - Otherwise emits `Impact` **without pre-arming cooldown**: callers evaluate the d20 save
    ///   and call [`Self::record_target_stagger_cooldown`] (or [`Self::resolve_save_and_record_cooldown`])
    ///   strictly when the save FAILS so resisted hits never suppress subsequent staggers.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_impact_or_cooldown(
        &mut self,
        threat_id: u64,
        kind: TelosStaggerThreatKind,
        attacker_sim_id: u32,
        target_sim_id: u32,
        origin_pos: Vec3,
        impact_pos: Vec3,
        save_dc: i32,
        attacker_level: u8,
        attacker_stat_mod: i32,
    ) -> TelosStaggerThreat {
        let phase = if self.is_target_on_stagger_cooldown(target_sim_id) {
            TelosStaggerThreatPhase::SuppressedByCooldown
        } else {
            TelosStaggerThreatPhase::Impact
        };
        let ev = TelosStaggerThreat::new(
            threat_id,
            kind,
            phase,
            attacker_sim_id,
            target_sim_id,
            origin_pos,
            impact_pos,
            save_dc,
            attacker_level,
            attacker_stat_mod,
            0.0,
        );
        self.push(ev);
        ev
    }

    /// Drains all pending [`TelosStaggerThreat`] events emitted since the previous drain.
    pub fn drain(&mut self) -> Vec<TelosStaggerThreat> {
        std::mem::take(&mut self.events)
    }

    /// Read-only peek at queued events without draining.
    #[inline]
    pub fn pending(&self) -> &[TelosStaggerThreat] {
        &self.events
    }

    /// Clears all pending events and anti-stunlock cooldowns (call on module transition / reset).
    pub fn clear(&mut self) {
        self.per_target_cooldown_s.clear();
        self.events.clear();
    }
}

/// Internal per-mercenary in-flight stagger windup tracker.
#[derive(Clone, Copy, Debug)]
struct ActiveMercStaggerWindup {
    threat_id: u64,
    kind: TelosStaggerThreatKind,
    target_sim_id: u32,
    origin_pos: Vec3,
    impact_pos: Vec3,
    save_dc: i32,
    attacker_level: u8,
    attacker_stat_mod: i32,
    windup_total_s: f32,
    elapsed_s: f32,
}

// ============================================================================
// 7. Tactical Input Snapshots & Directive Output Types
// ============================================================================

/// Immutable per-frame snapshot of one mercenary / warbot fed into [`TelosMercTacticsController`].
#[derive(Clone, Debug)]
pub struct MercActorSnapshot {
    pub sim_id: u32,
    pub creature_inst: Option<usize>,
    pub tag: String,
    pub resref: String,
    pub name: String,
    pub group: MercGroupId,
    pub role: MercCombatRole,
    pub pos: Vec3,
    pub facing: f32,
    pub hp: i32,
    pub max_hp: i32,
    /// Creature combat level (`0` = unspecified, resolved via party/role fallback).
    pub combat_level: u8,
    pub alive: bool,
    /// Authoritative `tsl-sim` hostile faction check (`faction == HOSTILE (1)` / `reputation <= 10`).
    /// HARD QUEST-SAFETY GATE: neutral pre-dialogue actors (`233_mercdm`, `233_mercc`, `rod_killer`,
    /// `dev_killer`) MUST stay `Idle` until vanilla scripts (`a_mercdattack`, `a_mercattack`, `a_rodkill`)
    /// flip them hostile!
    pub is_faction_hostile: bool,
    /// True once actively engaged in combat (or woken by Sentry Alarm / Full Camp Alert once hostile!).
    pub engaged_hostile: bool,
    pub in_attack_swing: bool,
    /// Remaining anti-backpedal lock duration (s) applied by Forward Dodge + `X` lunge (suppresses
    /// backwards kite/retreat while `> 0.0`). Merged with [`TelosMercTacticsController::apply_backpedal_lock`].
    pub backpedal_lock_s: f32,
    pub force_cc: ForceInterruptFlags,
    pub loadout: MercWeaponLoadout,
}

/// Immutable per-frame snapshot of one living party member (Exile, Atton, Kreia, Bao-Dur).
#[derive(Clone, Copy, Debug)]
pub struct PartyThreatSnapshot {
    pub sim_id: u32,
    pub pos: Vec3,
    pub facing: f32,
    /// Party member combat level (`0` = unspecified, defers to actor level).
    pub combat_level: u8,
    pub alive: bool,
    pub is_melee_threat: bool,
    pub is_player_leader: bool,
}

/// Explicit tactical FSM state of a Telos mercenary or combat droid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MercTacticalState {
    Idle,
    ForceInterrupted,
    /// Triggered across all 3 patrol groups when a sentry droid escapes back to report the party!
    SearchAndHunt { search_target: Vec3 },
    /// Uphill minefield marksmen holding the ridge crest and firing down into the minefield.
    HighGroundHold { ridge_anchor: Vec3 },
    /// Droid Master holding rear cover behind her combat droids while issuing overdrive orders.
    DroidMasterRearCover { cover_pos: Vec3 },
    /// Combat droids advancing in front of the Droid Master as a coordinated fire screen.
    DroidScreenAdvance { screen_pos: Vec3 },
    CrossfireFlank { assigned_angle_rad: f32, target_pos: Vec3 },
    CrossfireSuppress { assigned_angle_rad: f32, hold_pos: Vec3 },
    RangedKite { escape_pos: Vec3, threat_id: u32 },
    CqcMeleeEngage { target_id: u32 },
    SprintingToSwoop { bike_index: usize, bike_pos: Vec3 },
    MountedOnSwoop { bike_index: usize },
    DismountRecovery,
}

/// Readable, paced military tactical callout kinds (mapped to KOTOR II SoundSet battle cries/taunts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TacticalCalloutKind {
    FlankLeft,
    FlankRight,
    SuppressingFire,
    TacticalFallback,
    DrawingBlade,
    MountingSwoop,
    SentryAlarmHunt,
    DroidOverdrive,
    HoldTheRidge,
    BountyCriminalTaunt,
    LeaderNoQuarter,
    FlushCover,
}

impl TacticalCalloutKind {
    /// Authentic KOTOR II `soundset.2da` entry index (`0..=2` Battle Cry, `15` Taunt).
    #[inline]
    pub fn soundset_entry(self) -> u16 {
        match self {
            Self::FlankLeft | Self::FlankRight | Self::SentryAlarmHunt => 0,
            Self::SuppressingFire | Self::HoldTheRidge | Self::DroidOverdrive => 1,
            Self::TacticalFallback => 2,
            Self::DrawingBlade
            | Self::MountingSwoop
            | Self::BountyCriminalTaunt
            | Self::LeaderNoQuarter
            | Self::FlushCover => 15,
        }
    }

    /// Optional custom Wave 4D voice-acting WAV resref (`pack/override/pr_tel_vo_mrc0*.wav`)
    /// for signature Telos Surface mercenary tactical callouts.
    #[inline]
    pub fn custom_vo_resref(self) -> Option<&'static str> {
        match self {
            Self::SentryAlarmHunt => Some("pr_tel_vo_mrc01"),
            Self::FlankLeft => Some("pr_tel_vo_mrc02"),
            Self::HoldTheRidge => Some("pr_tel_vo_mrc03"),
            Self::LeaderNoQuarter => Some("pr_tel_vo_mrc04"),
            _ => None,
        }
    }

    /// Concise combat callout text (for optional combat log / HUD bark).
    #[inline]
    pub fn bark_text(self) -> &'static str {
        match self {
            Self::FlankLeft => "Flanking left! Catch them in a crossfire!",
            Self::FlankRight => "Moving right flank! Box them in!",
            Self::SuppressingFire => "Pinning them down -- keep firing!",
            Self::TacticalFallback => "Falling back -- keep distance!",
            Self::DrawingBlade => "Too close -- drawing vibroblade!",
            Self::MountingSwoop => "Grabbing a swoop! Watch my six!",
            Self::SentryAlarmHunt => "Sentry spotted hostiles! All squads -- hunt them down!",
            Self::DroidOverdrive => "Overclocking war droids -- focus fire!",
            Self::HoldTheRidge => "Hold the ridge! Force them through the mines!",
            Self::BountyCriminalTaunt => "TSF couldn't hold us -- neither will you!",
            Self::LeaderNoQuarter => "Enough games! Cut them down -- no quarter!",
            Self::FlushCover => "Flush them out of cover -- concussion out!",
        }
    }
}

/// Emits the authentic KOTOR II 3D SoundSet (or custom Wave 4D VO bark) callout onto [`sound_calls`].
pub fn emit_tactical_callout_audio(sim_id: u32, kind: TacticalCalloutKind, hp: i16) {
    if hp > 0
        && let Some(vo) = kind.custom_vo_resref()
    {
        sound_calls::push(sound_calls::Call::Bark {
            over: Some(sim_id),
            sound: vo.to_string(),
            at: None,
        });
        return;
    }
    sound_calls::push(sound_calls::Call::SoundSet {
        object: sim_id,
        entry: kind.soundset_entry(),
        server: Some((hp <= 0, hp)),
    });
}

/// Per-mercenary output directive produced every tick by [`TelosMercTacticsController`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MercTacticalDirective {
    pub sim_id: u32,
    pub creature_inst: Option<usize>,
    pub group: MercGroupId,
    pub role: MercCombatRole,
    pub state: MercTacticalState,
    pub active_weapon: ActiveWeaponMode,
    pub combat_stats: ActiveWeaponCombatStats,
    pub weapon_swap: Option<WeaponSwapEvent>,
    pub move_target: Option<Vec3>,
    pub move_speed_mps: f32,
    pub is_backpedal_kite: bool,
    /// True while pinned by Forward Dodge + `X` (`backpedal_lock_s > 0.0`), blocking backwards kite/retreat.
    pub backpedal_locked: bool,
    /// Mandatory speed-matched combat locomotion animation hint whenever translating (`None` when stationary).
    /// Non-thruster moving combatants always receive a `run`/`crun`/`runss` (`0x2714`) hint to prevent skating.
    pub move_anim: Option<CombatMoveAnimHint>,
    pub aim_target_id: Option<u32>,
    pub aim_facing_rad: f32,
    pub allow_ranged_burst: bool,
    pub burst_cadence_mult: f32,
    pub allow_melee_attack: bool,
    pub is_cornered: bool,
    /// Dynamic tactical attack bonus from High Ground (+2), Leader Command Aura (+2), or Droid Overdrive (+3).
    pub tactical_attack_bonus: i32,
    /// Optional hardened boss/mini-boss tuning profile for this unit (`TsfBountyCriminal`, `MercenaryLeader`, etc.).
    pub boss_tuning: Option<BossEncounterTuning>,
    /// Live post-Peragus skill-expression HP & counter-parry profile computed for this combatant.
    pub skill_profile: TelosSkillExpressionProfile,
    /// Overflow-safe scaled max HP computed via [`scale_hit_points`] for this unit's live tier & level.
    pub scaled_max_hp: i32,
    /// True when coordinated anti-turtle flank pinch / guard-break / cover flush pressure is active.
    pub anti_turtle_flush_active: bool,
    /// True strictly on the frame a boss (`MercenaryLeader` / `TsfBountyCriminal`) triggers Phase-2 Surge.
    pub boss_phase_shift_triggered: bool,
    pub callout: Option<TacticalCalloutKind>,
    pub mount_request: Option<SwoopMountRequest>,
    /// True while riding a swoop bike -- ground AI & weapon swaps yield completely to `SwoopDrivebyState`.
    pub suppress_ground_ai: bool,
}

/// Aggregated result of one [`TelosMercTacticsController`] update.
#[derive(Clone, Debug, Default)]
pub struct TelosMercTickResult {
    pub directives: Vec<MercTacticalDirective>,
    pub sentry_directives: Vec<SentryDroidDirective>,
    pub weapon_swaps: Vec<WeaponSwapEvent>,
    pub mount_requests: Vec<SwoopMountRequest>,
    pub droid_buff_orders: Vec<DroidMasterBuffOrder>,
    pub callouts: Vec<(u32, TacticalCalloutKind)>,
    /// Save-gated stagger events drained exactly once for this tick (single-delivery contract:
    /// `tick_campaign` drains `stagger_queue` into this field so callers reading `result.stagger_threats`
    /// never leak queued events and never receive duplicates).
    pub stagger_threats: Vec<TelosStaggerThreat>,
    /// Total overflow-safe scaled HP budget across all active squad directives on this tick.
    pub squad_scaled_hp_budget: i64,
    pub alert_status: CampaignAlertStatus,
}

// ============================================================================
// 8. Internal Per-Mercenary Memory & Core Squad Tactical Controller
// ============================================================================

#[derive(Clone, Debug)]
struct MercMemory {
    active_weapon: ActiveWeaponMode,
    weapon_swap_cd_s: f32,
    melee_commit_s: f32,
    state: MercTacticalState,
    flank_angle_rad: Option<f32>,
    flank_target: Option<Vec3>,
    flank_commit_s: f32,
    kite_commit_s: f32,
    kite_target: Option<Vec3>,
    no_los_accum_s: f32,
    callout_cd_s: f32,
    was_mounted: bool,
    dismount_recovery_s: f32,
    remount_cd_s: f32,
    reserved_bike: Option<usize>,
    last_burst_order: u64,
    phase_two_triggered: bool,
    droid_buff_cd_s: f32,
    active_stagger: Option<ActiveMercStaggerWindup>,
    stagger_ability_cd_s: f32,
    /// Remaining stagger punish lock (s) after the player Perfect Parries this merc's heavy threat.
    stagger_punish_s: f32,
}

impl MercMemory {
    fn new(role: MercCombatRole, has_ranged: bool) -> Self {
        let initial_weapon = if role.is_ranged_primary() && has_ranged {
            ActiveWeaponMode::Ranged
        } else {
            ActiveWeaponMode::Melee
        };
        Self {
            active_weapon: initial_weapon,
            weapon_swap_cd_s: 0.0,
            melee_commit_s: 0.0,
            state: MercTacticalState::Idle,
            flank_angle_rad: None,
            flank_target: None,
            flank_commit_s: 0.0,
            kite_commit_s: 0.0,
            kite_target: None,
            no_los_accum_s: 0.0,
            callout_cd_s: 0.0,
            was_mounted: false,
            dismount_recovery_s: 0.0,
            remount_cd_s: 0.0,
            reserved_bike: None,
            last_burst_order: 0,
            phase_two_triggered: false,
            droid_buff_cd_s: 1.5, // First Droid Master overdrive fires promptly once engaged!
            active_stagger: None,
            stagger_ability_cd_s: 0.0,
            stagger_punish_s: 0.0,
        }
    }
}

/// Stateful Escalating Military Fireteam & Campaign Controller for Telos Surface (`231tel` / `233tel`).
#[derive(Clone, Debug)]
pub struct TelosMercTacticsController {
    pub config: TelosMercConfig,
    mercs: HashMap<u32, MercMemory>,
    sentries: HashMap<u32, SentryAlertState>,
    bike_reservations: HashMap<usize, u32>,
    backpedal_locks: HashMap<u32, f32>,
    anti_turtle_targets: HashMap<u32, AntiTurtleState>,
    stagger_queue: TelosStaggerThreatQueue,
    engaged_patrol_groups: HashSet<MercGroupId>,
    patrol_search_hunt_active: bool,
    last_known_hunt_pos: Option<Vec3>,
    camp_full_alert: bool,
    last_party_centroid: Option<Vec3>,
    squad_callout_cd_s: f32,
    tick_counter: u64,
}

impl Default for TelosMercTacticsController {
    fn default() -> Self {
        Self::new(TelosMercConfig::default())
    }
}

impl TelosMercTacticsController {
    pub fn new(config: TelosMercConfig) -> Self {
        Self {
            config,
            mercs: HashMap::new(),
            sentries: HashMap::new(),
            bike_reservations: HashMap::new(),
            backpedal_locks: HashMap::new(),
            anti_turtle_targets: HashMap::new(),
            stagger_queue: TelosStaggerThreatQueue::new(),
            engaged_patrol_groups: HashSet::new(),
            patrol_search_hunt_active: false,
            last_known_hunt_pos: None,
            camp_full_alert: false,
            last_party_centroid: None,
            squad_callout_cd_s: 0.0,
            tick_counter: 0,
        }
    }

    /// Resets all fireteam memory, sentry states, stagger queues, and bike reservations cleanly.
    pub fn reset(&mut self) {
        self.mercs.clear();
        self.sentries.clear();
        self.bike_reservations.clear();
        self.backpedal_locks.clear();
        self.anti_turtle_targets.clear();
        self.stagger_queue.clear();
        self.engaged_patrol_groups.clear();
        self.patrol_search_hunt_active = false;
        self.last_known_hunt_pos = None;
        self.camp_full_alert = false;
        self.last_party_centroid = None;
        self.squad_callout_cd_s = 0.0;
        self.tick_counter = 0;
    }

    /// Drains any out-of-tick [`TelosStaggerThreat`] events (e.g. queued immediately by
    /// [`Self::notify_parry_against_merc`] or [`Self::notify_target_dodged_threat`]).
    ///
    /// **Single-Delivery Contract:** [`Self::tick_campaign`] drains this same queue into
    /// `TelosMercTickResult::stagger_threats` each tick, so reading `result.stagger_threats`
    /// never leaks memory and calling `drain_stagger_threats()` out-of-tick never duplicates events.
    pub fn drain_stagger_threats(&mut self) -> Vec<TelosStaggerThreat> {
        self.stagger_queue.drain()
    }

    /// Cross-controller anti-stunlock bridge: arms or extends `target_sim_id`'s anti-stunlock
    /// immunity cooldown (`>= 3.5 s`) strictly when `target_sim_id` **fails** a stagger save
    /// (from this controller, `SwoopDrivebyState`, or `RedeemedPlaytest`). Resisted hits must NOT
    /// call this method.
    pub fn record_target_stagger_cooldown(&mut self, target_sim_id: u32, cooldown_s: f32) {
        self.stagger_queue
            .record_target_stagger_cooldown(target_sim_id, cooldown_s);
    }

    /// Evaluates a deterministic d20 save for `threat` and arms `target_sim_id`'s `>= 3.5 s`
    /// anti-stunlock cooldown strictly if the save fails (resisted hits leave cooldown unarmed).
    pub fn resolve_stagger_save_and_record_cooldown(
        &mut self,
        threat: &TelosStaggerThreat,
        fort_bonus: i32,
        reflex_bonus: i32,
        will_bonus: i32,
        d20_roll: u8,
        defender_immune: bool,
    ) -> (tsl_rules::Save, bool) {
        self.stagger_queue.resolve_save_and_record_cooldown(
            threat,
            fort_bonus,
            reflex_bonus,
            will_bonus,
            d20_roll,
            defender_immune,
        )
    }

    /// Returns remaining Perfect-Parry stagger punish recovery time (seconds) on `sim_id`.
    #[inline]
    pub fn stagger_punish_remaining_s(&self, sim_id: u32) -> f32 {
        self.mercs
            .get(&sim_id)
            .map_or(0.0, |mm| mm.stagger_punish_s)
    }

    /// Returns live snapshots of every currently winding-up mercenary stagger telegraph for HUD/VFX display.
    pub fn active_stagger_telegraphs(&self) -> Vec<TelosStaggerThreat> {
        self.mercs
            .iter()
            .filter_map(|(&sim_id, mem)| {
                let w = mem.active_stagger?;
                let rem = (w.windup_total_s - w.elapsed_s).max(0.0);
                Some(
                    TelosStaggerThreat::new(
                        w.threat_id,
                        w.kind,
                        TelosStaggerThreatPhase::Telegraphing,
                        sim_id,
                        w.target_sim_id,
                        w.origin_pos,
                        w.impact_pos,
                        w.save_dc,
                        w.attacker_level,
                        w.attacker_stat_mod,
                        rem,
                    )
                    .with_stagger_window(w.windup_total_s),
                )
            })
            .collect()
    }

    /// Returns `true` while `target_sim_id` is protected by the `>= 3.5 s` anti-stunlock cooldown.
    #[inline]
    pub fn is_target_on_stagger_cooldown(&self, target_sim_id: u32) -> bool {
        self.stagger_queue.is_target_on_stagger_cooldown(target_sim_id)
    }

    /// Returns remaining anti-stunlock immunity time (seconds) for `target_sim_id`.
    #[inline]
    pub fn target_stagger_cooldown_remaining_s(&self, target_sim_id: u32) -> f32 {
        self.stagger_queue.target_cooldown_remaining_s(target_sim_id)
    }

    /// Notifies the controller that the player parried or deflected an active windup from `attacker_sim_id`.
    ///
    /// - Only succeeds when the active windup is `parryable` (Heavy Repeater focus burst or Heavy Melee cleave;
    ///   concussion grenade volleys are non-parryable and must be dodged).
    /// - On `is_perfect_parry == true`, emits [`TelosStaggerThreatPhase::ReversedOnPerfectParry`] with
    ///   `reversed_onto_attacker = true` and opens a `1.4 s` punish window on the attacker.
    /// - On standard parry, emits [`TelosStaggerThreatPhase::NegatedByParry`].
    pub fn notify_parry_against_merc(
        &mut self,
        attacker_sim_id: u32,
        is_perfect_parry: bool,
    ) -> Option<TelosStaggerThreat> {
        let w = {
            let mem = self.mercs.get_mut(&attacker_sim_id)?;
            let active = mem.active_stagger?;
            if !active.kind.parryable() {
                return None;
            }
            mem.active_stagger = None;
            mem.stagger_ability_cd_s = active
                .kind
                .attacker_reuse_cooldown_s()
                .max(if is_perfect_parry { 7.5 } else { 5.5 });
            if is_perfect_parry {
                mem.stagger_punish_s = mem
                    .stagger_punish_s
                    .max(TELOS_PERFECT_PARRY_PUNISH_WINDOW_S);
                mem.kite_commit_s = 0.0;
                mem.kite_target = None;
                mem.flank_commit_s = 0.0;
                mem.state = MercTacticalState::ForceInterrupted;
            }
            active
        };
        let (phase, resolved_target) = if is_perfect_parry {
            (TelosStaggerThreatPhase::ReversedOnPerfectParry, attacker_sim_id)
        } else {
            (TelosStaggerThreatPhase::NegatedByParry, w.target_sim_id)
        };
        let ev = TelosStaggerThreat::new(
            w.threat_id,
            w.kind,
            phase,
            attacker_sim_id,
            resolved_target,
            w.origin_pos,
            w.impact_pos,
            w.save_dc,
            w.attacker_level,
            w.attacker_stat_mod,
            0.0,
        )
        .with_stagger_window(w.windup_total_s);
        self.stagger_queue.push(ev);
        Some(ev)
    }

    /// Notifies the controller that `target_sim_id` executed an evade/dodge through an active
    /// dodgeable stagger windup (optionally scoped to a specific `threat_id`), negating it cleanly.
    pub fn notify_target_dodged_threat(
        &mut self,
        target_sim_id: u32,
        threat_id: Option<u64>,
    ) -> Vec<TelosStaggerThreat> {
        let mut negated = Vec::new();
        for (&attacker_id, mem) in &mut self.mercs {
            let Some(w) = mem.active_stagger else {
                continue;
            };
            if w.target_sim_id != target_sim_id || !w.kind.dodgeable() {
                continue;
            }
            if let Some(req_id) = threat_id
                && w.threat_id != req_id
            {
                continue;
            }
            mem.active_stagger = None;
            mem.stagger_ability_cd_s = w.kind.attacker_reuse_cooldown_s();
            let ev = TelosStaggerThreat::new(
                w.threat_id,
                w.kind,
                TelosStaggerThreatPhase::NegatedByDodge,
                attacker_id,
                target_sim_id,
                w.origin_pos,
                w.impact_pos,
                w.save_dc,
                w.attacker_level,
                w.attacker_stat_mod,
                0.0,
            )
            .with_stagger_window(w.windup_total_s);
            self.stagger_queue.push(ev);
            negated.push(ev);
        }
        negated
    }

    /// Applies an anti-backpedal pin lock (e.g., [`FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S`] = `2.6 s`
    /// on Forward Dodge + `X` lunge hit), suppressing backwards kite/retreat until it expires.
    pub fn apply_backpedal_lock(&mut self, sim_id: u32, duration_s: f32) {
        if duration_s <= 0.0 {
            return;
        }
        let entry = self.backpedal_locks.entry(sim_id).or_insert(0.0);
        *entry = entry.max(duration_s);
        if let Some(mem) = self.mercs.get_mut(&sim_id) {
            mem.kite_commit_s = 0.0;
            mem.kite_target = None;
        }
    }

    /// Direct runtime combat hook for Forward Dodge + `X` (Light Lunge) hits on Telos mercenaries:
    /// applies the standard [`FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S`] (`2.6 s`) pin lock and returns
    /// the resulting remaining lock duration.
    pub fn on_forward_dodge_light_hit(&mut self, sim_id: u32) -> f32 {
        self.apply_backpedal_lock(sim_id, FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S);
        self.backpedal_lock_remaining(sim_id)
    }

    /// Returns remaining anti-backpedal lock time (s) tracked on the controller for `sim_id`.
    pub fn backpedal_lock_remaining(&self, sim_id: u32) -> f32 {
        self.backpedal_locks.get(&sim_id).copied().unwrap_or(0.0)
    }

    /// Immediately clears any active anti-backpedal lock on `sim_id`.
    pub fn clear_backpedal_lock(&mut self, sim_id: u32) {
        self.backpedal_locks.remove(&sim_id);
    }

    /// Updates optional deep-water bounds dynamically (for `231tel`, prefer `offshore_min_y = Some(325.5)`).
    pub fn set_deep_water_bounds(&mut self, offshore_min_y: Option<f32>, floor_z: Option<f32>) {
        self.config.offshore_deep_water_min_y = offshore_min_y;
        self.config.deep_water_floor_z = floor_z;
    }

    /// Explicitly sets camp-wide full alert (e.g. when entering `233tel` after engaging `231tel` patrol groups).
    pub fn set_camp_full_alert(&mut self, alerted: bool) {
        self.camp_full_alert = alerted;
    }

    pub fn active_weapon_mode(&self, sim_id: u32) -> Option<ActiveWeaponMode> {
        self.mercs.get(&sim_id).map(|m| m.active_weapon)
    }

    pub fn state_of(&self, sim_id: u32) -> Option<MercTacticalState> {
        self.mercs.get(&sim_id).map(|m| m.state)
    }

    pub fn is_patrol_search_hunt_active(&self) -> bool {
        self.patrol_search_hunt_active
    }

    pub fn is_camp_full_alert(&self) -> bool {
        self.camp_full_alert
    }

    fn release_reservation(&mut self, sim_id: u32) {
        if let Some(mem) = self.mercs.get_mut(&sim_id)
            && let Some(bike) = mem.reserved_bike.take()
            && self.bike_reservations.get(&bike) == Some(&sim_id)
        {
            self.bike_reservations.remove(&bike);
        }
    }

    /// Standard per-frame update without sentry droids or minefield hazards (convenience wrapper).
    #[allow(clippy::too_many_arguments)]
    pub fn tick<W: TacticalWalkmesh, S: SwoopMountBridge>(
        &mut self,
        module: &str,
        in_dialog: bool,
        dt: f32,
        mercs: &[MercActorSnapshot],
        party: &[PartyThreatSnapshot],
        walkmesh: &W,
        swoops: &mut S,
    ) -> TelosMercTickResult {
        self.tick_campaign(module, in_dialog, dt, mercs, &[], None, party, walkmesh, swoops)
    }

    /// Full Telos Surface escalating campaign update including Sentry Droid alarm propagation,
    /// Droid Master overdrive coordination, Super-Tough TSF Criminals, Uphill Minefield High-Ground
    /// Hold, Alerted Encampment Elites, Two-Phase Mercenary Leader, and Swoop Bike Mounting!
    #[allow(clippy::too_many_arguments)]
    pub fn tick_campaign<W: TacticalWalkmesh, S: SwoopMountBridge>(
        &mut self,
        module: &str,
        in_dialog: bool,
        dt: f32,
        mercs: &[MercActorSnapshot],
        sentries: &[SentryDroidSnapshot],
        minefield_ridge: Option<&MinefieldRidgeZone>,
        party: &[PartyThreatSnapshot],
        walkmesh: &W,
        swoops: &mut S,
    ) -> TelosMercTickResult {
        let mut result = TelosMercTickResult::default();
        if in_dialog || !is_telos_surface_tactical_module(module) {
            for mem in self.mercs.values_mut() {
                mem.active_stagger = None;
            }
            return result;
        }
        let dt = dt.clamp(0.0, 0.25);
        self.tick_counter = self.tick_counter.wrapping_add(1);
        self.squad_callout_cd_s = (self.squad_callout_cd_s - dt).max(0.0);
        self.stagger_queue.tick(dt);

        // 1. Prune dead/despawned mercenaries immediately so quest deaths & bike reservations stay 100% clean.
        let alive_ids: HashSet<u32> = mercs
            .iter()
            .filter(|m| m.alive && m.hp > 0)
            .map(|m| m.sim_id)
            .collect();
        let stale: Vec<u32> = self
            .mercs
            .keys()
            .copied()
            .filter(|id| !alive_ids.contains(id))
            .collect();
        for id in stale {
            self.release_reservation(id);
            self.mercs.remove(&id);
        }

        let living_party: Vec<PartyThreatSnapshot> =
            party.iter().copied().filter(|p| p.alive).collect();
        if living_party.is_empty() {
            return result;
        }

        let party_centroid = compute_party_centroid(&living_party);
        let party_shifted = self.last_party_centroid.is_some_and(|prev| {
            prev.truncate().distance(party_centroid.truncate()) >= self.config.party_shift_replan_m
        });
        if party_shifted || self.last_party_centroid.is_none() {
            self.last_party_centroid = Some(party_centroid);
        }

        // 2. Evaluate Sentry Droid Detection & Return-to-Report -> 3-Group Coordinated Search/Hunt!
        let alarm_fired_now = self.update_sentry_droids(
            sentries,
            mercs,
            &living_party,
            walkmesh,
            &mut result.sentry_directives,
        );
        if self.patrol_search_hunt_active {
            // Keep tracking last known party position whenever any living unit has LOS to the party.
            let any_sees_party = mercs.iter().any(|m| {
                m.alive
                    && m.hp > 0
                    && living_party.iter().any(|p| {
                        m.pos.truncate().distance(p.pos.truncate()) <= self.config.max_engagement_range_m
                            && walkmesh.has_clear_los(m.pos + Vec3::Z * self.config.eye_height_m, p.pos + Vec3::Z * 1.15)
                    })
            });
            if any_sees_party || self.last_known_hunt_pos.is_none() {
                self.last_known_hunt_pos = Some(party_centroid);
            }
        }

        // Track forward patrol engagement & automatic blockade/camp escalation.
        let mut any_camp_engaged = false;
        for m in mercs {
            if !m.alive || m.hp <= 0 || !m.is_faction_hostile {
                continue;
            }
            if m.engaged_hostile {
                if m.group.is_forward_patrol_group() {
                    self.engaged_patrol_groups.insert(m.group);
                }
                if m.group == MercGroupId::AlertedEncampment {
                    any_camp_engaged = true;
                }
            }
        }
        let blockades_prepared =
            self.patrol_search_hunt_active || !self.engaged_patrol_groups.is_empty();
        if any_camp_engaged
            || self.engaged_patrol_groups.len() >= 2
            || (module.eq_ignore_ascii_case("233tel") && blockades_prepared)
        {
            self.camp_full_alert = true;
        }

        // Check live aura leaders: Mercenary Commander (`233_mercc`) & Droid Master (`233_mercdm`).
        let mut leader_alive_uninterrupted = false;
        let mut leader_phase_two = false;
        let mut droid_master_pos_and_id: Option<(u32, Vec3)> = None;
        let mut living_combat_droids: Vec<(u32, Vec3)> = Vec::new();
        for m in mercs {
            if !m.alive || m.hp <= 0 || !m.is_faction_hostile {
                continue;
            }
            if m.role == MercCombatRole::MercenaryLeader {
                if !m.force_cc.is_interrupted() && (m.engaged_hostile || self.camp_full_alert) {
                    leader_alive_uninterrupted = true;
                }
                if m.max_hp > 0 && (m.hp as f32 / m.max_hp as f32) < 0.50 {
                    leader_phase_two = true;
                }
            } else if m.role == MercCombatRole::DroidMaster && !m.force_cc.is_interrupted() {
                droid_master_pos_and_id = Some((m.sim_id, m.pos));
            } else if m.role == MercCombatRole::CombatDroid {
                living_combat_droids.push((m.sim_id, m.pos));
            }
        }
        let droid_master_overdrive_active =
            droid_master_pos_and_id.is_some() && !living_combat_droids.is_empty();

        // 2b. Resolve party peak combat level & step coordinated anti-turtle flank-and-flush timers.
        let party_max_level = living_party
            .iter()
            .map(|p| p.combat_level)
            .max()
            .unwrap_or(0);
        let active_pressure_mercs: Vec<&MercActorSnapshot> = mercs
            .iter()
            .filter(|m| {
                if !m.alive || m.hp <= 0 || !m.is_faction_hostile || m.force_cc.is_interrupted() {
                    return false;
                }
                let in_punish = self
                    .mercs
                    .get(&m.sim_id)
                    .is_some_and(|mm| mm.stagger_punish_s > 0.0);
                if in_punish || swoops.is_creature_mounted(m.sim_id) {
                    return false;
                }
                let alert_sentry =
                    self.patrol_search_hunt_active && m.group.is_forward_patrol_group();
                let alert_camp =
                    self.camp_full_alert && m.group == MercGroupId::AlertedEncampment;
                m.engaged_hostile || alert_sentry || alert_camp
            })
            .collect();

        let mut party_flush_decisions: HashMap<u32, SquadFlushDecision> = HashMap::new();
        if active_pressure_mercs.is_empty() {
            self.anti_turtle_targets.clear();
        } else {
            let living_party_ids: HashSet<u32> = living_party.iter().map(|p| p.sim_id).collect();
            self.anti_turtle_targets
                .retain(|pid, _| living_party_ids.contains(pid));
            let mut min_flank_delay_s = ANTI_TURTLE_FLANK_TRIGGER_S;
            let mut min_flush_delay_s = ANTI_TURTLE_FLUSH_TRIGGER_S;
            for &am in &active_pressure_mercs {
                let eff_lvl = resolve_telos_encounter_level(am.combat_level, party_max_level, am.role);
                let prof = TelosSkillExpressionProfile::for_level_and_tier(
                    eff_lvl,
                    am.role.scaling_tier(),
                    am.role.pressure_role(),
                );
                min_flank_delay_s = min_flank_delay_s.min(prof.flank_pinch_delay_s);
                min_flush_delay_s = min_flush_delay_s.min(prof.grenade_flush_delay_s);
            }
            for &p in &living_party {
                let has_any_hostile_los = active_pressure_mercs.iter().any(|am| {
                    am.pos.truncate().distance(p.pos.truncate()) <= self.config.max_engagement_range_m
                        && walkmesh.has_clear_los(
                            am.pos + Vec3::Z * self.config.eye_height_m,
                            p.pos + Vec3::Z * 1.15,
                        )
                });
                let state = self
                    .anti_turtle_targets
                    .entry(p.sim_id)
                    .or_insert_with(|| AntiTurtleState::new([p.pos.x, p.pos.y]));
                let dec = state.step(
                    [p.pos.x, p.pos.y],
                    !has_any_hostile_los,
                    dt,
                    min_flank_delay_s,
                    min_flush_delay_s,
                );
                party_flush_decisions.insert(p.sim_id, dec);
            }
        }
        let anti_turtle_flush_active = party_flush_decisions.values().any(|d| {
            d.flank_pinch_active || d.grenade_flush_ready || d.vanguard_guard_break_active
        });

        result.alert_status = CampaignAlertStatus {
            patrol_search_hunt_active: self.patrol_search_hunt_active,
            blockades_prepared,
            camp_full_alert: self.camp_full_alert,
            leader_command_aura_active: leader_alive_uninterrupted,
            leader_phase_two_active: leader_phase_two,
            droid_master_overdrive_active,
            anti_turtle_flush_active,
        };

        // 3. Query available parked swoop bikes & tick per-merc timers (including anti-backpedal locks).
        self.backpedal_locks.retain(|sim_id, rem| {
            *rem = (*rem - dt).max(0.0);
            *rem > 0.0 && alive_ids.contains(sim_id)
        });
        let available_bikes = swoops.available_parked_swoops();
        let available_bike_set: HashSet<usize> =
            available_bikes.iter().map(|b| b.bike_index).collect();
        self.bike_reservations
            .retain(|bike_idx, sim_id| available_bike_set.contains(bike_idx) && alive_ids.contains(sim_id));

        let mut active_mounted_count = 0usize;
        for m in mercs {
            if !m.alive || m.hp <= 0 {
                continue;
            }
            let mounted = swoops.is_creature_mounted(m.sim_id);
            if mounted {
                active_mounted_count += 1;
            }
            let mem = self
                .mercs
                .entry(m.sim_id)
                .or_insert_with(|| MercMemory::new(m.role, m.loadout.has_ranged()));
            mem.weapon_swap_cd_s = (mem.weapon_swap_cd_s - dt).max(0.0);
            mem.melee_commit_s = (mem.melee_commit_s - dt).max(0.0);
            mem.flank_commit_s = (mem.flank_commit_s - dt).max(0.0);
            mem.kite_commit_s = (mem.kite_commit_s - dt).max(0.0);
            mem.callout_cd_s = (mem.callout_cd_s - dt).max(0.0);
            mem.dismount_recovery_s = (mem.dismount_recovery_s - dt).max(0.0);
            mem.remount_cd_s = (mem.remount_cd_s - dt).max(0.0);
            mem.droid_buff_cd_s = (mem.droid_buff_cd_s - dt).max(0.0);
            mem.stagger_ability_cd_s = (mem.stagger_ability_cd_s - dt).max(0.0);
            mem.stagger_punish_s = (mem.stagger_punish_s - dt).max(0.0);

            if let Some(bike) = mem.reserved_bike
                && !available_bike_set.contains(&bike)
            {
                mem.reserved_bike = None;
            }
            if mem.was_mounted && !mounted {
                mem.was_mounted = false;
                mem.dismount_recovery_s = self.config.swoop_dismount_recovery_s;
                mem.remount_cd_s = self.config.swoop_remount_cooldown_s;
                mem.flank_commit_s = 0.0;
                mem.kite_commit_s = 0.0;
                mem.state = MercTacticalState::DismountRecovery;
            } else if mounted {
                mem.was_mounted = true;
                if let Some(bike) = mem.reserved_bike.take()
                    && self.bike_reservations.get(&bike) == Some(&m.sim_id)
                {
                    self.bike_reservations.remove(&bike);
                }
            }
        }

        let mut active_swoop_commitments = active_mounted_count + self.bike_reservations.len();
        let active_mines: &[MineHazard] = minefield_ridge.map_or(&[], |r| r.mines.as_slice());

        // 4. First pass: classify each living merc/droid into tactical state buckets.
        let mut crossfire_candidates: Vec<usize> = Vec::new();
        let mut directives: Vec<Option<MercTacticalDirective>> = vec![None; mercs.len()];
        let mut alarm_callout_issued = !alarm_fired_now;

        for (idx, m) in mercs.iter().enumerate() {
            if !m.alive || m.hp <= 0 {
                continue;
            }

            let effective_level =
                resolve_telos_encounter_level(m.combat_level, party_max_level, m.role);
            let scaling_tier = m.role.scaling_tier();
            let skill_profile = TelosSkillExpressionProfile::for_level_and_tier(
                effective_level,
                scaling_tier,
                m.role.pressure_role(),
            );
            let scaled_max_hp = scale_hit_points(m.max_hp, effective_level, scaling_tier);
            let boss_tuning = m.role.scaled_boss_tuning(effective_level);
            let aura_bonus = if leader_alive_uninterrupted
                && m.group == MercGroupId::AlertedEncampment
                && m.role != MercCombatRole::MercenaryLeader
            {
                2
            } else if droid_master_overdrive_active && m.role == MercCombatRole::CombatDroid {
                3
            } else {
                0
            };

            // A) Mounted on swoop bike -> yield ground AI cleanly to SwoopDrivebyState!
            if swoops.is_creature_mounted(m.sim_id) {
                let bike_index = match self.mercs.get(&m.sim_id).map(|mm| mm.state) {
                    Some(MercTacticalState::MountedOnSwoop { bike_index })
                    | Some(MercTacticalState::SprintingToSwoop { bike_index, .. }) => bike_index,
                    _ => 0,
                };
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = MercTacticalState::MountedOnSwoop { bike_index };
                }
                let active_weapon = self.mercs.get(&m.sim_id).map_or(ActiveWeaponMode::Ranged, |mm| mm.active_weapon);
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state: MercTacticalState::MountedOnSwoop { bike_index },
                    active_weapon,
                    combat_stats: m.loadout.active_combat_stats(active_weapon),
                    weapon_swap: None,
                    move_target: None,
                    move_speed_mps: 0.0,
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: None,
                    aim_facing_rad: m.facing,
                    allow_ranged_burst: false,
                    burst_cadence_mult: 1.0,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: aura_bonus,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: false,
                    boss_phase_shift_triggered: false,
                    callout: None,
                    mount_request: None,
                    suppress_ground_ai: true,
                });
                continue;
            }

            // Effective combat engagement: HARD GATE on `m.is_faction_hostile` so neutral dialogue NPCs
            // (`233_mercdm`, `233_mercc`, `rod_killer`, `dev_killer`) are NEVER pre-aggro'd before
            // `a_mercdattack` / `a_mercattack` / `a_rodkill` execute!
            let alerted_by_sentry =
                m.is_faction_hostile && self.patrol_search_hunt_active && m.group.is_forward_patrol_group();
            let alerted_by_camp =
                m.is_faction_hostile && self.camp_full_alert && m.group == MercGroupId::AlertedEncampment;
            let effectively_engaged =
                m.is_faction_hostile && (m.engaged_hostile || alerted_by_sentry || alerted_by_camp);

            // B) Pre-hostile / neutral unit -> stay Idle!
            if !effectively_engaged {
                self.release_reservation(m.sim_id);
                let active_weapon = self.mercs.get(&m.sim_id).map_or(ActiveWeaponMode::Ranged, |mm| mm.active_weapon);
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = MercTacticalState::Idle;
                }
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state: MercTacticalState::Idle,
                    active_weapon,
                    combat_stats: m.loadout.active_combat_stats(active_weapon),
                    weapon_swap: None,
                    move_target: None,
                    move_speed_mps: 0.0,
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: None,
                    aim_facing_rad: m.facing,
                    allow_ranged_burst: false,
                    burst_cadence_mult: 1.0,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: 0,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: false,
                    boss_phase_shift_triggered: false,
                    callout: None,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // C) Force Power Interruption (Stun / Whirlwind / Push / Horror / Stasis / Knockdown / Mind Trick)
            //    OR active Perfect-Parry Stagger Punish recovery window (`1.4 s`).
            let in_parry_punish = self
                .mercs
                .get(&m.sim_id)
                .is_some_and(|mm| mm.stagger_punish_s > 0.0);
            if m.force_cc.is_interrupted() || in_parry_punish {
                self.release_reservation(m.sim_id);
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = MercTacticalState::ForceInterrupted;
                    mem.kite_commit_s = 0.0;
                    mem.kite_target = None;
                    mem.flank_commit_s = 0.0;
                    mem.active_stagger = None;
                }
                let active_weapon = self.mercs.get(&m.sim_id).map_or(ActiveWeaponMode::Ranged, |mm| mm.active_weapon);
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state: MercTacticalState::ForceInterrupted,
                    active_weapon,
                    combat_stats: m.loadout.active_combat_stats(active_weapon),
                    weapon_swap: None,
                    move_target: None,
                    move_speed_mps: 0.0,
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: None,
                    aim_facing_rad: m.facing,
                    allow_ranged_burst: false,
                    burst_cadence_mult: 1.0,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: 0,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: false,
                    boss_phase_shift_triggered: false,
                    callout: None,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // D) Post-dismount recovery beat
            if self.mercs.get(&m.sim_id).is_some_and(|mm| mm.dismount_recovery_s > 0.0) {
                let (nearest_p, _) = nearest_threat(m.pos, &living_party);
                let active_weapon = self.mercs.get(&m.sim_id).map_or(ActiveWeaponMode::Ranged, |mm| mm.active_weapon);
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state: MercTacticalState::DismountRecovery,
                    active_weapon,
                    combat_stats: m.loadout.active_combat_stats(active_weapon),
                    weapon_swap: None,
                    move_target: None,
                    move_speed_mps: 0.0,
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: Some(nearest_p.sim_id),
                    aim_facing_rad: yaw_toward(m.pos, nearest_p.pos),
                    allow_ranged_burst: false,
                    burst_cadence_mult: 1.0,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: aura_bonus,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: false,
                    boss_phase_shift_triggered: false,
                    callout: None,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // Check boss Phase-2 Veteran Surge trigger (Mercenary Leader < 50% HP, TSF Criminals < 45% HP)!
            let mut phase_shift_now = false;
            let mut phase_callout: Option<TacticalCalloutKind> = None;
            if let Some(bt) = boss_tuning
                && bt.enrage_hp_ratio > 0.0
                && m.max_hp > 0
                && (m.hp as f32 / m.max_hp as f32) < bt.enrage_hp_ratio
            {
                let already = self.mercs.get(&m.sim_id).is_some_and(|mm| mm.phase_two_triggered);
                if !already {
                    if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                        mem.phase_two_triggered = true;
                    }
                    phase_shift_now = true;
                    phase_callout = Some(if m.role == MercCombatRole::MercenaryLeader {
                        TacticalCalloutKind::LeaderNoQuarter
                    } else {
                        TacticalCalloutKind::BountyCriminalTaunt
                    });
                }
            }
            let in_phase_two = self.mercs.get(&m.sim_id).is_some_and(|mm| mm.phase_two_triggered);

            let (nearest_party, nearest_dist) = nearest_threat(m.pos, &living_party);
            let (nearest_melee_opt, nearest_melee_dist) = nearest_melee_threat(m.pos, &living_party);
            let primary_threat = nearest_melee_opt
                .filter(|_| nearest_melee_dist <= nearest_dist + 1.5)
                .unwrap_or(nearest_party);
            let primary_threat_dist = m.pos.truncate().distance(primary_threat.pos.truncate());
            let primary_flush = party_flush_decisions
                .get(&primary_threat.sim_id)
                .copied()
                .unwrap_or_default();
            let target_turtle_active = primary_flush.flank_pinch_active
                || primary_flush.grenade_flush_ready
                || primary_flush.vanguard_guard_break_active;

            // E) Coordinated 3-Group SEARCH & HUNT when Sentry Droid sounded the alarm and party is still distant/out of LOS!
            let has_direct_los = walkmesh.has_clear_los(
                m.pos + Vec3::Z * self.config.eye_height_m,
                nearest_party.pos + Vec3::Z * 1.15,
            );
            if alerted_by_sentry && (!has_direct_los || nearest_dist > self.config.optimal_rifle_max_m + 2.0) {
                let hunt_target = self.last_known_hunt_pos.unwrap_or(party_centroid);
                let active_weapon = self.mercs.get(&m.sim_id).map_or(ActiveWeaponMode::Ranged, |mm| mm.active_weapon);
                let state = MercTacticalState::SearchAndHunt { search_target: hunt_target };
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = state;
                }
                let callout = if !alarm_callout_issued {
                    alarm_callout_issued = true;
                    self.try_issue_callout(m.sim_id, TacticalCalloutKind::SentryAlarmHunt)
                } else {
                    None
                };
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state,
                    active_weapon,
                    combat_stats: m.loadout.active_combat_stats(active_weapon),
                    weapon_swap: None,
                    move_target: Some(hunt_target),
                    move_speed_mps: m.role.run_speed_mps(),
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: Some(nearest_party.sim_id),
                    aim_facing_rad: yaw_toward(m.pos, hunt_target),
                    allow_ranged_burst: false,
                    burst_cadence_mult: 1.0,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: aura_bonus,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: target_turtle_active,
                    boss_phase_shift_triggered: phase_shift_now,
                    callout: phase_callout.or(callout),
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // F) Uphill Minefield High-Ground Hold (`RidgeMarksman`):
            // Hold ridge crest pouring plunging fire down into the minefield; NEVER walk into own mines!
            if m.role == MercCombatRole::RidgeMarksman
                && let Some(ridge) = minefield_ridge
            {
                let party_below_ridge = living_party
                    .iter()
                    .all(|p| p.pos.z < ridge.ridge_min_z - 0.8);
                if party_below_ridge && nearest_dist > self.config.cqc_swap_dist_m {
                    let prev_state = self.mercs.get(&m.sim_id).map(|mm| mm.state);
                    let hold_pos = self.pick_safe_ridge_anchor(m.pos, ridge, walkmesh);
                    let state = MercTacticalState::HighGroundHold { ridge_anchor: hold_pos };
                    if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                        mem.state = state;
                    }
                    let dist_to_anchor = m.pos.truncate().distance(hold_pos.truncate());
                    let callout = if !matches!(prev_state, Some(MercTacticalState::HighGroundHold { .. })) {
                        self.try_issue_callout(m.sim_id, TacticalCalloutKind::HoldTheRidge)
                    } else {
                        None
                    };
                    let stats = m.loadout.active_combat_stats(ActiveWeaponMode::Ranged);
                    let (target_p, target_d) = pick_best_ranged_target(m.pos, &living_party, walkmesh, self.config.eye_height_m);
                    let los = walkmesh.has_clear_los(m.pos + Vec3::Z * self.config.eye_height_m, target_p.pos + Vec3::Z * 1.15);
                    directives[idx] = Some(MercTacticalDirective {
                        sim_id: m.sim_id,
                        creature_inst: m.creature_inst,
                        group: m.group,
                        role: m.role,
                        state,
                        active_weapon: ActiveWeaponMode::Ranged,
                        combat_stats: stats,
                        weapon_swap: None,
                        move_target: (dist_to_anchor > 0.75).then_some(hold_pos),
                        move_speed_mps: if dist_to_anchor > 0.75 { m.role.run_speed_mps() * 0.8 } else { 0.0 },
                        is_backpedal_kite: false,
                        backpedal_locked: false,
                        move_anim: None,
                        aim_target_id: Some(target_p.sim_id),
                        aim_facing_rad: yaw_toward(m.pos, target_p.pos),
                        allow_ranged_burst: los && target_d <= stats.max_range_m + 4.0,
                        burst_cadence_mult: 0.90, // Disciplined plunging crossfire!
                        allow_melee_attack: false,
                        is_cornered: false,
                        tactical_attack_bonus: aura_bonus + 2, // +2 High-Ground advantage!
                        boss_tuning,
                        skill_profile,
                        scaled_max_hp,
                        anti_turtle_flush_active: target_turtle_active,
                        boss_phase_shift_triggered: phase_shift_now,
                        callout: phase_callout.or(callout),
                        mount_request: None,
                        suppress_ground_ai: false,
                    });
                    continue;
                }
            }

            // G) Droid Master Lady (`233_mercdm`): periodically overcharges & directs her living war droids,
            // holding rear cover behind her droid screen!
            if m.role == MercCombatRole::DroidMaster && !living_combat_droids.is_empty() {
                let mut buff_callout = None;
                let buff_ready = self.mercs.get(&m.sim_id).is_some_and(|mm| mm.droid_buff_cd_s <= 0.0);
                if buff_ready {
                    if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                        mem.droid_buff_cd_s = self.config.droid_master_buff_cooldown_s;
                    }
                    result.droid_buff_orders.push(DroidMasterBuffOrder {
                        master_sim_id: m.sim_id,
                        target_droid_ids: living_combat_droids.iter().map(|&(id, _)| id).collect(),
                        focus_target_id: primary_threat.sim_id,
                        attack_bonus: 3,
                        shield_recharge_hp: 25,
                        speed_mult: 1.18,
                        duration_s: 6.5,
                    });
                    buff_callout = self.try_issue_callout(m.sim_id, TacticalCalloutKind::DroidOverdrive);
                }

                // If not rushed into strict CQC, hold rear cover behind the droid centroid!
                if nearest_dist > self.config.cqc_swap_dist_m {
                    let droid_center = living_combat_droids
                        .iter()
                        .fold(Vec3::ZERO, |acc, &(_, p)| acc + p)
                        / living_combat_droids.len() as f32;
                    let behind_dir = (droid_center.truncate() - party_centroid.truncate()).normalize_or_zero();
                    let behind_dir = if behind_dir.length_squared() > 1e-4 { behind_dir } else { Vec2::X };
                    let desired_xy = droid_center.truncate() + behind_dir * 5.2;
                    let cover_pos = walkmesh
                        .sample_walkable(desired_xy.x, desired_xy.y, m.pos.z)
                        .filter(|_| !is_near_active_mine(desired_xy, active_mines, self.config.mine_safety_margin_m))
                        .map(|gz| Vec3::new(desired_xy.x, desired_xy.y, gz))
                        .filter(|&p| walkmesh.is_direct_path_clear(m.pos, p, self.config.actor_radius_m))
                        .unwrap_or(m.pos);
                    let dist_cover = m.pos.truncate().distance(cover_pos.truncate());
                    let state = MercTacticalState::DroidMasterRearCover { cover_pos };
                    if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                        mem.state = state;
                    }
                    let stats = m.loadout.active_combat_stats(ActiveWeaponMode::Ranged);
                    let los = walkmesh.has_clear_los(
                        m.pos + Vec3::Z * self.config.eye_height_m,
                        primary_threat.pos + Vec3::Z * 1.15,
                    );
                    directives[idx] = Some(MercTacticalDirective {
                        sim_id: m.sim_id,
                        creature_inst: m.creature_inst,
                        group: m.group,
                        role: m.role,
                        state,
                        active_weapon: ActiveWeaponMode::Ranged,
                        combat_stats: stats,
                        weapon_swap: None,
                        move_target: (dist_cover > 1.2).then_some(cover_pos),
                        move_speed_mps: if dist_cover > 1.2 { m.role.run_speed_mps() } else { 0.0 },
                        is_backpedal_kite: nearest_dist < 7.5,
                        backpedal_locked: false,
                        move_anim: None,
                        aim_target_id: Some(primary_threat.sim_id),
                        aim_facing_rad: yaw_toward(m.pos, primary_threat.pos),
                        allow_ranged_burst: los && primary_threat_dist <= stats.max_range_m,
                        burst_cadence_mult: boss_tuning.map_or(1.0, |b| b.burst_cadence_mult),
                        allow_melee_attack: false,
                        is_cornered: false,
                        tactical_attack_bonus: aura_bonus,
                        boss_tuning,
                        skill_profile,
                        scaled_max_hp,
                        anti_turtle_flush_active: target_turtle_active,
                        boss_phase_shift_triggered: phase_shift_now,
                        callout: phase_callout.or(buff_callout),
                        mount_request: None,
                        suppress_ground_ai: false,
                    });
                    continue;
                }
            }

            // H) Droid Master's Combat Droids (`233_warbot*`): advance as a disciplined protective fire screen!
            if m.role == MercCombatRole::CombatDroid {
                let anchor_origin = droid_master_pos_and_id.map_or(m.pos, |(_, p)| p);
                let to_party = (party_centroid.truncate() - anchor_origin.truncate()).normalize_or_zero();
                let fwd = if to_party.length_squared() > 1e-4 { to_party } else { Vec2::X };
                let side = Vec2::new(-fwd.y, fwd.x) * if m.sim_id % 2 == 0 { 2.4 } else { -2.4 };
                let screen_xy = party_centroid.truncate() - fwd * 6.8 + side;
                let screen_pos = walkmesh
                    .sample_walkable(screen_xy.x, screen_xy.y, m.pos.z)
                    .map(|gz| Vec3::new(screen_xy.x, screen_xy.y, gz))
                    .unwrap_or(m.pos);
                let state = MercTacticalState::DroidScreenAdvance { screen_pos };
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = state;
                }
                let dist_screen = m.pos.truncate().distance(screen_pos.truncate());
                let stats = m.loadout.active_combat_stats(ActiveWeaponMode::Ranged);
                let los = walkmesh.has_clear_los(
                    m.pos + Vec3::Z * self.config.eye_height_m,
                    primary_threat.pos + Vec3::Z * 1.15,
                );
                let spd = m.role.run_speed_mps() * if droid_master_overdrive_active { 1.18 } else { 1.0 };
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state,
                    active_weapon: ActiveWeaponMode::Ranged,
                    combat_stats: stats,
                    weapon_swap: None,
                    move_target: (dist_screen > 1.35).then_some(screen_pos),
                    move_speed_mps: if dist_screen > 1.35 { spd } else { 0.0 },
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: Some(primary_threat.sim_id),
                    aim_facing_rad: yaw_toward(m.pos, primary_threat.pos),
                    allow_ranged_burst: los && primary_threat_dist <= stats.max_range_m,
                    burst_cadence_mult: if droid_master_overdrive_active { 0.85 } else { 1.05 },
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: aura_bonus,
                    boss_tuning: None,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: target_turtle_active,
                    boss_phase_shift_triggered: false,
                    callout: None,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // I) Opportunistic Swoop Bike Mounting (strictly quest-safe filter + unengaged + <= 14 m to parked bike)
            let effective_backpedal_lock_s = m
                .backpedal_lock_s
                .max(self.backpedal_locks.get(&m.sim_id).copied().unwrap_or(0.0));
            if is_swoop_mount_eligible_actor(&m.tag, &m.resref, m.role)
                && let Some(dir) = self.evaluate_swoop_opportunity(
                    m,
                    nearest_dist,
                    nearest_party.pos,
                    effective_backpedal_lock_s,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    &living_party,
                    &available_bikes,
                    active_mines,
                    walkmesh,
                    swoops,
                    &mut active_swoop_commitments,
                )
            {
                directives[idx] = Some(dir);
                continue;
            }

            // J) Dynamic Close-Range Melee Swap + Ranged Kiting + Vanguard Melee evaluation
            let (weapon_swap, active_weapon, is_cornered, kite_escape) = self.evaluate_weapon_and_kite(
                m,
                primary_threat,
                primary_threat_dist,
                nearest_dist,
                effective_backpedal_lock_s,
                in_phase_two,
                &living_party,
                active_mines,
                minefield_ridge,
                walkmesh,
            );

            let aim_yaw = yaw_toward(m.pos, primary_threat.pos);
            let cadence_base = boss_tuning.map_or(1.0, |b| b.burst_cadence_mult)
                * if in_phase_two { 0.86 } else { 1.0 }
                * if leader_alive_uninterrupted && m.group == MercGroupId::AlertedEncampment {
                    0.90
                } else {
                    1.0
                };

            // Case 1: Active Melee CQC mode (VanguardMelee, Phase-2 Leader rush, or dynamically swapped veteran!)
            if active_weapon == ActiveWeaponMode::Melee {
                let state = MercTacticalState::CqcMeleeEngage {
                    target_id: primary_threat.sim_id,
                };
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = state;
                    mem.flank_commit_s = 0.0;
                    mem.kite_commit_s = 0.0;
                }
                let callout = phase_callout.or_else(|| {
                    if weapon_swap.is_some() {
                        self.try_issue_callout(m.sim_id, TacticalCalloutKind::DrawingBlade)
                    } else {
                        None
                    }
                });
                let stats = m.loadout.active_combat_stats(ActiveWeaponMode::Melee);
                let chase_blocked_by_mine = is_near_active_mine(
                    primary_threat.pos.truncate(),
                    active_mines,
                    self.config.mine_safety_margin_m,
                );
                let move_target = if primary_threat_dist > stats.ideal_range_m && !chase_blocked_by_mine {
                    Some(primary_threat.pos)
                } else {
                    None
                };
                let speed = m.role.run_speed_mps() * if in_phase_two { 1.08 } else { 1.0 };
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state,
                    active_weapon: ActiveWeaponMode::Melee,
                    combat_stats: stats,
                    weapon_swap,
                    move_target,
                    move_speed_mps: if move_target.is_some() { speed } else { 0.0 },
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: Some(primary_threat.sim_id),
                    aim_facing_rad: aim_yaw,
                    allow_ranged_burst: false,
                    burst_cadence_mult: cadence_base,
                    allow_melee_attack: primary_threat_dist <= stats.max_range_m,
                    is_cornered,
                    tactical_attack_bonus: aura_bonus + if in_phase_two { 2 } else { 0 },
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: target_turtle_active,
                    boss_phase_shift_triggered: phase_shift_now,
                    callout,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // Case 2: Active Ranged Kiting (backpedal / lateral retreat while firing bursts!)
            if let Some(escape_pos) = kite_escape {
                let was_kiting = self
                    .mercs
                    .get(&m.sim_id)
                    .is_some_and(|mm| matches!(mm.state, MercTacticalState::RangedKite { .. }));
                let state = MercTacticalState::RangedKite {
                    escape_pos,
                    threat_id: primary_threat.sim_id,
                };
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = state;
                    mem.kite_target = Some(escape_pos);
                    if !was_kiting {
                        mem.kite_commit_s = self.config.kite_commit_s;
                    }
                    mem.flank_commit_s = 0.0;
                }
                let callout = phase_callout.or_else(|| {
                    if !was_kiting {
                        self.try_issue_callout(m.sim_id, TacticalCalloutKind::TacticalFallback)
                    } else {
                        None
                    }
                });
                let stats = m.loadout.active_combat_stats(ActiveWeaponMode::Ranged);
                let los = walkmesh.has_clear_los(
                    m.pos + Vec3::Z * self.config.eye_height_m,
                    primary_threat.pos + Vec3::Z * 1.15,
                );
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state,
                    active_weapon: ActiveWeaponMode::Ranged,
                    combat_stats: stats,
                    weapon_swap,
                    move_target: Some(escape_pos),
                    move_speed_mps: m.role.run_speed_mps(),
                    is_backpedal_kite: true,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: Some(primary_threat.sim_id),
                    aim_facing_rad: aim_yaw,
                    allow_ranged_burst: los && primary_threat_dist <= stats.max_range_m,
                    burst_cadence_mult: cadence_base * 1.25,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: aura_bonus,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: target_turtle_active,
                    boss_phase_shift_triggered: phase_shift_now,
                    callout,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
                continue;
            }

            // Case 3: Eligible for coordinated Squad Crossfire Flanking & Suppression!
            if weapon_swap.is_some() || phase_shift_now {
                directives[idx] = Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: m.creature_inst,
                    group: m.group,
                    role: m.role,
                    state: MercTacticalState::Idle,
                    active_weapon: ActiveWeaponMode::Ranged,
                    combat_stats: m.loadout.active_combat_stats(ActiveWeaponMode::Ranged),
                    weapon_swap,
                    move_target: None,
                    move_speed_mps: 0.0,
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: Some(primary_threat.sim_id),
                    aim_facing_rad: aim_yaw,
                    allow_ranged_burst: false,
                    burst_cadence_mult: cadence_base,
                    allow_melee_attack: false,
                    is_cornered,
                    tactical_attack_bonus: aura_bonus,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: target_turtle_active,
                    boss_phase_shift_triggered: phase_shift_now,
                    callout: phase_callout,
                    mount_request: None,
                    suppress_ground_ai: false,
                });
            }
            crossfire_candidates.push(idx);
        }

        // 5. Squad Crossfire Sector Assignment for all active ranged fireteam members.
        self.assign_squad_crossfire(
            mercs,
            &crossfire_candidates,
            party_centroid,
            &living_party,
            party_max_level,
            &party_flush_decisions,
            party_shifted,
            leader_alive_uninterrupted,
            active_mines,
            dt,
            walkmesh,
            &mut directives,
        );

        // 6. Disciplined Attack Token Pacing (fair readability).
        self.apply_attack_token_pacing(&mut directives);

        // 6b. Universal Combat-Feel Enforcement:
        //   - Backwards movement (`dot(move_dir, to_player) < -0.25`) strictly capped to 0.40x speed
        //   - `backpedal_lock_s > 0.0` (Forward Dodge + X pin) suppresses backwards retreat/kite
        //   - Every translating non-thruster combatant emits a mandatory speed-matched run clip (`run`/`crun`/`runss`)
        for (idx, dir_opt) in directives.iter_mut().enumerate() {
            let Some(d) = dir_opt.as_mut() else {
                continue;
            };
            let m = &mercs[idx];
            let effective_lock_s = m
                .backpedal_lock_s
                .max(self.backpedal_locks.get(&m.sim_id).copied().unwrap_or(0.0));
            d.backpedal_locked = effective_lock_s > 0.0;

            if d.suppress_ground_ai
                || matches!(
                    d.state,
                    MercTacticalState::Idle
                        | MercTacticalState::ForceInterrupted
                        | MercTacticalState::MountedOnSwoop { .. }
                        | MercTacticalState::DismountRecovery
                )
            {
                d.move_anim = None;
                continue;
            }

            let Some(target) = d.move_target else {
                d.move_anim = None;
                continue;
            };
            if d.move_speed_mps <= 0.01 {
                d.move_target = None;
                d.move_speed_mps = 0.0;
                d.move_anim = None;
                continue;
            }

            let ref_threat_pos = d
                .aim_target_id
                .and_then(|tid| living_party.iter().find(|p| p.sim_id == tid).map(|p| p.pos))
                .unwrap_or_else(|| nearest_threat(m.pos, &living_party).0.pos);
            let move_delta = (target - m.pos).truncate();
            let to_player = (ref_threat_pos - m.pos).truncate();
            let (eff_dir, eff_speed, is_backwards) = apply_enemy_backpedal_movement_rules(
                move_delta,
                to_player,
                d.move_speed_mps,
                effective_lock_s,
            );

            if eff_speed <= 0.01 || eff_dir.length_squared() < 1e-6 {
                d.move_target = None;
                d.move_speed_mps = 0.0;
                d.is_backpedal_kite = false;
                d.move_anim = None;
                match d.state {
                    MercTacticalState::CrossfireFlank { assigned_angle_rad, .. } => {
                        d.state = MercTacticalState::CrossfireSuppress {
                            assigned_angle_rad,
                            hold_pos: m.pos,
                        };
                    }
                    MercTacticalState::RangedKite { .. } => {
                        d.state = MercTacticalState::CrossfireSuppress {
                            assigned_angle_rad: yaw_toward(ref_threat_pos, m.pos),
                            hold_pos: m.pos,
                        };
                    }
                    _ => {}
                }
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.state = d.state;
                }
            } else {
                d.move_speed_mps = eff_speed;
                if is_backwards {
                    d.is_backpedal_kite = true;
                }
                d.move_anim = Some(combat_move_anim_hint(
                    &m.tag,
                    &m.resref,
                    &m.name,
                    m.role,
                    d.move_speed_mps,
                    false,
                ));
            }
        }

        // 6c. Telos Surface Skill-Expression Save-Gated Stagger Windups & Anti-Turtle Flush:
        //   - (a) Heavy Repeater suppressive focus burst (Reflex DC 14+, 0.65 s base windup)
        //   - (b) Veteran / Commander close-range heavy melee cleave (Fortitude DC 16+, 0.55 s base windup)
        //   - (c) Uphill / Blockade & Anti-Turtle concussion grenade flush (Reflex DC 15+, 0.80 s base / 0.72 s flush)
        //   - Every stagger telegraph strictly respects >= 0.45 s windup readability, >= 3.5 s per-target
        //     anti-stunlock immunity, clean Force-CC cancellation, and max 1 active threat per defender.
        let mut active_stagger_targets: HashSet<u32> = self
            .mercs
            .values()
            .filter_map(|mm| mm.active_stagger.map(|w| w.target_sim_id))
            .collect();

        for (idx, dir_opt) in directives.iter_mut().enumerate() {
            let m = &mercs[idx];
            let Some(d) = dir_opt.as_mut() else {
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.active_stagger = None;
                }
                continue;
            };

            let inactive_or_cc = !m.alive
                || m.hp <= 0
                || d.suppress_ground_ai
                || m.force_cc.is_interrupted()
                || matches!(
                    d.state,
                    MercTacticalState::Idle
                        | MercTacticalState::ForceInterrupted
                        | MercTacticalState::MountedOnSwoop { .. }
                        | MercTacticalState::DismountRecovery
                        | MercTacticalState::SprintingToSwoop { .. }
                );
            if inactive_or_cc {
                if let Some(mem) = self.mercs.get_mut(&m.sim_id)
                    && let Some(prev) = mem.active_stagger.take()
                {
                    active_stagger_targets.remove(&prev.target_sim_id);
                }
                continue;
            }

            // Advance any existing windup for this mercenary.
            let existing = self.mercs.get_mut(&m.sim_id).and_then(|mm| mm.active_stagger.take());
            if let Some(mut w) = existing {
                w.elapsed_s += dt;
                w.origin_pos = m.pos;
                let live_target = living_party.iter().copied().find(|p| p.sim_id == w.target_sim_id);
                let Some(tgt) = live_target else {
                    active_stagger_targets.remove(&w.target_sim_id);
                    continue;
                };
                // Melee cleave tracks adjacent target; grenade locks ground ring at throw origin!
                if w.kind != TelosStaggerThreatKind::ConcussionGrenadeVolley {
                    w.impact_pos = tgt.pos;
                }

                if w.elapsed_s < w.windup_total_s {
                    if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                        mem.active_stagger = Some(w);
                    }
                    continue;
                }

                // Windup finished -> resolve impact vs dodge / range / LOS / anti-stunlock cooldown!
                active_stagger_targets.remove(&w.target_sim_id);
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.stagger_ability_cd_s = (w.kind.attacker_reuse_cooldown_s()
                        * d.skill_profile.stagger_cadence_mult)
                        .max(TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S);
                }

                let evaded_by_space = match w.kind {
                    TelosStaggerThreatKind::ConcussionGrenadeVolley => {
                        tgt.pos.truncate().distance(w.impact_pos.truncate()) > w.kind.radius_m()
                    }
                    TelosStaggerThreatKind::VeteranHeavyMeleeCleave => {
                        tgt.pos.truncate().distance(m.pos.truncate()) > w.kind.radius_m() + 0.60
                    }
                    TelosStaggerThreatKind::HeavyRepeaterFocusBurst => {
                        tgt.pos.truncate().distance(m.pos.truncate()) > 22.0
                            || !walkmesh.has_clear_los(
                                m.pos + Vec3::Z * self.config.eye_height_m,
                                tgt.pos + Vec3::Z * 1.15,
                            )
                    }
                    TelosStaggerThreatKind::SwoopRamShockwave => false,
                };

                if evaded_by_space {
                    let ev = TelosStaggerThreat::new(
                        w.threat_id,
                        w.kind,
                        TelosStaggerThreatPhase::NegatedByDodge,
                        m.sim_id,
                        w.target_sim_id,
                        w.origin_pos,
                        w.impact_pos,
                        w.save_dc,
                        w.attacker_level,
                        w.attacker_stat_mod,
                        0.0,
                    )
                    .with_stagger_window(w.windup_total_s);
                    self.stagger_queue.push(ev);
                } else {
                    let _ = self.stagger_queue.emit_impact_or_cooldown(
                        w.threat_id,
                        w.kind,
                        m.sim_id,
                        w.target_sim_id,
                        w.origin_pos,
                        w.impact_pos,
                        w.save_dc,
                        w.attacker_level,
                        w.attacker_stat_mod,
                    );
                    if let Some(last) = self.stagger_queue.events.last_mut() {
                        *last = last.with_stagger_window(w.windup_total_s);
                    }
                }
                continue;
            }

            // Evaluate initiating a new readable windup telegraph when attacker cooldown is ready.
            let (ability_ready, in_phase_two) = self
                .mercs
                .get(&m.sim_id)
                .map_or((false, false), |mm| (mm.stagger_ability_cd_s <= 0.0, mm.phase_two_triggered));
            if !ability_ready {
                continue;
            }
            let Some(tgt_id) = d.aim_target_id else {
                continue;
            };
            if self.stagger_queue.is_target_on_stagger_cooldown(tgt_id)
                || active_stagger_targets.contains(&tgt_id)
            {
                continue;
            }
            let Some(tgt) = living_party.iter().copied().find(|p| p.sim_id == tgt_id) else {
                continue;
            };
            let dist = m.pos.truncate().distance(tgt.pos.truncate());
            let flush_dec = party_flush_decisions
                .get(&tgt_id)
                .copied()
                .unwrap_or_default();
            let anti_turtle_active = flush_dec.flank_pinch_active
                || flush_dec.grenade_flush_ready
                || flush_dec.vanguard_guard_break_active;

            let has_heavy_repeater = m.role == MercCombatRole::HeavyGunner
                || matches!(
                    m.loadout.ranged_base_item,
                    telos_roster::BASE_ITEM_HEAVY_REPEATER
                        | telos_roster::BASE_ITEM_REPEATING_BLASTER
                        | 21
                );
            // Strictly require BOTH Veteran/Commander tier AND attack-token permission (`d.allow_melee_attack`).
            let is_veteran_or_commander = matches!(
                m.role,
                MercCombatRole::VanguardMelee
                    | MercCombatRole::SquadLeader
                    | MercCombatRole::CampElite
                    | MercCombatRole::TsfBountyCriminal
                    | MercCombatRole::MercenaryLeader
            );
            let can_heavy_cleave = is_veteran_or_commander
                && d.active_weapon == ActiveWeaponMode::Melee
                && d.allow_melee_attack
                && dist <= TelosStaggerThreatKind::VeteranHeavyMeleeCleave.radius_m();
            let can_repeater_focus = d.active_weapon == ActiveWeaponMode::Ranged
                && d.allow_ranged_burst
                && has_heavy_repeater
                && (4.5..=19.0).contains(&dist);
            // Gate concussion volleys on active ranged combat state (never while kiting backwards or
            // still in out-of-LOS SearchAndHunt). High-arc anti-turtle cover flushes can lob over
            // obstacles when the defender has camped in cover/guard past `grenade_flush_delay_s`!
            let in_grenade_combat_state = matches!(
                d.state,
                MercTacticalState::HighGroundHold { .. }
                    | MercTacticalState::CrossfireSuppress { .. }
                    | MercTacticalState::CrossfireFlank { .. }
                    | MercTacticalState::DroidMasterRearCover { .. }
                    | MercTacticalState::DroidScreenAdvance { .. }
            );
            let is_grenadier_role = matches!(
                m.role,
                MercCombatRole::RidgeMarksman
                    | MercCombatRole::SquadLeader
                    | MercCombatRole::DroidMaster
                    | MercCombatRole::CombatDroid
                    | MercCombatRole::CampElite
                    | MercCombatRole::TsfBountyCriminal
                    | MercCombatRole::MercenaryLeader
            );
            let can_anti_turtle_flush_grenade = flush_dec.grenade_flush_ready
                && d.active_weapon == ActiveWeaponMode::Ranged
                && in_grenade_combat_state
                && is_grenadier_role
                && (4.5..=20.0).contains(&dist);
            let can_concussion_volley = d.active_weapon == ActiveWeaponMode::Ranged
                && d.allow_ranged_burst
                && in_grenade_combat_state
                && !can_repeater_focus
                && (6.0..=20.0).contains(&dist)
                && is_grenadier_role
                && walkmesh.has_clear_los(
                    m.pos + Vec3::Z * self.config.eye_height_m,
                    tgt.pos + Vec3::Z * 1.15,
                );

            let (chosen_kind, used_cover_flush) = if can_heavy_cleave {
                (Some(TelosStaggerThreatKind::VeteranHeavyMeleeCleave), false)
            } else if can_anti_turtle_flush_grenade
                && matches!(
                    d.skill_profile.pressure_role,
                    SquadPressureRole::GrenadeFlush | SquadPressureRole::CommandAnchor
                )
            {
                (Some(TelosStaggerThreatKind::ConcussionGrenadeVolley), true)
            } else if can_repeater_focus {
                (Some(TelosStaggerThreatKind::HeavyRepeaterFocusBurst), false)
            } else if can_anti_turtle_flush_grenade {
                (Some(TelosStaggerThreatKind::ConcussionGrenadeVolley), true)
            } else if can_concussion_volley {
                (Some(TelosStaggerThreatKind::ConcussionGrenadeVolley), false)
            } else {
                (None, false)
            };

            if let Some(kind) = chosen_kind {
                let non_surge_tactical_bonus =
                    d.tactical_attack_bonus - if in_phase_two { 2 } else { 0 };
                let save_dc = compute_telos_stagger_dc(
                    kind,
                    m.role,
                    in_phase_two,
                    non_surge_tactical_bonus > 0,
                );
                let (attacker_level, attacker_stat_mod) =
                    telos_role_stagger_level(m.role, in_phase_two);
                let threat_id = self.stagger_queue.next_threat_id();
                let windup_total_s = d.skill_profile.resolve_stagger_window_s(
                    kind.as_core_archetype(),
                    anti_turtle_active,
                    in_phase_two,
                );
                let counter_parry_s = d
                    .skill_profile
                    .resolve_counter_parry_window_s(windup_total_s, kind.parryable());
                d.skill_profile.stagger_window_s = windup_total_s;
                d.skill_profile.counter_parry_window_s = counter_parry_s;
                d.anti_turtle_flush_active = d.anti_turtle_flush_active || used_cover_flush;

                if used_cover_flush {
                    if let Some(t_state) = self.anti_turtle_targets.get_mut(&tgt_id) {
                        t_state.consume_flush(ANTI_TURTLE_FLUSH_COOLDOWN_S);
                    }
                    if let Some(dec) = party_flush_decisions.get_mut(&tgt_id) {
                        dec.grenade_flush_ready = false;
                    }
                    if d.callout.is_none() {
                        // High-priority telegraph warning (already rate-limited by ANTI_TURTLE_FLUSH_COOLDOWN_S).
                        d.callout = Some(TacticalCalloutKind::FlushCover);
                        self.squad_callout_cd_s = self.config.callout_squad_cooldown_s;
                        if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                            mem.callout_cd_s = self.config.callout_merc_cooldown_s;
                        }
                    }
                }

                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.active_stagger = Some(ActiveMercStaggerWindup {
                        threat_id,
                        kind,
                        target_sim_id: tgt.sim_id,
                        origin_pos: m.pos,
                        impact_pos: tgt.pos,
                        save_dc,
                        attacker_level,
                        attacker_stat_mod,
                        windup_total_s,
                        elapsed_s: 0.0,
                    });
                }
                active_stagger_targets.insert(tgt.sim_id);
                let telegraph_ev = TelosStaggerThreat::new(
                    threat_id,
                    kind,
                    TelosStaggerThreatPhase::Telegraphing,
                    m.sim_id,
                    tgt.sim_id,
                    m.pos,
                    tgt.pos,
                    save_dc,
                    attacker_level,
                    attacker_stat_mod,
                    windup_total_s,
                )
                .with_stagger_window(windup_total_s);
                self.stagger_queue.push(telegraph_ev);
            }
        }

        // 7. Collect outputs (single-delivery drain of stagger_queue into result.stagger_threats).
        result.stagger_threats = self.stagger_queue.drain();
        for dir in directives.into_iter().flatten() {
            if let Some(swap) = dir.weapon_swap {
                result.weapon_swaps.push(swap);
            }
            if let Some(req) = dir.mount_request {
                result.mount_requests.push(req);
            }
            if let Some(c) = dir.callout {
                result.callouts.push((dir.sim_id, c));
            }
            result.squad_scaled_hp_budget = result
                .squad_scaled_hp_budget
                .saturating_add(i64::from(dir.scaled_max_hp.max(0)));
            result.directives.push(dir);
        }

        result
    }

    /// Evaluates patrolling sentry droids: if a sentry spots the party and makes it back alive to
    /// its parent mercenary group (`<= sentry_report_radius_m`), ALL THREE patrol groups enter
    /// coordinated Search & Hunt mode!
    fn update_sentry_droids<W: TacticalWalkmesh>(
        &mut self,
        sentries: &[SentryDroidSnapshot],
        mercs: &[MercActorSnapshot],
        party: &[PartyThreatSnapshot],
        walkmesh: &W,
        out: &mut Vec<SentryDroidDirective>,
    ) -> bool {
        let mut alarm_fired_now = false;
        for s in sentries {
            // Respect cutscene locks and pre-hostile dialogue state (`tr_hint_mercs`, `tr_hint_sentry`).
            if s.is_cutscene_only || !s.is_faction_hostile {
                continue;
            }
            let entry = self
                .sentries
                .entry(s.sim_id)
                .or_insert(SentryAlertState::Patrolling);

            if !s.alive {
                if !matches!(*entry, SentryAlertState::ReportedAlarm) {
                    *entry = SentryAlertState::DestroyedBeforeReport;
                }
                out.push(SentryDroidDirective {
                    sim_id: s.sim_id,
                    state: *entry,
                    move_target: None,
                    move_speed_mps: 0.0,
                    alarm_triggered_this_tick: false,
                });
                continue;
            }

            match *entry {
                SentryAlertState::Patrolling => {
                    let (nearest_p, dist) = nearest_threat(s.pos, party);
                    let sees_party = dist <= self.config.sentry_detect_range_m
                        && walkmesh.has_clear_los(s.pos + Vec3::Z * 1.1, nearest_p.pos + Vec3::Z * 1.15);
                    if sees_party {
                        let rally = nearest_living_group_merc_pos(s.home_group, s.pos, mercs)
                            .unwrap_or_else(|| default_group_anchor(s.home_group));
                        *entry = SentryAlertState::ReturningToReport {
                            home_group: s.home_group,
                            spotted_party_pos: nearest_p.pos,
                            rally_pos: rally,
                        };
                        out.push(SentryDroidDirective {
                            sim_id: s.sim_id,
                            state: *entry,
                            move_target: Some(rally),
                            move_speed_mps: self.config.sentry_retreat_speed_mps,
                            alarm_triggered_this_tick: false,
                        });
                    } else {
                        out.push(SentryDroidDirective {
                            sim_id: s.sim_id,
                            state: SentryAlertState::Patrolling,
                            move_target: None,
                            move_speed_mps: 0.0,
                            alarm_triggered_this_tick: false,
                        });
                    }
                }
                SentryAlertState::ReturningToReport {
                    home_group,
                    spotted_party_pos,
                    ..
                } => {
                    let Some(live_merc_pos) = nearest_living_group_merc_pos(home_group, s.pos, mercs) else {
                        // Entire parent merc group is already dead -- nobody left to report to!
                        *entry = SentryAlertState::Patrolling;
                        out.push(SentryDroidDirective {
                            sim_id: s.sim_id,
                            state: *entry,
                            move_target: None,
                            move_speed_mps: 0.0,
                            alarm_triggered_this_tick: false,
                        });
                        continue;
                    };
                    let dist_to_merc = s.pos.truncate().distance(live_merc_pos.truncate());
                    if dist_to_merc <= self.config.sentry_report_radius_m {
                        *entry = SentryAlertState::ReportedAlarm;
                        if !self.patrol_search_hunt_active {
                            self.patrol_search_hunt_active = true;
                            alarm_fired_now = true;
                        }
                        self.last_known_hunt_pos = Some(spotted_party_pos);
                        out.push(SentryDroidDirective {
                            sim_id: s.sim_id,
                            state: SentryAlertState::ReportedAlarm,
                            move_target: None,
                            move_speed_mps: 0.0,
                            alarm_triggered_this_tick: alarm_fired_now,
                        });
                    } else {
                        *entry = SentryAlertState::ReturningToReport {
                            home_group,
                            spotted_party_pos,
                            rally_pos: live_merc_pos,
                        };
                        out.push(SentryDroidDirective {
                            sim_id: s.sim_id,
                            state: *entry,
                            move_target: Some(live_merc_pos),
                            move_speed_mps: self.config.sentry_retreat_speed_mps,
                            alarm_triggered_this_tick: false,
                        });
                    }
                }
                SentryAlertState::ReportedAlarm | SentryAlertState::DestroyedBeforeReport => {
                    out.push(SentryDroidDirective {
                        sim_id: s.sim_id,
                        state: *entry,
                        move_target: None,
                        move_speed_mps: 0.0,
                        alarm_triggered_this_tick: false,
                    });
                }
            }
        }
        alarm_fired_now
    }

    /// Picks a safe high-ground ridge firing anchor that stays strictly at `z >= ridge_min_z`
    /// and never steps onto any active friendly mine!
    fn pick_safe_ridge_anchor<W: TacticalWalkmesh>(
        &self,
        merc_pos: Vec3,
        ridge: &MinefieldRidgeZone,
        walkmesh: &W,
    ) -> Vec3 {
        if merc_pos.z >= ridge.ridge_min_z
            && !is_near_active_mine(merc_pos.truncate(), &ridge.mines, self.config.mine_safety_margin_m)
        {
            return merc_pos;
        }
        for i in 0..8 {
            let ang = i as f32 * (TAU / 8.0);
            let cand_xy = merc_pos.truncate() + Vec2::new(ang.cos(), ang.sin()) * 2.5;
            if is_near_active_mine(cand_xy, &ridge.mines, self.config.mine_safety_margin_m) {
                continue;
            }
            if let Some(gz) = walkmesh.sample_walkable(cand_xy.x, cand_xy.y, merc_pos.z)
                && gz >= ridge.ridge_min_z
            {
                let cand = Vec3::new(cand_xy.x, cand_xy.y, gz);
                if walkmesh.is_direct_path_clear(merc_pos, cand, self.config.actor_radius_m) {
                    return cand;
                }
            }
        }
        merc_pos
    }

    /// Evaluates opportunistic swoop bike mounting (Phase A sprint -> Phase B mount handoff).
    #[allow(clippy::too_many_arguments)]
    fn evaluate_swoop_opportunity<W: TacticalWalkmesh, S: SwoopMountBridge>(
        &mut self,
        m: &MercActorSnapshot,
        nearest_threat_dist: f32,
        nearest_threat_pos: Vec3,
        backpedal_lock_s: f32,
        boss_tuning: Option<BossEncounterTuning>,
        skill_profile: TelosSkillExpressionProfile,
        scaled_max_hp: i32,
        party: &[PartyThreatSnapshot],
        available_bikes: &[ParkedSwoopSlot],
        active_mines: &[MineHazard],
        walkmesh: &W,
        swoops: &mut S,
        active_swoop_commitments: &mut usize,
    ) -> Option<MercTacticalDirective> {
        let creature_inst = m.creature_inst?;
        let mem = self.mercs.get(&m.sim_id)?;
        if mem.remount_cd_s > 0.0 || available_bikes.is_empty() {
            return None;
        }

        let to_nearest_threat = (nearest_threat_pos - m.pos).truncate();

        // Case A: Already sprinting toward a reserved parked swoop bike.
        if let Some(bike_idx) = mem.reserved_bike {
            let bike_opt = available_bikes.iter().find(|b| b.bike_index == bike_idx).copied();
            let bike_unsafe = bike_opt.is_none_or(|b| {
                party.iter().any(|p| {
                    p.pos.truncate().distance(b.position.truncate())
                        < self.config.swoop_bike_threat_clearance_m
                })
            });
            let pinned_against_bike = backpedal_lock_s > 0.0
                && bike_opt.is_some_and(|b| {
                    is_moving_backwards_from_player(
                        (b.position - m.pos).truncate(),
                        to_nearest_threat,
                    )
                });
            if nearest_threat_dist <= self.config.swoop_abort_threat_dist_m || bike_unsafe || pinned_against_bike {
                self.release_reservation(m.sim_id);
                *active_swoop_commitments = active_swoop_commitments.saturating_sub(1);
                return None;
            }
            let bike = bike_opt?;
            let dist_to_bike = m.pos.truncate().distance(bike.position.truncate());
            let active_weapon = mem.active_weapon;
            let stats = m.loadout.active_combat_stats(active_weapon);

            if dist_to_bike <= self.config.swoop_mount_trigger_dist_m {
                let req = SwoopMountRequest {
                    sim_id: m.sim_id,
                    creature_inst,
                    bike_index: bike.bike_index,
                    creature_pos: m.pos,
                };
                let accepted = swoops.try_request_mount(
                    req.sim_id,
                    req.creature_inst,
                    req.bike_index,
                    req.creature_pos,
                );
                self.release_reservation(m.sim_id);
                if accepted {
                    if let Some(mm) = self.mercs.get_mut(&m.sim_id) {
                        mm.was_mounted = true;
                        mm.state = MercTacticalState::MountedOnSwoop {
                            bike_index: bike.bike_index,
                        };
                    }
                    return Some(MercTacticalDirective {
                        sim_id: m.sim_id,
                        creature_inst: Some(creature_inst),
                        group: m.group,
                        role: m.role,
                        state: MercTacticalState::MountedOnSwoop {
                            bike_index: bike.bike_index,
                        },
                        active_weapon,
                        combat_stats: stats,
                        weapon_swap: None,
                        move_target: None,
                        move_speed_mps: 0.0,
                        is_backpedal_kite: false,
                        backpedal_locked: false,
                        move_anim: None,
                        aim_target_id: None,
                        aim_facing_rad: bike.facing,
                        allow_ranged_burst: false,
                        burst_cadence_mult: 1.0,
                        allow_melee_attack: false,
                        is_cornered: false,
                        tactical_attack_bonus: 0,
                        boss_tuning,
                        skill_profile,
                        scaled_max_hp,
                        anti_turtle_flush_active: false,
                        boss_phase_shift_triggered: false,
                        callout: None,
                        mount_request: Some(req),
                        suppress_ground_ai: true,
                    });
                } else {
                    if let Some(mm) = self.mercs.get_mut(&m.sim_id) {
                        mm.remount_cd_s = self.config.swoop_mount_reject_cooldown_s;
                    }
                    *active_swoop_commitments = active_swoop_commitments.saturating_sub(1);
                    return None;
                }
            }

            let state = MercTacticalState::SprintingToSwoop {
                bike_index: bike.bike_index,
                bike_pos: bike.position,
            };
            if let Some(mm) = self.mercs.get_mut(&m.sim_id) {
                mm.state = state;
            }
            return Some(MercTacticalDirective {
                sim_id: m.sim_id,
                creature_inst: Some(creature_inst),
                group: m.group,
                role: m.role,
                state,
                active_weapon,
                combat_stats: stats,
                weapon_swap: None,
                move_target: Some(bike.position),
                move_speed_mps: (m.role.run_speed_mps() * 1.12).min(5.2),
                is_backpedal_kite: false,
                backpedal_locked: false,
                move_anim: None,
                aim_target_id: None,
                aim_facing_rad: yaw_toward(m.pos, bike.position),
                allow_ranged_burst: false,
                burst_cadence_mult: 1.0,
                allow_melee_attack: false,
                is_cornered: false,
                tactical_attack_bonus: 0,
                boss_tuning,
                skill_profile,
                scaled_max_hp,
                anti_turtle_flush_active: false,
                boss_phase_shift_triggered: false,
                callout: None,
                mount_request: None,
                suppress_ground_ai: false,
            });
        }

        // Case B: Claim an available parked swoop bike when unengaged & within range.
        if *active_swoop_commitments >= self.config.swoop_max_concurrent_riders {
            return None;
        }
        if nearest_threat_dist <= self.config.swoop_unengaged_threat_min_m || m.in_attack_swing {
            return None;
        }

        let mut best_bike: Option<(f32, ParkedSwoopSlot)> = None;
        for &bike in available_bikes {
            if self.bike_reservations.contains_key(&bike.bike_index) {
                continue;
            }
            let dist = m.pos.truncate().distance(bike.position.truncate());
            if dist > self.config.swoop_mount_detect_range_m {
                continue;
            }
            let bike_threat_dist = party
                .iter()
                .map(|p| p.pos.truncate().distance(bike.position.truncate()))
                .fold(f32::INFINITY, f32::min);
            if bike_threat_dist < self.config.swoop_bike_threat_clearance_m {
                continue;
            }
            if path_crosses_active_mine(m.pos.truncate(), bike.position.truncate(), active_mines, self.config.mine_safety_margin_m) {
                continue;
            }
            if backpedal_lock_s > 0.0
                && is_moving_backwards_from_player(
                    (bike.position - m.pos).truncate(),
                    to_nearest_threat,
                )
            {
                continue;
            }
            if !walkmesh.is_direct_path_clear(m.pos, bike.position, self.config.actor_radius_m) {
                continue;
            }
            let score = (self.config.swoop_mount_detect_range_m - dist) * m.role.swoop_mount_priority();
            if best_bike.is_none_or(|(best_s, _)| score > best_s) {
                best_bike = Some((score, bike));
            }
        }

        let (_, bike) = best_bike?;
        self.bike_reservations.insert(bike.bike_index, m.sim_id);
        *active_swoop_commitments += 1;
        let state = MercTacticalState::SprintingToSwoop {
            bike_index: bike.bike_index,
            bike_pos: bike.position,
        };
        let active_weapon = self.mercs.get(&m.sim_id).map_or(ActiveWeaponMode::Ranged, |mm| mm.active_weapon);
        if let Some(mm) = self.mercs.get_mut(&m.sim_id) {
            mm.reserved_bike = Some(bike.bike_index);
            mm.state = state;
        }
        let callout = self.try_issue_callout(m.sim_id, TacticalCalloutKind::MountingSwoop);

        if m.pos.truncate().distance(bike.position.truncate()) <= self.config.swoop_mount_trigger_dist_m {
            let req = SwoopMountRequest {
                sim_id: m.sim_id,
                creature_inst,
                bike_index: bike.bike_index,
                creature_pos: m.pos,
            };
            let accepted = swoops.try_request_mount(
                req.sim_id,
                req.creature_inst,
                req.bike_index,
                req.creature_pos,
            );
            self.release_reservation(m.sim_id);
            if accepted {
                if let Some(mm) = self.mercs.get_mut(&m.sim_id) {
                    mm.was_mounted = true;
                    mm.state = MercTacticalState::MountedOnSwoop {
                        bike_index: bike.bike_index,
                    };
                }
                return Some(MercTacticalDirective {
                    sim_id: m.sim_id,
                    creature_inst: Some(creature_inst),
                    group: m.group,
                    role: m.role,
                    state: MercTacticalState::MountedOnSwoop {
                        bike_index: bike.bike_index,
                    },
                    active_weapon,
                    combat_stats: m.loadout.active_combat_stats(active_weapon),
                    weapon_swap: None,
                    move_target: None,
                    move_speed_mps: 0.0,
                    is_backpedal_kite: false,
                    backpedal_locked: false,
                    move_anim: None,
                    aim_target_id: None,
                    aim_facing_rad: bike.facing,
                    allow_ranged_burst: false,
                    burst_cadence_mult: 1.0,
                    allow_melee_attack: false,
                    is_cornered: false,
                    tactical_attack_bonus: 0,
                    boss_tuning,
                    skill_profile,
                    scaled_max_hp,
                    anti_turtle_flush_active: false,
                    boss_phase_shift_triggered: false,
                    callout,
                    mount_request: Some(req),
                    suppress_ground_ai: true,
                });
            } else {
                if let Some(mm) = self.mercs.get_mut(&m.sim_id) {
                    mm.remount_cd_s = self.config.swoop_mount_reject_cooldown_s;
                }
                *active_swoop_commitments = active_swoop_commitments.saturating_sub(1);
                return None;
            }
        }

        Some(MercTacticalDirective {
            sim_id: m.sim_id,
            creature_inst: Some(creature_inst),
            group: m.group,
            role: m.role,
            state,
            active_weapon,
            combat_stats: m.loadout.active_combat_stats(active_weapon),
            weapon_swap: None,
            move_target: Some(bike.position),
            move_speed_mps: (m.role.run_speed_mps() * 1.12).min(5.2),
            is_backpedal_kite: false,
            backpedal_locked: false,
            move_anim: None,
            aim_target_id: None,
            aim_facing_rad: yaw_toward(m.pos, bike.position),
            allow_ranged_burst: false,
            burst_cadence_mult: 1.0,
            allow_melee_attack: false,
            is_cornered: false,
            tactical_attack_bonus: 0,
            boss_tuning,
            skill_profile,
            scaled_max_hp,
            anti_turtle_flush_active: false,
            boss_phase_shift_triggered: false,
            callout,
            mount_request: None,
            suppress_ground_ai: false,
        })
    }

    /// Evaluates ranged kiting vectors, cornered detection, and dynamic CQC melee <-> ranged weapon swaps.
    #[allow(clippy::too_many_arguments)]
    fn evaluate_weapon_and_kite<W: TacticalWalkmesh>(
        &mut self,
        m: &MercActorSnapshot,
        primary_threat: PartyThreatSnapshot,
        primary_threat_dist: f32,
        nearest_dist: f32,
        backpedal_lock_s: f32,
        in_phase_two: bool,
        party: &[PartyThreatSnapshot],
        active_mines: &[MineHazard],
        minefield_ridge: Option<&MinefieldRidgeZone>,
        walkmesh: &W,
    ) -> (Option<WeaponSwapEvent>, ActiveWeaponMode, bool, Option<Vec3>) {
        if !m.role.is_ranged_primary() || !m.loadout.has_ranged() {
            if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                mem.active_weapon = ActiveWeaponMode::Melee;
            }
            return (None, ActiveWeaponMode::Melee, false, None);
        }

        let (cur_weapon, swap_cd, melee_commit, was_kiting, kite_commit, prev_flank_angle) = {
            let mem = self.mercs.get(&m.sim_id).unwrap();
            (
                mem.active_weapon,
                mem.weapon_swap_cd_s,
                mem.melee_commit_s,
                matches!(mem.state, MercTacticalState::RangedKite { .. }),
                mem.kite_commit_s,
                mem.flank_angle_rad,
            )
        };

        let backpedal_locked = backpedal_lock_s > 0.0;
        let kite_trigger = m.role.kite_trigger_distance(&self.config);
        let should_probe_kite = !backpedal_locked
            && (nearest_dist <= kite_trigger
                || (was_kiting && (nearest_dist < self.config.kite_safe_exit_dist_m || kite_commit > 0.0)));
        if backpedal_locked
            && let Some(mem) = self.mercs.get_mut(&m.sim_id)
        {
            mem.kite_commit_s = 0.0;
            mem.kite_target = None;
        }
        let min_z_guard = if m.role == MercCombatRole::RidgeMarksman {
            minefield_ridge.map(|r| r.ridge_min_z)
        } else {
            None
        };
        let kite_escape = if should_probe_kite {
            self.find_best_kite_point(
                m.pos,
                primary_threat.pos,
                party,
                prev_flank_angle,
                active_mines,
                min_z_guard,
                walkmesh,
            )
        } else {
            None
        };
        let is_cornered = should_probe_kite && kite_escape.is_none();

        let mut swap_event = None;
        let mut next_weapon = cur_weapon;

        // Bosses (Mercenary Leader in Phase 2, TSF Bounty Criminals) draw Vibroswords more aggressively!
        let cqc_dist = if m.role == MercCombatRole::MercenaryLeader && in_phase_two {
            4.8
        } else if m.role.boss_tuning().is_some_and(|b| b.aggressive_cqc) {
            3.8
        } else {
            self.config.cqc_swap_dist_m
        };

        if m.role.supports_melee_weapon_swap() && m.loadout.has_melee() && swap_cd <= 0.0 && !m.in_attack_swing {
            match cur_weapon {
                ActiveWeaponMode::Ranged => {
                    let strict_cqc = nearest_dist <= cqc_dist;
                    let cornered_cqc =
                        is_cornered && nearest_dist <= self.config.cqc_cornered_swap_dist_m;
                    if strict_cqc || cornered_cqc {
                        next_weapon = ActiveWeaponMode::Melee;
                        let new_stats = m.loadout.active_combat_stats(ActiveWeaponMode::Melee);
                        swap_event = Some(WeaponSwapEvent {
                            sim_id: m.sim_id,
                            creature_inst: m.creature_inst,
                            from: ActiveWeaponMode::Ranged,
                            to: ActiveWeaponMode::Melee,
                            new_stats,
                        });
                        if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                            mem.active_weapon = ActiveWeaponMode::Melee;
                            mem.weapon_swap_cd_s = self.config.weapon_swap_cooldown_s;
                            mem.melee_commit_s = self.config.melee_min_commit_s;
                        }
                    }
                }
                ActiveWeaponMode::Melee => {
                    let far_disengage = nearest_dist >= self.config.ranged_restore_dist_m + 2.1;
                    let normal_disengage =
                        melee_commit <= 0.0 && nearest_dist >= self.config.ranged_restore_dist_m;
                    if far_disengage || normal_disengage {
                        next_weapon = ActiveWeaponMode::Ranged;
                        let new_stats = m.loadout.active_combat_stats(ActiveWeaponMode::Ranged);
                        swap_event = Some(WeaponSwapEvent {
                            sim_id: m.sim_id,
                            creature_inst: m.creature_inst,
                            from: ActiveWeaponMode::Melee,
                            to: ActiveWeaponMode::Ranged,
                            new_stats,
                        });
                        if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                            mem.active_weapon = ActiveWeaponMode::Ranged;
                            mem.weapon_swap_cd_s = self.config.weapon_swap_cooldown_s;
                            mem.melee_commit_s = 0.0;
                        }
                    }
                }
            }
        }

        let valid_kite = if next_weapon == ActiveWeaponMode::Ranged && primary_threat_dist > cqc_dist {
            kite_escape
        } else {
            None
        };

        (swap_event, next_weapon, is_cornered, valid_kite)
    }

    /// Probes 7 retreat/lateral rays around `-to_threat` for walkmesh-clear, mine-free kiting.
    #[allow(clippy::too_many_arguments)]
    fn find_best_kite_point<W: TacticalWalkmesh>(
        &self,
        merc_pos: Vec3,
        threat_pos: Vec3,
        party: &[PartyThreatSnapshot],
        preferred_flank_angle: Option<f32>,
        active_mines: &[MineHazard],
        min_z_guard: Option<f32>,
        walkmesh: &W,
    ) -> Option<Vec3> {
        let away = (merc_pos.truncate() - threat_pos.truncate()).normalize_or_zero();
        let away = if away.length_squared() > 1e-4 { away } else { Vec2::X };
        let cur_min_party_dist = party
            .iter()
            .map(|p| merc_pos.truncate().distance(p.pos.truncate()))
            .fold(f32::INFINITY, f32::min);
        let cur_threat_dist = merc_pos.truncate().distance(threat_pos.truncate());

        const RAY_ANGLES_DEG: [f32; 7] = [0.0, 28.0, -28.0, 55.0, -55.0, 82.0, -82.0];
        let probe_dists = [self.config.kite_step_probe_m, self.config.kite_step_probe_m * 0.62];

        let mut best: Option<(f32, Vec3)> = None;
        for &deg in &RAY_ANGLES_DEG {
            let dir = rotate_vec2(away, deg.to_radians());
            for &probe_d in &probe_dists {
                let cand_xy = merc_pos.truncate() + dir * probe_d;
                if path_crosses_active_mine(
                    merc_pos.truncate(),
                    cand_xy,
                    active_mines,
                    self.config.mine_safety_margin_m,
                ) {
                    continue;
                }
                let Some(gz) = walkmesh.sample_walkable(cand_xy.x, cand_xy.y, merc_pos.z) else {
                    continue;
                };
                if let Some(min_z) = min_z_guard
                    && gz < min_z
                {
                    continue;
                }
                let cand = Vec3::new(cand_xy.x, cand_xy.y, gz);
                if !walkmesh.is_direct_path_clear(merc_pos, cand, self.config.actor_radius_m) {
                    continue;
                }
                let new_threat_dist = cand_xy.distance(threat_pos.truncate());
                let gain_threat = new_threat_dist - cur_threat_dist;
                let new_min_party_dist = party
                    .iter()
                    .map(|p| cand_xy.distance(p.pos.truncate()))
                    .fold(f32::INFINITY, f32::min);
                let gain_party = new_min_party_dist - cur_min_party_dist;
                if gain_threat < self.config.kite_min_gain_m || gain_party < 0.35 {
                    continue;
                }

                let los_bonus = if walkmesh.has_clear_los(
                    cand + Vec3::Z * self.config.eye_height_m,
                    threat_pos + Vec3::Z * 1.15,
                ) {
                    2.0
                } else {
                    -1.2
                };
                let flank_bonus = preferred_flank_angle.map_or(0.0, |target_ang| {
                    let cand_ang = (cand_xy.y - threat_pos.y).atan2(cand_xy.x - threat_pos.x);
                    let diff = angle_diff(cand_ang, target_ang).abs();
                    (1.0 - diff / PI) * 1.1
                });
                let angle_pref = 1.0 - (deg.abs() / 110.0) * 0.35;
                let score = gain_threat * 1.6 + gain_party * 1.2 + los_bonus + flank_bonus + angle_pref;
                if best.is_none_or(|(b, _)| score > b) {
                    best = Some((score, cand));
                }
                break;
            }
        }
        best.map(|(_, p)| p)
    }

    /// Assigns non-clumping `60-140 deg` crossfire flanking arcs around `party_centroid`
    /// (widening into an anti-turtle pinch when defenders camp in cover or hold guard).
    #[allow(clippy::too_many_arguments)]
    fn assign_squad_crossfire<W: TacticalWalkmesh>(
        &mut self,
        mercs: &[MercActorSnapshot],
        candidates: &[usize],
        party_centroid: Vec3,
        party: &[PartyThreatSnapshot],
        party_max_level: u8,
        party_flush_decisions: &HashMap<u32, SquadFlushDecision>,
        party_shifted: bool,
        leader_aura_active: bool,
        active_mines: &[MineHazard],
        dt: f32,
        walkmesh: &W,
        directives: &mut [Option<MercTacticalDirective>],
    ) {
        if candidates.is_empty() {
            return;
        }

        let mut squad_sum = Vec2::ZERO;
        let mut pinch_bonus_deg = 0.0f32;
        let any_flank_pinch = party_flush_decisions.values().any(|d| d.flank_pinch_active);
        for &idx in candidates {
            squad_sum += mercs[idx].pos.truncate();
            if any_flank_pinch {
                let m = &mercs[idx];
                let eff_lvl = resolve_telos_encounter_level(m.combat_level, party_max_level, m.role);
                let prof = TelosSkillExpressionProfile::for_level_and_tier(
                    eff_lvl,
                    m.role.scaling_tier(),
                    m.role.pressure_role(),
                );
                pinch_bonus_deg = pinch_bonus_deg.max(prof.anti_turtle_flank_bonus_deg);
            }
        }
        let squad_center = squad_sum / candidates.len() as f32;
        let approach_vec = squad_center - party_centroid.truncate();
        let base_angle = if approach_vec.length_squared() > 1e-4 {
            approach_vec.y.atan2(approach_vec.x)
        } else {
            0.0
        };

        let effective_max_spread_deg =
            (self.config.crossfire_max_spread_deg + pinch_bonus_deg).min(165.0);
        let slot_offsets_rad = compute_crossfire_slot_offsets(
            candidates.len(),
            self.config.crossfire_min_spread_deg,
            effective_max_spread_deg,
        );
        let desired_angles: Vec<f32> = slot_offsets_rad
            .iter()
            .map(|&off| normalize_angle(base_angle + off))
            .collect();

        let mut ordered: Vec<(usize, f32)> = candidates
            .iter()
            .map(|&idx| {
                let rel = mercs[idx].pos.truncate() - party_centroid.truncate();
                let ang = rel.y.atan2(rel.x);
                (idx, angle_diff(ang, base_angle))
            })
            .collect();
        ordered.sort_by(|a, b| a.1.total_cmp(&b.1));

        let mut desired_sorted = desired_angles;
        desired_sorted.sort_by(|a, b| angle_diff(*a, base_angle).total_cmp(&angle_diff(*b, base_angle)));

        let mut claimed_positions: Vec<Vec3> = Vec::with_capacity(ordered.len());

        for (slot_i, &(idx, _)) in ordered.iter().enumerate() {
            let m = &mercs[idx];
            let assigned_angle = desired_sorted[slot_i];
            let (target_party, target_dist) =
                pick_best_ranged_target(m.pos, party, walkmesh, self.config.eye_height_m);
            let aim_yaw = yaw_toward(m.pos, target_party.pos);
            let stats = m.loadout.active_combat_stats(ActiveWeaponMode::Ranged);
            let (role_min_r, role_ideal_r, role_max_r) = m.role.optimal_range_band();
            let min_r = role_min_r.max(self.config.optimal_rifle_min_m * 0.92);
            let max_r = role_max_r.min(self.config.optimal_rifle_max_m);
            let ideal_r = (role_ideal_r + if slot_i % 2 == 0 { -0.6 } else { 0.8 }).clamp(min_r, max_r);

            let cur_los = walkmesh.has_clear_los(
                m.pos + Vec3::Z * self.config.eye_height_m,
                target_party.pos + Vec3::Z * 1.15,
            );
            let target_flush = party_flush_decisions
                .get(&target_party.sim_id)
                .copied()
                .unwrap_or_default();
            let pinch_replan = target_flush.flank_pinch_active && !cur_los;

            let (keep_existing, prev_target, prev_angle, prev_state, in_phase_two) = {
                let mem = self.mercs.get_mut(&m.sim_id).unwrap();
                if cur_los {
                    mem.no_los_accum_s = 0.0;
                } else {
                    mem.no_los_accum_s += dt;
                }
                let can_hold = !party_shifted
                    && !pinch_replan
                    && mem.flank_commit_s > 0.0
                    && mem.no_los_accum_s < 0.65
                    && mem.flank_target.is_some();
                (
                    can_hold,
                    mem.flank_target,
                    mem.flank_angle_rad,
                    mem.state,
                    mem.phase_two_triggered,
                )
            };

            let (chosen_angle, anchor_pos) = if keep_existing
                && let Some(prev_p) = prev_target
                && walkmesh.sample_walkable(prev_p.x, prev_p.y, m.pos.z).is_some()
                && !is_near_active_mine(prev_p.truncate(), active_mines, self.config.mine_safety_margin_m)
                && !too_close_to_squad(prev_p, &claimed_positions, self.config.min_squadmate_spacing_m)
            {
                (prev_angle.unwrap_or(assigned_angle), prev_p)
            } else {
                let found = self.find_walkable_crossfire_point(
                    m.pos,
                    party_centroid,
                    target_party.pos,
                    assigned_angle,
                    min_r,
                    ideal_r,
                    max_r,
                    &claimed_positions,
                    active_mines,
                    walkmesh,
                );
                let (ang, pos) = found.unwrap_or((assigned_angle, m.pos));
                if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                    mem.flank_angle_rad = Some(ang);
                    mem.flank_target = Some(pos);
                    mem.flank_commit_s = self.config.flank_commit_s;
                }
                (ang, pos)
            };

            claimed_positions.push(anchor_pos);

            let dist_to_anchor = m.pos.truncate().distance(anchor_pos.truncate());
            let in_optimal_band = target_dist >= min_r * 0.85 && target_dist <= max_r * 1.15;
            let hold_and_suppress =
                dist_to_anchor <= self.config.flank_arrival_deadzone_m && cur_los && in_optimal_band;

            let state = if hold_and_suppress {
                MercTacticalState::CrossfireSuppress {
                    assigned_angle_rad: chosen_angle,
                    hold_pos: anchor_pos,
                }
            } else {
                MercTacticalState::CrossfireFlank {
                    assigned_angle_rad: chosen_angle,
                    target_pos: anchor_pos,
                }
            };

            let prior = directives[idx];
            let prior_callout = prior.and_then(|d| d.callout);
            let callout = prior_callout.or_else(|| match (prev_state, state) {
                (MercTacticalState::CrossfireFlank { .. }, MercTacticalState::CrossfireSuppress { .. }) => {
                    self.try_issue_callout(m.sim_id, TacticalCalloutKind::SuppressingFire)
                }
                (_, MercTacticalState::CrossfireFlank { assigned_angle_rad, .. })
                    if !matches!(prev_state, MercTacticalState::CrossfireFlank { .. })
                        && dist_to_anchor > 2.4 =>
                {
                    let side = angle_diff(assigned_angle_rad, base_angle);
                    let kind = if side >= 0.0 {
                        TacticalCalloutKind::FlankLeft
                    } else {
                        TacticalCalloutKind::FlankRight
                    };
                    self.try_issue_callout(m.sim_id, kind)
                }
                _ => None,
            });

            if let Some(mem) = self.mercs.get_mut(&m.sim_id) {
                mem.state = state;
            }

            let move_target = if hold_and_suppress || dist_to_anchor < 0.35 {
                None
            } else {
                Some(anchor_pos)
            };
            let allow_burst = cur_los
                && target_dist <= stats.max_range_m
                && (hold_and_suppress || target_dist <= self.config.optimal_rifle_max_m + 3.0);
            let effective_level =
                resolve_telos_encounter_level(m.combat_level, party_max_level, m.role);
            let scaling_tier = m.role.scaling_tier();
            let skill_profile = TelosSkillExpressionProfile::for_level_and_tier(
                effective_level,
                scaling_tier,
                m.role.pressure_role(),
            );
            let scaled_max_hp = scale_hit_points(m.max_hp, effective_level, scaling_tier);
            let boss_tuning = m.role.scaled_boss_tuning(effective_level);
            let aura_bonus = if leader_aura_active
                && m.group == MercGroupId::AlertedEncampment
                && m.role != MercCombatRole::MercenaryLeader
            {
                2
            } else {
                0
            };
            let cadence_base = boss_tuning.map_or(1.0, |b| b.burst_cadence_mult)
                * if in_phase_two { 0.86 } else { 1.0 }
                * if aura_bonus > 0 { 0.90 } else { 1.0 };

            directives[idx] = Some(MercTacticalDirective {
                sim_id: m.sim_id,
                creature_inst: m.creature_inst,
                group: m.group,
                role: m.role,
                state,
                active_weapon: ActiveWeaponMode::Ranged,
                combat_stats: stats,
                weapon_swap: prior.and_then(|d| d.weapon_swap),
                move_target,
                move_speed_mps: if move_target.is_some() { m.role.run_speed_mps() } else { 0.0 },
                is_backpedal_kite: false,
                backpedal_locked: false,
                move_anim: None,
                aim_target_id: Some(target_party.sim_id),
                aim_facing_rad: aim_yaw,
                allow_ranged_burst: allow_burst,
                burst_cadence_mult: cadence_base * if hold_and_suppress { 1.0 } else { 1.2 },
                allow_melee_attack: false,
                is_cornered: false,
                tactical_attack_bonus: aura_bonus,
                boss_tuning,
                skill_profile,
                scaled_max_hp,
                anti_turtle_flush_active: target_flush.flank_pinch_active
                    || target_flush.grenade_flush_ready
                    || target_flush.vanguard_guard_break_active,
                boss_phase_shift_triggered: prior.is_some_and(|d| d.boss_phase_shift_triggered),
                callout,
                mount_request: None,
                suppress_ground_ai: false,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn find_walkable_crossfire_point<W: TacticalWalkmesh>(
        &self,
        merc_pos: Vec3,
        party_centroid: Vec3,
        target_pos: Vec3,
        desired_angle: f32,
        min_r: f32,
        ideal_r: f32,
        max_r: f32,
        claimed_positions: &[Vec3],
        active_mines: &[MineHazard],
        walkmesh: &W,
    ) -> Option<(f32, Vec3)> {
        const ANGLE_OFFSETS_DEG: [f32; 7] = [0.0, 12.0, -12.0, 24.0, -24.0, 38.0, -38.0];
        let radii = [
            ideal_r,
            (ideal_r - 2.2).max(min_r),
            (ideal_r + 2.2).min(max_r),
            min_r,
            max_r,
        ];

        let mut best: Option<(f32, f32, Vec3)> = None;
        for &deg in &ANGLE_OFFSETS_DEG {
            let ang = normalize_angle(desired_angle + deg.to_radians());
            let dir = Vec2::new(ang.cos(), ang.sin());
            for &r in &radii {
                let xy = party_centroid.truncate() + dir * r;
                if path_crosses_active_mine(
                    merc_pos.truncate(),
                    xy,
                    active_mines,
                    self.config.mine_safety_margin_m,
                ) {
                    continue;
                }
                let Some(gz) = walkmesh.sample_walkable(xy.x, xy.y, merc_pos.z) else {
                    continue;
                };
                let cand = Vec3::new(xy.x, xy.y, gz);
                if too_close_to_squad(cand, claimed_positions, self.config.min_squadmate_spacing_m) {
                    continue;
                }
                if !walkmesh.is_direct_path_clear(merc_pos, cand, self.config.actor_radius_m) {
                    continue;
                }
                let los = walkmesh.has_clear_los(
                    cand + Vec3::Z * self.config.eye_height_m,
                    target_pos + Vec3::Z * 1.15,
                );
                let los_score = if los { 5.0 } else { -4.0 };
                let angle_score = 3.0 - (deg.abs() / 40.0) * 2.4;
                let radius_score = 2.0 - ((r - ideal_r).abs() / 6.0);
                let travel_pen = (merc_pos.truncate().distance(xy) / 20.0).min(1.8);
                let spread_bonus = min_angular_separation_deg(cand, party_centroid, claimed_positions)
                    .map_or(1.5, |sep_deg| {
                        if sep_deg >= self.config.crossfire_min_spread_deg {
                            2.5
                        } else {
                            (sep_deg / self.config.crossfire_min_spread_deg) * 1.8
                        }
                    });
                let total = los_score + angle_score + radius_score + spread_bonus - travel_pen;
                if best.is_none_or(|(bs, _, _)| total > bs) {
                    best = Some((total, ang, cand));
                }
            }
        }
        best.map(|(_, ang, pos)| (ang, pos))
    }

    fn apply_attack_token_pacing(&mut self, directives: &mut [Option<MercTacticalDirective>]) {
        let mut ranged_indices: Vec<(usize, u8, u64)> = directives
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let d = (*d)?;
                if !d.allow_ranged_burst {
                    return None;
                }
                // Bosses, ridge snipers, and planted crossfire suppressors get top firing priority!
                let prio = if matches!(d.role, MercCombatRole::MercenaryLeader | MercCombatRole::TsfBountyCriminal) {
                    0u8
                } else if matches!(
                    d.state,
                    MercTacticalState::CrossfireSuppress { .. } | MercTacticalState::HighGroundHold { .. }
                ) {
                    1
                } else {
                    2
                };
                let last_ord = self.mercs.get(&d.sim_id).map_or(0, |mm| mm.last_burst_order);
                Some((i, prio, last_ord))
            })
            .collect();
        ranged_indices.sort_by_key(|&(_, prio, last_ord)| (prio, last_ord));
        for (rank, &(idx, _, _)) in ranged_indices.iter().enumerate() {
            if let Some(d) = directives[idx].as_mut() {
                if rank < self.config.max_simultaneous_ranged_bursts {
                    if let Some(mem) = self.mercs.get_mut(&d.sim_id) {
                        mem.last_burst_order = self.tick_counter;
                    }
                } else {
                    d.allow_ranged_burst = false;
                }
            }
        }

        let mut melee_count = 0usize;
        for d in directives.iter_mut().flatten() {
            if d.allow_melee_attack {
                if melee_count < self.config.max_simultaneous_melee_attackers {
                    melee_count += 1;
                } else {
                    d.allow_melee_attack = false;
                }
            }
        }
    }

    fn try_issue_callout(&mut self, sim_id: u32, kind: TacticalCalloutKind) -> Option<TacticalCalloutKind> {
        if self.squad_callout_cd_s > 0.0 {
            return None;
        }
        let mem = self.mercs.get_mut(&sim_id)?;
        if mem.callout_cd_s > 0.0 {
            return None;
        }
        mem.callout_cd_s = self.config.callout_merc_cooldown_s;
        self.squad_callout_cd_s = self.config.callout_squad_cooldown_s;
        Some(kind)
    }
}

// ============================================================================
// 9. Classic PlaySim / tsl-sim Runtime Application Helper
// ============================================================================

/// Applies one [`MercTacticalDirective`] directly onto a live `tsl-sim` [`tsl_sim::script::Runner`]
/// and [`Scene`] for Classic KOTOR II combat mode (walkmesh-validated locomotion, facing, visual +
/// mechanical weapon swap, and paced SoundSet callouts).
pub fn apply_sim_tactical_directive(
    runner: &mut tsl_sim::script::Runner,
    scene: &mut Scene,
    directive: &MercTacticalDirective,
    loadout: &mut MercWeaponLoadout,
    dt: f32,
) -> bool {
    if directive.suppress_ground_ai
        || matches!(
            directive.state,
            MercTacticalState::Idle
                | MercTacticalState::ForceInterrupted
                | MercTacticalState::MountedOnSwoop { .. }
        )
    {
        return false;
    }

    let mut acted = false;

    if let Some(swap) = directive.weapon_swap {
        if apply_sim_weapon_swap(runner, directive.sim_id, swap.to, loadout) {
            acted = true;
        }
        if let Some(inst) = directive.creature_inst {
            apply_visual_weapon_swap(scene, inst, directive.sim_id, swap.to, loadout);
            acted = true;
        }
    }

    if let Some(callout) = directive.callout {
        let hp = runner
            .creature_of(directive.sim_id)
            .map_or(100, |c| c.data.object.current_hit_points() as i16);
        emit_tactical_callout_audio(directive.sim_id, callout, hp);
        acted = true;
    }

    let dt = dt.clamp(0.0, 0.1);
    let Some(area) = runner.server.area.as_mut() else {
        return acted;
    };
    let Some(tsl_sim::area::Thing::Creature(cr)) = area.objects.get_mut(&ObjectId(directive.sim_id))
    else {
        return acted;
    };
    if cr.data.object.current_hit_points() <= 0 {
        return acted;
    }

    let cur_pos = Vec3::from(cr.data.object.position());
    let mut moved_pos = None;
    if let Some(target) = directive.move_target
        && directive.move_speed_mps > 0.01
    {
        let delta = (target - cur_pos).truncate();
        let dist = delta.length();
        if dist > 0.12 {
            let step = (directive.move_speed_mps * dt).min(dist);
            let next_xy = cur_pos.truncate() + (delta / dist) * step;
            if let Ok((gz, found)) = tsl_walkmesh::compute_height(
                &area.walkmesh,
                [next_xy.x, next_xy.y, cur_pos.z + 0.5],
                true,
                None,
            ) && found.room.is_some()
                && (gz - cur_pos.z).abs() <= 1.35
            {
                moved_pos = Some([next_xy.x, next_xy.y, gz]);
            }
        }
    }

    let face_yaw = if let Some(next_p) = moved_pos {
        if directive.is_backpedal_kite {
            directive.aim_facing_rad
        } else {
            yaw_toward(cur_pos, Vec3::from(next_p))
        }
    } else {
        directive.aim_facing_rad
    };
    cr.data
        .object
        .set_orientation([face_yaw.cos(), face_yaw.sin(), 0.0].map(f32::to_bits));

    if let Some(next_p) = moved_pos {
        area.set_position(ObjectId(directive.sim_id), next_p.map(f32::to_bits), true);
        if let Some(loco) = applied_locomotion_state(directive) {
            let state = runner.server.state_mut(directive.sim_id);
            state.motion.movement_state = 0;
            // Universal NO-SKATING combat rule: every translating non-thruster combatant
            // MUST drive RUN (`0x2714`, mapped to `run`/`crun`/`runss`) at speed-matched playback_rate!
            state.motion.running = loco.running;
            state.motion.animation = u32::from(loco.sim_anim_id);
            if let Some(inst) = directive.creature_inst {
                scene.client_sync(inst, loco.sim_anim_id, loco.playback_rate);
                scene.set_animation_rate(inst, loco.playback_rate);
            }
        }
        acted = true;
    } else {
        let state = runner.server.state_mut(directive.sim_id);
        if matches!(state.motion.animation, 0x2712 | 0x2713 | 0x2714) {
            state.motion.running = false;
            state.motion.animation = u32::from(SIM_ANIM_READY);
        }
        if let Some(inst) = directive.creature_inst {
            scene.set_animation_rate(inst, 1.0);
        }
    }

    acted
}

// ============================================================================
// 9b. Live tsl-sim Battlefield & Minefield Snapshot Builders
// ============================================================================

/// Complete battlefield snapshot extracted directly from `tsl-sim` for one frame of `231tel` / `233tel`.
#[derive(Clone, Debug, Default)]
pub struct SimBattlefieldSnapshot {
    pub mercs: Vec<MercActorSnapshot>,
    pub sentries: Vec<SentryDroidSnapshot>,
    pub party: Vec<PartyThreatSnapshot>,
    pub minefield_ridge: Option<MinefieldRidgeZone>,
}

/// Extracts all currently active enemy mines (`Thing::Trigger` with `is_trap != 0 && set_by_player_party == 0`)
/// in `231tel` or `233tel` so disarming/detonating a mine immediately updates high-ground mine avoidance.
pub fn extract_sim_mine_hazards(
    runner: &tsl_sim::script::Runner,
    module: &str,
) -> Option<MinefieldRidgeZone> {
    if !is_telos_surface_tactical_module(module) {
        return None;
    }
    let area = runner.server.area.as_ref()?;
    let mut mines = Vec::new();
    for &oid in &area.list {
        let Some(tsl_sim::area::Thing::Trigger(t)) = area.get(oid) else {
            continue;
        };
        if t.is_trap == 0 || t.set_by_player_party != 0 {
            continue;
        }
        let pos = Vec3::from(t.object.position());
        let radius = t
            .points
            .iter()
            .map(|p| {
                let pt = Vec3::from(p.map(f32::from_bits));
                pt.truncate().distance(pos.truncate())
            })
            .fold(1.6f32, f32::max)
            .clamp(1.2, 3.2);
        mines.push(MineHazard {
            id: oid.0,
            pos,
            trigger_radius_m: radius,
            active: true,
        });
    }
    if mines.is_empty() {
        return None;
    }
    let ridge_min_z = if module.eq_ignore_ascii_case("233tel") {
        telos_roster::TEL233_DROID_MASTER_RIDGE_MIN_Z
    } else {
        telos_roster::TEL231_MINEFIELD_RIDGE_MIN_Z
    };
    Some(MinefieldRidgeZone { ridge_min_z, mines })
}

/// Collects all living mercenaries, patrolling sentry droids, party threats, and live active mines
/// straight from a `tsl-sim` [`tsl_sim::script::Runner`] -- keeping `playsim.rs` integration minimal!
pub fn collect_sim_battlefield(
    runner: &tsl_sim::script::Runner,
    module: &str,
    instance_of: impl Fn(u32) -> Option<usize>,
) -> SimBattlefieldSnapshot {
    collect_sim_battlefield_with_locks(runner, module, instance_of, |_| 0.0)
}

/// Variant of [`collect_sim_battlefield`] accepting a live `backpedal_lock_of(sim_id)` callback
/// (e.g. from `RedeemedPlaytest::enemy_backpedal_lock_s`) so Forward Dodge + `X` pins propagate every frame.
pub fn collect_sim_battlefield_with_locks(
    runner: &tsl_sim::script::Runner,
    module: &str,
    instance_of: impl Fn(u32) -> Option<usize>,
    backpedal_lock_of: impl Fn(u32) -> f32,
) -> SimBattlefieldSnapshot {
    let mut snap = SimBattlefieldSnapshot::default();
    if !is_telos_surface_tactical_module(module) {
        return snap;
    }
    let Some(area) = runner.server.area.as_ref() else {
        return snap;
    };
    let pc_id = runner.server.party.controlled_creature();

    // 1. Living party members (Exile + Bao-Dur + Atton + Kreia).
    for &cid in &runner.server.party.creatures {
        let Some(cr) = area.creature(ObjectId(cid)) else {
            continue;
        };
        let hp = cr.data.object.current_hit_points() as i32;
        if hp <= 0 {
            continue;
        }
        let pos = Vec3::from(cr.data.object.position());
        let o = cr.data.object.orientation();
        let facing = if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) };
        let right_base = cr
            .data
            .equipment
            .iter()
            .find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND)
            .map_or(u32::MAX, |(_, it)| it.base_item);
        let is_melee = !matches!(right_base, 12..=24 | 77);
        snap.party.push(PartyThreatSnapshot {
            sim_id: cid,
            pos,
            facing,
            combat_level: extract_sim_creature_level(&cr.data),
            alive: true,
            is_melee_threat: is_melee,
            is_player_leader: cid == pc_id,
        });
    }

    // 2. Active mines & ridge zone.
    snap.minefield_ridge = extract_sim_mine_hazards(runner, module);

    // 3. Living mercenaries, war droids, and patrolling sentry droids.
    for &oid in &area.list {
        let cid = oid.0;
        if runner.server.party.creatures.contains(&cid) {
            continue;
        }
        let Some(cr) = area.creature(oid) else {
            continue;
        };
        let c = &cr.data;
        if c.party_member != 0 {
            continue;
        }
        let hp = c.object.current_hit_points() as i32;
        if hp <= 0 {
            continue;
        }
        let tag = String::from_utf8_lossy(&c.object.tag).trim().to_string();
        let tag_lo = tag.to_ascii_lowercase();
        let resref = tag_lo.clone();
        let pos = Vec3::from(c.object.position());
        let o = c.object.orientation();
        let facing = if o[0] == 0.0 && o[1] == 0.0 { 0.0 } else { o[1].atan2(o[0]) };
        let is_hostile = if runner.server.factions.count > 0 {
            runner
                .reputation(cid, pc_id)
                .map_or(matches!(c.stats.faction, 1 | 3), |r| r <= 10)
        } else {
            matches!(c.stats.faction, 1 | 3)
        };

        // Sentry droids (`231_D_SentryCut`, `231_D_SentryB`, `233_D_SentryD`).
        if telos_roster::TAG_SENTRY_DROIDS
            .iter()
            .any(|tok| tag_lo == *tok || tag_lo.contains(tok))
        {
            let home_group = if tag_lo.contains("sentrycut") {
                MercGroupId::PatrolGroup1
            } else if tag_lo.contains("sentryb") {
                MercGroupId::PatrolGroup2
            } else {
                MercGroupId::DroidMasterBlockade
            };
            snap.sentries.push(SentryDroidSnapshot {
                sim_id: cid,
                tag,
                pos,
                alive: true,
                is_faction_hostile: is_hostile,
                home_group,
                is_cutscene_only: false,
            });
            continue;
        }

        let is_droid = c.stats.race == 5;
        let is_humanoid = !is_droid && c.stats.race == 6;
        let is_beast = !is_droid && !is_humanoid;
        let is_turret = tag_lo.contains("turret") || resref.contains("turret");
        let is_plot = c.object.plot != 0;
        let primary_base = c
            .equipment
            .iter()
            .find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND)
            .map_or(u32::MAX, |(_, it)| it.base_item);
        let offhand_base = c
            .equipment
            .iter()
            .find(|(m, _)| *m == telos_roster::SLOT_LEFT_HAND)
            .map(|(_, it)| it.base_item);
        let name = c
            .stats
            .first_name
            .strings
            .first()
            .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_else(|| tag.clone());

        let Some(mut role) = classify_telos_mercenary(
            &tag,
            &name,
            is_humanoid,
            is_droid,
            is_beast,
            is_turret,
            is_plot,
            primary_base,
            offhand_base,
        ) else {
            continue;
        };

        // Promote ranged mercs positioned atop the active uphill minefield ridge to RidgeMarksman.
        if role == MercCombatRole::Rifleman
            && let Some(ref ridge) = snap.minefield_ridge
            && module.eq_ignore_ascii_case("231tel")
            && pos.x >= 445.0
            && pos.z >= ridge.ridge_min_z
        {
            role = MercCombatRole::RidgeMarksman;
        }

        let group = infer_merc_group(module, &tag, pos, role);
        let in_combat = tsl_sim::combat::in_combat(runner, cid);
        let near_party = snap
            .party
            .iter()
            .any(|p| p.pos.truncate().distance(pos.truncate()) <= 18.0);
        let engaged_hostile = is_hostile && (in_combat || near_party);
        let loadout = MercWeaponLoadout::from_sim_creature(c, role);
        let force_cc = ForceInterruptFlags::from_sim_creature(runner, cid);

        snap.mercs.push(MercActorSnapshot {
            sim_id: cid,
            creature_inst: instance_of(cid),
            tag,
            resref,
            name,
            group,
            role,
            pos,
            facing,
            hp,
            max_hp: (c.object.max_hp as i32).max(hp).max(1),
            combat_level: extract_sim_creature_level(c),
            alive: true,
            is_faction_hostile: is_hostile,
            engaged_hostile,
            in_attack_swing: false,
            backpedal_lock_s: backpedal_lock_of(cid).max(0.0),
            force_cc,
            loadout,
        });
    }

    snap
}

/// Extracts a creature's effective total combat level from live `tsl-world` class slots
/// (`0` when uninitialized/blank so downstream resolvers can fall back cleanly).
pub fn extract_sim_creature_level(creature: &tsl_world::Creature) -> u8 {
    let count = usize::from(creature.stats.rules.class_count).min(creature.stats.rules.classes.len());
    let mut sum = 0u32;
    for slot in &creature.stats.rules.classes[..count] {
        sum = sum.saturating_add(u32::from(slot.level.saturating_sub(slot.drained)));
    }
    sum.min(u32::from(u8::MAX)) as u8
}

/// Resolves the live encounter level for a Telos combatant from its own level and peak party level,
/// falling back to the role's nominal Telos Surface tier only when both snapshots report `0`.
#[inline]
pub fn resolve_telos_encounter_level(
    merc_level: u8,
    party_max_level: u8,
    role: MercCombatRole,
) -> u8 {
    if merc_level == 0 && party_max_level == 0 {
        telos_role_stagger_level(role, false).0
    } else {
        merc_level.max(party_max_level)
    }
}

// ============================================================================
// 10. Geometry, Mine Hazard & Fireteam Math Helpers
// ============================================================================

/// Returns `true` if `xy` encroaches within any active friendly mine's trigger radius + `margin`.
#[inline]
pub fn is_near_active_mine(xy: Vec2, mines: &[MineHazard], margin: f32) -> bool {
    for m in mines {
        if !m.active {
            continue;
        }
        let r = m.trigger_radius_m.max(0.5) + margin;
        if xy.distance_squared(m.pos.truncate()) <= r * r {
            return true;
        }
    }
    false
}

/// Returns `true` if the XY segment `from -> to` passes within any active friendly mine's safety zone.
#[inline]
pub fn path_crosses_active_mine(from: Vec2, to: Vec2, mines: &[MineHazard], margin: f32) -> bool {
    for m in mines {
        if !m.active {
            continue;
        }
        let r = m.trigger_radius_m.max(0.5) + margin;
        if seg_dist_sq_2d(m.pos.truncate(), from, to) <= r * r {
            return true;
        }
    }
    false
}

/// Computes symmetrical fireteam angular offsets (radians) splitting mercenaries across `60-140 deg` arcs.
pub fn compute_crossfire_slot_offsets(count: usize, min_spread_deg: f32, max_spread_deg: f32) -> Vec<f32> {
    let min_rad = min_spread_deg.clamp(45.0, 90.0).to_radians();
    let max_rad = max_spread_deg.clamp(min_spread_deg, 170.0).to_radians();
    match count {
        0 => Vec::new(),
        1 => vec![0.0],
        2 => {
            let half = ((min_rad + max_rad) * 0.5).clamp(min_rad, max_rad) * 0.5;
            vec![-half, half]
        }
        3 => {
            let wing = (85.0f32.to_radians()).clamp(min_rad, max_rad);
            vec![-wing, 0.0, wing]
        }
        n => {
            let total_span = ((n - 1) as f32 * 72.0f32.to_radians()).min(240.0f32.to_radians());
            let step = total_span / (n - 1) as f32;
            (0..n).map(|i| -total_span * 0.5 + i as f32 * step).collect()
        }
    }
}

fn nearest_living_group_merc_pos(
    group: MercGroupId,
    from: Vec3,
    mercs: &[MercActorSnapshot],
) -> Option<Vec3> {
    mercs
        .iter()
        .filter(|m| m.alive && m.hp > 0 && m.group == group)
        .min_by(|a, b| {
            a.pos
                .truncate()
                .distance_squared(from.truncate())
                .total_cmp(&b.pos.truncate().distance_squared(from.truncate()))
        })
        .map(|m| m.pos)
}

fn default_group_anchor(group: MercGroupId) -> Vec3 {
    match group {
        MercGroupId::PatrolGroup1 => Vec3::from(telos_roster::TEL231_GROUP1_ANCHOR),
        MercGroupId::PatrolGroup2 => Vec3::from(telos_roster::TEL231_GROUP2_ANCHOR),
        _ => Vec3::from(telos_roster::TEL231_GROUP3_ANCHOR),
    }
}

fn compute_party_centroid(party: &[PartyThreatSnapshot]) -> Vec3 {
    let mut sum = Vec3::ZERO;
    let mut weight_sum = 0.0f32;
    for p in party {
        let w = if p.is_player_leader { 1.35 } else { 1.0 };
        sum += p.pos * w;
        weight_sum += w;
    }
    if weight_sum > 0.0 { sum / weight_sum } else { Vec3::ZERO }
}

fn nearest_threat(pos: Vec3, party: &[PartyThreatSnapshot]) -> (PartyThreatSnapshot, f32) {
    let mut best = party[0];
    let mut best_d = pos.truncate().distance(best.pos.truncate());
    for &p in party.iter().skip(1) {
        let d = pos.truncate().distance(p.pos.truncate());
        if d < best_d {
            best = p;
            best_d = d;
        }
    }
    (best, best_d)
}

fn nearest_melee_threat(pos: Vec3, party: &[PartyThreatSnapshot]) -> (Option<PartyThreatSnapshot>, f32) {
    let mut best: Option<PartyThreatSnapshot> = None;
    let mut best_d = f32::INFINITY;
    for &p in party {
        if !p.is_melee_threat {
            continue;
        }
        let d = pos.truncate().distance(p.pos.truncate());
        if d < best_d {
            best = Some(p);
            best_d = d;
        }
    }
    (best, best_d)
}

fn pick_best_ranged_target<W: TacticalWalkmesh>(
    pos: Vec3,
    party: &[PartyThreatSnapshot],
    walkmesh: &W,
    eye_h: f32,
) -> (PartyThreatSnapshot, f32) {
    let mut best = party[0];
    let mut best_score = f32::NEG_INFINITY;
    let mut best_dist = pos.truncate().distance(best.pos.truncate());
    let eye = pos + Vec3::Z * eye_h;
    for &p in party {
        let d = pos.truncate().distance(p.pos.truncate());
        let los = walkmesh.has_clear_los(eye, p.pos + Vec3::Z * 1.15);
        let score = (if los { 12.0 } else { 0.0 })
            + (if p.is_player_leader { 1.2 } else { 0.0 })
            + (if p.is_melee_threat && d < 9.0 { 2.0 } else { 0.0 })
            - d * 0.45;
        if score > best_score {
            best_score = score;
            best = p;
            best_dist = d;
        }
    }
    (best, best_dist)
}

fn too_close_to_squad(cand: Vec3, claimed: &[Vec3], min_spacing: f32) -> bool {
    let min_sq = min_spacing * min_spacing;
    claimed
        .iter()
        .any(|p| cand.truncate().distance_squared(p.truncate()) < min_sq)
}

fn min_angular_separation_deg(cand: Vec3, center: Vec3, claimed: &[Vec3]) -> Option<f32> {
    if claimed.is_empty() {
        return None;
    }
    let c_ang = (cand.y - center.y).atan2(cand.x - center.x);
    let min_rad = claimed
        .iter()
        .map(|p| {
            let p_ang = (p.y - center.y).atan2(p.x - center.x);
            angle_diff(c_ang, p_ang).abs()
        })
        .fold(f32::INFINITY, f32::min);
    Some(min_rad.to_degrees())
}

#[inline]
fn yaw_toward(from: Vec3, to: Vec3) -> f32 {
    let d = (to - from).truncate();
    if d.length_squared() > 1e-6 { d.y.atan2(d.x) } else { FRAC_PI_2 }
}

#[inline]
fn normalize_angle(mut a: f32) -> f32 {
    while a > PI {
        a -= TAU;
    }
    while a < -PI {
        a += TAU;
    }
    a
}

#[inline]
fn angle_diff(a: f32, b: f32) -> f32 {
    normalize_angle(a - b)
}

#[inline]
fn rotate_vec2(v: Vec2, rad: f32) -> Vec2 {
    let (s, c) = rad.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

// ============================================================================
// 11. Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug)]
    struct MockWalkmesh {
        min_x: f32,
        max_x: f32,
        min_y: f32,
        max_y: f32,
        ground_z: f32,
        blocked_rects: Vec<(Vec2, Vec2)>,
        los_blocked: bool,
    }

    impl Default for MockWalkmesh {
        fn default() -> Self {
            Self {
                min_x: -60.0,
                max_x: 600.0,
                min_y: -60.0,
                max_y: 325.0,
                ground_z: 94.0,
                blocked_rects: Vec::new(),
                los_blocked: false,
            }
        }
    }

    impl TacticalWalkmesh for MockWalkmesh {
        fn sample_walkable(&self, x: f32, y: f32, _ref_z: f32) -> Option<f32> {
            if x < self.min_x || x > self.max_x || y < self.min_y || y > self.max_y {
                return None;
            }
            for &(bmin, bmax) in &self.blocked_rects {
                if x >= bmin.x && x <= bmax.x && y >= bmin.y && y <= bmax.y {
                    return None;
                }
            }
            Some(self.ground_z)
        }

        fn is_direct_path_clear(&self, from: Vec3, to: Vec3, actor_radius: f32) -> bool {
            let steps = 12;
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let p = from.lerp(to, t);
                if self.sample_walkable(p.x, p.y, p.z).is_none()
                    || self.sample_walkable(p.x + actor_radius, p.y, p.z).is_none()
                    || self.sample_walkable(p.x - actor_radius, p.y, p.z).is_none()
                    || self.sample_walkable(p.x, p.y + actor_radius, p.z).is_none()
                    || self.sample_walkable(p.x, p.y - actor_radius, p.z).is_none()
                {
                    return false;
                }
            }
            true
        }

        fn has_clear_los(&self, _from_eye: Vec3, _to_eye: Vec3) -> bool {
            !self.los_blocked
        }
    }

    #[derive(Default)]
    struct MockSwoopBridge {
        parked: Vec<ParkedSwoopSlot>,
        mounted: HashSet<u32>,
        requests: Vec<SwoopMountRequest>,
        reject_mounts: bool,
    }

    impl SwoopMountBridge for MockSwoopBridge {
        fn available_parked_swoops(&self) -> Vec<ParkedSwoopSlot> {
            self.parked.clone()
        }
        fn is_creature_mounted(&self, sim_id: u32) -> bool {
            self.mounted.contains(&sim_id)
        }
        fn try_request_mount(
            &mut self,
            sim_id: u32,
            creature_inst: usize,
            bike_index: usize,
            creature_pos: Vec3,
        ) -> bool {
            self.requests.push(SwoopMountRequest {
                sim_id,
                creature_inst,
                bike_index,
                creature_pos,
            });
            if self.reject_mounts || self.mounted.contains(&sim_id) {
                return false;
            }
            let Some(pos) = self.parked.iter().position(|b| b.bike_index == bike_index) else {
                return false;
            };
            self.parked.remove(pos);
            self.mounted.insert(sim_id);
            true
        }
    }

    fn mk_merc(id: u32, role: MercCombatRole, base_item: u32, pos: Vec3) -> MercActorSnapshot {
        MercActorSnapshot {
            sim_id: id,
            creature_inst: Some(id as usize),
            tag: format!("231_merc_{id}"),
            resref: "g_mandalor002".to_string(),
            name: format!("Mercenary Veteran {id}"),
            group: MercGroupId::PatrolGroup3,
            role,
            pos,
            facing: 0.0,
            hp: 120,
            max_hp: 120,
            combat_level: telos_role_stagger_level(role, false).0,
            alive: true,
            is_faction_hostile: true,
            engaged_hostile: true,
            in_attack_swing: false,
            backpedal_lock_s: 0.0,
            force_cc: ForceInterruptFlags::default(),
            loadout: MercWeaponLoadout::for_role(role, base_item, 1),
        }
    }

    fn mk_party_member(id: u32, pos: Vec3, melee: bool, leader: bool) -> PartyThreatSnapshot {
        PartyThreatSnapshot {
            sim_id: id,
            pos,
            facing: 0.0,
            combat_level: 0,
            alive: true,
            is_melee_threat: melee,
            is_player_leader: leader,
        }
    }

    #[test]
    fn crossfire_splits_fireteam_onto_opposite_flanks_within_60_to_140_deg_and_rifle_range() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh::default();
        let mut swoops = NullSwoopBridge;

        let party = [
            mk_party_member(1, Vec3::new(360.0, 250.0, 94.0), true, true),
            mk_party_member(2, Vec3::new(359.0, 251.0, 94.0), false, false),
        ];
        let mercs = [
            mk_merc(101, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(372.0, 249.2, 94.0)),
            mk_merc(102, MercCombatRole::SquadLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(372.0, 250.8, 94.0)),
        ];

        let res = ctrl.tick("231tel", false, 0.05, &mercs, &party, &wm, &mut swoops);
        assert_eq!(res.directives.len(), 2);

        let anchors: Vec<(f32, Vec3)> = res
            .directives
            .iter()
            .map(|d| match d.state {
                MercTacticalState::CrossfireFlank { assigned_angle_rad, target_pos }
                | MercTacticalState::CrossfireSuppress { assigned_angle_rad, hold_pos: target_pos } => {
                    (assigned_angle_rad, target_pos)
                }
                other => panic!("expected crossfire state, got {other:?}"),
            })
            .collect();

        let spread_deg = angle_diff(anchors[0].0, anchors[1].0).abs().to_degrees();
        assert!((60.0..=140.0).contains(&spread_deg), "got {spread_deg:.1} deg");
        for &(_, pos) in &anchors {
            let r = pos.truncate().distance(compute_party_centroid(&party).truncate());
            assert!((7.5..=16.5).contains(&r), "got {r:.2} m");
            assert!(wm.sample_walkable(pos.x, pos.y, pos.z).is_some());
        }
        assert!(anchors[0].1.truncate().distance(anchors[1].1.truncate()) >= ctrl.config.min_squadmate_spacing_m);
    }

    #[test]
    fn crossfire_three_mercs_respects_cliff_bounds_and_avoids_void() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh {
            min_x: -40.0,
            max_x: 40.0,
            min_y: -40.0,
            max_y: 4.0,
            ground_z: 1.0,
            ..MockWalkmesh::default()
        };
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];
        let mercs = [
            mk_merc(101, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(11.0, -2.0, 1.0)),
            mk_merc(102, MercCombatRole::HeavyGunner, telos_roster::BASE_ITEM_HEAVY_REPEATER, Vec3::new(12.0, 0.0, 1.0)),
            mk_merc(103, MercCombatRole::Skirmisher, telos_roster::BASE_ITEM_BLASTER_PISTOL, Vec3::new(11.0, 2.0, 1.0)),
        ];

        let res = ctrl.tick("231tel", false, 0.05, &mercs, &party, &wm, &mut swoops);
        assert_eq!(res.directives.len(), 3);
        for d in &res.directives {
            if let Some(target) = d.move_target {
                assert!(target.y <= wm.max_y && wm.sample_walkable(target.x, target.y, target.z).is_some());
            }
        }
    }

    #[test]
    fn smart_ranged_kiting_retreats_along_walkmesh_clear_vector_and_continues_firing() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];
        let mercs = [mk_merc(
            201,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(5.0, 0.0, 1.0),
        )];

        let res = ctrl.tick("231tel", false, 0.05, &mercs, &party, &wm, &mut swoops);
        let d = res.directives[0];
        assert!(matches!(d.state, MercTacticalState::RangedKite { .. }));
        assert_eq!(d.active_weapon, ActiveWeaponMode::Ranged);
        assert!(d.is_backpedal_kite);
        assert!(d.allow_ranged_burst);
        let esc = d.move_target.expect("kite escape target");
        assert!(esc.truncate().distance(party[0].pos.truncate()) > 5.0 + ctrl.config.kite_min_gain_m);
    }

    #[test]
    fn dynamic_cqc_melee_swap_when_cornered_or_rushed_with_anti_thrash_hysteresis() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh {
            min_x: -10.0,
            max_x: 4.5,
            min_y: -2.0,
            max_y: 2.0,
            ground_z: 1.0,
            ..MockWalkmesh::default()
        };
        let mut swoops = NullSwoopBridge;

        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];
        let merc = mk_merc(
            301,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(4.0, 0.0, 1.0),
        );
        let res = ctrl.tick("231tel", false, 0.05, &[merc.clone()], &party, &wm, &mut swoops);
        let d = res.directives[0];
        assert!(d.is_cornered);
        assert_eq!(d.active_weapon, ActiveWeaponMode::Melee);
        assert_eq!(d.combat_stats.base_item, telos_roster::BASE_ITEM_VIBROBLADE);
        assert_eq!(res.weapon_swaps.len(), 1);

        // Immediately disengage within 3.5 s swap cooldown -> MUST NOT flicker!
        let far_party = [mk_party_member(1, Vec3::new(-4.5, 0.0, 1.0), true, true)];
        let res_cd = ctrl.tick("231tel", false, 0.10, &[merc.clone()], &far_party, &wm, &mut swoops);
        assert_eq!(res_cd.directives[0].active_weapon, ActiveWeaponMode::Melee);
        assert!(res_cd.weapon_swaps.is_empty());

        // Advance past cooldown -> cleanly restores Blaster Rifle!
        let mut swapped_back = false;
        for _ in 0..40 {
            let r = ctrl.tick("231tel", false, 0.10, &[merc.clone()], &far_party, &wm, &mut swoops);
            if !r.weapon_swaps.is_empty() {
                assert_eq!(r.weapon_swaps[0].to, ActiveWeaponMode::Ranged);
                swapped_back = true;
                break;
            }
        }
        assert!(swapped_back);
    }

    #[test]
    fn force_stun_and_whirlwind_cleanly_interrupt_kiting_swaps_and_swoop_sprints() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = MockSwoopBridge {
            parked: vec![ParkedSwoopSlot {
                bike_index: 0,
                placeable_inst: Some(50),
                position: Vec3::new(15.0, 4.0, 1.0),
                facing: 0.0,
            }],
            ..Default::default()
        };

        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];
        let mut merc = mk_merc(
            401,
            MercCombatRole::Skirmisher,
            telos_roster::BASE_ITEM_BLASTER_PISTOL,
            Vec3::new(12.0, 0.0, 1.0),
        );

        let r1 = ctrl.tick("231tel", false, 0.05, &[merc.clone()], &party, &wm, &mut swoops);
        assert!(matches!(r1.directives[0].state, MercTacticalState::SprintingToSwoop { bike_index: 0, .. }));
        assert!(ctrl.bike_reservations.contains_key(&0));

        merc.force_cc.stunned = true;
        merc.force_cc.whirlwind = true;
        let r2 = ctrl.tick("231tel", false, 0.05, &[merc], &party, &wm, &mut swoops);
        assert_eq!(r2.directives[0].state, MercTacticalState::ForceInterrupted);
        assert!(r2.directives[0].move_target.is_none());
        assert!(!r2.directives[0].allow_ranged_burst);
        assert!(!ctrl.bike_reservations.contains_key(&0));
    }

    #[test]
    fn opportunistic_swoop_mount_handoff_excludes_bounty_killers_and_resumes_on_dismount() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = MockSwoopBridge {
            parked: vec![ParkedSwoopSlot {
                bike_index: 2,
                placeable_inst: Some(90),
                position: Vec3::new(18.0, 0.0, 1.0),
                facing: PI,
            }],
            ..Default::default()
        };
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];

        // Optional quest-death bounty killer `rod_killer` must NEVER mount swoop bikes (k_killers_death safety)!
        let mut rod = mk_merc(500, MercCombatRole::TsfBountyCriminal, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(17.0, 0.0, 1.0));
        rod.tag = "rod_killer".to_string();
        let mut merc_b = mk_merc(502, MercCombatRole::Skirmisher, telos_roster::BASE_ITEM_BLASTER_PISTOL, Vec3::new(12.0, 0.0, 1.0));

        let r1 = ctrl.tick("231tel", false, 0.05, &[rod.clone(), merc_b.clone()], &party, &wm, &mut swoops);
        let drod = r1.directives.iter().find(|d| d.sim_id == 500).unwrap();
        let db = r1.directives.iter().find(|d| d.sim_id == 502).unwrap();
        assert!(!matches!(drod.state, MercTacticalState::SprintingToSwoop { .. } | MercTacticalState::MountedOnSwoop { .. }));
        assert!(matches!(db.state, MercTacticalState::SprintingToSwoop { bike_index: 2, .. }));

        merc_b.pos = Vec3::new(16.4, 0.0, 1.0);
        let r2 = ctrl.tick("231tel", false, 0.05, &[rod, merc_b.clone()], &party, &wm, &mut swoops);
        assert_eq!(r2.mount_requests.len(), 1);
        assert_eq!(r2.mount_requests[0].sim_id, 502);
        assert!(swoops.is_creature_mounted(502));

        // Force Push dismounts Merc B -> clean ground recovery & tactical combat resume!
        swoops.mounted.remove(&502);
        merc_b.pos = Vec3::new(11.5, 2.0, 1.0);
        let r3 = ctrl.tick("231tel", false, 0.05, &[merc_b.clone()], &party, &wm, &mut swoops);
        assert_eq!(r3.directives[0].state, MercTacticalState::DismountRecovery);

        let mut resumed = false;
        for _ in 0..10 {
            let r = ctrl.tick("231tel", false, 0.10, &[merc_b.clone()], &party, &wm, &mut swoops);
            if matches!(r.directives[0].state, MercTacticalState::CrossfireFlank { .. } | MercTacticalState::CrossfireSuppress { .. }) {
                resumed = true;
                break;
            }
        }
        assert!(resumed);
    }

    #[test]
    fn sentry_droid_returning_triggers_all_three_patrol_groups_search_and_hunt() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 110.5, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        // Party spotted by patrol sentry droid `231_D_SentryB` far from the 3 unalerted merc groups.
        let party = [mk_party_member(1, Vec3::new(230.0, 215.0, 110.5), true, true)];
        let mut g1 = mk_merc(11, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(250.0, 199.0, 110.5));
        g1.group = MercGroupId::PatrolGroup1;
        g1.engaged_hostile = false;
        let mut g2 = mk_merc(12, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(297.0, 248.0, 102.0));
        g2.group = MercGroupId::PatrolGroup2;
        g2.engaged_hostile = false;
        let mut g3 = mk_merc(13, MercCombatRole::SquadLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(377.0, 250.0, 93.5));
        g3.group = MercGroupId::PatrolGroup3;
        g3.engaged_hostile = false;
        let mercs = [g1, g2, g3];

        let mut sentry = SentryDroidSnapshot {
            sim_id: 901,
            tag: "231_D_SentryB".to_string(),
            pos: Vec3::new(240.0, 210.0, 110.5),
            alive: true,
            is_faction_hostile: true,
            home_group: MercGroupId::PatrolGroup1,
            is_cutscene_only: false,
        };

        // Tick 1: Sentry spots party and races back toward Group 1; mercs still Idle before it reports!
        let r1 = ctrl.tick_campaign("231tel", false, 0.05, &mercs, &[sentry.clone()], None, &party, &wm, &mut swoops);
        assert!(matches!(r1.sentry_directives[0].state, SentryAlertState::ReturningToReport { .. }));
        assert!(!r1.alert_status.patrol_search_hunt_active);
        assert!(r1.directives.iter().all(|d| d.state == MercTacticalState::Idle));

        // Tick 2: Sentry survives back within 5.0 m of Group 1 -> ALL THREE groups launch Search & Hunt!
        sentry.pos = Vec3::new(248.0, 200.0, 110.5);
        let r2 = ctrl.tick_campaign("231tel", false, 0.05, &mercs, &[sentry], None, &party, &wm, &mut swoops);
        assert!(r2.sentry_directives[0].alarm_triggered_this_tick);
        assert!(r2.alert_status.patrol_search_hunt_active);
        assert_eq!(r2.directives.len(), 3);
        for d in &r2.directives {
            assert!(
                matches!(d.state, MercTacticalState::SearchAndHunt { .. }),
                "expected all 3 groups in SearchAndHunt, got {:?} for {:?}",
                d.state,
                d.group
            );
        }
    }

    #[test]
    fn destroying_sentry_droid_before_return_prevents_three_group_alarm() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 110.5, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        let party = [mk_party_member(1, Vec3::new(230.0, 215.0, 110.5), true, true)];
        let mut g1 = mk_merc(11, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(250.0, 199.0, 110.5));
        g1.group = MercGroupId::PatrolGroup1;
        g1.engaged_hostile = false;

        let mut sentry = SentryDroidSnapshot {
            sim_id: 901,
            tag: "231_D_SentryB".to_string(),
            pos: Vec3::new(240.0, 210.0, 110.5),
            alive: true,
            is_faction_hostile: true,
            home_group: MercGroupId::PatrolGroup1,
            is_cutscene_only: false,
        };

        let _ = ctrl.tick_campaign("231tel", false, 0.05, &[g1.clone()], &[sentry.clone()], None, &party, &wm, &mut swoops);
        // Player intercepts and destroys the fleeing sentry droid!
        sentry.alive = false;
        let r2 = ctrl.tick_campaign("231tel", false, 0.05, &[g1], &[sentry], None, &party, &wm, &mut swoops);
        assert_eq!(r2.sentry_directives[0].state, SentryAlertState::DestroyedBeforeReport);
        assert!(!r2.alert_status.patrol_search_hunt_active);
        assert_eq!(r2.directives[0].state, MercTacticalState::Idle);
    }

    #[test]
    fn droid_master_overcharges_warbots_from_rear_cover_and_stops_when_stunned() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 105.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        let mut dm = mk_merc(701, MercCombatRole::DroidMaster, telos_roster::BASE_ITEM_BLASTER_PISTOL, Vec3::new(469.51, 251.25, 109.57));
        dm.tag = "233_mercdm".to_string();
        dm.group = MercGroupId::DroidMasterBlockade;
        let mut bot = mk_merc(702, MercCombatRole::CombatDroid, telos_roster::BASE_ITEM_BLASTER_CARBINE, Vec3::new(472.70, 249.79, 109.59));
        bot.tag = "233_warbot".to_string();
        bot.group = MercGroupId::DroidMasterBlockade;
        let party = [mk_party_member(1, Vec3::new(470.0, 236.0, 108.5), true, true)];

        // Tick past initial 1.5 s buff readiness -> Droid Master issues overdrive order from rear cover!
        let mut saw_buff = false;
        for _ in 0..20 {
            let r = ctrl.tick_campaign("233tel", false, 0.10, &[dm.clone(), bot.clone()], &[], None, &party, &wm, &mut swoops);
            assert!(r.alert_status.droid_master_overdrive_active);
            let d_dm = r.directives.iter().find(|d| d.sim_id == 701).unwrap();
            let d_bot = r.directives.iter().find(|d| d.sim_id == 702).unwrap();
            assert!(matches!(d_dm.state, MercTacticalState::DroidMasterRearCover { .. }));
            assert!(matches!(d_bot.state, MercTacticalState::DroidScreenAdvance { .. }));
            assert_eq!(d_bot.tactical_attack_bonus, 3);
            if !r.droid_buff_orders.is_empty() {
                assert_eq!(r.droid_buff_orders[0].target_droid_ids, vec![702]);
                saw_buff = true;
                break;
            }
        }
        assert!(saw_buff, "Droid Master must emit combat overdrive orders for her war droids");

        // Force Stun Droid Master -> overdrive aura immediately drops (tactical counterplay)!
        dm.force_cc.stunned = true;
        let r_stun = ctrl.tick_campaign("233tel", false, 0.10, &[dm, bot], &[], None, &party, &wm, &mut swoops);
        assert!(!r_stun.alert_status.droid_master_overdrive_active);
        let d_bot = r_stun.directives.iter().find(|d| d.sim_id == 702).unwrap();
        assert_eq!(d_bot.tactical_attack_bonus, 0);
    }

    #[test]
    fn uphill_minefield_marksmen_hold_high_ground_and_never_walk_into_active_mines() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 108.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        let ridge = MinefieldRidgeZone {
            ridge_min_z: 107.0,
            mines: vec![
                MineHazard { id: 1, pos: Vec3::new(480.0, 224.0, 104.0), trigger_radius_m: 2.0, active: true },
                MineHazard { id: 2, pos: Vec3::new(484.0, 224.0, 104.0), trigger_radius_m: 2.0, active: true },
            ],
        };
        // Party fighting uphill BELOW the ridge (`z = 103.0 < 107.0`).
        let party = [mk_party_member(1, Vec3::new(482.0, 218.0, 103.0), true, true)];
        let mut sniper = mk_merc(801, MercCombatRole::RidgeMarksman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(482.0, 231.0, 108.0));
        sniper.group = MercGroupId::MinefieldRidge;

        let r = ctrl.tick_campaign("233tel", false, 0.05, &[sniper], &[], Some(&ridge), &party, &wm, &mut swoops);
        let d = r.directives[0];
        assert!(matches!(d.state, MercTacticalState::HighGroundHold { .. }));
        assert!(d.allow_ranged_burst, "ridge sniper must pour plunging fire down into the minefield");
        assert_eq!(d.tactical_attack_bonus, 2, "ridge hold grants +2 high ground attack bonus");
        if let Some(mt) = d.move_target {
            assert!(mt.z >= ridge.ridge_min_z, "ridge sniper must never descend off high ground!");
            assert!(!is_near_active_mine(mt.truncate(), &ridge.mines, ctrl.config.mine_safety_margin_m));
        }
    }

    #[test]
    fn alerted_encampment_and_two_phase_mercenary_leader_command_aura_and_surge() {
        let mut ctrl = TelosMercTacticsController::default();
        ctrl.set_camp_full_alert(true);
        let wm = MockWalkmesh { ground_z: 108.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        let mut leader = mk_merc(901, MercCombatRole::MercenaryLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(501.35, 254.32, 108.92));
        leader.tag = "233_mercc".to_string();
        leader.group = MercGroupId::AlertedEncampment;
        leader.engaged_hostile = false; // Full camp alert wakes the entire camp automatically once faction == HOSTILE!
        leader.hp = 300;
        leader.max_hp = 300;

        let mut elite = mk_merc(902, MercCombatRole::CampElite, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(496.24, 251.72, 109.53));
        elite.tag = "233_merc01a".to_string();
        elite.group = MercGroupId::AlertedEncampment;
        elite.engaged_hostile = false;
        let party = [mk_party_member(1, Vec3::new(490.0, 254.32, 108.92), true, true)];

        // Phase 1: Full camp alert wakes BOTH Leader and Elite; Leader's Command Aura grants Elite +2 AB!
        let r1 = ctrl.tick_campaign("233tel", false, 0.05, &[leader.clone(), elite.clone()], &[], None, &party, &wm, &mut swoops);
        assert!(r1.alert_status.camp_full_alert);
        assert!(r1.alert_status.leader_command_aura_active);
        assert!(!r1.alert_status.leader_phase_two_active);
        let d_elite = r1.directives.iter().find(|d| d.sim_id == 902).unwrap();
        assert_ne!(d_elite.state, MercTacticalState::Idle);
        assert_eq!(d_elite.tactical_attack_bonus, 2);

        // Drop Leader below 50% HP at 4.4 m -> Phase-2 Surge triggers ("No quarter!") & ferocious Vibrosword draw!
        leader.hp = 120;
        leader.pos = Vec3::new(494.4, 254.32, 108.92);
        let r2 = ctrl.tick_campaign("233tel", false, 0.05, &[leader, elite], &[], None, &party, &wm, &mut swoops);
        let d_lead = r2.directives.iter().find(|d| d.sim_id == 901).unwrap();
        assert!(r2.alert_status.leader_phase_two_active);
        assert!(d_lead.boss_phase_shift_triggered);
        assert_eq!(d_lead.callout, Some(TacticalCalloutKind::LeaderNoQuarter));
        assert_eq!(d_lead.active_weapon, ActiveWeaponMode::Melee);
        assert_eq!(d_lead.combat_stats.base_item, telos_roster::BASE_ITEM_VIBROSWORD);
        assert_eq!(
            d_lead.boss_tuning,
            Some(BossEncounterTuning::mercenary_leader().with_post_peragus_scale(11, EnemyScalingTier::Boss))
        );
        assert!((d_lead.skill_profile.hp_scale_mult - 1.20).abs() < 1e-6);
    }

    #[test]
    fn dialogue_safety_never_pre_aggros_neutral_bosses_or_killers_even_under_full_camp_alert() {
        let mut ctrl = TelosMercTacticsController::default();
        ctrl.set_camp_full_alert(true);
        let wm = MockWalkmesh { ground_z: 109.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        let party = [mk_party_member(1, Vec3::new(495.0, 260.0, 109.0), true, true)];
        let mut commander = mk_merc(950, MercCombatRole::MercenaryLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(501.35, 254.32, 108.92));
        commander.tag = "233_mercc".to_string();
        commander.group = MercGroupId::AlertedEncampment;
        commander.is_faction_hostile = false; // Waiting for `233mrcc.dlg` -> `a_mercattack`!
        commander.engaged_hostile = false;

        let mut droid_master = mk_merc(951, MercCombatRole::DroidMaster, telos_roster::BASE_ITEM_BLASTER_PISTOL, Vec3::new(469.51, 251.25, 109.57));
        droid_master.tag = "233_mercdm".to_string();
        droid_master.group = MercGroupId::DroidMasterBlockade;
        droid_master.is_faction_hostile = false; // Waiting for `233mrcd.dlg` -> `a_mercdattack`!
        droid_master.engaged_hostile = false;

        let mut rod = mk_merc(952, MercCombatRole::TsfBountyCriminal, telos_roster::BASE_ITEM_BLASTER_PISTOL, Vec3::new(295.29, 249.83, 101.30));
        rod.tag = "rod_killer".to_string();
        rod.group = MercGroupId::BountyCriminalSquad;
        rod.is_faction_hostile = false; // Waiting for `rodkill.dlg` -> `a_rodkill`!
        rod.engaged_hostile = false;

        let neutral_sentry = SentryDroidSnapshot {
            sim_id: 953,
            tag: "231_D_SentryCut".to_string(),
            pos: Vec3::new(259.63, 242.94, 111.51),
            alive: true,
            is_faction_hostile: false, // Waiting for `tr_hint_mercs`!
            home_group: MercGroupId::PatrolGroup1,
            is_cutscene_only: false,
        };

        let r = ctrl.tick_campaign(
            "233tel",
            false,
            0.05,
            &[commander, droid_master, rod],
            &[neutral_sentry],
            None,
            &party,
            &wm,
            &mut swoops,
        );
        assert!(r.sentry_directives.is_empty(), "pre-hostile sentry droid must stay untouched");
        for d in &r.directives {
            assert_eq!(d.state, MercTacticalState::Idle, "neutral dialogue NPC {} must never pre-aggro!", d.sim_id);
            assert!(d.move_target.is_none());
            assert!(!d.allow_ranged_burst);
            assert!(!d.allow_melee_attack);
        }
    }

    #[test]
    fn quest_and_module_safety_excludes_232tel_subterranean_dialog_and_non_mercs() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh::default();
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::ZERO, true, true)];
        let merc = mk_merc(601, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(10.0, 0.0, 94.0));

        // 232tel is subterranean Military Base interior (owned by base-deathtrap) -> untouched!
        assert!(!is_telos_surface_tactical_module("232tel"));
        assert!(is_telos_surface_tactical_module("231tel"));
        assert!(is_telos_surface_tactical_module("233tel"));
        assert!(ctrl.tick("232tel", false, 0.05, &[merc.clone()], &party, &wm, &mut swoops).directives.is_empty());
        assert!(ctrl.tick("204tel", false, 0.05, &[merc.clone()], &party, &wm, &mut swoops).directives.is_empty());
        assert!(ctrl.tick("231tel", true, 0.05, &[merc], &party, &wm, &mut swoops).directives.is_empty());

        // Role classification checks against exact `@scout` #23 & #31 roster!
        assert_eq!(classify_telos_mercenary("233_mercc", "Mercenary Commander", true, false, false, false, false, 22, None), Some(MercCombatRole::MercenaryLeader));
        assert_eq!(classify_telos_mercenary("233_mercdm", "Droid Master", true, false, false, false, false, 17, None), Some(MercCombatRole::DroidMaster));
        assert_eq!(classify_telos_mercenary("233_warbot", "War Droid", false, true, false, false, false, 22, None), Some(MercCombatRole::CombatDroid));
        assert_eq!(classify_telos_mercenary("233_merc01a", "Mercenary Elite", true, false, false, false, false, 18, None), Some(MercCombatRole::CampElite));
        assert_eq!(classify_telos_mercenary("rod_killer", "Rodian Killer", true, false, false, false, false, 17, None), Some(MercCombatRole::TsfBountyCriminal));
        assert_eq!(classify_telos_mercenary("dev_killer", "Devaronian Killer", true, false, false, false, false, 23, None), Some(MercCombatRole::TsfBountyCriminal));
        assert_eq!(classify_telos_mercenary("231_merce03", "Veteran Mercenary", true, false, false, false, false, 93, None), Some(MercCombatRole::VanguardMelee));
        assert_eq!(classify_telos_mercenary("c_cannok1", "Cannok", false, false, true, false, false, u32::MAX, None), None);
        assert_eq!(classify_telos_mercenary("baodur", "Bao-Dur", true, false, false, false, false, 5, None), None);
    }

    #[test]
    fn sim_weapon_swap_equips_non_droppable_vibroblade_and_restores_blaster() {
        let mut server = tsl_sim::server::Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks {
            walkable: 1,
            walk_check: 1,
            line_of_sight: 1,
            all: 1,
        };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);

        let cid = 0x200u32;
        let mut c = tsl_world::Creature::new(ObjectId(cid));
        c.object.max_hp = 120;
        c.object.set_current_hp(120);
        let rifle_id = server.ids.allocate(false);
        let mut rifle = tsl_world::Item::new(rifle_id);
        rifle.base_item = telos_roster::BASE_ITEM_BLASTER_RIFLE;
        rifle.model_variation = 2;
        rifle.flags |= tsl_world::item::flags::DROPABLE;
        c.equipment.push((telos_roster::SLOT_RIGHT_HAND, rifle));

        let mut loadout = MercWeaponLoadout::from_sim_creature(&c, MercCombatRole::Rifleman);
        assert!(loadout.has_ranged());
        assert_eq!(loadout.ranged_base_item, telos_roster::BASE_ITEM_BLASTER_RIFLE);
        assert_eq!(loadout.melee_base_item, telos_roster::BASE_ITEM_VIBROBLADE);

        area.list.push(ObjectId(cid));
        area.objects.insert(
            ObjectId(cid),
            tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: c,
                pathfind: tsl_walkmesh::Walker::new(cid, 0.4, 0.4, 1.8),
            })),
        );
        server.area = Some(area);
        let mut runner = tsl_sim::script::Runner::new(
            server,
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );

        assert!(apply_sim_weapon_swap(&mut runner, cid, ActiveWeaponMode::Melee, &mut loadout));
        let cr = runner.creature_of(cid).unwrap();
        let active = cr.data.equipment.iter().find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND).unwrap();
        assert_eq!(active.1.base_item, telos_roster::BASE_ITEM_VIBROBLADE);
        assert_eq!(active.1.flags & tsl_world::item::flags::DROPABLE, 0);
        let stowed = cr.data.equipment.iter().find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND_SET2).unwrap();
        assert_eq!(stowed.1.object.id, rifle_id);
        assert_ne!(stowed.1.flags & tsl_world::item::flags::DROPABLE, 0);

        assert!(apply_sim_weapon_swap(&mut runner, cid, ActiveWeaponMode::Ranged, &mut loadout));
        let cr = runner.creature_of(cid).unwrap();
        let restored = cr.data.equipment.iter().find(|(m, _)| *m == telos_roster::SLOT_RIGHT_HAND).unwrap();
        assert_eq!(restored.1.object.id, rifle_id);
        assert_eq!(restored.1.base_item, telos_roster::BASE_ITEM_BLASTER_RIFLE);
    }

    #[test]
    fn tsf_bounty_criminals_get_super_tough_tuning_aggressive_cqc_and_never_mount_swoops() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 102.0, ..MockWalkmesh::default() };
        let mut swoops = MockSwoopBridge {
            parked: vec![ParkedSwoopSlot {
                bike_index: 0,
                placeable_inst: Some(12),
                position: Vec3::new(300.0, 248.0, 102.0),
                facing: 0.0,
            }],
            ..Default::default()
        };
        let party = [mk_party_member(1, Vec3::new(291.5, 248.0, 102.0), true, true)];
        let mut dev = mk_merc(
            980,
            MercCombatRole::TsfBountyCriminal,
            telos_roster::BASE_ITEM_REPEATING_BLASTER,
            Vec3::new(295.0, 248.0, 102.0),
        );
        dev.tag = "dev_killer".to_string();
        dev.group = MercGroupId::BountyCriminalSquad;
        dev.hp = 80;
        dev.max_hp = 200; // Below 45% enrage threshold -> Phase-2 Bounty Criminal surge!

        let r = ctrl.tick_campaign("231tel", false, 0.05, &[dev], &[], None, &party, &wm, &mut swoops);
        let d = r.directives[0];
        assert_eq!(
            d.boss_tuning,
            Some(BossEncounterTuning::tsf_bounty_criminal().with_post_peragus_scale(10, EnemyScalingTier::Boss))
        );
        assert!((d.skill_profile.hp_scale_mult - 1.17).abs() < 1e-6);
        assert!(d.boss_phase_shift_triggered);
        assert_eq!(d.callout, Some(TacticalCalloutKind::BountyCriminalTaunt));
        // Aggressive CQC at 3.5 m draws Vibrosword instead of waiting for 3.3 m!
        assert_eq!(d.active_weapon, ActiveWeaponMode::Melee);
        assert_eq!(d.combat_stats.base_item, telos_roster::BASE_ITEM_VIBROSWORD);
        assert!(r.mount_requests.is_empty(), "quest-death bounty criminals never mount swoops");
    }

    #[test]
    fn collect_sim_battlefield_extracts_live_mercs_sentries_party_and_active_mines() {
        let mut server = tsl_sim::server::Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks {
            walkable: 1,
            walk_check: 1,
            line_of_sight: 1,
            all: 1,
        };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = tsl_sim::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);

        // Party PC
        let pc_id = 0x10u32;
        let mut pc = tsl_world::Creature::new(ObjectId(pc_id));
        pc.object.set_position([442.0, 214.0, 99.0].map(f32::to_bits), false);
        pc.object.max_hp = 150;
        pc.object.set_current_hp(150);
        pc.party_member = 1;
        pc.stats.race = 6;
        server.party.creatures.push(pc_id);
        server.party.controlled = Some(pc_id);
        area.list.push(ObjectId(pc_id));
        area.objects.insert(
            ObjectId(pc_id),
            tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: pc,
                pathfind: tsl_walkmesh::Walker::new(pc_id, 0.4, 0.4, 1.8),
            })),
        );

        // Active enemy mine trigger on the uphill slope
        let mine_id = 0x50u32;
        let mut trig = tsl_world::Trigger::new(ObjectId(mine_id));
        trig.is_trap = 1;
        trig.set_by_player_party = 0;
        trig.object.set_position([446.0, 204.0, 99.8].map(f32::to_bits), false);
        area.list.push(ObjectId(mine_id));
        area.objects.insert(ObjectId(mine_id), tsl_sim::area::Thing::Trigger(Box::new(trig)));

        // Hostile ridge sniper at X=452, Z=102.0 (auto-promoted to RidgeMarksman!)
        let merc_id = 0x60u32;
        let mut m = tsl_world::Creature::new(ObjectId(merc_id));
        m.object.tag = b"231_merc01".to_vec();
        m.object.set_position([452.0, 198.0, 102.0].map(f32::to_bits), false);
        m.object.max_hp = 100;
        m.object.set_current_hp(100);
        m.stats.race = 6;
        m.stats.faction = 1; // HOSTILE
        let mut rifle = tsl_world::Item::new(server.ids.allocate(false));
        rifle.base_item = telos_roster::BASE_ITEM_BLASTER_RIFLE;
        m.equipment.push((telos_roster::SLOT_RIGHT_HAND, rifle));
        area.list.push(ObjectId(merc_id));
        area.objects.insert(
            ObjectId(merc_id),
            tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: m,
                pathfind: tsl_walkmesh::Walker::new(merc_id, 0.4, 0.4, 1.8),
            })),
        );

        // Patrol Sentry Droid `231_D_SentryB`
        let sentry_id = 0x70u32;
        let mut sd = tsl_world::Creature::new(ObjectId(sentry_id));
        sd.object.tag = b"231_D_SentryB".to_vec();
        sd.object.set_position([282.75, 225.39, 107.59].map(f32::to_bits), false);
        sd.object.max_hp = 60;
        sd.object.set_current_hp(60);
        sd.stats.race = 5;
        sd.stats.faction = 1;
        area.list.push(ObjectId(sentry_id));
        area.objects.insert(
            ObjectId(sentry_id),
            tsl_sim::area::Thing::Creature(Box::new(tsl_sim::area::Creature {
                data: sd,
                pathfind: tsl_walkmesh::Walker::new(sentry_id, 0.4, 0.4, 1.8),
            })),
        );

        server.area = Some(area);
        let runner = tsl_sim::script::Runner::new(
            server,
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );

        let snap = collect_sim_battlefield(&runner, "231tel", |id| Some(id as usize));
        assert_eq!(snap.party.len(), 1);
        assert_eq!(snap.sentries.len(), 1);
        assert_eq!(snap.sentries[0].home_group, MercGroupId::PatrolGroup2);
        assert!(snap.sentries[0].is_faction_hostile);
        assert_eq!(snap.mercs.len(), 1);
        assert_eq!(snap.mercs[0].role, MercCombatRole::RidgeMarksman);
        assert_eq!(snap.mercs[0].backpedal_lock_s, 0.0);
        let ridge = snap.minefield_ridge.expect("active minefield ridge");
        assert_eq!(ridge.mines.len(), 1);
        assert_eq!(ridge.ridge_min_z, telos_roster::TEL231_MINEFIELD_RIDGE_MIN_Z);

        // Pull-style Forward Dodge + X lock lookup propagates cleanly into MercActorSnapshot.
        let snap_locked = collect_sim_battlefield_with_locks(
            &runner,
            "231tel",
            |id| Some(id as usize),
            |id| if id == merc_id { FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S } else { 0.0 },
        );
        assert!((snap_locked.mercs[0].backpedal_lock_s - FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S).abs() < 1e-4);
    }

    #[test]
    fn backwards_movement_scales_to_40_percent_speed_while_forward_and_lateral_keep_full_speed() {
        // 1. Direct math contract: dot(move_dir, to_player) < -0.25 -> strictly 0.40x speed.
        let to_player = Vec2::new(-1.0, 0.0);
        let (_, spd_straight_back, is_back) =
            apply_enemy_backpedal_movement_rules(Vec2::new(1.0, 0.0), to_player, 4.0, 0.0);
        assert!(is_back);
        assert!((spd_straight_back - 4.0 * ENEMY_BACKPEDAL_SPEED_MULT).abs() < 1e-4);

        let diag_back = Vec2::new(0.30, 0.9539).normalize(); // dot = -0.30 < -0.25
        let (_, spd_diag_back, is_diag_back) =
            apply_enemy_backpedal_movement_rules(diag_back, to_player, 4.0, 0.0);
        assert!(is_diag_back);
        assert!((spd_diag_back - 1.60).abs() < 1e-4);

        let diag_lateral = Vec2::new(0.20, 0.9798).normalize(); // dot = -0.20 >= -0.25
        let (_, spd_lateral, is_lat_back) =
            apply_enemy_backpedal_movement_rules(diag_lateral, to_player, 4.0, 0.0);
        assert!(!is_lat_back);
        assert!((spd_lateral - 4.0).abs() < 1e-4);

        let (_, spd_forward, is_fwd_back) =
            apply_enemy_backpedal_movement_rules(Vec2::new(-1.0, 0.0), to_player, 4.0, 0.0);
        assert!(!is_fwd_back);
        assert!((spd_forward - 4.0).abs() < 1e-4);

        // 2. Live tactical controller: kiting Rifleman moves at exact 0.40x speed, while
        //    forward-charging VanguardMelee retains full 1.0x speed.
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];
        let kiter = mk_merc(
            901,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(5.0, 0.0, 1.0),
        );
        let charger = mk_merc(
            902,
            MercCombatRole::VanguardMelee,
            telos_roster::BASE_ITEM_FORCE_PIKE,
            Vec3::new(8.0, 0.0, 1.0),
        );

        let res = ctrl.tick("231tel", false, 0.05, &[kiter, charger], &party, &wm, &mut swoops);
        let d_kite = res.directives.iter().find(|d| d.sim_id == 901).unwrap();
        let d_chg = res.directives.iter().find(|d| d.sim_id == 902).unwrap();

        assert!(matches!(d_kite.state, MercTacticalState::RangedKite { .. }));
        assert!(d_kite.is_backpedal_kite);
        let expected_kite_spd = MercCombatRole::Rifleman.run_speed_mps() * ENEMY_BACKPEDAL_SPEED_MULT;
        assert!(
            (d_kite.move_speed_mps - expected_kite_spd).abs() < 1e-3,
            "expected 0.40x kite speed {expected_kite_spd:.3}, got {:.3}",
            d_kite.move_speed_mps
        );

        assert!(matches!(d_chg.state, MercTacticalState::CqcMeleeEngage { .. }));
        assert!(!d_chg.is_backpedal_kite);
        let expected_chg_spd = MercCombatRole::VanguardMelee.run_speed_mps();
        assert!(
            (d_chg.move_speed_mps - expected_chg_spd).abs() < 1e-3,
            "expected full forward chase speed {expected_chg_spd:.3}, got {:.3}",
            d_chg.move_speed_mps
        );
    }

    #[test]
    fn backpedal_lock_pins_retreating_merc_and_expires_cleanly_after_forward_dodge_x() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];
        let kiter = mk_merc(
            910,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(5.0, 0.0, 1.0),
        );
        let charger = mk_merc(
            911,
            MercCombatRole::VanguardMelee,
            telos_roster::BASE_ITEM_FORCE_PIKE,
            Vec3::new(6.0, 0.0, 1.0),
        );

        // Unlocked frame: Rifleman kites backwards at 0.40x speed.
        let r0 = ctrl.tick("231tel", false, 0.05, &[kiter.clone(), charger.clone()], &party, &wm, &mut swoops);
        let d0 = r0.directives.iter().find(|d| d.sim_id == 910).unwrap();
        assert!(matches!(d0.state, MercTacticalState::RangedKite { .. }));
        assert!(!d0.backpedal_locked);
        assert!(d0.move_target.is_some());

        // Player lands Forward Dodge + X lunge -> pins BOTH mercs with 2.6 s backpedal_lock_s!
        ctrl.apply_backpedal_lock(910, FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S);
        ctrl.apply_backpedal_lock(911, FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S);
        let r1 = ctrl.tick("231tel", false, 0.05, &[kiter.clone(), charger.clone()], &party, &wm, &mut swoops);
        let d1_kiter = r1.directives.iter().find(|d| d.sim_id == 910).unwrap();
        let d1_charger = r1.directives.iter().find(|d| d.sim_id == 911).unwrap();

        assert!(d1_kiter.backpedal_locked);
        assert!(
            !matches!(d1_kiter.state, MercTacticalState::RangedKite { .. }),
            "pinned merc must NOT kite backwards"
        );
        // Any remaining movement must NEVER be backwards (dot < -0.25)!
        if let Some(t) = d1_kiter.move_target {
            let to_p = (party[0].pos - kiter.pos).truncate();
            let mv = (t - kiter.pos).truncate();
            assert!(
                !is_moving_backwards_from_player(mv, to_p),
                "backpedal_lock_s must suppress backwards retreat across all states"
            );
        } else {
            assert_eq!(d1_kiter.move_speed_mps, 0.0);
            assert!(d1_kiter.move_anim.is_none());
        }

        // Forward pursuit is NOT blocked by backpedal_lock_s!
        assert!(d1_charger.backpedal_locked);
        assert!(d1_charger.move_target.is_some());
        assert!((d1_charger.move_speed_mps - MercCombatRole::VanguardMelee.run_speed_mps()).abs() < 1e-3);

        // Snapshot-driven `backpedal_lock_s > 0.0` also pins without controller method call.
        let mut snap_locked = kiter.clone();
        snap_locked.sim_id = 912;
        snap_locked.backpedal_lock_s = 1.5;
        let r_snap = ctrl.tick("231tel", false, 0.05, &[snap_locked], &party, &wm, &mut swoops);
        assert!(r_snap.directives[0].backpedal_locked);
        assert!(!matches!(r_snap.directives[0].state, MercTacticalState::RangedKite { .. }));

        // Advance past 2.6 s -> lock expires cleanly and 0.40x kiting resumes!
        let mut resumed_kite = false;
        for _ in 0..30 {
            let r = ctrl.tick("231tel", false, 0.10, &[kiter.clone()], &party, &wm, &mut swoops);
            if matches!(r.directives[0].state, MercTacticalState::RangedKite { .. }) {
                assert!(!r.directives[0].backpedal_locked);
                assert!(
                    (r.directives[0].move_speed_mps
                        - MercCombatRole::Rifleman.run_speed_mps() * ENEMY_BACKPEDAL_SPEED_MULT)
                        .abs()
                        < 1e-3
                );
                resumed_kite = true;
                break;
            }
        }
        assert!(resumed_kite, "backwards kiting should resume once backpedal_lock_s expires");
        assert_eq!(ctrl.backpedal_lock_remaining(910), 0.0);
    }

    #[test]
    fn combat_movement_enforces_speed_matched_run_anim_for_non_thrusters_and_exempts_hover_droids() {
        // 1. Thruster / hover droid classifier parity (verified against retail KOTOR II models.bif):
        //    - Humanoids, legged warbots (`C_DrdWar`), AND legged sentry droids (`C_DrdSentry` /
        //      `231_D_SentryB` / `233_D_SentryD` / `g_drdtelsentr001`) MUST NOT be glide-exempt!
        assert!(!is_thruster_or_hover_droid("231_merc01", "g_mandalor002", "Mercenary", false));
        assert!(!is_thruster_or_hover_droid("233_warbot", "c_drdwar", "War Droid", true));
        assert!(!is_thruster_or_hover_droid("231_D_SentryB", "c_drdsentry", "Sentry Droid", true));
        assert!(!is_thruster_or_hover_droid("233_D_SentryD", "g_drdtelsentr001", "Droid_Telos_Sentry", true));
        assert!(is_thruster_or_hover_droid("c_drdprobe", "c_drdprobe", "Probe Droid", true));
        assert!(is_thruster_or_hover_droid("drd_furnace", "c_drdhover", "PrototypeFurnaceDroid", true));
        assert!(is_thruster_or_hover_droid("p_t3m4", "c_drdastro", "T3-M4", true));
        assert!(!is_thruster_or_hover_droid("probe_hunter", "g_merc", "Probe Hunter", false));

        // Floating-saber run clip preference (`runss`).
        let saber_hint = combat_move_anim_hint("sith_boss", "n_sith", "Sith Marauder", MercCombatRole::VanguardMelee, 4.2, true);
        assert!(!saber_hint.thruster_glide_exempt);
        assert_eq!(saber_hint.sim_anim_id, SIM_ANIM_RUN);
        assert_eq!(saber_hint.clip_candidates[0], "runss");

        // 2. Live directives: every moving humanoid & legged warbot MUST emit a mandatory
        //    speed-matched run animation hint (NO SKATING), with proportional 0.40x backpedal
        //    playback_rate (zero 2.5x treadmill skating!), while hover/probe droids are exempted.
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];

        let kiting_merc = mk_merc(
            920,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(5.0, 0.0, 1.0),
        );
        let forward_merc = mk_merc(
            923,
            MercCombatRole::VanguardMelee,
            telos_roster::BASE_ITEM_FORCE_PIKE,
            Vec3::new(8.0, 0.0, 1.0),
        );
        let mut warbot = mk_merc(
            921,
            MercCombatRole::CombatDroid,
            telos_roster::BASE_ITEM_HEAVY_REPEATER,
            Vec3::new(16.0, 0.0, 1.0),
        );
        warbot.tag = "233_warbot".to_string();
        warbot.resref = "c_drdwar".to_string();
        warbot.name = "War Droid".to_string();

        let mut legged_sentry = mk_merc(
            924,
            MercCombatRole::CombatDroid,
            telos_roster::BASE_ITEM_BLASTER_CARBINE,
            Vec3::new(16.0, -2.0, 1.0),
        );
        legged_sentry.tag = "231_D_SentryB".to_string();
        legged_sentry.resref = "c_drdsentry".to_string();
        legged_sentry.name = "Telos Sentry Droid".to_string();

        let mut hover_probe = mk_merc(
            922,
            MercCombatRole::CombatDroid,
            telos_roster::BASE_ITEM_BLASTER_CARBINE,
            Vec3::new(16.0, 2.0, 1.0),
        );
        hover_probe.tag = "c_drdprobe".to_string();
        hover_probe.resref = "c_drdprobe".to_string();
        hover_probe.name = "Hover Probe Droid".to_string();

        let res = ctrl.tick(
            "233tel",
            false,
            0.05,
            &[kiting_merc, forward_merc, warbot, legged_sentry, hover_probe],
            &party,
            &wm,
            &mut swoops,
        );

        let d_merc = res.directives.iter().find(|d| d.sim_id == 920).unwrap();
        let h_merc = d_merc.move_anim.expect("moving kiting merc must emit mandatory run anim hint");
        assert!(!h_merc.thruster_glide_exempt);
        assert_eq!(h_merc.sim_anim_id, SIM_ANIM_RUN);
        assert_eq!(h_merc.clip_candidates, &["run", "crun", "runss"]);
        // At 0.40x speed (1.62 m/s), playback_rate must match ground velocity (~0.386x), NOT 1.0x!
        assert!(
            (0.35..=0.45).contains(&h_merc.playback_rate),
            "expected speed-matched 0.40x playback_rate in 0.35..=0.45, got {}",
            h_merc.playback_rate
        );
        let loco_kite = applied_locomotion_state(d_merc).expect("applied locomotion for kiting merc");
        assert_eq!(loco_kite.sim_anim_id, SIM_ANIM_RUN);
        assert!(loco_kite.running);
        assert!((loco_kite.playback_rate - h_merc.playback_rate).abs() < 1e-6);

        let d_fwd = res.directives.iter().find(|d| d.sim_id == 923).unwrap();
        let loco_fwd = applied_locomotion_state(d_fwd).expect("applied locomotion for forward charger");
        assert_eq!(loco_fwd.sim_anim_id, SIM_ANIM_RUN);
        assert!(loco_fwd.running);
        assert!(
            loco_fwd.playback_rate > h_merc.playback_rate * 2.0,
            "forward run playback_rate ({}) must scale proportionally above 0.40x backpedal ({})",
            loco_fwd.playback_rate,
            h_merc.playback_rate
        );

        let d_warbot = res.directives.iter().find(|d| d.sim_id == 921).unwrap();
        let h_warbot = d_warbot.move_anim.expect("moving legged warbot must emit mandatory crun/run hint");
        assert!(!h_warbot.thruster_glide_exempt);
        assert_eq!(h_warbot.sim_anim_id, SIM_ANIM_RUN);
        assert_eq!(h_warbot.clip_candidates[0], "crun");

        let d_sentry = res.directives.iter().find(|d| d.sim_id == 924).unwrap();
        let h_sentry = d_sentry.move_anim.expect("moving legged sentry droid must emit mandatory crun hint");
        assert!(!h_sentry.thruster_glide_exempt, "legged C_DrdSentry must NOT be glide-exempt");
        assert_eq!(h_sentry.sim_anim_id, SIM_ANIM_RUN);
        assert_eq!(h_sentry.clip_candidates[0], "crun");

        let d_hover = res.directives.iter().find(|d| d.sim_id == 922).unwrap();
        let h_hover = d_hover.move_anim.expect("moving hover droid still gets anim hint");
        assert!(h_hover.thruster_glide_exempt, "thruster/hover droid must be glide-exempt");

        // Verify `on_forward_dodge_light_hit` public hook + `creature_ai::*` re-exports match 1:1!
        let rem = ctrl.on_forward_dodge_light_hit(920);
        assert!((rem - FORWARD_DODGE_LIGHT_BACKPEDAL_LOCK_S).abs() < 1e-4);
        assert_eq!(crate::creature_ai::ENEMY_BACKPEDAL_SPEED_MULT, 0.40);
        assert_eq!(crate::creature_ai::BACKWARD_MOVE_DOT_THRESHOLD, -0.25);
        assert_eq!(crate::creature_ai::SIM_ANIM_RUN, 0x2714);
    }

    #[test]
    fn all_player_visible_callout_barks_are_strictly_pure_ascii() {
        let all = [
            TacticalCalloutKind::FlankLeft,
            TacticalCalloutKind::FlankRight,
            TacticalCalloutKind::SuppressingFire,
            TacticalCalloutKind::TacticalFallback,
            TacticalCalloutKind::DrawingBlade,
            TacticalCalloutKind::MountingSwoop,
            TacticalCalloutKind::SentryAlarmHunt,
            TacticalCalloutKind::DroidOverdrive,
            TacticalCalloutKind::HoldTheRidge,
            TacticalCalloutKind::BountyCriminalTaunt,
            TacticalCalloutKind::LeaderNoQuarter,
            TacticalCalloutKind::FlushCover,
        ];
        for kind in all {
            let text = kind.bark_text();
            assert!(text.is_ascii(), "non-ASCII bark detected for {kind:?}: {text:?}");
            assert!(!text.is_empty());
        }
        for kind in TelosStaggerThreatKind::ALL {
            let text = kind.bark_text();
            assert!(text.is_ascii(), "non-ASCII stagger bark detected for {kind:?}: {text:?}");
            assert!(!text.is_empty());
            assert!(
                (TELOS_STAGGER_MIN_WINDUP_S..=TELOS_STAGGER_MAX_WINDUP_S).contains(&kind.windup_s()),
                "windup for {kind:?} out of 0.45..=0.85 s bounds: {}",
                kind.windup_s()
            );
            for ch in kind.telegraph_color_rgb() {
                assert!(
                    (0.0..=TELOS_TELEGRAPH_MAX_BLOOM_RGB).contains(&ch),
                    "Rule 7 bloom-unsafe RGB channel {ch} on {kind:?} (must be <= 0.76)"
                );
            }
        }
    }

    #[test]
    fn stagger_threat_dc_scaling_save_kinds_and_deterministic_d20_resolution() {
        // Verify canonical module scope + Lane A save-kind & clip-duration parity.
        assert!(is_telos_stagger_gauntlet_module("231tel"));
        assert!(is_telos_stagger_gauntlet_module("233tel"));
        assert!(is_telos_stagger_gauntlet_module("232tel"));
        assert!(!is_telos_stagger_gauntlet_module("204tel"));
        assert!((TELOS_STAGGER_DURATION_S - 0.767).abs() < 1e-6);
        assert!((TELOS_STAGGER_EVADE_CANCEL_AT_S - 0.567).abs() < 1e-6);
        assert_eq!(MAX_PENDING_STAGGER_EVENTS, 64);
        assert_eq!(StaggerSaveKind::Fortitude.as_rules_save(), tsl_rules::Save::Fort);
        assert_eq!(StaggerSaveKind::Reflex.as_rules_save(), tsl_rules::Save::Reflex);
        assert_eq!(StaggerSaveKind::Will.as_rules_save(), tsl_rules::Save::Will);
        assert_eq!(StaggerSaveKind::ReflexOrFortitude.as_rules_save(), tsl_rules::Save::Reflex);
        assert_eq!(StaggerSaveKind::from(tsl_rules::Save::Will), StaggerSaveKind::Will);
        assert_eq!(
            TelosStaggerThreatKind::SwoopRamShockwave.save_kind(),
            StaggerSaveKind::ReflexOrFortitude
        );

        // Higher-of-Reflex/Fortitude selection (preferring Reflex on ties), matching Lane A stagger.rs.
        assert_eq!(
            StaggerSaveKind::ReflexOrFortitude.resolve_save_for_bonuses(8, 5, 10),
            (tsl_rules::Save::Fort, 8)
        );
        assert_eq!(
            StaggerSaveKind::ReflexOrFortitude.resolve_save_for_bonuses(5, 8, 10),
            (tsl_rules::Save::Reflex, 8)
        );
        assert_eq!(
            StaggerSaveKind::ReflexOrFortitude.resolve_save_for_bonuses(6, 6, 10),
            (tsl_rules::Save::Reflex, 6)
        );

        // Exact baseline DCs for all 4 Telos Surface stagger threats.
        assert_eq!(
            compute_telos_stagger_dc(TelosStaggerThreatKind::HeavyRepeaterFocusBurst, MercCombatRole::HeavyGunner, false, false),
            14
        );
        assert_eq!(
            compute_telos_stagger_dc(TelosStaggerThreatKind::ConcussionGrenadeVolley, MercCombatRole::Rifleman, false, false),
            15
        );
        assert_eq!(
            compute_telos_stagger_dc(TelosStaggerThreatKind::VeteranHeavyMeleeCleave, MercCombatRole::Rifleman, false, false),
            16
        );
        assert_eq!(
            compute_telos_stagger_dc(TelosStaggerThreatKind::SwoopRamShockwave, MercCombatRole::Skirmisher, false, false),
            16
        );

        // Escalating DC scaling for Officers, High Ground/Aura, and Phase-2 Commander (clamped <= 20).
        let ridge_gren_dc = compute_telos_stagger_dc(
            TelosStaggerThreatKind::ConcussionGrenadeVolley,
            MercCombatRole::RidgeMarksman,
            false,
            true,
        );
        assert_eq!(ridge_gren_dc, 17); // 15 + 1 officer/specialist + 1 high ground
        let leader_p2_cleave = compute_telos_stagger_dc(
            TelosStaggerThreatKind::VeteranHeavyMeleeCleave,
            MercCombatRole::MercenaryLeader,
            true,
            true,
        );
        assert_eq!(leader_p2_cleave, 20); // 16 + 2 boss + 1 phase2 + 1 aura

        // Deterministic d20 resolution (nat 1 always fails, nat 20 always saves, immunity blocks).
        let impact = TelosStaggerThreat::new(
            1,
            TelosStaggerThreatKind::HeavyRepeaterFocusBurst,
            TelosStaggerThreatPhase::Impact,
            101,
            1,
            Vec3::ZERO,
            Vec3::X * 8.0,
            14,
            8,
            2,
            0.0,
        );
        assert_eq!(impact.save_kind, StaggerSaveKind::Reflex);
        assert!((impact.stagger_duration_s - 0.767).abs() < 1e-6);
        assert!((impact.evade_cancel_at_s - 0.567).abs() < 1e-6);
        assert!(impact.is_save_check_due());
        assert!(impact.resolve_deterministic_save(5, 8, false));   // 8 + 5 = 13 < 14 -> staggered
        assert!(!impact.resolve_deterministic_save(5, 9, false));  // 9 + 5 = 14 >= 14 -> saved
        assert!(impact.resolve_deterministic_save(25, 1, false));  // nat 1 -> fails
        assert!(!impact.resolve_deterministic_save(-5, 20, false));// nat 20 -> saves
        assert!(!impact.resolve_deterministic_save(-5, 1, true));  // immune -> never staggered

        // Queue overflow cap (MAX_PENDING_STAGGER_EVENTS == 64 drops oldest) + NaN/INF tick safety.
        let mut q = TelosStaggerThreatQueue::new();
        for _ in 0..80 {
            let tid = q.next_threat_id();
            let _ = q.emit_impact_or_cooldown(
                tid,
                TelosStaggerThreatKind::SwoopRamShockwave,
                200,
                1,
                Vec3::ZERO,
                Vec3::X * 3.0,
                16,
                8,
                2,
            );
        }
        assert_eq!(q.pending().len(), MAX_PENDING_STAGGER_EVENTS);
        assert_eq!(q.pending()[0].threat_id, 17, "oldest 16 events must be dropped on overflow");
        assert_eq!(q.pending()[MAX_PENDING_STAGGER_EVENTS - 1].threat_id, 80);
        // Emitting Impact must NEVER pre-arm anti-stunlock cooldown before save resolution!
        assert!(!q.is_target_on_stagger_cooldown(1));

        // Guard tick(dt) against NaN / +/-INF / negative dt so active cooldowns are never wiped.
        q.record_target_stagger_cooldown(1, TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S);
        q.tick(f32::NAN);
        q.tick(f32::INFINITY);
        q.tick(f32::NEG_INFINITY);
        q.tick(-4.0);
        q.tick(0.0);
        assert!(q.is_target_on_stagger_cooldown(1));
        assert!((q.target_cooldown_remaining_s(1) - TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S).abs() < 1e-6);

        // Non-finite cooldown inputs fall back cleanly to finite 3.5 s baseline.
        q.record_target_stagger_cooldown(2, f32::NAN);
        q.record_target_stagger_cooldown(3, f32::INFINITY);
        assert!((q.target_cooldown_remaining_s(2) - TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S).abs() < 1e-6);
        assert!((q.target_cooldown_remaining_s(3) - TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S).abs() < 1e-6);
    }

    #[test]
    fn heavy_repeater_and_concussion_volley_telegraph_timing_dodge_and_anti_stunlock_immunity() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];

        // 1. Heavy Gunner triggers HeavyRepeaterFocusBurst (Reflex DC 14, 0.65 s windup).
        let gunner = mk_merc(
            950,
            MercCombatRole::HeavyGunner,
            telos_roster::BASE_ITEM_HEAVY_REPEATER,
            Vec3::new(10.0, 0.0, 1.0),
        );
        let r0 = ctrl.tick("231tel", false, 0.05, &[gunner.clone()], &party, &wm, &mut swoops);
        assert_eq!(r0.stagger_threats.len(), 1);
        let tele = r0.stagger_threats[0];
        assert_eq!(tele.kind, TelosStaggerThreatKind::HeavyRepeaterFocusBurst);
        assert_eq!(tele.phase, TelosStaggerThreatPhase::Telegraphing);
        assert_eq!(tele.save_kind, StaggerSaveKind::Reflex);
        assert_eq!(tele.save_dc, 14);
        assert!((tele.windup_total_s - 0.65).abs() < 1e-4);
        assert!(tele.is_parry_window_open());
        assert!(tele.is_dodge_window_open());
        assert_eq!(ctrl.active_stagger_telegraphs().len(), 1);

        // Advance through 0.65 s windup -> Impact fires WITHOUT pre-arming cooldown before the save roll!
        let mut impact_ev = None;
        for _ in 0..14 {
            let r = ctrl.tick("231tel", false, 0.05, &[gunner.clone()], &party, &wm, &mut swoops);
            if let Some(ev) = r.stagger_threats.iter().find(|e| e.phase == TelosStaggerThreatPhase::Impact) {
                assert_eq!(ev.threat_id, tele.threat_id);
                assert_eq!(ev.save_dc, 14);
                assert_eq!(ev.save_kind, StaggerSaveKind::Reflex);
                impact_ev = Some(*ev);
                break;
            }
        }
        let impact_ev = impact_ev.expect("HeavyRepeaterFocusBurst must emit Impact after 0.65 s windup");
        assert!(
            !ctrl.is_target_on_stagger_cooldown(1),
            "Impact must NOT pre-arm anti-stunlock cooldown before the d20 save roll"
        );

        // A RESISTED save must NOT arm cooldown (resisted hits never suppress subsequent staggers).
        let (res_save, res_staggered) =
            ctrl.resolve_stagger_save_and_record_cooldown(&impact_ev, 4, 9, 4, 10, false);
        assert_eq!(res_save, tsl_rules::Save::Reflex);
        assert!(!res_staggered);
        assert!(!ctrl.is_target_on_stagger_cooldown(1));

        // A FAILED save strictly arms >= 3.5 s anti-stunlock cooldown!
        let (fail_save, fail_staggered) =
            ctrl.resolve_stagger_save_and_record_cooldown(&impact_ev, 4, 3, 4, 5, false);
        assert_eq!(fail_save, tsl_rules::Save::Reflex);
        assert!(fail_staggered);
        assert!(ctrl.is_target_on_stagger_cooldown(1));
        assert!(ctrl.target_stagger_cooldown_remaining_s(1) >= TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S - 0.1);

        // 2. While target 1 is on anti-stunlock cooldown, a second veteran CANNOT initiate a stunlock!
        let grenadier = mk_merc(
            951,
            MercCombatRole::SquadLeader,
            telos_roster::BASE_ITEM_DISRUPTOR_RIFLE,
            Vec3::new(11.0, 2.0, 1.0),
        );
        let r_locked = ctrl.tick("231tel", false, 0.10, &[grenadier.clone()], &party, &wm, &mut swoops);
        assert!(
            r_locked.stagger_threats.is_empty(),
            "anti-stunlock cooldown must block chained stagger windups for >= 3.5 s"
        );

        // Advance 3.6 s so cooldown expires -> Grenadier launches ConcussionGrenadeVolley (Reflex DC 15+1=16, 0.80 s)!
        for _ in 0..36 {
            let _ = ctrl.tick("231tel", false, 0.10, &[], &party, &wm, &mut swoops);
        }
        assert!(!ctrl.is_target_on_stagger_cooldown(1));

        let r_gren = ctrl.tick("231tel", false, 0.05, &[grenadier.clone()], &party, &wm, &mut swoops);
        let gtele = r_gren
            .stagger_threats
            .iter()
            .find(|e| e.kind == TelosStaggerThreatKind::ConcussionGrenadeVolley)
            .copied()
            .expect("grenadier should launch ConcussionGrenadeVolley once cooldown expires");
        assert_eq!(gtele.phase, TelosStaggerThreatPhase::Telegraphing);
        assert_eq!(gtele.save_kind, StaggerSaveKind::Reflex);
        assert!((gtele.windup_total_s - 0.80).abs() < 1e-4);
        assert!(!gtele.parryable, "concussion grenade AoE is dodgeable, not parryable");
        assert!(ctrl.notify_parry_against_merc(951, true).is_none());

        // Player runs outside the 4.2 m concussion blast ring before 0.80 s detonates -> NegatedByDodge!
        let dodged_party = [mk_party_member(1, Vec3::new(-6.0, 0.0, 1.0), true, true)];
        let mut saw_dodged = false;
        for _ in 0..17 {
            let r = ctrl.tick("231tel", false, 0.05, &[grenadier.clone()], &dodged_party, &wm, &mut swoops);
            if r.stagger_threats.iter().any(|e| e.phase == TelosStaggerThreatPhase::NegatedByDodge) {
                saw_dodged = true;
                break;
            }
        }
        assert!(saw_dodged, "evacuating outside concussion radius must emit NegatedByDodge");
        // Single-delivery contract: tick_campaign already drained stagger_queue -> zero leak, zero duplicates!
        assert!(ctrl.drain_stagger_threats().is_empty());

        // Cross-controller anti-stunlock bridge: recording a cooldown blocks merc windups immediately.
        ctrl.record_target_stagger_cooldown(1, 2.0); // Floored strictly to >= 3.5 s!
        assert!(ctrl.target_stagger_cooldown_remaining_s(1) >= TELOS_STAGGER_ANTI_STUNLOCK_COOLDOWN_S - 1e-4);
        let r_bridged = ctrl.tick("231tel", false, 0.05, &[gunner], &party, &wm, &mut swoops);
        assert!(r_bridged.stagger_threats.is_empty());
    }

    #[test]
    fn veteran_heavy_melee_cleave_parry_negation_perfect_reversal_and_force_cc_cancel() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 1.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;
        let party = [mk_party_member(1, Vec3::new(0.0, 0.0, 1.0), true, true)];

        // 0. Rank-and-file Rifleman swapped to CQC melee MUST NOT throw VeteranHeavyMeleeCleave!
        let grunt_cqc = mk_merc(
            959,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(2.0, 0.0, 1.0),
        );
        let r_grunt = ctrl.tick("231tel", false, 0.05, &[grunt_cqc], &party, &wm, &mut swoops);
        assert!(
            !r_grunt
                .stagger_threats
                .iter()
                .any(|e| e.kind == TelosStaggerThreatKind::VeteranHeavyMeleeCleave),
            "rank-and-file Rifleman must never throw VeteranHeavyMeleeCleave"
        );

        // 1. Veteran VanguardMelee triggers VeteranHeavyMeleeCleave (Fortitude DC 16+1=17, 0.55 s).
        let mut vanguard = mk_merc(
            960,
            MercCombatRole::VanguardMelee,
            telos_roster::BASE_ITEM_FORCE_PIKE,
            Vec3::new(2.0, 0.0, 1.0),
        );
        let r0 = ctrl.tick("231tel", false, 0.05, &[vanguard.clone()], &party, &wm, &mut swoops);
        let tele = r0.stagger_threats[0];
        assert_eq!(tele.kind, TelosStaggerThreatKind::VeteranHeavyMeleeCleave);
        assert_eq!(tele.save_kind, StaggerSaveKind::Fortitude);
        assert_eq!(tele.save_dc, 17);
        assert!((tele.windup_total_s - 0.55).abs() < 1e-4);
        assert!(tele.is_parry_window_open());
        assert!(ctrl.drain_stagger_threats().is_empty(), "single-delivery: queue empty after tick");

        // Perfect parry negates threat, reverses stagger onto attacker, AND opens real 1.4 s punish lock!
        let rev = ctrl
            .notify_parry_against_merc(960, true)
            .expect("perfect parry reverses melee cleave");
        assert_eq!(rev.phase, TelosStaggerThreatPhase::ReversedOnPerfectParry);
        assert!(rev.reversed_onto_attacker);
        assert_eq!(rev.target_sim_id, 960);
        assert!(!rev.is_save_check_due());
        assert!(ctrl.active_stagger_telegraphs().is_empty());
        assert!((ctrl.stagger_punish_remaining_s(960) - TELOS_PERFECT_PARRY_PUNISH_WINDOW_S).abs() < 1e-4);
        // Draining out-of-tick delivers the parry event once and does NOT duplicate on next tick!
        let out_of_tick = ctrl.drain_stagger_threats();
        assert_eq!(out_of_tick.len(), 1);
        assert_eq!(out_of_tick[0].phase, TelosStaggerThreatPhase::ReversedOnPerfectParry);

        // During the 1.4 s punish window, the parried merc is locked in ForceInterrupted with zero attacks/move!
        let r_punish = ctrl.tick("231tel", false, 0.20, &[vanguard.clone()], &party, &wm, &mut swoops);
        assert_eq!(r_punish.directives[0].state, MercTacticalState::ForceInterrupted);
        assert!(!r_punish.directives[0].allow_melee_attack);
        assert!(r_punish.directives[0].move_target.is_none());
        assert!(r_punish.stagger_threats.is_empty(), "no duplicate delivery of already-drained parry event");

        // Advance past 1.4 s punish window -> merc recovers cleanly!
        for _ in 0..13 {
            let _ = ctrl.tick("231tel", false, 0.10, &[vanguard.clone()], &party, &wm, &mut swoops);
        }
        assert_eq!(ctrl.stagger_punish_remaining_s(960), 0.0);
        let r_recov = ctrl.tick("231tel", false, 0.05, &[vanguard.clone()], &party, &wm, &mut swoops);
        assert_eq!(r_recov.directives[0].state, MercTacticalState::CqcMeleeEngage { target_id: 1 });

        // 2. Commander in Phase-2 triggers Fortitude DC 19 heavy cleave; Force Stun cancels cleanly!
        let mut leader = mk_merc(
            961,
            MercCombatRole::MercenaryLeader,
            telos_roster::BASE_ITEM_VIBROSWORD,
            Vec3::new(2.2, 0.0, 1.0),
        );
        leader.hp = 40;
        leader.max_hp = 120;
        leader.loadout = MercWeaponLoadout::for_role(
            MercCombatRole::MercenaryLeader,
            telos_roster::BASE_ITEM_VIBROSWORD,
            1,
        );
        let r_boss = ctrl.tick("233tel", false, 0.05, &[leader.clone()], &party, &wm, &mut swoops);
        let btele = r_boss
            .stagger_threats
            .iter()
            .find(|e| e.kind == TelosStaggerThreatKind::VeteranHeavyMeleeCleave)
            .copied()
            .expect("Phase-2 commander melee cleave telegraph");
        assert_eq!(btele.save_kind, StaggerSaveKind::Fortitude);
        assert_eq!(btele.save_dc, 19); // 16 + 2 boss + 1 phase2

        // Force Stun cancels active windup with zero phantom Impact!
        leader.force_cc.stunned = true;
        let r_cc = ctrl.tick("233tel", false, 0.05, &[leader], &party, &wm, &mut swoops);
        assert!(r_cc.stagger_threats.is_empty());
        assert!(ctrl.active_stagger_telegraphs().is_empty());

        // 3. Direct queue anti-stunlock check: Impact does NOT pre-arm cooldown; a resisted save
        //    leaves cooldown unarmed, while a FAILED save arms cooldown so the next hit is suppressed.
        let mut q = TelosStaggerThreatQueue::new();
        let id1 = q.next_threat_id();
        let e1 = q.emit_impact_or_cooldown(
            id1,
            TelosStaggerThreatKind::VeteranHeavyMeleeCleave,
            960,
            1,
            Vec3::X * 2.0,
            Vec3::ZERO,
            16,
            9,
            2,
        );
        assert_eq!(e1.phase, TelosStaggerThreatPhase::Impact);
        assert!(!q.is_target_on_stagger_cooldown(1), "Impact must not pre-arm cooldown before save");
        assert_eq!(
            q.resolve_save_and_record_cooldown(&e1, 10, 4, 4, 12, false),
            (tsl_rules::Save::Fort, false)
        );
        assert!(!q.is_target_on_stagger_cooldown(1), "resisted save must not arm cooldown");
        assert_eq!(
            q.resolve_save_and_record_cooldown(&e1, 2, 4, 4, 5, false),
            (tsl_rules::Save::Fort, true)
        );
        assert!(q.is_target_on_stagger_cooldown(1), "failed save must arm >= 3.5 s cooldown");
        let id2 = q.next_threat_id();
        let e2 = q.emit_impact_or_cooldown(
            id2,
            TelosStaggerThreatKind::HeavyRepeaterFocusBurst,
            961,
            1,
            Vec3::X * 8.0,
            Vec3::ZERO,
            14,
            8,
            2,
        );
        assert_eq!(e2.phase, TelosStaggerThreatPhase::SuppressedByCooldown);
        assert!(!e2.is_save_check_due());

        // Verify explicit dodge notification also works cleanly on an active windup.
        vanguard.sim_id = 962;
        let _ = ctrl.tick("231tel", false, 0.05, &[vanguard], &party, &wm, &mut swoops);
        let dodged = ctrl.notify_target_dodged_threat(1, None);
        assert_eq!(dodged.len(), 1);
        assert_eq!(dodged[0].phase, TelosStaggerThreatPhase::NegatedByDodge);
        let _ = ctrl.drain_stagger_threats();
    }

    #[test]
    fn post_peragus_hp_scale_curve_peragus_flat_telos_ramp_and_late_cap() {
        // 1. Peragus (Lv 0..=5): strictly 1.00x across every tier (0% change).
        for lv in 0..=5u8 {
            assert_eq!(post_peragus_hp_scale(lv, EnemyScalingTier::Standard), 1.00);
            assert_eq!(post_peragus_hp_scale(lv, EnemyScalingTier::Elite), 1.00);
            assert_eq!(post_peragus_hp_scale(lv, EnemyScalingTier::Boss), 1.00);
        }

        // 2. Telos Citadel / Surface / Military Base / Polar (Lv 6..=11):
        //    calibrated smooth +0.03/level ramp (1.00 -> 1.15 Elite, 1.05 -> 1.20 Boss).
        let expected_telos: [(u8, f32, f32); 6] = [
            (6, 1.00, 1.05),
            (7, 1.03, 1.08),
            (8, 1.06, 1.11),
            (9, 1.09, 1.14),
            (10, 1.12, 1.17),
            (11, 1.15, 1.20),
        ];
        for (lv, exp_elite, exp_boss) in expected_telos {
            assert_eq!(post_peragus_hp_scale(lv, EnemyScalingTier::Standard), 1.00);
            let e = post_peragus_hp_scale(lv, EnemyScalingTier::Elite);
            let b = post_peragus_hp_scale(lv, EnemyScalingTier::Boss);
            assert!(
                (e - exp_elite).abs() < 1e-6,
                "Lv {lv} Elite expected {exp_elite}, got {e}"
            );
            assert!(
                (b - exp_boss).abs() < 1e-6,
                "Lv {lv} Boss expected {exp_boss}, got {b}"
            );
        }

        // 3. Post-Telos Four Worlds / 3-Layer Form Stacking (Lv 12..=30 and u8::MAX):
        //    hard-capped 1.20x Elite / 1.25x Boss, never spongy.
        for lv in (12..=30u8).chain([50, 100, u8::MAX]) {
            assert_eq!(post_peragus_hp_scale(lv, EnemyScalingTier::Standard), 1.00);
            assert!(
                (post_peragus_hp_scale(lv, EnemyScalingTier::Elite) - 1.20).abs() < 1e-6,
                "Lv {lv} Elite must cap at 1.20x"
            );
            assert!(
                (post_peragus_hp_scale(lv, EnemyScalingTier::Boss) - 1.25).abs() < 1e-6,
                "Lv {lv} Boss must cap at 1.25x"
            );
        }

        // 4. Strictly monotonic non-decreasing and finite over the entire u8 domain (0..=255).
        for tier in [
            EnemyScalingTier::Standard,
            EnemyScalingTier::Elite,
            EnemyScalingTier::Boss,
        ] {
            let mut prev = 0.0f32;
            for lv in 0..=u8::MAX {
                let cur = post_peragus_hp_scale(lv, tier);
                assert!(cur.is_finite() && cur >= 1.00 && cur <= 1.25);
                assert!(cur >= prev, "non-monotonic scale at Lv {lv} for {tier:?}: {cur} < {prev}");
                prev = cur;
            }
        }
    }

    #[test]
    fn post_peragus_hp_scaling_edge_inputs_zero_nan_negative_or_overflow() {
        // Negative / zero base HP never revives or goes negative; i32::MAX saturates without overflow.
        for tier in [
            EnemyScalingTier::Standard,
            EnemyScalingTier::Elite,
            EnemyScalingTier::Boss,
        ] {
            for lv in [0u8, 1, 5, 8, 10, 12, 30, u8::MAX] {
                assert_eq!(scale_hit_points(i32::MIN, lv, tier), 0);
                assert_eq!(scale_hit_points(-100, lv, tier), 0);
                assert_eq!(scale_hit_points(0, lv, tier), 0);
                assert!(scale_hit_points(1, lv, tier) >= 1);
                assert_eq!(scale_hit_points(i32::MAX, lv, tier), i32::MAX);
            }
        }

        // Peragus Mk I (16 HP, Lv 2) & Mk II (22 HP, Lv 3) stay bit-exact 1.00x.
        assert_eq!(scale_hit_points(16, 2, EnemyScalingTier::Elite), 16);
        assert_eq!(scale_hit_points(22, 3, EnemyScalingTier::Boss), 22);
        // Post-Telos Lv 12+ exact integer scaling (100 -> 120 Elite / 125 Boss).
        assert_eq!(scale_hit_points(100, 12, EnemyScalingTier::Elite), 120);
        assert_eq!(scale_hit_points(100, 12, EnemyScalingTier::Boss), 125);
        assert_eq!(scale_hit_points(100, 30, EnemyScalingTier::Elite), 120);
        assert_eq!(scale_hit_points(100, 30, EnemyScalingTier::Boss), 125);

        // Stagger window sanitizer & TelosStaggerThreat::with_stagger_window reject NaN / +/-INF / sub-floor.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 0.20, 4.0] {
            let clean = sanitize_stagger_window_s(bad, 0.55);
            assert!(clean.is_finite());
            assert!(
                (MIN_FAIR_STAGGER_WINDUP_S..=MAX_FAIR_STAGGER_WINDUP_S).contains(&clean),
                "sanitized window {clean} out of 0.45..=0.85 for raw={bad}"
            );
            let ev = TelosStaggerThreat::new(
                1,
                TelosStaggerThreatKind::VeteranHeavyMeleeCleave,
                TelosStaggerThreatPhase::Telegraphing,
                10,
                1,
                Vec3::ZERO,
                Vec3::X * 2.0,
                16,
                9,
                2,
                bad,
            )
            .with_stagger_window(bad);
            assert!(ev.windup_total_s.is_finite());
            assert!((0.45..=0.85).contains(&ev.windup_total_s));
            assert!(ev.time_to_impact_s.is_finite());
            assert!((0.0..=ev.windup_total_s).contains(&ev.time_to_impact_s));
        }

        // AntiTurtleState rejects NaN / +/-INF / negative inputs cleanly with >= 3.5 s flush cooldown.
        let mut t = AntiTurtleState::new([f32::NAN, f32::INFINITY]);
        assert_eq!(t.anchor_xy, [0.0, 0.0]);
        let d_bad_pos = t.step([f32::NAN, 1.0], true, 0.1, 1.6, 2.4);
        assert!(!d_bad_pos.flank_pinch_active && !d_bad_pos.grenade_flush_ready);
        for bad_dt in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -2.0, 0.0] {
            let d = t.step([0.0, 0.0], true, bad_dt, f32::NAN, f32::NEG_INFINITY);
            assert!(d.turtle_duration_s.is_finite() && d.turtle_duration_s >= 0.0);
        }
        t.consume_flush(f32::NAN);
        assert!(t.flush_cooldown_s.is_finite() && t.flush_cooldown_s >= 3.5);
        t.consume_flush(-10.0);
        assert!(t.flush_cooldown_s >= 3.5);
    }

    #[test]
    fn skill_expression_profile_and_live_boss_elite_hp_scaling_in_tick_campaign() {
        let mut ctrl = TelosMercTacticsController::default();
        let wm = MockWalkmesh { ground_z: 102.0, ..MockWalkmesh::default() };
        let mut swoops = NullSwoopBridge;

        // Verify live `extract_sim_creature_level` across default, zero-class, and multi-class + drained slots.
        let mut cr = tsl_world::Creature::new(ObjectId(55));
        assert_eq!(extract_sim_creature_level(&cr), 1);
        cr.stats.rules.class_count = 0;
        assert_eq!(extract_sim_creature_level(&cr), 0);
        cr.stats.rules.class_count = 2;
        cr.stats.rules.classes[0].level = 10;
        cr.stats.rules.classes[0].drained = 1;
        cr.stats.rules.classes[1].level = 6;
        assert_eq!(extract_sim_creature_level(&cr), 15);

        // 1. Peragus-tier encounter (Lv 4 party + Lv 4 mercs): strictly 1.00x HP, no elite HP-only tuning.
        let mut party_p = mk_party_member(1, Vec3::new(0.0, 0.0, 102.0), true, true);
        party_p.combat_level = 4;
        let mut vanguard_p = mk_merc(10, MercCombatRole::VanguardMelee, telos_roster::BASE_ITEM_FORCE_PIKE, Vec3::new(5.0, 0.0, 102.0));
        vanguard_p.combat_level = 4;
        vanguard_p.max_hp = 100;
        vanguard_p.hp = 100;
        let mut leader_p = mk_merc(11, MercCombatRole::MercenaryLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(11.0, 2.0, 102.0));
        leader_p.combat_level = 4;
        leader_p.max_hp = 100;
        leader_p.hp = 100;

        let rp = ctrl.tick("231tel", false, 0.05, &[vanguard_p, leader_p], &[party_p], &wm, &mut swoops);
        let d_vp = rp.directives.iter().find(|d| d.sim_id == 10).unwrap();
        let d_lp = rp.directives.iter().find(|d| d.sim_id == 11).unwrap();
        assert_eq!(d_vp.skill_profile.hp_scale_mult, 1.00);
        assert_eq!(d_vp.scaled_max_hp, 100);
        assert_eq!(d_vp.boss_tuning, None, "Lv <= 5 Peragus elites must stay at 1.00x");
        assert_eq!(d_lp.skill_profile.hp_scale_mult, 1.00);
        assert_eq!(d_lp.boss_tuning, Some(BossEncounterTuning::mercenary_leader()));
        assert_eq!(rp.squad_scaled_hp_budget, 200);

        // 2. Telos Surface Lv 9 ramp (Elite 1.09x, Boss 1.14x, Standard 1.00x).
        ctrl.reset();
        let mut party_t = mk_party_member(1, Vec3::new(0.0, 0.0, 102.0), true, true);
        party_t.combat_level = 9;
        let mut grunt_t = mk_merc(20, MercCombatRole::Rifleman, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(11.0, -3.0, 102.0));
        grunt_t.combat_level = 8;
        grunt_t.max_hp = 100;
        let mut vanguard_t = mk_merc(21, MercCombatRole::VanguardMelee, telos_roster::BASE_ITEM_FORCE_PIKE, Vec3::new(5.0, 0.0, 102.0));
        vanguard_t.combat_level = 9;
        vanguard_t.max_hp = 100;
        let mut elite_t = mk_merc(22, MercCombatRole::CampElite, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(11.0, 3.0, 102.0));
        elite_t.combat_level = 9;
        elite_t.max_hp = 100;
        let mut leader_t = mk_merc(23, MercCombatRole::MercenaryLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(12.0, 0.0, 102.0));
        leader_t.combat_level = 9;
        leader_t.max_hp = 100;

        let rt = ctrl.tick("233tel", false, 0.05, &[grunt_t, vanguard_t, elite_t, leader_t], &[party_t], &wm, &mut swoops);
        let d_gt = rt.directives.iter().find(|d| d.sim_id == 20).unwrap();
        let d_vt = rt.directives.iter().find(|d| d.sim_id == 21).unwrap();
        let d_et = rt.directives.iter().find(|d| d.sim_id == 22).unwrap();
        let d_lt = rt.directives.iter().find(|d| d.sim_id == 23).unwrap();
        assert_eq!(d_gt.skill_profile.hp_scale_mult, 1.00);
        assert_eq!(d_gt.boss_tuning, None);
        assert_eq!(d_gt.scaled_max_hp, 100);
        assert!((d_vt.skill_profile.hp_scale_mult - 1.09).abs() < 1e-6);
        assert_eq!(d_vt.scaled_max_hp, 109);
        let vt_tuning = d_vt.boss_tuning.expect("Telos Lv 9 elite vanguard gets live HP-only scaling");
        assert!((vt_tuning.hp_scale_mult - 1.09).abs() < 1e-6);
        assert_eq!(vt_tuning.ac_bonus, 0);
        assert!((d_et.boss_tuning.unwrap().hp_scale_mult - (1.55 * 1.09)).abs() < 1e-5);
        assert!((d_lt.boss_tuning.unwrap().hp_scale_mult - (2.85 * 1.14)).abs() < 1e-5);
        assert_eq!(rt.squad_scaled_hp_budget, 100 + 109 + 109 + 114);

        // 3. Post-Telos / 3-Layer Stacking Lv 15 & Lv 28: hard-capped 1.20x Elite / 1.25x Boss.
        for late_lv in [15u8, 28u8] {
            ctrl.reset();
            let mut party_l = mk_party_member(1, Vec3::new(0.0, 0.0, 102.0), true, true);
            party_l.combat_level = late_lv;
            let mut elite_l = mk_merc(30, MercCombatRole::CampElite, telos_roster::BASE_ITEM_BLASTER_RIFLE, Vec3::new(11.0, 2.0, 102.0));
            elite_l.max_hp = 100;
            let mut leader_l = mk_merc(31, MercCombatRole::MercenaryLeader, telos_roster::BASE_ITEM_DISRUPTOR_RIFLE, Vec3::new(11.0, -2.0, 102.0));
            leader_l.max_hp = 100;
            let rl = ctrl.tick("233tel", false, 0.05, &[elite_l, leader_l], &[party_l], &wm, &mut swoops);
            let de = rl.directives.iter().find(|d| d.sim_id == 30).unwrap();
            let dl = rl.directives.iter().find(|d| d.sim_id == 31).unwrap();
            assert!((de.skill_profile.hp_scale_mult - 1.20).abs() < 1e-6);
            assert_eq!(de.scaled_max_hp, 120);
            assert!((de.boss_tuning.unwrap().hp_scale_mult - (1.55 * 1.20)).abs() < 1e-5);
            assert!((dl.skill_profile.hp_scale_mult - 1.25).abs() < 1e-6);
            assert_eq!(dl.scaled_max_hp, 125);
            assert!((dl.boss_tuning.unwrap().hp_scale_mult - (2.85 * 1.25)).abs() < 1e-5);
        }
    }

    #[test]
    fn fair_telegraph_windows_and_counter_parry_invariants_across_all_roles_and_levels() {
        let archetypes = [
            StaggerThreatArchetype::HeavyBurst,
            StaggerThreatArchetype::HeavyMeleeCleave,
            StaggerThreatArchetype::FlushGrenade,
            StaggerThreatArchetype::ChargeImpact,
        ];
        let roles = [
            SquadPressureRole::VanguardStagger,
            SquadPressureRole::FlankSuppress,
            SquadPressureRole::GrenadeFlush,
            SquadPressureRole::CommandAnchor,
        ];
        let tiers = [
            EnemyScalingTier::Standard,
            EnemyScalingTier::Elite,
            EnemyScalingTier::Boss,
        ];

        for lv in [0u8, 1, 5, 6, 8, 10, 11, 12, 20, 30, u8::MAX] {
            for &tier in &tiers {
                for &role in &roles {
                    let profile = TelosSkillExpressionProfile::for_level_and_tier(lv, tier, role);
                    assert!((MIN_FAIR_STAGGER_WINDUP_S..=MAX_FAIR_STAGGER_WINDUP_S).contains(&profile.stagger_window_s));
                    assert!(profile.flank_pinch_delay_s >= 1.20);
                    assert!(profile.grenade_flush_delay_s >= profile.flank_pinch_delay_s);
                    assert!((0.75..=1.00).contains(&profile.stagger_cadence_mult));

                    for &arch in &archetypes {
                        for anti_turtle in [false, true] {
                            for phase_two in [false, true] {
                                let w = profile.resolve_stagger_window_s(arch, anti_turtle, phase_two);
                                assert!(
                                    w.is_finite() && (0.45..=0.85).contains(&w),
                                    "unfair stagger window {w} for lv={lv} tier={tier:?} arch={arch:?} turtle={anti_turtle} p2={phase_two}"
                                );
                                let cp = profile.resolve_counter_parry_window_s(w, arch.parryable());
                                if arch.parryable() {
                                    assert!(
                                        cp >= COUNTER_PARRY_MIN_REACTION_S && cp <= w,
                                        "parry window {cp} out of [0.24, {w}] for {arch:?}"
                                    );
                                } else {
                                    assert_eq!(cp, 0.0, "non-parryable FlushGrenade must report 0.0 parry window");
                                }
                            }
                        }
                    }
                }
            }
        }

        // Phase-2 Mercenary Leader sharpens cleave from 0.55 s -> 0.50 s while staying strictly >= 0.45 s!
        let boss_prof = TelosSkillExpressionProfile::for_level_and_tier(
            11,
            EnemyScalingTier::Boss,
            SquadPressureRole::CommandAnchor,
        );
        let p1 = boss_prof.resolve_stagger_window_s(StaggerThreatArchetype::HeavyMeleeCleave, false, false);
        let p2 = boss_prof.resolve_stagger_window_s(StaggerThreatArchetype::HeavyMeleeCleave, false, true);
        assert!((p1 - 0.55).abs() < 1e-6);
        assert!((p2 - 0.50).abs() < 1e-6);
        assert!(p2 >= TELOS_STAGGER_MIN_WINDUP_S);
    }

    #[test]
    fn coordinated_anti_turtle_flank_pinch_vanguard_pressure_and_cover_grenade_flush() {
        let mut ctrl = TelosMercTacticsController::default();
        // Player camps behind cover (`los_blocked = true`) while a Telos Surface squad pressures them!
        let wm_cover = MockWalkmesh {
            ground_z: 102.0,
            los_blocked: true,
            ..MockWalkmesh::default()
        };
        let mut swoops = NullSwoopBridge;
        let mut party = [mk_party_member(1, Vec3::new(0.0, 0.0, 102.0), true, true)];
        party[0].combat_level = 9;

        // 1. Out of combat (`mercs = &[]`): standing still must NEVER falsely arm anti-turtle flush!
        for _ in 0..30 {
            let r = ctrl.tick("231tel", false, 0.10, &[], &party, &wm_cover, &mut swoops);
            assert!(!r.alert_status.anti_turtle_flush_active);
        }

        // 2. Squad engages while player camps in cover: SquadLeader (GrenadeFlush) + CampElite + Rifleman.
        let mut leader = mk_merc(
            990,
            MercCombatRole::SquadLeader,
            telos_roster::BASE_ITEM_DISRUPTOR_RIFLE,
            Vec3::new(11.0, 2.0, 102.0),
        );
        leader.combat_level = 9;
        let mut elite = mk_merc(
            991,
            MercCombatRole::CampElite,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(11.0, -2.0, 102.0),
        );
        elite.combat_level = 9;
        let mut flanker = mk_merc(
            992,
            MercCombatRole::Rifleman,
            telos_roster::BASE_ITEM_BLASTER_RIFLE,
            Vec3::new(12.0, 0.0, 102.0),
        );
        flanker.combat_level = 9;
        let squad = [leader.clone(), elite.clone(), flanker.clone()];

        // Step 2.4 s while player camps behind cover without moving -> anti-turtle flank pinch activates,
        // then SquadLeader lobs a high-arc ConcussionGrenadeVolley flush EVEN WITHOUT direct LOS!
        let mut saw_pinch = false;
        let mut flush_tele: Option<TelosStaggerThreat> = None;
        let mut flush_callouts = 0usize;
        for _ in 0..26 {
            let r = ctrl.tick("231tel", false, 0.10, &squad, &party, &wm_cover, &mut swoops);
            if r.alert_status.anti_turtle_flush_active {
                saw_pinch = true;
            }
            let gren_teles: Vec<TelosStaggerThreat> = r
                .stagger_threats
                .iter()
                .copied()
                .filter(|e| {
                    e.kind == TelosStaggerThreatKind::ConcussionGrenadeVolley
                        && e.phase == TelosStaggerThreatPhase::Telegraphing
                })
                .collect();
            // Strictly max 1 coordinated flush grenade per cycle (no grenade carpet-bombing!).
            assert!(gren_teles.len() <= 1, "squad must not stack simultaneous flush grenades");
            if let Some(ev) = gren_teles.first().copied() {
                flush_tele = Some(ev);
                flush_callouts += r
                    .callouts
                    .iter()
                    .filter(|&&(_, c)| c == TacticalCalloutKind::FlushCover)
                    .count();
                break;
            }
        }
        assert!(saw_pinch, "camping behind cover must trigger anti-turtle flank pinch");
        let ftele = flush_tele.expect("camping behind cover must trigger coordinated ConcussionGrenadeVolley flush");
        assert_eq!(ftele.attacker_sim_id, 990, "GrenadeFlush SquadLeader takes coordinated cover flush lead");
        assert!(
            ftele.windup_total_s >= TELOS_STAGGER_MIN_WINDUP_S && ftele.windup_total_s < 0.80,
            "anti-turtle cover flush sharpens windup fairly inside [0.45, 0.80), got {}",
            ftele.windup_total_s
        );
        assert!(!ftele.parryable && ftele.dodgeable);
        assert!(flush_callouts >= 1, "cover flush should emit pure-ASCII FlushCover callout");

        // 3. Player actively weave-dodges 5.5 m away from the locked ground ring ->
        //    immediately clears anti-turtle pressure AND negates the grenade cleanly (`NegatedByDodge`)!
        party[0].pos = Vec3::new(-5.5, 0.0, 102.0);
        let mut saw_dodge = false;
        for _ in 0..10 {
            let r = ctrl.tick("231tel", false, 0.10, &squad, &party, &wm_cover, &mut swoops);
            assert!(
                !r.alert_status.anti_turtle_flush_active,
                "active player movement (> 1.35 m) must immediately clear anti-turtle pressure"
            );
            if r.stagger_threats
                .iter()
                .any(|e| e.phase == TelosStaggerThreatPhase::NegatedByDodge)
            {
                saw_dodge = true;
                break;
            }
        }
        assert!(saw_dodge, "weave-dodging out of cover-flush blast ring must emit NegatedByDodge");

        // 4. Force-stunned squad must NOT build anti-turtle pressure while player punishes them!
        let mut stunned_squad = squad;
        for m in &mut stunned_squad {
            m.force_cc.stunned = true;
        }
        for _ in 0..25 {
            let r = ctrl.tick("231tel", false, 0.10, &stunned_squad, &party, &wm_cover, &mut swoops);
            assert!(
                !r.alert_status.anti_turtle_flush_active,
                "Force-stunned enemies must never build anti-turtle camping pressure"
            );
        }
    }
}
