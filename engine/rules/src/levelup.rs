//! No rand: a level's hit points are the class's hit die and its Force points the class's
//! Force die, whole.

use crate::attributes::{adjust_spell_uses_per_day, class_spells_per_day, set_current_hit_points};
use crate::creature::{can_level_up, max_force_points, max_hit_points_virtual};
use crate::game_effect::INVALID;
use crate::stats::{ability_score_base_and_effects, base_attack_bonus, class_level, has_spell, level, skill_rank, spell_known};
use crate::tables::{class_can_use_skill, feat, is_class_skill, is_jedi, stat_modifier};
use crate::*;

/// The feedback message "you can level up" (SendFeedbackMessage(0xb, 0)).
pub const MESSAGE_CAN_LEVEL_UP: u32 = 0xb;
/// The CScriptEvent type signals the module with.
pub const SCRIPT_EVENT_LEVEL_UP: u16 = 0x25;
/// The ability byte of a level that raises none.
pub const NO_ABILITY: u8 = 6;
/// The automatic level up takes at most this many levels in one call (the game's loop has no
/// bound: a creature whose experience covers the next level but can't take it - the level
/// cap, dead - loops forever there; here it is Left).
pub const AUTO_LEVEL_CAP: u32 = 60;
/// Minimum character level required to unlock any KOTOR II prestige class (`0xb..=0x10`).
pub const PRESTIGE_MIN_LEVEL: u8 = 15;
/// Canonical Undivided (Purple) balance band (`good_evil` on KOTOR II's `0..=100` scale) within
/// which an Undivided Exile (`undivided_tier >= 1` or `PR_UND_PRESTIGE != 0`) may select any of
/// the 3 Undivided Echo disciplines or 6 classic prestige disciplines (`0xb..=0x10`) at level `>= 15`.
pub const UNDIVIDED_PRESTIGE_ALIGN_MIN: i16 = 30;
pub const UNDIVIDED_PRESTIGE_ALIGN_MAX: i16 = 70;
/// Tighter Undivided Mastery alignment band (`35..=65`) granting Base `+3 CHA` + Prestige `+3` (`+6` total).
pub const UNDIVIDED_MASTERY_ALIGN_MIN: i16 = 35;
pub const UNDIVIDED_MASTERY_ALIGN_MAX: i16 = 65;

/// Custom animation clip identifier shared by Echo Duelist crit stagger and heavy enemy staggers
/// (aligned 1:1 with Lane A's `rk_echo_stagger` clip in `pack/s_redeemed_combat.mdl`).
pub const ECHO_STAGGER_ANIM_NAME: &str = "rk_echo_stagger";
/// Force Points recovered by an Echo Duelist on critical hit or melee parry.
pub const ECHO_DUELIST_CRIT_PARRY_FP: i16 = 8;
/// Polarity Cadence Force DC bonus granted to an Echo Manipulator when alternating polarities.
pub const ECHO_MANIPULATOR_CADENCE_DC: i32 = 2;

/// Finalized Section 7.4 Undivided (Purple) Prestige specialization encoded in `PR_UND_PRESTIGE`
/// (`Image::extended`, 0 vanilla `GLOBALVARS.res` slots consumed; aligned 1:1 with
/// `redeemed_playtest.rs`):
/// - `1`: **Echo Duelist** (Body -- chassis `0x0b`, Prestige Mastery `+3 INT`)
/// - `2`: **Echo Historian** (Mind -- chassis `0x0d`, Prestige Mastery `+3 WIS`)
/// - `3`: **Echo Manipulator** (Force -- chassis `0x0c`, Prestige Mastery `+3 CHA`)
/// - `4`: Classic Jedi/Sith prestige class (`0xb..=0x10`) unlocked via Undivided Level 15 path
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum UndividedPrestigeArchetype {
    EchoDuelist = 1,
    EchoHistorian = 2,
    EchoManipulator = 3,
    ClassicViaUndivided = 4,
}

/// Exact Section 7.4 chassis & mastery metadata for each Undivided Echo prestige specialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UndividedChassisSpec {
    pub archetype: UndividedPrestigeArchetype,
    pub pillar: &'static str,
    pub name: &'static str,
    pub underlying_class_id: u8,
    pub hit_die: u8,
    pub force_die: u8,
    /// BAB progression numerator/denominator (`1/1` = 1.0x, `3/4` = 0.75x).
    pub bab_num: u8,
    pub bab_den: u8,
    pub good_fort: bool,
    pub good_ref: bool,
    pub good_will: bool,
    pub skill_points_base: u8,
    pub mastery_ability: Ability,
    pub mastery_bonus: i8,
}

pub const ECHO_DUELIST_SPEC: UndividedChassisSpec = UndividedChassisSpec {
    archetype: UndividedPrestigeArchetype::EchoDuelist,
    pillar: "Body",
    name: "Echo Duelist",
    underlying_class_id: 0x0b,
    hit_die: 10,
    force_die: 6,
    bab_num: 1,
    bab_den: 1,
    good_fort: true,
    good_ref: false,
    good_will: false,
    skill_points_base: 2,
    mastery_ability: Ability::Int,
    mastery_bonus: 3,
};

pub const ECHO_HISTORIAN_SPEC: UndividedChassisSpec = UndividedChassisSpec {
    archetype: UndividedPrestigeArchetype::EchoHistorian,
    pillar: "Mind",
    name: "Echo Historian",
    underlying_class_id: 0x0d,
    hit_die: 8,
    force_die: 6,
    bab_num: 3,
    bab_den: 4,
    good_fort: true,
    good_ref: true,
    good_will: true,
    skill_points_base: 4,
    mastery_ability: Ability::Wis,
    mastery_bonus: 3,
};

pub const ECHO_MANIPULATOR_SPEC: UndividedChassisSpec = UndividedChassisSpec {
    archetype: UndividedPrestigeArchetype::EchoManipulator,
    pillar: "Force",
    name: "Echo Manipulator",
    underlying_class_id: 0x0c,
    hit_die: 6,
    force_die: 10,
    bab_num: 3,
    bab_den: 4,
    good_fort: false,
    good_ref: false,
    good_will: true,
    skill_points_base: 2,
    mastery_ability: Ability::Cha,
    mastery_bonus: 3,
};

impl UndividedPrestigeArchetype {
    #[inline]
    pub const fn from_global(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::EchoDuelist),
            2 => Some(Self::EchoHistorian),
            3 => Some(Self::EchoManipulator),
            4 => Some(Self::ClassicViaUndivided),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_global(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ClassicViaUndivided => "Undivided Classic Prestige",
            Self::EchoDuelist => "Echo Duelist",
            Self::EchoHistorian => "Echo Historian",
            Self::EchoManipulator => "Echo Manipulator",
        }
    }

    #[inline]
    pub const fn chassis_spec(self) -> Option<UndividedChassisSpec> {
        match self {
            Self::ClassicViaUndivided => None,
            Self::EchoDuelist => Some(ECHO_DUELIST_SPEC),
            Self::EchoHistorian => Some(ECHO_HISTORIAN_SPEC),
            Self::EchoManipulator => Some(ECHO_MANIPULATOR_SPEC),
        }
    }

    #[inline]
    pub const fn underlying_class_id(self) -> Option<u8> {
        match self.chassis_spec() {
            Some(spec) => Some(spec.underlying_class_id),
            None => None,
        }
    }
}

/// Combined Base + Prestige Undivided Mastery stat bonuses (1:1 parity with vanilla LS/DS `+3/+3 = +6`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UndividedMasteryBonus {
    pub base_cha: i8,
    pub prestige_int: i8,
    pub prestige_wis: i8,
    pub prestige_cha: i8,
}

impl UndividedMasteryBonus {
    #[inline]
    pub const fn total_int(self) -> i8 {
        self.prestige_int
    }
    #[inline]
    pub const fn total_wis(self) -> i8 {
        self.prestige_wis
    }
    #[inline]
    pub const fn total_cha(self) -> i8 {
        self.base_cha + self.prestige_cha
    }
    #[inline]
    pub const fn total_stat_points(self) -> i8 {
        self.base_cha + self.prestige_int + self.prestige_wis + self.prestige_cha
    }
}

/// Computes the exact Section 7.3 + 7.4 Undivided Balance & Prestige Mastery bonuses:
/// - **Base Baseline (`30..=70`, `undivided_tier >= 1 || total_ls_ds >= 6`):** `+1 CHA` only.
/// - **Base Undivided Mastery (`35..=65`, `undivided_tier >= 2`):** `+3 CHA` total (replaces `+1`).
/// - **Prestige Undivided Mastery (`35..=65`, `undivided_tier >= 2`):**
///   - `EchoDuelist`: `+3 INT` (`+6` total w/ Base `+3 CHA`)
///   - `EchoHistorian`: `+3 WIS` (`+6` total w/ Base `+3 CHA`)
///   - `EchoManipulator`: `+3 CHA` (`+6 CHA` total w/ Base `+3 CHA`)
///   - `ClassicViaUndivided` / `None`: `0` custom Undivided prestige bonus.
#[inline]
pub const fn undivided_mastery_bonus(
    align: i16,
    undivided_tier: u8,
    total_ls_ds_points: u32,
    archetype: Option<UndividedPrestigeArchetype>,
) -> UndividedMasteryBonus {
    let in_baseline_band = align >= UNDIVIDED_PRESTIGE_ALIGN_MIN && align <= UNDIVIDED_PRESTIGE_ALIGN_MAX;
    let in_mastery_band = align >= UNDIVIDED_MASTERY_ALIGN_MIN && align <= UNDIVIDED_MASTERY_ALIGN_MAX;
    let is_mastery = in_mastery_band && undivided_tier >= 2;
    let base_cha = if is_mastery {
        3
    } else if in_baseline_band && (undivided_tier >= 1 || total_ls_ds_points >= 6) {
        1
    } else {
        0
    };
    let (prestige_int, prestige_wis, prestige_cha) = if is_mastery {
        match archetype {
            Some(UndividedPrestigeArchetype::EchoDuelist) => (3, 0, 0),
            Some(UndividedPrestigeArchetype::EchoHistorian) => (0, 3, 0),
            Some(UndividedPrestigeArchetype::EchoManipulator) => (0, 0, 3),
            Some(UndividedPrestigeArchetype::ClassicViaUndivided) | None => (0, 0, 0),
        }
    } else {
        (0, 0, 0)
    };
    UndividedMasteryBonus { base_cha, prestige_int, prestige_wis, prestige_cha }
}

/// Echo Duelist (Body): Force Points gained on a critical hit or melee parry (`+8 FP`).
#[inline]
pub const fn echo_duelist_fp_gain(archetype: Option<UndividedPrestigeArchetype>, trigger_crit_or_parry: bool) -> i16 {
    if matches!(archetype, Some(UndividedPrestigeArchetype::EchoDuelist)) && trigger_crit_or_parry {
        ECHO_DUELIST_CRIT_PARRY_FP
    } else {
        0
    }
}

/// Echo Duelist (Body): Save DC for Echo Stagger on Critical Hits (`10 + level/2 + max(0, INT_mod)`).
#[inline]
pub const fn echo_duelist_stagger_dc(exile_level: u8, int_mod: i32) -> i32 {
    let bonus = if int_mod > 0 { int_mod } else { 0 };
    10 + (exile_level as i32 / 2) + bonus
}

/// Echo Duelist (Body): Returns `true` when an Echo Duelist critical hit triggers Echo Stagger
/// (strictly save-gated: target resists when `target_save_total >= dc`).
#[inline]
pub const fn echo_duelist_crit_stagger_triggers(
    archetype: Option<UndividedPrestigeArchetype>,
    is_critical_hit: bool,
    target_save_total: i32,
    dc: i32,
) -> bool {
    matches!(archetype, Some(UndividedPrestigeArchetype::EchoDuelist))
        && is_critical_hit
        && target_save_total < dc
}

/// Echo Historian (Mind): Passive Force-Veil state.
/// Permanently hides the Exile's Force presence out of combat (`passive_stealth_active`), shifting
/// cleanly to Force blur in combat (`combat_blur_active`, `passive_stealth_active = false`) so
/// enemy AI never breaks targeting once engaged while granting scaled Defense/AC and Save bonuses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForceVeilState {
    pub passive_stealth_active: bool,
    pub combat_blur_active: bool,
    pub defense_bonus: i32,
    pub save_bonus: i32,
}

#[inline]
pub const fn echo_historian_force_veil(
    archetype: Option<UndividedPrestigeArchetype>,
    prestige_level: u8,
    in_combat: bool,
) -> ForceVeilState {
    if !matches!(archetype, Some(UndividedPrestigeArchetype::EchoHistorian)) || prestige_level == 0 {
        return ForceVeilState {
            passive_stealth_active: false,
            combat_blur_active: false,
            defense_bonus: 0,
            save_bonus: 0,
        };
    }
    let defense_bonus = match prestige_level {
        1..=4 => 1,
        5..=9 => 2,
        10..=14 => 3,
        _ => 4,
    };
    let save_bonus = match prestige_level {
        1..=5 => 1,
        6..=11 => 2,
        _ => 3,
    };
    ForceVeilState {
        passive_stealth_active: !in_combat,
        combat_blur_active: in_combat,
        defense_bonus,
        save_bonus,
    }
}

/// Force power alignment polarity for Echo Manipulator's **Polarity Cadence**.
/// Neutral / Universal powers count as BOTH Light AND Dark for triggering AND consuming Cadence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForcePolarity {
    Light,
    Dark,
    NeutralUniversal,
}

impl ForcePolarity {
    /// Maps KOTOR II `spells.2da` `spell_side` byte (`'G'`/`'L'` -> Light, `'E'`/`'D'` -> Dark,
    /// universal/neutral -> `NeutralUniversal`).
    #[inline]
    pub const fn from_spell_side(side: i8) -> Self {
        match side as u8 {
            b'G' | b'g' | b'L' | b'l' => Self::Light,
            b'E' | b'e' | b'D' | b'd' => Self::Dark,
            _ => Self::NeutralUniversal,
        }
    }
}

