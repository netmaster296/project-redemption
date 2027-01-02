//! Active Enemy Parrying, Aggressive Melee Charging, and Peragus Mining Droid
//! Networked Hivemind AI (Entries #97 #2 and #104).
//!
//! Three cohesive, pure-Rust combat AI subsystems designed to drop straight into
//! `engine/render/src/redeemed_playtest.rs` with ~15 lines of glue once `peragus-atmo-t3`
//! merges:
//!
//! 1. **Active Enemy Parrying ([`EnemyParryState`], [`EnemyParryProfile`], [`EnemyParryDecision`]):**
//!    Melee enemies evaluate incoming player strikes against archetype parry skill, frontal
//!    facing cone, finite poise, light-spam adaptation ramp, and parry cooldown. Heavy strikes
//!    shatter poise (`GuardBroken`), flanking strikes bypass parry (`BypassedFlank`), and
//!    Unblockable / Force powers bypass cleanly (`BypassedUnblockable`).
//! 2. **Active Enemy Charging / Rush ([`EnemyChargeController`], [`EnemyChargeState`]):**
//!    Aggressive melee archetypes telegraph a readable rush (`Telegraphing`) with open parry
//!    and evade counterplay windows, commit down a fixed charge lane (`Charging`) so lateral
//!    sidesteps cleanly dodge it, and deliver a high-pressure impact (`Impact`) handing off to
//!    `tsl_rules::stagger::StaggerSource` followed by a punishable `Recovery` window.
//! 3. **Peragus Mining Droid Networked Hivemind ([`MiningDroidHivemind`], [`HivemindRole`]):**
//!    Individually simple Peragus mining/excavator/maintenance droids (`is_mining_droid_template`)
//!    share a facility-area alert relay (`26.0 m` default). The instant ONE droid spots or takes
//!    damage from the player, all linked droids within relay radius immediately awaken
//!    (`alert_propagated_ids`), and a dynamic 3-Role Pressure Allocator continuously balances
//!    survivors into [`HivemindRole::Rusher`], [`HivemindRole::Suppressor`], and staggered
//!    [`HivemindRole::Grenadier`] vectors -- smoothly rebalancing whenever a droid dies or is
//!    stunned/staggered.
//!
//! # Ready-to-Drop Integration (`engine/render/src/redeemed_playtest.rs`)
//!
//! ```ignore
//! use tsl_render::hivemind_ai::{
//!     EnemyParryArchetype, EnemyParryDecision, EnemyParryState, HivemindMemberInput,
//!     IncomingPlayerStrike, MiningDroidHivemind, StrikeKind, is_mining_droid_creature,
//! };
//!
//! // 1. On incoming player melee strike against `enemies[idx]`:
//! let decision = enemy.parry_state.evaluate_incoming_strike(
//!     enemy.pos.to_array(),
//!     enemy.facing,
//!     enemy.stun_s > 0.0 || enemy.stagger_s > 0.0,
//!     &IncomingPlayerStrike::new(player_pos.to_array(), StrikeKind::Light, 18.0, rng_01),
//! );
//! if let EnemyParryDecision::Parried { recoil_stagger_s, spark_origin, .. } = decision {
//!     self.spawn_impact_sparks(scene, Vec3::from(spark_origin), true);
//!     self.apply_player_recoil(recoil_stagger_s);
//! }
//!
//! // 2. Once per combat frame in `pre_play_frame_inner`:
//! let tick = self.mining_hivemind.tick(dt, player_pos.to_array(), &member_inputs);
//! for awakened_id in tick.alert_propagated_ids {
//!     self.wake_enemy_by_sim_id(awakened_id);
//! }
//! ```

use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::TAU;

use tsl_rules::stagger::StaggerSource;

/// Default facility relay radius (meters) for Peragus Mining Droid Hivemind alert propagation.
pub const DEFAULT_HIVEMIND_RELAY_RADIUS_M: f32 = 26.0;

/// Default minimum global spacing (seconds) between consecutive hivemind grenade throws so
/// packs cannot unfairly volley multiple grenades on the exact same tick.
pub const DEFAULT_HIVEMIND_GLOBAL_GRENADE_CD_S: f32 = 4.5;

/// Default per-droid grenade cooldown (seconds).
pub const DEFAULT_HIVEMIND_DROID_GRENADE_CD_S: f32 = 8.5;

/// Default visible/audible grenade lob telegraph window (seconds).
pub const DEFAULT_HIVEMIND_GRENADE_TELEGRAPH_S: f32 = 0.75;

/// Default recoil duration (seconds) inflicted when an enemy actively parries a player light hit.
pub const DEFAULT_PARRY_RECOIL_STAGGER_S: f32 = 0.34;

/// Default counter-riposte window (seconds) opened for an enemy right after a successful parry.
pub const DEFAULT_PARRY_COUNTER_WINDOW_S: f32 = 0.65;

/// Maximum vertical elevation delta (meters) allowed for melee charge initiation and impact
/// so multi-deck catwalk rushers cannot hit or stagger targets through steel decking.
pub const MAX_CHARGE_VERTICAL_DELTA_M: f32 = 2.2;

/// Minimum horizontal melee stand-off distance (meters) maintained on charge impact so rushing
/// enemies never clip directly onto the player's capsule center (`dist == 0.0`).
pub const CHARGE_IMPACT_STANDOFF_M: f32 = 0.90;

const _: () = {
    assert!(DEFAULT_HIVEMIND_RELAY_RADIUS_M > 5.0);
    assert!(DEFAULT_HIVEMIND_GLOBAL_GRENADE_CD_S > 0.5);
    assert!(DEFAULT_HIVEMIND_GRENADE_TELEGRAPH_S > 0.2);
};

// ============================================================================
// 1. Vector Helpers (Pure [f32; 3] / [f32; 2] Engine-Native Math)
// ============================================================================

#[inline]
fn dist_sq_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

#[inline]
fn dist_2d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn normalize_2d(dx: f32, dy: f32) -> [f32; 2] {
    let len = (dx * dx + dy * dy).sqrt();
    if len > 1e-5 {
        [dx / len, dy / len]
    } else {
        [1.0, 0.0]
    }
}

#[inline]
fn point_to_segment_dist_2d(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> (f32, [f32; 3]) {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let ab_sq = abx * abx + aby * aby;
    if ab_sq <= 1e-8 {
        return (dist_2d(p, a), a);
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / ab_sq).clamp(0.0, 1.0);
    let closest = [a[0] + abx * t, a[1] + aby * t, a[2] + (b[2] - a[2]) * t];
    (dist_2d(p, closest), closest)
}

#[inline]
fn midpoint_chest(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        0.5 * (a[0] + b[0]),
        0.5 * (a[1] + b[1]),
        0.5 * (a[2] + b[2]) + 1.15,
    ]
}

// ============================================================================
// 2. Active Enemy Parrying
// ============================================================================

/// High-level melee parry archetype corresponding to `EnemyArchetype` tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnemyParryArchetype {
    /// Sith Marauder / Sith Lord / Boss lightsaber duelists.
    SithDuelist,
    /// Grandmaster martial artists / Echani / Unarmed Circuit champions.
    EchaniMaster,
    /// Counter-focused Makashi lightsaber fencers.
    MakashiDuelist,
    /// Armed melee mercenaries / vibroblade veterans / Sith Troopers.
    MercenaryMelee,
    /// Peragus melee mining / excavator droids (clunky, low-skill, breaks quickly).
    MiningDroid,
    /// Street thugs / Swoop Bruisers (telegraphed heavy brawlers, low poise).
    Brute,
    /// Non-weaponized beasts / passive targets (cannot parry).
    Beast,
}

/// Tuning parameters governing an enemy's active parry skill, facing cone, and poise budget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyParryProfile {
    /// Base probability (`0.0..=1.0`) to parry a frontal Light strike on first contact.
    pub base_parry_chance: f32,
    /// Extra parry probability added per consecutive player Light strike (`light_spam_streak`).
    pub spam_ramp_per_light: f32,
    /// Hard cap on parry probability even against relentless light spam.
    pub max_parry_chance: f32,
    /// Minimum dot product between enemy forward vector and direction-to-attacker for a valid
    /// frontal parry (e.g. `0.34` ~ +/-70 deg cone; attacks outside bypass as flanks).
    pub facing_cone_cos: f32,
    /// Cooldown (seconds) after executing a parry before another parry can trigger.
    pub parry_cooldown_s: f32,
    /// Maximum guard/parry poise pool before the enemy is guard-broken.
    pub max_poise: f32,
    /// Poise regenerated per second while not guard-broken.
    pub poise_regen_per_s: f32,
    /// Poise consumed when successfully parrying a Light strike.
    pub parry_poise_cost: f32,
    /// Multiplier applied to incoming Heavy strike poise damage.
    pub heavy_poise_damage_mult: f32,
    /// Whether this archetype can parry a Heavy strike (assuming sufficient poise).
    pub can_parry_heavy: bool,
    /// Stagger/recoil duration (seconds) returned to the player on a successful enemy parry.
    pub recoil_stagger_s: f32,
    /// Counter-riposte window (seconds) granted to the enemy on a successful parry.
    pub counter_window_s: f32,
    /// Stagger duration (seconds) inflicted on the enemy when their guard is shattered.
    pub guard_break_stagger_s: f32,
}

impl EnemyParryProfile {
    /// Canonical tuning profile for a given melee archetype.
    #[must_use]
    pub const fn for_archetype(arch: EnemyParryArchetype) -> Self {
        match arch {
            EnemyParryArchetype::SithDuelist => Self {
                base_parry_chance: 0.42,
                spam_ramp_per_light: 0.14,
                max_parry_chance: 0.78,
                facing_cone_cos: 0.25,
                parry_cooldown_s: 0.85,
                max_poise: 110.0,
                poise_regen_per_s: 16.0,
                parry_poise_cost: 22.0,
                heavy_poise_damage_mult: 1.55,
                can_parry_heavy: true,
                recoil_stagger_s: 0.40,
                counter_window_s: 0.75,
                guard_break_stagger_s: 1.50,
            },
            EnemyParryArchetype::MakashiDuelist => Self {
                base_parry_chance: 0.48,
                spam_ramp_per_light: 0.16,
                max_parry_chance: 0.82,
                facing_cone_cos: 0.25,
                parry_cooldown_s: 0.75,
                max_poise: 95.0,
                poise_regen_per_s: 18.0,
                parry_poise_cost: 20.0,
                heavy_poise_damage_mult: 1.65,
                can_parry_heavy: true,
                recoil_stagger_s: 0.42,
                counter_window_s: 0.85,
                guard_break_stagger_s: 1.45,
            },
            EnemyParryArchetype::EchaniMaster => Self {
                base_parry_chance: 0.40,
                spam_ramp_per_light: 0.14,
                max_parry_chance: 0.74,
                facing_cone_cos: 0.30,
                parry_cooldown_s: 0.90,
                max_poise: 90.0,
                poise_regen_per_s: 16.0,
                parry_poise_cost: 22.0,
                heavy_poise_damage_mult: 1.60,
                can_parry_heavy: false,
                recoil_stagger_s: 0.36,
                counter_window_s: 0.72,
                guard_break_stagger_s: 1.40,
            },
            EnemyParryArchetype::MercenaryMelee => Self {
                base_parry_chance: 0.28,
                spam_ramp_per_light: 0.12,
                max_parry_chance: 0.62,
                facing_cone_cos: 0.38,
                parry_cooldown_s: 1.25,
                max_poise: 70.0,
                poise_regen_per_s: 12.0,
                parry_poise_cost: 24.0,
                heavy_poise_damage_mult: 1.75,
                can_parry_heavy: false,
                recoil_stagger_s: DEFAULT_PARRY_RECOIL_STAGGER_S,
                counter_window_s: DEFAULT_PARRY_COUNTER_WINDOW_S,
                guard_break_stagger_s: 1.35,
            },
            EnemyParryArchetype::MiningDroid => Self {
                base_parry_chance: 0.14,
                spam_ramp_per_light: 0.08,
                max_parry_chance: 0.34,
                facing_cone_cos: 0.45,
                parry_cooldown_s: 1.80,
                max_poise: 48.0,
                poise_regen_per_s: 8.0,
                parry_poise_cost: 24.0,
                heavy_poise_damage_mult: 2.00,
                can_parry_heavy: false,
                recoil_stagger_s: 0.28,
                counter_window_s: 0.50,
                guard_break_stagger_s: 1.55,
            },
            EnemyParryArchetype::Brute => Self {
                base_parry_chance: 0.18,
                spam_ramp_per_light: 0.10,
                max_parry_chance: 0.42,
                facing_cone_cos: 0.42,
                parry_cooldown_s: 1.65,
                max_poise: 55.0,
                poise_regen_per_s: 9.0,
                parry_poise_cost: 24.0,
                heavy_poise_damage_mult: 1.90,
                can_parry_heavy: false,
                recoil_stagger_s: 0.30,
                counter_window_s: 0.55,
                guard_break_stagger_s: 1.45,
            },
            EnemyParryArchetype::Beast => Self {
                base_parry_chance: 0.0,
                spam_ramp_per_light: 0.0,
                max_parry_chance: 0.0,
                facing_cone_cos: 1.0,
                parry_cooldown_s: 0.0,
                max_poise: 0.0,
                poise_regen_per_s: 0.0,
                parry_poise_cost: 0.0,
                heavy_poise_damage_mult: 1.0,
                can_parry_heavy: false,
                recoil_stagger_s: 0.0,
                counter_window_s: 0.0,
                guard_break_stagger_s: 0.0,
            },
        }
    }
}

