//! Modular Redeemed Consular / `Jedi Support` (`AISTATE = 13 / 0x0d`) Companion AI Solver.
//!
//! Designed with strict **Clean Generic Core vs. KOTOR II Adapter** separation (Entries #107/#114,
//! Entry #132 #2):
//! - **Section 1 (Generic Tactical Core):** Engine-agnostic support-caster state machine
//!   ([`JediSupportAiController`], [`ConsularTacticalDecision`], [`SupportSpellSpec`],
//!   [`JediSupportConfig`]) with zero hardcoded KOTOR II IDs. Tracks GCD, per-spell cooldowns,
//!   and buff-slot remaining timers so support casters proactively buff at engage, refresh buffs
//!   before expiry without double-casting, heal injured allies reactively, cast mid-range CC &
//!   offensive spells from safe `7.0..=14.0 m` stand-off, and fall back to weapons ONLY when out
//!   of FP or facing a Force-immune foe.
//! - **Section 2 (KOTOR II Retail Adapter):** Maps verified retail KOTOR II `spells.2da` IDs
//!   (via [`crate::force_wheel::FORCE_SPELLS`]) into deduplicated highest-tier
//!   [`SupportSpellSpec`] loadouts, computes KOTOR II alignment-adjusted FP costs, and enforces
//!   live `AISTATE = 13` (`0x0d`, `NPC_AISTYLE_PARTY_SUPPORT`) parity with `aiscripts.2da` and
//!   `hud_callbacks::ai_state_fix` (never treating deprecated `4` as live Jedi Support, preserving
//!   non-Force `13` Grenadiers, and leaving styles `9` / `11` / `12` untouched).
//!
//! ## Clean 15-Line Wiring Into `redeemed_playtest.rs` Companion Loop
//! ```ignore
//! // Per companion in `CompanionRuntime`:
//! //   jedi_support: tsl_render::jedi_support_ai::JediSupportAiController,
//! //   known_support_spells: Vec<tsl_render::jedi_support_ai::SupportSpellSpec>,
//! //
//! // On party sheet sync:
//! //   comp.known_support_spells =
//! //       kotor2_known_spells_from_ids(&snap.known_powers, snap.alignment, comp.jedi_support.config().fp_cost_mult);
//! //
//! // Inside `tick_companions` when `is_jedi_support_style(comp.ai_style)`:
//! //   match comp.jedi_support.tick(dt, &caster_snap, &comp.known_support_spells, &ally_snaps, &enemy_snaps) {
//! //       ConsularTacticalDecision::CastPartyBuff { spell_id, target_sim_id, fp_cost }
//! //       | ConsularTacticalDecision::CastPartyHeal { spell_id, target_sim_id, fp_cost }
//! //       | ConsularTacticalDecision::CastOffensiveOrCc { spell_id, target_sim_id, fp_cost } => {
//! //           self.execute_companion_force_cast(ci, spell_id, target_sim_id, fp_cost, scene, play);
//! //       }
//! //       ConsularTacticalDecision::HoldMidRangeStandOff { desired_pos, face_yaw_rad } => {
//! //           self.step_companion_toward(ci, desired_pos, face_yaw_rad, dt, scene);
//! //       }
//! //       ConsularTacticalDecision::GrenadierSupport { target_sim_id, throw_grenade, desired_pos } => { ... }
//! //       ConsularTacticalDecision::FallbackWeaponAttack { target_sim_id } => { ... }
//! //       ConsularTacticalDecision::DeferToStyleOrIdle => { /* existing CompanionCombatBrain */ }
//! //   }
//! ```

use std::collections::HashMap;

use crate::force_wheel::{
    ForcePowerChain, ForceSpellAlignment, ForceSpellMeta, lookup_force_spell,
};

// ============================================================================
// 0. Verified Retail KOTOR II AI Style Constants (Entry #137 Parity)
// ============================================================================

/// Live party `Aggressive` AI style (`aiscripts.2da`).
pub const NPC_AISTYLE_PARTY_AGGRESSIVE: u16 = 9;
/// Live party `Ranged` AI style (`0x0b`).
pub const NPC_AISTYLE_PARTY_RANGED: u16 = 11;
/// Live party `Stationary` AI style (`0x0c`).
pub const NPC_AISTYLE_PARTY_STATIONARY: u16 = 12;
/// Live party `Jedi Support` / `Grenadier` AI style (`0x0d`, `aiscripts.2da` row 4).
pub const NPC_AISTYLE_PARTY_SUPPORT: u16 = 13;
/// Alias matching `tsl_sim::party_world::NPC_AISTYLE_JEDI_SUPPORT` (`13 / 0x0d`).
pub const NPC_AISTYLE_JEDI_SUPPORT: u16 = NPC_AISTYLE_PARTY_SUPPORT;
/// Deprecated legacy `GRENADE_THROWER` value (reset to `9` by `hud_callbacks::ai_state_fix`).
pub const NPC_AISTYLE_LEGACY_GRENADIER: u16 = 4;

/// Returns `true` strictly for live KOTOR II `Jedi Support` (`13` / `0x0d`).
#[inline]
#[must_use]
pub const fn is_jedi_support_style(ai_style: u16) -> bool {
    ai_style == NPC_AISTYLE_PARTY_SUPPORT
}

// ============================================================================
// 1. Clean Generic Support-Caster Core (Zero KOTOR-Specific Literals)
// ============================================================================

/// Maximum vertical elevation delta (meters) allowed for targeting and casting spells so
/// companions on upper catwalks cannot cast through solid multi-deck floors.
pub const MAX_CAST_VERTICAL_DELTA_M: f32 = 4.5;

/// Maximum vertical elevation delta (meters) for close melee threat kiting.
pub const MAX_MELEE_THREAT_Z_DELTA_M: f32 = 2.2;

/// Default minimum safe Consular caster distance from melee threats (meters).
pub const DEFAULT_MIN_STANDOFF_M: f32 = 7.0;
/// Default ideal Consular mid-range stand-off distance (meters).
pub const DEFAULT_IDEAL_STANDOFF_M: f32 = 10.5;
/// Default maximum Consular Force cast engagement distance (meters).
pub const DEFAULT_MAX_STANDOFF_M: f32 = 14.0;
/// Default maximum leash distance from the party leader while kiting (meters).
pub const DEFAULT_LEADER_TETHER_M: f32 = 18.0;
/// Default global cast cadence between consecutive companion Force casts (seconds).
pub const DEFAULT_CAST_GCD_S: f32 = 2.2;
/// Default standard party heal HP ratio threshold (`<= 65%`).
pub const DEFAULT_HEAL_HP_RATIO: f32 = 0.65;
/// Default emergency party heal HP ratio threshold (`<= 40%`; preempts uncast buffs).
pub const DEFAULT_URGENT_HEAL_HP_RATIO: f32 = 0.40;
/// Default proactive pre-expiry buff refresh window (seconds).
pub const DEFAULT_BUFF_REFRESH_LEAD_S: f32 = 4.0;
/// Default grenade cooldown for non-Force companions assigned to style `13` (seconds).
pub const DEFAULT_GRENADIER_COOLDOWN_S: f32 = 6.5;

/// Abstract tactical role of a castable support/caster spell inside the generic core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SupportSpellKind {
    /// Proactive party or self defensive/offensive buff.
    PartyBuff,
    /// Reactive party heal (`Cure / Heal / Master Heal`).
    PartyHeal,
    /// Revives a downed/unconscious ally (`Revitalize`).
    ReviveAlly,
    /// Vitality-draining self-sustain offensive power (`Drain Life / Death Field`).
    SelfDrainHeal,
    /// Force / resource replenishment siphon (`Drain Force`).
    ResourceSiphon,
    /// Strips active Force/magic protections from a buffed target (`Force Breach`).
    DispelBuffs,
    /// Dedicated anti-mechanical / anti-droid stun or nuke (`Destroy/Disable/Stun Droid`).
    AntiMechanical,
    /// Crowd-control lock or knockback (`Stasis`, `Insanity`, `Force Wave/Push`).
    CrowdControl,
    /// Stat-draining or slowing debuff (`Plague`, `Affliction`, `Slow`, `Force Scream`).
    Debuff,
    /// Multi-target offensive burst (`Force Storm`, `Force Wave`, `Force Lightning`).
    OffensiveAoE,
    /// Single-target offensive damage (`Force Kill`, `Choke`, `Shock`, `Force Crush`, `Throw Saber`).
    OffensiveSingle,
}

