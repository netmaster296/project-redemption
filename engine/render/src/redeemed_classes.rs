//! Authentic KOTOR I/II 12-Class & Prestige-Class Form Gating, Build Profiles & Combat Rules.
//!
//! Self-contained combat rules module (`std` + `tsl_anim::LightsaberForm` only) providing:
//! - Exact vanilla `classes.2da` 12-class & prestige-class definitions (`KotorClass`)
//! - Strict single active style slot (`ActiveStyle`) covering 7 Lightsaber Forms, 4 Force Forms,
//!   4 Unarmed Martial Arts disciplines, 3 Blaster Gun-Fu disciplines, and 3 Non-Jedi Melee disciplines
//! - Authentic KOTOR II Tier 1 (Jedi L11..14) & Tier 2 (Jedi Masters 1..3 + multiclass)
//!   form gating (`FormEligibility`, `can_use_style`)
//! - Authentic class passives, feat chains, and stacked Light/Dark alignment mastery (`ClassPassives`)
//! - Rebalanced Attribute Trifecta math, Hit-Zone multipliers, Additive + Crit Burst damage,
//!   finite Player Posture & Perfect Parry economy, Enemy Saving Throws, Boss CC Diminishing Returns,
//!   reworked percentage Energy Resistance, and State-Driven Force Combos
//! - 13 iconic KOTOR I/II build & challenge-run presets (`BuildPresetId`, `build_preset`)

#![allow(dead_code)]

use tsl_anim::LightsaberForm;

// ============================================================================
// 1. Authentic KOTOR II Spell & Feat ID Constants
// ============================================================================

/// Base in-combat Force Point regeneration per second (`1.0x` baseline).
///
/// - `LightsaberForm::Niman` (`3.0x`): `7.50 FP/s`
/// - `ForceFormKind::Channel` (`3.5x`): `8.75 FP/s`
/// - `ForceFormKind::Affinity` (`6.0x`): `15.00 FP/s`
pub const BASE_COMBAT_FP_REGEN_PER_S: f32 = 2.5;

/// Base Perfect Parry timing window in milliseconds (`220 ms`; extended `+80 ms` in Soresu, up to `+30 ms` via INT).
pub const BASE_PARRY_WINDOW_MS: f32 = 220.0;

/// Exact KOTOR II `spells.2da` IDs for Lightsaber Forms (`0x102..=0x108`) and Force Forms (`0x109..=0x10c`).
pub mod form_spell_id {
    pub const SHII_CHO: u16 = 0x102;
    pub const MAKASHI: u16 = 0x103;
    pub const SORESU: u16 = 0x104;
    pub const ATARU: u16 = 0x105;
    pub const SHIEN: u16 = 0x106;
    pub const NIMAN: u16 = 0x107;
    pub const JUYO: u16 = 0x108;
    pub const FORCE_CHANNEL: u16 = 0x109;
    pub const FORCE_POTENCY: u16 = 0x10a;
    pub const FORCE_AFFINITY: u16 = 0x10b;
    pub const FORCE_MASTERY: u16 = 0x10c;
}

/// Authentic KOTOR II `feat.2da` & Force deflection spell IDs (`rules/src/combat.rs`, `rules/src/versus.rs`).
pub mod feat_id {
    // Active melee combat feat chains
    pub const CRITICAL_STRIKE: u16 = 0x08;
    pub const IMPROVED_CRITICAL_STRIKE: u16 = 0x13;
    pub const MASTER_CRITICAL_STRIKE: u16 = 0x51;

    pub const FLURRY: u16 = 0x0b;
    pub const IMPROVED_FLURRY: u16 = 0x5b;
    pub const MASTER_FLURRY: u16 = 0x35;

    pub const POWER_ATTACK: u16 = 0x1c;
    pub const IMPROVED_POWER_ATTACK: u16 = 0x11;
    pub const MASTER_POWER_ATTACK: u16 = 0x53;

    // Active ranged combat feat chains
    pub const RAPID_SHOT: u16 = 0x1e;
    pub const IMPROVED_RAPID_SHOT: u16 = 0x5c;
    pub const MASTER_RAPID_SHOT: u16 = 0x1a;

    pub const POWER_BLAST: u16 = 0x1d;
    pub const IMPROVED_POWER_BLAST: u16 = 0x12;
    pub const MASTER_POWER_BLAST: u16 = 0x52;

    pub const SNIPER_SHOT: u16 = 0x1f;
    pub const IMPROVED_SNIPER_SHOT: u16 = 0x14;
    pub const MASTER_SNIPER_SHOT: u16 = 0x4d;

    // Toughness & defensive passives
    pub const TOUGHNESS: u16 = 0x54;
    pub const MASTER_TOUGHNESS: u16 = 0x7b;
    pub const IMPROVED_TOUGHNESS: u16 = 0x7c;
    pub const HIT_POINTS_25: u16 = 0xce;
    pub const EVASION: u16 = 0x5e;
    pub const CLOSE_COMBAT: u16 = 0xe5;

    // Scout Targeting (+1..+10 ranged attack; `rules/src/combat.rs:302`)
    pub const TARGETING_1: u16 = 0x7e;
    pub const TARGETING_10: u16 = 0x87;

    // Precise Shot I..V (+1/+2/+4/+6/+8 ranged dmg & -2/-4/-6/-8/-10 enemy deflection; `rules/src/combat.rs:161`)
    pub const PRECISE_SHOT_1: u16 = 0xf0;
    pub const PRECISE_SHOT_2: u16 = 0xf1;
    pub const PRECISE_SHOT_3: u16 = 0xf2;
    pub const PRECISE_SHOT_4: u16 = 0xf3;
    pub const PRECISE_SHOT_5: u16 = 0xf4;

    // Sith Marauder Increase Combat Damage (applies to BOTH melee & blasters; `rules/src/combat.rs:157`)
    pub const INCREASE_COMBAT_DAMAGE_1: u16 = 0x99;
    pub const INCREASE_COMBAT_DAMAGE_2: u16 = 0x9a;
    pub const INCREASE_COMBAT_DAMAGE_3: u16 = 0x9b;

    // Jedi Weapon Master Increase Melee Damage (`rules/src/combat.rs:159`)
    pub const INCREASE_MELEE_DAMAGE_1: u16 = 0xac;
    pub const INCREASE_MELEE_DAMAGE_2: u16 = 0xad;
    pub const INCREASE_MELEE_DAMAGE_3: u16 = 0xae;

    // Superior Weapon Focus: Lightsaber (`rules/src/combat.rs:270`)
    pub const SUPERIOR_WF_LIGHTSABER_1: u16 = 0x9c;
    pub const SUPERIOR_WF_LIGHTSABER_2: u16 = 0x9d;
    pub const SUPERIOR_WF_LIGHTSABER_3: u16 = 0x9e;

    // Superior Two-Weapon Fighting (`rules/src/combat.rs:255`)
    pub const SUPERIOR_TWF_1: u16 = 0x9f;
    pub const SUPERIOR_TWF_2: u16 = 0xa0;
    pub const SUPERIOR_TWF_3: u16 = 0xa1;

    // Unarmed Force Deflection / Redirection (`combat/src/roll.rs:71-72`)
    pub const FORCE_DEFLECTION: u16 = 0xa2;
    pub const FORCE_REDIRECTION: u16 = 0xa3;

    // Weapon Finesse (`rules/src/combat.rs:79-90` - strictly gated; NO free universal Finesse!)
    pub const WEAPON_FINESSE_LIGHTSABER: u16 = 0xc1;
    pub const WEAPON_FINESSE_MELEE: u16 = 0xc2;

    // Echani Strike I..III (1..=3d4; `rules/src/versus.rs:701`)
    pub const ECHANI_STRIKE_1: u16 = 0xd1;
    pub const ECHANI_STRIKE_2: u16 = 0xd2;
    pub const ECHANI_STRIKE_3: u16 = 0xd3;

    // Unarmed Specialist I..VIII (1..=8d4; `rules/src/versus.rs:702`)
    pub const UNARMED_SPECIALIST_1: u16 = 0xd4;
    pub const UNARMED_SPECIALIST_7: u16 = 0xda;
    pub const UNARMED_SPECIALIST_8: u16 = 0xdb;

    // Regenerate Force Points (Jedi Master / Sith Lord)
    pub const REGENERATE_FORCE_POINTS: u16 = 0x74;

    // Handmaiden's Battle Precognition (canonical KOTOR II feat `0xf9`: adds WIS mod to Defense when unarmored)
    pub const BATTLE_PRECOGNITION: u16 = 0xf9;

    // Redeemed Plot / Companion Feat: Force Resonance (Charisma ALSO scales Force cooldown & Global Force Cooldown!)
    pub const FORCE_RESONANCE: u16 = 0x10d;

    // Project Redemption Feat: Cantina Brawler (adds positive STR mod to unarmed attack damage a second time; no other effects)
    pub const CANTINA_BRAWLER: u16 = tsl_rules::combat::FEAT_CANTINA_BRAWLER;

    // Mikal's Teachable Feat: Tactical Precognition (`0x10f`, adds positive INT mod to Melee and Ranged Attack rolls)
    pub const TACTICAL_INSIGHT: u16 = tsl_rules::combat::FEAT_TACTICAL_INSIGHT;
}

// ============================================================================
// 2. 12-Class & Prestige-Class System (`classes.2da` IDs)
// ============================================================================

/// Saving throw progression rate (`classes.2da` `cls_sav_*` tracks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveTrack {
    /// Fast track (`2 + level / 2`: Lv1 +2, Lv5 +4, Lv10 +7, Lv15 +9, Lv20 +12).
    Good,
    /// Average track (`1 + (level * 2) / 5`: Lv1 +1, Lv5 +3, Lv10 +5, Lv15 +7, Lv20 +9).
    Med,
    /// Slow track (`level / 3`: Lv1 +0, Lv5 +1, Lv10 +3, Lv15 +5, Lv20 +6).
    Poor,
}

impl SaveTrack {
    /// Base saving throw bonus granted at `level` (`0` returns `0`).
    #[inline]
    pub const fn bonus_at_level(self, level: u8) -> i32 {
        if level == 0 {
            return 0;
        }
        let l = level as i32;
        match self {
            Self::Good => 2 + l / 2,
            Self::Med => 1 + (l * 2) / 5,
            Self::Poor => l / 3,
        }
    }
}

/// Authentic KOTOR II alignment mastery groups (`rules/src/effect_small.rs:466-468`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MasteryGroup {
    /// Guardian (3), Jedi Weapon Master (11), Sith Marauder (14): LS `+3 STR`, DS `+1d8 dmg`.
    Body,
    /// Consular (4), Jedi Master (12), Sith Lord (15): LS `+3 WIS`, DS `+50 Max FP`.
    Force,
    /// Sentinel (5), Jedi Watchman (13), Sith Assassin (16): LS `+3 CON`, DS `+3 DEX`.
    Mind,
}

/// All 12 playable KOTOR I/II base & prestige classes with exact vanilla `classes.2da` row IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum KotorClass {
    Soldier = 0,
    Scout = 1,
    Scoundrel = 2,
    JediGuardian = 3,
    JediConsular = 4,
    JediSentinel = 5,
    JediWeaponMaster = 11,
    JediMaster = 12,
    JediWatchman = 13,
    SithMarauder = 14,
    SithLord = 15,
    SithAssassin = 16,
}

impl KotorClass {
    /// All 12 classes in canonical `classes.2da` ID order.
    pub const ALL: [Self; 12] = [
        Self::Soldier,
        Self::Scout,
        Self::Scoundrel,
        Self::JediGuardian,
        Self::JediConsular,
        Self::JediSentinel,
        Self::JediWeaponMaster,
        Self::JediMaster,
        Self::JediWatchman,
        Self::SithMarauder,
        Self::SithLord,
        Self::SithAssassin,
    ];

    /// Decodes a raw `classes.2da` row ID (`0..=5`, `11..=16`).
    pub const fn from_id(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::Soldier),
            1 => Some(Self::Scout),
            2 => Some(Self::Scoundrel),
            3 => Some(Self::JediGuardian),
            4 => Some(Self::JediConsular),
            5 => Some(Self::JediSentinel),
            11 => Some(Self::JediWeaponMaster),
            12 => Some(Self::JediMaster),
            13 => Some(Self::JediWatchman),
            14 => Some(Self::SithMarauder),
            15 => Some(Self::SithLord),
            16 => Some(Self::SithAssassin),
            _ => None,
        }
    }

    /// Raw vanilla `classes.2da` row ID.
    #[inline]
    pub const fn id(self) -> u8 {
        self as u8
    }

    /// Full display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Soldier => "Soldier",
            Self::Scout => "Scout",
            Self::Scoundrel => "Scoundrel",
            Self::JediGuardian => "Jedi Guardian",
            Self::JediConsular => "Jedi Consular",
            Self::JediSentinel => "Jedi Sentinel",
            Self::JediWeaponMaster => "Jedi Weapon Master",
            Self::JediMaster => "Jedi Master",
            Self::JediWatchman => "Jedi Watchman",
            Self::SithMarauder => "Sith Marauder",
            Self::SithLord => "Sith Lord",
            Self::SithAssassin => "Sith Assassin",
        }
    }

    /// Compact HUD badge name.
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Soldier => "SOLDIER",
            Self::Scout => "SCOUT",
            Self::Scoundrel => "SCOUNDREL",
            Self::JediGuardian => "GUARDIAN",
            Self::JediConsular => "CONSULAR",
            Self::JediSentinel => "SENTINEL",
            Self::JediWeaponMaster => "WEAPON MASTER",
            Self::JediMaster => "JEDI MASTER",
            Self::JediWatchman => "WATCHMAN",
            Self::SithMarauder => "MARAUDER",
            Self::SithLord => "SITH LORD",
            Self::SithAssassin => "ASSASSIN",
        }
    }

    /// True for all Jedi base & prestige classes (`3..=5 | 11..=16`, matching `CSWClass::IsJedi`).
    #[inline]
    pub const fn is_jedi(self) -> bool {
        matches!(
            self,
            Self::JediGuardian
                | Self::JediConsular
                | Self::JediSentinel
                | Self::JediWeaponMaster
                | Self::JediMaster
                | Self::JediWatchman
                | Self::SithMarauder
                | Self::SithLord
                | Self::SithAssassin
        )
    }

    /// True for the 6 KOTOR II prestige classes (`11..=16`).
    #[inline]
    pub const fn is_prestige(self) -> bool {
        matches!(
            self,
            Self::JediWeaponMaster
                | Self::JediMaster
                | Self::JediWatchman
                | Self::SithMarauder
                | Self::SithLord
                | Self::SithAssassin
        )
    }

    /// True for the 3 base Jedi classes (`3..=5`).
    #[inline]
    pub const fn is_base_jedi(self) -> bool {
        matches!(self, Self::JediGuardian | Self::JediConsular | Self::JediSentinel)
    }

    /// True for the 3 non-Force-sensitive base classes (`Soldier`, `Scout`, `Scoundrel`).
    #[inline]
    pub const fn is_non_jedi(self) -> bool {
        !self.is_jedi()
    }

    /// Vitality gained per level (`classes.2da` `HitDie`).
    #[inline]
    pub const fn hit_die(self) -> i32 {
        match self {
            Self::Soldier | Self::JediGuardian | Self::JediWeaponMaster | Self::SithMarauder => 10,
            Self::Scout | Self::JediSentinel | Self::JediWatchman | Self::SithAssassin => 8,
            Self::Scoundrel | Self::JediConsular | Self::JediMaster | Self::SithLord => 6,
        }
    }

    /// Base Force Points gained per level (`classes.2da` `ForceDie`).
    #[inline]
    pub const fn force_die(self) -> i32 {
        match self {
            Self::Soldier | Self::Scout | Self::Scoundrel => 0,
            Self::JediGuardian => 4,
            Self::JediSentinel | Self::JediWeaponMaster | Self::JediWatchman | Self::SithMarauder | Self::SithAssassin => 6,
            Self::JediConsular => 8,
            Self::JediMaster | Self::SithLord => 10,
        }
    }

    /// Authentic KOTOR II saving throw progressions `(Fortitude, Reflex, Will)`.
    #[inline]
    pub const fn save_tracks(self) -> (SaveTrack, SaveTrack, SaveTrack) {
        use SaveTrack::{Good, Med, Poor};
        match self {
            Self::Soldier => (Good, Poor, Poor),
            Self::Scout => (Good, Good, Good),
            Self::Scoundrel => (Poor, Good, Poor),
            Self::JediGuardian => (Good, Good, Med),
            Self::JediConsular => (Good, Med, Good),
            Self::JediSentinel => (Med, Good, Good),
            Self::JediWeaponMaster => (Good, Med, Med),
            Self::JediMaster => (Poor, Poor, Good),
            Self::JediWatchman => (Good, Good, Good),
            Self::SithMarauder => (Good, Med, Poor),
            Self::SithLord => (Poor, Poor, Good),
            Self::SithAssassin => (Med, Good, Poor),
        }
    }

    /// Alignment mastery group for Jedi classes (`Body [3,11,14]`, `Force [4,12,15]`, `Mind [5,13,16]`).
    #[inline]
    pub const fn alignment_mastery_group(self) -> Option<MasteryGroup> {
        match self {
            Self::JediGuardian | Self::JediWeaponMaster | Self::SithMarauder => Some(MasteryGroup::Body),
            Self::JediConsular | Self::JediMaster | Self::SithLord => Some(MasteryGroup::Force),
            Self::JediSentinel | Self::JediWatchman | Self::SithAssassin => Some(MasteryGroup::Mind),
            Self::Soldier | Self::Scout | Self::Scoundrel => None,
        }
    }

    /// Base Attack Bonus contributed by `level` levels in this class (Full `1.0x` vs Medium `0.75x`).
    #[inline]
    pub const fn bab_at_level(self, level: u8) -> i32 {
        let l = level as i32;
        match self {
            Self::Soldier | Self::JediGuardian | Self::JediWeaponMaster | Self::SithMarauder => l,
            _ => (l * 3) / 4,
        }
    }

    /// Maps any Jedi class (base or prestige) onto its canonical Tier 1 base archetype.
    #[inline]
    pub const fn jedi_archetype(self) -> Option<Self> {
        match self {
            Self::JediGuardian | Self::JediWeaponMaster | Self::SithMarauder => Some(Self::JediGuardian),
            Self::JediConsular | Self::JediMaster | Self::SithLord => Some(Self::JediConsular),
            Self::JediSentinel | Self::JediWatchman | Self::SithAssassin => Some(Self::JediSentinel),
            Self::Soldier | Self::Scout | Self::Scoundrel => None,
        }
    }

    /// True if this class unlocks the Vaapad lightning-redirect passive while in Form VII Juyo.
    #[inline]
    pub const fn unlocks_vaapad_redirect(self) -> bool {
        matches!(self, Self::JediWeaponMaster | Self::SithMarauder)
    }
}

/// Core 6 D20 / KOTOR ability scores (`8..=50`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityScores {
    pub str_score: u8,
    pub dex_score: u8,
    pub con_score: u8,
    pub int_score: u8,
    pub wis_score: u8,
    pub cha_score: u8,
}

impl AbilityScores {
    /// Applies alignment mastery attribute deltas, clamped to `1..=60`.
    pub const fn with_mastery(self, mastery: AlignmentMasteryBonus) -> Self {
        Self {
            str_score: clamp_ability(self.str_score as i32 + mastery.str_bonus),
            dex_score: clamp_ability(self.dex_score as i32 + mastery.dex_bonus),
            con_score: clamp_ability(self.con_score as i32 + mastery.con_bonus),
            int_score: clamp_ability(self.int_score as i32 + mastery.int_bonus),
            wis_score: clamp_ability(self.wis_score as i32 + mastery.wis_bonus),
            cha_score: clamp_ability(self.cha_score as i32 + mastery.cha_bonus),
        }
    }
}

#[inline]
const fn clamp_ability(v: i32) -> u8 {
    if v < 1 {
        1
    } else if v > 60 {
        60
    } else {
        v as u8
    }
}

/// Exact D20 / KOTOR II `CalcStatModifier(score)` (`(score - 10) / 2` floored).
#[inline]
pub const fn ability_mod(score: u8) -> i32 {
    let s = score as i32;
    if s < 10 { (s - 11) / 2 } else { (s - 10) / 2 }
}

// ============================================================================
// 3. Strict Single Active Style Slot (`ActiveStyle` & `StyleDescriptor`)
// ============================================================================

/// The 4 authentic KOTOR II Force Forms (`spells.2da` `0x109..=0x10c`).
///
/// Notice there is NO `None` variant: a Force Form occupies the SINGLE active style slot
/// (`ActiveStyle::Force`), never stacked concurrently on top of a Lightsaber Form!
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum ForceFormKind {
    /// `0x109`: Balanced steady Force conduit (`3.5x` FP regen, `+3` flat Force dmg, `+2` Force Save).
    Channel = form_spell_id::FORCE_CHANNEL,
    /// `0x10a`: Raw burst Force power (`+30%` Force dmg, `+20%` FP cost, `-2` Melee Attack).
    Potency = form_spell_id::FORCE_POTENCY,
    /// `0x10b`: Relentless hybrid/spam FP engine (`6.0x` FP regen + `+6 FP` hit/kill siphon, `-2` Melee Defense).
    Affinity = form_spell_id::FORCE_AFFINITY,
    /// `0x10c`: Control/buff specialist (`+50%` duration, `-2` Opp Force Save, `-4` Own Save, `+20%` FP cost).
    Mastery = form_spell_id::FORCE_MASTERY,
}

impl ForceFormKind {
    pub const ALL: [Self; 4] = [Self::Channel, Self::Affinity, Self::Potency, Self::Mastery];

    #[inline]
    pub const fn from_id(spell_id: u16) -> Option<Self> {
        match spell_id {
            form_spell_id::FORCE_CHANNEL => Some(Self::Channel),
            form_spell_id::FORCE_POTENCY => Some(Self::Potency),
            form_spell_id::FORCE_AFFINITY => Some(Self::Affinity),
            form_spell_id::FORCE_MASTERY => Some(Self::Mastery),
            _ => None,
        }
    }

    #[inline]
    pub const fn id(self) -> u16 {
        self as u16
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Channel => "FORCE CHANNEL",
            Self::Affinity => "FORCE AFFINITY",
            Self::Potency => "FORCE POTENCY",
            Self::Mastery => "FORCE MASTERY",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Channel => "force_channel",
            Self::Affinity => "force_affinity",
            Self::Potency => "force_potency",
            Self::Mastery => "force_mastery",
        }
    }
}

/// 4 distinct Unarmed Martial Arts disciplines - 100% decoupled from Lightsaber Forms!
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnarmedDiscipline {
    /// Disciplined Echani boxing & read-and-counter precision.
    EchaniBoxing,
    /// Rapid centerline trapping, chain punches & tight parry frames.
    WingChunCenterline,
    /// Fluid acrobatic sweeps, spinning kicks & crowd-control footwork.
    TempestCapoeira,
    /// Jedi-hunter Eight Limbs (elbows/knees) guard-shattering martial art with mental Fortitude.
    TerasKasiEightLimbs,
}

impl UnarmedDiscipline {
    pub const ALL: [Self; 4] = [
        Self::EchaniBoxing,
        Self::WingChunCenterline,
        Self::TempestCapoeira,
        Self::TerasKasiEightLimbs,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::EchaniBoxing => "ECHANI BOXING",
            Self::WingChunCenterline => "WING CHUN CENTERLINE",
            Self::TempestCapoeira => "TEMPEST CAPOEIRA",
            Self::TerasKasiEightLimbs => "TERAS KASI EIGHT LIMBS",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::EchaniBoxing => "echani_boxing",
            Self::WingChunCenterline => "wing_chun",
            Self::TempestCapoeira => "tempest_capoeira",
            Self::TerasKasiEightLimbs => "teras_kasi",
        }
    }
}

/// 3 distinct Blaster Gun-Fu disciplines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlasterDiscipline {
    /// Close-quarters dual-pistol fan-fire & gun-kata momentum.
    GunslingerFan,
    /// Long-sight weakpoint & headshot critical execution.
    MarksmanSniper,
    /// Sustained heavy rifle/repeater suppression & posture/shield shred.
    VanguardSuppress,
}

impl BlasterDiscipline {
    pub const ALL: [Self; 3] = [Self::GunslingerFan, Self::MarksmanSniper, Self::VanguardSuppress];

    pub const fn name(self) -> &'static str {
        match self {
            Self::GunslingerFan => "GUNSLINGER FAN",
            Self::MarksmanSniper => "MARKSMAN SNIPER",
            Self::VanguardSuppress => "VANGUARD SUPPRESS",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::GunslingerFan => "gunslinger_fan",
            Self::MarksmanSniper => "marksman_sniper",
            Self::VanguardSuppress => "vanguard_suppress",
        }
    }
}

/// 3 Non-Jedi / secular melee weapon disciplines for Soldier, Scout, Scoundrel (and vibroblade Jedi).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NonJediDiscipline {
    /// Heavy Soldier Power-Attack guard-crushing vibroblade/staff stance.
    VanguardPower,
    /// Agile Scout/Soldier relentless flurry pressure stance.
    SkirmisherFlurry,
    /// Scoundrel dirty-fighting flank, feint & critical exploit stance.
    DirtyDuelistCrit,
}

impl NonJediDiscipline {
    pub const ALL: [Self; 3] = [Self::VanguardPower, Self::SkirmisherFlurry, Self::DirtyDuelistCrit];

    pub const fn name(self) -> &'static str {
        match self {
            Self::VanguardPower => "VANGUARD POWER",
            Self::SkirmisherFlurry => "SKIRMISHER FLURRY",
            Self::DirtyDuelistCrit => "DIRTY DUELIST CRIT",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::VanguardPower => "vanguard_power",
            Self::SkirmisherFlurry => "skirmisher_flurry",
            Self::DirtyDuelistCrit => "dirty_duelist_crit",
        }
    }
}

/// Equipped weapon family used to gate styles, Finesse, deflection, and damage kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeaponKind {
    Unarmed,
    MeleeOneHand,
    MeleeTwoHand,
    MeleeDualWield,
    LightsaberSingle,
    LightsaberDouble,
    LightsaberDual,
    BlasterPistol,
    BlasterDualPistols,
    BlasterRifle,
    HeavyRepeater,
}

impl WeaponKind {
    #[inline]
    pub const fn is_lightsaber(self) -> bool {
        matches!(self, Self::LightsaberSingle | Self::LightsaberDouble | Self::LightsaberDual)
    }

    #[inline]
    pub const fn is_melee_weapon(self) -> bool {
        matches!(self, Self::MeleeOneHand | Self::MeleeTwoHand | Self::MeleeDualWield)
    }

    #[inline]
    pub const fn is_any_melee(self) -> bool {
        self.is_lightsaber() || self.is_melee_weapon()
    }

    #[inline]
    pub const fn is_unarmed(self) -> bool {
        matches!(self, Self::Unarmed)
    }

    #[inline]
    pub const fn is_blaster(self) -> bool {
        matches!(
            self,
            Self::BlasterPistol | Self::BlasterDualPistols | Self::BlasterRifle | Self::HeavyRepeater
        )
    }

    /// Base D20 weapon critical threat probability before Keen, DEX, style, or feats.
    #[inline]
    pub const fn base_crit_threat(self) -> f32 {
        match self {
            Self::LightsaberSingle | Self::LightsaberDouble | Self::LightsaberDual => 0.10, // 19-20
            Self::MeleeOneHand | Self::MeleeTwoHand | Self::MeleeDualWield => 0.10,         // 19-20 vibroblade
            Self::Unarmed => 0.05,                                                          // 20
            Self::BlasterPistol | Self::BlasterDualPistols => 0.05,                         // 20
            Self::BlasterRifle | Self::HeavyRepeater => 0.05,                               // 20
        }
    }

    /// Canonical `DamageKind` produced by standard attacks with this weapon.
    #[inline]
    pub const fn default_damage_kind(self) -> DamageKind {
        if self.is_lightsaber() {
            DamageKind::EnergyLightsaber
        } else if self.is_blaster() {
            DamageKind::EnergyBlaster
        } else {
            DamageKind::PhysicalMelee
        }
    }
}

/// Strict SINGLE active combat style slot - exactly one form or discipline active at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActiveStyle {
    Lightsaber(LightsaberForm),
    Force(ForceFormKind),
    Unarmed(UnarmedDiscipline),
    Blaster(BlasterDiscipline),
    NonJediMelee(NonJediDiscipline),
}

/// Complete gameplay, UI tooltip, and combat-math descriptor for any [`ActiveStyle`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleDescriptor {
    pub name: &'static str,
    pub art_subtitle: &'static str,
    pub superpower: &'static str,
    pub restriction: &'static str,
    pub single_style_tip: &'static str,
    pub tempo: f32,
    pub atk_bonus: i32,
    pub atk_vs_saber_bonus: i32,
    pub dmg_bonus: i32,
    pub crit_threat_delta: f32,
    pub crit_mult: f32,
    pub parry_bonus_ms: f32,
    pub guard_break_mult: f32,
    pub def_1v1: i32,
    pub def_crowd: i32,
    pub blaster_deflect_bonus: i32,
    pub force_save_bonus: i32,
    pub posture_drain_mult: f32,
    pub bonus_apr: u8,
    pub fp_regen_mult: f32,
    pub fp_siphon_on_hit: f32,
    pub force_dmg_mult: f32,
    pub force_dmg_flat: i32,
    pub force_cost_mult: f32,
    pub force_dur_mult: f32,
    pub opp_force_save_delta: i32,
    /// Discount multiplier on Force casts woven directly out of a saber combo (`0.85` for Niman!).
    pub saber_to_force_cost_mult: f32,
    /// Multiplier for ranged blaster damage (`1.0` default; boosted by Sniper/Vanguard).
    pub ranged_dmg_mult: f32,
}

impl StyleDescriptor {
    /// Effective in-combat Force Point regeneration per second (`BASE_COMBAT_FP_REGEN_PER_S * fp_regen_mult`).
    #[inline]
    pub fn combat_fp_regen_per_s(&self) -> f32 {
        BASE_COMBAT_FP_REGEN_PER_S * self.fp_regen_mult
    }

    /// Force Point siphon restored on a Force Power kill (`+6.0 FP` in `ForceFormKind::Affinity`).
    #[inline]
    pub fn fp_siphon_on_force_kill(&self) -> f32 {
        self.fp_siphon_on_hit
    }

    /// Effective defense modifier against either the primary engaged target or flanking crowd foes.
    #[inline]
    pub const fn net_defense(&self, vs_primary_target: bool) -> i32 {
        if vs_primary_target { self.def_1v1 } else { self.def_crowd }
    }