/// Classification of an incoming player strike evaluated by [`EnemyParryState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrikeKind {
    Light,
    Heavy,
    Unblockable,
    ForcePower,
    BlasterBolt,
}

/// Input payload describing an incoming player strike for enemy parry evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IncomingPlayerStrike {
    pub attacker_pos: [f32; 3],
    pub strike_kind: StrikeKind,
    pub poise_damage: f32,
    pub is_flank_or_backstab: bool,
    /// Deterministic uniform roll in `[0.0, 1.0)` (caller feeds seeded RNG).
    pub roll_01: f32,
}

impl IncomingPlayerStrike {
    #[must_use]
    pub const fn new(
        attacker_pos: [f32; 3],
        strike_kind: StrikeKind,
        poise_damage: f32,
        roll_01: f32,
    ) -> Self {
        Self {
            attacker_pos,
            strike_kind,
            poise_damage,
            is_flank_or_backstab: false,
            roll_01,
        }
    }

    #[must_use]
    pub const fn with_flank(mut self, is_flank_or_backstab: bool) -> Self {
        self.is_flank_or_backstab = is_flank_or_backstab;
        self
    }
}

/// Resolution returned when an enemy evaluates an incoming player strike for active parrying.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EnemyParryDecision {
    /// Enemy actively parried the strike, inflicting brief attacker recoil and opening a
    /// counter-riposte window.
    Parried {
        recoil_stagger_s: f32,
        spark_origin: [f32; 3],
        counter_window_s: f32,
        remaining_poise: f32,
    },
    /// Incoming Heavy or poise-draining strike shattered the enemy's guard.
    GuardBroken {
        stagger_s: f32,
        spark_origin: [f32; 3],
    },
    /// Strike arrived from outside the enemy's frontal parry cone or was flagged as a flank.
    BypassedFlank,
    /// Unblockable strike or Force power bypassed parrying cleanly.
    BypassedUnblockable,
    /// Enemy failed to parry (incapacitated, on cooldown, zero parry skill, or roll missed).
    Missed,
}

impl EnemyParryDecision {
    #[inline]
    #[must_use]
    pub const fn is_parried(self) -> bool {
        matches!(self, Self::Parried { .. })
    }

    #[inline]
    #[must_use]
    pub const fn is_guard_broken(self) -> bool {
        matches!(self, Self::GuardBroken { .. })
    }
}

/// Per-enemy active parry state (poise, cooldowns, light-spam adaptation, counter window).
#[derive(Clone, Debug, PartialEq)]
pub struct EnemyParryState {
    pub profile: EnemyParryProfile,
    pub poise: f32,
    pub parry_cooldown_s: f32,
    pub counter_window_s: f32,
    pub guard_broken_s: f32,
    pub light_spam_streak: u8,
    pub streak_decay_s: f32,
}

impl EnemyParryState {
    #[must_use]
    pub const fn new(profile: EnemyParryProfile) -> Self {
        Self {
            poise: profile.max_poise,
            profile,
            parry_cooldown_s: 0.0,
            counter_window_s: 0.0,
            guard_broken_s: 0.0,
            light_spam_streak: 0,
            streak_decay_s: 0.0,
        }
    }

    #[must_use]
    pub const fn for_archetype(arch: EnemyParryArchetype) -> Self {
        Self::new(EnemyParryProfile::for_archetype(arch))
    }

    /// Advances parry cooldown, counter window, light-spam streak decay, and poise recovery.
    pub fn tick(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.parry_cooldown_s = (self.parry_cooldown_s - dt).max(0.0);
        self.counter_window_s = (self.counter_window_s - dt).max(0.0);
        if self.guard_broken_s > 0.0 {
            self.guard_broken_s = (self.guard_broken_s - dt).max(0.0);
            if self.guard_broken_s <= 0.0 {
                self.poise = self.profile.max_poise * 0.65;
            }
        } else if self.profile.max_poise > 0.0 {
            self.poise = (self.poise + self.profile.poise_regen_per_s * dt).min(self.profile.max_poise);
        }
        if self.streak_decay_s > 0.0 {
            self.streak_decay_s = (self.streak_decay_s - dt).max(0.0);
            if self.streak_decay_s <= 0.0 {
                self.light_spam_streak = 0;
            }
        }
    }

    /// Consumes an active counter-riposte window when the enemy launches a counter strike.
    pub fn consume_counter_window(&mut self) -> bool {
        if self.counter_window_s > 0.0 {
            self.counter_window_s = 0.0;
            true
        } else {
            false
        }
    }

    /// Current effective parry probability (`0.0..=1.0`) for a frontal Light strike.
    #[must_use]
    pub fn effective_light_parry_chance(&self) -> f32 {
        if self.profile.max_parry_chance <= 0.0 {
            return 0.0;
        }
        (self.profile.base_parry_chance
            + f32::from(self.light_spam_streak) * self.profile.spam_ramp_per_light)
            .clamp(0.0, self.profile.max_parry_chance)
    }

    /// Evaluates an incoming player strike against facing cone, poise, archetype skill, and cooldown.
    pub fn evaluate_incoming_strike(
        &mut self,
        enemy_pos: [f32; 3],
        enemy_facing_yaw: f32,
        enemy_incapacitated: bool,
        strike: &IncomingPlayerStrike,
    ) -> EnemyParryDecision {
        if self.profile.max_parry_chance <= 0.0 || self.profile.max_poise <= 0.0 {
            return EnemyParryDecision::Missed;
        }
        if enemy_incapacitated || self.guard_broken_s > 0.0 {
            return EnemyParryDecision::Missed;
        }
        if matches!(strike.strike_kind, StrikeKind::Unblockable | StrikeKind::ForcePower) {
            self.light_spam_streak = 0;
            return EnemyParryDecision::BypassedUnblockable;
        }
        if strike.strike_kind == StrikeKind::BlasterBolt {
            return EnemyParryDecision::Missed;
        }

        // Frontal facing-cone check: flanking / rear strikes cleanly bypass parrying.
        if strike.is_flank_or_backstab {
            self.light_spam_streak = 0;
            return EnemyParryDecision::BypassedFlank;
        }
        let dx = strike.attacker_pos[0] - enemy_pos[0];
        let dy = strike.attacker_pos[1] - enemy_pos[1];
        let yaw = if enemy_facing_yaw.is_finite() {
            enemy_facing_yaw
        } else {
            0.0
        };
        if dx * dx + dy * dy > 1e-8 {
            let to_atk = normalize_2d(dx, dy);
            let fwd = [yaw.cos(), yaw.sin()];
            let dot = fwd[0] * to_atk[0] + fwd[1] * to_atk[1];
            if dot < self.profile.facing_cone_cos {
                self.light_spam_streak = 0;
                return EnemyParryDecision::BypassedFlank;
            }
        }

        let spark_origin = midpoint_chest(enemy_pos, strike.attacker_pos);
        let incoming_poise = if strike.poise_damage.is_finite() {
            strike.poise_damage.max(0.0)
        } else {
            0.0
        };
        let roll = if strike.roll_01.is_finite() {
            strike.roll_01.clamp(0.0, 0.9999)
        } else {
            1.0
        };

        if strike.strike_kind == StrikeKind::Heavy {
            self.light_spam_streak = 0;
            let heavy_cost = (incoming_poise * self.profile.heavy_poise_damage_mult)
                .max(self.profile.parry_poise_cost * 1.4);
            self.poise = (self.poise - heavy_cost).max(0.0);
            if !self.profile.can_parry_heavy || self.poise <= 0.0 {
                self.guard_broken_s = self.profile.guard_break_stagger_s;
                self.parry_cooldown_s = self.profile.parry_cooldown_s;
                self.counter_window_s = 0.0;
                return EnemyParryDecision::GuardBroken {
                    stagger_s: self.profile.guard_break_stagger_s,
                    spark_origin,
                };
            }
            if self.parry_cooldown_s > 0.0 {
                return EnemyParryDecision::Missed;
            }
            let heavy_chance = (self.profile.base_parry_chance * 0.65).clamp(0.0, self.profile.max_parry_chance);
            if roll < heavy_chance {
                self.parry_cooldown_s = self.profile.parry_cooldown_s;
                self.counter_window_s = self.profile.counter_window_s;
                return EnemyParryDecision::Parried {
                    recoil_stagger_s: self.profile.recoil_stagger_s,
                    spark_origin,
                    counter_window_s: self.profile.counter_window_s,
                    remaining_poise: self.poise,
                };
            }
            return EnemyParryDecision::Missed;
        }

        // Light strike evaluation with light-spam adaptation ramp.
        self.streak_decay_s = 2.6;
        if self.parry_cooldown_s > 0.0 {
            self.light_spam_streak = self.light_spam_streak.saturating_add(1).min(5);
            return EnemyParryDecision::Missed;
        }
        let chance = self.effective_light_parry_chance();
        if roll < chance {
            let cost = self.profile.parry_poise_cost.max(incoming_poise * 0.75);
            self.poise = (self.poise - cost).max(0.0);
            self.light_spam_streak = 0;
            self.parry_cooldown_s = self.profile.parry_cooldown_s;
            if self.poise <= 0.0 {
                self.guard_broken_s = self.profile.guard_break_stagger_s;
                self.counter_window_s = 0.0;
                return EnemyParryDecision::GuardBroken {
                    stagger_s: self.profile.guard_break_stagger_s,
                    spark_origin,
                };
            }
            self.counter_window_s = self.profile.counter_window_s;
            EnemyParryDecision::Parried {
                recoil_stagger_s: self.profile.recoil_stagger_s,
                spark_origin,
                counter_window_s: self.profile.counter_window_s,
                remaining_poise: self.poise,
            }
        } else {
            self.light_spam_streak = self.light_spam_streak.saturating_add(1).min(5);
            EnemyParryDecision::Missed
        }
    }
}

// ============================================================================
// 3. Active Enemy Charging / Rush State Machine
// ============================================================================

/// Tuning profile for aggressive melee rush / charge attacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyChargeProfile {
    pub min_trigger_dist_m: f32,
    pub max_trigger_dist_m: f32,
    pub telegraph_s: f32,
    pub charge_speed_mps: f32,
    pub max_charge_s: f32,
    pub impact_radius_m: f32,
    pub recovery_s: f32,
    pub cooldown_s: f32,
    pub stagger_source: StaggerSource,
}