/// Tracks Echo Manipulator's **Polarity Cadence** across casts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PolarityCadenceState {
    #[default]
    Empty,
    /// Previous cast was Light; next Dark or Neutral/Universal power consumes `+2 DC`.
    AfterLight,
    /// Previous cast was Dark; next Light or Neutral/Universal power consumes `+2 DC`.
    AfterDark,
    /// Previous cast was Neutral/Universal (counts as BOTH Light & Dark); next Light, Dark, or
    /// Neutral/Universal power consumes `+2 DC`.
    AfterEither,
}

impl PolarityCadenceState {
    /// Evaluates the Polarity Cadence DC bonus (`0` or `+2`) for casting `cast` and advances the
    /// cadence state. Non-`EchoManipulator` characters always receive `0`.
    #[inline]
    pub const fn evaluate_cast(
        self,
        archetype: Option<UndividedPrestigeArchetype>,
        cast: ForcePolarity,
    ) -> (i32, Self) {
        if !matches!(archetype, Some(UndividedPrestigeArchetype::EchoManipulator)) {
            return (0, Self::Empty);
        }
        let bonus = match (self, cast) {
            (Self::Empty, _) => 0,
            (Self::AfterLight, ForcePolarity::Light) => 0,
            (Self::AfterDark, ForcePolarity::Dark) => 0,
            (Self::AfterLight, ForcePolarity::Dark | ForcePolarity::NeutralUniversal) => ECHO_MANIPULATOR_CADENCE_DC,
            (Self::AfterDark, ForcePolarity::Light | ForcePolarity::NeutralUniversal) => ECHO_MANIPULATOR_CADENCE_DC,
            (Self::AfterEither, ForcePolarity::Light | ForcePolarity::Dark | ForcePolarity::NeutralUniversal) => {
                ECHO_MANIPULATOR_CADENCE_DC
            }
        };
        let next = match cast {
            ForcePolarity::Light => Self::AfterLight,
            ForcePolarity::Dark => Self::AfterDark,
            ForcePolarity::NeutralUniversal => Self::AfterEither,
        };
        (bonus, next)
    }
}

/// Echo Manipulator (Force): **`Manipulate Others I-V`** always-on passive Battle Meditation aura.
/// Scales cleanly across prestige levels `1 / 5 / 9 / 13 / 17` and **stacks** with active Battle Meditation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ManipulateOthersAura {
    pub tier: u8,
    pub ally_attack_bonus: i32,
    pub ally_damage_bonus: i32,
    pub ally_will_bonus: i32,
    pub enemy_attack_penalty: i32,
    pub enemy_will_penalty: i32,
    pub stacks_with_battle_meditation: bool,
}

#[inline]
pub const fn manipulate_others_tier(
    archetype: Option<UndividedPrestigeArchetype>,
    prestige_level: u8,
) -> u8 {
    if !matches!(archetype, Some(UndividedPrestigeArchetype::EchoManipulator)) || prestige_level == 0 {
        return 0;
    }
    match prestige_level {
        1..=4 => 1,
        5..=8 => 2,
        9..=12 => 3,
        13..=16 => 4,
        _ => 5,
    }
}

#[inline]
pub const fn manipulate_others_aura(
    archetype: Option<UndividedPrestigeArchetype>,
    prestige_level: u8,
) -> ManipulateOthersAura {
    let tier = manipulate_others_tier(archetype, prestige_level);
    if tier == 0 {
        return ManipulateOthersAura {
            tier: 0,
            ally_attack_bonus: 0,
            ally_damage_bonus: 0,
            ally_will_bonus: 0,
            enemy_attack_penalty: 0,
            enemy_will_penalty: 0,
            stacks_with_battle_meditation: false,
        };
    }
    let t = tier as i32;
    ManipulateOthersAura {
        tier,
        ally_attack_bonus: t,
        ally_damage_bonus: t,
        ally_will_bonus: t,
        enemy_attack_penalty: -t,
        enemy_will_penalty: -t,
        stacks_with_battle_meditation: true,
    }
}

/// Stacks active Battle Meditation attack/will/damage bonus cleanly atop `Manipulate Others I-V`.
#[inline]
pub const fn combined_battle_meditation_bonus(active_battle_meditation: i32, aura: ManipulateOthersAura) -> i32 {
    active_battle_meditation + aura.ally_attack_bonus
}

/// Returns `true` when `class` is legal to take as a new class for a character at `cur_level`
/// with alignment `align` (`0..=100`).
///
/// - Non-prestige classes (`!(0xb..=0x10)`) are always permitted here.
/// - Prestige classes (`0xb..=0x10`) always require `cur_level >= 15`.
/// - When `undivided_unlocked` is `false` (vanilla behavior), Light prestige classes
///   (`0xb..=0xd`) require `align >= 60` and Dark prestige classes (`0xe..=0x10`) require
///   `align <= 40` (rejecting all 6 prestige classes across neutral `41..=59`).
/// - When `undivided_unlocked` is `true` and `align` lies inside the Undivided balance band
///   (`30..=70`), all 6 prestige disciplines (`0xb..=0x10`) are permitted. Outside `30..=70`,
///   vanilla alignment side rules still govern.
#[inline]
pub const fn prestige_class_allowed(class: u8, cur_level: u8, align: i16, undivided_unlocked: bool) -> bool {
    if class < 0xb || class > 0x10 {
        return true;
    }
    if cur_level < PRESTIGE_MIN_LEVEL {
        return false;
    }
    if undivided_unlocked && align >= UNDIVIDED_PRESTIGE_ALIGN_MIN && align <= UNDIVIDED_PRESTIGE_ALIGN_MAX {
        return true;
    }
    let light_prestige = class <= 0xd;
    if light_prestige { align >= 60 } else { align <= 40 }
}

/// The party NPC tags the level-up code compares (CExoString::CompareNoCase on the creature's
/// tag).
pub const TAG_HANDMAIDEN: &[u8] = b"handmaiden";
pub const TAG_BAODUR: &[u8] = b"baodur";
pub const TAG_HANHARR: &[u8] = b"hanharr";
pub const TAG_HK47: &[u8] = b"hk47";
pub const TAG_G0T0: &[u8] = b"g0t0";
pub const TAG_ATTON: &[u8] = b"atton";
pub const TAG_KREIA: &[u8] = b"kreia";

/// CSWLevelStats (0x30 bytes): a PC's record of one level up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelStats {
    /// (CExoArrayList<int>): the powers the level learnt (KnownList0).
    pub known: Vec<i32>,
    /// : the powers it gave up (KnownRemoveList0).
    pub removed: Vec<i32>,
    /// (CExoArrayList<u16>): its feats.
    pub feats: Vec<u16>,
    /// : a signed byte per skill of the rules (the rank each skill gained).
    pub skill_changes: Vec<i8>,
    /// : the skill points left unspent.
    pub skill_points: u16,
    /// : the ability raised (0 STR.. 5 CHA; 6 none).
    pub ability: u8,
    pub hit_die: u8,
    pub class: u8,
    pub force_die: u8,
}

impl LevelStats {
    /// CSWLevelStats::CSWLevelStats: the lists empty, a zeroed byte per skill of the
    /// rules, no ability, nothing rolled, class 0.
    pub fn new(skill_count: u8) -> LevelStats {
        LevelStats { known: Vec::new(), removed: Vec::new(), feats: Vec::new(), skill_changes: vec![0; skill_count as usize], skill_points: 0, ability: NO_ABILITY, hit_die: 0, class: 0, force_die: 0 }
    }

    /// GetSkillRankChange: 0 past the rules' skills.
    pub fn skill_change(&self, skill: u16) -> i8 {
        self.skill_changes.get(skill as usize).copied().unwrap_or(0)
    }

    /// SetSkillRankChange: nothing past the rules' skills.
    pub fn set_skill_change(&mut self, skill: u16, change: i8) {
        if let Some(c) = self.skill_changes.get_mut(skill as usize) {
            *c = change;
        }
    }

    /// CSWLevelStats::AddFeat: unless the record has it already.
    pub fn add_feat(&mut self, feat: u16) {
        if !self.feats.contains(&feat) {
            self.feats.push(feat);
        }
    }
}

/// A class's feat record: the feat, its granted level (+2), the list (+3:
/// 0 granted, bit 0 selectable, bit 1 bonus), the recommendation (+8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassFeat {
    pub feat: u16,
    pub granted: u8,
    pub list: u8,
    pub recommended: i32,
}

/// A class's power record: the spell, Light_Recom (+4), Dark_Recom (+8)
/// UserType.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassSpell {
    pub spell: u16,
    pub light: i32,
    pub dark: i32,
    pub user_type: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeatRules {
    pub min_attack: u8,
    pub min_level: u8,
    pub min_abilities: [u8; 4],
    pub min_spell_level: u8,
    pub prereqs: [u16; 2],
    pub or_prereqs: [u16; 5],
    pub req_skill: u16,
    /// : the party members' levels (HANDMAIDEN, BAODUR, HANHARR, HK47, G0T0, ATTON
    /// KREIA; 0 none, 0xff never).
    pub npcs: [u8; 7],
}

/// What levelling up reads from CSWRules beyond `Tables`.
pub trait LevelTables: World {
    fn class_hit_die(&self, c: Self::Class) -> u8;
    fn class_force_die(&self, c: Self::Class) -> u8;
    fn class_skill_point_base(&self, c: Self::Class) -> u8;
    fn class_primary_ability(&self, c: Self::Class) -> u8;
    fn class_spell_caster(&self, c: Self::Class) -> u32;
    /// The featgain bytes reads for `i` 0-50: the regular feats + i
    /// the bonus feats + i (i 1-50 is level i's; i 0 is the byte before each table:
    /// the bonus table's last, the power gain table's last).
    fn class_feat_gain(&self, c: Self::Class, bonus: bool, i: u8) -> u8;
    fn class_feat_count(&self, c: Self::Class) -> u16;
    fn class_feat(&self, c: Self::Class, i: u16) -> ClassFeat;
    /// A skill record's _Reco.
    fn class_skill_recommended(&self, c: Self::Class, i: u16) -> i32;
    fn class_spell_count(&self, c: Self::Class) -> u16;
    fn class_spell(&self, c: Self::Class, i: u16) -> ClassSpell;
    /// A defined feat's requirements.
    fn feat_rules(&self, f: Self::Feat) -> FeatRules;
    /// CSWSpellArray's count (`**(rules + 0x104)`).
    fn spell_count(&self) -> Answer<u32>;
    /// A spell's class levels ( + i, i 0-9: Guardian, Consular, Sentinel, Inate, WeapMstr
    /// JediMaster, Watchman, Marauder, SithLord, Assassin; 0xff none).
    fn spell_class_level(&self, sp: Self::Spell, i: u8) -> u8;
    /// The DWORD at `offset` of a spell, for the prerequisite walks ( the five
    /// prerequisites, the five master spells, then what follows them up to )
    /// Left past what the adapter knows.
    fn spell_dword(&self, sp: Self::Spell, offset: u16) -> Answer<i32>;
}

/// What levelling up reads besides, and every write it makes, in the game's order.
pub trait LevelUp: EffectLists + LevelTables {
    // --- reads ---------------------------------------------------------------------------------
    /// CSWSCreatureStats : the skill points left unspent.
    fn skill_points(&self, s: Self::Stats) -> u16;
    /// CExoString::CompareNoCase(tag) on the creature's tag.
    fn tag_is(&self, c: Self::Creature, tag: &[u8]) -> bool;
    /// CSWSCreature : a player-made character.
    fn player_made(&self, c: Self::Creature) -> i32;
    /// A level record of the stats' list, as data.
    fn level_record_data(&self, r: Self::LevelRecord) -> LevelStats;
    /// CServerExoApp::GetModule's object id; None without a module.
    fn module_id(&self) -> Option<u32>;
    /// CSWPartyTable::GetNPCObject(npc, 0, 1): the NPC's object while it is available and
    /// spawned (OBJECT_INVALID otherwise; the call doesn't make one).
    fn party_npc_object(&self, npc: i32) -> u32;
    /// Project Redemption: returns `true` when `s` has unlocked Undivided (Purple) Level 15
    /// prestige class selection (`PR_UND_PRESTIGE != 0` or `undivided_tier >= 1` inside `30..=70`).
    /// Defaults to `false`, preserving 100% vanilla KOTOR II behavior for all existing adapters.
    fn undivided_prestige_unlocked(&self, _s: Self::Stats) -> bool {
        false
    }

    // --- writes ---------------------------------------------------------------------------------
    /// CExoArrayList<CSWLevelStats*>::Add on the stats' (the caller's record).
    fn push_level_record(&mut self, s: Self::Stats, r: &LevelStats);
    /// CExoArrayList<int>::remove(record) on, then the record destroyed.
    fn remove_level_record(&mut self, s: Self::Stats, r: Self::LevelRecord);
    fn set_class_count(&mut self, s: Self::Stats, count: u8);
    /// A slot's class and level; the slot is one in use.
    fn set_slot_class(&mut self, s: Self::Stats, slot: u8, class: u8);
    fn set_slot_level(&mut self, s: Self::Stats, slot: u8, level: u8);
    /// CSWSObject written as a DWORD (the maximum hit points before the computed parts).
    fn set_base_max_hit_points(&mut self, c: Self::Creature, value: u32);
    /// : the stats' maximum Force points.
    fn set_base_max_force_points(&mut self, s: Self::Stats, value: i16);
    /// A base score; the cached modifier is Effects::set_ability_modifier.
    fn set_ability_base(&mut self, s: Self::Stats, ability: Ability, value: u8);
    /// + skill.
    fn set_skill_rank(&mut self, s: Self::Stats, skill: u8, rank: i8);
    fn set_skill_points(&mut self, s: Self::Stats, value: u16);
    /// A feat appended to a feat list (AddUnique's add; the caller checked it isn't there).
    fn feat_list_push(&mut self, s: Self::Stats, list: FeatList, feat: u16);
    /// on a feat list.
    fn feat_list_remove_at(&mut self, s: Self::Stats, list: FeatList, index: usize);
    /// A new use record {feat, 0} appended to.
    fn feat_use_push(&mut self, s: Self::Stats, feat: u16);
    /// Use record `index` taken out and freed.
    fn feat_use_remove_at(&mut self, s: Self::Stats, index: usize);
    /// A known talent appended to a slot's list of a kind.
    fn known_push(&mut self, s: Self::Stats, slot: u8, kind: u8, spell: i32);
    /// CExoArrayList<int>::remove(spell) on that list (the first one).
    fn known_remove(&mut self, s: Self::Stats, slot: u8, kind: u8, spell: i32);

