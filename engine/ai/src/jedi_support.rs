//! Classic KOTOR II Consular / `Jedi Support` AI (`AISTATE = 13 / 0x0d`).
//!
//! Verified against Steam retail KOTOR II `aiscripts.2da`, `nwscript.nss`, `spells.2da`, and
//! `hud_callbacks::ai_state_fix`:
//! - Live party AI styles are `9` (`Aggressive`), `11 / 0x0b` (`Ranged`), `12 / 0x0c`
//!   (`Stationary`), and `13 / 0x0d` (`NPC_AISTYLE_PARTY_SUPPORT` / `Jedi Support` / Grenadier).
//! - Legacy `4` (`GRENADE_THROWER`) is deprecated and normalized back to `9` by the HUD; only
//!   `13 / 0x0d` activates `Jedi Support`.
//!
//! When a Force-using companion (Kreia, Consular Mikal, Force-caster Visas, etc.) uses
//! `AISTATE = 13`, this module drives authentic relentless Consular support play instead of
//! charging into melee:
//! 1. **Urgent Party Triage (`<= 40%` HP or downed ally with Revitalize):** saves critically
//!    injured allies before spending a round on buffs.
//! 2. **Proactive Party Buffs (engage + pre-expiry refresh):** casts highest-tier Valor, Battle
//!    Meditation, Force Barrier, Energy Resistance, Force Aura/Shield/Armor, Force Speed,
//!    Force Enlightenment, Inspire Followers, or Force Resistance without double-casting active
//!    buff families.
//! 3. **Reactive Party Heals (`<= 65%` HP) & Dark Self-Sustain:** Cure / Heal / Master Heal,
//!    plus Drain Life / Death Field when a Dark-leaning caster (or caster without Heal) is hurt
//!    and faces an organic, non-Force-immune foe.
//! 4. **Sustained Mid-Range CC & Offensive Force Powers (`7..=14 m`):** Destroy/Disable/Stun
//!    Droid vs. droids (never wasting organic-only powers on droids), Stasis / Insanity / Wave /
//!    Plague / Scream / Lightning / Storm / Kill / Push vs. organics, plus Drain Force when low
//!    on FP.
//! 5. **Clean Fallbacks:** basic weapon attack ONLY when out of affordable powers or target is
//!    Force-immune; non-Force companions on `13` gracefully preserve Grenadier / Ranged support;
//!    styles `9`, `11`, `12` defer untouched.

use std::collections::HashMap;

use tsl_rules::stats::{can_cast_as_class, has_spell};
use tsl_rules::tables::is_jedi;
use tsl_rules::{Answer, Left, Need, World};

use crate::INVALID;
use crate::talent::{TalentFacts, power_affordable};

// ============================================================================
// 1. Verified Retail KOTOR II AI Style & Spell ID Constants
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

/// Default standard party heal threshold (`<= 65%` max HP).
pub const DEFAULT_HEAL_HP_RATIO: f32 = 0.65;
/// Default emergency party heal threshold (`<= 40%` max HP; preempts non-critical buffs).
pub const DEFAULT_URGENT_HEAL_HP_RATIO: f32 = 0.40;
/// Default proactive buff refresh window before expiry (seconds).
pub const DEFAULT_BUFF_REFRESH_LEAD_S: f32 = 4.0;
/// Default minimum safe Consular caster stand-off distance (meters).
pub const DEFAULT_CASTER_MIN_STANDOFF_M: f32 = 7.0;
/// Default ideal Consular caster stand-off distance (meters).
pub const DEFAULT_CASTER_IDEAL_STANDOFF_M: f32 = 10.5;
/// Default maximum Consular Force casting engagement distance (meters).
pub const DEFAULT_CASTER_MAX_RANGE_M: f32 = 14.0;
/// Alignment threshold (`0..=100`, 50 = neutral) at or below which a caster prefers Dark sustain.
pub const DARK_LEANING_ALIGNMENT_MAX: i32 = 45;

/// Verified retail KOTOR II `data/2DA.bif -> spells.2da` row IDs for active combat Force powers.
pub mod spell_id {
    // --- Party & Caster Buffs ---
    pub const FORCE_ENLIGHTENMENT: i32 = 180;

    pub const FORCE_VALOR: i32 = 22;
    pub const KNIGHT_VALOR: i32 = 33;
    pub const MASTER_VALOR: i32 = 36;

    pub const BATTLE_MEDITATION: i32 = 138;
    pub const IMPROVED_BATTLE_MEDITATION: i32 = 139;
    pub const MASTER_BATTLE_MEDITATION: i32 = 140;

    pub const FORCE_BARRIER: i32 = 135;
    pub const IMPROVED_FORCE_BARRIER: i32 = 136;
    pub const MASTER_FORCE_BARRIER: i32 = 137;

    pub const ENERGY_RESISTANCE: i32 = 42;
    pub const IMPROVED_ENERGY_RESISTANCE: i32 = 40;
    pub const MASTER_ENERGY_RESISTANCE: i32 = 133;

    pub const FORCE_AURA: i32 = 18;
    pub const FORCE_SHIELD: i32 = 24;
    pub const FORCE_ARMOR: i32 = 17;

    pub const BURST_OF_SPEED: i32 = 8;
    pub const KNIGHT_SPEED: i32 = 34;
    pub const MASTER_SPEED: i32 = 37;

    pub const FORCE_RESISTANCE: i32 = 41;
    pub const FORCE_IMMUNITY: i32 = 20;

    pub const INSPIRE_FOLLOWERS_1: i32 = 167;
    pub const INSPIRE_FOLLOWERS_2: i32 = 168;
    pub const INSPIRE_FOLLOWERS_3: i32 = 169;
    pub const INSPIRE_FOLLOWERS_4: i32 = 170;
    pub const INSPIRE_FOLLOWERS_5: i32 = 171;
    pub const INSPIRE_FOLLOWERS_6: i32 = 172;

    // --- Heals, Revives & Self-Sustain ---
    pub const CURE: i32 = 10;
    pub const HEAL: i32 = 28;
    pub const MASTER_HEAL: i32 = 134;

    pub const REVITALIZE: i32 = 173;
    pub const IMPROVED_REVITALIZE: i32 = 174;
    pub const MASTER_REVITALIZE: i32 = 175;

    pub const DRAIN_LIFE: i32 = 15;
    pub const DEATH_FIELD: i32 = 11;

    // --- Crowd Control ---
    pub const STUN: i32 = 46;
    pub const STASIS: i32 = 29;
    pub const STASIS_FIELD: i32 = 44;

    pub const FEAR: i32 = 16;
    pub const HORROR: i32 = 30;
    pub const INSANITY: i32 = 31;

    pub const FORCE_PUSH: i32 = 23;
    pub const FORCE_WHIRLWIND: i32 = 27;
    pub const FORCE_WAVE: i32 = 26;

    // --- Debuffs, Breach & FP Siphon ---
    pub const SLOW: i32 = 45;
    pub const AFFLICTION: i32 = 7;
    pub const PLAGUE: i32 = 38;

    pub const FORCE_SUPPRESSION: i32 = 48;
    pub const FORCE_BREACH: i32 = 19;

    pub const DRAIN_FORCE: i32 = 153;
    pub const IMPROVED_DRAIN_FORCE: i32 = 154;
    pub const MASTER_DRAIN_FORCE: i32 = 155;

    // --- Direct Offensive Force Powers ---
    pub const WOUND: i32 = 50;
    pub const CHOKE: i32 = 9;
    pub const KILL: i32 = 32;
    pub const FORCE_CRUSH: i32 = 177;

    pub const SHOCK: i32 = 43;
    pub const FORCE_LIGHTNING: i32 = 35;
    pub const FORCE_STORM: i32 = 25;

    pub const FORCE_SCREAM: i32 = 159;
    pub const IMPROVED_FORCE_SCREAM: i32 = 160;
    pub const MASTER_FORCE_SCREAM: i32 = 161;

    pub const THROW_LIGHTSABER: i32 = 49;
    pub const ADV_THROW_LIGHTSABER: i32 = 4;

    // --- Anti-Droid Powers ---
    pub const STUN_DROID: i32 = 47;
    pub const DISABLE_DROID: i32 = 12;
    pub const DESTROY_DROID: i32 = 13;
    pub const DROID_TRICK: i32 = 201;
    pub const DROID_CONFUSION: i32 = 269;
}

/// Decoded retail KOTOR II party companion AI style (`AISTATE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartyAiStyle {
    /// `9` (`0x09`): Aggressive melee/default attack script.
    Aggressive,
    /// `11` (`0x0b`): Ranged blaster/marksman script.
    Ranged,
    /// `12` (`0x0c`): Stationary hold-ground script.
    Stationary,
    /// `13` (`0x0d`): Live `Jedi Support` / Grenadier script.
    JediSupport,
    /// Any other / legacy / custom style value.
    Other(u16),
}