impl EnemyChargeProfile {
    /// Aggressive humanoid / Sith / Echani / Brute melee rush.
    #[must_use]
    pub const fn aggressive_melee() -> Self {
        Self {
            min_trigger_dist_m: 4.5,
            max_trigger_dist_m: 13.5,
            telegraph_s: 0.55,
            charge_speed_mps: 10.5,
            max_charge_s: 1.15,
            impact_radius_m: 1.65,
            recovery_s: 0.85,
            cooldown_s: 5.5,
            stagger_source: StaggerSource::EnemyHeavyHit,
        }
    }

    /// Mining Droid Hivemind Rusher thruster/piston surge.
    #[must_use]
    pub const fn mining_droid_rusher() -> Self {
        Self {
            min_trigger_dist_m: 4.0,
            max_trigger_dist_m: 12.5,
            telegraph_s: 0.60,
            charge_speed_mps: 8.8,
            max_charge_s: 1.25,
            impact_radius_m: 1.55,
            recovery_s: 0.95,
            cooldown_s: 5.0,
            stagger_source: StaggerSource::SwoopChargeImpact,
        }
    }
}

/// Lifecycle state of an active enemy melee rush / charge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EnemyChargeState {
    Idle,
    Telegraphing {
        remaining_s: f32,
        target_pos: [f32; 3],
        aim_dir: [f32; 2],
    },
    Charging {
        speed_mps: f32,
        dir: [f32; 2],
        remaining_s: f32,
        distance_traveled_m: f32,
    },
    Impact {
        impact_pos: [f32; 3],
        recovery_remaining_s: f32,
    },
    Recovery {
        remaining_s: f32,
    },
}

/// Per-frame motion, counterplay window, and impact output produced by [`EnemyChargeController`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyChargeStep {
    pub state: EnemyChargeState,
    pub move_delta: [f32; 3],
    pub facing_yaw: Option<f32>,
    pub telegraph_vfx_active: bool,
    pub parry_window_open: bool,
    pub evade_window_open: bool,
    pub impact_triggered: bool,
    pub stagger_source: Option<StaggerSource>,
}

/// Stateful controller driving an enemy's `Telegraphing -> Charging -> Impact / Recovery` rush.
#[derive(Clone, Debug, PartialEq)]
pub struct EnemyChargeController {
    pub profile: EnemyChargeProfile,
    pub state: EnemyChargeState,
    pub cooldown_s: f32,
}

impl EnemyChargeController {
    #[must_use]
    pub const fn new(profile: EnemyChargeProfile) -> Self {
        Self {
            profile,
            state: EnemyChargeState::Idle,
            cooldown_s: 0.0,
        }
    }

    #[inline]
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !matches!(self.state, EnemyChargeState::Idle)
    }

    /// Evaluates whether the enemy may begin a telegraphed charge right now.
    #[must_use]
    pub fn can_start_charge(
        &self,
        enemy_pos: [f32; 3],
        target_pos: [f32; 3],
        has_los: bool,
        enemy_incapacitated: bool,
    ) -> bool {
        if enemy_incapacitated || !has_los || self.cooldown_s > 0.0 || self.is_active() {
            return false;
        }
        if (target_pos[2] - enemy_pos[2]).abs() > MAX_CHARGE_VERTICAL_DELTA_M {
            return false;
        }
        let d = dist_2d(enemy_pos, target_pos);
        d >= self.profile.min_trigger_dist_m && d <= self.profile.max_trigger_dist_m
    }

    /// Resets any active charge state to `Idle` (e.g. when a hivemind droid rotates out of `Rusher`)
    /// while preserving remaining cooldown.
    pub fn reset(&mut self) {
        self.state = EnemyChargeState::Idle;
    }

    /// Attempts to initiate a telegraphed charge toward `target_pos`.
    pub fn try_start_charge(
        &mut self,
        enemy_pos: [f32; 3],
        target_pos: [f32; 3],
        has_los: bool,
        enemy_incapacitated: bool,
    ) -> bool {
        if !self.can_start_charge(enemy_pos, target_pos, has_los, enemy_incapacitated) {
            return false;
        }
        let aim_dir = normalize_2d(target_pos[0] - enemy_pos[0], target_pos[1] - enemy_pos[1]);
        self.state = EnemyChargeState::Telegraphing {
            remaining_s: self.profile.telegraph_s,
            target_pos,
            aim_dir,
        };
        true
    }

    /// Interrupts an in-progress telegraph or charge when parried by the player, opening a full
    /// punish recovery window.
    pub fn interrupt_by_parry(&mut self, parry_stagger_s: f32) {
        self.state = EnemyChargeState::Recovery {
            remaining_s: parry_stagger_s.max(self.profile.recovery_s),
        };
        self.cooldown_s = self.profile.cooldown_s;
    }

    /// Cancels an active telegraph or charge due to Force Push / stun / knockback / wall slam.
    /// Does not overwrite an already-active `Recovery` or `Impact` window.
    pub fn interrupt_by_cc_or_wall(&mut self) {
        if matches!(
            self.state,
            EnemyChargeState::Telegraphing { .. } | EnemyChargeState::Charging { .. }
        ) {
            self.state = EnemyChargeState::Recovery {
                remaining_s: self.profile.recovery_s * 0.75,
            };
            self.cooldown_s = self.cooldown_s.max(self.profile.cooldown_s * 0.65);
        }
    }

    /// Steps the charge state machine forward by `dt` seconds.
    pub fn tick(
        &mut self,
        dt: f32,
        enemy_pos: [f32; 3],
        target_pos: [f32; 3],
        enemy_incapacitated: bool,
    ) -> EnemyChargeStep {
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if self.cooldown_s > 0.0 {
            self.cooldown_s = (self.cooldown_s - safe_dt).max(0.0);
        }
        if enemy_incapacitated
            && matches!(
                self.state,
                EnemyChargeState::Telegraphing { .. } | EnemyChargeState::Charging { .. }
            )
        {
            self.interrupt_by_cc_or_wall();
        }

        match self.state {
            EnemyChargeState::Idle => EnemyChargeStep {
                state: self.state,
                move_delta: [0.0; 3],
                facing_yaw: None,
                telegraph_vfx_active: false,
                parry_window_open: false,
                evade_window_open: false,
                impact_triggered: false,
                stagger_source: None,
            },
            EnemyChargeState::Telegraphing {
                mut remaining_s,
                mut aim_dir,
                ..
            } => {
                // Track target early during telegraph; lock lane in final 0.18 s so sidestepping
                // at the telegraph flash reliably evades the rush!
                if remaining_s > 0.18 {
                    aim_dir = normalize_2d(target_pos[0] - enemy_pos[0], target_pos[1] - enemy_pos[1]);
                }
                remaining_s -= safe_dt;
                let yaw = aim_dir[1].atan2(aim_dir[0]);
                if remaining_s <= 0.0 {
                    let next = EnemyChargeState::Charging {
                        speed_mps: self.profile.charge_speed_mps,
                        dir: aim_dir,
                        remaining_s: self.profile.max_charge_s,
                        distance_traveled_m: 0.0,
                    };
                    self.state = next;
                    EnemyChargeStep {
                        state: next,
                        move_delta: [0.0; 3],
                        facing_yaw: Some(yaw),
                        telegraph_vfx_active: true,
                        parry_window_open: true,
                        evade_window_open: true,
                        impact_triggered: false,
                        stagger_source: None,
                    }
                } else {
                    let next = EnemyChargeState::Telegraphing {
                        remaining_s,
                        target_pos,
                        aim_dir,
                    };
                    self.state = next;
                    EnemyChargeStep {
                        state: next,
                        move_delta: [0.0; 3],
                        facing_yaw: Some(yaw),
                        telegraph_vfx_active: true,
                        parry_window_open: remaining_s <= 0.25,
                        evade_window_open: true,
                        impact_triggered: false,
                        stagger_source: None,
                    }
                }
            }
            EnemyChargeState::Charging {
                speed_mps,
                dir,
                mut remaining_s,
                mut distance_traveled_m,
            } => {
                let step_m = speed_mps * safe_dt;
                let delta = [dir[0] * step_m, dir[1] * step_m, 0.0];
                let next_pos = [enemy_pos[0] + delta[0], enemy_pos[1] + delta[1], enemy_pos[2]];
                distance_traveled_m += step_m;
                remaining_s -= safe_dt;
                let yaw = dir[1].atan2(dir[0]);
                // Multi-deck 3D Z gate + swept segment check prevents both catwalk floor clipping
                // and high-speed charge tunneling on frame hitches!
                let z_ok = (target_pos[2] - enemy_pos[2]).abs() <= MAX_CHARGE_VERTICAL_DELTA_M;
                let (dist_to_target, closest_pt) =
                    point_to_segment_dist_2d(target_pos, enemy_pos, next_pos);
                if z_ok && dist_to_target <= self.profile.impact_radius_m {
                    // Clamp stop position to melee stand-off (~0.9 m) so charger never clips onto
                    // the player's capsule center (`dist == 0.0`)!
                    let stop_pos = if dist_2d(closest_pt, target_pos) < CHARGE_IMPACT_STANDOFF_M {
                        if dist_2d(enemy_pos, target_pos) <= CHARGE_IMPACT_STANDOFF_M {
                            enemy_pos
                        } else {
                            let away = normalize_2d(
                                enemy_pos[0] - target_pos[0],
                                enemy_pos[1] - target_pos[1],
                            );
                            [
                                target_pos[0] + away[0] * CHARGE_IMPACT_STANDOFF_M,
                                target_pos[1] + away[1] * CHARGE_IMPACT_STANDOFF_M,
                                enemy_pos[2],
                            ]
                        }
                    } else {
                        closest_pt
                    };
                    let impact_delta = [
                        stop_pos[0] - enemy_pos[0],
                        stop_pos[1] - enemy_pos[1],
                        0.0,
                    ];
                    let next = EnemyChargeState::Impact {
                        impact_pos: stop_pos,
                        recovery_remaining_s: self.profile.recovery_s,
                    };
                    self.state = next;
                    self.cooldown_s = self.profile.cooldown_s;
                    return EnemyChargeStep {
                        state: next,
                        move_delta: impact_delta,
                        facing_yaw: Some(yaw),
                        telegraph_vfx_active: false,
                        parry_window_open: true,
                        evade_window_open: true,
                        impact_triggered: true,
                        stagger_source: Some(self.profile.stagger_source),
                    };
                }
                if remaining_s <= 0.0 {
                    let next = EnemyChargeState::Recovery {
                        remaining_s: self.profile.recovery_s,
                    };
                    self.state = next;
                    self.cooldown_s = self.profile.cooldown_s;
                    return EnemyChargeStep {
                        state: next,
                        move_delta: delta,
                        facing_yaw: Some(yaw),
                        telegraph_vfx_active: false,
                        parry_window_open: false,
                        evade_window_open: false,
                        impact_triggered: false,
                        stagger_source: None,
                    };
                }
                let next = EnemyChargeState::Charging {
                    speed_mps,
                    dir,
                    remaining_s,
                    distance_traveled_m,
                };
                self.state = next;
                EnemyChargeStep {
                    state: next,
                    move_delta: delta,
                    facing_yaw: Some(yaw),
                    telegraph_vfx_active: false,
                    parry_window_open: true,
                    evade_window_open: true,
                    impact_triggered: false,
                    stagger_source: None,
                }
            }
            EnemyChargeState::Impact {
                impact_pos,
                mut recovery_remaining_s,
            } => {
                recovery_remaining_s -= safe_dt;
                self.state = if recovery_remaining_s <= 0.0 {
                    EnemyChargeState::Idle
                } else {
                    EnemyChargeState::Impact {
                        impact_pos,
                        recovery_remaining_s,
                    }
                };
                EnemyChargeStep {
                    state: self.state,
                    move_delta: [0.0; 3],
                    facing_yaw: None,
                    telegraph_vfx_active: false,
                    parry_window_open: false,
                    evade_window_open: false,
                    impact_triggered: false,
                    stagger_source: None,
                }
            }
            EnemyChargeState::Recovery { mut remaining_s } => {
                remaining_s -= safe_dt;
                self.state = if remaining_s <= 0.0 {
                    EnemyChargeState::Idle
                } else {
                    EnemyChargeState::Recovery { remaining_s }
                };
                EnemyChargeStep {
                    state: self.state,
                    move_delta: [0.0; 3],
                    facing_yaw: None,
                    telegraph_vfx_active: false,
                    parry_window_open: false,
                    evade_window_open: false,
                    impact_triggered: false,
                    stagger_source: None,
                }
            }
        }
    }
}

