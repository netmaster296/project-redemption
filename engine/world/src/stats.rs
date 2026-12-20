//! The parts of CSWSCreatureStats the rules read, beyond what creature.rs's ReadStatsFromGff
//! model started with: the class slots (classes, levels, drained levels, known Force powers)
//! the feats and their uses, the skill ranks, the cached ability modifiers, a PC's level-up
//! records, the spell-like abilities, the Force points, and the index of each kind of effect
//! in the creature's sorted list. The loading of each, as ReadStatsFromGff and
//! ReadSpellsFromGff do it, is in creature.rs, where the order of the reads is.

pub use tsl_rules::SpellLike;

/// A class slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassSlot {
    pub known: [Vec<i32>; 2],
    /// and : the spell uses and spell slots AdjustSpellUsesPerDay keeps (0 as
    /// constructed; every KOTOR II class has no spell gain table, so they stay 0).
    pub spell_uses: u8,
    pub spell_slots: u8,
    pub class: u8,
    pub level: u8,
    pub drained: u8,
}

impl ClassSlot {
    fn new(class: u8, level: u8) -> ClassSlot {
        ClassSlot { known: Default::default(), spell_uses: 0, spell_slots: 0, class, level, drained: 0 }
    }
}

/// CSWLevelStats (0x30 bytes): a PC's record of one level-up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelStats {
    pub skill_points: u16,
    pub ability: u8,
    pub hit_die: u8,
    pub class: u8,
    pub force: u8,
    /// KnownList0 and KnownRemoveList0's spells.
    pub known: Vec<u32>,
    pub removed: Vec<u32>,
    /// SkillList's rank changes (skills 0-7).
    pub skill_changes: [u8; 8],
    /// FeatList (CSWLevelStats::AddFeat).
    pub feats: Vec<u16>,
}

impl Default for LevelStats {
    /// CSWLevelStats' constructor: no ability raised (6), nothing rolled.
    fn default() -> LevelStats {
        LevelStats { skill_points: 0, ability: 6, hit_die: 0, class: 0, force: 0, known: Vec::new(), removed: Vec::new(), skill_changes: [0; 8], feats: Vec::new() }
    }
}

/// A feat use record (a pointer to {u16 feat, u8 used}).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeatUse {
    pub feat: u16,
    pub used: u8,
}

/// The rules' part of the stats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesStats {
    /// and the two slots.
    pub class_count: u8,
    pub classes: [ClassSlot; 2],
    pub feats: Vec<u16>,
    pub bonus_feats: Vec<u16>,
    /// : the bonus feat list's allocated count ( grows it to 16, then twice
    /// over; 0 as constructed: the bonus feat effect, 83, fills the list).
    pub bonus_feat_capacity: i32,
    pub feat_uses: Vec<FeatUse>,
    /// The cached ability modifiers (... in tsl-rules' Ability order: STR, DEX
    /// CON, INT, WIS, CHA), as the score setters left them: CalcStatModifier(GetXStat).
    pub ability_modifiers: [i8; 6],
    /// : the ranks (a byte per skill of the rules; past these, 0).
    pub skill_ranks: Vec<i8>,
    pub skill_points: u16,
    pub level_stats: Vec<LevelStats>,
    pub spell_like: Vec<SpellLike>,
    pub current_force_points: i16,
    pub force_points_bonus: u16,
    /// : the armor class parts besides NaturalAC (armor, shield, armor bonus and
    /// penalty, deflection, shield bonus and penalty, natural bonus and penalty, dodge
    /// bonus and penalty). Equipping and the effects set them: not modelled (0 as constructed).
    pub ac_parts: [i8; 12],
    /// : a fixed base attack bonus (0: the classes').
    pub fixed_attack_bonus: u8,
    pub combat_info: [u8; 5],
    pub armor_check: [i8; 2],
    /// UpdateEffectPtrs' fields (effects::EFFECT_PTRS' order; 0 as constructed).
    pub effect_ptrs: [u16; 26],
    pub enemy_attack_bonus: i8,
    pub fury_rank: u32,
}

impl RulesStats {
    /// As CSWSCreatureStats' constructor leaves them: one class slot (class 0 at
    /// level 1; the second class 0xff at 0), one level record.
    pub fn new() -> RulesStats {
        RulesStats {
            class_count: 1,
            classes: [ClassSlot::new(0, 1), ClassSlot::new(0xff, 0)],
            feats: Vec::new(),
            bonus_feats: Vec::new(),
            bonus_feat_capacity: 0,
            feat_uses: Vec::new(),
            ability_modifiers: [0; 6],
            skill_ranks: Vec::new(),
            skill_points: 0,
            level_stats: vec![LevelStats::default()],
            spell_like: Vec::new(),
            current_force_points: 0,
            force_points_bonus: 0,
            ac_parts: [0; 12],
            fixed_attack_bonus: 0,
            combat_info: [0; 5],
            armor_check: [0; 2],
            effect_ptrs: [0; 26],
            enemy_attack_bonus: 0,
            fury_rank: 0,
        }
    }