impl PartyAiStyle {
    /// Decodes a raw KOTOR II creature `ai_state` / `PT_AISTATE` value.
    #[inline]
    #[must_use]
    pub const fn from_ai_state(state: u16) -> Self {
        match state {
            NPC_AISTYLE_PARTY_AGGRESSIVE => Self::Aggressive,
            NPC_AISTYLE_PARTY_RANGED => Self::Ranged,
            NPC_AISTYLE_PARTY_STATIONARY => Self::Stationary,
            NPC_AISTYLE_PARTY_SUPPORT => Self::JediSupport,
            other => Self::Other(other),
        }
    }

    /// Returns `true` only for live `Jedi Support` (`13` / `0x0d`).
    #[inline]
    #[must_use]
    pub const fn is_jedi_support(self) -> bool {
        matches!(self, Self::JediSupport)
    }
}

/// Returns `true` when raw `ai_state` is live `Jedi Support` (`13` / `0x0d`).
#[inline]
#[must_use]
pub const fn is_jedi_support_style(ai_state: u16) -> bool {
    ai_state == NPC_AISTYLE_PARTY_SUPPORT
}

/// Non-overlapping buff family used to prevent double-casting active buffs and to trigger
/// pre-expiry refresh cleanly across upgrade tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BuffFamily {
    Valor = 0,
    BattleMeditation = 1,
    ForceBarrier = 2,
    EnergyResistance = 3,
    ForceAura = 4,
    ForceSpeed = 5,
    InspireFollowers = 6,
    ForceResistance = 7,
}

impl BuffFamily {
    /// Maps a KOTOR II `spells.2da` buff spell ID to its buff family.
    /// Note: `FORCE_ENLIGHTENMENT (180)` covers `Valor` + `ForceAura` + `ForceSpeed` at once and
    /// is handled explicitly by [`spell_covered_buff_families`].
    #[must_use]
    pub const fn from_spell_id(spell: i32) -> Option<Self> {
        use spell_id::*;
        match spell {
            FORCE_VALOR | KNIGHT_VALOR | MASTER_VALOR => Some(Self::Valor),
            BATTLE_MEDITATION | IMPROVED_BATTLE_MEDITATION | MASTER_BATTLE_MEDITATION => {
                Some(Self::BattleMeditation)
            }
            FORCE_BARRIER | IMPROVED_FORCE_BARRIER | MASTER_FORCE_BARRIER => {
                Some(Self::ForceBarrier)
            }
            ENERGY_RESISTANCE | IMPROVED_ENERGY_RESISTANCE | MASTER_ENERGY_RESISTANCE => {
                Some(Self::EnergyResistance)
            }
            FORCE_AURA | FORCE_SHIELD | FORCE_ARMOR => Some(Self::ForceAura),
            BURST_OF_SPEED | KNIGHT_SPEED | MASTER_SPEED => Some(Self::ForceSpeed),
            INSPIRE_FOLLOWERS_1..=INSPIRE_FOLLOWERS_6 => Some(Self::InspireFollowers),
            FORCE_RESISTANCE | FORCE_IMMUNITY => Some(Self::ForceResistance),
            _ => None,
        }
    }

    /// Returns all buff families refreshed when casting `spell` (1 for normal buffs, 3 for
    /// `Force Enlightenment (180)`).
    #[must_use]
    pub const fn covered_by_spell(spell: i32) -> &'static [Self] {
        if spell == spell_id::FORCE_ENLIGHTENMENT {
            return &[Self::Valor, Self::ForceAura, Self::ForceSpeed];
        }
        match Self::from_spell_id(spell) {
            Some(Self::Valor) => &[Self::Valor],
            Some(Self::BattleMeditation) => &[Self::BattleMeditation],
            Some(Self::ForceBarrier) => &[Self::ForceBarrier],
            Some(Self::EnergyResistance) => &[Self::EnergyResistance],
            Some(Self::ForceAura) => &[Self::ForceAura],
            Some(Self::ForceSpeed) => &[Self::ForceSpeed],
            Some(Self::InspireFollowers) => &[Self::InspireFollowers],
            Some(Self::ForceResistance) => &[Self::ForceResistance],
            None => &[],
        }
    }
}

/// Returns `true` for pure passive, dialog-only, or non-combat `spells.2da` IDs that must NEVER
/// be selected as active combat Force casts.
#[must_use]
pub const fn is_excluded_non_combat_power(spell: i32) -> bool {
    matches!(
        spell,
        6 | 14 | 156..=158 | 162 | 163 | 176 | 178 | 179 | 270..=273
    )
}

/// Returns `true` when `spell` is an active combat Force power recognized by Consular support AI.
#[must_use]
pub const fn is_combat_force_power(spell: i32) -> bool {
    use spell_id::*;
    if is_excluded_non_combat_power(spell) {
        return false;
    }
    matches!(
        spell,
        FORCE_ENLIGHTENMENT
            | FORCE_VALOR
            | KNIGHT_VALOR
            | MASTER_VALOR
            | BATTLE_MEDITATION
            | IMPROVED_BATTLE_MEDITATION
            | MASTER_BATTLE_MEDITATION
            | FORCE_BARRIER
            | IMPROVED_FORCE_BARRIER
            | MASTER_FORCE_BARRIER
            | ENERGY_RESISTANCE
            | IMPROVED_ENERGY_RESISTANCE
            | MASTER_ENERGY_RESISTANCE
            | FORCE_AURA
            | FORCE_SHIELD
            | FORCE_ARMOR
            | BURST_OF_SPEED
            | KNIGHT_SPEED
            | MASTER_SPEED
            | FORCE_RESISTANCE
            | FORCE_IMMUNITY
            | INSPIRE_FOLLOWERS_1..=INSPIRE_FOLLOWERS_6
            | CURE
            | HEAL
            | MASTER_HEAL
            | REVITALIZE
            | IMPROVED_REVITALIZE
            | MASTER_REVITALIZE
            | DRAIN_LIFE
            | DEATH_FIELD
            | STUN
            | STASIS
            | STASIS_FIELD
            | FEAR
            | HORROR
            | INSANITY
            | FORCE_PUSH
            | FORCE_WHIRLWIND
            | FORCE_WAVE
            | SLOW
            | AFFLICTION
            | PLAGUE
            | FORCE_SUPPRESSION
            | FORCE_BREACH
            | DRAIN_FORCE
            | IMPROVED_DRAIN_FORCE
            | MASTER_DRAIN_FORCE
            | WOUND
            | CHOKE
            | KILL
            | FORCE_CRUSH
            | SHOCK
            | FORCE_LIGHTNING
            | FORCE_STORM
            | FORCE_SCREAM
            | IMPROVED_FORCE_SCREAM
            | MASTER_FORCE_SCREAM
            | THROW_LIGHTSABER
            | ADV_THROW_LIGHTSABER
            | STUN_DROID
            | DISABLE_DROID
            | DESTROY_DROID
            | DROID_TRICK
            | DROID_CONFUSION
    )
}

/// Returns `true` when `spell` can affect a droid target in KOTOR II (`Destroy/Disable/Stun Droid`,
/// `Shock/Lightning/Storm`, `Push/Whirlwind/Wave`, `Force Scream`, `Force Crush`, `Throw Saber`,
/// `Force Suppression/Breach`). Organic-only powers (Stasis, Insanity, Plague, Wound/Choke/Kill,
/// Drain Life/Death Field, Drain Force) return `false`.
#[must_use]
pub const fn force_power_affects_droid(spell: i32) -> bool {
    use spell_id::*;
    matches!(
        spell,
        STUN_DROID
            | DISABLE_DROID
            | DESTROY_DROID
            | DROID_TRICK
            | DROID_CONFUSION
            | SHOCK
            | FORCE_LIGHTNING
            | FORCE_STORM
            | FORCE_PUSH
            | FORCE_WHIRLWIND
            | FORCE_WAVE
            | FORCE_SCREAM
            | IMPROVED_FORCE_SCREAM
            | MASTER_FORCE_SCREAM
            | FORCE_CRUSH
            | THROW_LIGHTSABER
            | ADV_THROW_LIGHTSABER
            | FORCE_SUPPRESSION
            | FORCE_BREACH
    )
}

/// Returns `true` when `spell` affects organic targets (`Destroy/Disable/Stun/Trick Droid` return `false`).
#[must_use]
pub const fn force_power_affects_organic(spell: i32) -> bool {
    use spell_id::*;
    !matches!(
        spell,
        STUN_DROID | DISABLE_DROID | DESTROY_DROID | DROID_TRICK | DROID_CONFUSION
    )
}

// ============================================================================
// 2. Classic Consular Priority Tables
// ============================================================================