// ============================================================================
// 4. Peragus Mining Droid Networked Hivemind
// ============================================================================

/// Returns `true` when `(tag, template)` identifies a Peragus mining, excavator, or maintenance
/// droid eligible for the networked facility hivemind.
///
/// Matches verified retail KOTOR II `101per`-`106per` templates (`g_assassindrd002`..`010`,
/// `g_droid_mine_*`, `c_drdmine*`, `c_drdmkone*`, `c_drdmktwo*`, `c_mk1_drd*`, `c_mk2_drd*`,
/// `c_drdspyder*`, `mk1droid*`, `mk2droid*`, `tdroid`, `106droid*`) while strictly excluding
/// HK-50/HK-47, T3-M4/astromech allies, Fire Suppression Turrets, Floating Mines, Telos Military
/// Droids (`232tel` `tdroid001`), Peragus holograms (`HoloDroid`, `Holo1..3`), and the Prototype
/// Furnace Superboss (`pr_106_boss`).
///
/// When `area_resref` is known, prefer [`is_mining_droid_in_area`] so `105per`'s repurposed
/// `g_assassindrd007` (`"Fire Suppression Droid Mark I{Freeze Ray}"`) is routed exclusively to
/// [`crate::peragus_hazards::is_fire_suppression_turret`].
#[must_use]
pub fn is_mining_droid_template(tag: &str, template: &str) -> bool {
    is_mining_droid_creature(tag, template, "", "")
}

/// Area-aware mining-droid classifier enforcing strict mutual exclusion with Peragus Fire
/// Suppression Turrets (`105per` `g_assassindrd007` `"Fire Suppression Droid Mark I{Freeze Ray}"`)
/// and Peragus Floating Mines (`g_floatingmin*`), while excluding non-Peragus military droids
/// (`232tel` `tdroid001`) and Peragus holograms (`HoloDroid`, `Holo1..3`).
#[must_use]
pub fn is_mining_droid_in_area(
    area_resref: &str,
    tag: &str,
    template: &str,
    display_name: &str,
    model_name: &str,
) -> bool {
    if crate::peragus_hazards::is_fire_suppression_turret_ex(
        area_resref,
        tag,
        template,
        display_name,
        model_name,
    ) || crate::peragus_hazards::is_floating_mine_ex(
        area_resref,
        tag,
        template,
        display_name,
        model_name,
    ) {
        return false;
    }
    if !area_resref.trim().is_empty() && !crate::peragus_hazards::is_peragus_module(area_resref) {
        return false;
    }
    is_mining_droid_creature(tag, template, display_name, model_name)
}

/// Extended mining-droid classifier also checking optional display name and `.mdl` model name.
#[must_use]
pub fn is_mining_droid_creature(
    tag: &str,
    template: &str,
    display_name: &str,
    model_name: &str,
) -> bool {
    let tl = tag.trim().to_ascii_lowercase();
    let tpl = template.trim().to_ascii_lowercase();
    let nl = display_name.trim().to_ascii_lowercase();
    let ml = model_name.trim().to_ascii_lowercase();

    // Explicit exclusions: bosses, HK-series, friendly astromechs, turrets, floating mines,
    // Telos military droids (`232tel` `tdroid001`), and Peragus holograms (`HoloDroid`, `Holo1..3`).
    let excluded = [tl.as_str(), tpl.as_str(), nl.as_str(), ml.as_str()]
        .into_iter()
        .any(|s| {
            s.contains("pr_106_boss")
                || s.contains("prototype mining droid")
                || s.contains("hk47")
                || s.contains("hk50")
                || s.starts_with("p_hk")
                || s.starts_with("p_t3")
                || s.contains("t3m4")
                || s.contains("t3-m4")
                || s.starts_with("c_drdastro")
                || s == "3cfd"
                || s.contains("turret")
                || s.contains("fire_supp")
                || s.contains("firesupp")
                || s.contains("fire suppression")
                || s.contains("fire extinguisher")
                || s.contains("freeze ray")
                || s.contains("floatingmin")
                || s.contains("floating_mine")
                || s.contains("floating mine")
                || s.contains("minefloating")
                || s.contains("fltmine")
                || s.contains("telos")
                || s.contains("hologram")
                || s.contains("{holo")
        })
        || tl.contains("holo")
        || tpl.starts_with("holo")
        || tpl.starts_with("tdroid0");
    if excluded {
        return false;
    }

    // Verified retail Peragus mining / excavator / maintenance droid template & tag prefixes.
    let matches_tpl = tpl.starts_with("c_drdmine")
        || tpl.starts_with("c_drdmkone")
        || tpl.starts_with("c_drdmktwo")
        || tpl.starts_with("c_mk1_drd")
        || tpl.starts_with("c_mk2_drd")
        || tpl.starts_with("c_drdspyder")
        || tpl.starts_with("g_droid_mine")
        || tpl.starts_with("g_assassindrd0")
        || tpl == "tdroid"
        || tpl.contains("miningdroid")
        || tpl.contains("mining_droid")
        || tpl.contains("excavator");

    let matches_tag = tl.starts_with("c_drdmine")
        || tl.starts_with("g_droid_mine")
        || tl.starts_with("g_assassindrd0")
        || tl.starts_with("mk1droid")
        || tl.starts_with("mk2droid")
        || tl.starts_with("106droid")
        || tl == "drdspyder"
        || tl == "droidopendoor"
        || tl.contains("mining_droid")
        || tl.contains("miningdroid")
        || tl.contains("excavator");

    let matches_name = nl.contains("mining droid")
        || nl.contains("excavator droid")
        || nl.contains("maintenance droid");

    let matches_model = ml.starts_with("c_drdmkone")
        || ml.starts_with("c_drdmktwo")
        || ml.starts_with("c_mk1_drd")
        || ml.starts_with("c_mk2_drd")
        || ml.starts_with("c_drdmine");

    matches_tpl || matches_tag || matches_name || matches_model
}

/// Tactical role assigned dynamically by [`MiningDroidHivemind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HivemindRole {
    /// Closes straight in (with telegraphed charge rush) to flush the player out of cover.
    Rusher,
    /// Holds flanking firing arcs (`6.5..14.0 m`) laying down sustained pinning laser fire.
    Suppressor,
    /// Holds mid-range (`5.0..16.5 m`) lobbing staggered, telegraphed frag/concussion grenades.
    Grenadier,
}

/// Grenade lob directive issued to a [`HivemindRole::Grenadier`] droid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HivemindGrenadeAction {
    None,
    /// Visible/audible grenade arming telegraph before launch.
    Telegraphing {
        remaining_s: f32,
        target_pos: [f32; 3],
        is_concussion: bool,
    },
    /// Launch grenade this tick toward `target_pos`.
    ThrowNow {
        target_pos: [f32; 3],
        is_concussion: bool,
    },
}

/// Configuration for [`MiningDroidHivemind`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HivemindConfig {
    pub relay_radius_m: f32,
    pub global_grenade_cooldown_s: f32,
    pub per_droid_grenade_cooldown_s: f32,
    pub grenade_telegraph_s: f32,
    pub grenade_min_range_m: f32,
    pub grenade_max_range_m: f32,
    pub suppress_ideal_range_m: f32,
    pub role_rebalance_interval_s: f32,
    pub max_concurrent_grenadiers: usize,
}

impl Default for HivemindConfig {
    fn default() -> Self {
        Self {
            relay_radius_m: DEFAULT_HIVEMIND_RELAY_RADIUS_M,
            global_grenade_cooldown_s: DEFAULT_HIVEMIND_GLOBAL_GRENADE_CD_S,
            per_droid_grenade_cooldown_s: DEFAULT_HIVEMIND_DROID_GRENADE_CD_S,
            grenade_telegraph_s: DEFAULT_HIVEMIND_GRENADE_TELEGRAPH_S,
            grenade_min_range_m: 5.0,
            grenade_max_range_m: 16.5,
            suppress_ideal_range_m: 9.5,
            role_rebalance_interval_s: 1.2,
            max_concurrent_grenadiers: 2,
        }
    }
}

/// Per-frame snapshot of one mining droid fed into [`MiningDroidHivemind::tick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HivemindMemberInput {
    pub sim_id: u32,
    pub pos: [f32; 3],
    pub alive: bool,
    pub stunned_or_staggered: bool,
    pub has_los_to_player: bool,
    pub detected_player: bool,
    pub took_damage_this_frame: bool,
    pub can_fire_ranged: bool,
    pub can_throw_grenade: bool,
}

impl HivemindMemberInput {
    #[must_use]
    pub const fn new(sim_id: u32, pos: [f32; 3]) -> Self {
        Self {
            sim_id,
            pos,
            alive: true,
            stunned_or_staggered: false,
            has_los_to_player: true,
            detected_player: false,
            took_damage_this_frame: false,
            can_fire_ranged: true,
            can_throw_grenade: true,
        }
    }
}

/// Concrete tactical order emitted per active alert mining droid on each hivemind tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HivemindOrder {
    pub sim_id: u32,
    pub role: HivemindRole,
    pub alerted: bool,
    pub desired_position: [f32; 3],
    pub suppress_fire_now: bool,
    pub grenade_action: HivemindGrenadeAction,
    pub charge_step: Option<EnemyChargeStep>,
}

/// Aggregate result of [`MiningDroidHivemind::tick`].
#[derive(Clone, Debug, PartialEq)]
pub struct HivemindTickOutput {
    /// Mining droid `sim_id`s newly awakened this tick via networked alert propagation.
    pub alert_propagated_ids: Vec<u32>,
    /// True if roles were dynamically rebalanced this tick (death, stun, new alert, or cadence).
    pub roles_rebalanced: bool,
    /// Per-droid orders keyed by `sim_id` (sorted deterministically by `sim_id`).
    pub orders: Vec<HivemindOrder>,
}

#[derive(Clone, Debug)]
struct PendingGrenade {
    remaining_s: f32,
    target_pos: [f32; 3],
    is_concussion: bool,
}

#[derive(Clone, Debug)]
struct MemberState {
    alerted: bool,
    role: HivemindRole,
    grenade_cd_s: f32,
    pending_grenade: Option<PendingGrenade>,
    charge: EnemyChargeController,
    last_pos: [f32; 3],
    was_active_contributor: bool,
}

impl MemberState {
    fn new(pos: [f32; 3]) -> Self {
        Self {
            alerted: false,
            role: HivemindRole::Suppressor,
            grenade_cd_s: 0.0,
            pending_grenade: None,
            charge: EnemyChargeController::new(EnemyChargeProfile::mining_droid_rusher()),
            last_pos: pos,
            was_active_contributor: false,
        }
    }
}