    /// Effective Perfect Parry window in milliseconds before INT tactical bonus.
    #[inline]
    pub fn base_parry_window_ms(&self) -> f32 {
        (BASE_PARRY_WINDOW_MS + self.parry_bonus_ms).max(120.0)
    }
}

impl ActiveStyle {
    /// Returns the full authentic combat & HUD descriptor for this active style.
    pub const fn descriptor(self) -> StyleDescriptor {
        match self {
            // ---------------- Lightsaber Forms (0x102..=0x108) ----------------
            Self::Lightsaber(LightsaberForm::ShiiCho) => StyleDescriptor {
                name: "FORM I // SHII-CHO",
                art_subtitle: "Way of the Sarlacc - Determination",
                superpower: "+3 Crowd Defense, +1 Attack, wide sweeping arcs & steady posture control",
                restriction: "No 1v1 defense bonus or specialized crit multiplier",
                single_style_tip: "Swap to Shii-Cho when surrounded; switch to Makashi/Shien for 1v1 duels",
                tempo: 0.86,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.0,
                def_1v1: 0,
                def_crowd: 3,
                blaster_deflect_bonus: 1,
                force_save_bonus: 0,
                posture_drain_mult: 0.90,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Lightsaber(LightsaberForm::Makashi) => StyleDescriptor {
                name: "FORM II // MAKASHI",
                art_subtitle: "Way of the Ysalamiri - Contention",
                superpower: "+3 Attack vs Lightsabers, +3 Saber Damage, +2 Force Save & +25 ms Parry",
                restriction: "-2 Blaster Deflection; narrow fencing line lacks crowd sweep defense",
                single_style_tip: "Premier Sith/Jedi dueling blade; swap to Soresu/Shien under blaster fire",
                tempo: 0.90,
                atk_bonus: 0,
                atk_vs_saber_bonus: 3,
                dmg_bonus: 3,
                crit_threat_delta: 0.02,
                crit_mult: 2.0,
                parry_bonus_ms: 25.0,
                guard_break_mult: 1.0,
                def_1v1: 0,
                def_crowd: 0,
                blaster_deflect_bonus: -2,
                force_save_bonus: 2,
                posture_drain_mult: 0.85,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Lightsaber(LightsaberForm::Soresu) => StyleDescriptor {
                name: "FORM III // SORESU",
                art_subtitle: "Way of the Mynock - Resilience",
                superpower: "+80 ms Perfect Parry window, +4 Blaster Deflection, +2 1v1 Def, -35% Posture Drain",
                restriction: "-5% Crit Threat & deliberate 0.82x offensive tempo",
                single_style_tip: "Outlast boss flurries with effortless Perfect Parries, then swap to Shien to punish",
                tempo: 0.82,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: -0.05,
                crit_mult: 2.0,
                parry_bonus_ms: 80.0,
                guard_break_mult: 0.95,
                def_1v1: 2,
                def_crowd: 0,
                blaster_deflect_bonus: 4,
                force_save_bonus: 0,
                posture_drain_mult: 0.65,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Lightsaber(LightsaberForm::Ataru) => StyleDescriptor {
                name: "FORM IV // ATARU",
                art_subtitle: "Way of the Hawk-Bat - Aggression",
                superpower: "0.94x Acrobatic Tempo, +3 1v1 Defense & +5% Crit Threat",
                restriction: "-2 Crowd Defense, -1 Blaster Deflect & +15% Posture Drain if forced to block",
                single_style_tip: "Stay airborne and flanking; dodge instead of blocking when outnumbered",
                tempo: 0.94,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.05,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.05,
                def_1v1: 3,
                def_crowd: -2,
                blaster_deflect_bonus: -1,
                force_save_bonus: 0,
                posture_drain_mult: 1.15,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Lightsaber(LightsaberForm::Shien) => StyleDescriptor {
                name: "FORM V // SHIEN / DJEM SO",
                art_subtitle: "Way of the Krayt Dragon - Perseverance",
                superpower: "3.0x Crit Multiplier (4.0x Power Attack!), 1.40x Guard Break, +2 Atk & +4 Bolt Return",
                restriction: "-5 1v1 Def & slower 0.74x heavy swing commitment",
                single_style_tip: "Shatter guards and execute 3x/4x Keen crits; avoid trading hits head-on",
                tempo: 0.74,
                atk_bonus: 2,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 3.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.40,
                def_1v1: -5,
                def_crowd: 0,
                blaster_deflect_bonus: 4,
                force_save_bonus: 0,
                posture_drain_mult: 1.20,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Lightsaber(LightsaberForm::Niman) => StyleDescriptor {
                name: "FORM VI // NIMAN",
                art_subtitle: "Way of the Rancor - Moderation",
                superpower: "3.0x Combat FP Regen (7.5/s), -15% Saber-to-Force Weave Cost, +1 Atk/Def/F.Save",
                restriction: "No extreme offensive crit spike or Soresu fortress parry",
                single_style_tip: "Best seamless spellblade form - weave Push/Lightning mid-combo without swapping!",
                tempo: 0.86,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 2.0,
                parry_bonus_ms: 15.0,
                guard_break_mult: 1.0,
                def_1v1: 1,
                def_crowd: 1,
                blaster_deflect_bonus: 1,
                force_save_bonus: 1,
                posture_drain_mult: 0.92,
                bonus_apr: 0,
                fp_regen_mult: 3.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 0.85,
                ranged_dmg_mult: 1.0,
            },
            Self::Lightsaber(LightsaberForm::Juyo) => StyleDescriptor {
                name: "FORM VII // JUYO / VAAPAD",
                art_subtitle: "Way of the Vornskr - Ferocity",
                superpower: "0.98x Tempo, +1 Bonus Attack/Round, +12% Crit Threat & Vaapad Lightning Redirect (JWM/Marauder)",
                restriction: "-2 1v1 Def, -4 Crowd Def, -4 Force Save & +30% Posture Drain",
                single_style_tip: "Pure offensive blender; time Vaapad parries vs Force Lightning or swap out when low HP",
                tempo: 0.98,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.12,
                crit_mult: 2.0,
                parry_bonus_ms: -20.0,
                guard_break_mult: 1.15,
                def_1v1: -2,
                def_crowd: -4,
                blaster_deflect_bonus: -2,
                force_save_bonus: -4,
                posture_drain_mult: 1.30,
                bonus_apr: 1,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },

            // ---------------- Force Forms (0x109..=0x10c) ----------------
            Self::Force(ForceFormKind::Channel) => StyleDescriptor {
                name: "FORCE FORM // CHANNEL",
                art_subtitle: "Balanced Living Force Conduit",
                superpower: "3.5x Combat FP Regen (8.75/s), +3 Flat Force Damage, +2 Force Save & 1.0x FP Cost",
                restriction: "Replaces active Lightsaber Form bonuses while channeling",
                single_style_tip: "Reliable all-purpose Force stance with defensive saves and zero combat penalties",
                tempo: 0.88,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.0,
                def_1v1: 0,
                def_crowd: 0,
                blaster_deflect_bonus: 0,
                force_save_bonus: 2,
                posture_drain_mult: 1.0,
                bonus_apr: 0,
                fp_regen_mult: 3.5,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 3,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Force(ForceFormKind::Affinity) => StyleDescriptor {
                name: "FORCE FORM // AFFINITY",
                art_subtitle: "Relentless Hybrid & Siphon Engine",
                superpower: "6.0x Combat FP Regen (15.0/s) + +6 FP Siphon on Melee Hit or Force Kill",
                restriction: "-2 Melee Defense & +10% Posture Drain; no flat Force damage or Save bonus",
                single_style_tip: "Stay aggressive to fuel endless Force spam; swap to Channel/Soresu when taking fire",
                tempo: 0.90,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.0,
                def_1v1: -2,
                def_crowd: -2,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 1.10,
                bonus_apr: 0,
                fp_regen_mult: 6.0,
                fp_siphon_on_hit: 6.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Force(ForceFormKind::Potency) => StyleDescriptor {
                name: "FORCE FORM // POTENCY",
                art_subtitle: "Amplified Offensive Storm Conduit",
                superpower: "+30% Force Power Damage on Storm, Lightning, Wave, Kill & Death Field",
                restriction: "+20% FP Cost & -2 Melee Attack; no extra FP regeneration",
                single_style_tip: "Burst down groups with Potency Storm, then swap to Affinity or Saber Form to recover",
                tempo: 0.86,
                atk_bonus: -2,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.0,
                def_1v1: 0,
                def_crowd: 0,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 1.05,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.30,
                force_dmg_flat: 0,
                force_cost_mult: 1.20,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Force(ForceFormKind::Mastery) => StyleDescriptor {
                name: "FORCE FORM // MASTERY",
                art_subtitle: "Absolute Will & Prolonged Resonance",
                superpower: "+50% Buff/CC Duration & -2 Opponent Force Save (+2 effective DC!)",
                restriction: "-4 Own Force Save & +20% FP Cost",
                single_style_tip: "Cast Master Speed/Valor & Insanity/Stasis in Mastery, then swap out vs enemy casters",
                tempo: 0.86,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.0,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.0,
                def_1v1: 0,
                def_crowd: 0,
                blaster_deflect_bonus: 0,
                force_save_bonus: -4,
                posture_drain_mult: 1.05,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.20,
                force_dur_mult: 1.50,
                opp_force_save_delta: -2,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },

            // ---------------- Unarmed Martial Arts Disciplines ----------------
            Self::Unarmed(UnarmedDiscipline::EchaniBoxing) => StyleDescriptor {
                name: "UNARMED // ECHANI BOXING",
                art_subtitle: "Precision Read-and-Counter Combat Art",
                superpower: "+2 Attack, +2 Damage, +2 1v1 Def, +35 ms Parry & crisp 0.94x footwork",
                restriction: "Requires empty hands; no lightsaber bolt deflection without Force Deflection",
                single_style_tip: "All-around Echani duel stance - pair with Unarmed Specialist d4 scaling",
                tempo: 0.94,
                atk_bonus: 2,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 2,
                crit_threat_delta: 0.04,
                crit_mult: 2.0,
                parry_bonus_ms: 35.0,
                guard_break_mult: 1.10,
                def_1v1: 2,
                def_crowd: 1,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 0.85,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Unarmed(UnarmedDiscipline::WingChunCenterline) => StyleDescriptor {
                name: "UNARMED // WING CHUN",
                art_subtitle: "Centerline Trapping & Chain-Punch Mastery",
                superpower: "1.04x Rapid Tempo, +1 Bonus Attack, +4 1v1 Def, +70 ms Parry & -30% Posture Drain",
                restriction: "Short centerline reach & lower per-hit poise break",
                single_style_tip: "Shut down aggressive melee duelists with chain-traps and tight parries",
                tempo: 1.04,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.02,
                crit_mult: 2.0,
                parry_bonus_ms: 70.0,
                guard_break_mult: 0.95,
                def_1v1: 4,
                def_crowd: 0,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 0.70,
                bonus_apr: 1,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Unarmed(UnarmedDiscipline::TempestCapoeira) => StyleDescriptor {
                name: "UNARMED // TEMPEST CAPOEIRA",
                art_subtitle: "Acrobatic Sweeps & Whirling Crowd Kicks",
                superpower: "1.00x Fluid Tempo, +3 Crowd Def, +8% Crit Threat, 2.25x Crit & 1.20x Guard Break",
                restriction: "Lighter guard stability (+5% posture drain) if caught mid-spin",
                single_style_tip: "Target Legs for tripping sweeps and flow smoothly around multiple enemies",
                tempo: 1.00,
                atk_bonus: 0,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 2,
                crit_threat_delta: 0.08,
                crit_mult: 2.25,
                parry_bonus_ms: 10.0,
                guard_break_mult: 1.20,
                def_1v1: 1,
                def_crowd: 3,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 1.05,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::Unarmed(UnarmedDiscipline::TerasKasiEightLimbs) => StyleDescriptor {
                name: "UNARMED // TERAS KASI",
                art_subtitle: "Art of Steel Hands - Eight Limbs Jedi-Hunter",
                superpower: "+5 Unarmed Damage, 1.45x Guard Crush, 2.5x Crit & +4 Force Save vs Mind/Force",
                restriction: "-1 Crowd Defense & heavier 0.88x elbow/knee commitment",
                single_style_tip: "Shatter Force-user guards and resist Sith mental powers with bare fists",
                tempo: 0.88,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 5,
                crit_threat_delta: 0.05,
                crit_mult: 2.5,
                parry_bonus_ms: 20.0,
                guard_break_mult: 1.45,
                def_1v1: 0,
                def_crowd: -1,
                blaster_deflect_bonus: 0,
                force_save_bonus: 4,
                posture_drain_mult: 0.80,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },

            // ---------------- Blaster Gun-Fu Disciplines ----------------
            Self::Blaster(BlasterDiscipline::GunslingerFan) => StyleDescriptor {
                name: "GUN-FU // GUNSLINGER FAN",
                art_subtitle: "Agile Run-and-Gun & Snappy Quick-Draw Cadence",
                superpower: "1.15x Fire Tempo, Tighter Moving-Fire Aim (-1 AB vs -3) & Agile Strafing (+2 Def)",
                restriction: "0.90x per-bolt dmg; Rapid bursts require Rapid Shot feats",
                single_style_tip: "Stay mobile with lighter run-and-gun penalties & tactical Quick-Draw rolls",
                tempo: 1.15,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.05,
                crit_mult: 2.0,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.00,
                def_1v1: 2,
                def_crowd: 2,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 0.90,
                bonus_apr: 1,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 0.90,
            },
            Self::Blaster(BlasterDiscipline::MarksmanSniper) => StyleDescriptor {
                name: "GUN-FU // MARKSMAN SNIPER",
                art_subtitle: "High-Crit Precision Weaver Aim & Deadeye Killshots",
                superpower: "1.14x Ranged Dmg, +4 Accuracy, +14% Crit, 2.35x Headshot Crit & Instant [Y] Sniper Shot",
                restriction: "Deliberate 0.76x aimed draw & -2 Crowd Defense",
                single_style_tip: "Plant your feet for pinpoint shots -- tap [Y] for piercing Deadeye killshots & crit stuns",
                tempo: 0.76,
                atk_bonus: 4,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 3,
                crit_threat_delta: 0.14,
                crit_mult: 2.35,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.30,
                def_1v1: -1,
                def_crowd: -2,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 1.15,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.14,
            },
            Self::Blaster(BlasterDiscipline::VanguardSuppress) => StyleDescriptor {
                name: "GUN-FU // VANGUARD SUPPRESS",
                art_subtitle: "Heavy Overcharged Damage & Guard-Shatter Barrage",
                superpower: "1.30x Heavy Bolt Dmg, 1.65x Guard/Shield Break & Capped Suppressive Pin Slow",
                restriction: "0.88x braced cadence & standard 2.1x crit; trades speed for raw stopping power",
                single_style_tip: "Crush enemy shields & posture at range with overcharged Power Blasts",
                tempo: 0.88,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 4,
                crit_threat_delta: 0.0,
                crit_mult: 2.1,
                parry_bonus_ms: 0.0,
                guard_break_mult: 1.65,
                def_1v1: 1,
                def_crowd: 2,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 0.78,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.30,
            },

            // ---------------- Non-Jedi Melee Disciplines ----------------
            Self::NonJediMelee(NonJediDiscipline::VanguardPower) => StyleDescriptor {
                name: "MELEE // VANGUARD POWER",
                art_subtitle: "Heavy Damage Build -- Guard-Crushing Cleaves",
                superpower: "+32% Raw Damage, +6 Flat Dmg, 1.75x Guard Crush, Heavy Knockback & -28% Posture Drain",
                restriction: "Deliberate 0.80x weighty swings; trades speed for devastating impact",
                single_style_tip: "Shatter shields and guards in heavy cleaves with massive raw damage per blow",
                tempo: 0.80,
                atk_bonus: 1,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 6,
                crit_threat_delta: 0.0,
                crit_mult: 2.3,
                parry_bonus_ms: 25.0,
                guard_break_mult: 1.75,
                def_1v1: 1,
                def_crowd: 2,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 0.72,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::NonJediMelee(NonJediDiscipline::SkirmisherFlurry) => StyleDescriptor {
                name: "MELEE // SKIRMISHER FLURRY",
                art_subtitle: "Fast Attack Build -- Blazing Multi-Strike Flurry",
                superpower: "1.24x Attack Speed, +1 Extra Flurry Strike per Swing, +2 Atk & +2 1v1 Def",
                restriction: "Lighter per-hit damage (0.76x x2 strikes); shines via relentless attack speed",
                single_style_tip: "Overwhelm enemies with blazing double-hits, fast cancels & rapid Flurry Shred",
                tempo: 1.24,
                atk_bonus: 2,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 0,
                crit_threat_delta: 0.04,
                crit_mult: 2.0,
                parry_bonus_ms: 20.0,
                guard_break_mult: 0.95,
                def_1v1: 2,
                def_crowd: 1,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 0.95,
                bonus_apr: 1,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
            Self::NonJediMelee(NonJediDiscipline::DirtyDuelistCrit) => StyleDescriptor {
                name: "MELEE // DIRTY DUELIST",
                art_subtitle: "Crit Build -- Surgical Weakpoints & Crit Stun",
                superpower: "+16% Crit Threat, 2.40x Crit Multiplier, Crit-Triggered Stun & Precision Strikes",
                restriction: "-1 Crowd Defense; spikes dramatically on crits, flanks & stunned foes",
                single_style_tip: "Fish for frequent 2.40x surgical crits and stun-lock duelists on flank openings",
                tempo: 0.98,
                atk_bonus: 2,
                atk_vs_saber_bonus: 0,
                dmg_bonus: 2,
                crit_threat_delta: 0.16,
                crit_mult: 2.40,
                parry_bonus_ms: 15.0,
                guard_break_mult: 1.10,
                def_1v1: 2,
                def_crowd: -1,
                blaster_deflect_bonus: 0,
                force_save_bonus: 0,
                posture_drain_mult: 1.05,
                bonus_apr: 0,
                fp_regen_mult: 1.0,
                fp_siphon_on_hit: 0.0,
                force_dmg_mult: 1.0,
                force_dmg_flat: 0,
                force_cost_mult: 1.0,
                force_dur_mult: 1.0,
                opp_force_save_delta: 0,
                saber_to_force_cost_mult: 1.0,
                ranged_dmg_mult: 1.0,
            },
        }
    }

    /// True if this style grants Vaapad lightning-redirect for the character's class pair.
    ///
    /// Authentic TSL prestige rule: `LightsaberForm::Juyo` unlocks Vaapad lightning-redirect
    /// specifically for `JediWeaponMaster` and `SithMarauder`!
    #[inline]
    pub const fn vaapad_redirect_active(
        self,
        base_class: KotorClass,
        prestige_class: Option<KotorClass>,
    ) -> bool {
        if !matches!(self, Self::Lightsaber(LightsaberForm::Juyo)) {
            return false;
        }
        base_class.unlocks_vaapad_redirect()
            || matches!(
                prestige_class,
                Some(KotorClass::JediWeaponMaster | KotorClass::SithMarauder)
            )
    }

    #[inline]
    pub const fn is_lightsaber(self) -> bool {
        matches!(self, Self::Lightsaber(_))
    }

    #[inline]
    pub const fn is_force(self) -> bool {
        matches!(self, Self::Force(_))
    }

    #[inline]
    pub const fn is_unarmed(self) -> bool {
        matches!(self, Self::Unarmed(_))
    }

    #[inline]
    pub const fn is_blaster(self) -> bool {
        matches!(self, Self::Blaster(_))
    }

    #[inline]
    pub const fn is_non_jedi_melee(self) -> bool {
        matches!(self, Self::NonJediMelee(_))
    }

    /// Canonical lowercase identifier for config/HUD/telemetry serialization.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Lightsaber(f) => f.slug(),
            Self::Force(f) => f.slug(),
            Self::Unarmed(d) => d.slug(),
            Self::Blaster(d) => d.slug(),
            Self::NonJediMelee(d) => d.slug(),
        }
    }
}

// ============================================================================
// 3b. 3-Layer Simultaneous Form Stacking (`LayeredStyleState`)
// ============================================================================

/// Layer 1 of [`LayeredStyleState`]: primary weapon or martial form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeaponFormLayer {
    Lightsaber(LightsaberForm),
    Unarmed(UnarmedDiscipline),
    Blaster(BlasterDiscipline),
    NonJediMelee(NonJediDiscipline),
}

impl WeaponFormLayer {
    #[inline]
    pub const fn as_active_style(self) -> ActiveStyle {
        match self {
            Self::Lightsaber(f) => ActiveStyle::Lightsaber(f),
            Self::Unarmed(d) => ActiveStyle::Unarmed(d),
            Self::Blaster(d) => ActiveStyle::Blaster(d),
            Self::NonJediMelee(d) => ActiveStyle::NonJediMelee(d),
        }
    }

    #[inline]
    pub const fn descriptor(self) -> StyleDescriptor {
        self.as_active_style().descriptor()
    }
}

/// Layer 2 of [`LayeredStyleState`]: optional Feat Discipline form stacking cleanly with
/// Lightsaber Forms, Unarmed Disciplines, Non-Jedi Melee, and Blasters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FeatFormKind {
    /// Power Attack / Power Blast discipline: poise shatter, flat damage, heavy-only crit burst.
    Power,
    /// Flurry / Rapid Shot discipline: faster tempo and extra attack cadence.
    Flurry,
    /// Critical Strike / Sniper Shot discipline: expanded crit threat & bounded crit mult bonus.
    Critical,
}

impl FeatFormKind {
    pub const ALL: [Self; 3] = [Self::Power, Self::Flurry, Self::Critical];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Power => "FEAT FORM // POWER",
            Self::Flurry => "FEAT FORM // FLURRY",
            Self::Critical => "FEAT FORM // CRITICAL",
        }
    }

    /// Weapon-aware display label for 3-Page Style Wheel Page 1 (`FEAT FORMS`).
    pub const fn weapon_label(self, weapon: WeaponKind) -> &'static str {
        match (self, weapon.is_blaster()) {
            (Self::Power, false) => "POWER ATTACK",
            (Self::Flurry, false) => "FLURRY",
            (Self::Critical, false) => "CRITICAL STRIKE",
            (Self::Power, true) => "POWER BLAST",
            (Self::Flurry, true) => "RAPID SHOT",
            (Self::Critical, true) => "SNIPER SHOT",
        }
    }

    pub const fn from_non_jedi(disc: NonJediDiscipline) -> Self {
        match disc {
            NonJediDiscipline::VanguardPower => Self::Power,
            NonJediDiscipline::SkirmisherFlurry => Self::Flurry,
            NonJediDiscipline::DirtyDuelistCrit => Self::Critical,
        }
    }

    pub const fn from_blaster(disc: BlasterDiscipline) -> Self {
        match disc {
            BlasterDiscipline::VanguardSuppress => Self::Power,
            BlasterDiscipline::GunslingerFan => Self::Flurry,
            BlasterDiscipline::MarksmanSniper => Self::Critical,
        }
    }

    /// Returns the character's owned feat chain tier (`0..=3`) for this feat form & weapon.
    #[inline]
    pub const fn feat_tier_for(self, weapon: WeaponKind, passives: &ClassPassives) -> u8 {
        if weapon.is_blaster() {
            match self {
                Self::Power => passives.power_blast_tier,
                Self::Flurry => passives.rapid_shot_tier,
                Self::Critical => passives.sniper_shot_tier,
            }
        } else {
            match self {
                Self::Power => passives.power_attack_tier,
                Self::Flurry => passives.flurry_tier,
                Self::Critical => passives.critical_strike_tier,
            }
        }
    }
}

/// Composable 3-Layer Simultaneous Form Stack:
/// 1. `weapon_form`: active Lightsaber Form I-VII, Unarmed Discipline, Blaster Discipline, or Melee Discipline.
/// 2. `feat_form`: optional active Feat Form (`Power` / `Flurry` / `Critical`) gated by feat tier (`1..=3`).
/// 3. `force_form`: optional active Force Form (`Channel` / `Affinity` / `Potency` / `Mastery`) running
///    simultaneously with a Lightsaber or Unarmed form without mutating/replacing it!
///
/// Overlapping multipliers (`crit_mult`, `crit_threat_delta`, `guard_break_mult`, `fp_regen_mult`,
/// `tempo`, `ranged_dmg_mult`) normalize cleanly with diminishing overlap so every layer stays
/// genuinely impactful while eliminating exponential multiplier blowout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayeredStyleState {
    pub weapon_form: WeaponFormLayer,
    pub feat_form: Option<FeatFormKind>,
    /// Owned feat tier (`1..=3`) backing `feat_form`; clamped to `1..=3` when `feat_form.is_some()`.
    pub feat_tier: u8,
    pub force_form: Option<ForceFormKind>,
}

impl LayeredStyleState {
    /// Builds a 1-layer stack containing only `weapon_form`.
    #[inline]
    pub const fn weapon_only(weapon_form: WeaponFormLayer) -> Self {
        Self {
            weapon_form,
            feat_form: None,
            feat_tier: 0,
            force_form: None,
        }
    }

    /// Converts any legacy single-slot [`ActiveStyle`] cleanly into a [`LayeredStyleState`].
    #[inline]
    pub const fn from_active_style(style: ActiveStyle, fallback_weapon: WeaponFormLayer) -> Self {
        match style {
            ActiveStyle::Lightsaber(f) => Self::weapon_only(WeaponFormLayer::Lightsaber(f)),
            ActiveStyle::Unarmed(d) => Self::weapon_only(WeaponFormLayer::Unarmed(d)),
            ActiveStyle::Blaster(d) => Self::weapon_only(WeaponFormLayer::Blaster(d)),
            ActiveStyle::NonJediMelee(d) => Self::weapon_only(WeaponFormLayer::NonJediMelee(d)),
            ActiveStyle::Force(ff) => Self {
                weapon_form: fallback_weapon,
                feat_form: None,
                feat_tier: 0,
                force_form: Some(ff),
            },
        }
    }

    /// Attaches an optional Feat Form layer (`tier` clamped to `1..=3`).
    #[inline]
    pub const fn with_feat_form(mut self, feat: FeatFormKind, tier: u8) -> Self {
        self.feat_form = Some(feat);
        self.feat_tier = if tier == 0 { 1 } else if tier > 3 { 3 } else { tier };
        self
    }

    /// Attaches an optional simultaneous Force Form layer.
    #[inline]
    pub const fn with_force_form(mut self, force: ForceFormKind) -> Self {
        self.force_form = Some(force);
        self
    }

    /// Returns the primary legacy [`ActiveStyle`] for backwards-compatible HUD/animation callers.
    #[inline]
    pub const fn primary_active_style(self) -> ActiveStyle {
        self.weapon_form.as_active_style()
    }

    /// Extra heavy-only critical multiplier contribution from `FeatFormKind::Power` (`0.0` on light hits!).
    #[inline]
    pub const fn feat_heavy_only_crit_add(self) -> f32 {
        match self.feat_form {
            Some(FeatFormKind::Power) => match self.feat_tier {
                0 | 1 => 0.15,
                2 => 0.25,
                _ => 0.35,
            },
            _ => 0.0,
        }
    }

    /// Computes the combined, normalized [`StyleDescriptor`] across all active layers without
    /// exponential multiplier blowout!
    pub fn combined_descriptor(self) -> StyleDescriptor {
        let mut out = self.weapon_form.descriptor();

        // Layer 2: Optional Feat Form (Power / Flurry / Critical), scaled by feat_tier (1..=3).
        if let Some(feat) = self.feat_form {
            let t = self.feat_tier.clamp(1, 3);
            // Authentic KOTOR II Feat Form trade-offs (never free stacking without real AB/AC cost!):
            // - Power Attack: -3 AB across all tiers (plus lighter guard penalty), heavy-only crit burst
            // - Flurry: -4 AB/-4 AC (I), -2 AB/-2 AC (II), -1 AB/-1 AC (III) for faster cadence/extra APR
            // - Critical Strike: -5 AC across all tiers, zero free flat dmg, diminishing crit overlap
            let (
                tempo_delta,
                atk_delta,
                dmg_delta,
                crit_threat_add,
                crit_mult_add,
                gb_excess,
                def_1v1_delta,
                def_crowd_delta,
                posture_delta,
                apr_add,
                ranged_excess,
            ) = match feat {
                FeatFormKind::Power => {
                    let (dmg, gb, def_pen, ranged) = match t {
                        1 => (2, 0.18f32, -2, 0.06f32),
                        2 => (4, 0.26f32, -1, 0.10f32),
                        _ => (6, 0.34f32, -1, 0.14f32),
                    };
                    (-0.06f32, -3, dmg, 0.0f32, 0.0f32, gb, def_pen, def_pen, -0.05f32, 0u8, ranged)
                }
                FeatFormKind::Flurry => {
                    let (tempo, atk, def_pen, apr) = match t {
                        1 => (0.08f32, -4, -4, 0u8),
                        2 => (0.12f32, -2, -2, 1u8),
                        _ => (0.15f32, -1, -1, 1u8),
                    };
                    (tempo, atk, 0, 0.0f32, 0.0f32, -0.05f32, def_pen, def_pen, 0.05f32, apr, 0.0f32)
                }
                FeatFormKind::Critical => {
                    let (ct, cm) = match t {
                        1 => (0.05f32, 0.15f32),
                        2 => (0.08f32, 0.25f32),
                        _ => (0.12f32, 0.35f32),
                    };
                    (0.0f32, 0, 0, ct, cm, 0.04f32, -5, -5, 0.08f32, 0u8, 0.04f32)
                }
            };

            out.tempo = (out.tempo + tempo_delta).clamp(0.68, 1.32);
            out.atk_bonus += atk_delta;
            out.dmg_bonus += dmg_delta;
            out.def_1v1 += def_1v1_delta;
            out.def_crowd += def_crowd_delta;
            out.bonus_apr = out.bonus_apr.saturating_add(apr_add).min(2);

            // Diminishing overlap on positive crit threat so stacked crit builds stay bounded.
            let threat_blend = if out.crit_threat_delta > 0.0 && crit_threat_add > 0.0 {
                crit_threat_add * 0.65
            } else {
                crit_threat_add
            };
            out.crit_threat_delta = (out.crit_threat_delta + threat_blend).clamp(-0.10, 0.28);

            // Normalized crit multiplier: excess over 2.0x diminishes when overlapping (never multiplies!).
            let base_crit_excess = (out.crit_mult - 2.0).max(0.0);
            let add_crit_excess = if base_crit_excess > 0.0 {
                crit_mult_add * 0.50
            } else {
                crit_mult_add
            };
            out.crit_mult = (2.0 + base_crit_excess + add_crit_excess).min(3.50);

            // Additive normalized guard-break & ranged multipliers (capped, zero exponential compounding).
            let gb_blend = if out.guard_break_mult > 1.0 && gb_excess > 0.0 {
                gb_excess * 0.70
            } else {
                gb_excess
            };
            out.guard_break_mult = (out.guard_break_mult + gb_blend).clamp(0.75, 2.05);
            out.posture_drain_mult = (out.posture_drain_mult + posture_delta).clamp(0.50, 1.55);

            let ranged_blend = if out.ranged_dmg_mult > 1.0 && ranged_excess > 0.0 {
                ranged_excess * 0.60
            } else {
                ranged_excess
            };
            out.ranged_dmg_mult = (out.ranged_dmg_mult + ranged_blend).clamp(0.80, 1.45);
        }

        // Layer 3: Optional simultaneous Force Form (Channel / Affinity / Potency / Mastery).
        if let Some(force) = self.force_form {
            let f = ActiveStyle::Force(force).descriptor();
            out.atk_bonus += f.atk_bonus;
            out.def_1v1 += f.def_1v1;
            out.def_crowd += f.def_crowd;
            out.force_save_bonus += f.force_save_bonus;
            out.force_dmg_flat += f.force_dmg_flat;
            out.opp_force_save_delta += f.opp_force_save_delta;
            out.fp_siphon_on_hit += f.fp_siphon_on_hit;
            out.posture_drain_mult =
                (out.posture_drain_mult + (f.posture_drain_mult - 1.0)).clamp(0.50, 1.55);

            // Normalized FP regen: Niman (3.0x) + Affinity (6.0x) blends cleanly (6.70x) instead of 18x!
            let hi_fp = out.fp_regen_mult.max(f.fp_regen_mult);
            let lo_fp = out.fp_regen_mult.min(f.fp_regen_mult);
            out.fp_regen_mult = if lo_fp > 1.0 {
                hi_fp + (lo_fp - 1.0) * 0.35
            } else {
                hi_fp
            };

            out.force_dmg_mult =
                (1.0 + (out.force_dmg_mult - 1.0) + (f.force_dmg_mult - 1.0)).clamp(0.80, 1.45);
            out.force_cost_mult =
                (1.0 + (out.force_cost_mult - 1.0) + (f.force_cost_mult - 1.0)).clamp(0.75, 1.40);
            out.force_dur_mult = out.force_dur_mult.max(f.force_dur_mult);
        }

        out
    }
}

/// Validates all 3 layers of [`LayeredStyleState`] against `(weapon_kind, eligibility, passives)`.
pub fn can_use_layered_style(
    layered: &LayeredStyleState,
    weapon_kind: WeaponKind,
    eligibility: &FormEligibility,
    passives: &ClassPassives,
) -> Result<(), &'static str> {
    can_use_style(layered.weapon_form.as_active_style(), weapon_kind, eligibility)?;
    if let Some(feat) = layered.feat_form {
        if feat.feat_tier_for(weapon_kind, passives) == 0 {
            return Err("Feat Form requires at least Tier I of the matching combat feat chain");
        }
    }
    if let Some(force) = layered.force_form {
        can_use_style(ActiveStyle::Force(force), weapon_kind, eligibility)?;
    }
    Ok(())
}

// ============================================================================
// 4. Authentic KOTOR II Form Unlock & Gating Engine (`FormEligibility`)
// ============================================================================

/// Earned unarmed martial arts progression inputs (feats + live combat milestones).
///
/// A fresh Lv1 Exile starts with **ONLY `UnarmedDiscipline::EchaniBoxing` unlocked**;
/// `WingChunCenterline`, `TempestCapoeira`, and `TerasKasiEightLimbs` unlock through
/// Unarmed Specialist tiers, Cantina Brawler, Echani Strike, Handmaiden sparring bouts,
/// the `207tel` Underground Boxing Ring, or the Mandalorian Battle Circle!
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnarmedMilestones {
    /// Unarmed Specialist tier (`0..=8`: Jedi auto-progression at L2,6,10,14,18,22,26,30 or feats).
    pub unarmed_specialist_tier: u8,
    /// Echani Strike feat rank (`0..=3`: feats `0xd1..=0xd3`).
    pub echani_strike_tier: u8,
    /// Project Redemption `Cantina Brawler` feat (`0x10e`).
    pub has_cantina_brawler: bool,
    /// Completed Handmaiden (Brianna) Ebon Hawk sparring bouts (`0..=3`).
    pub handmaiden_sparring_tier: u8,
    /// Completed `207tel` Underground Boxing Ring / Dojo bouts (`0..=3`).
    pub telos_boxing_ring_tier: u8,
    /// Completed Dxun Mandalorian Battle Circle trial.
    pub battle_circle_completed: bool,
}

/// Decoded boolean mask of all 4 Unarmed Martial Arts disciplines unlocked by a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnlockedUnarmedSet {
    /// Indexed by `UnarmedDiscipline::ALL` (`0=Echani, 1=WingChun, 2=Capoeira, 3=TerasKasi`).
    pub disciplines: [bool; 4],
}

impl Default for UnlockedUnarmedSet {
    /// Starter Exile begins with ONLY `UnarmedDiscipline::EchaniBoxing` unlocked!
    fn default() -> Self {
        Self {
            disciplines: [true, false, false, false],
        }
    }
}

impl UnlockedUnarmedSet {
    #[inline]
    pub const fn from_milestones(m: UnarmedMilestones) -> Self {
        let wing_chun = m.unarmed_specialist_tier >= 2
            || m.has_cantina_brawler
            || m.echani_strike_tier >= 2
            || m.handmaiden_sparring_tier >= 1
            || m.telos_boxing_ring_tier >= 1
            || m.battle_circle_completed;
        let capoeira = m.unarmed_specialist_tier >= 4
            || (m.has_cantina_brawler
                && (m.unarmed_specialist_tier >= 2
                    || m.echani_strike_tier >= 2
                    || m.handmaiden_sparring_tier >= 1
                    || m.telos_boxing_ring_tier >= 1))
            || m.echani_strike_tier >= 3
            || m.handmaiden_sparring_tier >= 2
            || m.telos_boxing_ring_tier >= 2
            || m.battle_circle_completed;
        let teras_kasi = m.unarmed_specialist_tier >= 6
            || (m.has_cantina_brawler && m.unarmed_specialist_tier >= 4)
            || m.handmaiden_sparring_tier >= 3
            || m.telos_boxing_ring_tier >= 3
            || m.battle_circle_completed;
        Self {
            disciplines: [true, wing_chun, capoeira, teras_kasi],
        }
    }

    #[inline]
    pub const fn has(&self, disc: UnarmedDiscipline) -> bool {
        self.disciplines[match disc {
            UnarmedDiscipline::EchaniBoxing => 0,
            UnarmedDiscipline::WingChunCenterline => 1,
            UnarmedDiscipline::TempestCapoeira => 2,
            UnarmedDiscipline::TerasKasiEightLimbs => 3,
        }]
    }
}

/// Inputs determining exact KOTOR II Tier 1 (Jedi L11..14), Tier 2 (Jedi Masters 1..3),
/// earned Unarmed martial-arts progression, and savegame spell-table (`0x102..=0x10c`) form eligibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormEligibility {
    pub base_class: KotorClass,
    pub prestige_class: Option<KotorClass>,
    /// Total Jedi levels across base + prestige Jedi slots (`0` for pure non-Jedi).
    pub jedi_level: u8,
    /// Total Lost Jedi Masters trained with (`0..=3`).
    pub masters_completed: u8,
    /// How many of `masters_completed` were completed BEFORE taking `prestige_class` (`0..=3`).
    ///
    /// Enables authentic KOTOR II multiclass hybrids (e.g., Consular 15 -> Marauder 15 with
    /// `masters_before_prestige = 1`, `masters_completed = 3`, DS `< 50` learns Force Potency
    /// from Master 1 + Ataru & Juyo from Masters 2-3!).
    pub masters_before_prestige: u8,
    /// Character alignment (`0` = pure Dark Side, `50` = Neutral, `100` = pure Light Side).
    pub alignment: u8,
    /// Explicit form spells already present in the sim's known-spell list (`0x102..=0x10c`).
    pub known_form_spells: Vec<u16>,
    /// Earned unarmed discipline milestones & feat progression (defaults to Echani Boxing only at Lv1!).
    pub unarmed_milestones: UnarmedMilestones,
}

/// Decoded boolean mask of all 7 Lightsaber Forms and 4 Force Forms unlocked by a character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnlockedFormSet {
    /// Indexed by `LightsaberForm::ALL` (`0=ShiiCho .. 6=Juyo`).
    pub lightsaber: [bool; 7],
    /// Indexed by `ForceFormKind::ALL` (`0=Channel, 1=Affinity, 2=Potency, 3=Mastery`).
    pub force: [bool; 4],
}

impl UnlockedFormSet {
    #[inline]
    fn ls_index(form: LightsaberForm) -> usize {
        match form {
            LightsaberForm::ShiiCho => 0,
            LightsaberForm::Makashi => 1,
            LightsaberForm::Soresu => 2,
            LightsaberForm::Ataru => 3,
            LightsaberForm::Shien => 4,
            LightsaberForm::Niman => 5,
            LightsaberForm::Juyo => 6,
        }
    }