/// Proactive party/caster buff order (highest tier first within each family).
pub const BUFF_PRIORITY_SPELLS: &[i32] = &[
    spell_id::FORCE_ENLIGHTENMENT,
    spell_id::MASTER_VALOR,
    spell_id::KNIGHT_VALOR,
    spell_id::FORCE_VALOR,
    spell_id::MASTER_BATTLE_MEDITATION,
    spell_id::IMPROVED_BATTLE_MEDITATION,
    spell_id::BATTLE_MEDITATION,
    spell_id::MASTER_FORCE_BARRIER,
    spell_id::IMPROVED_FORCE_BARRIER,
    spell_id::FORCE_BARRIER,
    spell_id::MASTER_ENERGY_RESISTANCE,
    spell_id::IMPROVED_ENERGY_RESISTANCE,
    spell_id::ENERGY_RESISTANCE,
    spell_id::FORCE_ARMOR,
    spell_id::FORCE_SHIELD,
    spell_id::FORCE_AURA,
    spell_id::MASTER_SPEED,
    spell_id::KNIGHT_SPEED,
    spell_id::BURST_OF_SPEED,
    spell_id::INSPIRE_FOLLOWERS_6,
    spell_id::INSPIRE_FOLLOWERS_5,
    spell_id::INSPIRE_FOLLOWERS_4,
    spell_id::INSPIRE_FOLLOWERS_3,
    spell_id::INSPIRE_FOLLOWERS_2,
    spell_id::INSPIRE_FOLLOWERS_1,
    spell_id::FORCE_IMMUNITY,
    spell_id::FORCE_RESISTANCE,
];

/// Reactive party heal order (highest tier first).
pub const PARTY_HEAL_SPELLS: &[i32] = &[
    spell_id::MASTER_HEAL,
    spell_id::HEAL,
    spell_id::CURE,
];

/// Fallen ally revive order (highest tier first).
pub const REVIVE_SPELLS: &[i32] = &[
    spell_id::MASTER_REVITALIZE,
    spell_id::IMPROVED_REVITALIZE,
    spell_id::REVITALIZE,
];

/// Dark-side vitality siphon self-sustain order.
pub const SELF_DRAIN_HEAL_SPELLS: &[i32] = &[
    spell_id::DEATH_FIELD,
    spell_id::DRAIN_LIFE,
];

/// FP replenishment siphon order when caster is low on Force Points.
pub const FP_SIPHON_SPELLS: &[i32] = &[
    spell_id::MASTER_DRAIN_FORCE,
    spell_id::IMPROVED_DRAIN_FORCE,
    spell_id::DRAIN_FORCE,
];

/// Anti-droid priority order (dedicated ion/droid powers first, then universal/energy powers).
pub const ANTI_DROID_SPELLS: &[i32] = &[
    spell_id::DESTROY_DROID,
    spell_id::DISABLE_DROID,
    spell_id::STUN_DROID,
    spell_id::DROID_CONFUSION,
    spell_id::DROID_TRICK,
    spell_id::FORCE_STORM,
    spell_id::FORCE_LIGHTNING,
    spell_id::FORCE_WAVE,
    spell_id::FORCE_WHIRLWIND,
    spell_id::SHOCK,
    spell_id::FORCE_PUSH,
    spell_id::MASTER_FORCE_SCREAM,
    spell_id::IMPROVED_FORCE_SCREAM,
    spell_id::FORCE_SCREAM,
    spell_id::FORCE_CRUSH,
    spell_id::ADV_THROW_LIGHTSABER,
    spell_id::THROW_LIGHTSABER,
];

/// Organic crowd-control opener priority (AoE CC first, then single-target locks).
pub const ORGANIC_CC_SPELLS: &[i32] = &[
    spell_id::STASIS_FIELD,
    spell_id::INSANITY,
    spell_id::FORCE_WAVE,
    spell_id::STASIS,
    spell_id::HORROR,
    spell_id::FORCE_WHIRLWIND,
    spell_id::STUN,
    spell_id::FEAR,
    spell_id::FORCE_PUSH,
];

/// Organic debuff & strip priority.
pub const ORGANIC_DEBUFF_SPELLS: &[i32] = &[
    spell_id::PLAGUE,
    spell_id::AFFLICTION,
    spell_id::SLOW,
    spell_id::MASTER_FORCE_SCREAM,
    spell_id::IMPROVED_FORCE_SCREAM,
    spell_id::FORCE_SCREAM,
];

/// Force buff strip priority when hostile target has active Force protections.
pub const FORCE_BREACH_SPELLS: &[i32] = &[
    spell_id::FORCE_BREACH,
    spell_id::FORCE_SUPPRESSION,
];

/// Organic multi-target offensive burst priority (`>= 2` hostile foes).
pub const ORGANIC_AOE_OFFENSE_SPELLS: &[i32] = &[
    spell_id::FORCE_STORM,
    spell_id::FORCE_WAVE,
    spell_id::FORCE_LIGHTNING,
    spell_id::MASTER_FORCE_SCREAM,
    spell_id::IMPROVED_FORCE_SCREAM,
    spell_id::FORCE_SCREAM,
    spell_id::DEATH_FIELD,
    spell_id::STASIS_FIELD,
    spell_id::INSANITY,
];

/// Organic sustained single-target offensive priority.
pub const ORGANIC_SINGLE_OFFENSE_SPELLS: &[i32] = &[
    spell_id::FORCE_CRUSH,
    spell_id::FORCE_STORM,
    spell_id::FORCE_LIGHTNING,
    spell_id::KILL,
    spell_id::FORCE_WAVE,
    spell_id::MASTER_FORCE_SCREAM,
    spell_id::IMPROVED_FORCE_SCREAM,
    spell_id::FORCE_SCREAM,
    spell_id::CHOKE,
    spell_id::DEATH_FIELD,
    spell_id::DRAIN_LIFE,
    spell_id::SHOCK,
    spell_id::WOUND,
    spell_id::FORCE_WHIRLWIND,
    spell_id::FORCE_PUSH,
    spell_id::PLAGUE,
    spell_id::AFFLICTION,
    spell_id::SLOW,
    spell_id::STASIS_FIELD,
    spell_id::INSANITY,
    spell_id::STASIS,
    spell_id::HORROR,
    spell_id::STUN,
    spell_id::FEAR,
    spell_id::ADV_THROW_LIGHTSABER,
    spell_id::THROW_LIGHTSABER,
];

// ============================================================================
// 3. Classic Decision Types & Configuration
// ============================================================================

/// Tuning parameters for Classic `Jedi Support` (`AISTATE = 13`) tactical evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicSupportConfig {
    /// Standard party heal HP threshold (`0.0..=1.0`, default `0.65`).
    pub heal_hp_ratio: f32,
    /// Urgent emergency heal HP threshold (`0.0..=1.0`, default `0.40`; preempts buffs).
    pub urgent_heal_hp_ratio: f32,
    /// Refresh an active buff family once its remaining duration is `<=` this lead (default `4.0 s`).
    pub buff_refresh_lead_s: f32,
    /// Minimum safe caster distance from melee enemies (default `7.0 m`).
    pub min_standoff_m: f32,
    /// Ideal mid-range casting distance (default `10.5 m`).
    pub ideal_standoff_m: f32,
    /// Maximum Force power engagement distance (default `14.0 m`).
    pub max_cast_range_m: f32,
    /// FP ratio (`<= 0.30`) at which the caster tries `Drain Force` to replenish FP.
    pub low_fp_siphon_ratio: f32,
}

impl Default for ClassicSupportConfig {
    fn default() -> Self {
        Self {
            heal_hp_ratio: DEFAULT_HEAL_HP_RATIO,
            urgent_heal_hp_ratio: DEFAULT_URGENT_HEAL_HP_RATIO,
            buff_refresh_lead_s: DEFAULT_BUFF_REFRESH_LEAD_S,
            min_standoff_m: DEFAULT_CASTER_MIN_STANDOFF_M,
            ideal_standoff_m: DEFAULT_CASTER_IDEAL_STANDOFF_M,
            max_cast_range_m: DEFAULT_CASTER_MAX_RANGE_M,
            low_fp_siphon_ratio: 0.30,
        }
    }
}

/// Party ally health snapshot supplied to Classic `Jedi Support` evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicAllyHealth {
    pub object_id: u32,
    pub hp: i32,
    pub max_hp: i32,
    pub is_leader: bool,
    pub conscious: bool,
}

impl ClassicAllyHealth {
    /// Safe clamped HP fraction (`0.0..=1.0`), returning `1.0` when `max_hp <= 0`.
    #[inline]
    #[must_use]
    pub fn hp_ratio(self) -> f32 {
        if self.max_hp <= 0 {
            return 1.0;
        }
        (self.hp.max(0) as f32 / self.max_hp as f32).clamp(0.0, 1.0)
    }
}

/// Hostile target snapshot supplied to Classic `Jedi Support` evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicHostileTarget {
    pub object_id: u32,
    pub distance_m: f32,
    pub is_droid: bool,
    pub force_immune: bool,
    pub crowd_controlled: bool,
    pub debuffed: bool,
    pub has_force_buffs: bool,
    /// Number of live hostile enemies clustered near this target (including itself; `>= 1`).
    pub nearby_hostile_count: u8,
}