/// Facility-area networked coordinator for Peragus mining droids.
#[derive(Clone, Debug)]
pub struct MiningDroidHivemind {
    pub config: HivemindConfig,
    members: HashMap<u32, MemberState>,
    global_grenade_cd_s: f32,
    rebalance_timer_s: f32,
    grenade_type_toggle: bool,
    last_known_player_pos: Option<[f32; 3]>,
    /// Stable squad flanking axis (unit 2D vector pointing away from `player_pos` toward the
    /// engagement front) so Suppressors settle at fixed crossfire spots instead of orbiting.
    squad_axis_dir: Option<[f32; 2]>,
    squad_axis_player_anchor: Option<[f32; 3]>,
}

impl Default for MiningDroidHivemind {
    fn default() -> Self {
        Self::new(HivemindConfig::default())
    }
}

impl MiningDroidHivemind {
    #[must_use]
    pub fn new(config: HivemindConfig) -> Self {
        Self {
            config,
            members: HashMap::new(),
            global_grenade_cd_s: 0.0,
            rebalance_timer_s: 0.0,
            grenade_type_toggle: false,
            last_known_player_pos: None,
            squad_axis_dir: None,
            squad_axis_player_anchor: None,
        }
    }

    /// Clears all tracked droids and cooldowns (call on area load / reset).
    pub fn clear(&mut self) {
        self.members.clear();
        self.global_grenade_cd_s = 0.0;
        self.rebalance_timer_s = 0.0;
        self.last_known_player_pos = None;
        self.squad_axis_dir = None;
        self.squad_axis_player_anchor = None;
    }

    /// Explicitly reports that `source_sim_id` detected or took damage from the player,
    /// immediately propagating alert across all known mining droids within `relay_radius_m`
    /// (chained transitively across relay nodes). Returns newly awakened `sim_id`s.
    pub fn propagate_alert_from(&mut self, source_sim_id: u32, player_pos: [f32; 3]) -> Vec<u32> {
        self.last_known_player_pos = Some(player_pos);
        let Some(src_pos) = self.members.get(&source_sim_id).map(|m| m.last_pos) else {
            return Vec::new();
        };
        let relay_sq = self.config.relay_radius_m * self.config.relay_radius_m;
        let mut newly_alerted = Vec::new();
        let mut queue: VecDeque<(u32, [f32; 3])> = VecDeque::new();
        let mut visited: HashSet<u32> = HashSet::new();

        if let Some(m) = self.members.get_mut(&source_sim_id)
            && !m.alerted
        {
            m.alerted = true;
            newly_alerted.push(source_sim_id);
        }
        visited.insert(source_sim_id);
        queue.push_back((source_sim_id, src_pos));

        while let Some((_, origin)) = queue.pop_front() {
            let mut candidates: Vec<(u32, [f32; 3])> = self
                .members
                .iter()
                .filter(|(id, _)| !visited.contains(id))
                .filter(|(_, m)| dist_sq_3d(origin, m.last_pos) <= relay_sq)
                .map(|(&id, m)| (id, m.last_pos))
                .collect();
            candidates.sort_unstable_by_key(|&(id, _)| id);
            for (cid, cpos) in candidates {
                visited.insert(cid);
                if let Some(cm) = self.members.get_mut(&cid)
                    && !cm.alerted
                {
                    cm.alerted = true;
                    newly_alerted.push(cid);
                }
                queue.push_back((cid, cpos));
            }
        }
        newly_alerted.sort_unstable();
        newly_alerted
    }

    /// Returns whether `sim_id` is currently alerted by the hivemind.
    #[must_use]
    pub fn is_alerted(&self, sim_id: u32) -> bool {
        self.members.get(&sim_id).is_some_and(|m| m.alerted)
    }

    /// Returns the currently assigned [`HivemindRole`] for `sim_id`, if tracked and alerted.
    #[must_use]
    pub fn role_of(&self, sim_id: u32) -> Option<HivemindRole> {
        self.members.get(&sim_id).filter(|m| m.alerted).map(|m| m.role)
    }

    /// Returns the remaining global grenade cooldown (seconds).
    #[must_use]
    pub const fn global_grenade_cooldown_s(&self) -> f32 {
        self.global_grenade_cd_s
    }

    /// Steps the facility hivemind: syncs roster, propagates detection/damage alerts across
    /// `relay_radius_m`, dynamically rebalances Rusher/Suppressor/Grenadier roles across active
    /// survivors, and issues concrete movement, suppression, grenade, and charge orders.
    pub fn tick(
        &mut self,
        dt: f32,
        player_pos: [f32; 3],
        inputs: &[HivemindMemberInput],
    ) -> HivemindTickOutput {
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        self.global_grenade_cd_s = (self.global_grenade_cd_s - safe_dt).max(0.0);
        self.rebalance_timer_s = (self.rebalance_timer_s - safe_dt).max(0.0);

        let mut live_ids: HashSet<u32> = HashSet::with_capacity(inputs.len());
        let mut sorted_inputs: Vec<HivemindMemberInput> = inputs.to_vec();
        sorted_inputs.sort_unstable_by_key(|m| m.sim_id);

        let mut needs_rebalance = false;
        let mut alert_triggers: Vec<u32> = Vec::new();

        for inp in &sorted_inputs {
            if !inp.alive {
                if self.members.remove(&inp.sim_id).is_some_and(|m| m.alerted) {
                    needs_rebalance = true;
                }
                continue;
            }
            live_ids.insert(inp.sim_id);
            let entry = self
                .members
                .entry(inp.sim_id)
                .or_insert_with(|| MemberState::new(inp.pos));
            entry.last_pos = inp.pos;
            entry.grenade_cd_s = (entry.grenade_cd_s - safe_dt).max(0.0);
            if inp.stunned_or_staggered {
                entry.pending_grenade = None;
                entry.charge.interrupt_by_cc_or_wall();
            }
            if inp.detected_player || inp.took_damage_this_frame {
                alert_triggers.push(inp.sim_id);
            }
        }

        // Prune removed / dead droids absent from `inputs`.
        let prev_alert_count = self.members.values().filter(|m| m.alerted).count();
        self.members.retain(|id, _| live_ids.contains(id));
        if self.members.values().filter(|m| m.alerted).count() != prev_alert_count {
            needs_rebalance = true;
        }

        // Propagate alerts from any droid that saw or took damage from the player.
        let mut alert_propagated_ids: Vec<u32> = Vec::new();
        for trigger_id in alert_triggers {
            let newly = self.propagate_alert_from(trigger_id, player_pos);
            if !newly.is_empty() {
                needs_rebalance = true;
                alert_propagated_ids.extend(newly);
            }
        }
        alert_propagated_ids.sort_unstable();
        alert_propagated_ids.dedup();

        // Detect contributor availability changes (stun/stagger transitions) for immediate rebalance.
        for inp in &sorted_inputs {
            if !inp.alive {
                continue;
            }
            if let Some(m) = self.members.get_mut(&inp.sim_id) {
                let contributing = m.alerted && !inp.stunned_or_staggered;
                if contributing != m.was_active_contributor {
                    m.was_active_contributor = contributing;
                    needs_rebalance = true;
                }
            }
        }

        let mut roles_rebalanced = false;
        if needs_rebalance || self.rebalance_timer_s <= 0.0 {
            let active_inputs: Vec<&HivemindMemberInput> = sorted_inputs
                .iter()
                .filter(|inp| {
                    inp.alive
                        && !inp.stunned_or_staggered
                        && self.members.get(&inp.sim_id).is_some_and(|m| m.alerted)
                })
                .collect();
            if !active_inputs.is_empty() {
                self.rebalance_roles(player_pos, &active_inputs);
                roles_rebalanced = true;
            }
            self.rebalance_timer_s = self.config.role_rebalance_interval_s;
        }

        // Compute a stable squad reference axis for Suppressors (independent of each individual
        // Suppressor's own live movement so they converge to fixed crossfire angles without
        // orbiting forever). Prefer the Rusher/non-Suppressor engagement axis, falling back to
        // a latched alert-centroid axis refreshed only when the player repositions > 2.0 m.
        let mut non_supp_sum = [0.0f32; 2];
        let mut non_supp_cnt = 0usize;
        let mut alert_sum = [0.0f32; 2];
        let mut alert_cnt = 0usize;
        for inp in &sorted_inputs {
            if !inp.alive {
                continue;
            }
            if let Some(m) = self.members.get(&inp.sim_id)
                && m.alerted
            {
                alert_sum[0] += inp.pos[0];
                alert_sum[1] += inp.pos[1];
                alert_cnt += 1;
                if !inp.stunned_or_staggered && m.role != HivemindRole::Suppressor {
                    non_supp_sum[0] += inp.pos[0];
                    non_supp_sum[1] += inp.pos[1];
                    non_supp_cnt += 1;
                }
            }
        }
        let player_repositioned = self
            .squad_axis_player_anchor
            .is_none_or(|p| dist_2d(p, player_pos) > 2.0);
        let squad_axis = if non_supp_cnt > 0 {
            let cx = non_supp_sum[0] / (non_supp_cnt as f32);
            let cy = non_supp_sum[1] / (non_supp_cnt as f32);
            let dir = normalize_2d(cx - player_pos[0], cy - player_pos[1]);
            self.squad_axis_dir = Some(dir);
            self.squad_axis_player_anchor = Some(player_pos);
            dir
        } else if alert_cnt > 0 && (self.squad_axis_dir.is_none() || player_repositioned) {
            let cx = alert_sum[0] / (alert_cnt as f32);
            let cy = alert_sum[1] / (alert_cnt as f32);
            let dir = normalize_2d(cx - player_pos[0], cy - player_pos[1]);
            self.squad_axis_dir = Some(dir);
            self.squad_axis_player_anchor = Some(player_pos);
            dir
        } else {
            self.squad_axis_dir.unwrap_or([1.0, 0.0])
        };
        let squad_base_angle = squad_axis[1].atan2(squad_axis[0]);

        // Count active Suppressor slots so suppressors fan out symmetrically around `squad_base_angle`.
        let suppressor_ids: Vec<u32> = sorted_inputs
            .iter()
            .filter(|inp| {
                inp.alive
                    && !inp.stunned_or_staggered
                    && self
                        .members
                        .get(&inp.sim_id)
                        .is_some_and(|m| m.alerted && m.role == HivemindRole::Suppressor)
            })
            .map(|inp| inp.sim_id)
            .collect();
        let any_pending_grenade = self
            .members
            .values()
            .any(|m| m.alerted && m.pending_grenade.is_some());

        let mut grenade_launched_or_started_this_tick = any_pending_grenade;
        let mut orders = Vec::with_capacity(sorted_inputs.len());

        for inp in &sorted_inputs {
            if !inp.alive {
                continue;
            }
            let Some(m) = self.members.get_mut(&inp.sim_id) else {
                continue;
            };
            if !m.alerted {
                orders.push(HivemindOrder {
                    sim_id: inp.sim_id,
                    role: m.role,
                    alerted: false,
                    desired_position: inp.pos,
                    suppress_fire_now: false,
                    grenade_action: HivemindGrenadeAction::None,
                    charge_step: None,
                });
                continue;
            }

            let dist = dist_2d(inp.pos, player_pos);
            let desired_position;
            let mut suppress_fire_now = false;
            let mut grenade_action = HivemindGrenadeAction::None;
            let mut charge_step = None;

            match m.role {
                HivemindRole::Rusher => {
                    m.pending_grenade = None;
                    if !inp.stunned_or_staggered && !m.charge.is_active() {
                        let _ = m.charge.try_start_charge(
                            inp.pos,
                            player_pos,
                            inp.has_los_to_player,
                            inp.stunned_or_staggered,
                        );
                    }
                    let step = m
                        .charge
                        .tick(safe_dt, inp.pos, player_pos, inp.stunned_or_staggered);
                    desired_position = if matches!(
                        step.state,
                        EnemyChargeState::Charging { .. } | EnemyChargeState::Impact { .. }
                    ) {
                        [
                            inp.pos[0] + step.move_delta[0],
                            inp.pos[1] + step.move_delta[1],
                            inp.pos[2],
                        ]
                    } else {
                        player_pos
                    };
                    charge_step = Some(step);
                }
                HivemindRole::Suppressor => {
                    m.pending_grenade = None;
                    let slot_idx = suppressor_ids
                        .iter()
                        .position(|&id| id == inp.sim_id)
                        .unwrap_or(0);
                    let slot_count = suppressor_ids.len().max(1);
                    let flank_offset = if slot_count == 1 {
                        if non_supp_cnt > 0 { 0.62 } else { 0.0 }
                    } else {
                        let frac = (slot_idx as f32) / ((slot_count - 1) as f32);
                        (frac - 0.5) * (TAU * 0.42)
                    };
                    let angle = squad_base_angle + flank_offset;
                    desired_position = [
                        player_pos[0] + angle.cos() * self.config.suppress_ideal_range_m,
                        player_pos[1] + angle.sin() * self.config.suppress_ideal_range_m,
                        player_pos[2],
                    ];
                    suppress_fire_now = !inp.stunned_or_staggered
                        && inp.can_fire_ranged
                        && inp.has_los_to_player
                        && dist <= 18.0;
                }
                HivemindRole::Grenadier => {
                    let mid_r = 0.5 * (self.config.grenade_min_range_m + self.config.grenade_max_range_m);
                    let away = normalize_2d(inp.pos[0] - player_pos[0], inp.pos[1] - player_pos[1]);
                    desired_position = [
                        player_pos[0] + away[0] * mid_r,
                        player_pos[1] + away[1] * mid_r,
                        player_pos[2],
                    ];
                    if let Some(mut pg) = m.pending_grenade.take() {
                        pg.remaining_s -= safe_dt;
                        if pg.remaining_s <= 0.0 {
                            grenade_action = HivemindGrenadeAction::ThrowNow {
                                target_pos: pg.target_pos,
                                is_concussion: pg.is_concussion,
                            };
                            m.grenade_cd_s = self.config.per_droid_grenade_cooldown_s;
                            self.global_grenade_cd_s = self.config.global_grenade_cooldown_s;
                        } else {
                            grenade_action = HivemindGrenadeAction::Telegraphing {
                                remaining_s: pg.remaining_s,
                                target_pos: pg.target_pos,
                                is_concussion: pg.is_concussion,
                            };
                            m.pending_grenade = Some(pg);
                        }
                    } else if !inp.stunned_or_staggered
                        && inp.can_throw_grenade
                        && inp.has_los_to_player
                        && !grenade_launched_or_started_this_tick
                        && self.global_grenade_cd_s <= 0.0
                        && m.grenade_cd_s <= 0.0
                        && dist >= self.config.grenade_min_range_m
                        && dist <= self.config.grenade_max_range_m
                    {
                        let is_concussion = self.grenade_type_toggle;
                        self.grenade_type_toggle = !self.grenade_type_toggle;
                        let pg = PendingGrenade {
                            remaining_s: self.config.grenade_telegraph_s,
                            target_pos: player_pos,
                            is_concussion,
                        };
                        grenade_action = HivemindGrenadeAction::Telegraphing {
                            remaining_s: pg.remaining_s,
                            target_pos: pg.target_pos,
                            is_concussion: pg.is_concussion,
                        };
                        m.pending_grenade = Some(pg);
                        grenade_launched_or_started_this_tick = true;
                    } else {
                        // Lay light covering fire while grenade is on cooldown.
                        suppress_fire_now = !inp.stunned_or_staggered
                            && inp.can_fire_ranged
                            && inp.has_los_to_player
                            && dist <= 17.5;
                    }
                }
            }

            orders.push(HivemindOrder {
                sim_id: inp.sim_id,
                role: m.role,
                alerted: true,
                desired_position,
                suppress_fire_now,
                grenade_action,
                charge_step,
            });
        }

        HivemindTickOutput {
            alert_propagated_ids,
            roles_rebalanced,
            orders,
        }
    }