/// Abstract non-overlapping buff slot identifiers for the generic core.
/// Casting a spell populates every slot listed in [`SupportSpellSpec::buff_slots`] so active
/// buffs are never double-cast and expire/refresh cleanly as a family.
pub mod buff_slot {
    pub const VALOR: u8 = 1;
    pub const BATTLE_MEDITATION: u8 = 2;
    pub const FORCE_BARRIER: u8 = 3;
    pub const ENERGY_RESISTANCE: u8 = 4;
    pub const FORCE_AURA: u8 = 5;
    pub const FORCE_SPEED: u8 = 6;
    pub const INSPIRE_FOLLOWERS: u8 = 7;
    pub const FORCE_RESISTANCE: u8 = 8;
}

/// Engine-agnostic descriptor for one known castable spell in the companion's repertoire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupportSpellSpec {
    /// Opaque spell ID forwarded verbatim in [`ConsularTacticalDecision`].
    pub spell_id: u16,
    /// Tactical role used by the priority solver.
    pub kind: SupportSpellKind,
    /// Up to 3 buff family slots refreshed by casting this spell (`0` = unused slot).
    pub buff_slots: [u8; 3],
    /// Higher score wins within the same priority bucket (encodes upgrade tier + tactical value).
    pub priority_score: i32,
    /// Effective Force/resource cost to cast this spell.
    pub fp_cost: f32,
    /// Per-spell cooldown after casting (seconds).
    pub cooldown_s: f32,
    /// Active buff duration applied to each slot in `buff_slots` (seconds; `0.0` for non-buffs).
    pub buff_duration_s: f32,
    /// Maximum cast range (meters).
    pub max_range_m: f32,
    /// Whether this spell affects organic enemies.
    pub affects_organic: bool,
    /// Whether this spell affects mechanical/droid enemies.
    pub affects_mechanical: bool,
    /// Whether this spell hits multiple enemies in an area.
    pub is_aoe: bool,
    /// Whether this spell pushes/knocks back close-range melee rushers (boosted when crowded).
    pub is_close_knockback: bool,
}

impl SupportSpellSpec {
    /// Returns `true` when this spell can affect `enemy` (respecting mechanical vs organic flags).
    #[inline]
    #[must_use]
    pub const fn affects_enemy(&self, is_mechanical: bool) -> bool {
        if is_mechanical {
            self.affects_mechanical
        } else {
            self.affects_organic
        }
    }

    /// Iterates non-zero buff slots covered by this spell.
    #[inline]
    pub fn covered_buff_slots(&self) -> impl Iterator<Item = u8> + '_ {
        self.buff_slots.iter().copied().filter(|&slot| slot != 0)
    }
}

/// Tuning parameters for [`JediSupportAiController`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JediSupportConfig {
    /// Standard party heal HP threshold (`<= 0.65`).
    pub heal_hp_ratio: f32,
    /// Urgent emergency party heal HP threshold (`<= 0.40`; preempts uncast buffs).
    pub urgent_heal_hp_ratio: f32,
    /// Refresh an active buff slot once remaining time is `<=` this lead (`4.0 s`).
    pub buff_refresh_lead_s: f32,
    /// Global cooldown between consecutive Force casts (`2.2 s`).
    pub cast_gcd_s: f32,
    /// Minimum safe caster distance from melee enemies (`7.0 m`).
    pub min_standoff_m: f32,
    /// Ideal mid-range casting distance (`10.5 m`).
    pub ideal_standoff_m: f32,
    /// Maximum Force engagement distance (`14.0 m`).
    pub max_standoff_m: f32,
    /// Maximum tether distance to party leader while repositioning (`18.0 m`).
    pub max_leader_tether_m: f32,
    /// FP ratio (`<= 0.30`) below which the caster prioritizes `ResourceSiphon` (`Drain Force`).
    pub low_fp_siphon_ratio: f32,
    /// Multiplier applied when translating KOTOR II base FP costs (e.g. Force Form scaling).
    pub fp_cost_mult: f32,
    /// Grenade cooldown for non-Force companions on `AISTATE = 13` (`6.5 s`).
    pub grenadier_cooldown_s: f32,
}

impl Default for JediSupportConfig {
    fn default() -> Self {
        Self {
            heal_hp_ratio: DEFAULT_HEAL_HP_RATIO,
            urgent_heal_hp_ratio: DEFAULT_URGENT_HEAL_HP_RATIO,
            buff_refresh_lead_s: DEFAULT_BUFF_REFRESH_LEAD_S,
            cast_gcd_s: DEFAULT_CAST_GCD_S,
            min_standoff_m: DEFAULT_MIN_STANDOFF_M,
            ideal_standoff_m: DEFAULT_IDEAL_STANDOFF_M,
            max_standoff_m: DEFAULT_MAX_STANDOFF_M,
            max_leader_tether_m: DEFAULT_LEADER_TETHER_M,
            low_fp_siphon_ratio: 0.30,
            fp_cost_mult: 1.0,
            grenadier_cooldown_s: DEFAULT_GRENADIER_COOLDOWN_S,
        }
    }
}

/// Per-frame snapshot of the support companion itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupportCasterSnapshot {
    pub sim_id: u32,
    /// Live KOTOR II AI style (`13` = `Jedi Support`, `9` = `Aggressive`, `11` = `Ranged`, `12` = `Stationary`).
    pub ai_style: u16,
    pub pos: [f32; 3],
    pub facing_yaw: f32,
    pub hp: i32,
    pub max_hp: i32,
    pub fp: f32,
    pub max_fp: f32,
    /// KOTOR II alignment (`0..=100`, `50` = neutral, `<= 45` = Dark-leaning).
    pub alignment: i32,
    pub alive: bool,
    pub incapacitated: bool,
    pub in_dialog: bool,
    pub combat_active: bool,
    /// True when equipped armor prevents casting armor-restricted Force powers.
    pub armor_restricts_force: bool,
    /// True when a non-Force style-13 Grenadier companion has grenades available in inventory.
    pub has_grenades: bool,
}

impl SupportCasterSnapshot {
    /// Safe clamped HP fraction (`0.0..=1.0`); `1.0` when `max_hp <= 0`.
    #[inline]
    #[must_use]
    pub fn hp_ratio(&self) -> f32 {
        if self.max_hp <= 0 {
            return 1.0;
        }
        (self.hp.max(0) as f32 / self.max_hp as f32).clamp(0.0, 1.0)
    }

    /// Safe clamped FP fraction (`0.0..=1.0`); `0.0` when `max_fp <= 0` or non-finite.
    #[inline]
    #[must_use]
    pub fn fp_ratio(&self) -> f32 {
        if !self.fp.is_finite() || !self.max_fp.is_finite() || self.max_fp <= 0.0 {
            return 0.0;
        }
        (self.fp.max(0.0) / self.max_fp).clamp(0.0, 1.0)
    }
}

/// Per-frame snapshot of one party ally (Exile or companion).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupportAllySnapshot {
    pub sim_id: u32,
    pub pos: [f32; 3],
    pub hp: i32,
    pub max_hp: i32,
    pub is_leader: bool,
    pub alive: bool,
    pub conscious: bool,
}

impl SupportAllySnapshot {
    /// Safe clamped HP fraction (`0.0..=1.0`); `1.0` when `max_hp <= 0`.
    #[inline]
    #[must_use]
    pub fn hp_ratio(&self) -> f32 {
        if self.max_hp <= 0 {
            return 1.0;
        }
        (self.hp.max(0) as f32 / self.max_hp as f32).clamp(0.0, 1.0)
    }
}

/// Per-frame snapshot of one hostile enemy in the encounter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupportEnemySnapshot {
    pub sim_id: u32,
    pub pos: [f32; 3],
    pub hp: i32,
    pub max_hp: i32,
    pub alive: bool,
    pub aggroed: bool,
    pub is_droid: bool,
    pub force_immune: bool,
    pub crowd_controlled: bool,
    pub debuffed: bool,
    pub has_force_buffs: bool,
    pub has_los: bool,
}

/// Concrete tactical decision emitted by [`JediSupportAiController::tick`] for the runtime host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConsularTacticalDecision {
    /// Cast a proactive or pre-expiry-refreshed party/caster buff.
    CastPartyBuff {
        spell_id: u16,
        target_sim_id: u32,
        fp_cost: f32,
    },
    /// Cast a reactive party heal, fallen-ally Revitalize, or Dark-side Drain Life self-sustain.
    /// For `Cure/Heal/Master Heal` and `Revitalize`, `target_sim_id` is the injured/fallen ally;
    /// for `Drain Life/Death Field` self-sustain, `target_sim_id` is the drained organic enemy.
    CastPartyHeal {
        spell_id: u16,
        target_sim_id: u32,
        fp_cost: f32,
    },
    /// Cast a mid-range CC, debuff, Force Breach, Drain Force, anti-droid, or offensive Force power.
    CastOffensiveOrCc {
        spell_id: u16,
        target_sim_id: u32,
        fp_cost: f32,
    },
    /// Hold or reposition to safe mid-range stand-off (`7.0..=14.0 m`) facing the threat instead
    /// of blindly charging into melee while GCD ticks or when out of casting range.
    HoldMidRangeStandOff {
        desired_pos: [f32; 3],
        face_yaw_rad: f32,
    },
    /// Non-Force companion using `AISTATE = 13`: preserves Grenadier / Ranged support cleanly.
    GrenadierSupport {
        target_sim_id: u32,
        throw_grenade: bool,
        desired_pos: [f32; 3],
    },
    /// Clean basic weapon attack fallback ONLY when out of affordable powers or primary target is
    /// Force-immune.
    FallbackWeaponAttack {
        target_sim_id: u32,
    },
    /// Non-support style (`9`, `11`, `12`, deprecated `4`), out-of-combat, dialog, or incapacitated.
    DeferToStyleOrIdle,
}