    #[inline]
    fn force_index(form: ForceFormKind) -> usize {
        match form {
            ForceFormKind::Channel => 0,
            ForceFormKind::Affinity => 1,
            ForceFormKind::Potency => 2,
            ForceFormKind::Mastery => 3,
        }
    }

    #[inline]
    pub const fn has_lightsaber(&self, form: LightsaberForm) -> bool {
        self.lightsaber[match form {
            LightsaberForm::ShiiCho => 0,
            LightsaberForm::Makashi => 1,
            LightsaberForm::Soresu => 2,
            LightsaberForm::Ataru => 3,
            LightsaberForm::Shien => 4,
            LightsaberForm::Niman => 5,
            LightsaberForm::Juyo => 6,
        }]
    }

    #[inline]
    pub const fn has_force(&self, form: ForceFormKind) -> bool {
        self.force[match form {
            ForceFormKind::Channel => 0,
            ForceFormKind::Affinity => 1,
            ForceFormKind::Potency => 2,
            ForceFormKind::Mastery => 3,
        }]
    }

    fn grant_spell(&mut self, spell_id: u16) {
        if let Some(ls) = LightsaberForm::from_id(spell_id) {
            self.lightsaber[Self::ls_index(ls)] = true;
        } else if let Some(ff) = ForceFormKind::from_id(spell_id) {
            self.force[Self::force_index(ff)] = true;
        }
    }

    fn has_spell(&self, spell_id: u16) -> bool {
        if let Some(ls) = LightsaberForm::from_id(spell_id) {
            self.has_lightsaber(ls)
        } else if let Some(ff) = ForceFormKind::from_id(spell_id) {
            self.has_force(ff)
        } else {
            false
        }
    }
}

impl FormEligibility {
    /// Convenience constructor accepting a slice of sim `known_form_spells` (`0x102..=0x10c`).
    pub fn new(
        base_class: KotorClass,
        prestige_class: Option<KotorClass>,
        jedi_level: u8,
        masters_completed: u8,
        masters_before_prestige: u8,
        alignment: u8,
        known_form_spells: &[u16],
    ) -> Self {
        let auto_unarmed_tier = if (base_class.is_jedi()
            || matches!(prestige_class, Some(p) if p.is_jedi()))
            && jedi_level >= 2
        {
            (((jedi_level - 2) / 4) + 1).min(8)
        } else {
            0
        };
        Self {
            base_class,
            prestige_class,
            jedi_level,
            masters_completed: masters_completed.min(3),
            masters_before_prestige: masters_before_prestige.min(masters_completed.min(3)),
            alignment: alignment.min(100),
            known_form_spells: known_form_spells.to_vec(),
            unarmed_milestones: UnarmedMilestones {
                unarmed_specialist_tier: auto_unarmed_tier,
                ..UnarmedMilestones::default()
            },
        }
    }

    /// Applies explicit unarmed combat milestones (Handmaiden sparring, `207tel` Boxing Ring,
    /// Dxun Battle Circle, etc.), keeping the highest tier across feats and class progression.
    pub fn with_unarmed_milestones(mut self, milestones: UnarmedMilestones) -> Self {
        self.unarmed_milestones.unarmed_specialist_tier = self
            .unarmed_milestones
            .unarmed_specialist_tier
            .max(milestones.unarmed_specialist_tier.min(8));
        self.unarmed_milestones.echani_strike_tier = self
            .unarmed_milestones
            .echani_strike_tier
            .max(milestones.echani_strike_tier.min(3));
        self.unarmed_milestones.has_cantina_brawler |= milestones.has_cantina_brawler;
        self.unarmed_milestones.handmaiden_sparring_tier = self
            .unarmed_milestones
            .handmaiden_sparring_tier
            .max(milestones.handmaiden_sparring_tier.min(3));
        self.unarmed_milestones.telos_boxing_ring_tier = self
            .unarmed_milestones
            .telos_boxing_ring_tier
            .max(milestones.telos_boxing_ring_tier.min(3));
        self.unarmed_milestones.battle_circle_completed |= milestones.battle_circle_completed;
        self
    }

    /// Extracts Unarmed Specialist I-VIII, Echani Strike I-III, and Cantina Brawler (`0x10e`)
    /// feats into [`Self::unarmed_milestones`].
    pub fn with_feats(mut self, feats: &[u16]) -> Self {
        let mut feat_unarmed = 0u8;
        for (i, fid) in (feat_id::UNARMED_SPECIALIST_1..=feat_id::UNARMED_SPECIALIST_8).enumerate() {
            if feats.contains(&fid) {
                feat_unarmed = (i as u8) + 1;
            }
        }
        let echani = if feats.contains(&feat_id::ECHANI_STRIKE_3) {
            3
        } else if feats.contains(&feat_id::ECHANI_STRIKE_2) {
            2
        } else if feats.contains(&feat_id::ECHANI_STRIKE_1) {
            1
        } else {
            0
        };
        self.unarmed_milestones.unarmed_specialist_tier =
            self.unarmed_milestones.unarmed_specialist_tier.max(feat_unarmed);
        self.unarmed_milestones.echani_strike_tier =
            self.unarmed_milestones.echani_strike_tier.max(echani);
        self.unarmed_milestones.has_cantina_brawler |= feats.contains(&feat_id::CANTINA_BRAWLER);
        self
    }

    /// Computes which of the 4 Unarmed Martial Arts disciplines are unlocked for this character.
    #[inline]
    pub const fn unlocked_unarmed(&self) -> UnlockedUnarmedSet {
        UnlockedUnarmedSet::from_milestones(self.unarmed_milestones)
    }

    #[inline]
    pub const fn has_unarmed_discipline(&self, disc: UnarmedDiscipline) -> bool {
        self.unlocked_unarmed().has(disc)
    }

    /// True if either `base_class` or `prestige_class` is Force-sensitive (`KotorClass::is_jedi`).
    #[inline]
    pub const fn is_jedi(&self) -> bool {
        self.base_class.is_jedi()
            || matches!(self.prestige_class, Some(p) if p.is_jedi())
    }

    /// Resolves the active Jedi class for Tier 1 (`Jedi L11..14`) automatic form progression.
    #[inline]
    const fn tier1_archetype(&self) -> Option<KotorClass> {
        if let Some(arch) = self.base_class.jedi_archetype() {
            Some(arch)
        } else if let Some(p) = self.prestige_class {
            p.jedi_archetype()
        } else {
            None
        }
    }

    /// Returns the exact KOTOR II Tier 2 Master training track `[master_1_or_2_a, master_1_or_2_b, capstone_master_3]`
    /// for `active_class` and `alignment` (`< 50` = Dark Side, `>= 50` = Light/Neutral).
    const fn tier2_track(active_class: KotorClass, alignment: u8) -> Option<[u16; 3]> {
        use form_spell_id::*;
        match active_class.jedi_archetype() {
            Some(KotorClass::JediGuardian) => Some([ATARU, SHIEN, JUYO]),
            Some(KotorClass::JediSentinel) => Some([SHIEN, ATARU, NIMAN]),
            Some(KotorClass::JediConsular) => {
                if alignment < 50 {
                    Some([FORCE_POTENCY, FORCE_AFFINITY, FORCE_MASTERY])
                } else {
                    Some([FORCE_AFFINITY, FORCE_POTENCY, FORCE_MASTERY])
                }
            }
            _ => None,
        }
    }

    /// Computes the exact set of Lightsaber Forms and Force Forms unlocked by this character.
    pub fn unlocked_forms(&self) -> UnlockedFormSet {
        let mut set = UnlockedFormSet::default();
        if !self.is_jedi() {
            return set;
        }

        // 1. Explicit sim/savegame known form spells (`0x102..=0x10c`)
        for &spell in &self.known_form_spells {
            set.grant_spell(spell);
        }

        // 2. Exact Tier 1 automatic forms (`Jedi L11..14`, `global_0084.c` / `rules/src/levelup.rs:980`)
        if let Some(archetype) = self.tier1_archetype() {
            use form_spell_id::*;
            let tier1_schedule: [(u8, u16); 4] = match archetype {
                KotorClass::JediGuardian => [
                    (11, SHII_CHO),
                    (12, MAKASHI),
                    (13, SORESU),
                    (14, FORCE_CHANNEL),
                ],
                KotorClass::JediConsular => [
                    (11, SHII_CHO),
                    (12, FORCE_CHANNEL),
                    (13, MAKASHI),
                    (14, SORESU),
                ],
                KotorClass::JediSentinel => [
                    (11, SHII_CHO),
                    (12, SORESU),
                    (13, FORCE_CHANNEL),
                    (14, MAKASHI),
                ],
                _ => [(255, 0); 4],
            };
            for (req_lvl, spell) in tier1_schedule {
                if self.jedi_level >= req_lvl {
                    set.grant_spell(spell);
                }
            }
        }

        // 3. Exact Tier 2 Master unlocks (`Masters 1..3` per `a_give_form.nss`)
        let total_masters = self.masters_completed.min(3);
        let pre_prestige = self.masters_before_prestige.min(total_masters);
        for master_idx in 1..=total_masters {
            let active_class = match self.prestige_class {
                Some(prestige) if master_idx > pre_prestige => prestige,
                Some(prestige) if !self.base_class.is_jedi() => prestige,
                _ => self.base_class,
            };

            let Some([first, second, capstone]) = Self::tier2_track(active_class, self.alignment) else {
                continue;
            };

            if master_idx == 3 {
                // Master 3 ALWAYS teaches the active class's capstone form (Juyo / Niman / Mastery).
                set.grant_spell(capstone);
            } else if !set.has_spell(first) {
                set.grant_spell(first);
            } else if !set.has_spell(second) {
                set.grant_spell(second);
            } else {
                set.grant_spell(capstone);
            }
        }

        set
    }

    #[inline]
    pub fn has_lightsaber_form(&self, form: LightsaberForm) -> bool {
        self.unlocked_forms().has_lightsaber(form)
    }

    #[inline]
    pub fn has_force_form(&self, form: ForceFormKind) -> bool {
        self.unlocked_forms().has_force(form)
    }

    /// Lists every legal [`ActiveStyle`] available for `weapon` under this character's eligibility.
    pub fn available_styles(&self, weapon: WeaponKind) -> Vec<ActiveStyle> {
        let mut out = Vec::new();
        let forms = self.unlocked_forms();

        if weapon.is_lightsaber() && self.is_jedi() {
            for ls in LightsaberForm::ALL {
                if forms.has_lightsaber(ls) {
                    out.push(ActiveStyle::Lightsaber(ls));
                }
            }
        }

        if self.is_jedi() {
            for ff in ForceFormKind::ALL {
                if forms.has_force(ff) {
                    out.push(ActiveStyle::Force(ff));
                }
            }
        }

        if weapon.is_unarmed() {
            let unarmed = self.unlocked_unarmed();
            for disc in UnarmedDiscipline::ALL {
                if unarmed.has(disc) {
                    out.push(ActiveStyle::Unarmed(disc));
                }
            }
        } else if weapon.is_blaster() {
            for disc in BlasterDiscipline::ALL {
                out.push(ActiveStyle::Blaster(disc));
            }
        } else if weapon.is_any_melee() {
            for disc in NonJediDiscipline::ALL {
                out.push(ActiveStyle::NonJediMelee(disc));
            }
        }

        out
    }

    /// Picks a sensible guaranteed-legal default [`ActiveStyle`] for `weapon`.
    pub fn default_style_for(&self, weapon: WeaponKind) -> ActiveStyle {
        if weapon.is_unarmed() {
            return ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing);
        }
        if weapon.is_blaster() {
            return ActiveStyle::Blaster(BlasterDiscipline::GunslingerFan);
        }
        if weapon.is_lightsaber() && self.is_jedi() {
            let forms = self.unlocked_forms();
            for preferred in [
                LightsaberForm::Juyo,
                LightsaberForm::Shien,
                LightsaberForm::Niman,
                LightsaberForm::Ataru,
                LightsaberForm::Makashi,
                LightsaberForm::Soresu,
                LightsaberForm::ShiiCho,
            ] {
                if forms.has_lightsaber(preferred) {
                    return ActiveStyle::Lightsaber(preferred);
                }
            }
        }
        ActiveStyle::NonJediMelee(NonJediDiscipline::VanguardPower)
    }
}

/// Hard-gating enforcement checking whether `style` is legal for `(weapon_kind, eligibility)`.
///
/// Enforces:
/// - `ActiveStyle::Lightsaber(_)` requires a Jedi class, an equipped lightsaber (`weapon_kind.is_lightsaber()`),
///   AND that exact form unlocked in `eligibility`.
/// - `ActiveStyle::Force(_)` requires a Jedi class AND that exact Force Form unlocked in `eligibility`.
/// - Non-Jedi classes (`Soldier`, `Scout`, `Scoundrel`) are strictly rejected from ALL Lightsaber and Force Forms,
///   while retaining full access to `NonJediMelee`, `Blaster`, and `Unarmed` disciplines!
pub fn can_use_style(
    style: ActiveStyle,
    weapon_kind: WeaponKind,
    eligibility: &FormEligibility,
) -> Result<(), &'static str> {
    match style {
        ActiveStyle::Lightsaber(form) => {
            if !eligibility.is_jedi() {
                return Err("Non-Jedi classes cannot use Lightsaber Forms");
            }
            if !weapon_kind.is_lightsaber() {
                return Err("Lightsaber Forms require an equipped lightsaber");
            }
            if !eligibility.has_lightsaber_form(form) {
                return Err("Lightsaber Form is not unlocked for this class/progression");
            }
            Ok(())
        }
        ActiveStyle::Force(form) => {
            if !eligibility.is_jedi() {
                return Err("Non-Jedi classes cannot use Force Forms");
            }
            if !eligibility.has_force_form(form) {
                return Err("Force Form is not unlocked for this class/progression");
            }
            Ok(())
        }
        ActiveStyle::Unarmed(disc) => {
            if !weapon_kind.is_unarmed() {
                return Err("Unarmed martial arts disciplines require empty hands");
            }
            if !eligibility.has_unarmed_discipline(disc) {
                return Err("Unarmed discipline is not yet unlocked via feats or martial milestones");
            }
            Ok(())
        }
        ActiveStyle::Blaster(_) => {
            if !weapon_kind.is_blaster() {
                return Err("Blaster Gun-Fu disciplines require an equipped blaster");
            }
            Ok(())
        }
        ActiveStyle::NonJediMelee(_) => {
            if !weapon_kind.is_any_melee() {
                return Err("Melee combat disciplines require an equipped melee weapon");
            }
            Ok(())
        }
    }
}

// ============================================================================
// 5. Authentic Class Passives, Alignment Mastery & Feat Profile (`ClassPassives`)
// ============================================================================

/// Alignment mastery threshold category (`LS >= 90`, `DS <= 10`, `Undivided` in `30..=70`, otherwise `Neutral`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlignmentMasterySide {
    Light,
    Neutral,
    Dark,
    Undivided,
}

/// Stacked Light/Dark/Undivided alignment mastery bonuses (`rules/src/effect_small.rs:546-660`).
///
/// - Vanilla LS (`>= 90`) & DS (`<= 10`): both base Jedi class and prestige Jedi class
///   independently grant their mastery bonus (`+3/+3 = +6` or `+1d8`/`+50 FP`), stacking cleanly.
/// - Undivided (`30..=70` / `35..=65`): Base `+1 CHA` Baseline / `+3 CHA` Mastery (`99d7f5e`),
///   stacking cleanly with Section 7.4 Prestige Mastery (`EchoDuelist +3 INT`, `EchoHistorian +3 WIS`,
///   `EchoManipulator +3 CHA`) for exact `+6` total 1:1 parity with vanilla LS/DS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlignmentMasteryBonus {
    pub side: Option<AlignmentMasterySide>,
    pub str_bonus: i32,
    pub dex_bonus: i32,
    pub con_bonus: i32,
    pub int_bonus: i32,
    pub wis_bonus: i32,
    pub cha_bonus: i32,
    pub max_fp_bonus: i32,
    /// Number of bonus `1d8` physical/combat damage dice (Dark Side Body mastery: `+1d8` per slot).
    pub damage_bonus_d8: u8,
}

/// Live Section 7.3 + 7.4 Undivided (Purple) Mastery state carried on [`ClassBuildProfile`].
/// Default (`all zeros / None`) preserves 100% vanilla Light/Dark alignment mastery behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UndividedProfileState {
    pub undivided_tier: u8,
    pub total_ls_ds_points: u32,
    pub archetype: Option<tsl_rules::levelup::UndividedPrestigeArchetype>,
    /// Optional real campaign alignment (`0..=100`) overriding `ClassBuildProfile::alignment`
    /// when evaluating `30..=70` / `35..=65` Undivided bands in live Redeemed Combat.
    pub alignment_override: Option<u8>,
    /// True when `ClassBuildProfile::base_abilities.cha_score` already includes Base Undivided CHA
    /// (`+1` or `+3` applied by `SimPartySnapshot`), preventing Base CHA double-counting while
    /// still applying Section 7.4 Prestige Mastery (`+3 INT` / `+3 WIS` / `+3 CHA`).
    pub base_cha_preapplied: bool,
}

impl AlignmentMasteryBonus {
    /// Computes exact KOTOR II stacked Light/Dark alignment mastery for `(base_class, prestige_class, alignment)`.
    pub fn compute(
        base_class: KotorClass,
        prestige_class: Option<KotorClass>,
        alignment: u8,
    ) -> Self {
        let side = if alignment >= 90 {
            AlignmentMasterySide::Light
        } else if alignment <= 10 {
            AlignmentMasterySide::Dark
        } else {
            return Self {
                side: Some(AlignmentMasterySide::Neutral),
                ..Self::default()
            };
        };

        let mut out = Self {
            side: Some(side),
            ..Self::default()
        };

        let slots = [Some(base_class), prestige_class];
        for class in slots.into_iter().flatten() {
            let Some(group) = class.alignment_mastery_group() else {
                continue;
            };
            match (side, group) {
                (AlignmentMasterySide::Light, MasteryGroup::Body) => out.str_bonus += 3,
                (AlignmentMasterySide::Light, MasteryGroup::Force) => out.wis_bonus += 3,
                (AlignmentMasterySide::Light, MasteryGroup::Mind) => out.con_bonus += 3,
                (AlignmentMasterySide::Dark, MasteryGroup::Body) => out.damage_bonus_d8 += 1,
                (AlignmentMasterySide::Dark, MasteryGroup::Force) => out.max_fp_bonus += 50,
                (AlignmentMasterySide::Dark, MasteryGroup::Mind) => out.dex_bonus += 3,
                (AlignmentMasterySide::Neutral | AlignmentMasterySide::Undivided, _) => {}
            }
        }

        out
    }

    /// Computes stacked alignment mastery for a [`ClassBuildProfile`], seamlessly applying
    /// Section 7.3 + 7.4 Undivided Base & Prestige Mastery (`+3 INT` Echo Duelist, `+3 WIS` Echo
    /// Historian, `+3 CHA` Echo Manipulator atop Base `+3 CHA` = exact `+6` parity) when active
    /// without double-counting Base CHA when `undivided.base_cha_preapplied` is true.
    pub fn compute_for_profile(
        base_class: KotorClass,
        prestige_class: Option<KotorClass>,
        alignment: u8,
        undivided: UndividedProfileState,
    ) -> Self {
        if undivided.undivided_tier == 0
            && undivided.total_ls_ds_points == 0
            && undivided.archetype.is_none()
        {
            return Self::compute(base_class, prestige_class, alignment);
        }
        let eff_align = undivided.alignment_override.unwrap_or(alignment);
        if eff_align >= 90 || eff_align <= 10 {
            return Self::compute(base_class, prestige_class, alignment);
        }
        let is_jedi = base_class.is_jedi() || prestige_class.is_some_and(KotorClass::is_jedi);
        if !is_jedi {
            return Self::compute(base_class, prestige_class, alignment);
        }
        let matched_arch = undivided.archetype.filter(|arch| {
            arch.underlying_class_id()
                .is_some_and(|cid| prestige_class.map(KotorClass::id) == Some(cid))
        });
        let und = tsl_rules::levelup::undivided_mastery_bonus(
            eff_align as i16,
            undivided.undivided_tier,
            undivided.total_ls_ds_points,
            matched_arch,
        );
        let cha_delta = if undivided.base_cha_preapplied {
            und.prestige_cha
        } else {
            und.total_cha()
        };
        if und.total_int() == 0 && und.total_wis() == 0 && cha_delta == 0 {
            return Self::compute(base_class, prestige_class, alignment);
        }
        Self {
            side: Some(AlignmentMasterySide::Undivided),
            int_bonus: i32::from(und.total_int()),
            wis_bonus: i32::from(und.total_wis()),
            cha_bonus: i32::from(cha_delta),
            ..Self::default()
        }
    }

    /// Expected average flat damage equivalent of Dark Side Body mastery (`4.5 * damage_bonus_d8`).
    #[inline]
    pub fn avg_damage_bonus(&self) -> f32 {
        4.5 * self.damage_bonus_d8 as f32
    }
}

