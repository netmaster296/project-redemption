use tsl_rules::stats::{SLOT_LEFT, SLOT_RIGHT, combat_info_difference, combat_info_sum};
use tsl_rules::{BaseItemField, EffectGroup, combat as rules_combat};

use crate::*;

/// CSWSCombatInfo's size (the `new` in UpdateCombatInformation) and a node's.
pub const BLOCK_SIZE: usize = 0x48;
pub const NODE_SIZE: usize = 5;

/// The effect types the filtered lists hold: attack increase and
/// decrease, damage increase and decrease.
pub const ATTACK_INCREASE: u16 = 10;
pub const ATTACK_DECREASE: u16 = 11;
pub const DAMAGE_INCREASE: u16 = 13;
pub const DAMAGE_DECREASE: u16 = 14;

/// A CCombatInformationNode: +0 Modifier (a signed byte), +1 ModifierType (the damage nodes'), +2
/// WeaponWield, +3 VersusGoodEvil, +4 VersusRace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CombatNode(pub [u8; NODE_SIZE]);

impl CombatNode {
    /// CCombatInformationNode::CCombatInformationNode: 0, 0, 0, 0 and VersusRace the
    /// rules' race count.
    pub fn new(race_count: u8) -> CombatNode {
        CombatNode([0, 0, 0, 0, race_count])
    }

    pub fn differs(&self, other: &CombatNode) -> u32 {
        (self.0 != other.0) as u32
    }

    pub fn assign(&mut self, other: &CombatNode) {
        self.0 = other.0;
    }
}

/// CSWSCombatInfo: the 0x48 bytes the stats' points at (the field names are the
/// CombatInfo struct's that SaveStats' writes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatInfoBlock {
    /// +0 NumAttacks, +1 OnHandAttackMod, +2 OnHandDamageMod, +3 OffHandAttackMod, +4
    /// OffHandDamageMod, +5 ForceResistance, +6 ArcaneSpellFail, +7 ArmorCheckPen, +8
    /// UnarmedDamDice, +9 UnarmedDamDie, OnHandCritRng, OnHandCritMult.
    pub head: [u8; 12],
    /// (a dword): OffHandWeaponEq.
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
}

impl Default for CombatInfoBlock {
    fn default() -> CombatInfoBlock {
        CombatInfoBlock::new()
    }
}

impl CombatInfoBlock {
    pub fn new() -> CombatInfoBlock {
        CombatInfoBlock {
            head: [0, 0, 0, 0, 0, 0, 0, 0, 1, 4, 0, 2],
            off_hand_weapon: 0,
            off_hand_crit: [0, 2],
            attacks: Vec::new(),
            damages: Vec::new(),
            right_equip: INVALID_OBJECT,
            left_equip: INVALID_OBJECT,
            right_string: Vec::new(),
            left_string: Vec::new(),
            damage_dice: 0,
            damage_die: 0,
        }
    }

    pub fn differs(&self, other: &CombatInfoBlock) -> u32 {
        let fields = self.head == other.head
            && self.off_hand_weapon == other.off_hand_weapon
            && self.off_hand_crit == other.off_hand_crit
            && self.left_equip == other.left_equip
            && self.right_equip == other.right_equip;
        if !fields || self.attacks.len() != other.attacks.len() || self.damages.len() != other.damages.len() {
            return 1;
        }
        let nodes = self.attacks.iter().zip(&other.attacks).chain(self.damages.iter().zip(&other.damages));
        nodes.map(|(a, b)| a.differs(b)).max().unwrap_or(0)
    }

    pub fn assign(&mut self, other: &CombatInfoBlock) {
        if std::ptr::eq(self, other) {
            return;
        }
        self.head = other.head;
        self.off_hand_weapon = other.off_hand_weapon;
        self.off_hand_crit = other.off_hand_crit;
        self.left_equip = other.left_equip;
        self.right_equip = other.right_equip;
        self.attacks.clear();
        self.damages.clear();
        self.attacks.extend(other.attacks.iter().copied());
        self.damages.extend(other.damages.iter().copied());
    }