/// Stateful per-companion Redeemed Consular / `Jedi Support` tactical controller.
#[derive(Clone, Debug)]
pub struct JediSupportAiController {
    config: JediSupportConfig,
    cast_gcd_s: f32,
    per_spell_cooldowns: HashMap<u16, f32>,
    active_buff_timers: HashMap<u8, f32>,
    grenade_cooldown_s: f32,
}

impl Default for JediSupportAiController {
    fn default() -> Self {
        Self::new(JediSupportConfig::default())
    }
}

impl JediSupportAiController {
    /// Creates a new controller with explicit tuning thresholds.
    #[must_use]
    pub fn new(config: JediSupportConfig) -> Self {
        Self {
            config,
            cast_gcd_s: 0.0,
            per_spell_cooldowns: HashMap::new(),
            active_buff_timers: HashMap::new(),
            grenade_cooldown_s: 0.0,
        }
    }

    /// Returns the active tuning configuration.
    #[inline]
    #[must_use]
    pub const fn config(&self) -> &JediSupportConfig {
        &self.config
    }

    /// Remaining global cast cooldown (seconds).
    #[inline]
    #[must_use]
    pub const fn cast_gcd_s(&self) -> f32 {
        self.cast_gcd_s
    }

    /// Remaining tracked duration for `slot` (`0.0` if inactive).
    #[inline]
    #[must_use]
    pub fn buff_remaining_s(&self, slot: u8) -> f32 {
        self.active_buff_timers.get(&slot).copied().unwrap_or(0.0)
    }

    /// Synchronizes an externally observed buff timer (e.g. Exile already cast Master Valor, or
    /// enemy Force Breach stripped Barrier -> `remaining_s = 0.0`).
    pub fn sync_buff_remaining(&mut self, slot: u8, remaining_s: f32) {
        if slot == 0 {
            return;
        }
        if !remaining_s.is_finite() || remaining_s <= 0.0 {
            self.active_buff_timers.remove(&slot);
        } else {
            self.active_buff_timers.insert(slot, remaining_s);
        }
    }

    /// Rolls back cooldown/buff commit if the runtime host rejected or interrupted a cast.
    pub fn notify_cast_cancelled(&mut self, spell_id: u16, buff_slots: &[u8]) {
        self.cast_gcd_s = 0.0;
        self.per_spell_cooldowns.remove(&spell_id);
        for &slot in buff_slots {
            if slot != 0 {
                self.active_buff_timers.remove(&slot);
            }
        }
    }

    /// Resets all cooldowns and active buff timers (e.g. area load, encounter reset, respawn).
    pub fn reset(&mut self) {
        self.cast_gcd_s = 0.0;
        self.per_spell_cooldowns.clear();
        self.active_buff_timers.clear();
        self.grenade_cooldown_s = 0.0;
    }

    /// Advances cooldown & buff timers by `dt` seconds and chooses the next Consular support action.
    pub fn tick(
        &mut self,
        dt: f32,
        caster: &SupportCasterSnapshot,
        known_spells: &[SupportSpellSpec],
        allies: &[SupportAllySnapshot],
        enemies: &[SupportEnemySnapshot],
    ) -> ConsularTacticalDecision {
        let safe_dt = sanitize_non_negative_f32(dt);
        self.decay_timers(safe_dt);

        // Only active for live `AISTATE = 13` (`0x0d`, `NPC_AISTYLE_PARTY_SUPPORT`).
        if !is_jedi_support_style(caster.ai_style)
            || !caster.alive
            || caster.incapacitated
            || caster.in_dialog
            || !caster.combat_active
            || !pos_is_finite(caster.pos)
        {
            return ConsularTacticalDecision::DeferToStyleOrIdle;
        }

        let live_enemies = collect_live_enemies(caster.pos, enemies);
        let Some(primary_enemy) = pick_primary_enemy(caster.pos, &live_enemies) else {
            return ConsularTacticalDecision::DeferToStyleOrIdle;
        };

        // Non-Force companion assigned to AISTATE = 13 -> preserve Grenadier / Ranged support!
        if known_spells.is_empty() {
            return self.decide_non_force_grenadier(caster, allies, primary_enemy);
        }

        // Armor restriction blocks Force casting when no spells bypass armor -> clean weapon fallback.
        if caster.armor_restricts_force {
            return ConsularTacticalDecision::FallbackWeaponAttack {
                target_sim_id: primary_enemy.sim_id,
            };
        }

        let safe_fp = if caster.fp.is_finite() && caster.fp > 0.0 {
            caster.fp
        } else {
            0.0
        };

        // While cast GCD is active, NEVER charge into melee -- hold/reposition into safe mid-range!
        if self.cast_gcd_s > 0.0 {
            return self.hold_mid_range_decision(caster, allies, primary_enemy);
        }

        // --- Priority 0: Urgent Party Triage (<= 40% HP or Fallen Ally Revitalize) ---
        if let Some(urgent_ally) =
            most_injured_ally(caster, allies, self.config.urgent_heal_hp_ratio)
            && let Some(heal) = self.best_ready_spell(known_spells, safe_fp, |s| {
                s.kind == SupportSpellKind::PartyHeal
            })
        {
            self.commit_cast(&heal);
            return ConsularTacticalDecision::CastPartyHeal {
                spell_id: heal.spell_id,
                target_sim_id: urgent_ally,
                fp_cost: heal.fp_cost,
            };
        }
        if let Some(fallen_id) = first_fallen_ally(caster.sim_id, allies)
            && let Some(revive) = self.best_ready_spell(known_spells, safe_fp, |s| {
                s.kind == SupportSpellKind::ReviveAlly
            })
        {
            self.commit_cast(&revive);
            return ConsularTacticalDecision::CastPartyHeal {
                spell_id: revive.spell_id,
                target_sim_id: fallen_id,
                fp_cost: revive.fp_cost,
            };
        }

        // --- Priority 1: Proactive Party Buffs (Engage + Pre-Expiry Refresh, Zero Double-Cast) ---
        let refresh_lead = sanitize_non_negative_f32(self.config.buff_refresh_lead_s);
        if let Some(buff) = self.best_ready_spell(known_spells, safe_fp, |s| {
            if s.kind != SupportSpellKind::PartyBuff {
                return false;
            }
            let mut has_slot = false;
            for slot in s.covered_buff_slots() {
                has_slot = true;
                if self.buff_remaining_s(slot) <= refresh_lead {
                    return true;
                }
            }
            !has_slot
        }) {
            self.commit_cast(&buff);
            return ConsularTacticalDecision::CastPartyBuff {
                spell_id: buff.spell_id,
                target_sim_id: caster.sim_id,
                fp_cost: buff.fp_cost,
            };
        }

        // --- Priority 2: Reactive Party Heals (<= 65% HP) & Dark Self-Sustain ---
        if let Some(injured_ally) = most_injured_ally(caster, allies, self.config.heal_hp_ratio)
            && let Some(heal) = self.best_ready_spell(known_spells, safe_fp, |s| {
                s.kind == SupportSpellKind::PartyHeal
            })
        {
            self.commit_cast(&heal);
            return ConsularTacticalDecision::CastPartyHeal {
                spell_id: heal.spell_id,
                target_sim_id: injured_ally,
                fp_cost: heal.fp_cost,
            };
        }

        let knows_party_heal = known_spells
            .iter()
            .any(|s| s.kind == SupportSpellKind::PartyHeal);
        let dark_leaning = caster.alignment <= 45;
        if caster.hp > 0
            && caster.hp_ratio() <= self.config.heal_hp_ratio
            && !knows_party_heal
            && (dark_leaning
                || known_spells
                    .iter()
                    .any(|s| s.kind == SupportSpellKind::SelfDrainHeal))
            && let Some(organic_target) =
                pick_best_drain_target(caster.pos, &live_enemies, self.config.max_standoff_m)
            && let Some(drain) = self.best_ready_spell(known_spells, safe_fp, |s| {
                s.kind == SupportSpellKind::SelfDrainHeal
                    && s.affects_enemy(organic_target.is_droid)
            })
        {
            let d = dist_2d(caster.pos, organic_target.pos);
            if d <= effective_spell_range(drain.max_range_m, self.config.max_standoff_m) {
                self.commit_cast(&drain);
                return ConsularTacticalDecision::CastPartyHeal {
                    spell_id: drain.spell_id,
                    target_sim_id: organic_target.sim_id,
                    fp_cost: drain.fp_cost,
                };
            }
        }

        // --- Priority 3: Sustained Mid-Range Crowd-Control & Offensive Force Powers ---
        // Prefer a non-Force-immune hostile target if one is available so one immune boss doesn't
        // stop the Consular from controlling surrounding adds.
        let cast_target = pick_best_force_target(caster.pos, &live_enemies).unwrap_or(primary_enemy);
        if cast_target.force_immune {
            return ConsularTacticalDecision::FallbackWeaponAttack {
                target_sim_id: cast_target.sim_id,
            };
        }

        let target_dist = dist_2d(caster.pos, cast_target.pos);
        let nearby_count = count_enemies_near(cast_target.pos, &live_enemies, 6.0);
        let crowded = target_dist < self.config.min_standoff_m;

        // First check whether the caster can afford ANY applicable hostile spell at all (ignoring
        // temporary per-spell cooldowns): if completely OOM for every applicable spell, fall back
        // cleanly to basic weapon attack; if affordable but briefly on per-spell CD, hold mid-range!
        let any_affordable_hostile = known_spells.iter().any(|s| {
            is_hostile_kind(s.kind)
                && s.affects_enemy(cast_target.is_droid)
                && s.fp_cost.is_finite()
                && s.fp_cost >= 0.0
                && s.fp_cost <= safe_fp
        });
        if !any_affordable_hostile {
            return ConsularTacticalDecision::FallbackWeaponAttack {
                target_sim_id: cast_target.sim_id,
            };
        }

        // Pick best ready hostile spell matching target type, cluster size, and crowding.
        if let Some(spell) = self.pick_hostile_spell(
            known_spells,
            safe_fp,
            caster.fp_ratio(),
            cast_target,
            nearby_count,
            crowded,
        ) {
            let max_r = effective_spell_range(spell.max_range_m, self.config.max_standoff_m);
            if target_dist > max_r {
                return self.hold_mid_range_decision(caster, allies, cast_target);
            }
            self.commit_cast(&spell);
            return ConsularTacticalDecision::CastOffensiveOrCc {
                spell_id: spell.spell_id,
                target_sim_id: cast_target.sim_id,
                fp_cost: spell.fp_cost,
            };
        }

        // Affordable spells exist but are momentarily on per-spell cooldown -> hold safe mid-range!
        self.hold_mid_range_decision(caster, allies, cast_target)
    }