/// Complete derived class passives, combat feat tiers, and alignment mastery bonuses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassPassives {
    /// Total Sneak Attack `d6` dice (Scoundrel 1..10, Watchman 1..7, Assassin 1..10 - stacks!).
    pub sneak_attack_dice: u8,
    /// Consular Force Focus DC bonus (`+2` / `+3` / `+4`).
    pub force_focus_dc: i32,
    /// Guardian Force Jump attack/damage bonus (`+0` / `+2` / `+4`).
    pub force_jump_bonus: i32,
    /// Whether Force Jump is unlocked (Guardian L1+ or Weapon Master L1+).
    pub has_force_jump: bool,
    /// Sentinel Force Immunities: `(Fear, Stun, Paralysis)`.
    pub force_immunities: (bool, bool, bool),
    /// Weapon Master Inner Strength / Marauder Ignore Pain percentage DR (`0.05` / `0.10` / `0.15`).
    pub inner_strength_or_ignore_pain_dr_pct: f32,
    /// Weapon Master Increase Melee Damage (`+2` / `+4` / `+6` - melee/saber/unarmed only).
    pub increase_melee_dmg: i32,
    /// Marauder Increase Combat Damage (`+2` / `+4` / `+6` - applies to BOTH melee AND blasters!).
    pub increase_combat_dmg: i32,
    /// Jedi Weapon Master blaster deflection bonus (`(jwm_lvl + 1) / 2`).
    pub jwm_deflect_bonus: i32,
    /// Superior Weapon Focus: Lightsaber (`+1` / `+2` / `+3`).
    pub superior_wf_ls: i32,
    /// Superior Two-Weapon Fighting tier (`0..=3`).
    pub superior_twf: u8,
    /// Sith Marauder Fury tier (`0..=3`).
    pub has_fury: u8,
    /// Watchman / Sith Assassin Force Camouflage tier (`0..=3`).
    pub has_camouflage: u8,
    /// Jedi Master Inspire Followers tier (`0..=5`).
    pub inspire_followers: u8,
    /// Sith Lord Crush Opposition tier (`0..=5`).
    pub crush_opposition: u8,
    /// Jedi Master / Sith Lord Regenerate Force Points passive.
    pub regen_fp_feat: bool,
    /// Scout Targeting ranged attack bonus (`+1..=+8`, up to `+10` via feats).
    pub targeting_bonus: i32,
    /// Precise Shot tier (`0..=5` -> `+1/+2/+4/+6/+8` ranged dmg & `-2/-4/-6/-8/-10` enemy deflect!).
    pub precise_shot_tier: u8,
    /// Close Combat passive (no melee attack penalty vs blaster users).
    pub close_combat: bool,
    /// Evasion (0 damage on successful Reflex save).
    pub evasion: bool,
    /// Scoundrel's Luck AC bonus (`+2` / `+4` / `+6`).
    pub scoundrel_luck_ac: i32,
    /// Unarmed Specialist `d4` dice (`1..=8` at Jedi L2,6,10,14,18,22,26,30 or feats `0xd4..=0xdb`).
    pub unarmed_specialist_dice: u8,
    /// Echani Strike `d4` dice (`0..=3` from feats `0xd1..=0xd3`).
    pub echani_strike_tier: u8,
    /// Weapon Finesse: strictly requires feat `0xc1` or `0xc2` (NO free universal Finesse!).
    pub has_weapon_finesse: bool,
    pub has_finesse_lightsaber: bool,
    pub has_finesse_melee: bool,
    /// Force Deflection (`0xa2`) - required for Unarmed blaster bolt deflection.
    pub has_force_deflection: bool,
    /// Force Redirection (`0xa3`) - required for Unarmed blaster bolt redirection back at shooter.
    pub has_force_redirection: bool,
    /// Active melee & ranged feat chain tiers (`0..=3`).
    pub flurry_tier: u8,
    pub power_attack_tier: u8,
    pub critical_strike_tier: u8,
    pub rapid_shot_tier: u8,
    pub power_blast_tier: u8,
    pub sniper_shot_tier: u8,
    /// Toughness tier (`0..=3`: Toughness / Improved / Master).
    pub toughness_tier: u8,
    /// Handmaiden's Battle Precognition (`0xf9`): adds Wisdom modifier to Defense/AC when unarmored (robes).
    pub has_battle_precognition: bool,
    /// Plot / Companion Feat — Force Resonance (`0x10d`): Charisma also scales Force cooldown & Global Force Cooldown.
    pub has_force_resonance: bool,
    /// Project Redemption Feat -- Cantina Brawler (`0x10e`): adds positive STR modifier to unarmed attack damage a second time. No other effects.
    pub has_cantina_brawler: bool,
    /// Mikal's Teachable Feat -- Tactical Precognition (`0x10f`): adds positive INT modifier to Melee & Ranged Attack rolls.
    pub has_tactical_insight: bool,
    /// Stacked Light/Dark Side alignment mastery bonuses.
    pub alignment_mastery_bonus: AlignmentMasteryBonus,
}

impl ClassPassives {
    /// Computes exact derived class passives from `(base_class, base_lvl, prestige_class, prestige_lvl, alignment, feats)`.
    pub fn compute(
        base_class: KotorClass,
        base_lvl: u8,
        prestige_class: Option<KotorClass>,
        prestige_lvl: u8,
        alignment: u8,
        feats: &[u16],
    ) -> Self {
        let has = |id: u16| feats.contains(&id);

        let level_of = |target: KotorClass| -> u8 {
            let mut sum = 0u8;
            if base_class == target {
                sum = sum.saturating_add(base_lvl);
            }
            if prestige_class == Some(target) {
                sum = sum.saturating_add(prestige_lvl);
            }
            sum
        };

        let soldier_lvl = level_of(KotorClass::Soldier);
        let scout_lvl = level_of(KotorClass::Scout);
        let scoundrel_lvl = level_of(KotorClass::Scoundrel);
        let guardian_lvl = level_of(KotorClass::JediGuardian);
        let consular_lvl = level_of(KotorClass::JediConsular);
        let sentinel_lvl = level_of(KotorClass::JediSentinel);
        let jwm_lvl = level_of(KotorClass::JediWeaponMaster);
        let jm_lvl = level_of(KotorClass::JediMaster);
        let watchman_lvl = level_of(KotorClass::JediWatchman);
        let marauder_lvl = level_of(KotorClass::SithMarauder);
        let lord_lvl = level_of(KotorClass::SithLord);
        let assassin_lvl = level_of(KotorClass::SithAssassin);

        let jedi_lvl = (if base_class.is_jedi() { base_lvl } else { 0 })
            .saturating_add(if prestige_class.is_some_and(KotorClass::is_jedi) { prestige_lvl } else { 0 });

        // Sneak Attack (stacks across Scoundrel + Watchman + Assassin!)
        let scoundrel_sa = scoundrel_lvl.div_ceil(2).min(10);
        let watchman_sa = watchman_lvl.div_ceil(2).min(7);
        let assassin_sa = assassin_lvl.div_ceil(2).min(10);
        let sneak_attack_dice = scoundrel_sa.saturating_add(watchman_sa).saturating_add(assassin_sa);

        // Consular Force Focus (+2 / +3 / +4)
        let force_focus_dc = if consular_lvl >= 12 {
            4
        } else if consular_lvl >= 6 {
            3
        } else if consular_lvl >= 1 {
            2
        } else {
            0
        };

        // Guardian Force Jump (+0 / +2 / +4)
        let has_force_jump = guardian_lvl >= 1 || jwm_lvl >= 1;
        let force_jump_bonus = if guardian_lvl >= 12 {
            4
        } else if guardian_lvl >= 6 {
            2
        } else {
            0
        };

        // Sentinel Force Immunities (Fear / Stun / Paralysis)
        let force_immunities = (sentinel_lvl >= 1, sentinel_lvl >= 6, sentinel_lvl >= 12);

        // Inner Strength (JWM) / Ignore Pain (Marauder): 5% / 10% / 15%
        let martial_prestige_lvl = jwm_lvl.max(marauder_lvl);
        let inner_strength_or_ignore_pain_dr_pct = if martial_prestige_lvl >= 9 {
            0.15
        } else if martial_prestige_lvl >= 5 {
            0.10
        } else if martial_prestige_lvl >= 1 {
            0.05
        } else {
            0.0
        };

        // Increase Melee Damage (JWM +2/+4/+6)
        let jwm_melee_dmg = tier_246(jwm_lvl);
        let feat_melee_dmg = if has(feat_id::INCREASE_MELEE_DAMAGE_3) {
            6
        } else if has(feat_id::INCREASE_MELEE_DAMAGE_2) {
            4
        } else if has(feat_id::INCREASE_MELEE_DAMAGE_1) {
            2
        } else {
            0
        };
        let increase_melee_dmg = jwm_melee_dmg.max(feat_melee_dmg);

        // Increase Combat Damage (Marauder +2/+4/+6 - applies to BOTH melee & blasters!)
        let marauder_combat_dmg = tier_246(marauder_lvl);
        let feat_combat_dmg = if has(feat_id::INCREASE_COMBAT_DAMAGE_3) {
            6
        } else if has(feat_id::INCREASE_COMBAT_DAMAGE_2) {
            4
        } else if has(feat_id::INCREASE_COMBAT_DAMAGE_1) {
            2
        } else {
            0
        };
        let increase_combat_dmg = marauder_combat_dmg.max(feat_combat_dmg);

        // JWM Deflect bonus: (jwm_lvl + 1) / 2
        let jwm_deflect_bonus = if jwm_lvl > 0 { (jwm_lvl as i32 + 1) / 2 } else { 0 };

        // Superior WF: Lightsaber (+1/+2/+3)
        let class_swf = if jwm_lvl >= 12 {
            3
        } else if jwm_lvl >= 6 {
            2
        } else if jwm_lvl >= 1 {
            1
        } else {
            0
        };
        let feat_swf = if has(feat_id::SUPERIOR_WF_LIGHTSABER_3) {
            3
        } else if has(feat_id::SUPERIOR_WF_LIGHTSABER_2) {
            2
        } else if has(feat_id::SUPERIOR_WF_LIGHTSABER_1) {
            1
        } else {
            0
        };
        let superior_wf_ls = class_swf.max(feat_swf);

        // Superior Two-Weapon Fighting (0..=3)
        let class_stwf = if martial_prestige_lvl >= 9 {
            3
        } else if martial_prestige_lvl >= 5 {
            2
        } else if martial_prestige_lvl >= 1 {
            1
        } else {
            0
        };
        let feat_stwf = if has(feat_id::SUPERIOR_TWF_3) {
            3
        } else if has(feat_id::SUPERIOR_TWF_2) {
            2
        } else if has(feat_id::SUPERIOR_TWF_1) {
            1
        } else {
            0
        };
        let superior_twf = class_stwf.max(feat_stwf);

        // Marauder Fury (1..=3 at L1, 5, 9)
        let has_fury = if marauder_lvl >= 9 {
            3
        } else if marauder_lvl >= 5 {
            2
        } else if marauder_lvl >= 1 {
            1
        } else {
            0
        };

        // Watchman / Assassin Camouflage (1..=3 at L1, 7, 13)
        let shadow_lvl = watchman_lvl.max(assassin_lvl);
        let has_camouflage = if shadow_lvl >= 13 {
            3
        } else if shadow_lvl >= 7 {
            2
        } else if shadow_lvl >= 1 {
            1
        } else {
            0
        };

        // Jedi Master Inspire Followers & Sith Lord Crush Opposition (1..=5 at L1, 5, 9, 13, 17)
        let inspire_followers = prestige_5_tier(jm_lvl);
        let crush_opposition = prestige_5_tier(lord_lvl);
        let regen_fp_feat = jm_lvl >= 1 || lord_lvl >= 1 || has(feat_id::REGENERATE_FORCE_POINTS);

        // Scout Targeting (+1..=+8 class, up to +10 feats)
        let class_targeting = if scout_lvl > 0 {
            ((scout_lvl as i32 + 1) / 2).min(8)
        } else {
            0
        };
        let mut feat_targeting = 0i32;
        for (i, fid) in (feat_id::TARGETING_1..=feat_id::TARGETING_10).enumerate() {
            if has(fid) {
                feat_targeting = (i as i32) + 1;
            }
        }
        let targeting_bonus = class_targeting.max(feat_targeting);

        // Precise Shot (0..=5; Scout class grants I@1, II@4, III@8, IV@12, V@16)
        let class_precise = if scout_lvl >= 16 {
            5
        } else if scout_lvl >= 12 {
            4
        } else if scout_lvl >= 8 {
            3
        } else if scout_lvl >= 4 {
            2
        } else if scout_lvl >= 1 {
            1
        } else {
            0
        };
        let feat_precise = if has(feat_id::PRECISE_SHOT_5) {
            5
        } else if has(feat_id::PRECISE_SHOT_4) {
            4
        } else if has(feat_id::PRECISE_SHOT_3) {
            3
        } else if has(feat_id::PRECISE_SHOT_2) {
            2
        } else if has(feat_id::PRECISE_SHOT_1) {
            1
        } else {
            0
        };
        let precise_shot_tier = class_precise.max(feat_precise);

        // Close Combat & Evasion & Scoundrel's Luck
        let close_combat = soldier_lvl >= 1 || scout_lvl >= 1 || has(feat_id::CLOSE_COMBAT);
        let evasion = scout_lvl >= 1 || scoundrel_lvl >= 2 || has(feat_id::EVASION);
        let scoundrel_luck_ac = tier_246(scoundrel_lvl);

        // Unarmed Specialist (1..=8 d4s at Jedi L2,6,10,14,18,22,26,30 or explicit feats)
        let class_unarmed = if jedi_lvl >= 2 {
            (((jedi_lvl - 2) / 4) + 1).min(8)
        } else {
            0
        };
        let mut feat_unarmed = 0u8;
        for (i, fid) in (feat_id::UNARMED_SPECIALIST_1..=feat_id::UNARMED_SPECIALIST_8).enumerate() {
            if has(fid) {
                feat_unarmed = (i as u8) + 1;
            }
        }
        let unarmed_specialist_dice = class_unarmed.max(feat_unarmed);

        // Echani Strike (0..=3 d4s)
        let echani_strike_tier = if has(feat_id::ECHANI_STRIKE_3) {
            3
        } else if has(feat_id::ECHANI_STRIKE_2) {
            2
        } else if has(feat_id::ECHANI_STRIKE_1) {
            1
        } else {
            0
        };

        // Strict Weapon Finesse gating (requires 0xc1 or 0xc2 - NO free universal Finesse!)
        let has_finesse_lightsaber = has(feat_id::WEAPON_FINESSE_LIGHTSABER);
        let has_finesse_melee = has(feat_id::WEAPON_FINESSE_MELEE);
        let has_weapon_finesse = has_finesse_lightsaber || has_finesse_melee;

        // Unarmed Force Deflection / Redirection
        let has_force_deflection = has(feat_id::FORCE_DEFLECTION);
        let has_force_redirection = has(feat_id::FORCE_REDIRECTION);

        // Active melee & ranged feat chain tiers
        let flurry_tier = feat_chain_tier(
            feats,
            feat_id::FLURRY,
            feat_id::IMPROVED_FLURRY,
            feat_id::MASTER_FLURRY,
        );
        let power_attack_tier = feat_chain_tier(
            feats,
            feat_id::POWER_ATTACK,
            feat_id::IMPROVED_POWER_ATTACK,
            feat_id::MASTER_POWER_ATTACK,
        );
        let critical_strike_tier = feat_chain_tier(
            feats,
            feat_id::CRITICAL_STRIKE,
            feat_id::IMPROVED_CRITICAL_STRIKE,
            feat_id::MASTER_CRITICAL_STRIKE,
        );
        let rapid_shot_tier = feat_chain_tier(
            feats,
            feat_id::RAPID_SHOT,
            feat_id::IMPROVED_RAPID_SHOT,
            feat_id::MASTER_RAPID_SHOT,
        );
        let power_blast_tier = feat_chain_tier(
            feats,
            feat_id::POWER_BLAST,
            feat_id::IMPROVED_POWER_BLAST,
            feat_id::MASTER_POWER_BLAST,
        );
        let sniper_shot_tier = feat_chain_tier(
            feats,
            feat_id::SNIPER_SHOT,
            feat_id::IMPROVED_SNIPER_SHOT,
            feat_id::MASTER_SNIPER_SHOT,
        );
        let toughness_tier = feat_chain_tier(
            feats,
            feat_id::TOUGHNESS,
            feat_id::IMPROVED_TOUGHNESS,
            feat_id::MASTER_TOUGHNESS,
        );
        let has_battle_precognition = has(feat_id::BATTLE_PRECOGNITION);
        let has_force_resonance = has(feat_id::FORCE_RESONANCE);
        let has_cantina_brawler = has(feat_id::CANTINA_BRAWLER);
        let has_tactical_insight = has(feat_id::TACTICAL_INSIGHT);

        let alignment_mastery_bonus =
            AlignmentMasteryBonus::compute(base_class, prestige_class, alignment);

        Self {
            sneak_attack_dice,
            force_focus_dc,
            force_jump_bonus,
            has_force_jump,
            force_immunities,
            inner_strength_or_ignore_pain_dr_pct,
            increase_melee_dmg,
            increase_combat_dmg,
            jwm_deflect_bonus,
            superior_wf_ls,
            superior_twf,
            has_fury,
            has_camouflage,
            inspire_followers,
            crush_opposition,
            regen_fp_feat,
            targeting_bonus,
            precise_shot_tier,
            close_combat,
            evasion,
            scoundrel_luck_ac,
            unarmed_specialist_dice,
            echani_strike_tier,
            has_weapon_finesse,
            has_finesse_lightsaber,
            has_finesse_melee,
            has_force_deflection,
            has_force_redirection,
            flurry_tier,
            power_attack_tier,
            critical_strike_tier,
            rapid_shot_tier,
            power_blast_tier,
            sniper_shot_tier,
            toughness_tier,
            has_battle_precognition,
            has_force_resonance,
            has_cantina_brawler,
            has_tactical_insight,
            alignment_mastery_bonus,
        }
    }

    /// Computes authentic derived [`ClassPassives`] including live [`UndividedProfileState`]
    /// Base & Prestige Mastery specializations when present.
    pub fn compute_for_profile(
        base_class: KotorClass,
        base_level: u8,
        prestige_class: Option<KotorClass>,
        prestige_level: u8,
        alignment: u8,
        feats: &[u16],
        undivided: UndividedProfileState,
    ) -> Self {
        let mut out = Self::compute(
            base_class,
            base_level,
            prestige_class,
            prestige_level,
            alignment,
            feats,
        );
        out.alignment_mastery_bonus = AlignmentMasteryBonus::compute_for_profile(
            base_class,
            prestige_class,
            alignment,
            undivided,
        );
        out
    }

    /// Mikal's Tactical Precognition (`0x10f`): adds positive Intelligence modifier to Melee & Ranged Attack rolls.
    #[inline]
    pub const fn tactical_insight_attack_bonus(&self, int_score: u8) -> i32 {
        tsl_rules::combat::tactical_insight_attack_bonus(
            self.has_tactical_insight,
            ability_mod(int_score),
        )
    }

    /// Precise Shot bonus ranged damage (`+1 / +2 / +4 / +6 / +8`, `rules/src/combat.rs:161`).
    #[inline]
    pub const fn precise_shot_ranged_dmg(&self) -> i32 {
        match self.precise_shot_tier {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 4,
            4 => 6,
            _ => 8,
        }
    }

    /// Precise Shot penalty applied to an enemy Jedi's blaster deflection (`-2 / -4 / -6 / -8 / -10`).
    #[inline]
    pub const fn precise_shot_deflect_penalty(&self) -> i32 {
        let clamped = if self.precise_shot_tier > 5 { 5 } else { self.precise_shot_tier };
        -(clamped as i32 * 2)
    }

    /// True if Weapon Finesse applies to `weapon` (strictly requires `0xc1` or `0xc2`).
    #[inline]
    pub const fn finesse_applies_to(&self, weapon: WeaponKind) -> bool {
        if weapon.is_lightsaber() {
            self.has_finesse_lightsaber || self.has_finesse_melee
        } else if weapon.is_melee_weapon() || weapon.is_unarmed() {
            self.has_finesse_melee
        } else {
            false
        }
    }

    /// True if the character can deflect blaster bolts while Unarmed (requires `0xa2` or `0xa3`).
    #[inline]
    pub const fn can_deflect_blasters_unarmed(&self) -> bool {
        self.has_force_deflection || self.has_force_redirection
    }

    /// Total flat passive weapon damage bonus for `weapon` (JWM melee + Marauder combat + Precise Shot + Unarmed d4 avg).
    pub fn flat_passive_damage(&self, weapon: WeaponKind) -> f32 {
        let mut flat = self.alignment_mastery_bonus.avg_damage_bonus();
        if weapon.is_blaster() {
            // Sith Marauder Increase Combat Damage applies to BOTH melee AND blasters!
            flat += (self.increase_combat_dmg + self.precise_shot_ranged_dmg()) as f32;
        } else {
            flat += (self.increase_melee_dmg + self.increase_combat_dmg) as f32;
            if weapon.is_unarmed() {
                let total_d4 = self.unarmed_specialist_dice + self.echani_strike_tier;
                flat += total_d4 as f32 * 2.5;
            }
        }
        flat
    }

    /// Extra unarmed damage granted by **Cantina Brawler** (`0x10e`): adds positive STR modifier
    /// a second time strictly on unarmed strikes (`0` if feat absent, armed, or `STR_mod <= 0`).
    #[inline]
    pub const fn cantina_brawler_bonus(&self, weapon: WeaponKind, str_score: u8) -> i32 {
        cantina_brawler_unarmed_str_bonus(self.has_cantina_brawler, weapon, str_score)
    }
}

/// Pure helper for **Cantina Brawler** (`0x10e`) in Redeemed action combat: adds positive STR
/// modifier a second time strictly on unarmed strikes, and `0` in every other case.
#[inline]
pub const fn cantina_brawler_unarmed_str_bonus(has_feat: bool, weapon: WeaponKind, str_score: u8) -> i32 {
    tsl_rules::combat::cantina_brawler_extra_str_damage(
        has_feat,
        weapon.is_unarmed(),
        ability_mod(str_score),
    )
}

#[inline]
const fn tier_246(lvl: u8) -> i32 {
    if lvl >= 12 {
        6
    } else if lvl >= 6 {
        4
    } else if lvl >= 1 {
        2
    } else {
        0
    }
}

#[inline]
const fn prestige_5_tier(lvl: u8) -> u8 {
    if lvl >= 17 {
        5
    } else if lvl >= 13 {
        4
    } else if lvl >= 9 {
        3
    } else if lvl >= 5 {
        2
    } else if lvl >= 1 {
        1
    } else {
        0
    }
}

#[inline]
fn feat_chain_tier(feats: &[u16], t1: u16, t2: u16, t3: u16) -> u8 {
    if feats.contains(&t3) {
        3
    } else if feats.contains(&t2) {
        2
    } else if feats.contains(&t1) {
        1
    } else {
        0
    }
}

// ============================================================================
// 6. Rebalanced Combat Math, Hit Zones, Crit Euphoria, Posture & Saves
// ============================================================================

/// Damage type classification for reworked percentage Energy Resistance and combat math.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DamageKind {
    /// Physical vibroblade, unarmed fists, kinetic strikes - NOT reduced by Energy Resistance!
    PhysicalMelee,
    /// Lightsaber plasma blade energy.
    EnergyLightsaber,
    /// Blaster bolts & thermal laser fire.
    EnergyBlaster,
    /// Raw telekinetic/universal Force damage (Push, Wave, Force Kill, Death Field).
    ForceUniversal,
    /// Force Shock / Force Lightning / Force Storm electrical damage.
    ForceLightning,
    /// Sonic / Ion / Grenade tech damage.
    TechExplosive,
}

/// Reworked percentage Energy Resistance mitigation (`15%` T1 / `25%` T2 against Energy/Blaster ONLY).
///
/// Replaces vanilla's broken flat `15 / 30` DR that reduced normal melee hits to `1 HP`.
/// Physical melee and Force damage ALWAYS pass at `1.0x`!
#[inline]
pub const fn energy_resistance_mult(tier: u8, kind: DamageKind) -> f32 {
    if !matches!(kind, DamageKind::EnergyLightsaber | DamageKind::EnergyBlaster) {
        return 1.0;
    }
    match tier {
        0 => 1.0,
        1 => 0.85,
        _ => 0.75,
    }
}

/// Attribute Trifecta: melee/lightsaber attack modifier.
///
/// Strictly uses `STR` unless `has_finesse && is_lightsaber_or_melee`, in which case uses `max(STR, DEX)`.
/// For ranged attacks (`!is_lightsaber_or_melee`), returns `DEX` modifier.
#[inline]
pub const fn melee_attack_mod(
    str_score: u8,
    dex_score: u8,
    has_finesse: bool,
    is_lightsaber_or_melee: bool,
) -> i32 {
    let str_m = ability_mod(str_score);
    let dex_m = ability_mod(dex_score);
    if !is_lightsaber_or_melee {
        return dex_m;
    }
    if has_finesse && dex_m > str_m {
        dex_m
    } else {
        str_m
    }
}

/// Attribute Trifecta: Strength poise-break multiplier (`1.0 + max(0, str_mod) * 0.04`).
///
/// Makes STR the undisputed king of breaking enemy guards and posture bars.
#[inline]
pub fn str_poise_break_mult(str_score: u8) -> f32 {
    let str_m = ability_mod(str_score).max(0) as f32;
    1.0 + str_m * 0.04
}

/// Attribute Trifecta: smooth diminishing DEX dodge distance (meters) past DEX 30 + ALWAYS stacks Force Speed!
///
/// Formula: `1.80 + min(10, dex_mod) * 0.20 + max(0, dex_mod - 10) * 0.07 + speed_bonus([0.0, 0.35, 0.55, 0.75])`.
#[inline]
pub fn smooth_dex_dodge_m(dex_score: u8, speed_tier: u8) -> f32 {
    let dex_m = ability_mod(dex_score).max(0) as f32;
    let base = 1.80 + dex_m.min(10.0) * 0.20 + (dex_m - 10.0).max(0.0) * 0.07;
    let speed_bonus = match speed_tier {
        0 => 0.0,
        1 => 0.35,
        2 => 0.55,
        _ => 0.75,
    };
    base + speed_bonus
}

/// Attribute Trifecta: INT tactical parry window extension (`+2.5 ms/mod`, capped at `+30 ms`).
#[inline]
pub fn int_tactical_parry_bonus_ms(int_score: u8) -> f32 {
    let int_m = ability_mod(int_score).max(0) as f32;
    (int_m * 2.5).min(30.0)
}

/// Attribute Trifecta: INT weakpoint extra critical multiplier (`+2.5%` per positive INT mod on Head or Flank crits).
#[inline]
pub fn int_weakpoint_crit_mult_bonus(int_score: u8, hit_zone: HitZone, is_flank: bool) -> f32 {
    if hit_zone == HitZone::Head || is_flank {
        let int_m = ability_mod(int_score).max(0) as f32;
        int_m * 0.025
    } else {
        0.0
    }
}

/// Attribute Trifecta: INT tech/grenade/gadget damage multiplier (`+5%` per positive INT mod).
#[inline]
pub fn int_tech_damage_mult(int_score: u8) -> f32 {
    let int_m = ability_mod(int_score).max(0) as f32;
    1.0 + int_m * 0.05
}

/// Tactical Savant (`PR_INT_COMBAT`): positive Intelligence modifier added to Attack Roll &
/// Precision Damage once the Mandalorian Wars Tactical Holoprojector plot beat is completed.
#[inline]
pub fn tactical_savant_int_attack_bonus(int_score: u8, unlocked: bool) -> i32 {
    if unlocked {
        ability_mod(int_score).max(0)
    } else {
        0
    }
}

/// Tactical Savant (`PR_INT_COMBAT`): defensive insight bonus (`+ceil(INT_mod / 2)`) added to
/// Armor Class / Defense once the Mandalorian Wars Tactical Holoprojector plot beat is completed.
#[inline]
pub fn tactical_savant_int_ac_bonus(int_score: u8, unlocked: bool) -> i32 {
    let bonus = tactical_savant_int_attack_bonus(int_score, unlocked);
    (bonus + 1) / 2
}

/// Authentic KOTOR II Base Attack Bonus summed across a character's base & prestige class levels.
#[inline]
pub fn class_bab_total(base_class: KotorClass, base_level: u8, prestige_class: Option<KotorClass>, prestige_level: u8) -> i32 {
    let bab_of = |kc: KotorClass, lvl: u8| -> i32 {
        let l = i32::from(lvl);
        match kc {
            KotorClass::JediGuardian
            | KotorClass::JediWeaponMaster
            | KotorClass::SithMarauder => l,
            KotorClass::JediSentinel
            | KotorClass::JediConsular
            | KotorClass::JediWatchman
            | KotorClass::SithAssassin
            | KotorClass::JediMaster
            | KotorClass::SithLord => (l * 3) / 4,
            _ => (l * 3) / 4,
        }
    };
    let mut bab = bab_of(base_class, base_level);
    if let Some(pc) = prestige_class {
        bab += bab_of(pc, prestige_level);
    }
    bab.max(1)
}

/// Inputs to KOTOR II d20 To-Hit resolution inside Redeemed Action Combat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RedeemedD20AttackInput {
    /// Raw `1..=20` d20 roll.
    pub d20_roll: i32,
    /// Total Attack Bonus (`BAB + STR/DEX/Finesse + Form + Weapon + TWF + Flank + INT Tactical Savant`).
    pub attack_bonus: i32,
    /// Effective Defender Armor Class (`10 + Natural + Armor + DEX + Form Defense + Precog + INT/2 - debilitation`).
    pub target_ac: i32,
    /// Minimum d20 face that threatens a critical hit (`19` standard lightsaber, `17` Keen, `20` blunt/unarmed).
    pub threat_min_d20: i32,
}

/// Result of a Redeemed Action Combat KOTOR II d20 To-Hit roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedeemedD20Outcome {
    /// Natural 1 or `d20 + attack_bonus < target_ac`: deflected / glancing miss (`0` HP damage).
    Miss {
        d20: i32,
        attack_bonus: i32,
        target_ac: i32,
        natural_one: bool,
    },
    /// Landed hit (`d20 + attack_bonus >= target_ac`, not in critical threat range).
    Hit {
        d20: i32,
        attack_bonus: i32,
        target_ac: i32,
    },
    /// Natural 20 or hit inside critical threat range (`d20 >= threat_min_d20`).
    CriticalHit {
        d20: i32,
        attack_bonus: i32,
        target_ac: i32,
        natural_twenty: bool,
    },
}

impl RedeemedD20Outcome {
    #[inline]
    pub fn is_hit(self) -> bool {
        !matches!(self, Self::Miss { .. })
    }

    #[inline]
    pub fn is_crit(self) -> bool {
        matches!(self, Self::CriticalHit { .. })
    }

    /// Compact diegetic HUD tag like `15+11 vs 18` or `20+11 vs 18`.
    pub fn roll_summary(self) -> String {
        let (d20, ab, ac) = match self {
            Self::Miss { d20, attack_bonus, target_ac, .. }
            | Self::Hit { d20, attack_bonus, target_ac }
            | Self::CriticalHit { d20, attack_bonus, target_ac, .. } => (d20, attack_bonus, target_ac),
        };
        if ab >= 0 {
            format!("{d20}+{ab} vs {ac}")
        } else {
            format!("{d20}{ab} vs {ac}")
        }
    }
}