    /// A class slot's class as the game reads it: 0xff past the slots used.
    pub fn slot_class(&self, slot: u8) -> u8 {
        if slot < self.class_count { self.classes.get(slot as usize).map_or(0xff, |c| c.class) } else { 0xff }
    }

    /// : the class of a slot in use.
    pub fn set_class(&mut self, slot: u8, class: u8) {
        if slot < self.class_count
            && let Some(c) = self.classes.get_mut(slot as usize)
        {
            c.class = class;
        }
    }

    /// : the level of a slot in use (it also unlocks an achievement past level 29 of
    /// a player-made character: nothing here).
    pub fn set_class_level(&mut self, slot: u8, level: u8) {
        if slot < self.class_count
            && let Some(c) = self.classes.get_mut(slot as usize)
        {
            c.level = level;
        }
    }

    /// : a rank for a skill of the rules.
    pub fn set_skill_rank(&mut self, skill: u8, rank: i8, skill_count: u8) {
        if skill < skill_count {
            if self.skill_ranks.len() <= skill as usize {
                self.skill_ranks.resize(skill as usize + 1, 0);
            }
            self.skill_ranks[skill as usize] = rank;
        }
    }

    /// CSWSCreatureStats::HasFeat.
    pub fn has_feat(&self, feat: u16) -> bool {
        self.feats.contains(&feat) || self.bonus_feats.contains(&feat)
    }
}

impl Default for RulesStats {
    fn default() -> RulesStats {
        RulesStats::new()
    }
}

/// A CCombatInformationNode (5 bytes): an attack or damage modifier the combat info lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CombatNode {
    /// +0 Modifier (a signed byte), +1 ModifierType (damage nodes), +2 WeaponWield,
    /// +3 VersusGoodEvil, +4 VersusRace.
    pub bytes: [u8; 5],
}

/// CSWSCombatInfo: what ReadStatsFromGff's
/// reads from the CombatInfo struct and SaveStats' writes.
/// UpdateCombatInformation keeps it at run time (not modelled here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatInfo {
    /// +0 NumAttacks, +1 OnHandAttackMod, +2 OnHandDamageMod, +3 OffHandAttackMod
    /// +4 OffHandDamageMod, +5 ForceResistance, +6 ArcaneSpellFail (read but never stored)
    /// +7 ArmorCheckPen, +8 UnarmedDamDice, +9 UnarmedDamDie, OnHandCritRng
    /// OnHandCritMult.
    pub head: [u8; 12],
    /// : OffHandWeaponEq (a dword read as a byte).
    pub off_hand_weapon: u32,
    pub off_hand_crit: [u8; 2],
    pub attacks: Vec<CombatNode>,
    pub damages: Vec<CombatNode>,
    pub right_equip: u32,
    pub left_equip: u32,
    pub right_string: Vec<u8>,
    pub left_string: Vec<u8>,
    pub damage_dice: u8,
    pub damage_die: u8,
    /// Not the game's: the nodes aren't known (a load leaves them to UpdateCombatInformation,
    /// which equipping runs: not modelled), so a saver carries them.
    pub nodes_pending: bool,
}

impl Default for CombatInfo {
    /// : unarmed 1d4, criticals x2, no items (0x7f000000), the rest 0 or empty.
    fn default() -> CombatInfo {
        let mut head = [0u8; 12];
        head[8] = 1;
        head[9] = 4;
        head[0xb] = 2;
        CombatInfo {
            head,
            off_hand_weapon: 0,
            off_hand_crit: [0, 2],
            attacks: Vec::new(),
            damages: Vec::new(),
            right_equip: 0x7f00_0000,
            left_equip: 0x7f00_0000,
            right_string: Vec::new(),
            left_string: Vec::new(),
            damage_dice: 0,
            damage_die: 0,
            nodes_pending: false,
        }
    }
}

/// The labels of CombatInfo's first twelve bytes, and whether each is read as a CHAR.
pub const COMBAT_INFO_HEAD: [(&str, bool); 12] = [
    ("NumAttacks", false),
    ("OnHandAttackMod", true),
    ("OnHandDamageMod", true),
    ("OffHandAttackMod", true),
    ("OffHandDamageMod", true),
    ("ForceResistance", false),
    ("ArcaneSpellFail", false),
    ("ArmorCheckPen", false),
    ("UnarmedDamDice", false),
    ("UnarmedDamDie", false),
    ("OnHandCritRng", false),
    ("OnHandCritMult", false),
];