/// Encounter snapshot passed into [`choose_jedi_support_action`].
#[derive(Clone, Debug)]
pub struct ClassicSupportContext {
    /// Creature's live KOTOR II `ai_state` (`13` = `Jedi Support`, `9` = `Aggressive`, etc.).
    pub ai_style: u16,
    /// Party allies including Exile and the caster themselves.
    pub allies: Vec<ClassicAllyHealth>,
    /// Primary hostile combat target (if any live seen hostile exists).
    pub target: Option<ClassicHostileTarget>,
    /// Optional remaining durations (seconds) of active buffs by [`BuffFamily`] for proactive
    /// pre-expiry refresh. Any buff also present in the `World` creature effect list without an
    /// entry here is treated as active and fresh (`> buff_refresh_lead_s`).
    pub active_buff_remaining_s: HashMap<BuffFamily, f32>,
    /// Tuning thresholds.
    pub config: ClassicSupportConfig,
}

impl ClassicSupportContext {
    /// Creates a `Jedi Support` (`13`) context with default thresholds.
    #[must_use]
    pub fn jedi_support(
        allies: Vec<ClassicAllyHealth>,
        target: Option<ClassicHostileTarget>,
    ) -> Self {
        Self {
            ai_style: NPC_AISTYLE_PARTY_SUPPORT,
            allies,
            target,
            active_buff_remaining_s: HashMap::new(),
            config: ClassicSupportConfig::default(),
        }
    }
}

/// High-level category for a chosen Classic `Jedi Support` Force cast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassicCastReason {
    UrgentPartyHeal,
    ReviveFallenAlly,
    ProactivePartyBuff,
    ReactivePartyHeal,
    DarkSelfSustain,
    LowFpSiphon,
    AntiDroidPower,
    ForceBreachStrip,
    CrowdControl,
    Debuff,
    OffensiveForce,
}

/// Action chosen by Classic `Jedi Support` AI over `tsl_rules::World + TalentFacts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClassicSupportAction {
    /// Cast a known, affordable, non-armor-blocked Force power (`spells.2da` row `spell_id`)
    /// on `target_id` using class slot `class_slot` (`0xfe` for spell-like ability).
    CastForcePower {
        spell_id: i32,
        target_id: u32,
        class_slot: u8,
        reason: ClassicCastReason,
    },
    /// Hold or reposition into safe mid-range caster stand-off (`7..=14 m`) instead of rushing melee.
    RepositionToMidRange {
        target_id: u32,
        desired_distance_m: f32,
    },
    /// Non-Force companion using `AISTATE = 13` (Grenadier / Ranged support): preserve item/grenade
    /// support or ranged fire rather than breaking non-Force companions.
    NonForceGrenadierSupport {
        target_id: u32,
        item_spell_id: Option<i32>,
        item_object_id: u32,
        item_property: i32,
    },
    /// Clean weapon fallback ONLY when out of affordable powers or primary target is Force-immune.
    FallbackWeaponAttack {
        target_id: u32,
    },
    /// `ai_style != 13` (`9` Aggressive, `11` Ranged, `12` Stationary, etc.): leave existing
    /// Classic AI behavior 100% unchanged.
    DeferToStyle(PartyAiStyle),
    /// No valid hostile target or caster is dead / incapacitated.
    Idle,
}

// ============================================================================
// 4. Classic World + TalentFacts Solver
// ============================================================================

/// Known castable Force power candidate extracted from `World`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KnownPower {
    spell_id: i32,
    class_slot: u8,
    affordable: bool,
}

/// Collects all known combat Force powers on `caster`, checking armor restrictions, exclusion
/// flags, class castability, and exact `power_affordable` (including Force Body HP/FP split).
fn collect_known_combat_powers<W: World + TalentFacts + ?Sized>(
    w: &W,
    s: W::Stats,
    caster: W::Creature,
) -> Answer<Vec<KnownPower>> {
    let flags = w.talent_flags(caster);
    let can_use_spells = (flags & 8) == 8;
    if !can_use_spells {
        return Ok(Vec::new());
    }

    let mut by_spell: HashMap<i32, KnownPower> = HashMap::new();

    // 1. Class-known Force powers across all Jedi class slots.
    for slot in 0..w.class_count(s) {
        if !is_jedi(w.slot_class(s, slot) as i32) {
            continue;
        }
        let count = w.known_count(s, slot, 0);
        for i in 0..count {
            let id = w.known(s, slot, 0, i);
            if !is_combat_force_power(id) {
                continue;
            }
            let Some(spell) = w.spell(id) else { continue };
            if w.spell_restricted_by_armor(caster, spell)?
                || !w.talent_included(s, crate::talent::SPELL, id, 0)?
                || !has_spell(w, s, 0, id, true)?
                || !can_cast_as_class(w, s, id, slot)?
            {
                continue;
            }
            let affordable = power_affordable(w, s, caster, spell)?;
            by_spell
                .entry(id)
                .and_modify(|e| e.affordable |= affordable)
                .or_insert(KnownPower {
                    spell_id: id,
                    class_slot: slot,
                    affordable,
                });
        }
    }

    // 2. Ready spell-like Force abilities (class 0xfe).
    if let Some(sl_count) = w.spell_like_count(s) {
        for i in 0..sl_count.max(0) as usize {
            let entry = w.spell_like(s, i);
            if entry.ready == 0 || !is_combat_force_power(entry.spell) {
                continue;
            }
            if w.spell(entry.spell).is_none() {
                continue;
            }
            if !w.talent_included(s, crate::talent::SPELL, entry.spell, 0)? {
                continue;
            }
            by_spell
                .entry(entry.spell)
                .and_modify(|e| e.affordable = true)
                .or_insert(KnownPower {
                    spell_id: entry.spell,
                    class_slot: crate::talent::CLASS_SPELL_LIKE,
                    affordable: true,
                });
        }
    }

    Ok(by_spell.into_values().collect())
}

/// Checks whether a creature knows ANY combat Force power (ignoring current FP / armor block)
/// so we distinguish a Force caster temporarily low on FP from a non-Force Grenadier on style `13`.
fn has_any_known_combat_force_power<W: World + TalentFacts + ?Sized>(
    w: &W,
    s: W::Stats,
) -> bool {
    for slot in 0..w.class_count(s) {
        if !is_jedi(w.slot_class(s, slot) as i32) {
            continue;
        }
        let count = w.known_count(s, slot, 0);
        for i in 0..count {
            if is_combat_force_power(w.known(s, slot, 0, i)) {
                return true;
            }
        }
    }
    if let Some(sl_count) = w.spell_like_count(s) {
        for i in 0..sl_count.max(0) as usize {
            if is_combat_force_power(w.spell_like(s, i).spell) {
                return true;
            }
        }
    }
    false
}

/// Collects active buff families currently present in `caster`'s live `World` effect list.
fn active_buff_families_from_effects<W: World + ?Sized>(
    w: &W,
    caster: W::Creature,
) -> HashMap<BuffFamily, bool> {
    let mut active = HashMap::new();
    let count = w.effect_count(caster).max(0) as usize;
    for i in 0..count {
        let eff = w.effect(caster, i);
        let spell = w.effect_spell(eff);
        for &fam in BuffFamily::covered_by_spell(spell) {
            active.insert(fam, true);
        }
    }
    active
}

/// Returns `true` when `family` is active and has MORE remaining time than `refresh_lead_s`.
fn is_buff_family_fresh(
    family: BuffFamily,
    effect_active: &HashMap<BuffFamily, bool>,
    ctx_timers: &HashMap<BuffFamily, f32>,
    refresh_lead_s: f32,
) -> bool {
    let lead = if refresh_lead_s.is_finite() && refresh_lead_s >= 0.0 {
        refresh_lead_s
    } else {
        DEFAULT_BUFF_REFRESH_LEAD_S
    };
    if let Some(&rem) = ctx_timers.get(&family) {
        return rem.is_finite() && rem > lead;
    }
    effect_active.get(&family).copied().unwrap_or(false)
}

/// Returns the first affordable known power matching `priority_list`.
fn first_affordable(known: &[KnownPower], priority_list: &[i32]) -> Option<KnownPower> {
    for &wanted in priority_list {
        if let Some(&kp) = known.iter().find(|k| k.spell_id == wanted && k.affordable) {
            return Some(kp);
        }
    }
    None
}

/// Returns the most critically injured conscious ally at or below `threshold_ratio` (ties favor
/// the party leader / Exile first, then lowest `object_id`).
fn most_injured_conscious_ally(
    allies: &[ClassicAllyHealth],
    threshold_ratio: f32,
) -> Option<ClassicAllyHealth> {
    let thr = if threshold_ratio.is_finite() {
        threshold_ratio.clamp(0.0, 1.0)
    } else {
        DEFAULT_HEAL_HP_RATIO
    };
    allies
        .iter()
        .copied()
        .filter(|a| a.conscious && a.hp > 0 && a.max_hp > 0 && a.hp_ratio() <= thr)
        .min_by(|a, b| {
            a.hp_ratio()
                .total_cmp(&b.hp_ratio())
                .then_with(|| b.is_leader.cmp(&a.is_leader))
                .then_with(|| a.object_id.cmp(&b.object_id))
        })
}