/// Resolves an authentic KOTOR II d20 To-Hit check for Redeemed Action Combat.
#[inline]
pub fn resolve_redeemed_d20_attack(input: RedeemedD20AttackInput) -> RedeemedD20Outcome {
    let d20 = input.d20_roll.clamp(1, 20);
    let threat = input.threat_min_d20.clamp(2, 20);
    if d20 == 1 {
        return RedeemedD20Outcome::Miss {
            d20,
            attack_bonus: input.attack_bonus,
            target_ac: input.target_ac,
            natural_one: true,
        };
    }
    if d20 == 20 {
        return RedeemedD20Outcome::CriticalHit {
            d20,
            attack_bonus: input.attack_bonus,
            target_ac: input.target_ac,
            natural_twenty: true,
        };
    }
    if d20 + input.attack_bonus < input.target_ac {
        return RedeemedD20Outcome::Miss {
            d20,
            attack_bonus: input.attack_bonus,
            target_ac: input.target_ac,
            natural_one: false,
        };
    }
    if d20 >= threat {
        RedeemedD20Outcome::CriticalHit {
            d20,
            attack_bonus: input.attack_bonus,
            target_ac: input.target_ac,
            natural_twenty: false,
        }
    } else {
        RedeemedD20Outcome::Hit {
            d20,
            attack_bonus: input.attack_bonus,
            target_ac: input.target_ac,
        }
    }
}

/// Anatomical / tactical contact zone for swept hitboxes and projectiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitZone {
    Head,
    Torso,
    Legs,
    BladeClash,
}

/// Per-zone damage, critical-chance, posture-break, and trip/stagger multipliers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitZoneMod {
    pub damage_mult: f32,
    pub crit_chance_bonus_melee: f32,
    pub crit_chance_bonus_sniper: f32,
    pub posture_damage_mult: f32,
    pub trip_or_stagger_mult: f32,
}

impl HitZone {
    /// Returns exact combat multipliers for this contact zone.
    pub const fn modifiers(self) -> HitZoneMod {
        match self {
            Self::Head => HitZoneMod {
                damage_mult: 1.25,
                crit_chance_bonus_melee: 0.12,
                crit_chance_bonus_sniper: 0.20,
                posture_damage_mult: 1.15,
                trip_or_stagger_mult: 1.30,
            },
            Self::Torso => HitZoneMod {
                damage_mult: 1.00,
                crit_chance_bonus_melee: 0.0,
                crit_chance_bonus_sniper: 0.0,
                posture_damage_mult: 1.00,
                trip_or_stagger_mult: 1.00,
            },
            Self::Legs => HitZoneMod {
                damage_mult: 0.85,
                crit_chance_bonus_melee: -0.02,
                crit_chance_bonus_sniper: -0.02,
                posture_damage_mult: 1.25,
                trip_or_stagger_mult: 1.65,
            },
            Self::BladeClash => HitZoneMod {
                damage_mult: 0.35,
                crit_chance_bonus_melee: -0.10,
                crit_chance_bonus_sniper: -0.10,
                posture_damage_mult: 1.35,
                trip_or_stagger_mult: 0.80,
            },
        }
    }
}

/// Smooth diminishing critical-hit chance (eliminating the dead DEX 34 cap).
///
/// Combines:
/// - Weapon base threat (`x2.0` if `is_keen`)
/// - Smooth DEX curve (`+2.5%/mod` up to mod `+10`, `+1.2%/mod` beyond)
/// - Active Style crit threat delta (`style_crit_delta`)
/// - `HitZone` bonus (`Head`: `+12%` melee / `+20%` sniper)
/// - Flank advantage (`+20%`)
/// - Critical Strike / Sniper Shot feat tier (`+6% / +12% / +18%`)
/// - Combo depth finisher scaling (`+3%` per step up to step 4 = `+12%`)
///
/// Clamped strictly to `0.02..=0.95`.
#[allow(clippy::too_many_arguments)]
pub fn smooth_crit_chance(
    dex_score: u8,
    weapon_base_threat: f32,
    is_keen: bool,
    style_crit_delta: f32,
    hit_zone: HitZone,
    is_sniper: bool,
    is_flank: bool,
    crit_feat_tier: u8,
    combo_depth: u8,
) -> f32 {
    let base_threat = weapon_base_threat * if is_keen { 2.0 } else { 1.0 };
    let dex_m = ability_mod(dex_score).max(0) as f32;
    let dex_crit = dex_m.min(10.0) * 0.025 + (dex_m - 10.0).max(0.0) * 0.012;
    let zone_mod = hit_zone.modifiers();
    let zone_crit = if is_sniper {
        zone_mod.crit_chance_bonus_sniper
    } else {
        zone_mod.crit_chance_bonus_melee
    };
    let flank_crit = if is_flank { 0.20 } else { 0.0 };
    let feat_crit = (crit_feat_tier.min(3) as f32) * 0.06;
    let combo_crit = (combo_depth.min(4) as f32) * 0.03;

    (base_threat + dex_crit + style_crit_delta + zone_crit + flank_crit + feat_crit + combo_crit)
        .clamp(0.02, 0.95)
}

/// Project Redemption Intelligence -> Critical Hit Rate bonus for Redeemed Action Combat:
/// converts `tsl_rules::combat::int_critical_threat_bonus(int_mod)` (`0..=4` d20 steps) into
/// an exact additive probability bonus (`+5%` per step: `+0%` at INT 10-11, `+5%` at INT 12-15,
/// `+10%` at INT 16-19, `+15%` at INT 20-23, `+20%` cap at INT 24+).
/// Applied additively AFTER weapon Keen and Critical Strike multipliers.
#[inline]
pub const fn int_crit_chance_bonus(int_score: u8) -> f32 {
    (tsl_rules::combat::int_critical_threat_bonus(ability_mod(int_score)) as f32) * 0.05
}

/// [`smooth_crit_chance`] plus [`int_crit_chance_bonus`] applied additively AFTER weapon Keen
/// and Critical Strike multipliers, clamped strictly to `0.02..=0.95`.
#[allow(clippy::too_many_arguments)]
pub fn smooth_crit_chance_with_int(
    dex_score: u8,
    int_score: u8,
    weapon_base_threat: f32,
    is_keen: bool,
    style_crit_delta: f32,
    hit_zone: HitZone,
    is_sniper: bool,
    is_flank: bool,
    crit_feat_tier: u8,
    combo_depth: u8,
) -> f32 {
    (smooth_crit_chance(
        dex_score,
        weapon_base_threat,
        is_keen,
        style_crit_delta,
        hit_zone,
        is_sniper,
        is_flank,
        crit_feat_tier,
        combo_depth,
    ) + int_crit_chance_bonus(int_score))
    .clamp(0.02, 0.95)
}

/// Input packet for [`compute_balanced_strike`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BalancedStrikeInput {
    pub base_damage: f32,
    pub flat_bonuses: f32,
    pub combo_delta: f32,
    pub guard_break_bonus: f32,
    pub flank_bonus: f32,
    pub hit_zone: HitZone,
    pub style: ActiveStyle,
    pub damage_kind: DamageKind,
    pub str_score: u8,
    pub int_score: u8,
    pub is_crit: bool,
    pub is_heavy_or_power_attack: bool,
    pub is_flank: bool,
    pub is_target_debilitated: bool,
    pub is_attacker_stealthed: bool,
    pub sneak_attack_dice: u8,
    /// Optional explicit rolled Sneak Attack damage; when `None`, uses exact expected `3.5 * dice`.
    pub sneak_attack_roll_override: Option<f32>,
    pub critical_strike_tier: u8,
    pub attacker_level: u8,
    pub base_posture_damage: f32,
    pub is_blocked_by_target: bool,
    /// Target percentage damage reduction (`0.0..=0.50`, e.g., Inner Strength / Ignore Pain `0.05..=0.15`).
    pub target_dr_pct: f32,
    /// Target active Energy Resistance tier (`0..=2`, affects Energy/Blaster ONLY!).
    pub target_energy_res_tier: u8,
}

/// Output result from [`compute_balanced_strike`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BalancedStrikeOutput {
    pub final_damage: f32,
    pub effective_additive_mult: f32,
    pub effective_crit_mult: f32,
    pub sneak_attack_damage: f32,
    pub posture_damage: f32,
    /// FP refunded via Crit Momentum (`+6.0` on crit) + Style hit siphon (e.g. Force Affinity `+6.0`).
    pub fp_refund: f32,
    /// True when a Critical Strike feat procs a Fortitude stun check on a critical hit.
    pub triggers_crit_stun_save: bool,
    /// Fortitude DC for the Critical Strike stun check (0 when not triggered).
    pub crit_stun_dc: i32,
}

/// Returns the Heavy / Power Attack critical multiplier bonus (`+1.0x`), strictly gated to actual
/// Heavy or Power Attack swings (`0.0` on light strikes -- even inside heavy/power styles like
/// Teras Kasi or Vanguard Power!).
#[inline]
pub const fn power_attack_crit_bonus(is_heavy_or_power_attack: bool) -> f32 {
    if is_heavy_or_power_attack { 1.0 } else { 0.0 }
}

/// Additive + Crit Burst strike calculator replacing runaway `9.66x` multiplicative compounding.
///
/// Formula:
/// - `additive_mult = 1.0 + combo_delta + guard_break_bonus + flank_bonus + (zone.damage_mult - 1.0)`
/// - `crit_mult = style.crit_mult + (1.0 ONLY when is_heavy_or_power_attack) + int_weakpoint_crit_mult_bonus`
/// - `raw = base_damage * additive_mult * (crit_mult if is_crit else 1.0) + flat_bonuses + sneak_attack`
/// - Mitigated cleanly by percentage DR and reworked Energy Resistance (Energy/Blaster only).
/// - Blocked Heavy strikes deal **`1.65x`** posture damage scaled by STR & Style guard-break (NEVER instant `= enemy.guard`!).
pub fn compute_balanced_strike(input: &BalancedStrikeInput) -> BalancedStrikeOutput {
    compute_balanced_strike_with_descriptor(input, input.style.descriptor(), 0.0)
}

/// Computes a balanced strike using a 3-layer simultaneous [`LayeredStyleState`] (Weapon/Martial Form
/// + optional Feat Form + optional Force Form) with bounded, normalized crit & posture scaling.
///
/// `FeatFormKind::Power`'s extra crit burst applies ONLY on actual Heavy / Power Attacks
/// (`input.is_heavy_or_power_attack == true`), NEVER on light strikes!
pub fn compute_balanced_strike_layered(
    input: &BalancedStrikeInput,
    layered: &LayeredStyleState,
) -> BalancedStrikeOutput {
    let desc = layered.combined_descriptor();
    let feat_heavy_crit = if input.is_heavy_or_power_attack {
        layered.feat_heavy_only_crit_add()
    } else {
        0.0
    };
    compute_balanced_strike_with_descriptor(input, desc, feat_heavy_crit)
}

fn compute_balanced_strike_with_descriptor(
    input: &BalancedStrikeInput,
    desc: StyleDescriptor,
    extra_heavy_only_crit: f32,
) -> BalancedStrikeOutput {
    let zone = input.hit_zone.modifiers();

    // Additive multiplier stack (bounded, transparent, no 9.66x exponential blowout).
    let zone_delta = zone.damage_mult - 1.0;
    let ranged_delta = if input.damage_kind == DamageKind::EnergyBlaster {
        desc.ranged_dmg_mult - 1.0
    } else {
        0.0
    };
    let effective_additive_mult = (1.0
        + input.combo_delta.max(0.0)
        + input.guard_break_bonus.max(0.0)
        + input.flank_bonus.max(0.0)
        + zone_delta
        + ranged_delta)
        .max(0.25);

    // Effective critical multiplier: `+1.0x` Heavy/Power crit bonus applies strictly on actual
    // Heavy/Power Attacks (NEVER on light strikes in power styles!), capped safely at `4.60x`.
    let power_crit_add = power_attack_crit_bonus(input.is_heavy_or_power_attack)
        + if input.is_heavy_or_power_attack {
            extra_heavy_only_crit.max(0.0)
        } else {
            0.0
        };
    let int_weakpoint_add = int_weakpoint_crit_mult_bonus(input.int_score, input.hit_zone, input.is_flank);
    let effective_crit_mult = if input.is_crit {
        (desc.crit_mult + power_crit_add + int_weakpoint_add).min(4.60)
    } else {
        1.0
    };

    // Sneak Attack dice (never multiplied by crit - exact D20 / KOTOR II rule).
    let sneak_eligible = input.sneak_attack_dice > 0
        && (input.is_flank || input.is_target_debilitated || input.is_attacker_stealthed);
    let sneak_attack_damage = if sneak_eligible {
        input
            .sneak_attack_roll_override
            .unwrap_or(3.5 * input.sneak_attack_dice as f32)
    } else {
        0.0
    };

    // Core damage before percentage mitigation.
    let mut damage = input.base_damage.max(0.0) * effective_additive_mult * effective_crit_mult
        + input.flat_bonuses
        + sneak_attack_damage;

    // If blocked, chip HP is heavily reduced while posture absorbs the brunt of the blow.
    if input.is_blocked_by_target {
        damage *= 0.20;
    }

    // Apply percentage DR & reworked Energy Resistance (NEVER flat 30 DR reducing hits to 1 HP!).
    let dr_mult = (1.0 - input.target_dr_pct.clamp(0.0, 0.75)).max(0.25);
    let er_mult = energy_resistance_mult(input.target_energy_res_tier, input.damage_kind);
    let final_damage = (damage * dr_mult * er_mult).max(1.0);

    // Non-instant posture damage: Heavy strikes deal 1.65x poise, scaled by Style, STR, and HitZone.
    let heavy_poise_mult = if input.is_heavy_or_power_attack { 1.65 } else { 1.0 };
    let block_poise_mult = if input.is_blocked_by_target { 1.15 } else { 1.0 };
    let posture_damage = input.base_posture_damage.max(0.0)
        * heavy_poise_mult
        * block_poise_mult
        * desc.guard_break_mult
        * str_poise_break_mult(input.str_score)
        * zone.posture_damage_mult;

    // Crit Momentum (+6 FP on crit) + Style on-hit siphon (Force Affinity +6 FP).
    let crit_fp = if input.is_crit { 6.0 } else { 0.0 };
    let fp_refund = crit_fp + desc.fp_siphon_on_hit;

    // Critical Strike stun Fortitude save check on crit.
    let triggers_crit_stun_save = input.is_crit && input.critical_strike_tier > 0 && !input.is_blocked_by_target;
    let crit_stun_dc = if triggers_crit_stun_save {
        10 + (input.attacker_level as i32) / 2
            + ability_mod(input.str_score).max(0)
            + (input.critical_strike_tier.min(3) as i32) * 2
    } else {
        0
    };

    BalancedStrikeOutput {
        final_damage,
        effective_additive_mult,
        effective_crit_mult,
        sneak_attack_damage,
        posture_damage,
        fp_refund,
        triggers_crit_stun_save,
        crit_stun_dc,
    }
}

// ---------------- Finite Player Guard / Posture State ----------------

/// Outcome of blocking an incoming attack against [`PlayerPostureState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockOutcome {
    /// Block held; guard posture absorbed `posture_drained`.
    Blocked { posture_drained: f32, remaining: f32 },
    /// Posture bar hit `0.0`; player enters `1.1 s` guard-break stagger!
    GuardBroken { stagger_s: f32 },
}

/// Reward granted when timing a Perfect Parry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerfectParryReward {
    pub posture_restored: f32,
    pub fp_refund: f32,
}

/// Finite Player Guard / Posture meter preventing infinite passive block-turtling.
///
/// - `max = 100.0 + con_mod * 8.0 + class_or_style_bonus`
/// - Standard block drains `incoming * style.posture_drain_mult` and delays regen for `1.4 s`
/// - Reaching `0.0` triggers a `1.1 s` guard-break stagger
/// - Perfect Parry costs `0` posture and refunds **`+18` posture & `+15` FP**!
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerPostureState {
    pub current: f32,
    pub max: f32,
    pub regen_delay_s: f32,
    pub regen_rate_per_s: f32,
    pub guard_break_stagger_s: f32,
}

impl PlayerPostureState {
    pub const REGEN_DELAY_ON_BLOCK_S: f32 = 1.4;
    pub const GUARD_BREAK_STAGGER_S: f32 = 1.1;
    pub const PERFECT_PARRY_POSTURE_REFUND: f32 = 18.0;
    pub const PERFECT_PARRY_FP_REFUND: f32 = 15.0;

    /// Initializes a full finite posture bar from CON score and class/style guard bonus.
    pub fn new(con_score: u8, class_or_style_bonus: f32) -> Self {
        let max = (100.0 + (ability_mod(con_score) as f32) * 8.0 + class_or_style_bonus).max(40.0);
        Self {
            current: max,
            max,
            regen_delay_s: 0.0,
            regen_rate_per_s: 28.0,
            guard_break_stagger_s: 0.0,
        }
    }

    #[inline]
    pub fn is_guard_broken(&self) -> bool {
        self.guard_break_stagger_s > 0.0
    }

    #[inline]
    pub fn ratio(&self) -> f32 {
        (self.current / self.max.max(1.0)).clamp(0.0, 1.0)
    }

    /// Processes a standard held block impact.
    pub fn on_block_hit(&mut self, raw_posture_dmg: f32, style_posture_drain_mult: f32) -> BlockOutcome {
        let drained = (raw_posture_dmg.max(0.0)) * style_posture_drain_mult.max(0.1);
        self.current = (self.current - drained).max(0.0);
        self.regen_delay_s = Self::REGEN_DELAY_ON_BLOCK_S;
        if self.current <= 0.0 {
            self.guard_break_stagger_s = Self::GUARD_BREAK_STAGGER_S;
            BlockOutcome::GuardBroken {
                stagger_s: Self::GUARD_BREAK_STAGGER_S,
            }
        } else {
            BlockOutcome::Blocked {
                posture_drained: drained,
                remaining: self.current,
            }
        }
    }

    /// Processes a timed Perfect Parry (`0` drain, `+18` posture restored, `+15` FP refunded).
    pub fn on_perfect_parry(&mut self) -> PerfectParryReward {
        let before = self.current;
        self.current = (self.current + Self::PERFECT_PARRY_POSTURE_REFUND).min(self.max);
        self.regen_delay_s = 0.0;
        PerfectParryReward {
            posture_restored: self.current - before,
            fp_refund: Self::PERFECT_PARRY_FP_REFUND,
        }
    }

    /// Advances stagger, regen-delay, and posture recovery timers by `dt_s` seconds.
    pub fn tick(&mut self, dt_s: f32) {
        let dt = dt_s.max(0.0);
        if self.guard_break_stagger_s > 0.0 {
            self.guard_break_stagger_s = (self.guard_break_stagger_s - dt).max(0.0);
            if self.guard_break_stagger_s == 0.0 && self.current <= 0.0 {
                // Recover to 50% guard after surviving guard-break stagger.
                self.current = self.max * 0.50;
            }
            return;
        }
        if self.regen_delay_s > 0.0 {
            self.regen_delay_s = (self.regen_delay_s - dt).max(0.0);
            return;
        }
        if self.current < self.max {
            self.current = (self.current + self.regen_rate_per_s * dt).min(self.max);
        }
    }
}

// ---------------- Enemy Saving Throws & Boss CC Diminishing Returns ----------------

/// D20 / KOTOR II saving throw category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveKind {
    Will,
    Fortitude,
    Reflex,
}

/// Complete Fortitude / Reflex / Will save profile for any combatant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnemySaves {
    pub fortitude: i32,
    pub reflex: i32,
    pub will: i32,
}

impl EnemySaves {
    #[inline]
    pub const fn bonus(&self, kind: SaveKind) -> i32 {
        match kind {
            SaveKind::Fortitude => self.fortitude,
            SaveKind::Reflex => self.reflex,
            SaveKind::Will => self.will,
        }
    }
}

/// Outcome of a saving throw against a Force power or stun effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SaveOutcome {
    pub saved: bool,
    pub d20_roll: u8,
    pub total: i32,
    pub dc: i32,
    /// Force damage multiplier (`1.0` on failed save; `0.5` on save, or `0.0` on Reflex save with Evasion).
    pub damage_mult: f32,
    /// CC duration multiplier (`1.0` on failed save; `0.0` if CC negated on save, `0.5` if partial CC).
    pub cc_duration_mult: f32,
}

/// Deterministic splitmix64-derived `1..=20` roll for reproducible combat & unit tests.
#[inline]
pub fn roll_d20_seeded(seed: u64) -> u8 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z % 20) + 1) as u8
}

/// Computes Force power Difficulty Class: `5 + caster_level + max(WIS_mod, CHA_mod) + force_focus_dc`.
#[inline]
pub const fn force_power_dc(
    caster_level: u8,
    wis_score: u8,
    cha_score: u8,
    force_focus_dc: i32,
) -> i32 {
    let wis_m = ability_mod(wis_score);
    let cha_m = ability_mod(cha_score);
    let best_cast_mod = if wis_m >= cha_m { wis_m } else { cha_m };
    5 + (caster_level as i32) + best_cast_mod + force_focus_dc
}

/// Resolves an enemy saving throw using an explicit `d20_roll` (`1..=20`).
///
/// - Natural `1` always fails; natural `20` always saves.
/// - `opp_force_save_delta` (e.g., `-2` from Force Mastery) directly reduces the defender's save bonus.
/// - On save: Force damage is halved (`0.5x`, or `0.0x` on Reflex save with Evasion), and CC is
///   either negated (`0.0x` when `cc_negated_on_save`) or halved (`0.5x`).
pub fn resolve_saving_throw_with_roll(
    saves: EnemySaves,
    kind: SaveKind,
    force_dc: i32,
    opp_force_save_delta: i32,
    target_has_evasion: bool,
    cc_negated_on_save: bool,
    d20_roll: u8,
) -> SaveOutcome {
    let roll = d20_roll.clamp(1, 20);
    let total = (roll as i32) + saves.bonus(kind) + opp_force_save_delta;
    let saved = if roll == 1 {
        false
    } else if roll == 20 {
        true
    } else {
        total >= force_dc
    };

    let damage_mult = if !saved {
        1.0
    } else if kind == SaveKind::Reflex && target_has_evasion {
        0.0
    } else {
        0.5
    };

    let cc_duration_mult = if !saved {
        1.0
    } else if cc_negated_on_save {
        0.0
    } else {
        0.5
    };

    SaveOutcome {
        saved,
        d20_roll: roll,
        total,
        dc: force_dc,
        damage_mult,
        cc_duration_mult,
    }
}

/// Resolves an enemy saving throw using [`roll_d20_seeded`].
pub fn resolve_saving_throw(
    saves: EnemySaves,
    kind: SaveKind,
    force_dc: i32,
    opp_force_save_delta: i32,
    target_has_evasion: bool,
    cc_negated_on_save: bool,
    rng_seed: u64,
) -> SaveOutcome {
    resolve_saving_throw_with_roll(
        saves,
        kind,
        force_dc,
        opp_force_save_delta,
        target_has_evasion,
        cc_negated_on_save,
        roll_d20_seeded(rng_seed),
    )
}

/// Result of attempting to apply crowd control to a boss under [`BossCcDiminishingReturns`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossCcResult {
    pub applied_duration_s: f32,
    pub mult_used: f32,
    pub triggered_unstoppable: bool,
    pub immune_unstoppable: bool,
}

/// Boss crowd-control diminishing returns tracker preventing Stasis/Insanity perma-stun lock.
///
/// Exact progression: `1.0 -> 0.50 -> 0.25 -> 0.0 (4.5 s Unstoppable)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossCcDiminishingReturns {
    pub cc_stacks: u8,
    pub unstoppable_remaining_s: f32,
    pub decay_timer_s: f32,
}

impl Default for BossCcDiminishingReturns {
    fn default() -> Self {
        Self::new()
    }
}

impl BossCcDiminishingReturns {
    pub const UNSTOPPABLE_DURATION_S: f32 = 4.5;
    pub const DR_RESET_WINDOW_S: f32 = 12.0;

    pub const fn new() -> Self {
        Self {
            cc_stacks: 0,
            unstoppable_remaining_s: 0.0,
            decay_timer_s: 0.0,
        }
    }

    #[inline]
    pub fn is_unstoppable(&self) -> bool {
        self.unstoppable_remaining_s > 0.0
    }

    /// Multiplier that the NEXT crowd-control application will receive.
    #[inline]
    pub fn next_mult(&self) -> f32 {
        if self.is_unstoppable() {
            return 0.0;
        }
        match self.cc_stacks {
            0 => 1.0,
            1 => 0.50,
            2 => 0.25,
            _ => 0.0,
        }
    }

    /// Applies a crowd-control effect of `base_duration_s` and advances DR stacks.
    pub fn apply_cc(&mut self, base_duration_s: f32) -> BossCcResult {
        if self.is_unstoppable() {
            return BossCcResult {
                applied_duration_s: 0.0,
                mult_used: 0.0,
                triggered_unstoppable: false,
                immune_unstoppable: true,
            };
        }

        let mult = self.next_mult();
        self.decay_timer_s = Self::DR_RESET_WINDOW_S;

        if mult <= 0.0 {
            self.unstoppable_remaining_s = Self::UNSTOPPABLE_DURATION_S;
            self.cc_stacks = 0;
            return BossCcResult {
                applied_duration_s: 0.0,
                mult_used: 0.0,
                triggered_unstoppable: true,
                immune_unstoppable: false,
            };
        }

        self.cc_stacks = self.cc_stacks.saturating_add(1);
        BossCcResult {
            applied_duration_s: base_duration_s.max(0.0) * mult,
            mult_used: mult,
            triggered_unstoppable: false,
            immune_unstoppable: false,
        }
    }

    /// Advances Unstoppable and DR-decay timers by `dt_s` seconds.
    pub fn tick(&mut self, dt_s: f32) {
        let dt = dt_s.max(0.0);
        if self.unstoppable_remaining_s > 0.0 {
            self.unstoppable_remaining_s = (self.unstoppable_remaining_s - dt).max(0.0);
            if self.unstoppable_remaining_s == 0.0 {
                self.cc_stacks = 0;
                self.decay_timer_s = 0.0;
            }
            return;
        }
        if self.cc_stacks > 0 && self.decay_timer_s > 0.0 {
            self.decay_timer_s = (self.decay_timer_s - dt).max(0.0);
            if self.decay_timer_s == 0.0 {
                self.cc_stacks = 0;
            }
        }
    }
}

// ---------------- State-Driven Force Combos ----------------

/// Active status flags on a target used to trigger state-driven Force Combos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TargetStatusFlags {
    pub shocked: bool,
    pub stasis_or_insanity: bool,
    pub plagued: bool,
    pub has_active_buffs: bool,
}

/// Follow-up combat or Force action tested against [`TargetStatusFlags`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForceActionKind {
    WaveOrPush,
    MeleeOrBlasterStrike,
    DeathField,
    ForceBreach,
    Lightning,
    Other,
}

/// Named state-driven Force Combo detonations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForceComboKind {
    /// `Shocked + Wave/Push` -> `+35%` damage, `+60` poise detonation!
    ElectroKineticDetonation,
    /// `Stasis/Insanity + Strike` -> `+25%` damage & enables Sneak Attack!
    ShatterFlank,
    /// `Plague + Death Field` -> `+25%` drain!
    PlagueSiphon,
    /// `Force Breach vs Buffed` -> `+50` poise Resonance Backlash!
    ResonanceBacklash,
}

/// Computed bonus payload when a state-driven Force Combo triggers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForceComboBonus {
    pub kind: ForceComboKind,
    pub banner: &'static str,
    pub damage_mult: f32,
    pub bonus_poise_damage: f32,
    pub drain_mult: f32,
    pub enables_sneak_attack: bool,
}

/// Detects authentic state-driven Force Combos from `(status, action)`.
pub const fn detect_force_combo(
    status: TargetStatusFlags,
    action: ForceActionKind,
) -> Option<ForceComboBonus> {
    match action {
        ForceActionKind::WaveOrPush if status.shocked => Some(ForceComboBonus {
            kind: ForceComboKind::ElectroKineticDetonation,
            banner: "ELECTRO-KINETIC DETONATION!",
            damage_mult: 1.35,
            bonus_poise_damage: 60.0,
            drain_mult: 1.0,
            enables_sneak_attack: false,
        }),
        ForceActionKind::MeleeOrBlasterStrike if status.stasis_or_insanity => Some(ForceComboBonus {
            kind: ForceComboKind::ShatterFlank,
            banner: "SHATTER FLANK!",
            damage_mult: 1.25,
            bonus_poise_damage: 20.0,
            drain_mult: 1.0,
            enables_sneak_attack: true,
        }),
        ForceActionKind::DeathField if status.plagued => Some(ForceComboBonus {
            kind: ForceComboKind::PlagueSiphon,
            banner: "PLAGUE SIPHON!",
            damage_mult: 1.15,
            bonus_poise_damage: 15.0,
            drain_mult: 1.25,
            enables_sneak_attack: false,
        }),
        ForceActionKind::ForceBreach if status.has_active_buffs => Some(ForceComboBonus {
            kind: ForceComboKind::ResonanceBacklash,
            banner: "RESONANCE BACKLASH!",
            damage_mult: 1.15,
            bonus_poise_damage: 50.0,
            drain_mult: 1.0,
            enables_sneak_attack: false,
        }),
        _ => None,
    }
}

// ============================================================================
// 7. 13 Iconic KOTOR Build & Challenge-Run Presets
// ============================================================================

/// All 13 iconic KOTOR I/II class, prestige-class, and challenge-run build presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuildPresetId {
    SoldierVanguard,
    ScoutMarksman,
    ScoundrelGunslinger,
    JediGuardianDuelist,
    JediConsularSage,
    JediSentinelShadow,
    WeaponMasterShienCrit,
    MarauderJuyoFury,
    ConsularMarauderHybrid,
    WatchmanAssassinCrit,
    JediMasterSithLord,
    UnarmedTerasKasi,
    BlastersOnlyGunFu,
}

impl BuildPresetId {
    /// All 13 presets in canonical display order.
    pub const ALL: [Self; 13] = [
        Self::SoldierVanguard,
        Self::ScoutMarksman,
        Self::ScoundrelGunslinger,
        Self::JediGuardianDuelist,
        Self::JediConsularSage,
        Self::JediSentinelShadow,
        Self::WeaponMasterShienCrit,
        Self::MarauderJuyoFury,
        Self::ConsularMarauderHybrid,
        Self::WatchmanAssassinCrit,
        Self::JediMasterSithLord,
        Self::UnarmedTerasKasi,
        Self::BlastersOnlyGunFu,
    ];