    // --- the game's own, called -----------------------------------------------------------------
    /// : a Steam achievement.
    fn achievement(&mut self, n: i32);
    /// CSWSCreatureStats::UpdateCombatInformation.
    fn update_combat_information(&mut self, s: Self::Stats) -> Answer<()>;
    /// A new CScriptEvent of type 0x25, CServerAIMaster::AddEventAbsoluteTime(0, 0, creature,
    /// module, 10, event): the module hears the PC levelled.
    fn signal_level_up(&mut self, creature: u32, module: u32) -> Answer<()>;
    /// on a party NPC's creature (after the player levels).
    fn refresh_party_npc(&mut self, npc: Self::Creature) -> Answer<()>;
    /// CanEquipItem : the item still fits the slot.
    fn item_still_fits(&self, c: Self::Creature, item: Self::Item, slot: u32) -> Answer<bool>;
    /// UnequipItem.
    fn unequip(&mut self, c: Self::Creature, item: Self::Item) -> Answer<()>;
    /// (ServerToClientObjectId(id), 4, level): the client's level-up notice.
    fn notify_client_level(&mut self, creature: u32, level: u8);
}

// --- the setters ----------------------------------------------------------------------------------

fn creature_of<W: LevelUp + ?Sized>(w: &W, s: W::Stats) -> Answer<W::Creature> {
    w.stats_creature(s).need()
}

/// A slot's class as the game reads it.
fn slot_class<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, slot: u8) -> u8 {
    if slot < w.class_count(s) { w.slot_class(s, slot) } else { 0xff }
}

pub fn set_ability<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, ability: Ability, score: u8) -> Answer<()> {
    w.set_ability_base(s, ability, score);
    let full = ability_score_base_and_effects(w, s, ability)?;
    w.set_ability_modifier(s, ability, stat_modifier(full) as i8);
    if matches!(ability, Ability::Int | Ability::Wis | Ability::Cha) {
        adjust_spell_uses_per_day(w, s, &[])?;
    }
    Ok(())
}

/// : a slot in use takes the class.
pub fn set_class<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, slot: u8, class: u8) {
    if slot < w.class_count(s) {
        w.set_slot_class(s, slot, class);
    }
}

/// : a slot in use takes the level; a player-made character past
/// level 29 then unlocks achievement 0x2a.
pub fn set_class_level<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, slot: u8, value: u8) -> Answer<()> {
    if slot >= w.class_count(s) {
        return Ok(());
    }
    w.set_slot_level(s, slot, value);
    let Some(c) = w.stats_creature(s) else { return Ok(()) };
    if w.player_made(c) != 0 && level(w, s, false)? > 0x1d {
        w.achievement(0x2a);
    }
    Ok(())
}

/// : a skill of the rules takes the rank; past 29 some skills unlock
/// their achievement.
pub fn set_skill_rank<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, skill: u8, rank: i8) -> Answer<()> {
    if skill >= w.skill_count()? {
        return Ok(());
    }
    w.set_skill_rank(s, skill, rank);
    if rank > 0x1d {
        let n = match skill {
            0 => 0x2e,
            1 => 0x2c,
            2 => 0x2b,
            5 => 0x2d,
            7 => 0x2f,
            _ => return Ok(()),
        };
        w.achievement(n);
    }
    Ok(())
}

/// CSWSCreatureStats::AddFeat: a defined feat added to the feats once
/// (AddUnique), and for one with uses per day a use record {feat, 0} unless it has one.
pub fn add_feat<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, id: u16) -> Answer<()> {
    let Some(f) = feat(w, id)? else { return Ok(()) };
    if !stats::list_contains(w, s, FeatList::Feats, id) {
        w.feat_list_push(s, FeatList::Feats, id);
    }
    if w.feat_uses_per_day(f) != 0 {
        let count = w.feat_use_count(s).max(0) as usize;
        if !(0..count).any(|i| w.feat_use_feat(s, i) == id) {
            w.feat_use_push(s, id);
        }
    }
    Ok(())
}

/// : the first of it taken out of the feats, and the last use
/// record for it removed.
pub fn remove_feat<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, id: u16) {
    let len = w.feat_list_len(s, FeatList::Feats).max(0) as usize;
    if let Some(i) = (0..len).find(|&i| w.feat_list_at(s, FeatList::Feats, i) == id) {
        w.feat_list_remove_at(s, FeatList::Feats, i);
    }
    let count = w.feat_use_count(s);
    if count > 0 {
        // The game counts down from count - 1 in a short.
        let mut i = count as i16;
        loop {
            i -= 1;
            if i < 0 {
                return;
            }
            if w.feat_use_feat(s, i as usize) == id {
                w.feat_use_remove_at(s, i as usize);
                return;
            }
        }
    }
}

/// : a spell of the rules joins a slot in use's known powers
/// (unless known there), a PC's only in a Jedi class.
pub fn add_known<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, slot: u8, spell: i32) {
    if slot >= w.class_count(s) || w.spell(spell).is_none() {
        return;
    }
    if w.is_pc(s) != 0 && !is_jedi(slot_class(w, s, slot) as i32) {
        return;
    }
    let count = w.known_count(s, slot, 0);
    if !(0..count).any(|i| w.known(s, slot, 0, i) == spell) {
        w.known_push(s, slot, 0, spell);
    }
}

/// : a spell of the rules leaves the slot's known powers
/// (when known there). The slot isn't checked.
pub fn remove_known<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, slot: u8, spell: i32) {
    if w.spell(spell).is_none() {
        return;
    }
    let count = w.known_count(s, slot, 0);
    if (0..count).any(|i| w.known(s, slot, 0, i) == spell) {
        w.known_remove(s, slot, 0, spell);
    }
}

// --- applying a level -------------------------------------------------------------------------------

pub fn apply_level<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, record: &LevelStats, store: bool) -> Answer<()> {
    let c = creature_of(w, s)?;
    max_hit_points_virtual(w, c, true)?;
    let old_force = max_force_points(w, c)?;
    if store {
        w.push_level_record(s, record);
    }
    let mut new_class = true;
    let mut slot = 0u8;
    let mut i = 0u8;
    while i < w.class_count(s) {
        if slot_class(w, s, i) == record.class {
            new_class = false;
            slot = i;
            let at = class_level(w, s, i, false);
            set_class_level(w, s, i, at.wrapping_add(1))?;
        }
        i = i.wrapping_add(1);
    }
    if new_class {
        let count = w.class_count(s).wrapping_add(1);
        w.set_class_count(s, count);
        slot = count.wrapping_sub(1);
        set_class(w, s, slot, record.class);
        set_class_level(w, s, slot, 1)?;
    }
    let base = w.base_max_hit_points(c) as i32;
    w.set_base_max_hit_points(c, base.wrapping_add(record.hit_die as i32) as u32);
    let force = w.base_max_force_points(s) as u16;
    w.set_base_max_force_points(s, force.wrapping_add(record.force_die as u16) as i16);
    if let Some(ability) = Ability::from_index(record.ability as i32) {
        let score = w.ability_base(s, ability).wrapping_add(1);
        set_ability(w, s, ability, score)?;
    }
    for skill in 0..w.skill_count()? {
        let change = record.skill_change(skill as u16);
        if change != 0 {
            let rank = skill_rank(w, s, skill, None, true)? as i8;
            set_skill_rank(w, s, skill, (rank as i32 + change as i32) as i8)?;
        }
    }
    w.set_skill_points(s, record.skill_points);
    for &f in &record.feats {
        add_feat(w, s, f)?;
    }
    for &spell in &record.removed {
        remove_known(w, s, slot, spell);
    }
    for &spell in &record.known {
        add_known(w, s, slot, spell);
    }
    let max = max_hit_points_virtual(w, c, true)?;
    let o = w.object_of(c);
    set_current_hit_points(w, o, max as i32);
    let new_force = max_force_points(w, c)?;
    let current = w.force_points(s);
    w.set_force_points(s, (current as i32 + (new_force as i32 - old_force as i32)) as i16);
    Ok(())
}

pub fn level_up<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, record: &LevelStats) -> Answer<bool> {
    if !can_level_up(w, s)? {
        return Ok(false);
    }
    if w.is_pc(s) != 0
        && let Some(module) = w.module_id()
    {
        let c = creature_of(w, s)?;
        let id = w.creature_id(c);
        w.signal_level_up(id, module)?;
    }
    apply_level(w, s, record, true)?;
    w.update_combat_information(s)?;
    Ok(true)
}

pub fn undo_level<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, r: W::LevelRecord) -> Answer<()> {
    let record = w.level_record_data(r);
    let c = creature_of(w, s)?;
    let old_max = max_hit_points_virtual(w, c, true)?;
    let old_force = max_force_points(w, c)?;
    let mut slot = 0u8;
    let mut found_slot = None;
    while slot < w.class_count(s) {
        if slot_class(w, s, slot) == record.class {
            let at = class_level(w, s, slot, false);
            set_class_level(w, s, slot, at.wrapping_sub(1))?;
            found_slot = Some(slot);
            break;
        }
        slot = slot.wrapping_add(1);
    }
    let base = w.base_max_hit_points(c) as i32;
    w.set_base_max_hit_points(c, base.wrapping_sub(record.hit_die as i32) as u32);
    let base_fp = w.base_max_force_points(s) as i32;
    w.set_base_max_force_points(s, base_fp.saturating_sub(record.force_die as i32).max(0) as i16);
    if let Some(ability) = Ability::from_index(record.ability as i32) {
        let score = w.ability_base(s, ability).wrapping_sub(1);
        set_ability(w, s, ability, score)?;
    }
    for skill in 0..w.skill_count()? {
        let change = record.skill_change(skill as u16);
        if change != 0 {
            let rank = skill_rank(w, s, skill, None, true)? as i8;
            set_skill_rank(w, s, skill, (rank as i32 - change as i32) as i8)?;
        }
    }
    w.set_skill_points(s, 0);
    for &f in &record.feats {
        remove_feat(w, s, f);
    }
    if let Some(slot) = found_slot {
        for &spell in &record.known {
            remove_known(w, s, slot, spell);
        }
        for &spell in &record.removed {
            add_known(w, s, slot, spell);
        }
        if class_level(w, s, slot, false) < 1 {
            let count = w.class_count(s);
            set_class(w, s, slot, 0);
            if count > 0 && slot == count - 1 {
                w.set_class_count(s, count - 1);
            }
        }
    }
    w.remove_level_record(s, r);
    if let Some(inventory) = w.inventory(c) {
        for i in 0..0x14u32 {
            let bit = 1u32 << i;
            if let Some(item) = w.item_in_slot(inventory, bit)?
                && !w.item_still_fits(c, item, bit)?
            {
                w.unequip(c, item)?;
            }
        }
    }
    let max = max_hit_points_virtual(w, c, true)?;
    let current = w.current_hit_points_alone(c)?;
    let o = w.object_of(c);
    set_current_hit_points(w, o, current as i32 + max as i32 - old_max as i32);
    let new_force = max_force_points(w, c)?;
    let cur_fp = w.force_points(s) as i32;
    let next_fp = (cur_fp + (new_force as i32 - old_force as i32)).clamp(0, (new_force as i32).max(0));
    w.set_force_points(s, next_fp as i16);
    Ok(())
}

// --- the player's message ------------------------------------------------------------------------

/// What the level-up message (29/0) carries, as tsl-net's reader returns it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelUpMessage {
    /// The class (a BYTE).
    pub class: u8,
    /// The ability raised (a BYTE, sent when the new level is a multiple of 4).
    pub ability: Option<u8>,
    /// Each skill whose bit the DWORD mask sets, and its change (a signed BYTE), in order.
    pub skills: Vec<(u8, i8)>,
    /// The skill points left (a WORD).
    pub skill_points: u16,
    /// The feats (a BYTE count, then WORDs).
    pub feats: Vec<u16>,
    /// The powers learnt and given up (each a BYTE count, then DWORDs).
    pub known: Vec<i32>,
    pub removed: Vec<i32>,
}

/// The record HandlePlayerToServerLevelUpMessage builds from the message: a new CSWLevelStats
/// with the class, the ability when sent, the class's hit die and Force die (CSWRules +
/// class * 0x238 unchecked: Left for a class the table doesn't have), the skill changes, the
/// skill points, the feats (CSWLevelStats::AddFeat) and the two power lists.
pub fn record_from_message<W: LevelUp + ?Sized>(w: &W, m: &LevelUpMessage) -> Answer<LevelStats> {
    let mut r = LevelStats::new(w.skill_count()?);
    r.class = m.class;
    if let Some(a) = m.ability {
        r.ability = a;
    }
    let class = w.class(m.class)?.need()?;
    r.hit_die = w.class_hit_die(class);
    r.force_die = w.class_force_die(class);
    for &(skill, change) in &m.skills {
        r.set_skill_change(skill as u16, change);
    }
    r.skill_points = m.skill_points;
    for &f in &m.feats {
        r.add_feat(f);
    }
    r.known.extend_from_slice(&m.known);
    r.removed.extend_from_slice(&m.removed);
    Ok(r)
}