    fn decay_timers(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        self.cast_gcd_s = (self.cast_gcd_s - dt).max(0.0);
        self.grenade_cooldown_s = (self.grenade_cooldown_s - dt).max(0.0);

        self.per_spell_cooldowns.retain(|_, rem| {
            *rem -= dt;
            rem.is_finite() && *rem > 0.0
        });
        self.active_buff_timers.retain(|_, rem| {
            *rem -= dt;
            rem.is_finite() && *rem > 0.0
        });
    }

    fn is_spell_ready(&self, spec: &SupportSpellSpec, fp: f32) -> bool {
        if !spec.fp_cost.is_finite() || spec.fp_cost < 0.0 || spec.fp_cost > fp {
            return false;
        }
        self.per_spell_cooldowns
            .get(&spec.spell_id)
            .copied()
            .unwrap_or(0.0)
            <= 0.0
    }

    fn best_ready_spell(
        &self,
        known_spells: &[SupportSpellSpec],
        fp: f32,
        mut predicate: impl FnMut(&SupportSpellSpec) -> bool,
    ) -> Option<SupportSpellSpec> {
        known_spells
            .iter()
            .copied()
            .filter(|s| self.is_spell_ready(s, fp) && predicate(s))
            .max_by(|a, b| {
                a.priority_score
                    .cmp(&b.priority_score)
                    .then_with(|| b.spell_id.cmp(&a.spell_id))
            })
    }

    fn pick_hostile_spell(
        &self,
        known_spells: &[SupportSpellSpec],
        fp: f32,
        fp_ratio: f32,
        target: SupportEnemySnapshot,
        nearby_count: usize,
        crowded: bool,
    ) -> Option<SupportSpellSpec> {
        // 1. Dispel active enemy Force protections first.
        if target.has_force_buffs
            && let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                s.kind == SupportSpellKind::DispelBuffs && s.affects_enemy(target.is_droid)
            })
        {
            return Some(sp);
        }

        // 2. Low-FP siphon (Drain Force) on organic foes so Consulars stay casting relentlessly.
        if !target.is_droid
            && fp_ratio <= self.config.low_fp_siphon_ratio
            && let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                s.kind == SupportSpellKind::ResourceSiphon && s.affects_enemy(false)
            })
        {
            return Some(sp);
        }

        // 3. Dedicated Anti-Droid powers against mechanical foes!
        if target.is_droid {
            if let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                s.kind == SupportSpellKind::AntiMechanical && s.affects_enemy(true)
            }) {
                return Some(sp);
            }
            // Fall through to any droid-capable AoE / CC / Offensive spell (e.g. Lightning, Wave).
            return self.best_ready_spell(known_spells, fp, |s| {
                is_hostile_kind(s.kind) && s.affects_enemy(true)
            });
        }

        // 4. Crowded by a melee rusher (< min_standoff_m): prioritize knockback / immediate CC!
        if crowded
            && let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                (s.is_close_knockback || s.kind == SupportSpellKind::CrowdControl)
                    && s.affects_enemy(false)
            })
        {
            return Some(sp);
        }

        // 5. Organic CC opener on un-controlled targets (AoE preferred when 2+ foes clustered).
        if !target.crowd_controlled
            && let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                s.kind == SupportSpellKind::CrowdControl && s.affects_enemy(false)
            })
        {
            return Some(sp);
        }

        // 6. Multi-target AoE burst when 2+ enemies are clustered.
        if nearby_count >= 2
            && let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                s.kind == SupportSpellKind::OffensiveAoE && s.affects_enemy(false)
            })
        {
            return Some(sp);
        }

        // 7. Debuff opener (`Plague` / `Affliction` / `Slow` / `Scream`) on un-debuffed foe.
        if !target.debuffed
            && let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
                s.kind == SupportSpellKind::Debuff && s.affects_enemy(false)
            })
        {
            return Some(sp);
        }

        // 8. Sustained offensive Force power (AoE or single-target, then any remaining hostile).
        if let Some(sp) = self.best_ready_spell(known_spells, fp, |s| {
            matches!(
                s.kind,
                SupportSpellKind::OffensiveAoE
                    | SupportSpellKind::OffensiveSingle
                    | SupportSpellKind::SelfDrainHeal
            ) && s.affects_enemy(false)
        }) {
            return Some(sp);
        }

        self.best_ready_spell(known_spells, fp, |s| {
            is_hostile_kind(s.kind) && s.affects_enemy(false)
        })
    }

    fn commit_cast(&mut self, spec: &SupportSpellSpec) {
        self.cast_gcd_s = sanitize_non_negative_f32(self.config.cast_gcd_s).max(0.5);
        let cd = sanitize_non_negative_f32(spec.cooldown_s);
        if cd > 0.0 {
            self.per_spell_cooldowns.insert(spec.spell_id, cd);
        }
        let dur = sanitize_non_negative_f32(spec.buff_duration_s);
        if dur > 0.0 {
            for slot in spec.covered_buff_slots() {
                self.active_buff_timers.insert(slot, dur);
            }
        }
    }

    fn hold_mid_range_decision(
        &self,
        caster: &SupportCasterSnapshot,
        allies: &[SupportAllySnapshot],
        threat: SupportEnemySnapshot,
    ) -> ConsularTacticalDecision {
        let min_r = sanitize_non_negative_f32(self.config.min_standoff_m).max(2.0);
        let max_r = sanitize_non_negative_f32(self.config.max_standoff_m).max(min_r + 1.0);
        let ideal_r = sanitize_non_negative_f32(self.config.ideal_standoff_m).clamp(min_r, max_r);
        let tether_r = sanitize_non_negative_f32(self.config.max_leader_tether_m).max(max_r);

        let dx = threat.pos[0] - caster.pos[0];
        let dy = threat.pos[1] - caster.pos[1];
        let dist = (dx * dx + dy * dy).sqrt();
        let face_yaw_rad = if dist > 1e-4 {
            dy.atan2(dx)
        } else if caster.facing_yaw.is_finite() {
            caster.facing_yaw
        } else {
            0.0
        };

        // Already inside comfortable mid-range band -> hold position cleanly facing the threat!
        let threat_on_same_deck =
            (threat.pos[2] - caster.pos[2]).abs() <= MAX_MELEE_THREAT_Z_DELTA_M;
        let mut desired_pos = if dist >= min_r && dist <= max_r {
            caster.pos
        } else if dist < min_r && !threat_on_same_deck {
            // Enemy is directly above/below on another catwalk deck -> hold position cleanly.
            caster.pos
        } else {
            let away = if dist > 1e-4 {
                [-dx / dist, -dy / dist]
            } else {
                let fallback_yaw = if caster.facing_yaw.is_finite() {
                    caster.facing_yaw + std::f32::consts::PI
                } else {
                    0.0
                };
                [fallback_yaw.cos(), fallback_yaw.sin()]
            };
            [
                threat.pos[0] + away[0] * ideal_r,
                threat.pos[1] + away[1] * ideal_r,
                caster.pos[2],
            ]
        };

        // Soft-clamp within leader tether so kiting never runs across an entire module.
        if let Some(leader) = allies
            .iter()
            .find(|a| a.is_leader && a.alive && pos_is_finite(a.pos))
        {
            let lx = desired_pos[0] - leader.pos[0];
            let ly = desired_pos[1] - leader.pos[1];
            let ldist = (lx * lx + ly * ly).sqrt();
            if ldist > tether_r && ldist > 1e-4 {
                let scale = tether_r / ldist;
                desired_pos[0] = leader.pos[0] + lx * scale;
                desired_pos[1] = leader.pos[1] + ly * scale;
            }
        }

        ConsularTacticalDecision::HoldMidRangeStandOff {
            desired_pos,
            face_yaw_rad,
        }
    }

    fn decide_non_force_grenadier(
        &mut self,
        caster: &SupportCasterSnapshot,
        allies: &[SupportAllySnapshot],
        target: SupportEnemySnapshot,
    ) -> ConsularTacticalDecision {
        let dist = dist_2d(caster.pos, target.pos);
        let stand_off = self.hold_mid_range_decision(caster, allies, target);
        let desired_pos = match stand_off {
            ConsularTacticalDecision::HoldMidRangeStandOff { desired_pos, .. } => desired_pos,
            _ => caster.pos,
        };
        let throw_grenade = caster.has_grenades
            && self.grenade_cooldown_s <= 0.0
            && dist >= 4.0
            && dist <= self.config.max_standoff_m;
        if throw_grenade {
            self.grenade_cooldown_s =
                sanitize_non_negative_f32(self.config.grenadier_cooldown_s).max(2.0);
        }
        ConsularTacticalDecision::GrenadierSupport {
            target_sim_id: target.sim_id,
            throw_grenade,
            desired_pos,
        }
    }
}