    /// Cycles cleanly forward/backward through all 13 build presets.
    pub fn step(self, delta: i32) -> Self {
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0) as i32;
        Self::ALL[(idx + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}

/// Complete character build sheet combining class split, alignment, Masters, attributes, gear, and feats.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassBuildProfile {
    pub id: BuildPresetId,
    pub display_name: &'static str,
    pub subtitle: &'static str,
    pub base_class: KotorClass,
    pub base_level: u8,
    pub prestige_class: Option<KotorClass>,
    pub prestige_level: u8,
    pub alignment: u8,
    pub masters_completed: u8,
    pub masters_before_prestige: u8,
    pub base_abilities: AbilityScores,
    pub weapon_kind: WeaponKind,
    pub weapon_is_keen: bool,
    pub default_style: ActiveStyle,
    pub feats: Vec<u16>,
    pub known_form_spells: Vec<u16>,
    pub undivided: UndividedProfileState,
}

impl ClassBuildProfile {
    #[inline]
    pub const fn total_level(&self) -> u8 {
        self.base_level.saturating_add(self.prestige_level)
    }

    #[inline]
    pub const fn jedi_level(&self) -> u8 {
        let a = if self.base_class.is_jedi() { self.base_level } else { 0 };
        let b = match self.prestige_class {
            Some(p) if p.is_jedi() => self.prestige_level,
            _ => 0,
        };
        a.saturating_add(b)
    }

    /// Builds exact KOTOR II [`FormEligibility`] for this build profile, including feat-driven
    /// Unarmed Martial Arts discipline unlocks.
    pub fn eligibility(&self) -> FormEligibility {
        FormEligibility::new(
            self.base_class,
            self.prestige_class,
            self.jedi_level(),
            self.masters_completed,
            self.masters_before_prestige,
            self.alignment,
            &self.known_form_spells,
        )
        .with_feats(&self.feats)
    }

    /// Builds a legal default 3-layer [`LayeredStyleState`] for this profile (automatically
    /// pairing its primary weapon/martial form with an owned Feat Form and unlocked Force Form).
    pub fn default_layered_style(&self) -> LayeredStyleState {
        let elig = self.eligibility();
        let passives = self.passives();
        let fallback_weapon = match elig.default_style_for(self.weapon_kind) {
            ActiveStyle::Lightsaber(f) => WeaponFormLayer::Lightsaber(f),
            ActiveStyle::Unarmed(d) => WeaponFormLayer::Unarmed(d),
            ActiveStyle::Blaster(d) => WeaponFormLayer::Blaster(d),
            ActiveStyle::NonJediMelee(d) => WeaponFormLayer::NonJediMelee(d),
            ActiveStyle::Force(_) => WeaponFormLayer::Unarmed(UnarmedDiscipline::EchaniBoxing),
        };
        let mut layered = LayeredStyleState::from_active_style(self.default_style, fallback_weapon);
        if let Some((feat, tier)) = [
            (FeatFormKind::Power, FeatFormKind::Power.feat_tier_for(self.weapon_kind, &passives)),
            (FeatFormKind::Critical, FeatFormKind::Critical.feat_tier_for(self.weapon_kind, &passives)),
            (FeatFormKind::Flurry, FeatFormKind::Flurry.feat_tier_for(self.weapon_kind, &passives)),
        ]
        .into_iter()
        .filter(|&(_, t)| t > 0)
        .max_by_key(|&(_, t)| t)
        {
            layered = layered.with_feat_form(feat, tier);
        }
        if layered.force_form.is_none() && elig.is_jedi() {
            for preferred in [
                ForceFormKind::Mastery,
                ForceFormKind::Potency,
                ForceFormKind::Affinity,
                ForceFormKind::Channel,
            ] {
                if elig.has_force_form(preferred) {
                    layered = layered.with_force_form(preferred);
                    break;
                }
            }
        }
        layered
    }

    /// Validates a 3-layer [`LayeredStyleState`] against this profile's weapon, forms, and feats.
    pub fn can_use_layered_style(&self, layered: &LayeredStyleState) -> Result<(), &'static str> {
        can_use_layered_style(layered, self.weapon_kind, &self.eligibility(), &self.passives())
    }

    /// Computes authentic derived [`ClassPassives`] for this build profile (honoring live
    /// [`UndividedProfileState`] when set).
    pub fn passives(&self) -> ClassPassives {
        ClassPassives::compute_for_profile(
            self.base_class,
            self.base_level,
            self.prestige_class,
            self.prestige_level,
            self.alignment,
            &self.feats,
            self.undivided,
        )
    }

    /// Ability scores including stacked Light/Dark/Undivided alignment mastery bonuses.
    pub fn effective_abilities(&self) -> AbilityScores {
        let mastery = AlignmentMasteryBonus::compute_for_profile(
            self.base_class,
            self.prestige_class,
            self.alignment,
            self.undivided,
        );
        self.base_abilities.with_mastery(mastery)
    }

    /// Maximum Vitality (HP) from exact original KOTOR II `CSWSCreature::GetMaxHitPoints`
    /// (`engine/rules/src/creature.rs:34-65`): per level `(hit_die + con_mod).max(1) + toughness_per_lvl`
    /// (`+1` Toughness `0x54`, `+2` Improved `0x7c` / Master `0x7b`), plus `+25` once for `0xce`.
    pub fn max_hp(&self) -> i32 {
        self.max_hp_with_con_bonus(0)
    }

    /// Exact KOTOR II Maximum Vitality (HP) including temporary CON buffs (e.g. Force Valor / Stims).
    pub fn max_hp_with_con_bonus(&self, bonus_con: i32) -> i32 {
        let ab = self.effective_abilities();
        let eff_con = (ab.con_score as i32 + bonus_con).clamp(1, 99) as u8;
        let con_m = ability_mod(eff_con);
        let passives = self.passives();
        let toughness_per_lvl = match passives.toughness_tier {
            0 => 0,
            1 => 1,
            _ => 2,
        };
        let base_hp = (self.base_level as i32) * ((self.base_class.hit_die() + con_m).max(1) + toughness_per_lvl);
        let prestige_hp = match self.prestige_class {
            Some(p) if self.prestige_level > 0 => {
                (self.prestige_level as i32) * ((p.hit_die() + con_m).max(1) + toughness_per_lvl)
            }
            _ => 0,
        };
        let bonus_25 = if self.feats.contains(&feat_id::HIT_POINTS_25) { 25 } else { 0 };
        (base_hp + prestige_hp + bonus_25).max(1)
    }

    /// Maximum Force Points (FP) from exact Force Dice, WIS+CHA mods, and Dark Side Force mastery (`0` for non-Jedi).
    pub fn max_fp(&self) -> i32 {
        if self.jedi_level() == 0 {
            return 0;
        }
        let ab = self.effective_abilities();
        let cast_mod = ability_mod(ab.wis_score) + ability_mod(ab.cha_score);
        let passives = self.passives();
        let base_fp = if self.base_class.is_jedi() {
            (self.base_level as i32) * (self.base_class.force_die() + cast_mod).max(1)
        } else {
            0
        };
        let prestige_fp = match self.prestige_class {
            Some(p) if p.is_jedi() => (self.prestige_level as i32) * (p.force_die() + cast_mod).max(1),
            _ => 0,
        };
        (base_fp + prestige_fp + passives.alignment_mastery_bonus.max_fp_bonus).max(0)
    }

    /// Combined Base Attack Bonus across base and prestige classes.
    pub fn base_attack_bonus(&self) -> i32 {
        let b = self.base_class.bab_at_level(self.base_level);
        let p = match self.prestige_class {
            Some(pc) => pc.bab_at_level(self.prestige_level),
            None => 0,
        };
        b + p
    }

    /// Total Fortitude, Reflex, and Will saving throws (class tracks + CON/DEX/WIS modifiers).
    pub fn saves(&self) -> EnemySaves {
        let ab = self.effective_abilities();
        let (bf, br, bw) = self.base_class.save_tracks();
        let (mut fort, mut refl, mut will) = (
            bf.bonus_at_level(self.base_level),
            br.bonus_at_level(self.base_level),
            bw.bonus_at_level(self.base_level),
        );
        if let Some(pc) = self.prestige_class {
            let (pf, pr, pw) = pc.save_tracks();
            fort += pf.bonus_at_level(self.prestige_level);
            refl += pr.bonus_at_level(self.prestige_level);
            will += pw.bonus_at_level(self.prestige_level);
        }
        EnemySaves {
            fortitude: fort + ability_mod(ab.con_score),
            reflex: refl + ability_mod(ab.dex_score),
            will: will + ability_mod(ab.wis_score),
        }
    }

    /// Builds the initial finite [`PlayerPostureState`] for this profile.
    pub fn initial_posture(&self) -> PlayerPostureState {
        let ab = self.effective_abilities();
        let class_bonus = match self.prestige_class.unwrap_or(self.base_class) {
            KotorClass::Soldier | KotorClass::JediGuardian | KotorClass::JediWeaponMaster | KotorClass::SithMarauder => 20.0,
            KotorClass::Scout | KotorClass::JediSentinel | KotorClass::JediWatchman | KotorClass::SithAssassin => 10.0,
            _ => 0.0,
        };
        PlayerPostureState::new(ab.con_score, class_bonus)
    }

    /// Validates `style` against this build's equipped weapon and form eligibility.
    pub fn can_use_active_style(&self, style: ActiveStyle) -> Result<(), &'static str> {
        can_use_style(style, self.weapon_kind, &self.eligibility())
    }
}