/// What the message's handling did, for the caller's reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageOutcome {
    pub levelled: bool,
}

/// Server-side validation of a client-submitted `LevelStats` before applying it in
/// `handle_message`: verifies `can_level_up`, class & prestige prerequisites, hit/Force dice,
/// 4th-level ability increase eligibility, skill-point budgets & rank caps, feat counts &
/// prerequisites, and Force power counts & prerequisites.
pub fn validate_level_up<W: LevelUp + ?Sized>(w: &W, s: W::Stats, record: &LevelStats) -> Answer<bool> {
    validate_level_up_with_undivided(w, s, record, w.undivided_prestige_unlocked(s))
}

/// Like [`validate_level_up`], allowing callers that track campaign globals outside the
/// `LevelUp` world view (e.g. `tsl-sim`) to pass explicit Undivided Level 15 prestige unlock
/// eligibility (`PR_UND_PRESTIGE != 0` or `undivided_tier >= 1` inside `30..=70`).
pub fn validate_level_up_with_undivided<W: LevelUp + ?Sized>(
    w: &W,
    s: W::Stats,
    record: &LevelStats,
    undivided_prestige: bool,
) -> Answer<bool> {
    if !can_level_up(w, s)? {
        return Ok(false);
    }
    let Some(class) = w.class(record.class)? else { return Ok(false) };
    if record.hit_die != w.class_hit_die(class) || record.force_die != w.class_force_die(class) {
        return Ok(false);
    }
    let c = creature_of(w, s)?;
    let count = w.class_count(s);
    let existing_slot = (0..count).find(|&i| slot_class(w, s, i) == record.class);
    let cur_level = level(w, s, false)?;
    let next_level = cur_level.wrapping_add(1);

    // Class legality: adding a brand-new class requires an available slot, and new prestige
    // classes (0xb..=0x10) require character level >= 15 and either matching vanilla alignment
    // side (>= 60 Light / <= 40 Dark) or Project Redemption's Undivided prestige unlock (30..=70).
    if existing_slot.is_none() {
        if count >= 3 {
            return Ok(false);
        }
        if !prestige_class_allowed(record.class, cur_level, w.alignment(s), undivided_prestige) {
            return Ok(false);
        }
    }

    // Ability increase: only on multiples of 4.
    if next_level % 4 == 0 {
        if record.ability != NO_ABILITY && Ability::from_index(record.ability as i32).is_none() {
            return Ok(false);
        }
    } else if record.ability != NO_ABILITY {
        return Ok(false);
    }

    // Skill points budget & per-skill rank caps.
    let skill_count = w.skill_count()?;
    let int_after = w.ability_base(s, Ability::Int).saturating_add(u8::from(record.ability == Ability::Int.index()));
    let per = (w.class_skill_point_base(class) as i32 + stat_modifier(int_after)).max(1);
    let available = w.skill_points(s) as i32 + if next_level == 1 { per * 4 } else { per };
    let mut spent = 0i32;
    for skill in 0..skill_count {
        let change = record.skill_change(skill as u16);
        if change < 0 {
            return Ok(false);
        }
        if change == 0 {
            continue;
        }
        let id = skill as u16;
        let Some(flags) = w.skill_flags(id)? else { return Ok(false) };
        if flags >> 3 & 1 == 0 && !class_can_use_skill(w, class, id)? {
            return Ok(false);
        }
        let grants_class_skill = |f: u16| match id {
            0 => f == 0xb8,
            1 => f == 0xb9,
            2 => f == 0xbc,
            3 => f == 0xb7,
            5 => f == 0xba,
            6 => f == 0xbb,
            7 => f == 0xbd,
            _ => false,
        };
        let class_skill = is_class_skill(w, class, id)? != 0 || skill_feat(w, s, id) || record.feats.iter().any(|&f| grants_class_skill(f));
        let cap = if class_skill { next_level as i32 + 3 } else { (next_level as i32 + 3) / 2 };
        let rank = skill_rank(w, s, skill, None, true)? as i8 as i32;
        if rank + change as i32 > cap {
            return Ok(false);
        }
        spent += (change as i32) * if class_skill { 1 } else { 2 };
    }
    if spent + record.skill_points as i32 > available {
        return Ok(false);
    }

    // Next class level and Jedi level for granted feats and automatic powers.
    let next_class_level = existing_slot.map_or(1, |slot| class_level(w, s, slot, false).wrapping_add(1));
    let mut jedi = 0u32;
    for i in 0..count {
        if is_jedi(slot_class(w, s, i) as i32) {
            let l = class_level(w, s, i, false) as u32;
            jedi += if existing_slot == Some(i) { l + 1 } else { l };
        }
    }
    if existing_slot.is_none() && is_jedi(record.class as i32) {
        jedi += 1;
    }

    // Feats: separate auto-granted feats from player picks and verify counts & prerequisites.
    let mut granted_set = Vec::new();
    for id in 0..w.feat_count()? {
        match class_grants(w, class, id) {
            Some(at) if (0xd4..=0xdb).contains(&id) => {
                if is_jedi(record.class as i32) && at as u32 == jedi {
                    granted_set.push(id);
                }
            }
            Some(at) if at == next_class_level => {
                let f = feat(w, id)?;
                let barred = |tag: &[u8], col: usize| w.tag_is(c, tag) && f.is_some_and(|f| w.feat_rules(f).npcs[col] == 0xff);
                if !barred(TAG_BAODUR, 1) && !barred(TAG_KREIA, 6) {
                    granted_set.push(id);
                }
            }
            None => {
                let col = [TAG_HANDMAIDEN, TAG_BAODUR, TAG_HANHARR, TAG_HK47, TAG_G0T0, TAG_ATTON].iter().position(|t| w.tag_is(c, t));
                if let Some(col) = col
                    && let Some(f) = feat(w, id)?
                    && w.feat_rules(f).npcs[col] == next_level
                    && next_level != 0
                {
                    granted_set.push(id);
                }
            }
            _ => {}
        }
    }
    let (reg, bon) = if (next_class_level as i32 - 1) < 0x32 {
        (w.class_feat_gain(class, false, next_class_level), w.class_feat_gain(class, true, next_class_level))
    } else {
        (0, 0)
    };
    let mut seen_feats = Vec::new();
    let mut chosen_feats = Vec::new();
    for &id in &record.feats {
        if feat(w, id)?.is_none() || seen_feats.contains(&id) {
            return Ok(false);
        }
        seen_feats.push(id);
        if !granted_set.contains(&id) {
            chosen_feats.push(id);
        }
    }
    if chosen_feats.len() > (reg as usize + bon as usize) {
        return Ok(false);
    }
    let mut pending_feats = granted_set;
    let ab_after = |ab: Ability| w.ability_base(s, ab).saturating_add(u8::from(record.ability == ab.index()));
    let mut reg_left = reg;
    let mut bon_left = bon;
    for &id in &chosen_feats {
        if id == 0xcf || id == 0xee {
            return Ok(false);
        }
        let Some(f) = feat(w, id)? else { return Ok(false) };
        let rules = w.feat_rules(f);
        if rules.min_level > next_level {
            return Ok(false);
        }
        if (base_attack_bonus(w, s)? as i32) < rules.min_attack as i32 {
            return Ok(false);
        }
        let [str_, dex, int, wis] = rules.min_abilities;
        if ab_after(Ability::Str) < str_ || ab_after(Ability::Dex) < dex || ab_after(Ability::Int) < int || ab_after(Ability::Wis) < wis {
            return Ok(false);
        }
        if !prerequisites_met(w, s, &rules, &pending_feats) {
            return Ok(false);
        }
        let (r, b) = class_feat_lists(w, class, id);
        if !r && !b {
            return Ok(false);
        }
        if r && !b {
            if reg_left == 0 {
                return Ok(false);
            }
            reg_left -= 1;
        } else if !r && b {
            if bon_left == 0 {
                return Ok(false);
            }
            bon_left -= 1;
        } else if reg_left > 0 {
            reg_left -= 1;
        } else if bon_left > 0 {
            bon_left -= 1;
        } else {
            return Ok(false);
        }
        pending_feats.push(id);
    }

    // Powers: non-spellcasters cannot learn Force powers; spellcasters must respect count & prereqs.
    if w.class_spell_caster(class) == 0 {
        if !record.known.is_empty() || !record.removed.is_empty() {
            return Ok(false);
        }
    } else {
        let mut auto_powers = Vec::new();
        for i in 0..count {
            let p = automatic_power(slot_class(w, s, i), jedi, next_class_level);
            if p != -1 {
                auto_powers.push(p);
            }
        }
        if existing_slot.is_none() {
            let p = automatic_power(record.class, jedi, next_class_level);
            if p != -1 {
                auto_powers.push(p);
            }
        }
        let gained = {
            let v = class_spells_per_day(w, class, next_class_level);
            if v == 0xff { 0 } else { v }
        };
        let mut chosen_powers = Vec::new();
        let mut seen_powers = Vec::new();
        for &spell in &record.known {
            if w.spell(spell).is_none() || seen_powers.contains(&spell) {
                return Ok(false);
            }
            seen_powers.push(spell);
            if !auto_powers.contains(&spell) {
                chosen_powers.push(spell);
            }
        }
        if chosen_powers.len() > gained as usize + record.removed.len() {
            return Ok(false);
        }
        let mut pending_powers = auto_powers;
        for &spell in &chosen_powers {
            let Some(sp) = w.spell(spell) else { return Ok(false) };
            let user = w.spell_user_type(sp);
            if user != 1 && user != 5 {
                return Ok(false);
            }
            let needed = spell_level_for_class(w, sp, record.class);
            if needed == 0xff || needed > next_level {
                return Ok(false);
            }
            for base in [0x180u16, 0x16c] {
                let mut i = 0u16;
                loop {
                    let req = w.spell_dword(sp, base + 4 * i)?;
                    if req == -1 {
                        break;
                    }
                    if !has_spell(w, s, 0, req, false)? && !pending_powers.contains(&req) {
                        return Ok(false);
                    }
                    i += 1;
                    if i > 16 {
                        return Err(Left);
                    }
                }
            }
            pending_powers.push(spell);
        }
    }

    Ok(true)
}

/// The rest of HandlePlayerToServerLevelUpMessage once the record is read: validates the
/// client's level-up choices server-side, applies the level when valid, invokes `reply`,
/// sends "you can level up" again when it still can, and refreshes spawned party NPCs.
pub fn handle_message<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, record: &LevelStats, reply: &mut dyn FnMut(&mut W, bool)) -> Answer<MessageOutcome> {
    let undivided_prestige = w.undivided_prestige_unlocked(s);
    handle_message_with_undivided(w, s, record, undivided_prestige, reply)
}

/// Like [`handle_message`], accepting an explicit Undivided Level 15 prestige unlock flag.
pub fn handle_message_with_undivided<W: LevelUp + ?Sized>(
    w: &mut W,
    s: W::Stats,
    record: &LevelStats,
    undivided_prestige: bool,
    reply: &mut dyn FnMut(&mut W, bool),
) -> Answer<MessageOutcome> {
    let valid = validate_level_up_with_undivided(w, s, record, undivided_prestige)?;
    let levelled = if valid { level_up(w, s, record)? } else { false };
    reply(w, levelled);
    let c = creature_of(w, s)?;
    if can_level_up(w, s)? {
        w.send_feedback(c, MESSAGE_CAN_LEVEL_UP);
    }
    refresh_party_npcs(w, c)?;
    Ok(MessageOutcome { levelled })
}

/// For a player-made character, on each of the 12 NPCs the party table has
/// spawned.
fn refresh_party_npcs<W: LevelUp + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    if w.player_made(c) == 0 {
        return Ok(());
    }
    for npc in 0..12 {
        let id = w.party_npc_object(npc);
        if id != INVALID
            && let Some(creature) = w.creature_by_id(id)?
        {
            w.refresh_party_npc(creature)?;
        }
    }
    Ok(())
}

// --- the class's tables ----------------------------------------------------------------------------

/// : the skill recommended `n`th; failing one, the (n+1)th record recommended 0
/// (or the last of them); -1 when there is none.
pub fn recommended_skill<W: LevelTables + ?Sized>(w: &W, c: W::Class, n: i32) -> i32 {
    let mut zeros = -1;
    let mut last = -1i32;
    for i in 0..w.class_skill_count(c) {
        let r = w.class_skill_recommended(c, i);
        if r == n {
            return w.class_skill(c, i) as i32;
        }
        if r == 0 && zeros != n {
            zeros += 1;
            last = w.class_skill(c, i) as i32;
        }
    }
    last
}

/// : the feat recommended `n`th, the same way (0xffff when there is none).
pub fn recommended_feat<W: LevelTables + ?Sized>(w: &W, c: W::Class, n: i32) -> u16 {
    let mut zeros = -1;
    let mut last = 0xffff_u16;
    for i in 0..w.class_feat_count(c) {
        let r = w.class_feat(c, i);
        if r.recommended == n {
            return r.feat;
        }
        if r.recommended == 0 && zeros != n {
            zeros += 1;
            last = r.feat;
        }
    }
    last
}

/// : among the class's powers of UserType 1 or 5, the one whose
/// Light_Recom (`light`) or Dark_Recom is `n`; failing one, the (n+1)th of them recommended 0
/// (counted from 0, unlike the other two); 0xffff when there is none.
pub fn recommended_power<W: LevelTables + ?Sized>(w: &W, c: W::Class, light: bool, n: i32) -> u16 {
    let mut zeros = 0;
    let mut last = 0xffff_u16;
    for i in 0..w.class_spell_count(c) {
        let r = w.class_spell(c, i);
        if r.user_type != 1 && r.user_type != 5 {
            continue;
        }
        let rec = if light { r.light } else { r.dark };
        if rec == n {
            return r.spell;
        }
        if rec == 0 && zeros != n {
            zeros += 1;
            last = r.spell;
        }
    }
    last
}