    pub fn destroy(&mut self) {
        self.head = [0, 0, 0, 0, 0, 0, 0, 0, 1, 4, 0, 0];
        self.off_hand_weapon = 0;
        self.off_hand_crit = [0, 2];
        self.attacks.clear();
        self.damages.clear();
        self.right_string.clear();
        self.left_string.clear();
    }
}

/// Where the stats keep their CSWSCombatInfo.
pub trait CombatInfos: Handles {
    /// is not null (UpdateCombatInformation rebuilds the block only then; with a null one
    /// it writes through null).
    fn has_combat_info(&self, s: Self::Stats) -> Answer<bool>;
    /// The old block destroyed and freed, the new one in its place (UpdateCombatInformation's
    /// writes, whole: no callee reads the block meanwhile).
    fn replace_combat_info(&mut self, s: Self::Stats, info: CombatInfoBlock) -> Answer<()>;
}

pub fn num_attacks() -> u8 {
    1
}

fn unarmed_damage_dice() -> u8 {
    1
}

/// (srv-cre-stats-rest's to list): the unarmed die. With 0 both of its
/// size branches store 4.
fn unarmed_damage_die() -> u8 {
    4
}

/// The weapon wield an effect's integer names, as the node keeps it: 1, 2, 0 or 7 (the .rdata
/// words UpdateCombatInformation compares with) to 1, 2, 6 or 7. None: the effect makes no node.
pub fn node_wield(wield: i32) -> Option<u8> {
    match wield {
        1 => Some(1),
        2 => Some(2),
        0 => Some(6),
        7 => Some(7),
        _ => None,
    }
}

/// A damage node's ModifierType from the effect's integer 1 (read as a word): above 7 the damage
/// slot gives the flag (its global set on the way), else 2 -> 1, 4 -> 2, 1 -> 0 and
/// anything else 0xe.
pub fn damage_node_type<W: Settings + ?Sized>(w: &mut W, flags: u16) -> Answer<u8> {
    if flags > 7 {
        return Ok(data::damage_slot(w, flags as i32)? as u8);
    }
    Ok(match flags {
        2 => 1,
        4 => 2,
        1 => 0,
        _ => 0xe,
    })
}

/// global for any argument: the slot of a positive one (`data::damage_slot`); for
/// 0 or less log10 gives -inf or a NaN and `fistp` stores the integer indefinite 0x80000000.
fn slot_global<W: Settings + ?Sized>(w: &mut W, flags: i32) -> Answer<()> {
    if flags <= 0 {
        if !w.floats_exact() {
            return Err(Left);
        }
        w.set_slot_global(i32::MIN);
        return Ok(());
    }
    data::damage_slot(w, flags).map(|_| ())
}

/// C2DA::GetINTEntry(row, "Rank") on the rules' damage cost table: the value
/// its out-value gets. Not found, the game compares an uninitialized local: Left.
fn rank<W: TwoDas + ?Sized>(w: &W, row: i32) -> Answer<i32> {
    w.int_entry(Table::DamageCost, row, c"Rank")?.0.need()
}