#[inline]
fn sanitize_non_negative_f32(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[inline]
fn pos_is_finite(p: [f32; 3]) -> bool {
    p[0].is_finite() && p[1].is_finite() && p[2].is_finite()
}

#[inline]
fn dist_2d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn effective_spell_range(spell_range: f32, max_standoff_m: f32) -> f32 {
    if spell_range.is_finite() && spell_range > 0.0 {
        spell_range
    } else if max_standoff_m.is_finite() && max_standoff_m > 0.0 {
        max_standoff_m
    } else {
        DEFAULT_MAX_STANDOFF_M
    }
}

#[inline]
const fn is_hostile_kind(kind: SupportSpellKind) -> bool {
    matches!(
        kind,
        SupportSpellKind::AntiMechanical
            | SupportSpellKind::CrowdControl
            | SupportSpellKind::Debuff
            | SupportSpellKind::DispelBuffs
            | SupportSpellKind::OffensiveAoE
            | SupportSpellKind::OffensiveSingle
            | SupportSpellKind::ResourceSiphon
            | SupportSpellKind::SelfDrainHeal
    )
}

fn collect_live_enemies(
    caster_pos: [f32; 3],
    enemies: &[SupportEnemySnapshot],
) -> Vec<SupportEnemySnapshot> {
    enemies
        .iter()
        .copied()
        .filter(|e| {
            e.alive
                && e.aggroed
                && e.has_los
                && pos_is_finite(e.pos)
                && (e.pos[2] - caster_pos[2]).abs() <= MAX_CAST_VERTICAL_DELTA_M
        })
        .collect()
}

fn pick_primary_enemy(
    caster_pos: [f32; 3],
    live: &[SupportEnemySnapshot],
) -> Option<SupportEnemySnapshot> {
    live.iter().copied().min_by(|a, b| {
        dist_2d(caster_pos, a.pos)
            .total_cmp(&dist_2d(caster_pos, b.pos))
            .then_with(|| a.sim_id.cmp(&b.sim_id))
    })
}

fn pick_best_force_target(
    caster_pos: [f32; 3],
    live: &[SupportEnemySnapshot],
) -> Option<SupportEnemySnapshot> {
    live.iter()
        .copied()
        .filter(|e| !e.force_immune)
        .min_by(|a, b| {
            dist_2d(caster_pos, a.pos)
                .total_cmp(&dist_2d(caster_pos, b.pos))
                .then_with(|| a.sim_id.cmp(&b.sim_id))
        })
}

fn pick_best_drain_target(
    caster_pos: [f32; 3],
    live: &[SupportEnemySnapshot],
    max_range_m: f32,
) -> Option<SupportEnemySnapshot> {
    live.iter()
        .copied()
        .filter(|e| !e.is_droid && !e.force_immune && dist_2d(caster_pos, e.pos) <= max_range_m)
        .min_by(|a, b| {
            dist_2d(caster_pos, a.pos)
                .total_cmp(&dist_2d(caster_pos, b.pos))
                .then_with(|| a.sim_id.cmp(&b.sim_id))
        })
}

fn count_enemies_near(center: [f32; 3], live: &[SupportEnemySnapshot], radius_m: f32) -> usize {
    live.iter()
        .filter(|e| dist_2d(center, e.pos) <= radius_m)
        .count()
}

fn most_injured_ally(
    caster: &SupportCasterSnapshot,
    allies: &[SupportAllySnapshot],
    threshold_ratio: f32,
) -> Option<u32> {
    let thr = if threshold_ratio.is_finite() {
        threshold_ratio.clamp(0.0, 1.0)
    } else {
        DEFAULT_HEAL_HP_RATIO
    };
    let mut best: Option<(u32, f32, bool)> = None;
    let mut caster_present = false;
    for a in allies {
        if a.sim_id == caster.sim_id {
            caster_present = true;
        }
        if !a.alive || !a.conscious || a.hp <= 0 || a.max_hp <= 0 {
            continue;
        }
        let ratio = a.hp_ratio();
        if ratio <= thr {
            let take = match best {
                None => true,
                Some((best_id, best_r, best_lead)) => {
                    ratio.total_cmp(&best_r)
                        .then_with(|| best_lead.cmp(&a.is_leader))
                        .then_with(|| a.sim_id.cmp(&best_id))
                        .is_lt()
                }
            };
            if take {
                best = Some((a.sim_id, ratio, a.is_leader));
            }
        }
    }
    if !caster_present && caster.hp > 0 && caster.max_hp > 0 && caster.hp_ratio() <= thr {
        let ratio = caster.hp_ratio();
        let take = match best {
            None => true,
            Some((best_id, best_r, best_lead)) => {
                ratio.total_cmp(&best_r)
                    .then_with(|| best_lead.cmp(&false))
                    .then_with(|| caster.sim_id.cmp(&best_id))
                    .is_lt()
            }
        };
        if take {
            best = Some((caster.sim_id, ratio, false));
        }
    }
    best.map(|(id, _, _)| id)
}

fn first_fallen_ally(caster_sim_id: u32, allies: &[SupportAllySnapshot]) -> Option<u32> {
    allies
        .iter()
        .filter(|a| a.sim_id != caster_sim_id && (!a.conscious || !a.alive))
        .min_by(|a, b| {
            b.is_leader
                .cmp(&a.is_leader)
                .then_with(|| a.sim_id.cmp(&b.sim_id))
        })
        .map(|a| a.sim_id)
}

// ============================================================================
// 2. KOTOR II Retail `spells.2da` Adapter
// ============================================================================

/// Computes authentic KOTOR II alignment-scaled Force Point cost for a spell:
/// - Universal powers: `1.0x`
/// - Same alignment (`Light` with `alignment >= 60`, or `Dark` with `alignment <= 40`): `0.75x`
/// - Opposite alignment (`Light` with `alignment <= 40`, or `Dark` with `alignment >= 60`): `1.50x`
/// - Neutral (`41..=59`): `1.0x`, scaled further by `fp_cost_mult` (clamped `>= 0.25`).
#[must_use]
pub fn kotor2_effective_fp_cost(
    base_cost: u16,
    spell_alignment: ForceSpellAlignment,
    caster_alignment: i32,
    fp_cost_mult: f32,
) -> f32 {
    if base_cost == 0 {
        return 0.0;
    }
    let align_mult = match spell_alignment {
        ForceSpellAlignment::Universal => 1.0,
        ForceSpellAlignment::Light => {
            if caster_alignment >= 60 {
                0.75
            } else if caster_alignment <= 40 {
                1.50
            } else {
                1.0
            }
        }
        ForceSpellAlignment::Dark => {
            if caster_alignment <= 40 {
                0.75
            } else if caster_alignment >= 60 {
                1.50
            } else {
                1.0
            }
        }
    };
    let mult = if fp_cost_mult.is_finite() {
        fp_cost_mult.clamp(0.25, 2.5)
    } else {
        1.0
    };
    (f32::from(base_cost) * align_mult * mult).round().max(1.0)
}

/// Converts a single verified retail KOTOR II [`ForceSpellMeta`] entry into a generic
/// [`SupportSpellSpec`], excluding non-combat/passive/utility-only rows (`Force Sight`,
/// `Force Body`, `Fury`, `Beast Trick`, `Mind Trick`).
#[must_use]
pub fn kotor2_spell_to_support_spec(
    meta: &ForceSpellMeta,
    caster_alignment: i32,
    fp_cost_mult: f32,
) -> Option<SupportSpellSpec> {
    let tier = i32::from(meta.tier);
    let fp_cost =
        kotor2_effective_fp_cost(meta.base_fp_cost, meta.alignment, caster_alignment, fp_cost_mult);
    let (
        kind,
        buff_slots,
        priority_score,
        buff_duration_s,
        max_range_m,
        affects_organic,
        affects_mechanical,
        is_aoe,
        is_close_knockback,
    ) = match meta.chain {
        ForcePowerChain::ForceEnlightenment => (
            SupportSpellKind::PartyBuff,
            [buff_slot::VALOR, buff_slot::FORCE_AURA, buff_slot::FORCE_SPEED],
            1000,
            24.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            true,
            false,
        ),
        ForcePowerChain::Valor => (
            SupportSpellKind::PartyBuff,
            [buff_slot::VALOR, 0, 0],
            900 + tier * 10,
            20.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            true,
            false,
        ),
        ForcePowerChain::BattleMeditation => (
            SupportSpellKind::PartyBuff,
            [buff_slot::BATTLE_MEDITATION, 0, 0],
            860 + tier * 10,
            24.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            true,
            false,
        ),
        ForcePowerChain::ForceBarrier => (
            SupportSpellKind::PartyBuff,
            [buff_slot::FORCE_BARRIER, 0, 0],
            820 + tier * 10,
            30.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            false,
            false,
        ),
        ForcePowerChain::EnergyResist => (
            SupportSpellKind::PartyBuff,
            [buff_slot::ENERGY_RESISTANCE, 0, 0],
            780 + tier * 10,
            60.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            meta.tier >= 2,
            false,
        ),
        ForcePowerChain::ForceAura => (
            SupportSpellKind::PartyBuff,
            [buff_slot::FORCE_AURA, 0, 0],
            740 + tier * 10,
            20.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            false,
            false,
        ),
        ForcePowerChain::Speed => (
            SupportSpellKind::PartyBuff,
            [buff_slot::FORCE_SPEED, 0, 0],
            700 + tier * 10,
            36.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            false,
            false,
        ),
        ForcePowerChain::InspireFollowers => (
            SupportSpellKind::PartyBuff,
            [buff_slot::INSPIRE_FOLLOWERS, 0, 0],
            660 + tier * 10,
            30.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            true,
            false,
        ),
        ForcePowerChain::ForceResist => (
            SupportSpellKind::PartyBuff,
            [buff_slot::FORCE_RESISTANCE, 0, 0],
            620 + tier * 10,
            60.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            false,
            false,
        ),
        ForcePowerChain::Heal => (
            SupportSpellKind::PartyHeal,
            [0, 0, 0],
            900 + tier * 10,
            0.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            true,
            false,
        ),
        ForcePowerChain::Revitalize => (
            SupportSpellKind::ReviveAlly,
            [0, 0, 0],
            900 + tier * 10,
            0.0,
            DEFAULT_MAX_STANDOFF_M,
            false,
            false,
            meta.tier >= 3,
            false,
        ),
        ForcePowerChain::DrainLife => (
            SupportSpellKind::SelfDrainHeal,
            [0, 0, 0],
            760 + tier * 20,
            0.0,
            12.0,
            true,
            false,
            meta.tier >= 2,
            false,
        ),
        ForcePowerChain::DrainForce => (
            SupportSpellKind::ResourceSiphon,
            [0, 0, 0],
            700 + tier * 10,
            0.0,
            12.0,
            true,
            false,
            meta.tier >= 2,
            false,
        ),
        ForcePowerChain::ForceBreach => (
            SupportSpellKind::DispelBuffs,
            [0, 0, 0],
            800 + tier * 10,
            0.0,
            14.0,
            true,
            true,
            false,
            false,
        ),
        ForcePowerChain::DestroyDroid => (
            SupportSpellKind::AntiMechanical,
            [0, 0, 0],
            920 + tier * 20,
            0.0,
            14.0,
            false,
            true,
            meta.tier >= 2,
            false,
        ),
        ForcePowerChain::DroidTrick => (
            SupportSpellKind::AntiMechanical,
            [0, 0, 0],
            720 + tier * 10,
            0.0,
            14.0,
            false,
            true,
            false,
            false,
        ),
        ForcePowerChain::Stasis => (
            SupportSpellKind::CrowdControl,
            [0, 0, 0],
            900 + tier * 15,
            0.0,
            14.0,
            true,
            false,
            meta.tier >= 3,
            false,
        ),
        ForcePowerChain::Insanity => (
            SupportSpellKind::CrowdControl,
            [0, 0, 0],
            880 + tier * 15,
            0.0,
            14.0,
            true,
            false,
            meta.tier >= 2,
            false,
        ),
        ForcePowerChain::Push => (
            SupportSpellKind::CrowdControl,
            [0, 0, 0],
            860 + tier * 15,
            0.0,
            14.0,
            true,
            true,
            meta.tier >= 3,
            true,
        ),
        ForcePowerChain::Plague => (
            SupportSpellKind::Debuff,
            [0, 0, 0],
            840 + tier * 15,
            0.0,
            14.0,
            true,
            false,
            false,
            false,
        ),
        ForcePowerChain::ForceScream => (
            SupportSpellKind::OffensiveAoE,
            [0, 0, 0],
            810 + tier * 15,
            0.0,
            12.0,
            true,
            true,
            true,
            false,
        ),
        ForcePowerChain::Lightning => (
            if meta.tier >= 2 {
                SupportSpellKind::OffensiveAoE
            } else {
                SupportSpellKind::OffensiveSingle
            },
            [0, 0, 0],
            850 + tier * 25,
            0.0,
            14.0,
            true,
            true,
            meta.tier >= 2,
            false,
        ),
        ForcePowerChain::WoundKill => (
            SupportSpellKind::OffensiveSingle,
            [0, 0, 0],
            830 + tier * 15,
            0.0,
            14.0,
            true,
            false,
            false,
            false,
        ),
        ForcePowerChain::ForceCrush => (
            SupportSpellKind::OffensiveSingle,
            [0, 0, 0],
            960,
            0.0,
            14.0,
            true,
            true,
            false,
            false,
        ),
        ForcePowerChain::ThrowSaber => (
            SupportSpellKind::OffensiveSingle,
            [0, 0, 0],
            650 + tier * 10,
            0.0,
            14.0,
            true,
            true,
            meta.tier >= 2,
            false,
        ),
        // Non-Consular / melee rage / dialog / passive-adjacent chains excluded from support spam.
        ForcePowerChain::CrushOpposition
        | ForcePowerChain::MindTrick
        | ForcePowerChain::BeastTrick
        | ForcePowerChain::ForceSight
        | ForcePowerChain::Fury
        | ForcePowerChain::ForceBody => return None,
    };

    Some(SupportSpellSpec {
        spell_id: meta.spell_id,
        kind,
        buff_slots,
        priority_score,
        fp_cost,
        cooldown_s: meta.base_cooldown_s,
        buff_duration_s,
        max_range_m,
        affects_organic,
        affects_mechanical,
        is_aoe,
        is_close_knockback,
    })
}

/// Translates a companion's raw retail KOTOR II `spells.2da` known power IDs into a deduplicated
/// highest-tier-per-chain [`SupportSpellSpec`] repertoire ready for [`JediSupportAiController::tick`].
#[must_use]
pub fn kotor2_known_spells_from_ids(
    known_spell_ids: &[u16],
    caster_alignment: i32,
    fp_cost_mult: f32,
) -> Vec<SupportSpellSpec> {
    let mut best_by_chain: HashMap<ForcePowerChain, &'static ForceSpellMeta> = HashMap::new();
    for &id in known_spell_ids {
        let Some(meta) = lookup_force_spell(id) else {
            continue;
        };
        best_by_chain
            .entry(meta.chain)
            .and_modify(|cur| {
                if meta.tier > cur.tier {
                    *cur = meta;
                }
            })
            .or_insert(meta);
    }

    let mut out: Vec<SupportSpellSpec> = best_by_chain
        .into_values()
        .filter_map(|m| kotor2_spell_to_support_spec(m, caster_alignment, fp_cost_mult))
        .collect();
    out.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| a.spell_id.cmp(&b.spell_id))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kreia_caster(pos: [f32; 3], fp: f32) -> SupportCasterSnapshot {
        SupportCasterSnapshot {
            sim_id: 20,
            ai_style: NPC_AISTYLE_PARTY_SUPPORT,
            pos,
            facing_yaw: 0.0,
            hp: 120,
            max_hp: 120,
            fp,
            max_fp: 220.0,
            alignment: 50,
            alive: true,
            incapacitated: false,
            in_dialog: false,
            combat_active: true,
            armor_restricts_force: false,
            has_grenades: false,
        }
    }

    fn healthy_allies() -> Vec<SupportAllySnapshot> {
        vec![
            SupportAllySnapshot {
                sim_id: 10,
                pos: [1.0, 0.0, 0.0],
                hp: 150,
                max_hp: 150,
                is_leader: true,
                alive: true,
                conscious: true,
            },
            SupportAllySnapshot {
                sim_id: 20,
                pos: [0.0, 0.0, 0.0],
                hp: 120,
                max_hp: 120,
                is_leader: false,
                alive: true,
                conscious: true,
            },
        ]
    }

    fn enemy(sim_id: u32, pos: [f32; 3]) -> SupportEnemySnapshot {
        SupportEnemySnapshot {
            sim_id,
            pos,
            hp: 100,
            max_hp: 100,
            alive: true,
            aggroed: true,
            is_droid: false,
            force_immune: false,
            crowd_controlled: false,
            debuffed: false,
            has_force_buffs: false,
            has_los: true,
        }
    }

    #[test]
    fn kreia_proactively_buffs_never_double_casts_and_refreshes_before_expiry() {
        let mut ctrl = JediSupportAiController::default();
        // Kreia knows Valor I+III (dedupes to Master Valor = 36), Force Barrier = 135,
        // Stasis Field = 44, Force Storm = 25.
        let spells = kotor2_known_spells_from_ids(&[22, 36, 135, 44, 25], 50, 1.0);
        let caster = kreia_caster([0.0, 0.0, 0.0], 200.0);
        let allies = healthy_allies();
        let foes = vec![enemy(101, [10.0, 0.0, 0.0])];

        // Tick 1: proactively casts Master Valor (36) at combat start!
        let d1 = ctrl.tick(0.05, &caster, &spells, &allies, &foes);
        assert_eq!(
            d1,
            ConsularTacticalDecision::CastPartyBuff {
                spell_id: 36,
                target_sim_id: 20,
                fp_cost: 25.0,
            }
        );

        // Immediately on next frame (GCD active): holds mid-range instead of double-casting or melee!
        let d_gcd = ctrl.tick(0.10, &caster, &spells, &allies, &foes);
        assert!(
            matches!(d_gcd, ConsularTacticalDecision::HoldMidRangeStandOff { .. }),
            "must hold mid-range during cast GCD, got {:?}",
            d_gcd
        );

        // After GCD clears (2.3 s): Valor still has ~17.6 s (> 4.0 s lead) so moves to Barrier (135)!
        let d2 = ctrl.tick(2.30, &caster, &spells, &allies, &foes);
        assert_eq!(
            d2,
            ConsularTacticalDecision::CastPartyBuff {
                spell_id: 135,
                target_sim_id: 20,
                fp_cost: 20.0,
            }
        );

        // After GCD clears again: BOTH buffs are active & fresh -> casts mid-range CC (Stasis Field 44)!
        let d3 = ctrl.tick(2.30, &caster, &spells, &allies, &foes);
        assert_eq!(
            d3,
            ConsularTacticalDecision::CastOffensiveOrCc {
                spell_id: 44,
                target_sim_id: 101,
                fp_cost: 25.0,
            }
        );

        // Advance time until Master Valor is down to 3.0 s remaining (<= 4.0 s refresh lead),
        // while Barrier still has > 10 s -> proactively refreshes Master Valor before it expires!
        let d4 = ctrl.tick(12.5, &caster, &spells, &allies, &foes);
        assert_eq!(
            d4,
            ConsularTacticalDecision::CastPartyBuff {
                spell_id: 36,
                target_sim_id: 20,
                fp_cost: 25.0,
            }
        );
    }

    #[test]
    fn reactive_party_heal_and_dark_drain_life_self_sustain() {
        let mut ctrl = JediSupportAiController::default();
        let spells = kotor2_known_spells_from_ids(&[36, 10, 134, 44], 70, 1.0);
        let caster = kreia_caster([0.0, 0.0, 0.0], 200.0);
        let foes = vec![enemy(101, [10.0, 0.0, 0.0])];

        // Exile drops to 35% HP (<= 40% urgent threshold) -> Master Heal (134) preempts uncast Valor!
        let mut allies = healthy_allies();
        allies[0].hp = 52;
        let d_urgent = ctrl.tick(0.05, &caster, &spells, &allies, &foes);
        assert!(
            matches!(
                d_urgent,
                ConsularTacticalDecision::CastPartyHeal {
                    spell_id: 134,
                    target_sim_id: 10,
                    ..
                }
            ),
            "urgent Exile heal must preempt uncast buffs: {:?}",
            d_urgent
        );

        // Dark Consular without Heal known, injured at 50% HP -> self-sustains with Death Field (11)!
        let mut dark_ctrl = JediSupportAiController::default();
        let dark_spells = kotor2_known_spells_from_ids(&[15, 11, 35], 10, 1.0);
        let mut dark_caster = kreia_caster([0.0, 0.0, 0.0], 180.0);
        dark_caster.alignment = 10;
        dark_caster.hp = 60;
        let mut dark_allies = healthy_allies();
        dark_allies[1].hp = 60;
        let d_drain = dark_ctrl.tick(0.05, &dark_caster, &dark_spells, &dark_allies, &foes);
        assert!(
            matches!(
                d_drain,
                ConsularTacticalDecision::CastPartyHeal {
                    spell_id: 11,
                    target_sim_id: 101,
                    ..
                }
            ),
            "injured Dark caster without Heal must cast Death Field on organic foe: {:?}",
            d_drain
        );
    }

    #[test]
    fn maintains_mid_range_standoff_targets_droids_with_destroy_droid_and_handles_fallbacks() {
        let mut ctrl = JediSupportAiController::default();
        let spells = kotor2_known_spells_from_ids(&[44, 31, 13, 25], 50, 1.0);
        let caster = kreia_caster([0.0, 0.0, 0.0], 200.0);
        let allies = healthy_allies();

        // Droid at 10 m -> prioritizes Destroy Droid (13) instead of Stasis/Insanity!
        let mut droid = enemy(201, [10.0, 0.0, 0.0]);
        droid.is_droid = true;
        let d_droid = ctrl.tick(0.05, &caster, &spells, &allies, &[droid]);
        assert!(
            matches!(
                d_droid,
                ConsularTacticalDecision::CastOffensiveOrCc {
                    spell_id: 13,
                    target_sim_id: 201,
                    ..
                }
            ),
            "must cast Destroy Droid (13) vs droid, got {:?}",
            d_droid
        );

        // During GCD while enemy rushes into close melee (2.5 m) -> backs off to ~10.5 m stand-off!
        let rushed = enemy(201, [2.5, 0.0, 0.0]);
        let d_kite = ctrl.tick(0.10, &caster, &spells, &allies, &[rushed]);
        match d_kite {
            ConsularTacticalDecision::HoldMidRangeStandOff { desired_pos, .. } => {
                let d_after = dist_2d(desired_pos, rushed.pos);
                assert!(
                    d_after >= DEFAULT_MIN_STANDOFF_M - 0.1,
                    "must retreat to safe mid-range >= 7 m, got {d_after}"
                );
            }
            other => panic!("expected HoldMidRangeStandOff when crowded during GCD, got {:?}", other),
        }

        // Far enemy (22 m > 14 m) after GCD -> steps into mid-range stand-off (~10.5 m), NOT melee!
        let far_foe = enemy(202, [22.0, 0.0, 0.0]);
        let d_step = ctrl.tick(3.0, &caster, &spells, &allies, &[far_foe]);
        assert!(
            matches!(d_step, ConsularTacticalDecision::HoldMidRangeStandOff { .. }),
            "out-of-range caster must move into mid-range stand-off, got {:?}",
            d_step
        );

        // Force-immune enemy -> clean FallbackWeaponAttack!
        let mut immune = enemy(203, [10.0, 0.0, 0.0]);
        immune.force_immune = true;
        let d_imm = ctrl.tick(3.0, &caster, &spells, &allies, &[immune]);
        assert_eq!(
            d_imm,
            ConsularTacticalDecision::FallbackWeaponAttack { target_sim_id: 203 }
        );

        // Out of FP -> clean FallbackWeaponAttack!
        let oom = kreia_caster([0.0, 0.0, 0.0], 5.0);
        let d_oom = ctrl.tick(3.0, &oom, &spells, &allies, &[enemy(204, [10.0, 0.0, 0.0])]);
        assert_eq!(
            d_oom,
            ConsularTacticalDecision::FallbackWeaponAttack { target_sim_id: 204 }
        );
    }

    #[test]
    fn preserves_non_force_grenadier_defers_other_styles_and_guards_nan_and_multideck_z() {
        let mut ctrl = JediSupportAiController::default();
        let allies = healthy_allies();
        let foes = vec![enemy(301, [10.0, 0.0, 0.0])];

        // Non-Force companion on AISTATE = 13 with grenades -> GrenadierSupport!
        let mut mira = kreia_caster([0.0, 0.0, 0.0], 0.0);
        mira.has_grenades = true;
        let d_gren = ctrl.tick(0.05, &mira, &[], &allies, &foes);
        assert!(
            matches!(
                d_gren,
                ConsularTacticalDecision::GrenadierSupport {
                    target_sim_id: 301,
                    throw_grenade: true,
                    ..
                }
            ),
            "non-Force style 13 companion must preserve Grenadier support: {:?}",
            d_gren
        );

        // Aggressive (9), Ranged (11), Stationary (12), and deprecated legacy 4 -> DeferToStyleOrIdle!
        let spells = kotor2_known_spells_from_ids(&[36, 44], 50, 1.0);
        for style in [
            NPC_AISTYLE_PARTY_AGGRESSIVE,
            NPC_AISTYLE_PARTY_RANGED,
            NPC_AISTYLE_PARTY_STATIONARY,
            NPC_AISTYLE_LEGACY_GRENADIER,
        ] {
            let mut other = kreia_caster([0.0, 0.0, 0.0], 200.0);
            other.ai_style = style;
            assert_eq!(
                ctrl.tick(0.05, &other, &spells, &allies, &foes),
                ConsularTacticalDecision::DeferToStyleOrIdle
            );
        }

        // Multi-deck Z-delta (> 4.5 m) prevents casting through catwalk decking!
        let catwalk_foe = enemy(302, [8.0, 0.0, 6.0]);
        assert_eq!(
            ctrl.tick(0.05, &kreia_caster([0.0, 0.0, 0.0], 200.0), &spells, &allies, &[catwalk_foe]),
            ConsularTacticalDecision::DeferToStyleOrIdle
        );

        // NaN dt / NaN pos / zero max_hp / NaN fp never panic or poison controller timers!
        let mut nan_caster = kreia_caster([f32::NAN, 0.0, 0.0], f32::NAN);
        nan_caster.max_hp = 0;
        nan_caster.max_fp = 0.0;
        assert_eq!(nan_caster.hp_ratio(), 1.0);
        assert_eq!(nan_caster.fp_ratio(), 0.0);
        assert_eq!(
            ctrl.tick(f32::NAN, &nan_caster, &spells, &allies, &foes),
            ConsularTacticalDecision::DeferToStyleOrIdle
        );
    }

    #[test]
    fn alignment_fp_cost_and_force_enlightenment_cover_all_three_buff_slots() {
        // Light caster (85) gets 0.75x on Light powers, 1.5x on Dark powers, 1.0x on Universal.
        assert_eq!(kotor2_effective_fp_cost(20, ForceSpellAlignment::Light, 85, 1.0), 15.0);
        assert_eq!(kotor2_effective_fp_cost(20, ForceSpellAlignment::Dark, 85, 1.0), 30.0);
        assert_eq!(kotor2_effective_fp_cost(20, ForceSpellAlignment::Universal, 85, 1.0), 20.0);

        // Force Enlightenment (180) covers Valor + ForceAura + ForceSpeed so none are double-cast!
        let mut ctrl = JediSupportAiController::default();
        let spells = kotor2_known_spells_from_ids(&[180, 36, 17, 37, 44], 90, 1.0);
        let caster = kreia_caster([0.0, 0.0, 0.0], 200.0);
        let allies = healthy_allies();
        let foes = vec![enemy(401, [10.0, 0.0, 0.0])];

        let d1 = ctrl.tick(0.05, &caster, &spells, &allies, &foes);
        assert!(matches!(
            d1,
            ConsularTacticalDecision::CastPartyBuff { spell_id: 180, .. }
        ));
        assert!(ctrl.buff_remaining_s(buff_slot::VALOR) > 20.0);
        assert!(ctrl.buff_remaining_s(buff_slot::FORCE_AURA) > 20.0);
        assert!(ctrl.buff_remaining_s(buff_slot::FORCE_SPEED) > 20.0);

        // Next cast after GCD goes straight to Stasis Field (44) without re-casting Valor/Armor/Speed!
        let d2 = ctrl.tick(2.5, &caster, &spells, &allies, &foes);
        assert!(matches!(
            d2,
            ConsularTacticalDecision::CastOffensiveOrCc { spell_id: 44, .. }
        ));
    }

    #[test]
    fn excludes_passives_handles_organic_only_vs_droid_syncs_external_buffs_and_buffs_vs_immune() {
        // 1. Passives, dialog-only mind tricks, and species powers are strictly excluded.
        let filtered = kotor2_known_spells_from_ids(&[6, 14, 156, 162, 163, 176, 178, 179, 270], 50, 1.0);
        assert!(filtered.is_empty(), "non-combat/passive spells must be excluded: {:?}", filtered);

        // 2. Organic-only caster vs droid never stalls or casts organic CC -> FallbackWeaponAttack!
        let mut ctrl = JediSupportAiController::default();
        let organic_only = kotor2_known_spells_from_ids(&[44, 31, 38, 32, 15], 50, 1.0);
        let mut droid = enemy(501, [10.0, 0.0, 0.0]);
        droid.is_droid = true;
        assert_eq!(
            ctrl.tick(0.05, &kreia_caster([0.0, 0.0, 0.0], 200.0), &organic_only, &healthy_allies(), &[droid]),
            ConsularTacticalDecision::FallbackWeaponAttack { target_sim_id: 501 }
        );

        // 3. External buff sync prevents double-casting Exile's Valor; stripping (0.0) re-triggers!
        let mut sync_ctrl = JediSupportAiController::default();
        let buff_kit = kotor2_known_spells_from_ids(&[36, 44], 50, 1.0);
        let foe = enemy(502, [10.0, 0.0, 0.0]);
        sync_ctrl.sync_buff_remaining(buff_slot::VALOR, 18.0);
        assert!(matches!(
            sync_ctrl.tick(0.05, &kreia_caster([0.0, 0.0, 0.0], 200.0), &buff_kit, &healthy_allies(), &[foe]),
            ConsularTacticalDecision::CastOffensiveOrCc { spell_id: 44, .. }
        ));
        sync_ctrl.sync_buff_remaining(buff_slot::VALOR, 0.0);
        assert!(matches!(
            sync_ctrl.tick(2.5, &kreia_caster([0.0, 0.0, 0.0], 200.0), &buff_kit, &healthy_allies(), &[foe]),
            ConsularTacticalDecision::CastPartyBuff { spell_id: 36, .. }
        ));

        // 4. Cast cancellation rolls back GCD & buff slot cleanly.
        sync_ctrl.notify_cast_cancelled(36, &[buff_slot::VALOR]);
        assert_eq!(sync_ctrl.cast_gcd_s(), 0.0);
        assert_eq!(sync_ctrl.buff_remaining_s(buff_slot::VALOR), 0.0);

        // 5. Against a Force-immune boss, Kreia STILL buffs the party first, then falls back cleanly!
        let mut imm_ctrl = JediSupportAiController::default();
        let mut boss = enemy(503, [10.0, 0.0, 0.0]);
        boss.force_immune = true;
        assert!(matches!(
            imm_ctrl.tick(0.05, &kreia_caster([0.0, 0.0, 0.0], 200.0), &buff_kit, &healthy_allies(), &[boss]),
            ConsularTacticalDecision::CastPartyBuff { spell_id: 36, .. }
        ));
        assert_eq!(
            imm_ctrl.tick(2.5, &kreia_caster([0.0, 0.0, 0.0], 200.0), &buff_kit, &healthy_allies(), &[boss]),
            ConsularTacticalDecision::FallbackWeaponAttack { target_sim_id: 503 }
        );
    }
}