/// Evaluates Classic KOTOR II `Jedi Support` (`AISTATE = 13 / 0x0d`) over `tsl_rules::World + TalentFacts`.
///
/// - Leaves styles `9` (`Aggressive`), `11` (`Ranged`), `12` (`Stationary`), and deprecated `4`
///   untouched via [`ClassicSupportAction::DeferToStyle`].
/// - Preserves non-Force Grenadier / Ranged support companions on style `13` via
///   [`ClassicSupportAction::NonForceGrenadierSupport`].
/// - Drives Force-using Consulars through Urgent Heal -> Proactive Buffs (with pre-expiry refresh
///   and zero double-cast) -> Reactive Heal / Dark Self-Sustain -> Mid-Range CC & Offensive Force
///   Powers -> clean weapon fallback ONLY when out of affordable powers or target is Force-immune.
pub fn choose_jedi_support_action<W: World + TalentFacts + ?Sized>(
    w: &W,
    caster: W::Creature,
    ctx: &ClassicSupportContext,
) -> Answer<ClassicSupportAction> {
    let style = PartyAiStyle::from_ai_state(ctx.ai_style);
    if !style.is_jedi_support() {
        return Ok(ClassicSupportAction::DeferToStyle(style));
    }

    let s = w.creature_stats(caster).need()?;
    w.lists_readable(s)?;
    let flags = w.talent_flags(caster);
    let dead_or_down = (flags & 6 != 6 && w.dead(caster)?)
        || (w.party_member(caster) != 0 && w.current_hit_points(caster)? <= 0);
    if dead_or_down {
        return Ok(ClassicSupportAction::Idle);
    }

    let caster_id = w.creature_id(caster);
    let has_force_kit = has_any_known_combat_force_power(w, s);

    // Non-Force companions assigned to style 13 (Grenadier / Support): gracefully preserve
    // grenade/item support + ranged attack fallback instead of treating them as broken Jedi!
    if !has_force_kit {
        let Some(target) = ctx.target else {
            return Ok(ClassicSupportAction::Idle);
        };
        let item_cast = match w.equipped_casts(caster) {
            Ok(list) if !list.is_empty() => Some(list[0]),
            Ok(_) | Err(Left) => match w.repository_casts(caster) {
                Ok(list) if !list.is_empty() => Some(list[0]),
                Ok(_) | Err(Left) => None,
            },
        };
        return Ok(match item_cast {
            Some(prop) => ClassicSupportAction::NonForceGrenadierSupport {
                target_id: target.object_id,
                item_spell_id: Some(i32::from(prop.spell)),
                item_object_id: prop.item,
                item_property: prop.property,
            },
            None => ClassicSupportAction::NonForceGrenadierSupport {
                target_id: target.object_id,
                item_spell_id: None,
                item_object_id: INVALID,
                item_property: -1,
            },
        });
    }

    let known = collect_known_combat_powers(w, s, caster)?;
    let effect_active = active_buff_families_from_effects(w, caster);

    // --- Priority 0: Urgent Lifesave Heal (<= 40% HP) or Downed Ally Revitalize ---
    let caster_hp = w.current_hit_points(caster)? as i32;
    let caster_max_hp = i32::from(w.base_max_hit_points(caster)).max(caster_hp).max(1);
    let caster_hp_ratio = (caster_hp.max(0) as f32 / caster_max_hp as f32).clamp(0.0, 1.0);

    let urgent_target = most_injured_conscious_ally(&ctx.allies, ctx.config.urgent_heal_hp_ratio)
        .map(|a| a.object_id)
        .or_else(|| {
            (caster_hp > 0 && caster_hp_ratio <= ctx.config.urgent_heal_hp_ratio)
                .then_some(caster_id)
        });
    if let Some(urgent_id) = urgent_target
        && let Some(heal) = first_affordable(&known, PARTY_HEAL_SPELLS)
    {
        return Ok(ClassicSupportAction::CastForcePower {
            spell_id: heal.spell_id,
            target_id: urgent_id,
            class_slot: heal.class_slot,
            reason: ClassicCastReason::UrgentPartyHeal,
        });
    }
    if let Some(fallen) = ctx
        .allies
        .iter()
        .copied()
        .find(|a| !a.conscious && a.object_id != caster_id)
        && let Some(revive) = first_affordable(&known, REVIVE_SPELLS)
    {
        return Ok(ClassicSupportAction::CastForcePower {
            spell_id: revive.spell_id,
            target_id: fallen.object_id,
            class_slot: revive.class_slot,
            reason: ClassicCastReason::ReviveFallenAlly,
        });
    }

    // --- Priority 1: Proactive Party Buffs (Combat Engage + Refresh Before Expiry) ---
    // Only proactively buff when engaged (a hostile target exists) or already refreshing in combat.
    if ctx.target.is_some() {
        for &buff_spell in BUFF_PRIORITY_SPELLS {
            let Some(&kp) = known
                .iter()
                .find(|k| k.spell_id == buff_spell && k.affordable)
            else {
                continue;
            };
            let families = BuffFamily::covered_by_spell(buff_spell);
            let needs_cast = families.iter().any(|&fam| {
                !is_buff_family_fresh(
                    fam,
                    &effect_active,
                    &ctx.active_buff_remaining_s,
                    ctx.config.buff_refresh_lead_s,
                )
            });
            if needs_cast {
                return Ok(ClassicSupportAction::CastForcePower {
                    spell_id: kp.spell_id,
                    target_id: caster_id,
                    class_slot: kp.class_slot,
                    reason: ClassicCastReason::ProactivePartyBuff,
                });
            }
        }
    }

    // --- Priority 2: Reactive Party Heals (<= 65% HP) & Dark Self-Sustain ---
    let injured_target = most_injured_conscious_ally(&ctx.allies, ctx.config.heal_hp_ratio)
        .map(|a| a.object_id)
        .or_else(|| (caster_hp > 0 && caster_hp_ratio <= ctx.config.heal_hp_ratio).then_some(caster_id));
    if let Some(injured_id) = injured_target
        && let Some(heal) = first_affordable(&known, PARTY_HEAL_SPELLS)
    {
        return Ok(ClassicSupportAction::CastForcePower {
            spell_id: heal.spell_id,
            target_id: injured_id,
            class_slot: heal.class_slot,
            reason: ClassicCastReason::ReactivePartyHeal,
        });
    }

    // Dark-leaning caster (or any injured caster when PartyHeal above was unknown/unaffordable)
    // sustains self via Drain Life / Death Field against an organic, non-Force-immune target!
    let dark_leaning = i32::from(w.alignment(s)) <= DARK_LEANING_ALIGNMENT_MAX;
    if caster_hp > 0
        && caster_hp_ratio <= ctx.config.heal_hp_ratio
        && (dark_leaning || known.iter().any(|k| SELF_DRAIN_HEAL_SPELLS.contains(&k.spell_id)))
        && let Some(target) = ctx.target
        && !target.is_droid
        && !target.force_immune
        && target.distance_m.is_finite()
        && target.distance_m >= 0.0
        && target.distance_m <= ctx.config.max_cast_range_m
        && let Some(drain) = first_affordable(&known, SELF_DRAIN_HEAL_SPELLS)
    {
        return Ok(ClassicSupportAction::CastForcePower {
            spell_id: drain.spell_id,
            target_id: target.object_id,
            class_slot: drain.class_slot,
            reason: ClassicCastReason::DarkSelfSustain,
        });
    }

    // --- Priority 3: Sustained Mid-Range Crowd-Control & Offensive Force Powers ---
    let Some(target) = ctx.target else {
        return Ok(ClassicSupportAction::Idle);
    };
    if !target.distance_m.is_finite() || target.distance_m < 0.0 {
        return Ok(ClassicSupportAction::Idle);
    }

    // Force-immune enemy -> clean weapon fallback (do NOT waste FP on immune targets).
    if target.force_immune {
        return Ok(ClassicSupportAction::FallbackWeaponAttack {
            target_id: target.object_id,
        });
    }

    // Select best affordable hostile Force power matching target type (droid vs organic).
    let chosen_hostile = select_best_hostile_power(w, s, &known, target, &ctx.config);
    if let Some((kp, reason)) = chosen_hostile {
        if target.distance_m > ctx.config.max_cast_range_m {
            return Ok(ClassicSupportAction::RepositionToMidRange {
                target_id: target.object_id,
                desired_distance_m: ctx.config.ideal_standoff_m,
            });
        }
        return Ok(ClassicSupportAction::CastForcePower {
            spell_id: kp.spell_id,
            target_id: target.object_id,
            class_slot: kp.class_slot,
            reason,
        });
    }

    // --- Priority 4: Fallback ONLY when cannot afford any applicable power ---
    Ok(ClassicSupportAction::FallbackWeaponAttack {
        target_id: target.object_id,
    })
}