/// : the first record of the feat is a granted one (list 0): its level.
pub fn class_grants<W: LevelTables + ?Sized>(w: &W, c: W::Class, id: u16) -> Option<u8> {
    let r = (0..w.class_feat_count(c)).map(|i| w.class_feat(c, i)).find(|r| r.feat == id)?;
    (r.list == 0).then_some(r.granted)
}

/// : the level of the first granted record of the feat; 0xff without one.
pub fn class_granted_level<W: LevelTables + ?Sized>(w: &W, c: W::Class, id: u16) -> u8 {
    (0..w.class_feat_count(c)).map(|i| w.class_feat(c, i)).find(|r| r.feat == id && r.list == 0).map_or(0xff, |r| r.granted)
}

/// (selectable as a regular feat: list bit 0) and (as a bonus feat:
/// bit 1), by the first record of the feat.
pub fn class_feat_lists<W: LevelTables + ?Sized>(w: &W, c: W::Class, id: u16) -> (bool, bool) {
    match (0..w.class_feat_count(c)).map(|i| w.class_feat(c, i)).find(|r| r.feat == id) {
        Some(r) => (r.list & 1 != 0, r.list & 2 != 0),
        None => (false, false),
    }
}

/// CSWSpell::: the spell's level for a class (0xff for the non-Jedi
/// classes 0-2, 9, 10; Inate for anything past 0x10).
pub fn spell_level_for_class<W: LevelTables + ?Sized>(w: &W, sp: W::Spell, class: u8) -> u8 {
    let i = match class {
        0..=2 | 9 | 10 => return 0xff,
        3 => 0,
        4 => 1,
        5 => 2,
        0xb => 4,
        0xc => 5,
        0xd => 6,
        0xe => 7,
        0xf => 8,
        0x10 => 9,
        _ => 3,
    };
    w.spell_class_level(sp, i)
}

/// : the last slot's class (0xff when there is none).
fn last_class<W: CreatureStats + ?Sized>(w: &W, s: W::Stats) -> u8 {
    slot_class(w, s, w.class_count(s).wrapping_sub(1))
}

/// : the regular and bonus feats the last class gives at its next level (featgain's
/// _REG and _BON; 0 past level 50).
pub fn feat_gains<W: LevelTables + ?Sized>(w: &W, s: W::Stats) -> Answer<(u8, u8)> {
    let class = w.class(last_class(w, s))?.need()?;
    let next = class_level(w, s, w.class_count(s).wrapping_sub(1), false).wrapping_add(1);
    if (next as i32 - 1) < 0x32 { Ok((w.class_feat_gain(class, false, next), w.class_feat_gain(class, true, next))) } else { Ok((0, 0)) }
}

/// : the powers a Jedi class slot gains at its level (the next one
/// when `next`):, 0 for none or another class.
pub fn powers_gained<W: LevelUp + ?Sized>(w: &W, s: W::Stats, slot: u8, next: bool) -> Answer<u8> {
    let class = slot_class(w, s, slot);
    let Some(def) = w.class(class)? else { return Ok(0) };
    if !is_jedi(class as i32) {
        return Ok(0);
    }
    let mut at = class_level(w, s, slot, false);
    if next {
        at = at.wrapping_add(1);
    }
    let v = class_spells_per_day(w, def, at);
    Ok(if v == 0xff { 0 } else { v })
}

/// : a feat that makes the skill a class skill is had (0 0xb8, 1 0xb9, 2
/// 0xbc, 3 0xb7, 5 0xba, 6 0xbb, 7 0xbd).
pub fn skill_feat<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, skill: u16) -> bool {
    let f = match skill {
        0 => 0xb8,
        1 => 0xb9,
        2 => 0xbc,
        3 => 0xb7,
        5 => 0xba,
        6 => 0xbb,
        7 => 0xbd,
        _ => return false,
    };
    stats::has_feat(w, s, f)
}

// --- the automatic level up's tests ---------------------------------------------------------------

/// : had (in either feat list) or in `pending`; never for 0xffff.
fn had_or_pending<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, id: u16, pending: &[u16]) -> bool {
    id != 0xffff && (stats::list_contains(w, s, FeatList::Feats, id) || stats::list_contains(w, s, FeatList::BonusFeats, id) || pending.contains(&id))
}

/// : both PrereqFeats had or pending, and one of the OrReqFeats if
/// any is listed.
fn prerequisites_met<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, f: &FeatRules, pending: &[u16]) -> bool {
    for p in f.prereqs {
        if p != 0xffff && !had_or_pending(w, s, p, pending) {
            return false;
        }
    }
    let mut listed = false;
    for p in f.or_prereqs {
        if p != 0xffff {
            listed = true;
            if had_or_pending(w, s, p, pending) {
                return true;
            }
        }
    }
    !listed
}

/// : the last class grants it no later than the level (the
/// next one when `next`), MinSpellLvl (never set), the base attack bonus and the base STR
/// DEX, INT and WIS minimums, the prerequisites, and REQSKILL usable.
pub fn feat_requirements_met<W: LevelUp + ?Sized>(w: &W, s: W::Stats, id: u16, pending: &[u16], next: bool) -> Answer<bool> {
    let mut at = level(w, s, false)? as u32;
    if next {
        at += 1;
    }
    let Some(f) = feat(w, id)? else { return Ok(false) };
    let rules = w.feat_rules(f);
    let class = w.class(last_class(w, s))?.need()?;
    let granted = class_granted_level(w, class, id);
    if granted != 0xff && granted as u32 > at {
        return Ok(false);
    }
    if rules.min_spell_level != 0 {
        // over the Jedi slots: the loader always stores 0, so the game never gets
        // here.
        return Err(Left);
    }
    if (base_attack_bonus(w, s)? as i32) < rules.min_attack as i32 {
        return Ok(false);
    }
    let [str_, dex, int, wis] = rules.min_abilities;
    if w.ability_base(s, Ability::Str) < str_ || w.ability_base(s, Ability::Dex) < dex || w.ability_base(s, Ability::Int) < int || w.ability_base(s, Ability::Wis) < wis {
        return Ok(false);
    }
    if !prerequisites_met(w, s, &rules, pending) {
        return Ok(false);
    }
    if rules.req_skill != 0xffff && !creature::can_use_skill(w, s, rules.req_skill as u8)? {
        return Ok(false);
    }
    Ok(true)
}

/// : selectable by the last class as a regular feat, as a bonus feat (both
/// false for an undefined feat or a class the table doesn't have).
fn feat_lists<W: LevelUp + ?Sized>(w: &W, s: W::Stats, id: u16) -> Answer<(bool, bool)> {
    if feat(w, id)?.is_none() {
        return Ok((false, false));
    }
    match w.class(last_class(w, s))? {
        Some(c) => Ok(class_feat_lists(w, c, id)),
        None => Ok((false, false)),
    }
}

/// : whether the automatic level up can take
/// the feat with `regular` and `bonus` picks left, `pending` the feats it picked already
/// (each spending a pick first: regular-only ones from the regular picks, bonus-only ones from
/// the bonus picks while there are any, the rest from either). Never 0xcf or 0xee; Bao-Dur and
/// Kreia never take a feat their column bars (0xff); not one the stats' feats hold (the first
/// list) or `pending` does.
pub fn feat_eligible<W: LevelUp + ?Sized>(w: &W, s: W::Stats, id: u16, regular: u8, bonus: u8, pending: &[u16], next: bool) -> Answer<bool> {
    if id == 0xcf || id == 0xee {
        return Ok(false);
    }
    let Some(f) = feat(w, id)? else { return Ok(false) };
    if regular == 0 && bonus == 0 {
        return Ok(false);
    }
    let c = creature_of(w, s)?;
    let rules = w.feat_rules(f);
    if w.tag_is(c, TAG_BAODUR) && rules.npcs[1] == 0xff {
        return Ok(false);
    }
    if w.tag_is(c, TAG_KREIA) && rules.npcs[6] == 0xff {
        return Ok(false);
    }
    // over the first list (its count's low word).
    let len = (w.feat_list_len(s, FeatList::Feats) as u32 & 0xffff) as usize;
    if (0..len).any(|i| w.feat_list_at(s, FeatList::Feats, i) == id) {
        return Ok(false);
    }
    if pending.contains(&id) {
        return Ok(false);
    }
    if !feat_requirements_met(w, s, id, pending, next)? {
        return Ok(false);
    }
    let (r, b) = feat_lists(w, s, id)?;
    if !r && !b {
        return Ok(false);
    }
    let (mut reg, mut bon) = (regular, bonus);
    let mut taken = vec![false; pending.len()];
    for (i, &p) in pending.iter().enumerate() {
        let (pr, pb) = feat_lists(w, s, p)?;
        if pr && !pb {
            if reg == 0 {
                return Ok(false);
            }
            taken[i] = true;
            reg -= 1;
        }
        if !pr && pb && bon != 0 {
            taken[i] = true;
            bon -= 1;
        }
    }
    let mut placed = false;
    if r && !b {
        if reg == 0 {
            return Ok(false);
        }
        reg -= 1;
        placed = true;
    }
    if !r && b {
        if bon == 0 {
            return Ok(false);
        }
        bon -= 1;
        placed = true;
    }
    for &done in &taken {
        if !done {
            if reg == 0 {
                if bon == 0 {
                    return Ok(false);
                }
                bon -= 1;
            } else {
                reg -= 1;
            }
        }
    }
    // Unplaced with no regular pick left, it takes a bonus pick (none left: refused).
    Ok(placed || reg != 0 || bon != 0)
}

/// : each prerequisite ( list, then, each
/// ended by -1) known and payable (HasSpell(0, id, 1)) or in `pending`; then the spell's level
/// for the last class no more than the level (the next one when `next`).
fn power_prerequisites_met<W: LevelUp + ?Sized>(w: &W, s: W::Stats, sp: W::Spell, pending: &[i32], next: bool) -> Answer<bool> {
    for base in [0x180u16, 0x16c] {
        let mut i = 0u16;
        loop {
            let id = w.spell_dword(sp, base + 4 * i)?;
            if id == -1 {
                break;
            }
            if !has_spell(w, s, 0, id, false)? && !pending.contains(&id) {
                return Ok(false);
            }
            i += 1;
            if i > 16 {
                return Err(Left);
            }
        }
    }
    let at = level(w, s, false)? as u32 + next as u32;
    let needed = spell_level_for_class(w, sp, last_class(w, s));
    Ok(needed as u32 <= at)
}

/// : a spell of UserType 1 or 5 the last class has a
/// level for, with picks left (`left`, counting `pending`'s), not known (HasSpell(0, spell, 0))
/// nor pending, its prerequisites met.
pub fn power_eligible<W: LevelUp + ?Sized>(w: &W, s: W::Stats, spell: i32, left: u8, pending: &[i32], next: bool) -> Answer<bool> {
    let Some(sp) = w.spell(spell) else { return Ok(false) };
    let user = w.spell_user_type(sp);
    if user != 1 && user != 5 {
        return Ok(false);
    }
    if spell_level_for_class(w, sp, last_class(w, s)) == 0xff {
        return Ok(false);
    }
    if left == 0 {
        return Ok(false);
    }
    if spell_known(w, s, 0, spell) {
        return Ok(false);
    }
    if pending.contains(&spell) {
        return Ok(false);
    }
    if !power_prerequisites_met(w, s, sp, pending, next)? {
        return Ok(false);
    }
    Ok(left as i32 > pending.len() as i32)
}

// --- the automatic level up -------------------------------------------------------------------------

/// The automatic forms and powers a Jedi class slot gets at a level:
/// the base classes by the Jedi level (11-14), the prestige classes by the last slot's class
/// level.
fn automatic_power(class: u8, jedi_level: u32, class_level: u8) -> i32 {
    match class {
        3 => match jedi_level {
            11 => 0x102,
            12 => 0x103,
            13 => 0x104,
            14 => 0x109,
            _ => -1,
        },
        4 => match jedi_level {
            11 => 0x102,
            12 => 0x109,
            13 => 0x103,
            14 => 0x104,
            _ => -1,
        },
        5 => match jedi_level {
            11 => 0x102,
            12 => 0x104,
            13 => 0x109,
            14 => 0x103,
            _ => -1,
        },
        0xc => match class_level {
            1 => 0xa7,
            5 => 0xa8,
            9 => 0xa9,
            13 => 0xaa,
            17 => 0xab,
            _ => -1,
        },
        0xd | 0x10 => match class_level {
            1 => 0x9c,
            7 => 0x9d,
            13 => 0x9e,
            _ => -1,
        },
        0xe => match class_level {
            1 => 0xa4,
            5 => 0xa5,
            9 => 0xa6,
            _ => -1,
        },
        0xf => match class_level {
            1 => 0x90,
            5 => 0x91,
            9 => 0x92,
            13 => 0x93,
            17 => 0x94,
            _ => -1,
        },
        _ => -1,
    }
}

/// What one pass of the automatic level up chose (the record it applied, and whether
/// took it), for the caller's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoLevel {
    pub record: LevelStats,
    pub granted: Vec<u16>,
    pub taken: bool,
}