pub fn filtered_effects<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, s: W::Stats, kind: u8) -> Answer<Vec<W::Effect>> {
    let mut kept: Vec<W::Effect> = Vec::new();
    let (group, limit, types, last) = match kind {
        1 => (EffectGroup::Attack, ATTACK_DECREASE, [ATTACK_INCREASE, ATTACK_DECREASE], 4),
        2 => (EffectGroup::Damage, DAMAGE_DECREASE, [DAMAGE_INCREASE, DAMAGE_DECREASE], 5),
        _ => return Ok(kept),
    };
    let count = w.effect_count(c);
    if count <= 0 {
        return Ok(kept);
    }
    let mut i = w.first_effect(s, group) as i32;
    while i < count {
        let effect = w.effect(c, i as usize);
        let t = w.effect_type(effect);
        if t > limit {
            break;
        }
        if types.contains(&t) {
            let mut found = None;
            for (j, &entry) in kept.iter().enumerate() {
                if w.effect_type(entry) != t || !(1..=last).all(|n| w.effect_int(entry, n) == w.effect_int(effect, n)) {
                    continue;
                }
                let (a, b) = (w.effect_spell(entry), w.effect_spell(effect));
                if a == -1 || b == -1 || a == b {
                    found = Some(j);
                    break;
                }
            }
            match found {
                Some(j) => {
                    let entry = kept[j];
                    let stronger = if kind == 1 {
                        w.effect_int(effect, 0) > w.effect_int(entry, 0)
                    } else {
                        slot_global(w, w.effect_int(effect, 1))?;
                        let new = rank(w, w.effect_int(effect, 0))?;
                        let old = rank(w, w.effect_int(entry, 0))?;
                        new > old
                    };
                    if stronger {
                        kept[j] = effect;
                    }
                }
                None => kept.push(effect),
            }
        }
        i += 1;
    }
    Ok(kept)
}

/// A node from a filtered effect (steps 2 and 3): the Modifier from integer 0 (negated unless the
/// effect is the increase), the wield, VersusRace from integer 2 unless it is the rules' race
/// count, VersusGoodEvil from integer 4 when set; a damage node's ModifierType is the caller's.
fn node_of<W: CombatWorld + ?Sized>(w: &W, e: W::Effect, increase: u16, wield: u8, race_count: u8) -> CombatNode {
    let mut node = CombatNode::new(race_count);
    let amount = w.effect_int(e, 0);
    node.0[0] = if w.effect_type(e) == increase { amount as u8 } else { amount.wrapping_neg() as u8 };
    node.0[2] = wield;
    let race = w.effect_int(e, 2);
    if race != race_count as i32 {
        node.0[4] = race as u8;
    }
    let good_evil = w.effect_int(e, 4);
    if good_evil != 0 {
        node.0[3] = good_evil as u8;
    }
    node
}

/// An item's base item field (GetBaseItem through null is the game's crash: Left).
fn base_of<W: CombatWorld + ?Sized>(w: &W, item: W::Item, field: BaseItemField) -> Answer<u32> {
    let base = w.item_base(item)?.need()?;
    Ok(w.base_field(base, field))
}