    fn rebalance_roles(&mut self, player_pos: [f32; 3], active: &[&HivemindMemberInput]) {
        let n = active.len();
        if n == 0 {
            return;
        }
        if n == 1 {
            let only = active[0];
            let role = if !only.can_fire_ranged || dist_2d(only.pos, player_pos) <= 6.0 {
                HivemindRole::Rusher
            } else {
                HivemindRole::Suppressor
            };
            if let Some(m) = self.members.get_mut(&only.sim_id) {
                if m.role != role {
                    m.pending_grenade = None;
                    if m.role == HivemindRole::Rusher {
                        m.charge.reset();
                    }
                }
                m.role = role;
            }
            return;
        }

        // Compute target role counts for multi-vector pressure:
        // - 2 droids -> 1 Rusher + 1 Suppressor
        // - 3 droids -> 1 Rusher + 1 Suppressor + 1 Grenadier
        // - >= 4 droids -> capped Grenadiers (1..=2), ~40% Rushers (at least 1), rest Suppressors.
        let desired_grenadiers = if n >= 3 {
            ((n + 2) / 4).clamp(1, self.config.max_concurrent_grenadiers.max(1))
        } else {
            0
        };
        let desired_rushers = ((n * 2 + 2) / 5).max(1).min(n.saturating_sub(1));

        // Sort candidates by distance to player (closest become Rushers; mid/far capable become
        // Grenadiers; remainder become flanking Suppressors).
        let mut by_dist: Vec<(&HivemindMemberInput, f32)> = active
            .iter()
            .map(|&inp| (inp, dist_2d(inp.pos, player_pos)))
            .collect();
        by_dist.sort_by(|a, b| {
            a.1.total_cmp(&b.1).then_with(|| a.0.sim_id.cmp(&b.0.sim_id))
        });

        let mut assigned: HashMap<u32, HivemindRole> = HashMap::with_capacity(n);

        // 1. Force melee-only droids (cannot fire ranged or throw grenades) into Rusher first.
        let mut rusher_count = 0usize;
        for &(inp, _) in &by_dist {
            if !inp.can_fire_ranged && !inp.can_throw_grenade {
                assigned.insert(inp.sim_id, HivemindRole::Rusher);
                rusher_count += 1;
            }
        }
        for &(inp, _) in &by_dist {
            if rusher_count >= desired_rushers {
                break;
            }
            if !assigned.contains_key(&inp.sim_id) {
                assigned.insert(inp.sim_id, HivemindRole::Rusher);
                rusher_count += 1;
            }
        }

        // 2. Assign Grenadiers from the farthest grenade-capable droids (best mid-range throwers).
        let mut grenadier_count = 0usize;
        for &(inp, _) in by_dist.iter().rev() {
            if grenadier_count >= desired_grenadiers {
                break;
            }
            if inp.can_throw_grenade && !assigned.contains_key(&inp.sim_id) {
                assigned.insert(inp.sim_id, HivemindRole::Grenadier);
                grenadier_count += 1;
            }
        }

        // 3. Remaining droids become flanking Suppressors (or Rusher if strictly melee-only).
        for &(inp, _) in &by_dist {
            if !assigned.contains_key(&inp.sim_id) {
                let role = if inp.can_fire_ranged {
                    HivemindRole::Suppressor
                } else {
                    HivemindRole::Rusher
                };
                assigned.insert(inp.sim_id, role);
            }
        }

        for (id, role) in assigned {
            if let Some(m) = self.members.get_mut(&id) {
                if m.role != role {
                    m.pending_grenade = None;
                    if m.role == HivemindRole::Rusher {
                        m.charge.reset();
                    }
                }
                m.role = role;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enemy_parry_respects_facing_cone_unblockables_heavy_poise_break_and_light_spam_ramp() {
        let mut state = EnemyParryState::for_archetype(EnemyParryArchetype::MercenaryMelee);
        let enemy_pos = [0.0, 0.0, 0.0];
        let facing_east = 0.0f32; // +X

        // 1. Frontal Light strike with low roll -> Parried with recoil, spark origin, counter window!
        let frontal = IncomingPlayerStrike::new([1.8, 0.0, 0.0], StrikeKind::Light, 15.0, 0.10);
        let res = state.evaluate_incoming_strike(enemy_pos, facing_east, false, &frontal);
        match res {
            EnemyParryDecision::Parried {
                recoil_stagger_s,
                spark_origin,
                counter_window_s,
                remaining_poise,
            } => {
                assert!(recoil_stagger_s > 0.2);
                assert!(counter_window_s > 0.4);
                assert!((spark_origin[0] - 0.9).abs() < 1e-4);
                assert!(remaining_poise < state.profile.max_poise);
            }
            other => panic!("expected Parried, got {other:?}"),
        }
        assert!(state.consume_counter_window());
        assert!(!state.consume_counter_window());

        // 2. Immediate follow-up during parry cooldown misses parry & increments light_spam_streak.
        let cd_miss = state.evaluate_incoming_strike(enemy_pos, facing_east, false, &frontal);
        assert_eq!(cd_miss, EnemyParryDecision::Missed);
        assert_eq!(state.light_spam_streak, 1);

        // 3. Flanking strike from behind (-X) bypasses parry cleanly even off cooldown!
        state.tick(2.0);
        let rear = IncomingPlayerStrike::new([-1.8, 0.0, 0.0], StrikeKind::Light, 15.0, 0.01);
        assert_eq!(
            state.evaluate_incoming_strike(enemy_pos, facing_east, false, &rear),
            EnemyParryDecision::BypassedFlank
        );

        // 4. Unblockable and Force Power strikes bypass parry cleanly!
        let unblk = IncomingPlayerStrike::new([1.8, 0.0, 0.0], StrikeKind::Unblockable, 25.0, 0.0);
        assert_eq!(
            state.evaluate_incoming_strike(enemy_pos, facing_east, false, &unblk),
            EnemyParryDecision::BypassedUnblockable
        );
        let force = IncomingPlayerStrike::new([1.8, 0.0, 0.0], StrikeKind::ForcePower, 20.0, 0.0);
        assert_eq!(
            state.evaluate_incoming_strike(enemy_pos, facing_east, false, &force),
            EnemyParryDecision::BypassedUnblockable
        );

        // 5. Heavy strike against MercenaryMelee shatters poise (`GuardBroken`)!
        let heavy = IncomingPlayerStrike::new([1.8, 0.0, 0.0], StrikeKind::Heavy, 30.0, 0.01);
        let gb = state.evaluate_incoming_strike(enemy_pos, facing_east, false, &heavy);
        assert!(gb.is_guard_broken(), "Heavy strike must guard-break non-heavy-parry archetype");

        // While guard-broken, enemy cannot parry even a roll-0 Light strike.
        assert_eq!(
            state.evaluate_incoming_strike(enemy_pos, facing_east, false, &frontal),
            EnemyParryDecision::Missed
        );

        // 6. Light-spam adaptation ramp increases parry probability on consecutive missed rolls.
        let mut sith = EnemyParryState::for_archetype(EnemyParryArchetype::MakashiDuelist);
        let base = sith.effective_light_parry_chance();
        let high_roll = IncomingPlayerStrike::new([1.8, 0.0, 0.0], StrikeKind::Light, 12.0, 0.95);
        assert_eq!(sith.evaluate_incoming_strike(enemy_pos, facing_east, false, &high_roll), EnemyParryDecision::Missed);
        assert_eq!(sith.evaluate_incoming_strike(enemy_pos, facing_east, false, &high_roll), EnemyParryDecision::Missed);
        assert!(
            sith.effective_light_parry_chance() > base + 0.20,
            "consecutive light hits must ramp parry probability"
        );

        // 7. Beasts never parry.
        let mut beast = EnemyParryState::for_archetype(EnemyParryArchetype::Beast);
        assert_eq!(beast.evaluate_incoming_strike(enemy_pos, facing_east, false, &frontal), EnemyParryDecision::Missed);
    }

    #[test]
    fn enemy_charge_lifecycle_telegraph_charge_impact_recovery_and_parry_interrupt() {
        let mut ctrl = EnemyChargeController::new(EnemyChargeProfile::aggressive_melee());
        let mut enemy_pos = [0.0, 0.0, 0.0];
        let target_pos = [8.0, 0.0, 0.0];

        // Too close (< 4.5 m) or no LOS refuses charge.
        assert!(!ctrl.try_start_charge(enemy_pos, [2.0, 0.0, 0.0], true, false));
        assert!(!ctrl.try_start_charge(enemy_pos, target_pos, false, false));

        // Valid range starts Telegraphing with evade window open.
        assert!(ctrl.try_start_charge(enemy_pos, target_pos, true, false));
        let t1 = ctrl.tick(0.20, enemy_pos, target_pos, false);
        assert!(matches!(t1.state, EnemyChargeState::Telegraphing { .. }));
        assert!(t1.telegraph_vfx_active);
        assert!(t1.evade_window_open);
        assert!(!t1.impact_triggered);

        // Late telegraph opens parry window cleanly.
        let t2 = ctrl.tick(0.20, enemy_pos, target_pos, false);
        assert!(t2.parry_window_open);

        // Completing telegraph enters Charging; stepping along lane reaches Impact!
        let _ = ctrl.tick(0.20, enemy_pos, target_pos, false);
        assert!(matches!(ctrl.state, EnemyChargeState::Charging { .. }));

        let mut hit = false;
        for _ in 0..30 {
            let step = ctrl.tick(0.05, enemy_pos, target_pos, false);
            enemy_pos[0] += step.move_delta[0];
            enemy_pos[1] += step.move_delta[1];
            if step.impact_triggered {
                assert_eq!(step.stagger_source, Some(StaggerSource::EnemyHeavyHit));
                hit = true;
                break;
            }
        }
        assert!(hit, "charge along clear lane must reach Impact");
        assert!(matches!(ctrl.state, EnemyChargeState::Impact { .. }));

        // Recovery finishes back to Idle, while cooldown prevents immediate re-charge.
        let _ = ctrl.tick(1.0, enemy_pos, [18.0, 0.0, 0.0], false);
        assert_eq!(ctrl.state, EnemyChargeState::Idle);
        assert!(!ctrl.try_start_charge(enemy_pos, [18.0, 0.0, 0.0], true, false));

        // Cooldown expires -> start new charge and verify player parry interrupts into Recovery!
        let _ = ctrl.tick(6.0, enemy_pos, [18.0, 0.0, 0.0], false);
        assert!(ctrl.try_start_charge(enemy_pos, [18.0, 0.0, 0.0], true, false));
        ctrl.interrupt_by_parry(1.4);
        match ctrl.state {
            EnemyChargeState::Recovery { remaining_s } => assert!((remaining_s - 1.4).abs() < 1e-4),
            other => panic!("expected Recovery after parry interrupt, got {other:?}"),
        }
    }

    #[test]
    fn mining_droid_classifier_matches_retail_peragus_droids_and_excludes_turrets_mines_hk_boss() {
        // Retail Peragus 101per-106per mining/excavator/maintenance droids.
        assert!(is_mining_droid_template("g_assassindrd01", "g_assassindrd002"));
        assert!(is_mining_droid_template("g_assassindrd01", "g_assassindrd005"));
        assert!(is_mining_droid_template("g_assassindrd01", "g_assassindrd009"));
        assert!(is_mining_droid_template("Mk2Droid1", "g_droid_mine_003"));
        assert!(is_mining_droid_template("DrdSpyder", "c_drdspyder001"));
        assert!(is_mining_droid_template("TDROID", "tdroid"));
        assert!(is_mining_droid_template("c_drdmine01", "c_drdmine01"));
        assert!(is_mining_droid_template("106DROID1", "g_assassindrd006"));

        // Must exclude Fire Suppression Turrets, Floating Mines, HK-50, T3-M4, and Furnace Boss!
        assert!(!is_mining_droid_template("G_TURRETBL002", "g_turretbl010"));
        assert!(!is_mining_droid_template("c_turret01", "c_turret01"));
        assert!(!is_mining_droid_template("g_floatingmine", "g_floatingmin001"));
        assert!(!is_mining_droid_template("p_hk50", "p_hk050"));
        assert!(!is_mining_droid_template("p_t3m4", "p_t3m005"));
        assert!(!is_mining_droid_template("3CFD", "c_drdastro001"));
        assert!(!is_mining_droid_template("pr_106_boss", "c_mk2_drd"));
        assert!(!is_mining_droid_creature(
            "g_assassindrd01",
            "g_assassindrd007",
            "Fire Suppression Droid Mark I{Freeze Ray}",
            "c_drdmkone"
        ));
    }

    #[test]
    fn hivemind_propagates_alert_within_relay_radius_allocates_3_roles_and_rebalances_on_death() {
        let mut hive = MiningDroidHivemind::default();
        let player_pos = [0.0, 0.0, 0.0];

        // 4 mining droids: 3 within 26 m relay chain, 1 isolated far away at 60 m.
        let mut d1 = HivemindMemberInput::new(101, [6.0, 0.0, 0.0]);
        d1.detected_player = true;
        let d2 = HivemindMemberInput::new(102, [10.0, 3.0, 0.0]);
        let d3 = HivemindMemberInput::new(103, [14.0, -2.0, 0.0]);
        let d4_far = HivemindMemberInput::new(104, [60.0, 0.0, 0.0]);

        let out = hive.tick(0.05, player_pos, &[d1, d2, d3, d4_far]);

        // Alert propagates from d1 -> d2 & d3 immediately, leaving distant d4 dormant!
        assert_eq!(out.alert_propagated_ids, vec![101, 102, 103]);
        assert!(hive.is_alerted(101));
        assert!(hive.is_alerted(102));
        assert!(hive.is_alerted(103));
        assert!(!hive.is_alerted(104));

        // All 3 tactical roles (Rusher, Suppressor, Grenadier) must be active across 3 alert droids!
        let r1 = hive.role_of(101).unwrap();
        let r2 = hive.role_of(102).unwrap();
        let r3 = hive.role_of(103).unwrap();
        let role_set: HashSet<HivemindRole> = [r1, r2, r3].into_iter().collect();
        assert_eq!(
            role_set.len(),
            3,
            "3 alert droids must fill all 3 roles (Rusher/Suppressor/Grenadier), got {r1:?}/{r2:?}/{r3:?}"
        );
        assert_eq!(r1, HivemindRole::Rusher, "closest droid must be Rusher");
        assert_eq!(r3, HivemindRole::Grenadier, "farthest mid-range droid must be Grenadier");
        assert_eq!(r2, HivemindRole::Suppressor, "middle droid must be Suppressor");

        // Staggered grenade gate: Grenadier telegraphs now, and a second Grenadier cannot throw on the same tick!
        let o3 = out.orders.iter().find(|o| o.sim_id == 103).unwrap();
        assert!(matches!(o3.grenade_action, HivemindGrenadeAction::Telegraphing { .. }));

        // Advance past telegraph -> ThrowNow fires and arms global grenade cooldown!
        d1.detected_player = false;
        let out_throw = hive.tick(0.80, player_pos, &[d1, d2, d3, d4_far]);
        let o3_throw = out_throw.orders.iter().find(|o| o.sim_id == 103).unwrap();
        assert!(matches!(o3_throw.grenade_action, HivemindGrenadeAction::ThrowNow { .. }));
        assert!(hive.global_grenade_cooldown_s() >= 4.0);

        // Kill the Rusher (101) -> Hivemind IMMEDIATELY rebalances so a survivor becomes Rusher!
        let mut d1_dead = d1;
        d1_dead.alive = false;
        let out_rebal = hive.tick(0.05, player_pos, &[d1_dead, d2, d3, d4_far]);
        assert!(out_rebal.roles_rebalanced);
        let survivor_roles: Vec<HivemindRole> = [102, 103]
            .into_iter()
            .filter_map(|id| hive.role_of(id))
            .collect();
        assert!(
            survivor_roles.contains(&HivemindRole::Rusher),
            "after Rusher dies, survivor must be promoted to Rusher: {survivor_roles:?}"
        );
        assert!(
            survivor_roles.contains(&HivemindRole::Suppressor),
            "second survivor must hold Suppressor role: {survivor_roles:?}"
        );
    }

    #[test]
    fn hivemind_damage_on_one_droid_chains_alert_and_caps_simultaneous_grenades() {
        let mut hive = MiningDroidHivemind::default();
        let player_pos = [0.0, 0.0, 0.0];

        // 5 mining droids in range: droid 205 takes damage (even without LOS/detection yet).
        let mut members: Vec<HivemindMemberInput> = (0..5)
            .map(|i| HivemindMemberInput::new(201 + i, [7.0 + (i as f32) * 1.5, (i as f32) - 2.0, 0.0]))
            .collect();
        members[4].took_damage_this_frame = true;

        let out = hive.tick(0.05, player_pos, &members);
        assert_eq!(out.alert_propagated_ids.len(), 5, "all 5 linked droids must wake on damage");

        let grenadier_telegraphs = out
            .orders
            .iter()
            .filter(|o| !matches!(o.grenade_action, HivemindGrenadeAction::None))
            .count();
        assert_eq!(
            grenadier_telegraphs, 1,
            "global grenade lock must cap simultaneous telegraphs/throws to 1 per window"
        );
    }

    #[test]
    fn hivemind_rebalances_when_rusher_stunned_cancels_stunned_grenade_and_chains_multi_hop_relay() {
        let mut hive = MiningDroidHivemind::default();
        let player_pos = [0.0, 0.0, 0.0];

        // Multi-hop facility chain: d1(6m) -> d2(30m, 24m hop) -> d3(54m, 24m hop), while d4(85m) stays dormant!
        let mut d1 = HivemindMemberInput::new(301, [6.0, 0.0, 0.0]);
        d1.detected_player = true;
        let d2 = HivemindMemberInput::new(302, [30.0, 0.0, 0.0]);
        let d3 = HivemindMemberInput::new(303, [54.0, 0.0, 0.0]);
        let d4 = HivemindMemberInput::new(304, [85.0, 0.0, 0.0]);
        let hop = hive.tick(0.05, player_pos, &[d1, d2, d3, d4]);
        assert_eq!(hop.alert_propagated_ids, vec![301, 302, 303]);
        assert!(!hive.is_alerted(304));

        // Now bring 3 droids into active combat range, stun the Grenadier mid-telegraph AND stun the Rusher!
        hive.clear();
        let mut a1 = HivemindMemberInput::new(401, [5.5, 0.0, 0.0]);
        a1.detected_player = true;
        let a2 = HivemindMemberInput::new(402, [9.0, 2.0, 0.0]);
        let mut a3 = HivemindMemberInput::new(403, [12.0, -2.0, 0.0]);
        let t0 = hive.tick(0.05, player_pos, &[a1, a2, a3]);
        assert_eq!(hive.role_of(401), Some(HivemindRole::Rusher));
        assert_eq!(hive.role_of(403), Some(HivemindRole::Grenadier));
        let g_ord = t0.orders.iter().find(|o| o.sim_id == 403).unwrap();
        assert!(matches!(g_ord.grenade_action, HivemindGrenadeAction::Telegraphing { .. }));

        // Step 1: Stun Grenadier (403) mid-telegraph -> cancels grenade cleanly while a1 stays Rusher!
        a1.detected_player = false;
        a3.stunned_or_staggered = true;
        let t1 = hive.tick(0.05, player_pos, &[a1, a2, a3]);
        assert!(t1.roles_rebalanced);
        let g_after = t1.orders.iter().find(|o| o.sim_id == 403).unwrap();
        assert_eq!(g_after.grenade_action, HivemindGrenadeAction::None);
        assert_eq!(hive.role_of(401), Some(HivemindRole::Rusher));

        // Step 2: Recover a3 and stun Rusher (401) -> healthy a2 immediately takes over Rusher role!
        a3.stunned_or_staggered = false;
        a1.stunned_or_staggered = true;
        let t2 = hive.tick(0.05, player_pos, &[a1, a2, a3]);
        assert!(t2.roles_rebalanced);
        assert_eq!(hive.role_of(402), Some(HivemindRole::Rusher));
        assert_eq!(hive.role_of(403), Some(HivemindRole::Suppressor));

        // Verify swept charge anti-tunneling on a large frame hitch dt!
        let mut charge = EnemyChargeController::new(EnemyChargeProfile::aggressive_melee());
        assert!(charge.try_start_charge([0.0, 0.0, 0.0], [5.0, 0.0, 0.0], true, false));
        let _ = charge.tick(0.60, [0.0, 0.0, 0.0], [5.0, 0.0, 0.0], false);
        let hitch = charge.tick(0.80, [0.0, 0.0, 0.0], [5.0, 0.0, 0.0], false);
        assert!(hitch.impact_triggered, "swept segment check must prevent tunneling on large dt");
        let end_x = hitch.move_delta[0];
        assert!(
            (5.0 - end_x - CHARGE_IMPACT_STANDOFF_M).abs() < 1e-3,
            "charge impact must stop at melee stand-off (~0.9 m), not capsule center: end_x={end_x}"
        );
    }

    #[test]
    fn retail_classifier_collisions_excluded_and_105per_freeze_droid_mutually_exclusive() {
        // 1. 232tel Telos Military Droid (`tdroid001`, tag="TDROID") must NOT match mining droids!
        assert!(!is_mining_droid_template("TDROID", "tdroid001"));
        assert!(!is_mining_droid_creature(
            "TDROID",
            "tdroid001",
            "Telos Military Droid{OFF}",
            "c_drdwar"
        ));
        assert!(!is_mining_droid_in_area(
            "232tel",
            "TDROID",
            "tdroid001",
            "Telos Military Droid{OFF}",
            ""
        ));
        // Peragus 102per `tdroid` ("Damaged Mining Droid") DOES still match!
        assert!(is_mining_droid_in_area("102per", "TDROID", "tdroid", "Damaged Mining Droid", ""));

        // 2. 105per `HoloDroid` & 106per `Holo1..3` holograms must NEVER join the hivemind!
        assert!(!is_mining_droid_template("HoloDroid", "g_droid_mine_003"));
        assert!(!is_mining_droid_creature(
            "HoloDroid",
            "g_droid_mine_003",
            "Tank Droid{hologram}",
            ""
        ));
        assert!(!is_mining_droid_creature(
            "Holo1",
            "holo1",
            "Mining Droid Mark I{Holo 1}",
            ""
        ));

        // 3. 105per `g_assassindrd007` ("Fire Suppression Droid Mark I{Freeze Ray}") -> STRICT
        //    mutual exclusion: fire turret = true, mining droid = false!
        assert!(crate::peragus_hazards::is_fire_suppression_turret(
            "105per",
            "g_assassindrd01",
            "g_assassindrd007"
        ));
        assert!(!is_mining_droid_in_area(
            "105per",
            "g_assassindrd01",
            "g_assassindrd007",
            "",
            ""
        ));
        // Meanwhile 102per `g_assassindrd007` ("Mining Droid Mark I") IS a mining droid and NOT a turret!
        assert!(!crate::peragus_hazards::is_fire_suppression_turret(
            "102per",
            "g_assassindrd01",
            "g_assassindrd007"
        ));
        assert!(is_mining_droid_in_area(
            "102per",
            "g_assassindrd01",
            "g_assassindrd007",
            "Mining Droid Mark I",
            ""
        ));
    }

    #[test]
    fn suppressor_fan_converges_without_orbiting_and_splits_symmetrically() {
        let mut hive = MiningDroidHivemind::default();
        let player_pos = [0.0, 0.0, 0.0];

        // 5 droids -> 2 Rushers + 1 Grenadier + 2 Suppressors (symmetric bilateral crossfire!).
        let mut d1 = HivemindMemberInput::new(501, [5.0, 0.0, 0.0]);
        d1.detected_player = true;
        let d2 = HivemindMemberInput::new(502, [5.5, 0.0, 0.0]);
        let mut d3 = HivemindMemberInput::new(503, [8.0, -3.0, 0.0]);
        let mut d4 = HivemindMemberInput::new(504, [8.5, 3.0, 0.0]);
        let d5 = HivemindMemberInput::new(505, [13.0, 0.0, 0.0]);

        let out0 = hive.tick(0.05, player_pos, &[d1, d2, d3, d4, d5]);
        let s3 = out0.orders.iter().find(|o| o.sim_id == 503).unwrap();
        let s4 = out0.orders.iter().find(|o| o.sim_id == 504).unwrap();
        assert_eq!(s3.role, HivemindRole::Suppressor);
        assert_eq!(s4.role, HivemindRole::Suppressor);
        // Bilateral symmetry: opposite Y signs of equal magnitude around the +X squad axis!
        assert!(
            (s3.desired_position[1] + s4.desired_position[1]).abs() < 1e-3,
            "2 Suppressors must fan symmetrically: s3={:?}, s4={:?}",
            s3.desired_position,
            s4.desired_position
        );
        assert!(
            (s3.desired_position[0] - s4.desired_position[0]).abs() < 1e-3,
            "2 Suppressors must share symmetric X projection"
        );

        // Multi-tick convergence: stepping both Suppressors toward their desired_position MUST
        // settle cleanly at fixed flanking spots (zero circular orbit drift!).
        let target3 = s3.desired_position;
        let target4 = s4.desired_position;
        d1.detected_player = false;
        for _ in 0..40 {
            let out = hive.tick(0.10, player_pos, &[d1, d2, d3, d4, d5]);
            let o3 = out.orders.iter().find(|o| o.sim_id == 503).unwrap();
            let o4 = out.orders.iter().find(|o| o.sim_id == 504).unwrap();
            for (d, goal) in [(&mut d3, o3.desired_position), (&mut d4, o4.desired_position)] {
                let dir = normalize_2d(goal[0] - d.pos[0], goal[1] - d.pos[1]);
                let step = dist_2d(d.pos, goal).min(0.45);
                d.pos[0] += dir[0] * step;
                d.pos[1] += dir[1] * step;
            }
        }
        assert!(
            dist_2d(d3.pos, target3) < 0.05 && dist_2d(d4.pos, target4) < 0.05,
            "Suppressors must converge to fixed flanking spots without orbiting: d3={:?} vs {:?}, d4={:?} vs {:?}",
            d3.pos,
            target3,
            d4.pos,
            target4
        );

        // Also prove lone Suppressor (slot_count == 1 alongside Rusher) converges cleanly without orbiting!
        let mut hive_lone = MiningDroidHivemind::default();
        let mut r = HivemindMemberInput::new(601, [5.0, 0.0, 0.0]);
        r.detected_player = true;
        let mut s = HivemindMemberInput::new(602, [9.5, 0.0, 0.0]);
        let lone0 = hive_lone.tick(0.05, player_pos, &[r, s]);
        let lone_goal = lone0.orders.iter().find(|o| o.sim_id == 602).unwrap().desired_position;
        r.detected_player = false;
        for _ in 0..40 {
            let out = hive_lone.tick(0.10, player_pos, &[r, s]);
            let goal = out.orders.iter().find(|o| o.sim_id == 602).unwrap().desired_position;
            let dir = normalize_2d(goal[0] - s.pos[0], goal[1] - s.pos[1]);
            let step = dist_2d(s.pos, goal).min(0.45);
            s.pos[0] += dir[0] * step;
            s.pos[1] += dir[1] * step;
        }
        assert!(
            dist_2d(s.pos, lone_goal) < 0.05,
            "lone Suppressor must settle at fixed flank angle without orbiting: s={:?} vs {:?}",
            s.pos,
            lone_goal
        );
    }

    #[test]
    fn charge_respects_multideck_z_delta_preserves_cc_recovery_and_resets_on_role_change() {
        // 1. Multi-deck catwalk Z-gate: 4 m vertical separation blocks BOTH start AND impact!
        let mut ctrl = EnemyChargeController::new(EnemyChargeProfile::aggressive_melee());
        assert!(
            !ctrl.can_start_charge([0.0, 0.0, 4.0], [7.0, 0.0, 0.0], true, false),
            "multi-deck Z delta > 2.2 m must block charge initiation"
        );
        // Start on level floor, then target drops 4 m to lower deck mid-charge -> no ghost impact!
        assert!(ctrl.try_start_charge([0.0, 0.0, 0.0], [6.0, 0.0, 0.0], true, false));
        let _ = ctrl.tick(0.60, [0.0, 0.0, 0.0], [6.0, 0.0, 0.0], false);
        let miss_deck = ctrl.tick(0.70, [0.0, 0.0, 0.0], [6.0, 0.0, -4.0], false);
        assert!(
            !miss_deck.impact_triggered,
            "charging over a target 4 m below on a lower deck must NOT trigger phantom impact"
        );

        // 2. CC stun during Rusher charge transitions into Recovery and preserves it (not erased to Idle)!
        let mut hive = MiningDroidHivemind::default();
        let player_pos = [0.0, 0.0, 0.0];
        let mut r1 = HivemindMemberInput::new(701, [6.0, 0.0, 0.0]);
        r1.detected_player = true;
        let _ = hive.tick(0.05, player_pos, &[r1]);
        r1.detected_player = false;
        // Start charging, then apply stun/stagger across two ticks: must enter Recovery and tick
        // down cleanly rather than erasing straight to Idle or resetting Recovery every tick!
        let _ = hive.tick(0.65, player_pos, &[r1]);
        r1.stunned_or_staggered = true;
        let cc_tick_1 = hive.tick(0.05, player_pos, &[r1]);
        let ord_1 = cc_tick_1.orders.iter().find(|o| o.sim_id == 701).unwrap();
        let rem_1 = match ord_1.charge_step.unwrap().state {
            EnemyChargeState::Recovery { remaining_s } => remaining_s,
            other => panic!("stunned Rusher must enter Recovery, got {:?}", other),
        };
        assert!(rem_1 > 0.3, "expected Recovery > 0.3 s, got {rem_1}");
        let cc_tick_2 = hive.tick(0.10, player_pos, &[r1]);
        let ord_2 = cc_tick_2.orders.iter().find(|o| o.sim_id == 701).unwrap();
        let rem_2 = match ord_2.charge_step.unwrap().state {
            EnemyChargeState::Recovery { remaining_s } => remaining_s,
            other => panic!("second stunned tick must stay in Recovery, got {:?}", other),
        };
        assert!(
            rem_2 < rem_1 - 0.05,
            "subsequent stunned ticks must decrement Recovery rather than resetting it: {rem_1} -> {rem_2}"
        );

        // 3. Rebalancing out of Rusher cleanly resets stale charge state!
        let mut hive2 = MiningDroidHivemind::default();
        let mut far = HivemindMemberInput::new(801, [5.5, 0.0, 0.0]);
        far.detected_player = true;
        let _ = hive2.tick(0.05, player_pos, &[far]);
        assert_eq!(hive2.role_of(801), Some(HivemindRole::Rusher));
        let _ = hive2.tick(0.65, player_pos, &[far]); // 801 now Charging as Rusher
        assert!(hive2.members.get(&801).unwrap().charge.is_active());
        // Closer droid 802 arrives -> 802 becomes Rusher, 801 rotates to Suppressor & charge resets!
        far.detected_player = false;
        far.pos = [10.0, 0.0, 0.0];
        let mut closer = HivemindMemberInput::new(802, [4.5, 0.0, 0.0]);
        closer.detected_player = true;
        let _ = hive2.tick(0.05, player_pos, &[far, closer]);
        assert_eq!(hive2.role_of(801), Some(HivemindRole::Suppressor));
        assert_eq!(hive2.members.get(&801).unwrap().charge.state, EnemyChargeState::Idle);
    }
}