/// Constructs any of the 13 iconic KOTOR I/II class & challenge-run presets.
pub fn build_preset(id: BuildPresetId) -> ClassBuildProfile {
    use feat_id::*;
    match id {
        BuildPresetId::SoldierVanguard => ClassBuildProfile {
            id,
            display_name: "SOLDIER VANGUARD",
            subtitle: "Lv20 Soldier - Power Attack III / Heavy Armor / Vibroblade & Rifle",
            base_class: KotorClass::Soldier,
            base_level: 20,
            prestige_class: None,
            prestige_level: 0,
            alignment: 50,
            masters_completed: 0,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 32,
                dex_score: 20,
                con_score: 30,
                int_score: 14,
                wis_score: 14,
                cha_score: 14,
            },
            weapon_kind: WeaponKind::MeleeTwoHand,
            weapon_is_keen: false,
            default_style: ActiveStyle::NonJediMelee(NonJediDiscipline::VanguardPower),
            feats: vec![
                POWER_ATTACK,
                IMPROVED_POWER_ATTACK,
                MASTER_POWER_ATTACK,
                FLURRY,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
                MASTER_TOUGHNESS,
                CLOSE_COMBAT,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::ScoutMarksman => ClassBuildProfile {
            id,
            display_name: "SCOUT MARKSMAN",
            subtitle: "Lv20 Scout - Rapid Shot III / Precise Shot V / Evasion",
            base_class: KotorClass::Scout,
            base_level: 20,
            prestige_class: None,
            prestige_level: 0,
            alignment: 55,
            masters_completed: 0,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 16,
                dex_score: 34,
                con_score: 24,
                int_score: 22,
                wis_score: 18,
                cha_score: 14,
            },
            weapon_kind: WeaponKind::BlasterRifle,
            weapon_is_keen: true,
            default_style: ActiveStyle::Blaster(BlasterDiscipline::MarksmanSniper),
            feats: vec![
                RAPID_SHOT,
                IMPROVED_RAPID_SHOT,
                MASTER_RAPID_SHOT,
                SNIPER_SHOT,
                IMPROVED_SNIPER_SHOT,
                PRECISE_SHOT_5,
                EVASION,
                CLOSE_COMBAT,
                TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::ScoundrelGunslinger => ClassBuildProfile {
            id,
            display_name: "SCOUNDREL GUNSLINGER",
            subtitle: "Lv20 Scoundrel - Sniper Shot III / Sneak Attack X / Dual Crit",
            base_class: KotorClass::Scoundrel,
            base_level: 20,
            prestige_class: None,
            prestige_level: 0,
            alignment: 45,
            masters_completed: 0,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 14,
                dex_score: 36,
                con_score: 20,
                int_score: 22,
                wis_score: 16,
                cha_score: 20,
            },
            weapon_kind: WeaponKind::BlasterDualPistols,
            weapon_is_keen: true,
            default_style: ActiveStyle::Blaster(BlasterDiscipline::GunslingerFan),
            feats: vec![
                SNIPER_SHOT,
                IMPROVED_SNIPER_SHOT,
                MASTER_SNIPER_SHOT,
                RAPID_SHOT,
                IMPROVED_RAPID_SHOT,
                PRECISE_SHOT_4,
                EVASION,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::JediGuardianDuelist => ClassBuildProfile {
            id,
            display_name: "JEDI GUARDIAN DUELIST",
            subtitle: "Lv20 Guardian - Force Jump +4 / Makashi & Shien Mastery",
            base_class: KotorClass::JediGuardian,
            base_level: 20,
            prestige_class: None,
            prestige_level: 0,
            alignment: 80,
            masters_completed: 3,
            masters_before_prestige: 3,
            base_abilities: AbilityScores {
                str_score: 32,
                dex_score: 24,
                con_score: 26,
                int_score: 16,
                wis_score: 20,
                cha_score: 18,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: true,
            default_style: ActiveStyle::Lightsaber(LightsaberForm::Shien),
            feats: vec![
                FLURRY,
                IMPROVED_FLURRY,
                MASTER_FLURRY,
                POWER_ATTACK,
                IMPROVED_POWER_ATTACK,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::JediConsularSage => ClassBuildProfile {
            id,
            display_name: "JEDI CONSULAR SAGE",
            subtitle: "Lv20 Consular - Force Focus +4 / Force Storm & Force Mastery",
            base_class: KotorClass::JediConsular,
            base_level: 20,
            prestige_class: None,
            prestige_level: 0,
            alignment: 95,
            masters_completed: 3,
            masters_before_prestige: 3,
            base_abilities: AbilityScores {
                str_score: 14,
                dex_score: 20,
                con_score: 22,
                int_score: 20,
                wis_score: 38,
                cha_score: 30,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: false,
            default_style: ActiveStyle::Force(ForceFormKind::Mastery),
            feats: vec![TOUGHNESS, IMPROVED_TOUGHNESS, WEAPON_FINESSE_LIGHTSABER],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::JediSentinelShadow => ClassBuildProfile {
            id,
            display_name: "JEDI SENTINEL SHADOW",
            subtitle: "Lv20 Sentinel - Force Immunities / Niman Spellblade & Shien",
            base_class: KotorClass::JediSentinel,
            base_level: 20,
            prestige_class: None,
            prestige_level: 0,
            alignment: 75,
            masters_completed: 3,
            masters_before_prestige: 3,
            base_abilities: AbilityScores {
                str_score: 20,
                dex_score: 32,
                con_score: 24,
                int_score: 24,
                wis_score: 24,
                cha_score: 18,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: true,
            default_style: ActiveStyle::Lightsaber(LightsaberForm::Niman),
            feats: vec![
                WEAPON_FINESSE_LIGHTSABER,
                WEAPON_FINESSE_MELEE,
                CRITICAL_STRIKE,
                IMPROVED_CRITICAL_STRIKE,
                MASTER_CRITICAL_STRIKE,
                TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::WeaponMasterShienCrit => ClassBuildProfile {
            id,
            display_name: "WEAPON MASTER // SHIEN CRIT",
            subtitle: "Lv28 Guardian 15 / Weapon Master 13 - Keen Shien 3x/4x Executioner",
            base_class: KotorClass::JediGuardian,
            base_level: 15,
            prestige_class: Some(KotorClass::JediWeaponMaster),
            prestige_level: 13,
            alignment: 95,
            masters_completed: 3,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 40, // +6 STR from stacked LS Body mastery -> 46 STR!
                dex_score: 26,
                con_score: 32,
                int_score: 18,
                wis_score: 22,
                cha_score: 18,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: true,
            default_style: ActiveStyle::Lightsaber(LightsaberForm::Shien),
            feats: vec![
                POWER_ATTACK,
                IMPROVED_POWER_ATTACK,
                MASTER_POWER_ATTACK,
                CRITICAL_STRIKE,
                IMPROVED_CRITICAL_STRIKE,
                MASTER_CRITICAL_STRIKE,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
                MASTER_TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::MarauderJuyoFury => ClassBuildProfile {
            id,
            display_name: "MARAUDER // JUYO FURY",
            subtitle: "Lv28 Guardian 15 / Sith Marauder 13 - Juyo + Speed + Flurry + Fury Blender",
            base_class: KotorClass::JediGuardian,
            base_level: 15,
            prestige_class: Some(KotorClass::SithMarauder),
            prestige_level: 13,
            alignment: 5,
            masters_completed: 3,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 44,
                dex_score: 28,
                con_score: 34,
                int_score: 14,
                wis_score: 18,
                cha_score: 18,
            },
            weapon_kind: WeaponKind::LightsaberDual,
            weapon_is_keen: true,
            default_style: ActiveStyle::Lightsaber(LightsaberForm::Juyo),
            feats: vec![
                FLURRY,
                IMPROVED_FLURRY,
                MASTER_FLURRY,
                POWER_ATTACK,
                IMPROVED_POWER_ATTACK,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
                MASTER_TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::ConsularMarauderHybrid => ClassBuildProfile {
            id,
            display_name: "CONSULAR / MARAUDER HYBRID",
            subtitle: "Lv30 Consular 15 / Marauder 15 - Force Potency (M1) + Ataru & Juyo (M2-M3) + Focus +4",
            base_class: KotorClass::JediConsular,
            base_level: 15,
            prestige_class: Some(KotorClass::SithMarauder),
            prestige_level: 15,
            alignment: 5,
            masters_completed: 3,
            masters_before_prestige: 1, // Master 1 as DS Consular -> Potency; Masters 2-3 as Marauder -> Ataru & Juyo!
            base_abilities: AbilityScores {
                str_score: 36,
                dex_score: 24,
                con_score: 28,
                int_score: 18,
                wis_score: 38,
                cha_score: 26,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: true,
            default_style: ActiveStyle::Lightsaber(LightsaberForm::Juyo),
            feats: vec![
                FLURRY,
                IMPROVED_FLURRY,
                MASTER_FLURRY,
                CRITICAL_STRIKE,
                IMPROVED_CRITICAL_STRIKE,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::WatchmanAssassinCrit => ClassBuildProfile {
            id,
            display_name: "WATCHMAN / ASSASSIN CRIT",
            subtitle: "Lv28 Sentinel 15 / Sith Assassin 13 - Camouflage III / Sneak Attack VII / Ataru Crit",
            base_class: KotorClass::JediSentinel,
            base_level: 15,
            prestige_class: Some(KotorClass::SithAssassin),
            prestige_level: 13,
            alignment: 5,
            masters_completed: 3,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 20,
                dex_score: 40, // +6 DEX from stacked DS Mind mastery -> 46 DEX!
                con_score: 24,
                int_score: 24,
                wis_score: 28,
                cha_score: 22,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: true,
            default_style: ActiveStyle::Lightsaber(LightsaberForm::Ataru),
            feats: vec![
                WEAPON_FINESSE_LIGHTSABER,
                WEAPON_FINESSE_MELEE,
                CRITICAL_STRIKE,
                IMPROVED_CRITICAL_STRIKE,
                MASTER_CRITICAL_STRIKE,
                FLURRY,
                IMPROVED_FLURRY,
                TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::JediMasterSithLord => ClassBuildProfile {
            id,
            display_name: "JEDI MASTER / SITH LORD",
            subtitle: "Lv28 Consular 15 / Sith Lord 13 - Force Storm / Crush Opposition / Potency & Mastery",
            base_class: KotorClass::JediConsular,
            base_level: 15,
            prestige_class: Some(KotorClass::SithLord),
            prestige_level: 13,
            alignment: 5,
            masters_completed: 3,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 16,
                dex_score: 22,
                con_score: 24,
                int_score: 22,
                wis_score: 46,
                cha_score: 36,
            },
            weapon_kind: WeaponKind::LightsaberSingle,
            weapon_is_keen: false,
            default_style: ActiveStyle::Force(ForceFormKind::Mastery),
            feats: vec![
                WEAPON_FINESSE_LIGHTSABER,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
                REGENERATE_FORCE_POINTS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::UnarmedTerasKasi => ClassBuildProfile {
            id,
            display_name: "UNARMED TERAS KASI MASTER",
            subtitle: "Lv24 Guardian 15 / Weapon Master 9 - Unarmed Specialist VII / Force Deflection",
            base_class: KotorClass::JediGuardian,
            base_level: 15,
            prestige_class: Some(KotorClass::JediWeaponMaster),
            prestige_level: 9,
            alignment: 95,
            masters_completed: 3,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 38, // +6 STR from stacked LS Body mastery -> 44 STR!
                dex_score: 30,
                con_score: 32,
                int_score: 18,
                wis_score: 24,
                cha_score: 16,
            },
            weapon_kind: WeaponKind::Unarmed,
            weapon_is_keen: false,
            default_style: ActiveStyle::Unarmed(UnarmedDiscipline::TerasKasiEightLimbs),
            feats: vec![
                UNARMED_SPECIALIST_7,
                ECHANI_STRIKE_3,
                FORCE_DEFLECTION,
                FORCE_REDIRECTION,
                POWER_ATTACK,
                IMPROVED_POWER_ATTACK,
                MASTER_POWER_ATTACK,
                FLURRY,
                IMPROVED_FLURRY,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
                MASTER_TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
        BuildPresetId::BlastersOnlyGunFu => ClassBuildProfile {
            id,
            display_name: "BLASTERS-ONLY GUN-FU",
            subtitle: "Lv26 Scout 13 / Marauder 13 - Dual Blasters / Precise Shot V / Sniper III / +6 Combat Dmg",
            base_class: KotorClass::Scout,
            base_level: 13,
            prestige_class: Some(KotorClass::SithMarauder),
            prestige_level: 13,
            alignment: 5,
            masters_completed: 0,
            masters_before_prestige: 0,
            base_abilities: AbilityScores {
                str_score: 18,
                dex_score: 44,
                con_score: 28,
                int_score: 22,
                wis_score: 20,
                cha_score: 18,
            },
            weapon_kind: WeaponKind::BlasterDualPistols,
            weapon_is_keen: true,
            default_style: ActiveStyle::Blaster(BlasterDiscipline::GunslingerFan),
            feats: vec![
                PRECISE_SHOT_5,
                SNIPER_SHOT,
                IMPROVED_SNIPER_SHOT,
                MASTER_SNIPER_SHOT,
                RAPID_SHOT,
                IMPROVED_RAPID_SHOT,
                MASTER_RAPID_SHOT,
                EVASION,
                CLOSE_COMBAT,
                TOUGHNESS,
                IMPROVED_TOUGHNESS,
            ],
            known_form_spells: vec![],
            undivided: UndividedProfileState::default(),
        },
    }
}

// ============================================================================
// 8. Comprehensive Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_12_classes_have_exact_vanilla_ids_and_flags() {
        struct ClassSpec {
            cls: KotorClass,
            id: u8,
            jedi: bool,
            prestige: bool,
            base_jedi: bool,
            non_jedi: bool,
            hd: i32,
            fd: i32,
            mg: Option<MasteryGroup>,
        }
        let expected = [
            ClassSpec { cls: KotorClass::Soldier, id: 0, jedi: false, prestige: false, base_jedi: false, non_jedi: true, hd: 10, fd: 0, mg: None },
            ClassSpec { cls: KotorClass::Scout, id: 1, jedi: false, prestige: false, base_jedi: false, non_jedi: true, hd: 8, fd: 0, mg: None },
            ClassSpec { cls: KotorClass::Scoundrel, id: 2, jedi: false, prestige: false, base_jedi: false, non_jedi: true, hd: 6, fd: 0, mg: None },
            ClassSpec { cls: KotorClass::JediGuardian, id: 3, jedi: true, prestige: false, base_jedi: true, non_jedi: false, hd: 10, fd: 4, mg: Some(MasteryGroup::Body) },
            ClassSpec { cls: KotorClass::JediConsular, id: 4, jedi: true, prestige: false, base_jedi: true, non_jedi: false, hd: 6, fd: 8, mg: Some(MasteryGroup::Force) },
            ClassSpec { cls: KotorClass::JediSentinel, id: 5, jedi: true, prestige: false, base_jedi: true, non_jedi: false, hd: 8, fd: 6, mg: Some(MasteryGroup::Mind) },
            ClassSpec { cls: KotorClass::JediWeaponMaster, id: 11, jedi: true, prestige: true, base_jedi: false, non_jedi: false, hd: 10, fd: 6, mg: Some(MasteryGroup::Body) },
            ClassSpec { cls: KotorClass::JediMaster, id: 12, jedi: true, prestige: true, base_jedi: false, non_jedi: false, hd: 6, fd: 10, mg: Some(MasteryGroup::Force) },
            ClassSpec { cls: KotorClass::JediWatchman, id: 13, jedi: true, prestige: true, base_jedi: false, non_jedi: false, hd: 8, fd: 6, mg: Some(MasteryGroup::Mind) },
            ClassSpec { cls: KotorClass::SithMarauder, id: 14, jedi: true, prestige: true, base_jedi: false, non_jedi: false, hd: 10, fd: 6, mg: Some(MasteryGroup::Body) },
            ClassSpec { cls: KotorClass::SithLord, id: 15, jedi: true, prestige: true, base_jedi: false, non_jedi: false, hd: 6, fd: 10, mg: Some(MasteryGroup::Force) },
            ClassSpec { cls: KotorClass::SithAssassin, id: 16, jedi: true, prestige: true, base_jedi: false, non_jedi: false, hd: 8, fd: 6, mg: Some(MasteryGroup::Mind) },
        ];

        assert_eq!(KotorClass::ALL.len(), 12);
        for spec in expected {
            assert_eq!(spec.cls.id(), spec.id);
            assert_eq!(KotorClass::from_id(spec.id), Some(spec.cls));
            assert_eq!(spec.cls.is_jedi(), spec.jedi);
            assert_eq!(spec.cls.is_prestige(), spec.prestige);
            assert_eq!(spec.cls.is_base_jedi(), spec.base_jedi);
            assert_eq!(spec.cls.is_non_jedi(), spec.non_jedi);
            assert_eq!(spec.cls.hit_die(), spec.hd);
            assert_eq!(spec.cls.force_die(), spec.fd);
            assert_eq!(spec.cls.alignment_mastery_group(), spec.mg);
            assert!(!spec.cls.name().is_empty());
            assert!(!spec.cls.short_name().is_empty());
        }
        // Gaps in classes.2da (6..=10, 17+) decode to None.
        for bad in [6u8, 7, 8, 9, 10, 17, 255] {
            assert_eq!(KotorClass::from_id(bad), None);
        }
    }

    #[test]
    fn tier1_form_unlocks_match_exact_levelup_order_for_all_base_jedi() {
        // Guardian: 11:ShiiCho, 12:Makashi, 13:Soresu, 14:ForceChannel
        let g11 = FormEligibility::new(KotorClass::JediGuardian, None, 11, 0, 0, 50, &[]);
        assert!(g11.has_lightsaber_form(LightsaberForm::ShiiCho));
        assert!(!g11.has_lightsaber_form(LightsaberForm::Makashi));
        assert!(!g11.has_force_form(ForceFormKind::Channel));

        let g12 = FormEligibility::new(KotorClass::JediGuardian, None, 12, 0, 0, 50, &[]);
        assert!(g12.has_lightsaber_form(LightsaberForm::Makashi));
        assert!(!g12.has_lightsaber_form(LightsaberForm::Soresu));

        let g13 = FormEligibility::new(KotorClass::JediGuardian, None, 13, 0, 0, 50, &[]);
        assert!(g13.has_lightsaber_form(LightsaberForm::Soresu));
        assert!(!g13.has_force_form(ForceFormKind::Channel));

        let g14 = FormEligibility::new(KotorClass::JediGuardian, None, 14, 0, 0, 50, &[]);
        assert!(g14.has_force_form(ForceFormKind::Channel));

        // Consular: 11:ShiiCho, 12:ForceChannel, 13:Makashi, 14:Soresu
        let c12 = FormEligibility::new(KotorClass::JediConsular, None, 12, 0, 0, 50, &[]);
        assert!(c12.has_lightsaber_form(LightsaberForm::ShiiCho));
        assert!(c12.has_force_form(ForceFormKind::Channel));
        assert!(!c12.has_lightsaber_form(LightsaberForm::Makashi));
        assert!(!c12.has_lightsaber_form(LightsaberForm::Soresu));

        let c13 = FormEligibility::new(KotorClass::JediConsular, None, 13, 0, 0, 50, &[]);
        assert!(c13.has_lightsaber_form(LightsaberForm::Makashi));
        assert!(!c13.has_lightsaber_form(LightsaberForm::Soresu));

        // Sentinel: 11:ShiiCho, 12:Soresu, 13:ForceChannel, 14:Makashi
        let s12 = FormEligibility::new(KotorClass::JediSentinel, None, 12, 0, 0, 50, &[]);
        assert!(s12.has_lightsaber_form(LightsaberForm::Soresu));
        assert!(!s12.has_force_form(ForceFormKind::Channel));
        assert!(!s12.has_lightsaber_form(LightsaberForm::Makashi));

        let s13 = FormEligibility::new(KotorClass::JediSentinel, None, 13, 0, 0, 50, &[]);
        assert!(s13.has_force_form(ForceFormKind::Channel));
        assert!(!s13.has_lightsaber_form(LightsaberForm::Makashi));
    }

    #[test]
    fn tier2_master_unlocks_and_consular_marauder_multiclass_hybrid() {
        // Pure Guardian -> Weapon Master (3 Masters): Ataru -> Shien -> Juyo (NO Niman, NO Potency/Affinity/Mastery)
        let wm = FormEligibility::new(
            KotorClass::JediGuardian,
            Some(KotorClass::JediWeaponMaster),
            28,
            3,
            0,
            95,
            &[],
        );
        assert!(wm.has_lightsaber_form(LightsaberForm::Ataru));
        assert!(wm.has_lightsaber_form(LightsaberForm::Shien));
        assert!(wm.has_lightsaber_form(LightsaberForm::Juyo));
        assert!(!wm.has_lightsaber_form(LightsaberForm::Niman));
        assert!(!wm.has_force_form(ForceFormKind::Potency));
        assert!(!wm.has_force_form(ForceFormKind::Affinity));
        assert!(!wm.has_force_form(ForceFormKind::Mastery));
        assert!(ActiveStyle::Lightsaber(LightsaberForm::Juyo)
            .vaapad_redirect_active(KotorClass::JediGuardian, Some(KotorClass::JediWeaponMaster)));
        assert!(!ActiveStyle::Lightsaber(LightsaberForm::Juyo)
            .vaapad_redirect_active(KotorClass::JediGuardian, None));

        // Pure Sentinel -> Assassin (3 Masters): Shien -> Ataru -> Niman (NO Juyo)
        let assn = FormEligibility::new(
            KotorClass::JediSentinel,
            Some(KotorClass::SithAssassin),
            28,
            3,
            0,
            5,
            &[],
        );
        assert!(assn.has_lightsaber_form(LightsaberForm::Shien));
        assert!(assn.has_lightsaber_form(LightsaberForm::Ataru));
        assert!(assn.has_lightsaber_form(LightsaberForm::Niman));
        assert!(!assn.has_lightsaber_form(LightsaberForm::Juyo));

        // Consular LS vs DS order for Master 1
        let cons_ds_m1 = FormEligibility::new(KotorClass::JediConsular, None, 15, 1, 1, 20, &[]);
        assert!(cons_ds_m1.has_force_form(ForceFormKind::Potency));
        assert!(!cons_ds_m1.has_force_form(ForceFormKind::Affinity));

        let cons_ls_m1 = FormEligibility::new(KotorClass::JediConsular, None, 15, 1, 1, 80, &[]);
        assert!(cons_ls_m1.has_force_form(ForceFormKind::Affinity));
        assert!(!cons_ls_m1.has_force_form(ForceFormKind::Potency));

        // Iconic Multiclass Hybrid: Consular 15 -> Sith Marauder 15 (DS, Master 1 pre-prestige, Masters 2-3 post-prestige)
        // Learns Potency (Master 1) + Ataru (Master 2) + Juyo (Master 3) - skips Shien & Mastery!
        let hybrid = FormEligibility::new(
            KotorClass::JediConsular,
            Some(KotorClass::SithMarauder),
            30,
            3,
            1,
            5,
            &[],
        );
        assert!(hybrid.has_force_form(ForceFormKind::Potency));
        assert!(hybrid.has_lightsaber_form(LightsaberForm::Ataru));
        assert!(hybrid.has_lightsaber_form(LightsaberForm::Juyo));
        assert!(!hybrid.has_lightsaber_form(LightsaberForm::Shien));
        assert!(!hybrid.has_force_form(ForceFormKind::Affinity));
        assert!(!hybrid.has_force_form(ForceFormKind::Mastery));
    }

    #[test]
    fn strict_style_gating_rejects_unarmed_saber_forms_and_non_jedi_force_forms() {
        let jedi_wm = FormEligibility::new(
            KotorClass::JediGuardian,
            Some(KotorClass::JediWeaponMaster),
            28,
            3,
            0,
            95,
            &[],
        );
        // Lightsaber form rejected when Unarmed or holding Blaster or Vibroblade!
        assert!(can_use_style(
            ActiveStyle::Lightsaber(LightsaberForm::Shien),
            WeaponKind::Unarmed,
            &jedi_wm
        )
        .is_err());
        assert!(can_use_style(
            ActiveStyle::Lightsaber(LightsaberForm::Shien),
            WeaponKind::BlasterPistol,
            &jedi_wm
        )
        .is_err());
        assert!(can_use_style(
            ActiveStyle::Lightsaber(LightsaberForm::Shien),
            WeaponKind::MeleeOneHand,
            &jedi_wm
        )
        .is_err());
        // Valid with equipped Lightsaber!
        assert!(can_use_style(
            ActiveStyle::Lightsaber(LightsaberForm::Shien),
            WeaponKind::LightsaberSingle,
            &jedi_wm
        )
        .is_ok());

        // Non-Consular Weapon Master rejected from advanced Force Forms (Potency/Affinity/Mastery)!
        assert!(can_use_style(
            ActiveStyle::Force(ForceFormKind::Channel),
            WeaponKind::LightsaberSingle,
            &jedi_wm
        )
        .is_ok());
        assert!(can_use_style(
            ActiveStyle::Force(ForceFormKind::Potency),
            WeaponKind::LightsaberSingle,
            &jedi_wm
        )
        .is_err());
        assert!(can_use_style(
            ActiveStyle::Force(ForceFormKind::Mastery),
            WeaponKind::LightsaberSingle,
            &jedi_wm
        )
        .is_err());

        // Pure Non-Jedi (Soldier, Scout, Scoundrel) rejected from ALL Lightsaber & Force Forms!
        for non_jedi in [KotorClass::Soldier, KotorClass::Scout, KotorClass::Scoundrel] {
            let elig = FormEligibility::new(non_jedi, None, 0, 3, 0, 95, &[0x102, 0x109, 0x10c]);
            for ls in LightsaberForm::ALL {
                assert!(can_use_style(ActiveStyle::Lightsaber(ls), WeaponKind::LightsaberSingle, &elig).is_err());
            }
            for ff in ForceFormKind::ALL {
                assert!(can_use_style(ActiveStyle::Force(ff), WeaponKind::Unarmed, &elig).is_err());
            }
            // Non-Jedi CAN use authentic NonJediMelee, Blaster, and Unarmed disciplines!
            assert!(can_use_style(
                ActiveStyle::NonJediMelee(NonJediDiscipline::VanguardPower),
                WeaponKind::MeleeTwoHand,
                &elig
            )
            .is_ok());
            assert!(can_use_style(
                ActiveStyle::Blaster(BlasterDiscipline::GunslingerFan),
                WeaponKind::BlasterDualPistols,
                &elig
            )
            .is_ok());
            assert!(can_use_style(
                ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing),
                WeaponKind::Unarmed,
                &elig
            )
            .is_ok());
        }
    }

    #[test]
    fn force_channel_and_force_affinity_have_zero_strict_dominance_and_niman_hidden_mechanic() {
        let ch = ActiveStyle::Force(ForceFormKind::Channel).descriptor();
        let af = ActiveStyle::Force(ForceFormKind::Affinity).descriptor();
        let pot = ActiveStyle::Force(ForceFormKind::Potency).descriptor();
        let mas = ActiveStyle::Force(ForceFormKind::Mastery).descriptor();
        let niman = ActiveStyle::Lightsaber(LightsaberForm::Niman).descriptor();

        // Channel beats Affinity on Force Save, Flat Force Damage, and Melee Defense!
        assert!(ch.force_save_bonus > af.force_save_bonus);
        assert!(ch.force_dmg_flat > af.force_dmg_flat);
        assert!(ch.def_1v1 > af.def_1v1);
        assert!((ch.combat_fp_regen_per_s() - 8.75).abs() < 1e-4);

        // Affinity beats Channel on FP Regen (6.0x = 15/s) AND On-Hit/Kill FP Siphon (+6 FP)!
        assert!(af.fp_regen_mult > ch.fp_regen_mult);
        assert!((af.combat_fp_regen_per_s() - 15.0).abs() < 1e-4);
        assert!((af.fp_siphon_on_hit - 6.0).abs() < 1e-4);
        assert_eq!(af.def_1v1, -2);

        // Potency & Mastery exact trade-offs
        assert!((pot.force_dmg_mult - 1.30).abs() < 1e-4);
        assert!((pot.force_cost_mult - 1.20).abs() < 1e-4);
        assert_eq!(pot.atk_bonus, -2);
        assert!((mas.force_dur_mult - 1.50).abs() < 1e-4);
        assert_eq!(mas.opp_force_save_delta, -2);
        assert_eq!(mas.force_save_bonus, -4);
        assert!((mas.force_cost_mult - 1.20).abs() < 1e-4);

        // Authentic Hidden Niman Mechanic: 3.0x FP regen (7.5/s) + 15% Saber-to-Force weave discount!
        assert!((niman.fp_regen_mult - 3.0).abs() < 1e-4);
        assert!((niman.combat_fp_regen_per_s() - 7.5).abs() < 1e-4);
        assert!((niman.saber_to_force_cost_mult - 0.85).abs() < 1e-4);
    }

    #[test]
    fn weapon_finesse_gating_smooth_dex_curves_and_int_tactical_scaling() {
        // Without Finesse feat: high DEX (40 -> +15) does NOT override STR (14 -> +2) on melee/lightsaber!
        assert_eq!(melee_attack_mod(14, 40, false, true), 2);
        // With Finesse feat: max(STR, DEX) -> +15!
        assert_eq!(melee_attack_mod(14, 40, true, true), 15);
        // With Finesse feat when STR > DEX: STR still wins!
        assert_eq!(melee_attack_mod(44, 24, true, true), 17);

        // ClassPassives strictly gates Finesse on feats 0xc1 / 0xc2
        let no_finesse = ClassPassives::compute(KotorClass::JediSentinel, 15, None, 0, 50, &[]);
        assert!(!no_finesse.has_weapon_finesse);
        assert!(!no_finesse.finesse_applies_to(WeaponKind::LightsaberSingle));

        let with_ls_finesse = ClassPassives::compute(
            KotorClass::JediSentinel,
            15,
            None,
            0,
            50,
            &[feat_id::WEAPON_FINESSE_LIGHTSABER],
        );
        assert!(with_ls_finesse.has_weapon_finesse);
        assert!(with_ls_finesse.finesse_applies_to(WeaponKind::LightsaberSingle));
        assert!(!with_ls_finesse.finesse_applies_to(WeaponKind::MeleeOneHand));

        // Smooth DEX dodge curve past DEX 30 AND Force Speed ALWAYS stacks on top!
        let d30 = smooth_dex_dodge_m(30, 0);
        let d36 = smooth_dex_dodge_m(36, 0);
        let d44 = smooth_dex_dodge_m(44, 0);
        assert!((d30 - 3.80).abs() < 1e-4);
        assert!(d36 > d30);
        assert!(d44 > d36);
        assert!((smooth_dex_dodge_m(44, 3) - (d44 + 0.75)).abs() < 1e-4);

        // Smooth DEX crit curve keeps scaling past DEX 34 (no dead cap!)
        let c30 = smooth_crit_chance(30, 0.10, false, 0.0, HitZone::Torso, false, false, 0, 0);
        let c34 = smooth_crit_chance(34, 0.10, false, 0.0, HitZone::Torso, false, false, 0, 0);
        let c44 = smooth_crit_chance(44, 0.10, false, 0.0, HitZone::Torso, false, false, 0, 0);
        assert!(c34 > c30);
        assert!(c44 > c34);

        // INT tactical parry (+2.5 ms/mod capped +30 ms), weakpoint crit bonus & tech damage
        assert!((int_tactical_parry_bonus_ms(18) - 10.0).abs() < 1e-4);
        assert!((int_tactical_parry_bonus_ms(40) - 30.0).abs() < 1e-4); // capped at +30 ms
        assert!((int_weakpoint_crit_mult_bonus(22, HitZone::Head, false) - 0.15).abs() < 1e-4);
        assert!((int_weakpoint_crit_mult_bonus(22, HitZone::Torso, true) - 0.15).abs() < 1e-4);
        assert!((int_weakpoint_crit_mult_bonus(22, HitZone::Torso, false) - 0.0).abs() < 1e-4);
        assert!((int_tech_damage_mult(22) - 1.30).abs() < 1e-4);
        assert!((str_poise_break_mult(30) - 1.40).abs() < 1e-4);
    }

    #[test]
    fn crit_euphoria_shien_power_attack_is_massive_yet_bounded_no_boss_oneshot() {
        // Keen Shien Lightsaber + Headshot + Flank + Critical Strike III + Combo Depth 3
        let crit_p = smooth_crit_chance(26, 0.10, true, 0.0, HitZone::Head, false, true, 3, 3);
        let non_keen_torso = smooth_crit_chance(26, 0.10, false, 0.0, HitZone::Torso, false, false, 0, 0);
        assert!(crit_p > non_keen_torso + 0.45);
        assert!(crit_p <= 0.95);

        // Sniper headshot beats melee headshot bonus (+20% vs +12%)
        let head_melee = smooth_crit_chance(20, 0.05, false, 0.0, HitZone::Head, false, false, 0, 0);
        let head_sniper = smooth_crit_chance(20, 0.05, false, 0.0, HitZone::Head, true, false, 0, 0);
        assert!((head_sniper - head_melee - 0.08).abs() < 1e-4);

        // Shien 3.0x -> 4.0x with Power Attack + INT 18 (+0.10 on Head) = 4.10x crit multiplier!
        let shien_exec = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 38.0,
            flat_bonuses: 18.0,
            combo_delta: 0.35,
            guard_break_bonus: 0.25,
            flank_bonus: 0.20,
            hit_zone: HitZone::Head,
            style: ActiveStyle::Lightsaber(LightsaberForm::Shien),
            damage_kind: DamageKind::EnergyLightsaber,
            str_score: 44,
            int_score: 18,
            is_crit: true,
            is_heavy_or_power_attack: true,
            is_flank: true,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 3,
            attacker_level: 28,
            base_posture_damage: 22.0,
            is_blocked_by_target: false,
            target_dr_pct: 0.15,
            target_energy_res_tier: 0,
        });
        assert!((shien_exec.effective_crit_mult - 4.10).abs() < 1e-4);
        assert!((shien_exec.fp_refund - 6.0).abs() < 1e-4);
        assert!(shien_exec.triggers_crit_stun_save);
        assert!(shien_exec.crit_stun_dc >= 35);
        // Feels euphoric (~280-350 dmg), NEVER 1-shots a 2200 HP endgame boss!
        assert!(shien_exec.final_damage > 220.0 && shien_exec.final_damage < 450.0);

        // Blocked Heavy strike deals 1.65x posture damage (NOT instant boss guard zeroing!)
        let blocked_heavy = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 38.0,
            flat_bonuses: 10.0,
            combo_delta: 0.0,
            guard_break_bonus: 0.0,
            flank_bonus: 0.0,
            hit_zone: HitZone::Torso,
            style: ActiveStyle::Lightsaber(LightsaberForm::Shien),
            damage_kind: DamageKind::EnergyLightsaber,
            str_score: 30,
            int_score: 14,
            is_crit: false,
            is_heavy_or_power_attack: true,
            is_flank: false,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 0,
            attacker_level: 20,
            base_posture_damage: 20.0,
            is_blocked_by_target: true,
            target_dr_pct: 0.0,
            target_energy_res_tier: 0,
        });
        assert!(blocked_heavy.posture_damage > 50.0 && blocked_heavy.posture_damage < 100.0);
    }

    #[test]
    fn enemy_saving_throws_and_boss_cc_diminishing_returns_prevent_permastun() {
        let boss_saves = EnemySaves { fortitude: 22, reflex: 18, will: 20 };
        let dc = force_power_dc(28, 46, 34, 4); // 5 + 28 + 18 + 4 = 55

        // Natural 20 ALWAYS saves (halves damage, negates CC when cc_negated_on_save=true)
        let nat20 = resolve_saving_throw_with_roll(boss_saves, SaveKind::Will, dc, -2, false, true, 20);
        assert!(nat20.saved);
        assert!((nat20.damage_mult - 0.5).abs() < 1e-4);
        assert!((nat20.cc_duration_mult - 0.0).abs() < 1e-4);

        // Natural 1 ALWAYS fails even against low DC
        let nat1 = resolve_saving_throw_with_roll(boss_saves, SaveKind::Fortitude, 10, 0, false, true, 1);
        assert!(!nat1.saved);
        assert!((nat1.damage_mult - 1.0).abs() < 1e-4);
        assert!((nat1.cc_duration_mult - 1.0).abs() < 1e-4);

        // Reflex save with Evasion reduces Force damage to 0.0!
        let evade = resolve_saving_throw_with_roll(boss_saves, SaveKind::Reflex, 25, 0, true, false, 15);
        assert!(evade.saved);
        assert!((evade.damage_mult - 0.0).abs() < 1e-4);

        // Force Mastery (-2 Opp Force Save) flips a borderline roll from Save to Fail!
        let no_mastery = resolve_saving_throw_with_roll(boss_saves, SaveKind::Will, 30, 0, false, true, 10);
        let with_mastery = resolve_saving_throw_with_roll(boss_saves, SaveKind::Will, 30, -2, false, true, 10);
        assert!(no_mastery.saved);
        assert!(!with_mastery.saved);

        // Boss CC Diminishing Returns: 1.0 -> 0.50 -> 0.25 -> 0.0 (4.5 s Unstoppable!)
        let mut dr = BossCcDiminishingReturns::new();
        let c1 = dr.apply_cc(4.0);
        assert!((c1.applied_duration_s - 4.0).abs() < 1e-4);
        let c2 = dr.apply_cc(4.0);
        assert!((c2.applied_duration_s - 2.0).abs() < 1e-4);
        let c3 = dr.apply_cc(4.0);
        assert!((c3.applied_duration_s - 1.0).abs() < 1e-4);
        let c4 = dr.apply_cc(4.0);
        assert!((c4.applied_duration_s - 0.0).abs() < 1e-4);
        assert!(c4.triggered_unstoppable);
        assert!(dr.is_unstoppable());

        // Further Stasis/Insanity spam during 4.5s Unstoppable is 100% immune!
        let c5 = dr.apply_cc(6.0);
        assert!(c5.immune_unstoppable);
        assert!((c5.applied_duration_s - 0.0).abs() < 1e-4);

        // After 4.5s Unstoppable expires, boss becomes CC-able again cleanly
        dr.tick(4.5);
        assert!(!dr.is_unstoppable());
        let c6 = dr.apply_cc(4.0);
        assert!((c6.applied_duration_s - 4.0).abs() < 1e-4);
    }

    #[test]
    fn reworked_energy_resistance_and_force_combos() {
        // Reworked Energy Resistance: 15% T1 / 25% T2 on Energy/Blaster ONLY; Physical Melee untouched!
        assert!((energy_resistance_mult(1, DamageKind::EnergyBlaster) - 0.85).abs() < 1e-4);
        assert!((energy_resistance_mult(2, DamageKind::EnergyLightsaber) - 0.75).abs() < 1e-4);
        assert!((energy_resistance_mult(2, DamageKind::PhysicalMelee) - 1.0).abs() < 1e-4);
        assert!((energy_resistance_mult(2, DamageKind::ForceUniversal) - 1.0).abs() < 1e-4);

        // Normal 40-dmg lightsaber strike vs Improved Energy Resistance (T2) still deals 30 HP (NEVER 1 HP!)
        let saber_hit = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 40.0,
            flat_bonuses: 0.0,
            combo_delta: 0.0,
            guard_break_bonus: 0.0,
            flank_bonus: 0.0,
            hit_zone: HitZone::Torso,
            style: ActiveStyle::Lightsaber(LightsaberForm::ShiiCho),
            damage_kind: DamageKind::EnergyLightsaber,
            str_score: 20,
            int_score: 12,
            is_crit: false,
            is_heavy_or_power_attack: false,
            is_flank: false,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 0,
            attacker_level: 15,
            base_posture_damage: 15.0,
            is_blocked_by_target: false,
            target_dr_pct: 0.0,
            target_energy_res_tier: 2,
        });
        assert!((saber_hit.final_damage - 30.0).abs() < 1e-4);

        // All 4 State-Driven Force Combos trigger with exact bonuses
        let ek = detect_force_combo(
            TargetStatusFlags { shocked: true, ..Default::default() },
            ForceActionKind::WaveOrPush,
        )
        .unwrap();
        assert_eq!(ek.kind, ForceComboKind::ElectroKineticDetonation);
        assert!((ek.damage_mult - 1.35).abs() < 1e-4);
        assert!((ek.bonus_poise_damage - 60.0).abs() < 1e-4);

        let sf = detect_force_combo(
            TargetStatusFlags { stasis_or_insanity: true, ..Default::default() },
            ForceActionKind::MeleeOrBlasterStrike,
        )
        .unwrap();
        assert_eq!(sf.kind, ForceComboKind::ShatterFlank);
        assert!((sf.damage_mult - 1.25).abs() < 1e-4);
        assert!(sf.enables_sneak_attack);

        let ps = detect_force_combo(
            TargetStatusFlags { plagued: true, ..Default::default() },
            ForceActionKind::DeathField,
        )
        .unwrap();
        assert_eq!(ps.kind, ForceComboKind::PlagueSiphon);
        assert!((ps.drain_mult - 1.25).abs() < 1e-4);

        let rb = detect_force_combo(
            TargetStatusFlags { has_active_buffs: true, ..Default::default() },
            ForceActionKind::ForceBreach,
        )
        .unwrap();
        assert_eq!(rb.kind, ForceComboKind::ResonanceBacklash);
        assert!((rb.bonus_poise_damage - 50.0).abs() < 1e-4);
    }

    #[test]
    fn player_posture_depletion_regen_and_perfect_parry_refund() {
        let mut p = PlayerPostureState::new(18, 0.0); // 100 + 4*8 = 132
        assert!((p.max - 132.0).abs() < 1e-4);

        // Blocking drains posture and starts 1.4s regen delay
        let b1 = p.on_block_hit(50.0, 1.0);
        assert!(matches!(b1, BlockOutcome::Blocked { .. }));
        assert!((p.current - 82.0).abs() < 1e-4);
        assert!((p.regen_delay_s - 1.4).abs() < 1e-4);

        // Perfect Parry costs 0 posture, restores +18 posture & refunds +15 FP!
        let parry = p.on_perfect_parry();
        assert!((parry.posture_restored - 18.0).abs() < 1e-4);
        assert!((parry.fp_refund - 15.0).abs() < 1e-4);
        assert!((p.current - 100.0).abs() < 1e-4);

        // Depleting posture triggers 1.1s guard-break stagger!
        let b2 = p.on_block_hit(110.0, 1.0);
        assert!(matches!(b2, BlockOutcome::GuardBroken { stagger_s } if (stagger_s - 1.1).abs() < 1e-4));
        assert!(p.is_guard_broken());
        p.tick(1.1);
        assert!(!p.is_guard_broken());
        assert!((p.current - p.max * 0.5).abs() < 1e-4);
    }

    #[test]
    fn all_13_build_presets_are_valid_and_pass_class_passives_checks() {
        assert_eq!(BuildPresetId::ALL.len(), 13);

        for id in BuildPresetId::ALL {
            let profile = build_preset(id);
            assert!(
                profile.can_use_active_style(profile.default_style).is_ok(),
                "Preset {:?} default style {:?} must be legal for weapon {:?}",
                id,
                profile.default_style,
                profile.weapon_kind
            );
            assert!(profile.max_hp() > 100, "Preset {:?} must have realistic HP", id);
            assert!(profile.base_attack_bonus() >= 15, "Preset {:?} BAB too low", id);
            assert!(profile.total_level() >= 20, "Preset {:?} level too low", id);
        }

        // Spot-check signature presets & stacked passives / alignment mastery
        let wm = build_preset(BuildPresetId::WeaponMasterShienCrit);
        let wm_p = wm.passives();
        assert_eq!(wm_p.alignment_mastery_bonus.str_bonus, 6); // Guardian + JWM LS Body stacks +3 + +3!
        assert_eq!(wm_p.alignment_mastery_bonus.int_bonus, 0);
        assert_eq!(wm_p.alignment_mastery_bonus.cha_bonus, 0);
        assert_eq!(wm_p.increase_melee_dmg, 6);
        assert!((wm_p.inner_strength_or_ignore_pain_dr_pct - 0.15).abs() < 1e-4);
        assert_eq!(wm_p.jwm_deflect_bonus, 7); // (13 + 1) / 2

        let hybrid = build_preset(BuildPresetId::ConsularMarauderHybrid);
        let hybrid_e = hybrid.eligibility();
        let hybrid_p = hybrid.passives();
        assert_eq!(hybrid_p.force_focus_dc, 4);
        assert_eq!(hybrid_p.has_fury, 3);
        assert_eq!(hybrid_p.increase_combat_dmg, 6);
        assert_eq!(hybrid_p.alignment_mastery_bonus.max_fp_bonus, 50); // Consular DS Force
        assert_eq!(hybrid_p.alignment_mastery_bonus.damage_bonus_d8, 1); // Marauder DS Body
        assert!(hybrid_e.has_force_form(ForceFormKind::Potency));
        assert!(hybrid_e.has_lightsaber_form(LightsaberForm::Ataru));
        assert!(hybrid_e.has_lightsaber_form(LightsaberForm::Juyo));

        let unarmed = build_preset(BuildPresetId::UnarmedTerasKasi);
        let unarmed_p = unarmed.passives();
        assert_eq!(unarmed_p.unarmed_specialist_dice, 7);
        assert_eq!(unarmed_p.echani_strike_tier, 3);
        assert!(unarmed_p.has_force_deflection);
        assert!(unarmed_p.can_deflect_blasters_unarmed());

        let gunfu = build_preset(BuildPresetId::BlastersOnlyGunFu);
        let gunfu_p = gunfu.passives();
        assert_eq!(gunfu_p.precise_shot_tier, 5);
        assert_eq!(gunfu_p.precise_shot_ranged_dmg(), 8);
        assert_eq!(gunfu_p.precise_shot_deflect_penalty(), -10);
        assert_eq!(gunfu_p.increase_combat_dmg, 6); // Marauder combat dmg boosts blasters!

        // Multiclass Sneak Attack stacking check: Scoundrel 10 (5d6) + Sith Assassin 10 (5d6) = 10d6!
        let sa_stack = ClassPassives::compute(
            KotorClass::Scoundrel,
            10,
            Some(KotorClass::SithAssassin),
            10,
            5,
            &[],
        );
        assert_eq!(sa_stack.sneak_attack_dice, 10);
    }

    #[test]
    fn sim_known_form_spells_unlock_early_for_jedi_only() {
        // Early Lv 3 Jedi taught Shii-Cho (0x102) by Kreia unlocks it cleanly via known_form_spells!
        let early_jedi = FormEligibility::new(
            KotorClass::JediGuardian,
            None,
            3,
            0,
            0,
            50,
            &[form_spell_id::SHII_CHO],
        );
        assert!(early_jedi.has_lightsaber_form(LightsaberForm::ShiiCho));
        assert!(!early_jedi.has_lightsaber_form(LightsaberForm::Makashi));
        assert!(can_use_style(
            ActiveStyle::Lightsaber(LightsaberForm::ShiiCho),
            WeaponKind::LightsaberSingle,
            &early_jedi
        )
        .is_ok());

        // Non-Jedi cannot bypass gating even if form spell IDs appear in known_form_spells!
        let soldier_injected = FormEligibility::new(
            KotorClass::Soldier,
            None,
            0,
            0,
            0,
            50,
            &[form_spell_id::SHII_CHO, form_spell_id::FORCE_MASTERY],
        );
        assert!(!soldier_injected.has_lightsaber_form(LightsaberForm::ShiiCho));
        assert!(!soldier_injected.has_force_form(ForceFormKind::Mastery));
    }

    #[test]
    fn all_21_styles_have_complete_descriptors_and_legal_available_lists() {
        let mut all_styles = Vec::new();
        for ls in LightsaberForm::ALL {
            all_styles.push(ActiveStyle::Lightsaber(ls));
        }
        for ff in ForceFormKind::ALL {
            all_styles.push(ActiveStyle::Force(ff));
        }
        for ua in UnarmedDiscipline::ALL {
            all_styles.push(ActiveStyle::Unarmed(ua));
        }
        for bl in BlasterDiscipline::ALL {
            all_styles.push(ActiveStyle::Blaster(bl));
        }
        for nj in NonJediDiscipline::ALL {
            all_styles.push(ActiveStyle::NonJediMelee(nj));
        }
        assert_eq!(all_styles.len(), 21);

        for style in all_styles {
            let d = style.descriptor();
            assert!(!d.name.is_empty());
            assert!(!d.art_subtitle.is_empty());
            assert!(!d.superpower.is_empty());
            assert!(!d.restriction.is_empty());
            assert!(!d.single_style_tip.is_empty());
            assert!(!style.slug().is_empty());
            assert!(d.tempo > 0.5 && d.tempo <= 1.30);
            assert!(d.crit_mult >= 2.0);
        }

        // Verify available_styles() and default_style_for() always return 100% legal styles!
        let weapons = [
            WeaponKind::Unarmed,
            WeaponKind::MeleeOneHand,
            WeaponKind::LightsaberSingle,
            WeaponKind::BlasterDualPistols,
        ];
        for id in BuildPresetId::ALL {
            let profile = build_preset(id);
            let elig = profile.eligibility();
            for w in weapons {
                let avail = elig.available_styles(w);
                assert!(!avail.is_empty());
                for s in avail {
                    assert!(can_use_style(s, w, &elig).is_ok());
                }
                let def = elig.default_style_for(w);
                assert!(can_use_style(def, w, &elig).is_ok());
            }
        }
    }

    #[test]
    fn redeemed_d20_to_hit_and_tactical_savant_int_scaling() {
        // Natural 1 always misses, even with huge Attack Bonus!
        let nat1 = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 1,
            attack_bonus: 30,
            target_ac: 10,
            threat_min_d20: 19,
        });
        assert!(!nat1.is_hit());
        assert!(matches!(nat1, RedeemedD20Outcome::Miss { natural_one: true, .. }));

        // Natural 20 always hits & threatens crit, even against huge AC!
        let nat20 = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 20,
            attack_bonus: 2,
            target_ac: 35,
            threat_min_d20: 20,
        });
        assert!(nat20.is_hit() && nat20.is_crit());
        assert_eq!(nat20.roll_summary(), "20+2 vs 35");

        // Exact KOTOR II d20 threshold (`d20 + AB >= AC`):
        let miss = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 7,
            attack_bonus: 10,
            target_ac: 18,
            threat_min_d20: 19,
        });
        assert!(!miss.is_hit());
        let hit = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 8,
            attack_bonus: 10,
            target_ac: 18,
            threat_min_d20: 19,
        });
        assert!(hit.is_hit() && !hit.is_crit());
        let crit = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 19,
            attack_bonus: 10,
            target_ac: 18,
            threat_min_d20: 19,
        });
        assert!(crit.is_hit() && crit.is_crit());

        // Tactical Savant (INT-to-Combat) scaling for 18 INT Sentinel (+4 AB/Dmg, +2 AC when unlocked; 0 locked)
        assert_eq!(tactical_savant_int_attack_bonus(18, false), 0);
        assert_eq!(tactical_savant_int_ac_bonus(18, false), 0);
        assert_eq!(tactical_savant_int_attack_bonus(18, true), 4);
        assert_eq!(tactical_savant_int_ac_bonus(18, true), 2);
        assert_eq!(tactical_savant_int_ac_bonus(16, true), 2); // ceil(3 / 2) = 2
        assert_eq!(tactical_savant_int_attack_bonus(8, true), 0); // never penalizes low INT!

        // BAB progression: Lv12 Guardian (12) vs Lv12 Sentinel (9)
        assert_eq!(class_bab_total(KotorClass::JediGuardian, 12, None, 0), 12);
        assert_eq!(class_bab_total(KotorClass::JediSentinel, 12, None, 0), 9);
    }

    #[test]
    fn cantina_brawler_passives_apply_only_to_unarmed_positive_str() {
        let base = ClassPassives::compute(KotorClass::JediGuardian, 8, None, 0, 50, &[]);
        let with = ClassPassives::compute(KotorClass::JediGuardian, 8, None, 0, 50, &[feat_id::CANTINA_BRAWLER]);
        assert!(!base.has_cantina_brawler);
        assert!(with.has_cantina_brawler);
        // Zero side effects on every other passive field or flat passive damage!
        let mut normalized = with;
        normalized.has_cantina_brawler = false;
        assert_eq!(normalized, base, "Cantina Brawler must have ZERO other passive effects");

        // Positive STR on Unarmed adds +STR_mod a second time; zero/negative STR adds 0.
        assert_eq!(with.cantina_brawler_bonus(WeaponKind::Unarmed, 18), 4);
        assert_eq!(with.cantina_brawler_bonus(WeaponKind::Unarmed, 16), 3);
        assert_eq!(with.cantina_brawler_bonus(WeaponKind::Unarmed, 10), 0);
        assert_eq!(with.cantina_brawler_bonus(WeaponKind::Unarmed, 6), 0);
        assert_eq!(base.cantina_brawler_bonus(WeaponKind::Unarmed, 18), 0);

        // Armed melee, lightsabers, and blasters receive ZERO bonus!
        for w in [
            WeaponKind::LightsaberSingle,
            WeaponKind::LightsaberDual,
            WeaponKind::LightsaberDouble,
            WeaponKind::MeleeOneHand,
            WeaponKind::MeleeTwoHand,
            WeaponKind::MeleeDualWield,
            WeaponKind::BlasterPistol,
            WeaponKind::BlasterDualPistols,
            WeaponKind::BlasterRifle,
        ] {
            assert_eq!(with.cantina_brawler_bonus(w, 20), 0, "armed weapon {w:?} must get 0");
        }
    }

    #[test]
    fn int_crit_chance_and_tactical_precognition_passives_match_d20_rules() {
        // Exact INT -> Crit probability curve (+5% per d20 threat step, capped at +20%).
        assert!((int_crit_chance_bonus(8) - 0.0).abs() < 1e-6);
        assert!((int_crit_chance_bonus(10) - 0.0).abs() < 1e-6);
        assert!((int_crit_chance_bonus(12) - 0.05).abs() < 1e-6);
        assert!((int_crit_chance_bonus(16) - 0.10).abs() < 1e-6);
        assert!((int_crit_chance_bonus(20) - 0.15).abs() < 1e-6);
        assert!((int_crit_chance_bonus(24) - 0.20).abs() < 1e-6);
        assert!((int_crit_chance_bonus(30) - 0.20).abs() < 1e-6);

        // Additive AFTER Keen (never multiplied 2x by Keen!).
        let keen_10 = smooth_crit_chance_with_int(14, 10, 0.10, true, 0.0, HitZone::Torso, false, false, 0, 0);
        let keen_18 = smooth_crit_chance_with_int(14, 18, 0.10, true, 0.0, HitZone::Torso, false, false, 0, 0);
        assert!(((keen_18 - keen_10) - 0.10).abs() < 1e-5, "INT 18 must add +10% AFTER Keen, not +20%");

        // Expanded d20 threat down to 2 still preserves Natural 1 auto-miss!
        let low_threat_hit = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 12,
            attack_bonus: 10,
            target_ac: 18,
            threat_min_d20: 11,
        });
        assert!(low_threat_hit.is_crit());
        let nat1_extreme = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
            d20_roll: 1,
            attack_bonus: 30,
            target_ac: 10,
            threat_min_d20: 2,
        });
        assert!(!nat1_extreme.is_hit());

        // Mikal's Tactical Precognition (0x10f) passive adds +INT_mod without altering other fields.
        let base = ClassPassives::compute(KotorClass::JediSentinel, 10, None, 0, 50, &[]);
        let taught = ClassPassives::compute(KotorClass::JediSentinel, 10, None, 0, 50, &[feat_id::TACTICAL_INSIGHT]);
        assert!(!base.has_tactical_insight);
        assert!(taught.has_tactical_insight);
        assert_eq!(base.tactical_insight_attack_bonus(18), 0);
        assert_eq!(taught.tactical_insight_attack_bonus(18), 4);
        assert_eq!(taught.tactical_insight_attack_bonus(10), 0);
        assert_eq!(taught.tactical_insight_attack_bonus(8), 0);
    }

    #[test]
    fn undivided_prestige_mastery_stacks_plus_three_atop_base_plus_three_cha_for_exact_six_parity() {
        use tsl_rules::levelup::UndividedPrestigeArchetype;

        let base_ab = AbilityScores {
            str_score: 12,
            dex_score: 12,
            con_score: 12,
            int_score: 14,
            wis_score: 14,
            cha_score: 12,
        };

        // 1. Baseline Equilibrium (+1 CHA only in 30..=70 @ Tier 1).
        let state = |tier, pts, arch, preapplied| UndividedProfileState {
            undivided_tier: tier,
            total_ls_ds_points: pts,
            archetype: arch,
            alignment_override: None,
            base_cha_preapplied: preapplied,
        };
        let base_tier1 = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediConsular,
            Some(KotorClass::JediWeaponMaster),
            50,
            state(1, 0, Some(UndividedPrestigeArchetype::EchoDuelist), false),
        );
        assert_eq!(base_tier1.side, Some(AlignmentMasterySide::Undivided));
        assert_eq!((base_tier1.int_bonus, base_tier1.wis_bonus, base_tier1.cha_bonus), (0, 0, 1));
        assert_eq!((base_tier1.str_bonus, base_tier1.dex_bonus, base_tier1.con_bonus, base_tier1.max_fp_bonus, base_tier1.damage_bonus_d8), (0, 0, 0, 0, 0));

        // 2. Echo Duelist (0x0b JWM): Base +3 CHA + Prestige +3 INT = +6 total (zero Base double-count!).
        let ed = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediGuardian,
            Some(KotorClass::JediWeaponMaster),
            50,
            state(2, 0, Some(UndividedPrestigeArchetype::EchoDuelist), false),
        );
        assert_eq!(ed.side, Some(AlignmentMasterySide::Undivided));
        assert_eq!((ed.int_bonus, ed.wis_bonus, ed.cha_bonus), (3, 0, 3));
        let ed_ab = base_ab.with_mastery(ed);
        assert_eq!((ed_ab.int_score, ed_ab.wis_score, ed_ab.cha_score), (17, 14, 15));

        // With `base_cha_preapplied: true` (live SimPartySnapshot path): applies ONLY Prestige +3 INT (0 CHA double-count!).
        let ed_pre = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediGuardian,
            Some(KotorClass::JediWeaponMaster),
            50,
            state(2, 0, Some(UndividedPrestigeArchetype::EchoDuelist), true),
        );
        assert_eq!((ed_pre.int_bonus, ed_pre.wis_bonus, ed_pre.cha_bonus), (3, 0, 0));

        // 3. Echo Historian (0x0d Watchman): Base +3 CHA + Prestige +3 WIS = +6 total.
        let eh = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediSentinel,
            Some(KotorClass::JediWatchman),
            35,
            state(2, 0, Some(UndividedPrestigeArchetype::EchoHistorian), false),
        );
        assert_eq!((eh.int_bonus, eh.wis_bonus, eh.cha_bonus), (0, 3, 3));
        let eh_ab = base_ab.with_mastery(eh);
        assert_eq!((eh_ab.int_score, eh_ab.wis_score, eh_ab.cha_score), (14, 17, 15));

        // 4. Echo Manipulator (0x0c Jedi Master): Base +3 CHA + Prestige +3 CHA = +6 CHA total (and +3 CHA when base preapplied).
        let em = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediConsular,
            Some(KotorClass::JediMaster),
            65,
            state(2, 0, Some(UndividedPrestigeArchetype::EchoManipulator), false),
        );
        assert_eq!((em.int_bonus, em.wis_bonus, em.cha_bonus), (0, 0, 6));
        let em_ab = base_ab.with_mastery(em);
        assert_eq!((em_ab.int_score, em_ab.wis_score, em_ab.cha_score), (14, 14, 18));
        let em_pre = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediConsular,
            Some(KotorClass::JediMaster),
            65,
            state(2, 0, Some(UndividedPrestigeArchetype::EchoManipulator), true),
        );
        assert_eq!((em_pre.int_bonus, em_pre.wis_bonus, em_pre.cha_bonus), (0, 0, 3));

        // 5. Missing/mismatched prestige class or ClassicViaUndivided gets ONLY Base +3 CHA (never premature +3).
        let no_prestige = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediConsular,
            None,
            50,
            state(2, 0, Some(UndividedPrestigeArchetype::EchoManipulator), false),
        );
        assert_eq!((no_prestige.int_bonus, no_prestige.wis_bonus, no_prestige.cha_bonus), (0, 0, 3));
        let classic = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediConsular,
            Some(KotorClass::SithAssassin),
            50,
            state(2, 0, Some(UndividedPrestigeArchetype::ClassicViaUndivided), false),
        );
        assert_eq!((classic.int_bonus, classic.wis_bonus, classic.cha_bonus), (0, 0, 3));

        // 6. Non-Jedi gets 0; vanilla LS (>= 90) & DS (<= 10) stay 100% vanilla untouched!
        let soldier = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::Soldier,
            None,
            50,
            state(2, 20, Some(UndividedPrestigeArchetype::EchoDuelist), false),
        );
        assert_eq!(soldier.side, Some(AlignmentMasterySide::Neutral));
        assert_eq!((soldier.int_bonus, soldier.wis_bonus, soldier.cha_bonus), (0, 0, 0));

        let ls = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediGuardian,
            Some(KotorClass::JediWeaponMaster),
            95,
            state(2, 40, Some(UndividedPrestigeArchetype::EchoDuelist), false),
        );
        assert_eq!(ls.side, Some(AlignmentMasterySide::Light));
        assert_eq!((ls.str_bonus, ls.int_bonus, ls.cha_bonus), (6, 0, 0));

        let ds = AlignmentMasteryBonus::compute_for_profile(
            KotorClass::JediConsular,
            Some(KotorClass::SithMarauder),
            5,
            state(2, 40, Some(UndividedPrestigeArchetype::EchoManipulator), false),
        );
        assert_eq!(ds.side, Some(AlignmentMasterySide::Dark));
        assert_eq!((ds.max_fp_bonus, ds.damage_bonus_d8, ds.cha_bonus), (50, 1, 0));

        // 7. Live ClassBuildProfile::effective_abilities() & passives() honor `profile.undivided` automatically!
        let mut profile = build_preset(BuildPresetId::WeaponMasterShienCrit);
        profile.alignment = 50;
        profile.undivided = state(2, 0, Some(UndividedPrestigeArchetype::EchoDuelist), false);
        let ab = profile.effective_abilities();
        assert_eq!(ab.int_score, profile.base_abilities.int_score + 3);
        assert_eq!(ab.cha_score, profile.base_abilities.cha_score + 3);
        assert_eq!(ab.str_score, profile.base_abilities.str_score);
        let p_und = profile.passives();
        assert_eq!((p_und.alignment_mastery_bonus.int_bonus, p_und.alignment_mastery_bonus.cha_bonus), (3, 3));
    }

    #[test]
    fn earned_unarmed_progression_starts_with_echani_only_and_unlocks_via_feats_or_milestones() {
        // 1. Fresh Lv 1-5 Exile (Jedi or Non-Jedi, 0 feats, 0 milestones): ONLY EchaniBoxing unlocked!
        for (cls, lvl) in [
            (KotorClass::JediGuardian, 1u8),
            (KotorClass::JediConsular, 3),
            (KotorClass::JediSentinel, 5),
            (KotorClass::Soldier, 10),
            (KotorClass::Scoundrel, 20),
        ] {
            let elig = FormEligibility::new(cls, None, if cls.is_jedi() { lvl } else { 0 }, 0, 0, 50, &[]);
            assert!(elig.has_unarmed_discipline(UnarmedDiscipline::EchaniBoxing));
            assert!(!elig.has_unarmed_discipline(UnarmedDiscipline::WingChunCenterline));
            assert!(!elig.has_unarmed_discipline(UnarmedDiscipline::TempestCapoeira));
            assert!(!elig.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));
            assert_eq!(
                elig.available_styles(WeaponKind::Unarmed),
                vec![ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing)]
            );
            assert!(can_use_style(
                ActiveStyle::Unarmed(UnarmedDiscipline::TerasKasiEightLimbs),
                WeaponKind::Unarmed,
                &elig
            )
            .is_err());
        }

        // 2. Unlock via Handmaiden sparring tiers (1 -> Wing Chun, 2 -> Capoeira, 3 -> Teras Kasi).
        let base = FormEligibility::new(KotorClass::JediSentinel, None, 3, 0, 0, 50, &[]);
        let sp1 = base.clone().with_unarmed_milestones(UnarmedMilestones {
            handmaiden_sparring_tier: 1,
            ..Default::default()
        });
        assert!(sp1.has_unarmed_discipline(UnarmedDiscipline::WingChunCenterline));
        assert!(!sp1.has_unarmed_discipline(UnarmedDiscipline::TempestCapoeira));
        assert!(!sp1.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));

        let sp2 = base.clone().with_unarmed_milestones(UnarmedMilestones {
            handmaiden_sparring_tier: 2,
            ..Default::default()
        });
        assert!(sp2.has_unarmed_discipline(UnarmedDiscipline::TempestCapoeira));
        assert!(!sp2.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));

        let sp3 = base.clone().with_unarmed_milestones(UnarmedMilestones {
            handmaiden_sparring_tier: 3,
            ..Default::default()
        });
        assert!(sp3.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));

        // 3. Unlock via 207tel Boxing Ring tiers & Dxun Battle Circle.
        let ring3 = base.clone().with_unarmed_milestones(UnarmedMilestones {
            telos_boxing_ring_tier: 3,
            ..Default::default()
        });
        for disc in UnarmedDiscipline::ALL {
            assert!(ring3.has_unarmed_discipline(disc));
        }

        let battle_circle = base.clone().with_unarmed_milestones(UnarmedMilestones {
            battle_circle_completed: true,
            ..Default::default()
        });
        assert!(battle_circle.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));

        // 4. Unlock via Feats (Cantina Brawler + Unarmed Specialist tiers).
        let brawler = base.clone().with_feats(&[feat_id::CANTINA_BRAWLER]);
        assert!(brawler.has_unarmed_discipline(UnarmedDiscipline::WingChunCenterline));
        assert!(!brawler.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));

        let spec6 = base.with_feats(&[feat_id::UNARMED_SPECIALIST_7]);
        assert!(spec6.has_unarmed_discipline(UnarmedDiscipline::TerasKasiEightLimbs));
    }

    #[test]
    fn three_layer_form_stacking_combines_cleanly_without_multiplier_blowout_and_fixes_light_power_crit() {
        // 1. Lightsaber Form (Shien) + Feat Form (Critical III) + Force Form (Potency) run simultaneously!
        let hybrid_profile = build_preset(BuildPresetId::ConsularMarauderHybrid);
        let hybrid_elig = hybrid_profile.eligibility();
        let hybrid_passives = hybrid_profile.passives();
        let stacked = LayeredStyleState::weapon_only(WeaponFormLayer::Lightsaber(LightsaberForm::Ataru))
            .with_feat_form(FeatFormKind::Critical, hybrid_passives.critical_strike_tier)
            .with_force_form(ForceFormKind::Potency);
        assert!(can_use_layered_style(&stacked, WeaponKind::LightsaberSingle, &hybrid_elig, &hybrid_passives).is_ok());

        let d_base = ActiveStyle::Lightsaber(LightsaberForm::Ataru).descriptor();
        let d_stack = stacked.combined_descriptor();
        assert!(d_stack.crit_threat_delta > d_base.crit_threat_delta, "Feat layer boosts crit threat");
        assert!(d_stack.crit_mult > d_base.crit_mult && d_stack.crit_mult <= 3.50, "Crit mult stays bounded");
        assert!((d_stack.force_dmg_mult - 1.30).abs() < 1e-4, "Simultaneous Force Potency applies +30% Force dmg");
        assert!((d_stack.force_cost_mult - 1.20).abs() < 1e-4, "Force Potency +20% FP cost drawback still applies");
        assert_eq!(d_stack.atk_bonus, d_base.atk_bonus - 2, "Critical Strike adds 0 AB while Potency applies -2 AB");
        assert_eq!(d_stack.def_1v1, d_base.def_1v1 - 5, "Critical Strike enforces authentic KOTOR II -5 AC trade-off");
        assert_eq!(d_stack.def_crowd, d_base.def_crowd - 5, "Critical Strike enforces authentic -5 crowd AC trade-off");
        assert_eq!(FeatFormKind::Power.weapon_label(WeaponKind::Unarmed), "POWER ATTACK");
        assert_eq!(FeatFormKind::Power.weapon_label(WeaponKind::BlasterRifle), "POWER BLAST");
        assert_eq!(FeatFormKind::Flurry.weapon_label(WeaponKind::BlasterPistol), "RAPID SHOT");
        assert_eq!(FeatFormKind::Critical.weapon_label(WeaponKind::BlasterRifle), "SNIPER SHOT");

        // 2. Niman (3.0x FP regen) + Force Affinity (6.0x FP regen) normalizes to 6.70x (NEVER 18.0x!).
        let niman_aff = LayeredStyleState::weapon_only(WeaponFormLayer::Lightsaber(LightsaberForm::Niman))
            .with_force_form(ForceFormKind::Affinity);
        let d_na = niman_aff.combined_descriptor();
        assert!((d_na.fp_regen_mult - 6.70).abs() < 1e-4, "Expected 6.70x normalized FP regen, got {}", d_na.fp_regen_mult);
        assert!((d_na.fp_siphon_on_hit - 6.0).abs() < 1e-4);
        assert!((d_na.saber_to_force_cost_mult - 0.85).abs() < 1e-4);

        // 3. Shien (3.0x crit) + Critical III (+0.35x) normalizes overlapping excess (3.175x, NEVER 3.0 * 1.35 = 4.05x!).
        let shien_crit = LayeredStyleState::weapon_only(WeaponFormLayer::Lightsaber(LightsaberForm::Shien))
            .with_feat_form(FeatFormKind::Critical, 3);
        let d_sc = shien_crit.combined_descriptor();
        assert!((d_sc.crit_mult - 3.175).abs() < 1e-4, "Expected 3.175x normalized crit mult, got {}", d_sc.crit_mult);

        // 4. Unarmed Form (EchaniBoxing) + Feat Form (Flurry) + Force Form (Channel) stacks legally for Jedi!
        let early_jedi_elig = FormEligibility::new(KotorClass::JediConsular, None, 12, 0, 0, 50, &[]);
        let early_passives = ClassPassives::compute(
            KotorClass::JediConsular,
            12,
            None,
            0,
            50,
            &[feat_id::FLURRY],
        );
        let unarmed_stack = LayeredStyleState::weapon_only(WeaponFormLayer::Unarmed(UnarmedDiscipline::EchaniBoxing))
            .with_feat_form(FeatFormKind::Flurry, 1)
            .with_force_form(ForceFormKind::Channel);
        assert!(can_use_layered_style(&unarmed_stack, WeaponKind::Unarmed, &early_jedi_elig, &early_passives).is_ok());

        // Without owning the feat chain, Feat Form is rejected!
        let no_feat_passives = ClassPassives::compute(KotorClass::JediConsular, 12, None, 0, 50, &[]);
        assert!(can_use_layered_style(&unarmed_stack, WeaponKind::Unarmed, &early_jedi_elig, &no_feat_passives).is_err());

        // 5. Light strikes in power styles (TerasKasi / VanguardPower / Power Feat Form) MUST NOT
        //    receive the +1.0x Heavy/Power Attack crit multiplier!
        let light_tk = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 10.0,
            flat_bonuses: 2.0,
            combo_delta: 0.0,
            guard_break_bonus: 0.0,
            flank_bonus: 0.0,
            hit_zone: HitZone::Torso,
            style: ActiveStyle::Unarmed(UnarmedDiscipline::TerasKasiEightLimbs),
            damage_kind: DamageKind::PhysicalMelee,
            str_score: 14,
            int_score: 10,
            is_crit: true,
            is_heavy_or_power_attack: false,
            is_flank: false,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 0,
            attacker_level: 3,
            base_posture_damage: 14.0,
            is_blocked_by_target: false,
            target_dr_pct: 0.0,
            target_energy_res_tier: 0,
        });
        assert!(
            (light_tk.effective_crit_mult - 2.5).abs() < 1e-4,
            "Light strike in Teras Kasi must use base 2.5x crit (NO +1.0x heavy bonus!), got {}",
            light_tk.effective_crit_mult
        );

        let heavy_tk = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 10.0,
            flat_bonuses: 2.0,
            combo_delta: 0.0,
            guard_break_bonus: 0.0,
            flank_bonus: 0.0,
            hit_zone: HitZone::Torso,
            style: ActiveStyle::Unarmed(UnarmedDiscipline::TerasKasiEightLimbs),
            damage_kind: DamageKind::PhysicalMelee,
            str_score: 14,
            int_score: 10,
            is_crit: true,
            is_heavy_or_power_attack: true,
            is_flank: false,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 0,
            attacker_level: 3,
            base_posture_damage: 28.0,
            is_blocked_by_target: false,
            target_dr_pct: 0.0,
            target_energy_res_tier: 0,
        });
        assert!(
            (heavy_tk.effective_crit_mult - 3.5).abs() < 1e-4,
            "Actual Heavy/Power strike in Teras Kasi gets +1.0x (3.5x), got {}",
            heavy_tk.effective_crit_mult
        );

        // Layered Power Feat Form also gates its extra crit burst strictly to Heavy/Power Attacks!
        let echani_power = LayeredStyleState::weapon_only(WeaponFormLayer::Unarmed(UnarmedDiscipline::EchaniBoxing))
            .with_feat_form(FeatFormKind::Power, 3);
        let layered_light = compute_balanced_strike_layered(
            &BalancedStrikeInput {
                base_damage: 8.0,
                flat_bonuses: 2.0,
                combo_delta: 0.0,
                guard_break_bonus: 0.0,
                flank_bonus: 0.0,
                hit_zone: HitZone::Torso,
                style: ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing),
                damage_kind: DamageKind::PhysicalMelee,
                str_score: 14,
                int_score: 10,
                is_crit: true,
                is_heavy_or_power_attack: false,
                is_flank: false,
                is_target_debilitated: false,
                is_attacker_stealthed: false,
                sneak_attack_dice: 0,
                sneak_attack_roll_override: None,
                critical_strike_tier: 0,
                attacker_level: 3,
                base_posture_damage: 14.0,
                is_blocked_by_target: false,
                target_dr_pct: 0.0,
                target_energy_res_tier: 0,
            },
            &echani_power,
        );
        assert!(
            (layered_light.effective_crit_mult - 2.0).abs() < 1e-4,
            "Light strike in Echani + Power Feat Form must stay 2.0x crit, got {}",
            layered_light.effective_crit_mult
        );
    }

    #[test]
    fn peragus_lv1_to_3_balance_audit_prevents_early_oneshot_and_rewards_late_mastery() {
        // Lv2 Peragus Exile (Jedi Sentinel, STR 14 (+2), DEX 14 (+2), INT 12 (+1), Unarmed 1d4+1 avg 3.5 + Echani +2 + STR +2 = 7.5 base/flat).
        // Mk I Mining Droid (~16 HP, AC 12), Mk II Mining Droid (~24 HP, AC 14).
        let lv2_elig = FormEligibility::new(KotorClass::JediSentinel, None, 2, 0, 0, 50, &[]);
        assert_eq!(
            lv2_elig.available_styles(WeaponKind::Unarmed),
            vec![ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing)],
            "Lv2 Exile starts with ONLY EchaniBoxing (no free Teras Kasi on Peragus!)"
        );

        // Authentic single-d20 threat (20 on unarmed, +1 INT step -> 19-20 => 10% crit rate, 5% at INT 10).
        let mut hits_int10 = 0u32;
        let mut crits_int10 = 0u32;
        for roll in 1..=20 {
            let out = resolve_redeemed_d20_attack(RedeemedD20AttackInput {
                d20_roll: roll,
                attack_bonus: 5, // BAB 1 + STR 2 + Echani 2
                target_ac: 14,   // Mk II AC 14
                threat_min_d20: 20,
            });
            if out.is_hit() {
                hits_int10 += 1;
            }
            if out.is_crit() {
                crits_int10 += 1;
            }
        }
        assert_eq!(hits_int10, 12, "Needs 9+ on d20 (12/20 = 60% hit rate vs AC 14)");
        assert_eq!(crits_int10, 1, "Un-itemized INT 10 starter unarmed crits strictly on nat 20 (5% of swings / 8.3% of hits)");

        // Compare Echani light hit & crit vs Mk II (24 HP):
        // Normal light hit: base 3.5 + flat 4.0 = 7.5 -> 3.2 hits to kill (NEVER 1-shot!).
        // Crit light hit: base 3.5 * 2.0 + flat 4.0 = 11.0 -> still 2-3 hits (NEVER 1-shot 24 HP Mk II!).
        let echani_normal = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 3.5,
            flat_bonuses: 4.0,
            combo_delta: 0.0,
            guard_break_bonus: 0.0,
            flank_bonus: 0.0,
            hit_zone: HitZone::Torso,
            style: ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing),
            damage_kind: DamageKind::PhysicalMelee,
            str_score: 14,
            int_score: 10,
            is_crit: false,
            is_heavy_or_power_attack: false,
            is_flank: false,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 0,
            attacker_level: 2,
            base_posture_damage: 14.0,
            is_blocked_by_target: false,
            target_dr_pct: 0.0,
            target_energy_res_tier: 0,
        });
        let echani_crit = compute_balanced_strike(&BalancedStrikeInput {
            base_damage: 3.5,
            flat_bonuses: 4.0,
            combo_delta: 0.0,
            guard_break_bonus: 0.0,
            flank_bonus: 0.0,
            hit_zone: HitZone::Torso,
            style: ActiveStyle::Unarmed(UnarmedDiscipline::EchaniBoxing),
            damage_kind: DamageKind::PhysicalMelee,
            str_score: 14,
            int_score: 10,
            is_crit: true,
            is_heavy_or_power_attack: false,
            is_flank: false,
            is_target_debilitated: false,
            is_attacker_stealthed: false,
            sneak_attack_dice: 0,
            sneak_attack_roll_override: None,
            critical_strike_tier: 0,
            attacker_level: 2,
            base_posture_damage: 14.0,
            is_blocked_by_target: false,
            target_dr_pct: 0.0,
            target_energy_res_tier: 0,
        });
        assert!((echani_normal.final_damage - 7.5).abs() < 1e-4);
        assert!((echani_crit.effective_crit_mult - 2.0).abs() < 1e-4);
        assert!((echani_crit.final_damage - 11.0).abs() < 1e-4);
        assert!(echani_crit.final_damage < 24.0, "Starter crit must NOT one-shot a 24 HP Mk II Mining Droid!");

        // Lv3 Exile 3-layer check: NO Force Forms unlocked yet (Force Channel starts at Jedi L12-14!),
        // and stacked Unarmed (EchaniBoxing) + Feat Forms enforce authentic KOTOR II trade-offs:
        // Power Attack = -3 AB, Flurry = -4/-2/-1 AB & AC, Critical Strike = -5 AC!
        assert!(!lv2_elig.has_force_form(ForceFormKind::Channel));
        let lv3_power = LayeredStyleState::weapon_only(WeaponFormLayer::Unarmed(UnarmedDiscipline::EchaniBoxing))
            .with_feat_form(FeatFormKind::Power, 1)
            .combined_descriptor();
        assert!((lv3_power.crit_mult - 2.0).abs() < 1e-4);
        assert_eq!(lv3_power.dmg_bonus, 4); // Echani +2 + Power I +2
        assert_eq!(lv3_power.atk_bonus, -1); // Echani +2 + Power Attack -3 AB
        assert_eq!(lv3_power.def_1v1, 0); // Echani +2 + Power I -2 AC
        assert!((lv3_power.fp_regen_mult - 1.0).abs() < 1e-4);

        let lv3_flurry2 = LayeredStyleState::weapon_only(WeaponFormLayer::Unarmed(UnarmedDiscipline::EchaniBoxing))
            .with_feat_form(FeatFormKind::Flurry, 2)
            .combined_descriptor();
        assert_eq!(lv3_flurry2.atk_bonus, 0); // Echani +2 + Improved Flurry -2 AB
        assert_eq!(lv3_flurry2.def_1v1, 0); // Echani +2 + Improved Flurry -2 AC

        let lv3_crit1 = LayeredStyleState::weapon_only(WeaponFormLayer::Unarmed(UnarmedDiscipline::EchaniBoxing))
            .with_feat_form(FeatFormKind::Critical, 1)
            .combined_descriptor();
        assert_eq!(lv3_crit1.atk_bonus, 2); // Echani +2 + Critical Strike 0 AB
        assert_eq!(lv3_crit1.def_1v1, -3); // Echani +2 + Critical Strike -5 AC
        assert_eq!(lv3_crit1.dmg_bonus, 2); // Zero free flat damage inflation from Critical Strike
        assert!((lv3_crit1.crit_mult - 2.15).abs() < 1e-4);

        // Late-game Teras Kasi + Critical III stays bounded (2.675x light crit) and pays full -5 AC!
        let tk_crit3 = LayeredStyleState::weapon_only(WeaponFormLayer::Unarmed(UnarmedDiscipline::TerasKasiEightLimbs))
            .with_feat_form(FeatFormKind::Critical, 3)
            .combined_descriptor();
        assert!((tk_crit3.crit_mult - 2.675).abs() < 1e-4);
        assert_eq!(tk_crit3.def_1v1, -5);
        assert_eq!(tk_crit3.def_crowd, -6);

        // Late-game Lv28 Weapon Master 3-layer stack (Shien + Critical III + Force Channel):
        // Bounded 3.175x light crit (4.175x heavy Power Attack) + 3.5x FP regen + +2 Force Save + -5 AC!
        let wm_stack = LayeredStyleState::weapon_only(WeaponFormLayer::Lightsaber(LightsaberForm::Shien))
            .with_feat_form(FeatFormKind::Critical, 3)
            .with_force_form(ForceFormKind::Channel);
        let wm_desc = wm_stack.combined_descriptor();
        assert!((wm_desc.crit_mult - 3.175).abs() < 1e-4);
        assert!((wm_desc.fp_regen_mult - 3.5).abs() < 1e-4);
        assert_eq!(wm_desc.force_save_bonus, 2);
        assert_eq!(wm_desc.def_1v1, -10); // Shien -5 + Critical -5 AC (true glass-cannon trade-off!)
    }
}