/// UpdateCombatInformation's block for the stats as they stand (the module's steps 2-5), the
/// reads and global writes in the game's order.
pub fn combat_information<W: CombatWorld + ?Sized>(w: &mut W, s: W::Stats) -> Answer<CombatInfoBlock> {
    let c = w.stats_creature(s).need()?;
    let mut info = CombatInfoBlock::new();
    for e in filtered_effects(w, c, s, 1)? {
        let Some(wield) = node_wield(w.effect_int(e, 1)) else { continue };
        let race_count = w.race_count()?;
        info.attacks.push(node_of(w, e, ATTACK_INCREASE, wield, race_count));
    }
    for e in filtered_effects(w, c, s, 2)? {
        let Some(wield) = node_wield(w.effect_int(e, 5)) else { continue };
        let race_count = w.race_count()?;
        let mut node = node_of(w, e, DAMAGE_INCREASE, wield, race_count);
        // (the engine works the type out between the Modifier and the wield; only
        // global write is ordered, and nothing else here writes.)
        node.0[1] = damage_node_type(w, w.effect_int(e, 1) as u16)?;
        info.damages.push(node);
    }
    info.head[0] = num_attacks();
    let inventory = w.inventory(c).need()?;
    let right = w.item_in_slot(inventory, SLOT_RIGHT)?;
    let left = w.item_in_slot(inventory, SLOT_LEFT)?;
    if let Some(l) = left
        && base_of(w, l, BaseItemField::TwoWeapon)? != 0
    {
        info.off_hand_weapon = 1;
    } else if let Some(r) = right
        && base_of(w, r, BaseItemField::WieldType)? != 3
    {
        info.off_hand_weapon = 0;
    }
    info.left_equip = left.map_or(INVALID_OBJECT, |l| w.item_id(l));
    let ranged = match right {
        Some(r) => base_of(w, r, BaseItemField::Ranged)? as u8 > 0,
        None => false,
    };
    if ranged {
        info.head[1] = rules_combat::ranged_attack_bonus(w, s, false, false)? as u8;
        info.head[2] = rules_combat::ranged_damage_bonus(w, s)? as u8;
    } else {
        info.head[1] = rules_combat::melee_attack_bonus(w, s, false, false, false, false)? as u8;
        info.head[2] = rules_combat::melee_damage_bonus(w, s, false)? as u8;
    }
    info.right_equip = right.map_or(INVALID_OBJECT, |r| w.item_id(r));
    if info.off_hand_weapon == 1 {
        info.head[3] = rules_combat::melee_attack_bonus(w, s, true, false, false, false)? as u8;
        info.head[4] = rules_combat::melee_damage_bonus(w, s, true)? as u8;
    }
    // : ArcaneSpellFail, read and dropped.
    let _ = combat_info_sum(w, s);
    info.head[5] = combat_info_difference(w, s);
    let penalty = (w.armor_check_penalty(s, 0) as i32 + w.armor_check_penalty(s, 1) as i32) as i8 as i32;
    info.head[7] = penalty.wrapping_neg() as u8;
    info.head[8] = unarmed_damage_dice();
    info.head[9] = unarmed_damage_die();
    info.head[0xb] = rules_combat::critical_multiplier(w, s, false)? as u8;
    info.head[0xa] = 0x15i32.wrapping_sub(rules_combat::critical_threat(w, s, false)?) as u8;
    info.off_hand_crit[1] = rules_combat::critical_multiplier(w, s, true)? as u8;
    info.off_hand_crit[0] = 0x15i32.wrapping_sub(rules_combat::critical_threat(w, s, true)?) as u8;
    Ok(info)
}