/// - the class, the ability on every 4th level (PrimaryAbil), the hit die and Force die
/// - the skill points (those left plus SkillPointBase and the base INT's modifier, at least 1
/// times 4 at level 1) spent on the class's recommended skills in order, each up to the
/// next level plus 3 (halved for a cross-class skill) less its base rank, a class skill a
/// point a rank, another two; NPCs (anyone but the player playing itself) only on skills an
/// NPC can use (NPCCanUse) and, for a droid, a droid can (DroidCanUse; G0T0's Stealth is
/// exempt); the rest kept
/// - the feats the class grants at the new class level added to the stats at once (the Jedi
/// feats 0xd4-0xdb at the Jedi level; Bao-Dur's and Kreia's barred ones not), and the party
/// members' own columns by tag
/// - the class's recommended feats the level's regular and bonus picks allow (MinCharLevel
/// up to the new level), into the record
/// - for a SpellCaster class, the automatic forms and powers of each Jedi slot, then the
/// class's recommended powers by alignment (Dark_Recom at 40 or below) the level's power
/// gain allows.
pub fn auto_level_up<W: LevelUp + ?Sized>(w: &mut W, s: W::Stats, notify: bool) -> Answer<Vec<AutoLevel>> {
    let c = creature_of(w, s)?;
    if w.class_count(s) == 0 {
        return Ok(Vec::new());
    }
    let last_slot = w.class_count(s).wrapping_sub(1);
    let class_id = slot_class(w, s, last_slot);
    let class = w.class(class_id)?.need()?;
    let skill_count = w.skill_count()?;
    let mut done = Vec::new();
    let mut passes = 0;
    loop {
        if !can_level_up(w, s)? {
            break;
        }
        let at = level(w, s, false)?;
        if w.experience(s) < w.experience_for_level(at)? {
            break;
        }
        passes += 1;
        if passes > AUTO_LEVEL_CAP {
            break;
        }
        // empties its pending lists at every level.
        let mut pending_feats: Vec<u16> = Vec::new();
        let mut pending_powers: Vec<i32> = Vec::new();
        let next_class_level = class_level(w, s, last_slot, false).wrapping_add(1);
        let next_level = level(w, s, false)?.wrapping_add(1);
        let mut record = LevelStats::new(skill_count);
        record.class = class_id;
        if next_level % 4 == 0 {
            record.ability = w.class_primary_ability(class);
        }
        record.hit_die = w.class_hit_die(class);
        record.force_die = w.class_force_die(class);

        // The skills.
        let mut points = w.skill_points(s) as i32;
        let per = w.class_skill_point_base(class) as i32 + stat_modifier(w.ability_base(s, Ability::Int));
        let per = if per < 2 { 1 } else { per };
        points += if next_level == 1 { per * 4 } else { per };
        let player_self = w.is_pc(s) != 0 && w.played_npc()? == -1;
        let mut n = 1i32;
        while points > 0 && n <= skill_count as i32 {
            let skill = recommended_skill(w, class, n);
            n += 1;
            if skill == -1 {
                continue;
            }
            let id = (skill as u32 & 0xffff) as u16;
            let Some(flags) = w.skill_flags(id)? else { continue };
            if flags >> 3 & 1 == 0 && !class_can_use_skill(w, class, id)? {
                continue;
            }
            let mut cap = next_level.wrapping_add(3);
            let class_skill = is_class_skill(w, class, id)? != 0 || skill_feat(w, s, id);
            if !class_skill {
                cap /= 2;
            }
            let rank = skill_rank(w, s, skill as u8, None, true)? as i8;
            let mut change = cap as i32 - rank as i32;
            if !player_self {
                let g0t0 = skill == 2 && w.tag_is(c, TAG_G0T0);
                // NPCCanUse, and for a droid DroidCanUse (G0T0's Stealth exempt).
                if flags >> 4 & 1 == 0 || (w.race(s) == 5 && flags >> 5 & 1 == 0 && !g0t0) {
                    change = 0;
                }
            }
            if change > 0 {
                let take = if class_skill {
                    let t = (change.min(points) as u32 & 0xff) as i32;
                    points -= t;
                    t
                } else {
                    let t = (change.min(points / 2) as u32 & 0xff) as i32;
                    points -= t * 2;
                    t
                };
                record.set_skill_change(id, take as i8);
            }
        }
        record.skill_points = points as u16;

        // The Jedi level (the last slot counted at its next level).
        let count = w.class_count(s);
        let mut jedi = 0u32;
        for i in 0..count {
            if is_jedi(slot_class(w, s, i) as i32) {
                let l = class_level(w, s, i, false) as u32;
                jedi += if i == count.wrapping_sub(1) { l + 1 } else { l };
            }
        }

        // The granted feats, straight onto the stats.
        let mut granted = Vec::new();
        for id in 0..w.feat_count()? {
            match class_grants(w, class, id) {
                Some(at) if (0xd4..=0xdb).contains(&id) => {
                    if is_jedi(last_class(w, s) as i32) && at as u32 == jedi {
                        add_feat(w, s, id)?;
                        granted.push(id);
                    }
                }
                Some(at) => {
                    if at == next_class_level {
                        let f = feat(w, id)?;
                        let barred = |w: &W, tag: &[u8], col: usize| w.tag_is(c, tag) && f.is_some_and(|f| w.feat_rules(f).npcs[col] == 0xff);
                        if !barred(w, TAG_BAODUR, 1) && !barred(w, TAG_KREIA, 6) {
                            add_feat(w, s, id)?;
                            granted.push(id);
                        }
                    }
                }
                None => {
                    let col = [TAG_HANDMAIDEN, TAG_BAODUR, TAG_HANHARR, TAG_HK47, TAG_G0T0, TAG_ATTON].iter().position(|t| w.tag_is(c, t));
                    if let Some(col) = col
                        && let Some(f) = feat(w, id)?
                    {
                        let v = w.feat_rules(f).npcs[col];
                        if v != 0 && v == next_level {
                            add_feat(w, s, id)?;
                            granted.push(id);
                        }
                    }
                }
            }
        }

        // The recommended feats.
        let (reg, bon) = feat_gains(w, s)?;
        let mut left = reg as i32 + bon as i32;
        let total = w.feat_count()? as i32;
        let mut n = 1i32;
        while left > 0 && n <= total {
            let id = recommended_feat(w, class, n);
            n += 1;
            let Some(f) = feat(w, id)? else { continue };
            if w.feat_rules(f).min_level > next_level {
                continue;
            }
            if feat_eligible(w, s, id, reg, bon, &pending_feats, true)? {
                record.add_feat(id);
                pending_feats.push(id);
                left -= 1;
            }
        }

        // The powers.
        if w.class_spell_caster(class) != 0 {
            let mut left = powers_gained(w, s, last_slot, true)? as i32;
            let total = w.spell_count()? as i32;
            let mut picks = left as u32;
            for i in 0..w.class_count(s) {
                let p = automatic_power(slot_class(w, s, i), jedi, next_class_level);
                if p != -1 {
                    record.known.push(p);
                    pending_powers.push(p);
                    picks += 1;
                }
            }
            let mut n = 1i32;
            while left > 0 && n <= total {
                let alignment = w.alignment(s);
                let light = alignment > 0x28;
                let p = recommended_power(w, class, light, n);
                n += 1;
                if power_eligible(w, s, p as i32, picks as u8, &pending_powers, true)? {
                    record.known.push(p as i32);
                    pending_powers.push(p as i32);
                    left -= 1;
                }
            }
        }

        let taken = level_up(w, s, &record)?;
        done.push(AutoLevel { record, granted, taken });
        if !taken {
            break;
        }
    }
    refresh_party_npcs(w, c)?;
    if notify {
        let id = w.creature_id(c);
        let at = level(w, s, false)?;
        w.notify_client_level(id, at);
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockLevelWorld {
        align: i16,
        class_count: u8,
        classes: [(u8, u8); 3],
        xp: u32,
        undivided_unlocked: bool,
        base_abilities: [u8; 6],
        ability_mods: [i8; 6],
        max_hp: i16,
        cur_hp: i16,
        base_fp: i16,
        cur_fp: i16,
        skill_points: u16,
        level_records: Vec<LevelStats>,
    }

    impl MockLevelWorld {
        fn new(cur_level: u8, align: i16, undivided_unlocked: bool) -> Self {
            let mut base_rec = LevelStats::new(8);
            base_rec.class = 4;
            base_rec.hit_die = 6;
            base_rec.force_die = 10;
            Self {
                align,
                class_count: 1,
                classes: [(4, cur_level), (0xff, 0), (0xff, 0)],
                xp: 500_000,
                undivided_unlocked,
                base_abilities: [10; 6],
                ability_mods: [0; 6],
                max_hp: 100,
                cur_hp: 100,
                base_fp: 100,
                cur_fp: 100,
                skill_points: 0,
                level_records: vec![base_rec; cur_level as usize],
            }
        }
    }

    impl Handles for MockLevelWorld {
        type Stats = u32;
        type Creature = u32;
        type Object = u32;
        type Item = u32;
        type Inventory = u32;
        type BaseItem = u32;
        type Class = u8;
        type Spell = i32;
        type Feat = u16;
        type Effect = u32;
        type Round = u32;
        type Attack = u32;
        type Property = u32;
        type LevelRecord = usize;
        type Visible = u32;
        type Placeable = u32;
    }

    impl Tables for MockLevelWorld {
        fn rules(&self) -> Answer<()> { Ok(()) }
        fn feat_count(&self) -> Answer<u16> { Ok(0) }
        fn feat_entry(&self, id: u16) -> u16 { id }
        fn feat_defined(&self, _feat: u16) -> bool { false }
        fn feat_uses_per_day(&self, _feat: u16) -> u8 { 0 }
        fn race_count(&self) -> Answer<u8> { Ok(8) }
        fn skill_count(&self) -> Answer<u8> { Ok(8) }
        fn class(&self, id: u8) -> Answer<Option<u8>> { Ok((id <= 0x10).then_some(id)) }
        fn race_adjustment(&self, _race: u16, _ability: Ability) -> Answer<i8> { Ok(0) }
        fn skill_key_ability(&self, _skill: u16) -> Answer<Option<i32>> { Ok(Some(0)) }
        fn skill_flags(&self, _skill: u16) -> Answer<Option<u32>> { Ok(Some(0x1f)) }
        fn spell(&self, _id: i32) -> Option<i32> { None }
        fn spell_force_cost(&self, _spell: i32) -> u8 { 0 }
        fn spell_side(&self, _spell: i32) -> i8 { 0 }
        fn spell_user_type(&self, _spell: i32) -> u8 { 0 }
        fn force_adjust(&self, _row: i32, _light: bool) -> Answer<f32> { Ok(1.0) }
        fn experience_for_level(&self, level: u8) -> Answer<u32> {
            let n = level as u32 + 1;
            Ok(n * n.saturating_sub(1) * 500)
        }
        fn difficulty_option(&self, _option: u32, _level: u32) -> Answer<u8> { Ok(0) }
        fn autobalance(&self, _set: u8, _column: &[u8]) -> Answer<f32> { Ok(1.0) }
        fn class_table_byte(&self, _class: u8, _table: ClassTable, _level: u8) -> u8 { 0 }
        fn class_natural_ac(&self, _class: u8, _level: u8) -> Option<i8> { None }
        fn class_skill_count(&self, _class: u8) -> u16 { 0 }
        fn class_skill(&self, _class: u8, _i: u16) -> u16 { 0 }
        fn class_skill_value(&self, _class: u8, _i: u16) -> u32 { 0 }
    }

    impl CreatureStats for MockLevelWorld {
        fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
        fn is_pc(&self, _s: u32) -> i32 { 1 }
        fn experience(&self, _s: u32) -> u32 { self.xp }
        fn class_count(&self, _s: u32) -> u8 { self.class_count }
        fn slot_class(&self, _s: u32, slot: u8) -> u8 { self.classes[slot as usize].0 }
        fn slot_level(&self, _s: u32, slot: u8) -> u8 { self.classes[slot as usize].1 }
        fn slot_drained(&self, _s: u32, _slot: u8) -> u8 { 0 }
        fn known_count(&self, _s: u32, _slot: u8, _kind: u8) -> u16 { 0 }
        fn known(&self, _s: u32, _slot: u8, _kind: u8, _i: u16) -> i32 { -1 }
        fn race(&self, _s: u32) -> u16 { 6 }
        fn ability_base(&self, _s: u32, ability: Ability) -> u8 { self.base_abilities[ability.index() as usize] }
        fn ability_modifier(&self, _s: u32, ability: Ability) -> i8 { self.ability_mods[ability.index() as usize] }
        fn ac_part(&self, _s: u32, _part: AcPart) -> i8 { 0 }
        fn fixed_attack_bonus(&self, _s: u32) -> u8 { 0 }
        fn flat_damage_bonus(&self, _s: u32) -> i8 { -1 }
        fn combat_info_byte(&self, _s: u32, _i: u8) -> u8 { 0 }
        fn base_max_force_points(&self, _s: u32) -> i16 { self.base_fp }
        fn force_points(&self, _s: u32) -> i16 { self.cur_fp }
        fn force_points_bonus(&self, _s: u32) -> u16 { 0 }
        fn first_effect(&self, _s: u32, _group: EffectGroup) -> u16 { 0 }
        fn spell_like_count(&self, _s: u32) -> Option<i32> { Some(0) }
        fn spell_like(&self, _s: u32, _i: usize) -> SpellLike { SpellLike { spell: -1, ready: 0, uses: 0 } }
        fn has_skill_ranks(&self, _s: u32) -> bool { true }
        fn skill_rank(&self, _s: u32, _skill: u8) -> i8 { 0 }
        fn armor_check_penalty(&self, _s: u32, _i: u8) -> i8 { 0 }
        fn alignment(&self, _s: u32) -> i16 { self.align }
        fn save_bonus(&self, _s: u32, _save: Save) -> i8 { 0 }
        fn feat_list_len(&self, _s: u32, _list: FeatList) -> i32 { 0 }
        fn feat_list_at(&self, _s: u32, _list: FeatList, _i: usize) -> u16 { 0 }
        fn feat_use_count(&self, _s: u32) -> i32 { 0 }
        fn feat_use_feat(&self, _s: u32, _i: usize) -> u16 { 0 }
        fn feat_use_used(&self, _s: u32, _i: usize) -> u8 { 0 }
        fn level_record_count(&self, _s: u32) -> i32 { self.level_records.len() as i32 }
        fn level_record(&self, _s: u32, i: usize) -> Option<usize> { (i < self.level_records.len()).then_some(i) }
        fn level_record_hit_points(&self, r: usize) -> u8 { self.level_records[r].hit_die }
        fn level_record_force_points(&self, r: usize) -> u8 { self.level_records[r].force_die }
    }

    impl Creatures for MockLevelWorld {
        fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
        fn creature_id(&self, c: u32) -> u32 { c }
        fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
        fn position(&self, _c: u32) -> [f32; 3] { [0.0; 3] }
        fn base_max_hit_points(&self, _c: u32) -> i16 { self.max_hp }
        fn current_hit_points(&self, _c: u32) -> Answer<i16> { Ok(self.cur_hp) }
        fn dead(&self, _c: u32) -> Answer<bool> { Ok(false) }
        fn own_max_hit_points(&self, _c: u32) -> bool { true }
        fn effect_count(&self, _c: u32) -> i32 { 0 }
        fn effect(&self, _c: u32, _i: usize) -> u32 { 0 }
        fn multiplier_set(&self, _c: u32) -> u8 { 0 }
        fn level_at_spawn(&self, _c: u32) -> u8 { 0 }
        fn stance(&self, _c: u32) -> u8 { 0 }
        fn size(&self, _c: u32) -> i32 { 3 }
        fn attack_target(&self, _c: u32) -> u32 { INVALID }
        fn attempted_attack_target(&self, _c: u32) -> u32 { INVALID }
        fn sight_and_armor_flags(&self, _c: u32) -> u8 { 0 }
        fn held_state(&self, _c: u32) -> u8 { 0 }
        fn visible_entry(&self, _c: u32, _id: u32) -> Answer<Option<u32>> { Ok(None) }
        fn visible_seen(&self, _v: u32) -> bool { false }
        fn combat_round(&self, _c: u32) -> Option<u32> { None }
        fn dying(&self, _c: u32) -> i32 { 0 }
        fn state_flag(&self, _c: u32) -> u8 { 0 }
        fn active_form(&self, _c: u32) -> i32 { -1 }
        fn inventory(&self, _c: u32) -> Option<u32> { None }
        fn party_member(&self, _c: u32) -> i32 { 1 }
        fn force_points_bonus_max(&self, _c: u32) -> i32 { 0 }
        fn conversation(&self, _c: u32) -> u32 { INVALID }
        fn area_has_alignment_zones(&self, _c: u32) -> Answer<bool> { Ok(false) }
        fn object_creature(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
        fn effect_type(&self, _e: u32) -> u16 { 0 }
        fn effect_creator(&self, _e: u32) -> u32 { INVALID }
        fn effect_spell(&self, _e: u32) -> i32 { -1 }
        fn effect_int(&self, _e: u32, _n: usize) -> i32 { 0 }
    }

    impl Items for MockLevelWorld {
        fn item_in_slot(&self, _inv: u32, _slot: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base(&self, _item: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base_type(&self, _item: u32) -> i32 { 0 }
        fn item_id(&self, _item: u32) -> u32 { 0 }
        fn item_dex_bonus(&self, _item: u32) -> i32 { 0 }
        fn item_special(&self, _item: u32, _which: u8) -> i32 { 0 }
        fn item_upgrades(&self, _item: u32) -> u32 { 0 }
        fn property_count(&self, _item: u32, _list: u8) -> i32 { 0 }
        fn property(&self, _item: u32, _list: u8, _i: usize) -> u32 { 0 }
        fn property_type(&self, _p: u32) -> u16 { 0 }
        fn property_subtype(&self, _p: u32) -> u16 { 0 }
        fn property_value(&self, _p: u32) -> u16 { 0 }
        fn property_upgrade_slot(&self, _p: u32) -> u8 { 0xff }
        fn base_field(&self, _b: u32, _field: BaseItemField) -> u32 { 0 }
    }

    impl CombatRounds for MockLevelWorld {
        fn round_creature(&self, _r: u32) -> Option<u32> { None }
        fn round_field(&self, _r: u32, _field: RoundField) -> u32 { 0 }
        fn attack(&self, _r: u32, _i: u8) -> u32 { 0 }
        fn attack_kind(&self, _a: u32) -> u8 { 0 }
        fn attack_ranged(&self, _a: u32) -> i32 { 0 }
        fn attack_special(&self, _a: u32) -> u16 { 0 }
        fn note(&self, _a: u32, _note: Note) -> u8 { 0 }
        fn set_note(&mut self, _a: u32, _note: Note, _value: u32) {}
        fn set_offhand_attacks(&mut self, _r: u32, _value: u32) {}
    }

    impl Server for MockLevelWorld {
        fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok((id == 1).then_some(1)) }
        fn item_by_id(&self, _id: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_by_id(&self, _id: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_skill_bonus(&self, _p: u32) -> i32 { 0 }
        fn pc_level(&self) -> Answer<i32> { Ok(15) }
        fn played_npc(&self) -> Answer<i32> { Ok(-1) }
        fn party_count(&self) -> Answer<i32> { Ok(0) }
        fn party_member_npc(&self, _i: usize) -> u32 { 0 }
        fn npc_available(&self, _npc: u32) -> u32 { 0 }
        fn npc_object(&self, _npc: u32) -> u32 { INVALID }
        fn client_party_count(&self) -> Answer<i32> { Ok(1) }
        fn client_party_id(&self, _i: usize) -> u32 { 1 }
        fn client_party_creature(&self, _i: usize) -> Answer<u32> { Ok(1) }
        fn max_level(&self) -> Answer<i32> { Ok(50) }
        fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
        fn combat_debug_log(&self) -> bool { false }
        fn skill_achievement_unlocked(&self) -> bool { false }
        fn rand_seed(&self) -> Answer<u32> { Ok(1) }
        fn set_rand_seed(&mut self, _seed: u32) {}
    }

    impl Effects for MockLevelWorld {
        fn effect_id(&self, _e: u32) -> u64 { 0 }
        fn effect_subtype(&self, _e: u32) -> u16 { 0 }
        fn effect_duration(&self, _e: u32) -> u32 { 0 }
        fn effect_with_id(&self, _e: u32) -> u32 { 0 }
        fn effect_integer(&self, _e: u32, _i: usize) -> Answer<i32> { Ok(0) }
        fn set_effect_integer(&mut self, _e: u32, _i: usize, _value: i32) {}
        fn set_effect_flag_88(&mut self, _e: u32, _value: u32) {}
        fn effect_expiry(&self, _e: u32) -> [u32; 2] { [0, 0] }
        fn set_effect_expiry(&mut self, _e: u32, _expiry: [u32; 2]) {}
        fn object_of(&self, c: u32) -> u32 { c }
        fn object_id(&self, o: u32) -> u32 { o }
        fn object_plot(&self, _o: u32) -> i32 { 0 }
        fn object_is_creature(&self, _o: u32) -> bool { true }
        fn object_effects(&self, _o: u32) -> Answer<Vec<u32>> { Ok(Vec::new()) }
        fn object_flag_214(&self, _o: u32) -> u32 { 0 }
        fn only_visuals(&self, _o: u32) -> u32 { 0 }
        fn set_only_visuals(&mut self, _o: u32, _value: u32) {}
        fn damage_immunities_native(&self, _o: u32) -> bool { false }
        fn damage_immunity_by_flags_native(&self, _o: u32) -> bool { false }
        fn damage_immunity_raw(&self, _o: u32, _bit: u8) -> i8 { 0 }
        fn set_damage_immunity_raw(&mut self, _o: u32, _bit: u8, _value: u8) {}
        fn creature_effect_field(&self, _c: u32, _f: CreatureEffectField) -> u32 { 0 }
        fn set_creature_effect_field(&mut self, _c: u32, _f: CreatureEffectField, _value: u32) {}
        fn poison_effect(&self, _c: u32) -> u64 { 0 }
        fn set_poison_effect(&mut self, _c: u32, _id: u64) {}
        fn send_feedback(&mut self, _c: u32, _message: u32) {}
        fn current_hit_points_alone(&self, _c: u32) -> Answer<i16> { Ok(self.cur_hp) }
        fn min_one_hp(&self, _o: u32) -> u32 { 0 }
        fn set_current_hit_points_field(&mut self, _o: u32, value: i32) { self.cur_hp = value as i16; }
        fn set_ac_part(&mut self, _s: u32, _part: AcPart, _value: i8) {}
        fn set_ability_modifier(&mut self, _s: u32, ability: Ability, modifier: i8) {
            self.ability_mods[ability.index() as usize] = modifier;
        }
        fn stats_effect_field(&self, _s: u32, _f: StatsEffectField) -> u32 { 0 }
        fn set_stats_effect_field(&mut self, _s: u32, _f: StatsEffectField, _value: u32) {}
        fn set_force_points(&mut self, _s: u32, value: i16) { self.cur_fp = value; }
        fn set_force_points_bonus(&mut self, _s: u32, _value: u16) {}
        fn effect_start(&self, _s: u32, _kind: u16) -> u16 { 0 }
        fn set_effect_start(&mut self, _s: u32, _kind: u16, _index: u16) {}
        fn slot_spell_uses(&self, _s: u32, _slot: u8) -> u8 { 0 }
        fn set_slot_spell_uses(&mut self, _s: u32, _slot: u8, _value: u8) {}
        fn slot_spell_slots(&self, _s: u32, _slot: u8) -> u8 { 0 }
        fn set_slot_spell_slots(&mut self, _s: u32, _slot: u8, _value: u8) {}
        fn race_entry_missing(&self, _race: u16) -> Answer<bool> { Ok(false) }
        fn float_math_exact(&self) -> bool { false }
    }

    impl EffectLists for MockLevelWorld {
        fn on_effect_applied(&mut self, _o: u32, _e: u32, _loading: u32) -> Answer<u32> { Ok(0) }
        fn on_effect_removed(&mut self, _o: u32, _e: u32) -> Answer<u32> { Ok(1) }
        fn world_time(&self) -> Answer<(u32, u32)> { Ok((0, 0)) }
        fn expiry_after(&self, _now: (u32, u32), _duration: u32) -> Answer<[u32; 2]> { Ok([0, 0]) }
        fn list_insert(&mut self, _o: u32, _e: u32, _at: i32) -> Answer<()> { Ok(()) }
        fn list_remove_at(&mut self, _o: u32, _at: i32) -> Answer<()> { Ok(()) }
        fn destroy_effect(&mut self, _e: u32) -> Answer<()> { Ok(()) }
        fn update_effect_ptrs(&mut self, _o: u32) -> Answer<()> { Ok(()) }
        fn update_attributes(&mut self, _o: u32, _e: u32) -> Answer<()> { Ok(()) }
        fn object_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok((id == 1).then_some(1)) }
        fn as_sws_object(&self, o: u32) -> Answer<Option<u32>> { Ok(Some(o)) }
        fn add_effect_target(&mut self, _creator: u32, _target: u32) -> Answer<()> { Ok(()) }
        fn release_effect_target(&mut self, _creator: u32, _target: u32) -> Answer<()> { Ok(()) }
        fn remove_effect_by_id_nested(&mut self, _o: u32, _id: u64) -> Answer<u32> { Ok(0) }
        fn remove_effect_nested(&mut self, _o: u32, _e: u32) -> Answer<()> { Ok(()) }
        fn schedule_death(&mut self, _c: u32, _creator: u32) -> Answer<()> { Ok(()) }
    }

    impl LevelTables for MockLevelWorld {
        fn class_hit_die(&self, c: u8) -> u8 {
            match c {
                0xb | 0xe => 10,
                0xc | 0xf => 6,
                _ => 8,
            }
        }
        fn class_force_die(&self, c: u8) -> u8 {
            match c {
                0xb | 0xe => 6,
                0xc | 0xf => 10,
                _ => 8,
            }
        }
        fn class_skill_point_base(&self, _c: u8) -> u8 { 2 }
        fn class_primary_ability(&self, _c: u8) -> u8 { 4 }
        fn class_spell_caster(&self, _c: u8) -> u32 { 0 }
        fn class_feat_gain(&self, _c: u8, _bonus: bool, _i: u8) -> u8 { 0 }
        fn class_feat_count(&self, _c: u8) -> u16 { 0 }
        fn class_feat(&self, _c: u8, _i: u16) -> ClassFeat { ClassFeat::default() }
        fn class_skill_recommended(&self, _c: u8, _i: u16) -> i32 { 0 }
        fn class_spell_count(&self, _c: u8) -> u16 { 0 }
        fn class_spell(&self, _c: u8, _i: u16) -> ClassSpell { ClassSpell::default() }
        fn feat_rules(&self, _f: u16) -> FeatRules { FeatRules::default() }
        fn spell_count(&self) -> Answer<u32> { Ok(0) }
        fn spell_class_level(&self, _sp: i32, _i: u8) -> u8 { 0xff }
        fn spell_dword(&self, _sp: i32, _offset: u16) -> Answer<i32> { Ok(-1) }
    }

    impl LevelUp for MockLevelWorld {
        fn skill_points(&self, _s: u32) -> u16 { self.skill_points }
        fn tag_is(&self, _c: u32, _tag: &[u8]) -> bool { false }
        fn player_made(&self, _c: u32) -> i32 { 1 }
        fn level_record_data(&self, r: usize) -> LevelStats { self.level_records[r].clone() }
        fn module_id(&self) -> Option<u32> { None }
        fn party_npc_object(&self, _npc: i32) -> u32 { INVALID }
        fn undivided_prestige_unlocked(&self, _s: u32) -> bool { self.undivided_unlocked }

        fn push_level_record(&mut self, _s: u32, r: &LevelStats) { self.level_records.push(r.clone()); }
        fn remove_level_record(&mut self, _s: u32, r: usize) { self.level_records.remove(r); }
        fn set_class_count(&mut self, _s: u32, count: u8) { self.class_count = count; }
        fn set_slot_class(&mut self, _s: u32, slot: u8, class: u8) { self.classes[slot as usize].0 = class; }
        fn set_slot_level(&mut self, _s: u32, slot: u8, level: u8) { self.classes[slot as usize].1 = level; }
        fn set_base_max_hit_points(&mut self, _c: u32, value: u32) { self.max_hp = value as i16; }
        fn set_base_max_force_points(&mut self, _s: u32, value: i16) { self.base_fp = value; }
        fn set_ability_base(&mut self, _s: u32, ability: Ability, value: u8) {
            self.base_abilities[ability.index() as usize] = value;
        }
        fn set_skill_rank(&mut self, _s: u32, _skill: u8, _rank: i8) {}
        fn set_skill_points(&mut self, _s: u32, value: u16) { self.skill_points = value; }
        fn feat_list_push(&mut self, _s: u32, _list: FeatList, _feat: u16) {}
        fn feat_list_remove_at(&mut self, _s: u32, _list: FeatList, _index: usize) {}
        fn feat_use_push(&mut self, _s: u32, _feat: u16) {}
        fn feat_use_remove_at(&mut self, _s: u32, _index: usize) {}
        fn known_push(&mut self, _s: u32, _slot: u8, _kind: u8, _spell: i32) {}
        fn known_remove(&mut self, _s: u32, _slot: u8, _kind: u8, _spell: i32) {}
        fn achievement(&mut self, _n: i32) {}
        fn update_combat_information(&mut self, _s: u32) -> Answer<()> { Ok(()) }
        fn signal_level_up(&mut self, _creature: u32, _module: u32) -> Answer<()> { Ok(()) }
        fn refresh_party_npc(&mut self, _npc: u32) -> Answer<()> { Ok(()) }
        fn item_still_fits(&self, _c: u32, _item: u32, _slot: u32) -> Answer<bool> { Ok(true) }
        fn unequip(&mut self, _c: u32, _item: u32) -> Answer<()> { Ok(()) }
        fn notify_client_level(&mut self, _creature: u32, _level: u8) {}
    }

    fn prestige_record(w: &MockLevelWorld, class: u8) -> LevelStats {
        let mut r = LevelStats::new(8);
        r.class = class;
        r.hit_die = w.class_hit_die(class);
        r.force_die = w.class_force_die(class);
        r
    }

    #[test]
    fn vanilla_neutral_still_rejected_for_all_prestige_classes() {
        for align in [41i16, 50, 59] {
            for class in 0xb..=0x10 {
                assert!(
                    !prestige_class_allowed(class, 15, align, false),
                    "vanilla non-Undivided align={align} must reject prestige class {class:#x}"
                );
            }
        }
        // Vanilla Light (>= 60) and Dark (<= 40) remain intact.
        for class in 0xb..=0xd {
            assert!(prestige_class_allowed(class, 15, 60, false));
            assert!(!prestige_class_allowed(class, 15, 40, false));
            assert!(!prestige_class_allowed(class, 14, 75, false));
        }
        for class in 0xe..=0x10 {
            assert!(prestige_class_allowed(class, 15, 40, false));
            assert!(!prestige_class_allowed(class, 15, 60, false));
            assert!(!prestige_class_allowed(class, 14, 25, false));
        }

        // Full validate_level_up & handle_message check for vanilla neutral Exile (align = 50).
        for class in 0xb..=0x10 {
            let mut w = MockLevelWorld::new(15, 50, false);
            let rec = prestige_record(&w, class);
            assert_eq!(validate_level_up(&w, 1, &rec), Ok(false));
            let out = handle_message(&mut w, 1, &rec, &mut |_, _| {}).unwrap();
            assert!(!out.levelled);
            assert_eq!(w.class_count, 1);
        }
    }

    #[test]
    fn undivided_level_15_exile_unlocks_all_prestige_classes_inside_balance_band() {
        // Strict level 15 floor even with Undivided unlock active.
        for class in 0xb..=0x10 {
            assert!(!prestige_class_allowed(class, 14, 50, true));
        }

        // Inside 30..=70 with Undivided unlock, all 6 prestige disciplines unlock cleanly at level >= 15.
        for align in [30i16, 41, 50, 59, 70] {
            for class in 0xb..=0x10 {
                assert!(
                    prestige_class_allowed(class, 15, align, true),
                    "Undivided level 15 align={align} must unlock prestige class {class:#x}"
                );
            }
        }

        // Outside 30..=70, vanilla alignment side rules still govern.
        assert!(!prestige_class_allowed(0xb, 15, 29, true));
        assert!(prestige_class_allowed(0xe, 15, 29, true));
        assert!(prestige_class_allowed(0xb, 15, 71, true));
        assert!(!prestige_class_allowed(0xe, 15, 71, true));

        // Full validate_level_up & handle_message_with_undivided application for all 6 disciplines.
        for class in 0xb..=0x10 {
            let mut w = MockLevelWorld::new(15, 50, false);
            let rec = prestige_record(&w, class);
            assert_eq!(validate_level_up(&w, 1, &rec), Ok(false));
            assert_eq!(validate_level_up_with_undivided(&w, 1, &rec, true), Ok(true));
            let out = handle_message_with_undivided(&mut w, 1, &rec, true, &mut |_, _| {}).unwrap();
            assert!(out.levelled, "Undivided prestige class {class:#x} must apply cleanly");
            assert_eq!(w.class_count, 2);
            assert_eq!(w.classes[1], (class, 1));
        }

        // Trait override (`undivided_prestige_unlocked() == true`) also flows through `handle_message`.
        let mut w = MockLevelWorld::new(15, 50, true);
        let rec = prestige_record(&w, 0xd);
        assert_eq!(validate_level_up(&w, 1, &rec), Ok(true));
        let out = handle_message(&mut w, 1, &rec, &mut |_, _| {}).unwrap();
        assert!(out.levelled);
        assert_eq!(w.class_count, 2);
        assert_eq!(w.classes[1], (0xd, 1));
    }

    #[test]
    fn finalized_undivided_prestige_mastery_parity_and_core_mechanics() {
        // 1. Exact 1:1 Mastery parity (+3 Base CHA + +3 Prestige = +6 total, matching vanilla LS/DS +3/+3).
        let base_only = undivided_mastery_bonus(50, 1, 0, Some(UndividedPrestigeArchetype::EchoDuelist));
        assert_eq!(base_only.base_cha, 1);
        assert_eq!(base_only.prestige_int, 0);
        assert_eq!(base_only.total_stat_points(), 1, "Tier 1 Baseline grants +1 CHA only");

        let duelist = undivided_mastery_bonus(50, 2, 0, Some(UndividedPrestigeArchetype::EchoDuelist));
        assert_eq!((duelist.total_cha(), duelist.total_int(), duelist.total_wis()), (3, 3, 0));
        assert_eq!(duelist.total_stat_points(), 6);

        let historian = undivided_mastery_bonus(50, 2, 0, Some(UndividedPrestigeArchetype::EchoHistorian));
        assert_eq!((historian.total_cha(), historian.total_int(), historian.total_wis()), (3, 0, 3));
        assert_eq!(historian.total_stat_points(), 6);

        let manipulator = undivided_mastery_bonus(50, 2, 0, Some(UndividedPrestigeArchetype::EchoManipulator));
        assert_eq!((manipulator.total_cha(), manipulator.total_int(), manipulator.total_wis()), (6, 0, 0));
        assert_eq!(manipulator.total_stat_points(), 6);

        // Outside 35..=65 mastery band (e.g. align 30): falls back cleanly to +1 CHA Baseline, 0 Prestige Mastery.
        let edge_baseline = undivided_mastery_bonus(30, 2, 0, Some(UndividedPrestigeArchetype::EchoDuelist));
        assert_eq!(edge_baseline.base_cha, 1);
        assert_eq!(edge_baseline.prestige_int, 0);
        assert_eq!(edge_baseline.total_stat_points(), 1);
        // Outside 30..=70 entirely: 0 Undivided bonus.
        assert_eq!(undivided_mastery_bonus(75, 2, 40, Some(UndividedPrestigeArchetype::EchoManipulator)).total_stat_points(), 0);

        // 2. Echo Duelist: +8 FP crit/parry + save-gated Echo Stagger on crits.
        assert_eq!(ECHO_STAGGER_ANIM_NAME, "rk_echo_stagger");
        assert_eq!(echo_duelist_fp_gain(Some(UndividedPrestigeArchetype::EchoDuelist), true), 8);
        assert_eq!(echo_duelist_fp_gain(Some(UndividedPrestigeArchetype::EchoDuelist), false), 0);
        assert_eq!(echo_duelist_fp_gain(Some(UndividedPrestigeArchetype::EchoHistorian), true), 0);
        let dc = echo_duelist_stagger_dc(16, 4); // 10 + 8 + 4 = 22
        assert_eq!(dc, 22);
        assert!(echo_duelist_crit_stagger_triggers(Some(UndividedPrestigeArchetype::EchoDuelist), true, 21, dc));
        assert!(!echo_duelist_crit_stagger_triggers(Some(UndividedPrestigeArchetype::EchoDuelist), true, 22, dc), "meeting DC saves");
        assert!(!echo_duelist_crit_stagger_triggers(Some(UndividedPrestigeArchetype::EchoDuelist), false, 5, dc), "non-crit never staggers");
        assert!(!echo_duelist_crit_stagger_triggers(Some(UndividedPrestigeArchetype::EchoManipulator), true, 5, dc));

        // 3. Echo Historian: AI-safe Passive Force-Veil (stealth out of combat, blur in combat + scaled AC/Saves).
        let veil_ooc = echo_historian_force_veil(Some(UndividedPrestigeArchetype::EchoHistorian), 10, false);
        assert!(veil_ooc.passive_stealth_active);
        assert!(!veil_ooc.combat_blur_active);
        assert_eq!((veil_ooc.defense_bonus, veil_ooc.save_bonus), (3, 2));
        let veil_combat = echo_historian_force_veil(Some(UndividedPrestigeArchetype::EchoHistorian), 15, true);
        assert!(!veil_combat.passive_stealth_active, "must drop passive stealth in combat so enemy AI never stalls");
        assert!(veil_combat.combat_blur_active);
        assert_eq!((veil_combat.defense_bonus, veil_combat.save_bonus), (4, 3));
        assert_eq!(echo_historian_force_veil(Some(UndividedPrestigeArchetype::EchoDuelist), 15, false), ForceVeilState::default());

        // 4. Echo Manipulator: Polarity Cadence (+2 DC alternating Light <-> Dark; Neutral = BOTH Light & Dark!).
        let arch = Some(UndividedPrestigeArchetype::EchoManipulator);
        let (dc0, st) = PolarityCadenceState::Empty.evaluate_cast(arch, ForcePolarity::Light);
        assert_eq!((dc0, st), (0, PolarityCadenceState::AfterLight));
        // Same-polarity Light -> Light grants 0 DC.
        let (dc_same, st) = st.evaluate_cast(arch, ForcePolarity::Light);
        assert_eq!((dc_same, st), (0, PolarityCadenceState::AfterLight));
        // Alternating Light -> Dark grants +2 DC!
        let (dc_alt, st) = st.evaluate_cast(arch, ForcePolarity::Dark);
        assert_eq!((dc_alt, st), (2, PolarityCadenceState::AfterDark));
        // Same-polarity Dark -> Dark grants 0 DC.
        let (dc_same2, st) = st.evaluate_cast(arch, ForcePolarity::Dark);
        assert_eq!((dc_same2, st), (0, PolarityCadenceState::AfterDark));
        // Dark -> Neutral consumes (+2 DC) AND primes AfterEither!
        let (dc_neu, st) = st.evaluate_cast(arch, ForcePolarity::NeutralUniversal);
        assert_eq!((dc_neu, st), (2, PolarityCadenceState::AfterEither));
        // Neutral -> Light consumes (+2 DC) because Neutral counted as Dark too!
        let (dc_nl, st) = st.evaluate_cast(arch, ForcePolarity::Light);
        assert_eq!((dc_nl, st), (2, PolarityCadenceState::AfterLight));
        // Fresh Empty -> Neutral triggers AfterEither, then Neutral -> Dark grants +2 DC!
        let (dc_first_n, st_n) = PolarityCadenceState::Empty.evaluate_cast(arch, ForcePolarity::NeutralUniversal);
        assert_eq!((dc_first_n, st_n), (0, PolarityCadenceState::AfterEither));
        let (dc_nd, _) = st_n.evaluate_cast(arch, ForcePolarity::Dark);
        assert_eq!(dc_nd, 2);
        // Non-EchoManipulator never receives Polarity Cadence.
        assert_eq!(PolarityCadenceState::AfterLight.evaluate_cast(Some(UndividedPrestigeArchetype::EchoDuelist), ForcePolarity::Dark).0, 0);

        // 5. Echo Manipulator: Manipulate Others I-V passive aura stacking with active Battle Meditation.
        assert_eq!(manipulate_others_tier(arch, 1), 1);
        assert_eq!(manipulate_others_tier(arch, 5), 2);
        assert_eq!(manipulate_others_tier(arch, 9), 3);
        assert_eq!(manipulate_others_tier(arch, 13), 4);
        assert_eq!(manipulate_others_tier(arch, 17), 5);
        let aura = manipulate_others_aura(arch, 13);
        assert!(aura.stacks_with_battle_meditation);
        assert_eq!((aura.ally_attack_bonus, aura.ally_damage_bonus, aura.ally_will_bonus), (4, 4, 4));
        assert_eq!((aura.enemy_attack_penalty, aura.enemy_will_penalty), (-4, -4));
        assert_eq!(combined_battle_meditation_bonus(4, aura), 8, "Manipulate Others IV (+4) stacks cleanly atop Master Battle Meditation (+4)");
        assert_eq!(manipulate_others_aura(Some(UndividedPrestigeArchetype::EchoHistorian), 17).tier, 0);
    }
}