fn select_best_hostile_power<W: World + ?Sized>(
    w: &W,
    s: W::Stats,
    known: &[KnownPower],
    target: ClassicHostileTarget,
    config: &ClassicSupportConfig,
) -> Option<(KnownPower, ClassicCastReason)> {
    // Strip enemy Force protections first when target is shielded and Breach/Suppression is known.
    if target.has_force_buffs
        && let Some(breach) = first_affordable(known, FORCE_BREACH_SPELLS)
    {
        return Some((breach, ClassicCastReason::ForceBreachStrip));
    }

    // Low FP replenishment via Drain Force (organic only).
    let cur_fp = i32::from(w.force_points(s)) + i32::from(w.force_points_bonus(s));
    let max_fp = i32::from(w.base_max_force_points(s)).max(cur_fp).max(1);
    let fp_ratio = (cur_fp.max(0) as f32 / max_fp as f32).clamp(0.0, 1.0);
    if !target.is_droid
        && fp_ratio <= config.low_fp_siphon_ratio
        && let Some(siphon) = first_affordable(known, FP_SIPHON_SPELLS)
    {
        return Some((siphon, ClassicCastReason::LowFpSiphon));
    }

    // Droid target: dedicated Destroy/Disable/Stun Droid first, never organic-only powers!
    if target.is_droid {
        let anti_droid = first_affordable(known, ANTI_DROID_SPELLS)?;
        debug_assert!(force_power_affects_droid(anti_droid.spell_id));
        return Some((anti_droid, ClassicCastReason::AntiDroidPower));
    }

    // Organic target: CC opener when not already crowd-controlled.
    if !target.crowd_controlled
        && let Some(cc) = first_affordable(known, ORGANIC_CC_SPELLS)
    {
        return Some((cc, ClassicCastReason::CrowdControl));
    }

    // Organic target: AoE burst when 2+ hostiles are clustered.
    if target.nearby_hostile_count >= 2
        && let Some(aoe) = first_affordable(known, ORGANIC_AOE_OFFENSE_SPELLS)
    {
        return Some((aoe, ClassicCastReason::OffensiveForce));
    }

    // Organic target: Plague / Affliction / Slow / Scream debuff if not yet debuffed.
    if !target.debuffed
        && let Some(debuff) = first_affordable(known, ORGANIC_DEBUFF_SPELLS)
    {
        return Some((debuff, ClassicCastReason::Debuff));
    }

    // Organic target: sustained offensive Force power.
    first_affordable(known, ORGANIC_SINGLE_OFFENSE_SPELLS)
        .map(|kp| (kp, ClassicCastReason::OffensiveForce))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use tsl_rules::{Ability, FeatList, SpellLike};

    struct MockSupportWorld {
        class_id: u8,
        known: Vec<i32>,
        spell_costs: HashMap<i32, u8>,
        active_effect_spells: Vec<i32>,
        armor_blocked: HashSet<i32>,
        equipped_casts: Vec<crate::talent::CastProperty>,
        repo_casts: Vec<crate::talent::CastProperty>,
        fp: i16,
        max_fp: i16,
        hp: i16,
        max_hp: i16,
        alignment: i16,
    }

    impl MockSupportWorld {
        fn kreia(known: Vec<i32>) -> Self {
            let mut spell_costs = HashMap::new();
            for &id in &known {
                let cost = match id {
                    spell_id::DESTROY_DROID | spell_id::DISABLE_DROID | spell_id::STUN_DROID => 15,
                    spell_id::DRAIN_FORCE
                    | spell_id::IMPROVED_DRAIN_FORCE
                    | spell_id::MASTER_DRAIN_FORCE => 5,
                    spell_id::FORCE_CRUSH => 60,
                    spell_id::MASTER_BATTLE_MEDITATION | spell_id::BATTLE_MEDITATION => 35,
                    spell_id::CURE | spell_id::HEAL => 30,
                    spell_id::MASTER_HEAL => 25,
                    _ => 20,
                };
                spell_costs.insert(id, cost);
            }
            Self {
                class_id: 5, // Jedi Consular
                known,
                spell_costs,
                active_effect_spells: Vec::new(),
                armor_blocked: HashSet::new(),
                equipped_casts: Vec::new(),
                repo_casts: Vec::new(),
                fp: 180,
                max_fp: 180,
                hp: 120,
                max_hp: 120,
                alignment: 50,
            }
        }

        fn non_force_grenadier() -> Self {
            Self {
                class_id: 1, // Scoundrel
                known: Vec::new(),
                spell_costs: HashMap::new(),
                active_effect_spells: Vec::new(),
                armor_blocked: HashSet::new(),
                equipped_casts: Vec::new(),
                repo_casts: vec![crate::talent::CastProperty {
                    spell: 87, // Frag Grenade
                    item: 0x900,
                    property: 0,
                }],
                fp: 0,
                max_fp: 0,
                hp: 90,
                max_hp: 90,
                alignment: 50,
            }
        }
    }

    impl tsl_rules::Handles for MockSupportWorld {
        type Creature = u32;
        type Stats = u32;
        type Object = u32;
        type Effect = usize;
        type Item = u32;
        type BaseItem = u32;
        type Inventory = u32;
        type Round = u32;
        type Attack = u32;
        type Feat = u16;
        type Class = u8;
        type Spell = i32;
        type Property = u32;
        type LevelRecord = u32;
        type Visible = u32;
        type Placeable = u32;
    }

    impl tsl_rules::Tables for MockSupportWorld {
        fn rules(&self) -> Answer<()> { Ok(()) }
        fn feat_count(&self) -> Answer<u16> { Ok(0) }
        fn feat_entry(&self, id: u16) -> u16 { id }
        fn feat_defined(&self, _: u16) -> bool { false }
        fn feat_uses_per_day(&self, _: u16) -> u8 { 0 }
        fn race_count(&self) -> Answer<u8> { Ok(1) }
        fn skill_count(&self) -> Answer<u8> { Ok(8) }
        fn class(&self, id: u8) -> Answer<Option<u8>> { Ok(Some(id)) }
        fn race_adjustment(&self, _: u16, _: Ability) -> Answer<i8> { Ok(0) }
        fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
        fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
        fn spell(&self, id: i32) -> Option<i32> { Some(id) }
        fn spell_force_cost(&self, spell: i32) -> u8 {
            self.spell_costs.get(&spell).copied().unwrap_or(20)
        }
        fn spell_side(&self, _: i32) -> i8 { 0 }
        fn spell_user_type(&self, _: i32) -> u8 { 1 }
        fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
        fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
        fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
        fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
        fn class_table_byte(&self, _: u8, _: tsl_rules::ClassTable, _: u8) -> u8 { 0 }
        fn class_natural_ac(&self, _: u8, _: u8) -> Option<i8> { None }
        fn class_skill_count(&self, _: u8) -> u16 { 0 }
        fn class_skill(&self, _: u8, _: u16) -> u16 { 0 }
        fn class_skill_value(&self, _: u8, _: u16) -> u32 { 0 }
    }

    impl tsl_rules::CreatureStats for MockSupportWorld {
        fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
        fn is_pc(&self, _: u32) -> i32 { 0 }
        fn experience(&self, _: u32) -> u32 { 0 }
        fn class_count(&self, _: u32) -> u8 { 1 }
        fn slot_class(&self, _: u32, _: u8) -> u8 { self.class_id }
        fn slot_level(&self, _: u32, _: u8) -> u8 { 16 }
        fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
        fn known_count(&self, _: u32, _: u8, kind: u8) -> u16 {
            if kind == 0 { self.known.len() as u16 } else { 0 }
        }
        fn known(&self, _: u32, _: u8, _: u8, i: u16) -> i32 { self.known[i as usize] }
        fn race(&self, _: u32) -> u16 { 6 }
        fn ability_base(&self, _: u32, _: Ability) -> u8 { 14 }
        fn ability_modifier(&self, _: u32, _: Ability) -> i8 { 2 }
        fn ac_part(&self, _: u32, _: tsl_rules::AcPart) -> i8 { 0 }
        fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
        fn flat_damage_bonus(&self, _: u32) -> i8 { -1 }
        fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
        fn base_max_force_points(&self, _: u32) -> i16 { self.max_fp }
        fn force_points(&self, _: u32) -> i16 { self.fp }
        fn force_points_bonus(&self, _: u32) -> u16 { 0 }
        fn first_effect(&self, _: u32, _: tsl_rules::EffectGroup) -> u16 { 0 }
        fn spell_like_count(&self, _: u32) -> Option<i32> { Some(0) }
        fn spell_like(&self, _: u32, _: usize) -> SpellLike {
            SpellLike { spell: -1, ready: 0, uses: 0 }
        }
        fn has_skill_ranks(&self, _: u32) -> bool { false }
        fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
        fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
        fn alignment(&self, _: u32) -> i16 { self.alignment }
        fn save_bonus(&self, _: u32, _: tsl_rules::Save) -> i8 { 0 }
        fn feat_list_len(&self, _: u32, _: FeatList) -> i32 { 0 }
        fn feat_list_at(&self, _: u32, _: FeatList, _: usize) -> u16 { 0 }
        fn feat_use_count(&self, _: u32) -> i32 { 0 }
        fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
        fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
        fn level_record_count(&self, _: u32) -> i32 { 0 }
        fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
        fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
        fn level_record_force_points(&self, _: u32) -> u8 { 0 }
    }

    impl tsl_rules::Creatures for MockSupportWorld {
        fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
        fn creature_id(&self, c: u32) -> u32 { c }
        fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
        fn position(&self, _: u32) -> [f32; 3] { [0.0; 3] }
        fn base_max_hit_points(&self, _: u32) -> i16 { self.max_hp }
        fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(self.hp) }
        fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn own_max_hit_points(&self, _: u32) -> bool { true }
        fn effect_count(&self, _: u32) -> i32 { self.active_effect_spells.len() as i32 }
        fn effect(&self, _: u32, i: usize) -> usize { i }
        fn multiplier_set(&self, _: u32) -> u8 { 0 }
        fn level_at_spawn(&self, _: u32) -> u8 { 1 }
        fn stance(&self, _: u32) -> u8 { 0 }
        fn size(&self, _: u32) -> i32 { 3 }
        fn attack_target(&self, _: u32) -> u32 { INVALID }
        fn attempted_attack_target(&self, _: u32) -> u32 { INVALID }
        fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
        fn held_state(&self, _: u32) -> u8 { 0 }
        fn visible_entry(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn visible_seen(&self, _: u32) -> bool { false }
        fn combat_round(&self, _: u32) -> Option<u32> { None }
        fn dying(&self, _: u32) -> i32 { 0 }
        fn state_flag(&self, _: u32) -> u8 { 0 }
        fn active_form(&self, _: u32) -> i32 { 0 }
        fn inventory(&self, _: u32) -> Option<u32> { None }
        fn party_member(&self, _: u32) -> i32 { 1 }
        fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
        fn conversation(&self, _: u32) -> u32 { INVALID }
        fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn alignment_zone(&self, _: u32) -> Answer<i32> { Ok(0) }
        fn object_creature(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
        fn effect_type(&self, _: usize) -> u16 { 0 }
        fn effect_creator(&self, _: usize) -> u32 { 1 }
        fn effect_spell(&self, e: usize) -> i32 { self.active_effect_spells[e] }
        fn effect_int(&self, _: usize, _: usize) -> i32 { 0 }
    }

    impl tsl_rules::Items for MockSupportWorld {
        fn item_in_slot(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base_type(&self, _: u32) -> i32 { 0 }
        fn item_id(&self, i: u32) -> u32 { i }
        fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
        fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
        fn item_upgrades(&self, _: u32) -> u32 { 0 }
        fn property_count(&self, _: u32, _: u8) -> i32 { 0 }
        fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
        fn property_type(&self, _: u32) -> u16 { 0 }
        fn property_subtype(&self, _: u32) -> u16 { 0 }
        fn property_value(&self, _: u32) -> u16 { 0 }
        fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
        fn base_field(&self, _: u32, _: tsl_rules::BaseItemField) -> u32 { 0 }
    }

    impl tsl_rules::CombatRounds for MockSupportWorld {
        fn round_creature(&self, _: u32) -> Option<u32> { None }
        fn round_field(&self, _: u32, _: tsl_rules::RoundField) -> u32 { 0 }
        fn attack(&self, _: u32, _: u8) -> u32 { 0 }
        fn attack_kind(&self, _: u32) -> u8 { 0 }
        fn attack_ranged(&self, _: u32) -> i32 { 0 }
        fn attack_special(&self, _: u32) -> u16 { 0 }
        fn note(&self, _: u32, _: tsl_rules::Note) -> u8 { 0 }
        fn set_note(&mut self, _: u32, _: tsl_rules::Note, _: u32) {}
        fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
    }

    impl tsl_rules::Server for MockSupportWorld {
        fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok(Some(id)) }
        fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
        fn pc_level(&self) -> Answer<i32> { Ok(16) }
        fn played_npc(&self) -> Answer<i32> { Ok(-1) }
        fn party_count(&self) -> Answer<i32> { Ok(2) }
        fn party_member_npc(&self, _: usize) -> u32 { 0 }
        fn npc_available(&self, _: u32) -> u32 { 0 }
        fn npc_object(&self, _: u32) -> u32 { INVALID }
        fn client_party_count(&self) -> Answer<i32> { Ok(2) }
        fn client_party_id(&self, _: usize) -> u32 { INVALID }
        fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(Left) }
        fn max_level(&self) -> Answer<i32> { Ok(50) }
        fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
        fn combat_debug_log(&self) -> bool { false }
        fn skill_achievement_unlocked(&self) -> bool { false }
        fn rand_seed(&self) -> Answer<u32> { Ok(1) }
        fn set_rand_seed(&mut self, _: u32) {}
    }

    impl TalentFacts for MockSupportWorld {
        fn talent_flags(&self, _: u32) -> u16 { 8 }
        fn in_area(&self, _: u32) -> Answer<bool> { Ok(true) }
        fn spell_category(&self, _: i32) -> i32 { 0 }
        fn spell_rank(&self, _: i32) -> i32 { 1 }
        fn feat_category(&self, _: u16) -> i32 { 0 }
        fn feat_rank(&self, _: u16) -> i32 { 0 }
        fn talent_included(&self, _: u32, _: i32, _: i32, _: i32) -> Answer<bool> { Ok(true) }
        fn lists_readable(&self, _: u32) -> Answer<()> { Ok(()) }
        fn equipped_casts(&self, _: u32) -> Answer<Vec<crate::talent::CastProperty>> {
            Ok(self.equipped_casts.clone())
        }
        fn repository_casts(&self, _: u32) -> Answer<Vec<crate::talent::CastProperty>> {
            Ok(self.repo_casts.clone())
        }
        fn spell_restricted_by_armor(&self, _: u32, spell: i32) -> Answer<bool> {
            Ok(self.armor_blocked.contains(&spell))
        }
    }

    fn healthy_party() -> Vec<ClassicAllyHealth> {
        vec![
            ClassicAllyHealth { object_id: 10, hp: 140, max_hp: 140, is_leader: true, conscious: true },
            ClassicAllyHealth { object_id: 20, hp: 120, max_hp: 120, is_leader: false, conscious: true },
        ]
    }

    fn organic_foe(dist: f32) -> ClassicHostileTarget {
        ClassicHostileTarget {
            object_id: 100,
            distance_m: dist,
            is_droid: false,
            force_immune: false,
            crowd_controlled: false,
            debuffed: false,
            has_force_buffs: false,
            nearby_hostile_count: 1,
        }
    }

    #[test]
    fn kreia_aistate_13_buffs_proactively_refreshes_before_expiry_and_never_double_casts() {
        let mut w = MockSupportWorld::kreia(vec![
            spell_id::FORCE_VALOR,
            spell_id::MASTER_VALOR,
            spell_id::FORCE_BARRIER,
            spell_id::STASIS_FIELD,
            spell_id::FORCE_LIGHTNING,
        ]);
        let mut ctx = ClassicSupportContext::jedi_support(healthy_party(), Some(organic_foe(10.0)));

        // Engage: picks highest-tier Valor (`MASTER_VALOR = 36`), NOT lower tier `22`!
        let act1 = choose_jedi_support_action(&w, 20, &ctx).unwrap();
        assert_eq!(
            act1,
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::MASTER_VALOR,
                target_id: 20,
                class_slot: 0,
                reason: ClassicCastReason::ProactivePartyBuff,
            }
        );

        // Once Valor is active in World effects with fresh timer (15 s > 4 s), moves on to Barrier
        // and does NOT double-cast Valor!
        w.active_effect_spells.push(spell_id::MASTER_VALOR);
        ctx.active_buff_remaining_s.insert(BuffFamily::Valor, 15.0);
        let act2 = choose_jedi_support_action(&w, 20, &ctx).unwrap();
        assert_eq!(
            act2,
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::FORCE_BARRIER,
                target_id: 20,
                class_slot: 0,
                reason: ClassicCastReason::ProactivePartyBuff,
            }
        );

        // Both active & fresh -> casts mid-range CC (`STASIS_FIELD = 44`) instead of charging melee!
        w.active_effect_spells.push(spell_id::FORCE_BARRIER);
        ctx.active_buff_remaining_s.insert(BuffFamily::ForceBarrier, 12.0);
        let act3 = choose_jedi_support_action(&w, 20, &ctx).unwrap();
        assert_eq!(
            act3,
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::STASIS_FIELD,
                target_id: 100,
                class_slot: 0,
                reason: ClassicCastReason::CrowdControl,
            }
        );

        // When Valor drops to 3.0 s (<= 4.0 s lead), proactively refreshes Master Valor before expiry!
        ctx.active_buff_remaining_s.insert(BuffFamily::Valor, 3.0);
        let act4 = choose_jedi_support_action(&w, 20, &ctx).unwrap();
        assert_eq!(
            act4,
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::MASTER_VALOR,
                target_id: 20,
                class_slot: 0,
                reason: ClassicCastReason::ProactivePartyBuff,
            }
        );
    }

    #[test]
    fn heals_injured_exile_and_uses_dark_drain_life_self_sustain_when_dark_without_heal() {
        // Urgent Exile HP (<= 40%) preempts uncast buffs!
        let w = MockSupportWorld::kreia(vec![
            spell_id::MASTER_VALOR,
            spell_id::HEAL,
            spell_id::MASTER_HEAL,
            spell_id::INSANITY,
        ]);
        let allies = vec![
            ClassicAllyHealth { object_id: 10, hp: 50, max_hp: 140, is_leader: true, conscious: true },
            ClassicAllyHealth { object_id: 20, hp: 120, max_hp: 120, is_leader: false, conscious: true },
        ];
        let ctx = ClassicSupportContext::jedi_support(allies, Some(organic_foe(11.0)));
        assert_eq!(
            choose_jedi_support_action(&w, 20, &ctx).unwrap(),
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::MASTER_HEAL,
                target_id: 10,
                class_slot: 0,
                reason: ClassicCastReason::UrgentPartyHeal,
            }
        );

        // Dark-leaning Consular without Heal sustains self with Death Field / Drain Life against organic foe.
        let mut dark = MockSupportWorld::kreia(vec![
            spell_id::DRAIN_LIFE,
            spell_id::DEATH_FIELD,
            spell_id::FORCE_LIGHTNING,
        ]);
        dark.alignment = 15;
        dark.hp = 60; // 50% <= 65%
        let dark_ctx = ClassicSupportContext::jedi_support(healthy_party(), Some(organic_foe(9.0)));
        assert_eq!(
            choose_jedi_support_action(&dark, 20, &dark_ctx).unwrap(),
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::DEATH_FIELD,
                target_id: 100,
                class_slot: 0,
                reason: ClassicCastReason::DarkSelfSustain,
            }
        );

        // Dark-leaning Consular knowing BOTH unaffordable Cure (30 FP) and affordable Drain Life
        // (20 FP) at 22 FP cleanly falls through to Drain Life self-sustain!
        let mut dark_both = MockSupportWorld::kreia(vec![
            spell_id::CURE,
            spell_id::DRAIN_LIFE,
            spell_id::FORCE_LIGHTNING,
        ]);
        dark_both.alignment = 10;
        dark_both.hp = 55;
        dark_both.fp = 22; // Cure costs 30 (unaffordable), Drain Life costs 20 (affordable)
        let dark_both_ctx =
            ClassicSupportContext::jedi_support(healthy_party(), Some(organic_foe(9.0)));
        assert_eq!(
            choose_jedi_support_action(&dark_both, 20, &dark_both_ctx).unwrap(),
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::DRAIN_LIFE,
                target_id: 100,
                class_slot: 0,
                reason: ClassicCastReason::DarkSelfSustain,
            }
        );
    }

    #[test]
    fn targets_droids_with_destroy_droid_respects_force_immunity_low_fp_and_other_styles() {
        let mut w = MockSupportWorld::kreia(vec![
            spell_id::STASIS_FIELD,
            spell_id::INSANITY,
            spell_id::DESTROY_DROID,
            spell_id::FORCE_STORM,
        ]);
        let mut droid = organic_foe(10.0);
        droid.is_droid = true;
        let ctx_droid = ClassicSupportContext::jedi_support(healthy_party(), Some(droid));
        assert_eq!(
            choose_jedi_support_action(&w, 20, &ctx_droid).unwrap(),
            ClassicSupportAction::CastForcePower {
                spell_id: spell_id::DESTROY_DROID,
                target_id: 100,
                class_slot: 0,
                reason: ClassicCastReason::AntiDroidPower,
            }
        );

        // Out of range (20 m > 14 m) -> repositions to safe mid-range instead of melee!
        let mut far_foe = organic_foe(20.0);
        far_foe.is_droid = true;
        let ctx_far = ClassicSupportContext::jedi_support(healthy_party(), Some(far_foe));
        assert_eq!(
            choose_jedi_support_action(&w, 20, &ctx_far).unwrap(),
            ClassicSupportAction::RepositionToMidRange {
                target_id: 100,
                desired_distance_m: DEFAULT_CASTER_IDEAL_STANDOFF_M,
            }
        );

        // Force-immune target -> clean weapon fallback!
        let mut immune = organic_foe(10.0);
        immune.force_immune = true;
        let ctx_imm = ClassicSupportContext::jedi_support(healthy_party(), Some(immune));
        assert_eq!(
            choose_jedi_support_action(&w, 20, &ctx_imm).unwrap(),
            ClassicSupportAction::FallbackWeaponAttack { target_id: 100 }
        );

        // Out of FP -> clean weapon fallback!
        w.fp = 0;
        let ctx_oom = ClassicSupportContext::jedi_support(healthy_party(), Some(organic_foe(10.0)));
        assert_eq!(
            choose_jedi_support_action(&w, 20, &ctx_oom).unwrap(),
            ClassicSupportAction::FallbackWeaponAttack { target_id: 100 }
        );

        // Non-support AI styles (`9`, `11`, `12`, deprecated `4`) defer cleanly untouched!
        w.fp = 180;
        for (raw, expected) in [
            (NPC_AISTYLE_PARTY_AGGRESSIVE, PartyAiStyle::Aggressive),
            (NPC_AISTYLE_PARTY_RANGED, PartyAiStyle::Ranged),
            (NPC_AISTYLE_PARTY_STATIONARY, PartyAiStyle::Stationary),
            (NPC_AISTYLE_LEGACY_GRENADIER, PartyAiStyle::Other(4)),
        ] {
            let mut ctx_other = ClassicSupportContext::jedi_support(healthy_party(), Some(organic_foe(10.0)));
            ctx_other.ai_style = raw;
            assert_eq!(
                choose_jedi_support_action(&w, 20, &ctx_other).unwrap(),
                ClassicSupportAction::DeferToStyle(expected)
            );
        }

        // Non-Force companion on AISTATE = 13 preserves Grenadier / item support!
        let non_force = MockSupportWorld::non_force_grenadier();
        let ctx_gren = ClassicSupportContext::jedi_support(healthy_party(), Some(organic_foe(10.0)));
        assert_eq!(
            choose_jedi_support_action(&non_force, 20, &ctx_gren).unwrap(),
            ClassicSupportAction::NonForceGrenadierSupport {
                target_id: 100,
                item_spell_id: Some(87),
                item_object_id: 0x900,
                item_property: 0,
            }
        );
    }

    #[test]
    fn nan_distance_zero_max_hp_and_organic_only_kit_vs_droid_handle_safely() {
        // Organic-only caster vs droid must NOT cast Stasis/Insanity on a droid; falls back cleanly!
        let w = MockSupportWorld::kreia(vec![
            spell_id::STASIS_FIELD,
            spell_id::INSANITY,
            spell_id::PLAGUE,
            spell_id::DRAIN_LIFE,
        ]);
        let mut droid = organic_foe(9.0);
        droid.is_droid = true;
        let ctx_droid = ClassicSupportContext::jedi_support(healthy_party(), Some(droid));
        assert_eq!(
            choose_jedi_support_action(&w, 20, &ctx_droid).unwrap(),
            ClassicSupportAction::FallbackWeaponAttack { target_id: 100 }
        );

        // NaN / negative distance returns Idle without bogus casts.
        let mut bad_nan = organic_foe(f32::NAN);
        let ctx_nan = ClassicSupportContext::jedi_support(healthy_party(), Some(bad_nan));
        assert_eq!(choose_jedi_support_action(&w, 20, &ctx_nan).unwrap(), ClassicSupportAction::Idle);
        bad_nan.distance_m = -2.0;
        let ctx_neg = ClassicSupportContext::jedi_support(healthy_party(), Some(bad_nan));
        assert_eq!(choose_jedi_support_action(&w, 20, &ctx_neg).unwrap(), ClassicSupportAction::Idle);

        // Zero max_hp ally produces safe 1.0 ratio (no div-by-zero / panic).
        let zero_ally = ClassicAllyHealth {
            object_id: 10,
            hp: 0,
            max_hp: 0,
            is_leader: true,
            conscious: true,
        };
        assert_eq!(zero_ally.hp_ratio(), 1.0);
    }
}