/// CSWSCreatureStats::UpdateCombatInformation: the stats' block rebuilt (Left for
/// stats without one, which the game would write through null).
pub fn update_combat_information<W: CombatWorld + CombatInfos + ?Sized>(w: &mut W, s: W::Stats) -> Answer<()> {
    if !w.has_combat_info(s)? {
        return Err(Left);
    }
    let info = combat_information(w, s)?;
    w.replace_combat_info(s, info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_compare_and_copy_without_their_strings_and_dice() {
        let mut a = CombatInfoBlock::new();
        let mut b = CombatInfoBlock::new();
        b.right_string = b"vibroblade".to_vec();
        b.damage_dice = 2;
        assert_eq!(a.differs(&b), 0);
        b.head[6] = 5;
        assert_eq!(a.differs(&b), 1);
        b.attacks.push(CombatNode([1, 0, 1, 0, 6]));
        a.assign(&b);
        assert_eq!(a.differs(&b), 0);
        assert_eq!((a.right_string.len(), a.damage_dice, a.attacks.len()), (0, 0, 1), "the strings and dice stay");
        a.attacks[0].0[0] = 2;
        assert_eq!(a.differs(&b), 1, "a node differs");
        a.assign(&b);
        a.damages.push(CombatNode::new(6));
        assert_eq!(a.differs(&b), 1, "the counts differ");
    }

    #[test]
    fn a_new_block_is_the_constructors() {
        let b = CombatInfoBlock::new();
        assert_eq!(b.head, [0, 0, 0, 0, 0, 0, 0, 0, 1, 4, 0, 2]);
        assert_eq!((b.off_hand_weapon, b.off_hand_crit), (0, [0, 2]));
        assert_eq!((b.right_equip, b.left_equip), (0x7f00_0000, 0x7f00_0000));
        assert!(b.attacks.is_empty() && b.damages.is_empty() && b.right_string.is_empty() && b.left_string.is_empty());
        assert_eq!((b.damage_dice, b.damage_die), (0, 0));
    }

    #[test]
    fn the_destructor_zeroes_the_critical_multiplier_the_constructor_set() {
        let mut b = CombatInfoBlock::new();
        b.head = [9; 12];
        b.attacks.push(CombatNode([1, 2, 3, 4, 5]));
        b.damages.push(CombatNode([1, 2, 3, 4, 5]));
        b.off_hand_crit = [7, 7];
        b.destroy();
        assert_eq!(b.head, [0, 0, 0, 0, 0, 0, 0, 0, 1, 4, 0, 0]);
        assert_eq!((b.off_hand_weapon, b.off_hand_crit), (0, [0, 2]));
        assert!(b.attacks.is_empty() && b.damages.is_empty());
    }

    #[test]
    fn nodes_compare_and_copy_five_bytes() {
        let a = CombatNode::new(0x17);
        assert_eq!(a.0, [0, 0, 0, 0, 0x17]);
        let mut b = CombatNode([1, 0, 0, 0, 0x17]);
        assert_eq!(a.differs(&b), 1);
        b.assign(&a);
        assert_eq!(a.differs(&b), 0);
    }

    #[test]
    fn the_wields_map_as_the_rdata_words_say() {
        assert_eq!([1, 2, 0, 7].map(node_wield), [Some(1), Some(2), Some(6), Some(7)]);
        assert_eq!([3, 4, 5, 6, -1, 8].map(node_wield), [None; 6]);
    }

    struct S {
        slot: i32,
    }

    impl Settings for S {
        fn floats_exact(&self) -> bool {
            true
        }
        fn set_slot_global(&mut self, slot: i32) {
            self.slot = slot;
        }
        fn debug_fixed_damage(&self) -> bool {
            false
        }
        fn in_game_gui_flag(&self) -> Answer<bool> {
            Ok(false)
        }
        fn forced_d20(&self) -> i32 {
            0
        }
        fn debug_damage_multiplier(&self) -> i32 {
            0
        }
    }

    #[test]
    fn damage_node_types_below_eight_are_the_fixed_map_and_above_the_slot() {
        let mut s = S { slot: -5 };
        let below: Vec<u8> = (0..=7).map(|f| damage_node_type(&mut s, f).unwrap()).collect();
        assert_eq!(below, [0xe, 0, 1, 0xe, 2, 0xe, 0xe, 0xe]);
        assert_eq!(s.slot, -5);
        assert_eq!(damage_node_type(&mut s, 8), Ok(3));
        assert_eq!(s.slot, 3);
        assert_eq!(damage_node_type(&mut s, 0x10), Ok(4));
        assert_eq!(s.slot, 4);
        assert_eq!(damage_node_type(&mut s, 0x100), Ok(8));
        assert_eq!(s.slot, 8);
        // A flag past a byte's slot still lands in the byte (0x4000: slot 14).
        assert_eq!(damage_node_type(&mut s, 0x4000), Ok(14));
    }

    #[test]
    fn the_filter_sets_the_integer_indefinite_for_no_flags() {
        let mut s = S { slot: 0 };
        slot_global(&mut s, 0).unwrap();
        assert_eq!(s.slot, i32::MIN);
        slot_global(&mut s, 4).unwrap();
        assert_eq!(s.slot, 2);
    }

    #[test]
    fn the_helpers_answer_the_constants_expected() {
        assert_eq!((num_attacks(), unarmed_damage_dice(), unarmed_damage_die()), (1, 1, 4));
        assert_eq!(BLOCK_SIZE, 0x48);
    }
}
