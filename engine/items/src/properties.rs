//! `CSWSItemPropertyHandler`:
//! what an item's passive properties do to the creature that equips it, and how they come off.
//!
//! Most handlers read a value from an IPRP cost table, build a `CGameEffect(1)` (an id from the
//! counter at ), set its type, the "equipped" duration (subtype bits 0-2 = 3), the item
//! as creator and the integers, and ApplyEffect it on the wearer; a double-bladed weapon
//! (WeaponWield 3) gets a copy for the off hand (`CGameEffect(0)` + CopyEffect: the same id
//! applied first). The removals walk the creature's effect list - sorted by type - from the
//! stats' first index of a type (UpdateEffectPtrs'), stopping past the type, for the first
//! effect from the item that matches, and take it off with RemoveEffectById. The game's quirks
//! are kept (see each handler): the save removals never remove, the deflection removals compare
//! the subtype's integer with the cost value, the skill and damage-penalty removals start from
//! the attack index, the Immunity removal takes off one of subtype 1's two effects, Enhancement
//! and AttackBonus with a 0 value leak the effects they built (their ids still taken).
//!
//! `Answer` is `Err(Left)` where the game would read an unset local (a 2DA cell that isn't
//! there) or through null (a base item the table lacks, a cost table that isn't loaded): the
//! handler stops there.

use crate::{Answer, Left, Need};

/// A CSWItemProperty (0x1c bytes) as the handlers read it: PropertyName (+0), Subtype (+2)
/// CostTable (+4), CostValue (+6), Param1Value (+9), UpgradeType (the upgrade slot it
/// needs, 0xff none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Property {
    pub kind: u16,
    pub subtype: u16,
    pub cost_table: u8,
    pub cost_value: u16,
    pub param1_value: u8,
    pub upgrade_type: u8,
}

/// The item flags the field handlers set to 1 (64-67).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemFlag {
    DoorCutting,
    DoorSabering,
    RapidShot,
    Sniper,
}

/// What the handlers read and do. Creatures, items and effects are the implementation's
/// handles; an effect being built is one too, until it's applied, discarded or leaked.
pub trait PropertyWorld {
    type Creature: Copy;
    type Item: Copy;
    type Effect: Copy + PartialEq;

    /// `CServerExoApp::GetServerAIMaster != 0` (ApplyItemProperties and RemoveItemProperties
    /// do nothing without one; the sweep still runs).
    fn has_ai_master(&self) -> bool {
        true
    }

    // --- the item --------------------------------------------------------------------------

    /// : its id (the effects' creator).
    fn item_id(&self, item: Self::Item) -> u32;
    fn passive_properties(&self, item: Self::Item) -> Vec<Property>;
    fn active_properties(&self, item: Self::Item) -> Vec<Property>;
    /// : the upgrade slots fitted, a bit each.
    fn item_upgrades(&self, item: Self::Item) -> u32;
    /// GetBaseItem's WeaponWield (+8); Left for a base item the table lacks (the game
    /// reads through null).
    fn base_wield(&self, item: Self::Item) -> Answer<u8>;
    /// GetBaseItem's AC_Enchant; Left as above.
    fn base_ac_enchant(&self, item: Self::Item) -> Answer<u8>;
    /// The base item's DamageFlags as CSWSItem::GetDamageFlags reads it: 0 for
    /// a base item the table lacks.
    fn base_damage_flags(&self, item: Self::Item) -> Answer<i32>;
    /// The flag set to 1.
    fn set_item_flag(&mut self, item: Self::Item, flag: ItemFlag);
    /// : the DEXBonusMax total.
    fn item_dex_bonus(&self, item: Self::Item) -> i32;
    fn set_item_dex_bonus(&mut self, item: Self::Item, value: i32);

    // --- the tables ------------------------------------------------------------------------

    /// GetIPRPCostTable(index) (CTwoDimArrays' cost tables, by iprp_costtable.2da row) is
    /// there.
    fn cost_table_present(&self, table: u8) -> Answer<bool>;
    /// C2DA::GetINTEntry(row, column) on that table: what it stores in the handler's local
    /// (None: left as it was) and whether found.
    fn cost_table_int(&self, table: u8, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)>;
    /// IPRP_MeleeCost: GetINTEntry(row, column); Left without the table.
    fn melee_cost_int(&self, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)>;
    /// CSWRules : the "any race" byte.
    fn any_race(&self) -> Answer<u8>;

    // --- the creature ----------------------------------------------------------------------

    /// It has stats.
    fn has_stats(&self, c: Self::Creature) -> bool;
    /// : DampenSound's counter (a byte).
    fn dampen_counter(&self, c: Self::Creature) -> u8;
    fn set_dampen_counter(&mut self, c: Self::Creature, value: u8);

    // --- effects ---------------------------------------------------------------------------

    /// operator new(0x8c) and `CGameEffect(with_id)` (an id from the counter for 1).
    fn new_effect(&mut self, with_id: bool) -> Answer<Self::Effect>;
    /// The handlers write the type (+8) and subtype themselves.
    fn set_effect_type(&mut self, e: Self::Effect, kind: u16);
    fn set_effect_subtype(&mut self, e: Self::Effect, subtype: u16);
    /// CGameEffect::SetCreator(id).
    fn set_effect_creator(&mut self, e: Self::Effect, id: u32) -> Answer<()>;
    /// CGameEffect::SetInteger(index, value).
    fn set_effect_integer(&mut self, e: Self::Effect, index: usize, value: i32);
    /// `new CGameEffect(0)`, then CopyEffect(from, 0).
    fn copy_effect(&mut self, from: Self::Effect) -> Answer<Self::Effect>;
    /// CSWSObject::ApplyEffect(e, loading, remove siblings) on the creature.
    fn apply_effect(&mut self, c: Self::Creature, e: Self::Effect, loading: u32, siblings: u32) -> Answer<()>;
    /// ~CGameEffect and delete: an effect built for nothing.
    fn discard_effect(&mut self, e: Self::Effect);
    /// An effect the game builds and never frees (Enhancement's and AttackBonus's with a 0
    /// value): gone from the world all the same.
    fn leak_effect(&mut self, e: Self::Effect);

    /// The creature's effect list as it is now.
    fn effects(&self, c: Self::Creature) -> Answer<Vec<Self::Effect>>;
    /// The stats' first index of an effect type's run (UpdateEffectPtrs' u16 for the type).
    fn first_index(&self, c: Self::Creature, kind: u16) -> Answer<u16>;
    fn effect_type(&self, e: Self::Effect) -> u16;
    fn effect_subtype(&self, e: Self::Effect) -> u16;
    fn effect_creator(&self, e: Self::Effect) -> u32;
    fn effect_id(&self, e: Self::Effect) -> u64;
    /// GetInteger(i); Left past the effect's integers (the game reads its heap).
    fn effect_integer(&self, e: Self::Effect, i: usize) -> Answer<i32>;
    /// CSWSObject::RemoveEffectById(id) on the creature.
    fn remove_effect_by_id(&mut self, c: Self::Creature, id: u64) -> Answer<()>;
    /// CSWSObject::RemoveEffect(e) on the creature (the creator sweep's).
    fn remove_effect(&mut self, c: Self::Creature, e: Self::Effect) -> Answer<()>;
}

/// The "equipped" duration type and the magical kind (subtype bits).
pub const DURATION_EQUIPPED: u16 = 3;
pub const KIND_MAGICAL: u16 = 8;
/// The tables' size.
pub const TABLE_TYPES: u16 = 0x46;

/// The effect types the handlers make.
pub mod ty {
    pub const DAMAGE_RESISTANCE: u16 = 2;
    pub const REGENERATE: u16 = 7;
    pub const ATTACK_UP: u16 = 10;
    pub const ATTACK_DOWN: u16 = 11;
    pub const DAMAGE_REDUCTION: u16 = 12;
    pub const DAMAGE_UP: u16 = 13;
    pub const DAMAGE_DOWN: u16 = 14;
    pub const DAMAGE_IMMUNITY_UP: u16 = 16;
    pub const DAMAGE_IMMUNITY_DOWN: u16 = 17;
    pub const IMMUNITY: u16 = 22;
    pub const SAVE_UP: u16 = 26;
    pub const SAVE_DOWN: u16 = 27;
    pub const FORCE_RESISTANCE_UP: u16 = 33;
    pub const ABILITY_UP: u16 = 36;
    pub const ABILITY_DOWN: u16 = 37;
    pub const AC_UP: u16 = 48;
    pub const AC_DOWN: u16 = 49;
    pub const LIGHT: u16 = 54;
    pub const SKILL_UP: u16 = 55;
    pub const SKILL_DOWN: u16 = 56;
    pub const WALK_58: u16 = 58;
    pub const WALK_59: u16 = 59;
    pub const DISGUISE: u16 = 62;
    pub const TRUE_SEEING: u16 = 72;
    pub const BONUS_FEAT: u16 = 83;
    pub const DEFLECT_UP: u16 = 92;
    pub const DEFLECT_DOWN: u16 = 93;
}

/// A handler's arguments: the item, the property, the creature, the slot (a slot bit) and, for
/// the apply handlers, the loading flag.
#[derive(Clone, Copy, Debug)]
pub struct Call<C, I> {
    pub item: I,
    pub property: Property,
    pub creature: C,
    pub slot: u32,
    pub loading: u32,
}

/// The apply handlers (by the game function each is).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    /// (0).
    Ability,
    /// (1-4).
    Armor,
    /// (5-7).
    Enhancement,
    /// (8).
    AttackPenalty,
    /// (9).
    BonusFeat,
    /// (11-13).
    Damage,
    /// (14).
    DamageImmunity,
    /// (15).
    DamagePenalty,
    /// (16).
    Reduction,
    /// (17).
    Resistance,
    /// (18).
    Vulnerability,
    /// (19).
    AbilityDown,
    /// (20).
    AcDown,
    /// (21).
    SkillDown,
    /// (24).
    Immunity,
    /// (25).
    ForceResistance,
    /// (26, 27).
    ImprovedSaves,
    /// (29).
    Light,
    /// (33, 34).
    ReducedSaves,
    /// (35, 54).
    Regeneration,
    /// (36).
    Skill,
    /// (38-40).
    Attack,
    /// (47).
    TrueSeeing,
    /// (50).
    Freedom,
    /// (52).
    SpecialWalk,
    /// (55).
    DeflectUp,
    /// (56).
    DeflectDown,
    /// (59).
    Disguise,
    /// (63).
    Dampen,
    /// (64).
    DoorCutting,
    /// (65).
    DoorSabering,
    /// (66).
    Sniper,
    /// (67).
    RapidShot,
    /// (68).
    DexBonus,
}

/// The remove handlers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remove {
    /// (0).
    Ability,
    /// (1-4).
    Armor,
    /// (5-7).
    Enhancement,
    /// (8).
    AttackPenalty,
    /// (9).
    BonusFeat,
    /// (11-13).
    Damage,
    /// (14).
    DamageImmunity,
    /// (15).
    DamagePenalty,
    /// (16).
    Reduction,
    /// (17).
    Resistance,
    /// (18).
    Vulnerability,
    /// (19).
    AbilityDown,
    /// (20).
    AcDown,
    /// (21).
    SkillDown,
    /// (24).
    Immunity,
    /// (25).
    ForceResistance,
    /// (26, 27).
    ImprovedSaves,
    /// (29): nothing.
    Light,
    /// (33, 34).
    ReducedSaves,
    /// (35, 54).
    Regeneration,
    /// (36).
    Skill,
    /// (38-40).
    Attack,
    /// (47).
    TrueSeeing,
    /// (50).
    Freedom,
    /// (52).
    SpecialWalk,
    /// (55).
    DeflectUp,
    /// (56).
    DeflectDown,
    /// (59).
    Disguise,
    /// (63).
    Dampen,
    /// (68).
    DexBonus,
}

/// virtual method's apply table: the handler of each property type (None: no entry, the dispatcher
/// answers 0).
pub fn apply_handler(kind: u16) -> Option<Apply> {
    Some(match kind {
        0 => Apply::Ability,
        1..=4 => Apply::Armor,
        5..=7 => Apply::Enhancement,
        8 => Apply::AttackPenalty,
        9 => Apply::BonusFeat,
        11..=13 => Apply::Damage,
        14 => Apply::DamageImmunity,
        15 => Apply::DamagePenalty,
        16 => Apply::Reduction,
        17 => Apply::Resistance,
        18 => Apply::Vulnerability,
        19 => Apply::AbilityDown,
        20 => Apply::AcDown,
        21 => Apply::SkillDown,
        24 => Apply::Immunity,
        25 => Apply::ForceResistance,
        26 | 27 => Apply::ImprovedSaves,
        29 => Apply::Light,
        33 | 34 => Apply::ReducedSaves,
        35 | 54 => Apply::Regeneration,
        36 => Apply::Skill,
        38..=40 => Apply::Attack,
        47 => Apply::TrueSeeing,
        50 => Apply::Freedom,
        52 => Apply::SpecialWalk,
        55 => Apply::DeflectUp,
        56 => Apply::DeflectDown,
        59 => Apply::Disguise,
        63 => Apply::Dampen,
        64 => Apply::DoorCutting,
        65 => Apply::DoorSabering,
        66 => Apply::Sniper,
        67 => Apply::RapidShot,
        68 => Apply::DexBonus,
        _ => return None,
    })
}

/// virtual method's remove table (64-67 have none).
pub fn remove_handler(kind: u16) -> Option<Remove> {
    Some(match kind {
        0 => Remove::Ability,
        1..=4 => Remove::Armor,
        5..=7 => Remove::Enhancement,
        8 => Remove::AttackPenalty,
        9 => Remove::BonusFeat,
        11..=13 => Remove::Damage,
        14 => Remove::DamageImmunity,
        15 => Remove::DamagePenalty,
        16 => Remove::Reduction,
        17 => Remove::Resistance,
        18 => Remove::Vulnerability,
        19 => Remove::AbilityDown,
        20 => Remove::AcDown,
        21 => Remove::SkillDown,
        24 => Remove::Immunity,
        25 => Remove::ForceResistance,
        26 | 27 => Remove::ImprovedSaves,
        29 => Remove::Light,
        33 | 34 => Remove::ReducedSaves,
        35 | 54 => Remove::Regeneration,
        36 => Remove::Skill,
        38..=40 => Remove::Attack,
        47 => Remove::TrueSeeing,
        50 => Remove::Freedom,
        52 => Remove::SpecialWalk,
        55 => Remove::DeflectUp,
        56 => Remove::DeflectDown,
        59 => Remove::Disguise,
        63 => Remove::Dampen,
        68 => Remove::DexBonus,
        _ => return None,
    })
}

/// The game function behind each apply handler.
pub fn apply_address(h: Apply) -> u32 {
    match h {
        Apply::Ability => 0x005a_daf0,
        Apply::Armor => 0x005a_dfb0,
        Apply::Enhancement => 0x005a_aad0,
        Apply::AttackPenalty => 0x005a_d3c0,
        Apply::BonusFeat => 0x005a_f860,
        Apply::Damage => 0x005a_c3f0,
        Apply::DamageImmunity => 0x005a_fa80,
        Apply::DamagePenalty => 0x005a_fea0,
        Apply::Reduction => 0x005b_04f0,
        Apply::Resistance => 0x005b_0820,
        Apply::Vulnerability => 0x005b_0b50,
        Apply::AbilityDown => 0x005b_0e60,
        Apply::AcDown => 0x005b_1320,
        Apply::SkillDown => 0x005b_16b0,
        Apply::Immunity => 0x005b_1a30,
        Apply::ForceResistance => 0x005a_e530,
        Apply::ImprovedSaves => 0x005a_e820,
        Apply::Light => 0x005a_d9b0,
        Apply::ReducedSaves => 0x005a_e9a0,
        Apply::Regeneration => 0x005b_21c0,
        Apply::Skill => 0x005b_1f30,
        Apply::Attack => 0x005a_cc60,
        Apply::TrueSeeing => 0x005a_f1b0,
        Apply::Freedom => 0x005a_f360,
        Apply::SpecialWalk => 0x005a_ee50,
        Apply::DeflectUp => 0x005b_2430,
        Apply::DeflectDown => 0x005b_2650,
        Apply::Disguise => 0x005b_2870,
        Apply::Dampen => 0x005b_2a70,
        Apply::DoorCutting => 0x005b_2ab0,
        Apply::DoorSabering => 0x005b_2ae0,
        Apply::Sniper => 0x005b_2b10,
        Apply::RapidShot => 0x005b_2b40,
        Apply::DexBonus => 0x005b_2b70,
    }
}

/// The game function behind each remove handler.
pub fn remove_address(h: Remove) -> u32 {
    match h {
        Remove::Ability => 0x005a_dcf0,
        Remove::Armor => 0x005a_e260,
        Remove::Enhancement => 0x005a_b1f0,
        Remove::AttackPenalty => 0x005a_d6c0,
        Remove::BonusFeat => 0x005a_f980,
        Remove::Damage => 0x005a_c870,
        Remove::DamageImmunity => 0x005a_fc10,
        Remove::DamagePenalty => 0x005b_01e0,
        Remove::Reduction => 0x005b_0660,
        Remove::Resistance => 0x005b_0990,
        Remove::Vulnerability => 0x005b_0cc0,
        Remove::AbilityDown => 0x005b_1060,
        Remove::AcDown => 0x005b_14c0,
        Remove::SkillDown => 0x005b_1840,
        Remove::Immunity => 0x005b_1d00,
        Remove::ForceResistance => 0x005a_e680,
        Remove::ImprovedSaves => 0x005a_e8e0,
        Remove::Light => 0x005a_dad0,
        Remove::ReducedSaves => 0x005a_ea60,
        Remove::Regeneration => 0x005b_2340,
        Remove::Skill => 0x005b_2080,
        Remove::Attack => 0x005a_cfc0,
        Remove::TrueSeeing => 0x005a_f290,
        Remove::Freedom => 0x005a_f710,
        Remove::SpecialWalk => 0x005a_f020,
        Remove::DeflectUp => 0x005b_2560,
        Remove::DeflectDown => 0x005b_2780,
        Remove::Disguise => 0x005b_2980,
        Remove::Dampen => 0x005b_2a90,
        Remove::DexBonus => 0x005b_2bc0,
    }
}

/// Whether a property counts: no upgrade slot needed (0xff), or the slot's upgrade fitted.
pub fn live(property: &Property, upgrades: u32) -> bool {
    property.upgrade_type == 0xff || (1u32.wrapping_shl(property.upgrade_type as u32 & 0x1f) & upgrades) != 0
}

/// `CSWSItem::ApplyItemProperties(creature, slot, loading)`: every live passive
/// property through the apply dispatcher.
pub fn apply_item_properties<W: PropertyWorld + ?Sized>(w: &mut W, item: W::Item, creature: W::Creature, slot: u32, loading: u32) -> Answer<()> {
    if !w.has_ai_master() {
        return Ok(());
    }
    let upgrades = w.item_upgrades(item);
    for property in w.passive_properties(item) {
        if live(&property, upgrades) {
            dispatch_apply(w, Call { item, property, creature, slot, loading })?;
        }
    }
    Ok(())
}

/// `RemoveItemProperties(creature, slot)`: every live passive property through
/// the remove dispatcher, then the creator sweep.
pub fn remove_item_properties<W: PropertyWorld + ?Sized>(w: &mut W, item: W::Item, creature: W::Creature, slot: u32) -> Answer<()> {
    if w.has_ai_master() {
        let upgrades = w.item_upgrades(item);
        for property in w.passive_properties(item) {
            if live(&property, upgrades) {
                dispatch_remove(w, Call { item, property, creature, slot, loading: 0 })?;
            }
        }
    }
    let id = w.item_id(item);
    creator_sweep(w, creature, id)
}

/// on the creature: each effect whose creator is `id` is removed
/// (RemoveEffect); the index steps on after each, skipping the effect that slid into its place.
pub fn creator_sweep<W: PropertyWorld + ?Sized>(w: &mut W, creature: W::Creature, id: u32) -> Answer<()> {
    let mut i = 0usize;
    loop {
        let list = w.effects(creature)?;
        let Some(&e) = list.get(i) else { return Ok(()) };
        if w.effect_creator(e) == id {
            let before = list.len();
            w.remove_effect(creature, e)?;
            if w.effects(creature)?.len() < before {
                continue;
            }
        }
        i += 1;
    }
}

/// virtual method: the type's apply handler, 0 for a type past the table or without one.
pub fn dispatch_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: Call<W::Creature, W::Item>) -> Answer<u32> {
    if c.property.kind >= TABLE_TYPES {
        return Ok(0);
    }
    match apply_handler(c.property.kind) {
        Some(h) => run_apply(w, h, &c),
        None => Ok(0),
    }
}

/// virtual method: the type's remove handler, 0 for none.
pub fn dispatch_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: Call<W::Creature, W::Item>) -> Answer<u32> {
    if c.property.kind >= TABLE_TYPES {
        return Ok(0);
    }
    match remove_handler(c.property.kind) {
        Some(h) => run_remove(w, h, &c),
        None => Ok(0),
    }
}

/// One apply handler. Each answers 0.
pub fn run_apply<W: PropertyWorld + ?Sized>(w: &mut W, h: Apply, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    match h {
        Apply::Ability => ability_apply(w, c, ty::ABILITY_UP, COST_BONUS, false),
        Apply::AbilityDown => ability_apply(w, c, ty::ABILITY_DOWN, COST_NEG10, true),
        Apply::Armor => armor_apply(w, c),
        Apply::Enhancement => enhancement_apply(w, c),
        Apply::AttackPenalty => attack_penalty_apply(w, c),
        Apply::BonusFeat => bonus_feat_apply(w, c),
        Apply::Damage => damage_apply(w, c),
        Apply::DamageImmunity => damage_immunity_apply(w, c),
        Apply::DamagePenalty => damage_penalty_apply(w, c),
        Apply::Reduction => reduction_apply(w, c),
        Apply::Resistance => typed_amount_apply(w, c, ty::DAMAGE_RESISTANCE, COST_RESIST),
        Apply::Vulnerability => typed_amount_apply(w, c, ty::DAMAGE_IMMUNITY_DOWN, COST_DAMVUL),
        Apply::AcDown => ac_down_apply(w, c),
        Apply::SkillDown => skill_down_apply(w, c),
        Apply::Immunity => immunity_apply(w, c),
        Apply::ForceResistance => force_resistance_apply(w, c),
        Apply::ImprovedSaves => saves_apply(w, c, COST_BONUS),
        Apply::ReducedSaves => saves_apply(w, c, COST_NEG5),
        Apply::Light => light_apply(w, c),
        Apply::Regeneration => regeneration_apply(w, c),
        Apply::Skill => skill_apply(w, c),
        Apply::Attack => attack_apply(w, c),
        Apply::TrueSeeing => true_seeing_apply(w, c),
        Apply::Freedom => freedom_apply(w, c),
        Apply::SpecialWalk => special_walk_apply(w, c),
        Apply::DeflectUp => deflect_apply(w, c, ty::DEFLECT_UP),
        Apply::DeflectDown => deflect_apply(w, c, ty::DEFLECT_DOWN),
        Apply::Disguise => disguise_apply(w, c),
        Apply::Dampen => {
            dampen(w, c.creature, true);
            Ok(0)
        }
        Apply::DoorCutting => item_flag(w, c, ItemFlag::DoorCutting),
        Apply::DoorSabering => item_flag(w, c, ItemFlag::DoorSabering),
        Apply::Sniper => item_flag(w, c, ItemFlag::Sniper),
        Apply::RapidShot => item_flag(w, c, ItemFlag::RapidShot),
        Apply::DexBonus => dex_bonus(w, c, 1),
    }
}

/// One remove handler. Each answers 0.
pub fn run_remove<W: PropertyWorld + ?Sized>(w: &mut W, h: Remove, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    match h {
        Remove::Ability => ability_remove(w, c, ty::ABILITY_UP, COST_BONUS, false),
        Remove::AbilityDown => ability_remove(w, c, ty::ABILITY_DOWN, COST_NEG10, true),
        Remove::Armor => armor_remove(w, c),
        Remove::Enhancement => enhancement_remove(w, c),
        Remove::AttackPenalty => attack_penalty_remove(w, c),
        Remove::BonusFeat => bonus_feat_remove(w, c),
        Remove::Damage => damage_remove(w, c),
        Remove::DamageImmunity => damage_immunity_remove(w, c),
        Remove::DamagePenalty => damage_penalty_remove(w, c),
        Remove::Reduction => reduction_remove(w, c),
        Remove::Resistance => typed_amount_remove(w, c, ty::DAMAGE_RESISTANCE, COST_RESIST, Some(ty::DAMAGE_RESISTANCE)),
        Remove::Vulnerability => typed_amount_remove(w, c, ty::DAMAGE_IMMUNITY_DOWN, COST_DAMVUL, None),
        Remove::AcDown => ac_down_remove(w, c),
        Remove::SkillDown => skill_down_remove(w, c),
        Remove::Immunity => immunity_remove(w, c),
        Remove::ForceResistance => force_resistance_remove(w, c),
        Remove::ImprovedSaves => saves_remove(w, c, COST_BONUS),
        Remove::ReducedSaves => saves_remove(w, c, COST_NEG5),
        Remove::Light => Ok(0),
        Remove::Regeneration => regeneration_remove(w, c),
        Remove::Skill => skill_remove(w, c),
        Remove::Attack => attack_remove(w, c),
        Remove::TrueSeeing => true_seeing_remove(w, c),
        Remove::Freedom => freedom_remove(w, c),
        Remove::SpecialWalk => special_walk_remove(w, c),
        Remove::DeflectUp => deflect_remove(w, c, ty::DEFLECT_UP),
        Remove::DeflectDown => deflect_remove(w, c, ty::DEFLECT_DOWN),
        Remove::Disguise => disguise_remove(w, c),
        Remove::Dampen => {
            dampen(w, c.creature, false);
            Ok(0)
        }
        Remove::DexBonus => dex_bonus(w, c, -1),
    }
}

// --- the values ---------------------------------------------------------------------------------

/// A cost table a handler reads its amount from: the IPRP cost table (iprp_costtable.2da row)
/// and the column it names (most say "Value"; the damage reduction and resistance handlers
/// "Amount": IPRP_SOAKCOST and IPRP_RESISTCOST have no Value column).
#[derive(Clone, Copy, Debug)]
pub struct CostColumn {
    pub table: u8,
    pub column: &'static [u8],
}

/// IPRP_BONUSCOST: ability, armor and improved saves.
pub const COST_BONUS: CostColumn = CostColumn { table: 1, column: b"Value" };
/// IPRP_SOAKCOST: damage reduction ("Amount").
pub const COST_SOAK: CostColumn = CostColumn { table: 6, column: b"Amount" };
/// IPRP_RESISTCOST: damage resistance ("Amount").
pub const COST_RESIST: CostColumn = CostColumn { table: 7, column: b"Amount" };
/// IPRP_SRCOST: Force resistance.
pub const COST_SR: CostColumn = CostColumn { table: 0xb, column: b"Value" };
/// IPRP_NEG5COST: attack, damage, AC and save penalties.
pub const COST_NEG5: CostColumn = CostColumn { table: 0x14, column: b"Value" };
/// IPRP_NEG10COST: ability and skill penalties.
pub const COST_NEG10: CostColumn = CostColumn { table: 0x15, column: b"Value" };
/// IPRP_DAMVULCOST: damage vulnerability.
pub const COST_DAMVUL: CostColumn = CostColumn { table: 0x16, column: b"Value" };
/// The column the damage immunity handlers read from the property's own cost table, and the
/// one the enhancement and attack bonus handlers read from IPRP_MeleeCost.
pub const OWN_TABLE_COLUMN: &[u8] = b"Value";
pub const MELEE_COLUMN: &[u8] = b"Value";

/// GetIPRPCostTable(table) then GetINTEntry(row, column) into a local the game never set
/// first: a table that isn't there (the game reads through null) or a cell that leaves the
/// local unset is Left.
fn cost_value<W: PropertyWorld + ?Sized>(w: &W, cost: CostColumn, row: u16) -> Answer<i32> {
    if !w.cost_table_present(cost.table)? {
        return Err(Left);
    }
    w.cost_table_int(cost.table, row as i32, cost.column)?.0.need()
}

/// IPRP_MeleeCost's Value at a row (the enhancement and attack bonus handlers).
fn melee_value<W: PropertyWorld + ?Sized>(w: &W, row: u16) -> Answer<i32> {
    w.melee_cost_int(row as i32, MELEE_COLUMN)?.0.need()
}

/// The "any race" byte, as SetInteger gets it.
fn any_race<W: PropertyWorld + ?Sized>(w: &W) -> Answer<i32> {
    Ok(w.any_race()? as i32)
}

/// CSWSItem::GetDamageFlags: the base item's damage flags, 1 for none.
fn damage_flags<W: PropertyWorld + ?Sized>(w: &W, item: W::Item) -> Answer<i32> {
    let flags = w.base_damage_flags(item)?;
    Ok(if flags == 0 { 1 } else { flags })
}

/// The attack/damage kind a slot gives: right
/// hand 1, left 2, the creature weapon slots (CWEAPON_L, _R, _B: 0x4000, 0x8000, 0x10000) 3-5
/// the gloves slot (8) 7; none for the rest, the second weapon set's included.
pub fn slot_kind(slot: u32) -> Option<i32> {
    match slot {
        0x10 => Some(1),
        0x20 => Some(2),
        0x4000 => Some(3),
        0x8000 => Some(4),
        0x1_0000 => Some(5),
        8 => Some(7),
        _ => None,
    }
}

/// The second weapon set's slots, which Enhancement and Damage skip.
const SECOND_SET: [u32; 2] = [0x4_0000, 0x8_0000];

/// The six abilities by subtype: 0-5 themselves.
fn ability(subtype: u16) -> Option<i32> {
    (subtype <= 5).then_some(subtype as i32)
}

// --- building and walking ----------------------------------------------------------------------

/// The subtype's duration bits set to equipped (the handlers' `& 0xfff8 | 3`).
fn set_equipped<W: PropertyWorld + ?Sized>(w: &mut W, e: W::Effect) {
    let s = w.effect_subtype(e);
    w.set_effect_subtype(e, s & !7 | DURATION_EQUIPPED);
}

/// An equipped effect from the item: CGameEffect(1), the type, duration 3, the creator.
fn equipped<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16) -> Answer<W::Effect> {
    let e = w.new_effect(true)?;
    w.set_effect_type(e, kind);
    set_equipped(w, e);
    let id = w.item_id(c.item);
    w.set_effect_creator(e, id)?;
    Ok(e)
}

/// The type, the equipped duration and the creator on an effect made earlier.
fn fill<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, e: W::Effect, kind: u16) -> Answer<()> {
    w.set_effect_type(e, kind);
    set_equipped(w, e);
    let id = w.item_id(c.item);
    w.set_effect_creator(e, id)
}

/// The double-bladed weapon's copy (WeaponWield 3), integer `at` = 2, applied first; then the
/// effect.
fn apply_with_copy<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, e: W::Effect, at: usize) -> Answer<()> {
    if w.base_wield(c.item)? == 3 {
        let copy = w.copy_effect(e)?;
        w.set_effect_integer(copy, at, 2);
        w.apply_effect(c.creature, copy, c.loading, 0)?;
    }
    w.apply_effect(c.creature, e, c.loading, 0)
}

/// An effect of the type, equipped, from the item.
fn from_item<W: PropertyWorld + ?Sized>(w: &W, e: W::Effect, kind: u16, c: &Call<W::Creature, W::Item>) -> bool {
    w.effect_type(e) == kind && w.effect_subtype(e) & 7 == DURATION_EQUIPPED && w.effect_creator(e) == w.item_id(c.item)
}

/// What a walk does at an effect.
enum Visit {
    Next,
    /// RemoveEffectById(this effect's id), then answer 0.
    RemoveAndReturn,
    /// RemoveEffectById, then start again from the first index.
    RemoveAndRestart,
}

/// A remove handler's walk: from the stats' first index of `start`'s run (or 0), over the list
/// as it then is, stopping at its end or (with `stop`) at an effect of a type above it.
fn walk<W: PropertyWorld + ?Sized>(
    w: &mut W,
    c: &Call<W::Creature, W::Item>,
    start: Option<u16>,
    stop: Option<u16>,
    mut visit: impl FnMut(&W, W::Effect) -> Answer<Visit>,
) -> Answer<u32> {
    let first = |w: &W| -> Answer<usize> {
        match start {
            Some(kind) => Ok(w.first_index(c.creature, kind)? as usize),
            None => Ok(0),
        }
    };
    let mut i = first(w)?;
    loop {
        let list = w.effects(c.creature)?;
        let Some(&e) = list.get(i) else { return Ok(0) };
        if stop.is_some_and(|s| w.effect_type(e) > s) {
            return Ok(0);
        }
        match visit(w, e)? {
            Visit::Next => i += 1,
            Visit::RemoveAndReturn => {
                let id = w.effect_id(e);
                w.remove_effect_by_id(c.creature, id)?;
                return Ok(0);
            }
            Visit::RemoveAndRestart => {
                let id = w.effect_id(e);
                w.remove_effect_by_id(c.creature, id)?;
                i = first(w)?;
            }
        }
    }
}

/// The attack kind check of the enhancement and attack removals (the slot's kind in integer
/// `at`; a slot with none matches nothing).
fn kind_matches<W: PropertyWorld + ?Sized>(w: &W, e: W::Effect, at: usize, slot: u32) -> Answer<bool> {
    match slot_kind(slot) {
        Some(k) => Ok(w.effect_integer(e, at)? == k),
        None => Ok(false),
    }
}

/// The "alignment group" integers some handlers set: subtype 1 -> int 3 = 1, 2 -> int 4 = 2,
/// 3 -> int 4 = 3.
fn set_alignment<W: PropertyWorld + ?Sized>(w: &mut W, e: W::Effect, subtype: u16) {
    match subtype {
        1 => w.set_effect_integer(e, 3, 1),
        2 => w.set_effect_integer(e, 4, 2),
        3 => w.set_effect_integer(e, 4, 3),
        _ => {}
    }
}

/// The matching check for those integers.
fn alignment_matches<W: PropertyWorld + ?Sized>(w: &W, e: W::Effect, subtype: u16) -> Answer<bool> {
    Ok(match subtype {
        1 => w.effect_integer(e, 3)? == 1,
        2 => w.effect_integer(e, 4)? == 2,
        3 => w.effect_integer(e, 4)? == 3,
        _ => true,
    })
}

// --- the handlers -----------------------------------------------------------------------------

/// Ability and Decrease ability: cost table 1's Value
/// (IPRP_NEG10COST's, negated, for 19; 0: nothing made), then ability+ (36) / ability- (37):
/// the ability by subtype (int 0, unset past 5), the value (int 1).
fn ability_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16, cost: CostColumn, negated: bool) -> Answer<u32> {
    let value = cost_value(w, cost, c.property.cost_value)?;
    let value = if negated { value.wrapping_neg() } else { value };
    if value == 0 {
        return Ok(0);
    }
    let e = equipped(w, c, kind)?;
    if let Some(which) = ability(c.property.subtype) {
        w.set_effect_integer(e, 0, which);
    }
    w.set_effect_integer(e, 1, value);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Their removals: from the ability index, stopping past the
/// type: one from the item with the value and (subtypes 0-5) the ability.
fn ability_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16, cost: CostColumn, negated: bool) -> Answer<u32> {
    let value = cost_value(w, cost, c.property.cost_value)?;
    let value = if negated { value.wrapping_neg() } else { value };
    let which = ability(c.property.subtype);
    walk(w, c, Some(ty::ABILITY_UP), Some(kind), |w, e| {
        if !from_item(w, e, kind, c) || w.effect_integer(e, 1)? != value {
            return Ok(Visit::Next);
        }
        if let Some(a) = which
            && w.effect_integer(e, 0)? != a
        {
            return Ok(Visit::Next);
        }
        Ok(Visit::RemoveAndReturn)
    })
}

/// Armor: one effect made first; cost table 1's Value (0: destroyed). AC+
/// (48): the base item's AC_Enchant (the AC type, int 0), the value, 0x4007 (int 5: every
/// damage type), "any race"; the alignment group (2, subtypes 1-3, int 4), damage type (3, int
/// 5) or race (4, int 2).
fn armor_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = w.new_effect(true)?;
    let value = cost_value(w, COST_BONUS, c.property.cost_value)?;
    if value == 0 {
        w.discard_effect(e);
        return Ok(0);
    }
    fill(w, c, e, ty::AC_UP)?;
    let ac_type = w.base_ac_enchant(c.item)? as i32;
    w.set_effect_integer(e, 0, ac_type);
    w.set_effect_integer(e, 1, value);
    w.set_effect_integer(e, 5, 0x4007);
    w.set_effect_integer(e, 2, any_race(w)?);
    let subtype = c.property.subtype;
    match c.property.kind {
        2 if subtype != 0 && subtype <= 3 => w.set_effect_integer(e, 4, subtype as i32),
        3 => w.set_effect_integer(e, 5, subtype as i32),
        4 => w.set_effect_integer(e, 2, subtype as i32),
        _ => {}
    }
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Armor removal: from the AC index, stopping past 48: an AC+ from the item with
/// the AC type and value, then (2) the alignment group (any for subtypes 0 or above 3), (4) the
/// race, (3) the damage type.
fn armor_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_BONUS, c.property.cost_value)?;
    let ac_type = w.base_ac_enchant(c.item)? as i32;
    let (kind, subtype) = (c.property.kind, c.property.subtype);
    walk(w, c, Some(ty::AC_UP), Some(ty::AC_UP), |w, e| {
        if !from_item(w, e, ty::AC_UP, c) || w.effect_integer(e, 0)? != ac_type || w.effect_integer(e, 1)? != value {
            return Ok(Visit::Next);
        }
        let ok = match kind {
            2 => subtype == 0 || subtype > 3 || w.effect_integer(e, 4)? == subtype as i32,
            4 => w.effect_integer(e, 2)? == subtype as i32,
            3 => w.effect_integer(e, 5)? == subtype as i32,
            _ => true,
        };
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Enhancement: not for the second weapon set's slots. Two effects are made
/// first (ids taken), then IPRP_MeleeCost's Value at the cost value; 0 leaks both. Attack+
/// (10): the value, the slot's attack kind (int 1), "any race" (int 2), the alignment group (6)
/// or race (7, int 2); the double-bladed copy (int 1 = 2) first. Damage+ (13): the kind in int
/// 5, the value, the weapon's damage flags (int 1), the same race/alignment, the same copy (int
/// 5 = 2).
fn enhancement_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    if SECOND_SET.contains(&c.slot) {
        return Ok(0);
    }
    let attack = w.new_effect(true)?;
    let damage = w.new_effect(true)?;
    let value = melee_value(w, c.property.cost_value)?;
    if value == 0 {
        w.leak_effect(attack);
        w.leak_effect(damage);
        return Ok(0);
    }
    let (kind, subtype) = (c.property.kind, c.property.subtype);
    fill(w, c, attack, ty::ATTACK_UP)?;
    w.set_effect_integer(attack, 0, value);
    if let Some(k) = slot_kind(c.slot) {
        w.set_effect_integer(attack, 1, k);
    }
    w.set_effect_integer(attack, 2, any_race(w)?);
    match kind {
        6 => set_alignment(w, attack, subtype),
        7 => w.set_effect_integer(attack, 2, subtype as i32),
        _ => {}
    }
    apply_with_copy(w, c, attack, 1)?;
    fill(w, c, damage, ty::DAMAGE_UP)?;
    if let Some(k) = slot_kind(c.slot) {
        w.set_effect_integer(damage, 5, k);
    }
    w.set_effect_integer(damage, 0, value);
    let flags = damage_flags(w, c.item)?;
    w.set_effect_integer(damage, 1, flags);
    w.set_effect_integer(damage, 2, any_race(w)?);
    match kind {
        6 => set_alignment(w, damage, subtype),
        7 => w.set_effect_integer(damage, 2, subtype as i32),
        _ => {}
    }
    apply_with_copy(w, c, damage, 5)?;
    Ok(0)
}

/// Enhancement removal: from the attack index, stopping past 13: an attack+ from
/// the item with the value, the slot's kind, "any race" (5, 6) and the alignment (6) or race
/// (7) is removed and the walk starts again; then the first matching damage+ (sharing a damage
/// flag with the weapon) is removed and the walk ends.
fn enhancement_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = melee_value(w, c.property.cost_value)?;
    let (kind, subtype, race) = (c.property.kind, c.property.subtype, any_race(w)?);
    let flags = damage_flags(w, c.item)?;
    let rest = |w: &W, e: W::Effect| -> Answer<bool> {
        if matches!(kind, 5 | 6) && w.effect_integer(e, 2)? != race {
            return Ok(false);
        }
        match kind {
            6 => alignment_matches(w, e, subtype),
            7 => Ok(w.effect_integer(e, 2)? == subtype as i32),
            _ => Ok(true),
        }
    };
    walk(w, c, Some(ty::ATTACK_UP), Some(ty::DAMAGE_UP), |w, e| {
        if from_item(w, e, ty::ATTACK_UP, c) && w.effect_integer(e, 0)? == value {
            if !kind_matches(w, e, 1, c.slot)? || !rest(w, e)? {
                return Ok(Visit::Next);
            }
            return Ok(Visit::RemoveAndRestart);
        }
        if from_item(w, e, ty::DAMAGE_UP, c) && w.effect_integer(e, 0)? == value {
            if !kind_matches(w, e, 5, c.slot)? || w.effect_integer(e, 1)? & flags == 0 || !rest(w, e)? {
                return Ok(Visit::Next);
            }
            return Ok(Visit::RemoveAndReturn);
        }
        Ok(Visit::Next)
    })
}

/// Damage: one effect made first; not for the second weapon set (it's
/// destroyed); the cost value itself (0: destroyed). Damage+ (13): the cost value, the damage
/// type bit (11: 1 << subtype, else 1 << param 1 value), the slot's kind (int 5), "any race"
/// the alignment group (12) or race (13, int 2); the double-bladed copy (int 5 = 2) first.
fn damage_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = w.new_effect(true)?;
    if SECOND_SET.contains(&c.slot) {
        w.discard_effect(e);
        return Ok(0);
    }
    let value = c.property.cost_value as i32;
    if value == 0 {
        w.discard_effect(e);
        return Ok(0);
    }
    let (kind, subtype) = (c.property.kind, c.property.subtype);
    fill(w, c, e, ty::DAMAGE_UP)?;
    w.set_effect_integer(e, 0, value);
    let bit = if kind == 11 { subtype as u8 } else { c.property.param1_value };
    w.set_effect_integer(e, 1, 1i32.wrapping_shl(bit as u32));
    if let Some(k) = slot_kind(c.slot) {
        w.set_effect_integer(e, 5, k);
    }
    w.set_effect_integer(e, 2, any_race(w)?);
    match kind {
        12 => set_alignment(w, e, subtype),
        13 => w.set_effect_integer(e, 2, subtype as i32),
        _ => {}
    }
    apply_with_copy(w, c, e, 5)?;
    Ok(0)
}

/// Damage removal: from the damage index, stopping past 13: a damage+ from the
/// item with the cost value, the slot's kind (int 5), the type bit, "any race" (11, 12) and the
/// alignment (12) or race (13).
fn damage_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let (kind, subtype, value, race) = (c.property.kind, c.property.subtype, c.property.cost_value as i32, any_race(w)?);
    let bit = if kind == 11 { subtype as u8 } else { c.property.param1_value };
    walk(w, c, Some(ty::DAMAGE_UP), Some(ty::DAMAGE_UP), |w, e| {
        if !from_item(w, e, ty::DAMAGE_UP, c) || w.effect_integer(e, 0)? != value {
            return Ok(Visit::Next);
        }
        if !kind_matches(w, e, 5, c.slot)? || w.effect_integer(e, 1)? != 1i32.wrapping_shl(bit as u32) {
            return Ok(Visit::Next);
        }
        if matches!(kind, 11 | 12) && w.effect_integer(e, 2)? != race {
            return Ok(Visit::Next);
        }
        let ok = match kind {
            12 => alignment_matches(w, e, subtype)?,
            13 => w.effect_integer(e, 2)? == subtype as i32,
            _ => true,
        };
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Attack bonus: one effect made first; IPRP_MeleeCost's Value (0: the
/// effect leaks). Attack+ with the value, the slot's kind, "any race", the alignment group (39)
/// or race (40); the double-bladed copy (int 1 = 2) first.
fn attack_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = w.new_effect(true)?;
    let value = melee_value(w, c.property.cost_value)?;
    if value == 0 {
        w.leak_effect(e);
        return Ok(0);
    }
    let (kind, subtype) = (c.property.kind, c.property.subtype);
    fill(w, c, e, ty::ATTACK_UP)?;
    w.set_effect_integer(e, 0, value);
    if let Some(k) = slot_kind(c.slot) {
        w.set_effect_integer(e, 1, k);
    }
    w.set_effect_integer(e, 2, any_race(w)?);
    match kind {
        39 => set_alignment(w, e, subtype),
        40 => w.set_effect_integer(e, 2, subtype as i32),
        _ => {}
    }
    apply_with_copy(w, c, e, 1)?;
    Ok(0)
}

/// Attack bonus removal: from the attack index, stopping past 10: an attack+
/// from the item with the value, the slot's kind, "any race" (38, 39), alignment (39) or race
/// (40).
fn attack_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = melee_value(w, c.property.cost_value)?;
    let (kind, subtype, race) = (c.property.kind, c.property.subtype, any_race(w)?);
    walk(w, c, Some(ty::ATTACK_UP), Some(ty::ATTACK_UP), |w, e| {
        if !from_item(w, e, ty::ATTACK_UP, c) || w.effect_integer(e, 0)? != value || !kind_matches(w, e, 1, c.slot)? {
            return Ok(Visit::Next);
        }
        if matches!(kind, 38 | 39) && w.effect_integer(e, 2)? != race {
            return Ok(Visit::Next);
        }
        let ok = match kind {
            39 => alignment_matches(w, e, subtype)?,
            40 => w.effect_integer(e, 2)? == subtype as i32,
            _ => true,
        };
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Attack penalty: one effect made first; minus IPRP_NEG5COST's Value (0:
/// destroyed). Attack- (11): the value, "any race", the slot's kind; the double-bladed copy.
fn attack_penalty_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = w.new_effect(true)?;
    let value = cost_value(w, COST_NEG5, c.property.cost_value)?.wrapping_neg();
    if value == 0 {
        w.discard_effect(e);
        return Ok(0);
    }
    fill(w, c, e, ty::ATTACK_DOWN)?;
    w.set_effect_integer(e, 0, value);
    w.set_effect_integer(e, 2, any_race(w)?);
    if let Some(k) = slot_kind(c.slot) {
        w.set_effect_integer(e, 1, k);
    }
    apply_with_copy(w, c, e, 1)?;
    Ok(0)
}

/// Attack penalty removal: from the attack index, stopping past 14: an attack-
/// from the item with the value, "any race" and the slot's kind.
fn attack_penalty_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_NEG5, c.property.cost_value)?.wrapping_neg();
    let race = any_race(w)?;
    walk(w, c, Some(ty::ATTACK_UP), Some(ty::DAMAGE_DOWN), |w, e| {
        let ok = from_item(w, e, ty::ATTACK_DOWN, c) && w.effect_integer(e, 0)? == value && w.effect_integer(e, 2)? == race && kind_matches(w, e, 1, c.slot)?;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Damage penalty: one effect made first; minus IPRP_NEG5COST's Value (0:
/// destroyed). Damage- (14): the slot's kind (int 5), the value, the weapon's damage flags
/// "any race"; the double-bladed copy (int 5 = 2).
fn damage_penalty_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = w.new_effect(true)?;
    let value = cost_value(w, COST_NEG5, c.property.cost_value)?.wrapping_neg();
    if value == 0 {
        w.discard_effect(e);
        return Ok(0);
    }
    fill(w, c, e, ty::DAMAGE_DOWN)?;
    if let Some(k) = slot_kind(c.slot) {
        w.set_effect_integer(e, 5, k);
    }
    w.set_effect_integer(e, 0, value);
    let flags = damage_flags(w, c.item)?;
    w.set_effect_integer(e, 1, flags);
    w.set_effect_integer(e, 2, any_race(w)?);
    apply_with_copy(w, c, e, 5)?;
    Ok(0)
}

/// Damage penalty removal: from the attack index (not the damage one), stopping
/// past 14: a damage- from the item with the value, "any race", the slot's kind and a damage
/// flag shared with the weapon.
fn damage_penalty_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_NEG5, c.property.cost_value)?.wrapping_neg();
    let (race, flags) = (any_race(w)?, damage_flags(w, c.item)?);
    walk(w, c, Some(ty::ATTACK_UP), Some(ty::DAMAGE_DOWN), |w, e| {
        let ok = from_item(w, e, ty::DAMAGE_DOWN, c)
            && w.effect_integer(e, 0)? == value
            && w.effect_integer(e, 2)? == race
            && kind_matches(w, e, 5, c.slot)?
            && w.effect_integer(e, 1)? & flags != 0;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Decrease AC: minus IPRP_NEG5COST's Value (0: nothing). AC- (49): the
/// subtype (the AC type), the value, "any race", 0x4007.
fn ac_down_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_NEG5, c.property.cost_value)?.wrapping_neg();
    if value == 0 {
        return Ok(0);
    }
    let e = equipped(w, c, ty::AC_DOWN)?;
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    w.set_effect_integer(e, 1, value);
    w.set_effect_integer(e, 2, any_race(w)?);
    w.set_effect_integer(e, 5, 0x4007);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Decrease AC removal: from the AC index, stopping past 49.
fn ac_down_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_NEG5, c.property.cost_value)?.wrapping_neg();
    let (subtype, race) = (c.property.subtype as i32, any_race(w)?);
    walk(w, c, Some(ty::AC_UP), Some(ty::AC_DOWN), |w, e| {
        let ok = from_item(w, e, ty::AC_DOWN, c) && w.effect_integer(e, 0)? == subtype && w.effect_integer(e, 1)? == value && w.effect_integer(e, 2)? == race;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Skill: the cost value itself (0 or less: nothing). Skill+ (55): the
/// skill, the value, "any race".
fn skill_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = c.property.cost_value as i32;
    if value <= 0 {
        return Ok(0);
    }
    let e = equipped(w, c, ty::SKILL_UP)?;
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    w.set_effect_integer(e, 1, value);
    w.set_effect_integer(e, 2, any_race(w)?);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Skill removal: from the attack index (the game's), stopping past 55: a skill+
/// from the item with the skill and value.
fn skill_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let (subtype, value) = (c.property.subtype as i32, c.property.cost_value as i32);
    walk(w, c, Some(ty::ATTACK_UP), Some(ty::SKILL_UP), |w, e| {
        let ok = from_item(w, e, ty::SKILL_UP, c) && w.effect_integer(e, 0)? == subtype && w.effect_integer(e, 1)? == value;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Decreased skill: minus IPRP_NEG10COST's Value (0: nothing). Skill- (56):
/// the skill, the value, "any race".
fn skill_down_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_NEG10, c.property.cost_value)?.wrapping_neg();
    if value == 0 {
        return Ok(0);
    }
    let e = equipped(w, c, ty::SKILL_DOWN)?;
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    w.set_effect_integer(e, 1, value);
    w.set_effect_integer(e, 2, any_race(w)?);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Decreased skill removal: from the skill index, stopping past 56.
fn skill_down_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_NEG10, c.property.cost_value)?.wrapping_neg();
    let (subtype, race) = (c.property.subtype as i32, any_race(w)?);
    walk(w, c, Some(ty::SKILL_UP), Some(ty::SKILL_DOWN), |w, e| {
        let ok = from_item(w, e, ty::SKILL_DOWN, c) && w.effect_integer(e, 0)? == subtype && w.effect_integer(e, 1)? == value && w.effect_integer(e, 2)? == race;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Improved/reduced saves (26, 27 with cost table 1; 33, 34 with table 0x14
/// ): the Value (0: nothing), then : save+ (26) for a positive value
/// save- (27) with it negated for a negative one; the save kind (subtypes 1-3, int 1), the
/// value, 0 (int 2), "any race" (int 3).
fn saves_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, table: CostColumn) -> Answer<u32> {
    let value = cost_value(w, table, c.property.cost_value)?;
    if value == 0 {
        return Ok(0);
    }
    let e = w.new_effect(true)?;
    let (kind, amount) = if value < 0 { (ty::SAVE_DOWN, value.wrapping_neg()) } else { (ty::SAVE_UP, value) };
    fill(w, c, e, kind)?;
    if let s @ 1..=3 = c.property.subtype {
        w.set_effect_integer(e, 1, s as i32);
    }
    w.set_effect_integer(e, 0, amount);
    w.set_effect_integer(e, 2, 0);
    w.set_effect_integer(e, 3, any_race(w)?);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Removes the matching saving-throw increase or decrease effect created by this item.
fn saves_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, table: CostColumn) -> Answer<u32> {
    let value = cost_value(w, table, c.property.cost_value)?;
    if value == 0 {
        return Ok(0);
    }
    let (kind, amount) = if value < 0 { (ty::SAVE_DOWN, value.wrapping_neg()) } else { (ty::SAVE_UP, value) };
    let save_kind = if (1..=3).contains(&c.property.subtype) { c.property.subtype as i32 } else { 0 };
    let race = any_race(w)?;
    walk(w, c, Some(ty::SAVE_UP), Some(ty::SAVE_DOWN), |w, e| {
        let ok = from_item(w, e, kind, c)
            && w.effect_integer(e, 0)? == amount
            && w.effect_integer(e, 1)? == save_kind
            && w.effect_integer(e, 2)? == 0
            && w.effect_integer(e, 3)? == race;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Improved Force resistance: IPRP_SRCOST's Value (0: nothing). Force
/// resistance+ (33) with it.
fn force_resistance_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_SR, c.property.cost_value)?;
    if value == 0 {
        return Ok(0);
    }
    let e = equipped(w, c, ty::FORCE_RESISTANCE_UP)?;
    w.set_effect_integer(e, 0, value);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Its removal: from the Force resistance index, stopping past 33.
fn force_resistance_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_SR, c.property.cost_value)?;
    walk(w, c, Some(ty::FORCE_RESISTANCE_UP), Some(ty::FORCE_RESISTANCE_UP), |w, e| {
        let ok = from_item(w, e, ty::FORCE_RESISTANCE_UP, c) && w.effect_integer(e, 0)? == value;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Damage reduced: damage reduction (12) with IPRP_SOAKCOST's Amount and the
/// subtype + 1 (no zero check).
fn reduction_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = equipped(w, c, ty::DAMAGE_REDUCTION)?;
    let value = cost_value(w, COST_SOAK, c.property.cost_value)?;
    w.set_effect_integer(e, 0, value);
    w.set_effect_integer(e, 1, c.property.subtype as i32 + 1);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Its removal: from the reduction index, stopping past 12.
fn reduction_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = cost_value(w, COST_SOAK, c.property.cost_value)?;
    let subtype = c.property.subtype as i32 + 1;
    walk(w, c, Some(ty::DAMAGE_REDUCTION), Some(ty::DAMAGE_REDUCTION), |w, e| {
        let ok = from_item(w, e, ty::DAMAGE_REDUCTION, c) && w.effect_integer(e, 0)? == value && w.effect_integer(e, 1)? == subtype;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Damage resist: damage resistance (2): the type bit, IPRP_RESISTCOST's
/// Amount. Damage vulnerability: damage immunity- (17): the type bit
/// IPRP_DAMVULCOST's Value.
fn typed_amount_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16, cost: CostColumn) -> Answer<u32> {
    let e = equipped(w, c, kind)?;
    let value = cost_value(w, cost, c.property.cost_value)?;
    w.set_effect_integer(e, 0, 1i32.wrapping_shl(c.property.subtype as u32));
    w.set_effect_integer(e, 1, value);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Their removals: the resistance's from the resistance index, stopping past 2
/// the vulnerability's from 0, stopping past 17.
fn typed_amount_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16, cost: CostColumn, start: Option<u16>) -> Answer<u32> {
    let value = cost_value(w, cost, c.property.cost_value)?;
    let bit = 1i32.wrapping_shl(c.property.subtype as u32);
    walk(w, c, start, Some(kind), |w, e| {
        let ok = from_item(w, e, kind, c) && w.effect_integer(e, 0)? == bit && w.effect_integer(e, 1)? == value;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Damage immunity: the property's own cost table (none: nothing), its
/// Value; damage immunity+ (16): the type bit, the value; applied with siblings = loading.
fn damage_immunity_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    if !w.cost_table_present(c.property.cost_table)? {
        return Ok(0);
    }
    let value = w.cost_table_int(c.property.cost_table, c.property.cost_value as i32, OWN_TABLE_COLUMN)?.0.need()?;
    let bit = 1i32.wrapping_shl(c.property.subtype as u32);
    let e = w.new_effect(true)?;
    w.set_effect_type(e, ty::DAMAGE_IMMUNITY_UP);
    set_equipped(w, e);
    w.set_effect_integer(e, 0, bit);
    w.set_effect_integer(e, 1, value);
    let id = w.item_id(c.item);
    w.set_effect_creator(e, id)?;
    w.apply_effect(c.creature, e, c.loading, c.loading)?;
    Ok(0)
}

/// Its removal: the damage type bit by a table for subtypes 0-13 (past 13:
/// nothing), from 0 with no stop: a damage immunity+ with the bit and value, equipped, from the
/// item.
fn damage_immunity_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    if !w.cost_table_present(c.property.cost_table)? {
        return Ok(0);
    }
    let value = w.cost_table_int(c.property.cost_table, c.property.cost_value as i32, OWN_TABLE_COLUMN)?.0.need()?;
    let subtype = c.property.subtype;
    if subtype > 13 {
        return Ok(0);
    }
    let bit = 1i32 << subtype;
    walk(w, c, None, None, |w, e| {
        let ok = w.effect_type(e) == ty::DAMAGE_IMMUNITY_UP && w.effect_integer(e, 0)? == bit && w.effect_integer(e, 1)? == value && from_item(w, e, ty::DAMAGE_IMMUNITY_UP, c);
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// The immunities by Immunity's subtype: one, or two for subtype
/// 1.
fn immunities(subtype: u16) -> Option<(i32, Option<i32>)> {
    Some(match subtype {
        0 => (30, None),
        1 => (29, Some(19)),
        2 => (1, None),
        3 => (2, None),
        4 => (3, None),
        5 => (4, None),
        6 => (28, None),
        7 => (6, None),
        8 => (31, None),
        9 => (32, None),
        _ => return None,
    })
}

/// Immunity: past subtype 9 nothing; immunity (22) effects with the immunity
/// and "any race", siblings = loading; a second one for subtype 1.
fn immunity_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let Some((first, second)) = immunities(c.property.subtype) else { return Ok(0) };
    for immunity in [Some(first), second].into_iter().flatten() {
        let e = w.new_effect(true)?;
        w.set_effect_type(e, ty::IMMUNITY);
        set_equipped(w, e);
        w.set_effect_integer(e, 0, immunity);
        w.set_effect_integer(e, 1, any_race(w)?);
        let id = w.item_id(c.item);
        w.set_effect_creator(e, id)?;
        w.apply_effect(c.creature, e, c.loading, c.loading)?;
    }
    Ok(0)
}

/// Its removal: from 0 with no stop, the first immunity from the item with
/// either immunity - only one of subtype 1's two goes (the creator sweep takes the other).
fn immunity_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let Some((first, second)) = immunities(c.property.subtype) else { return Ok(0) };
    walk(w, c, None, None, |w, e| {
        if w.effect_type(e) == ty::IMMUNITY && w.effect_integer(e, 0)? == first && from_item(w, e, ty::IMMUNITY, c) {
            return Ok(Visit::RemoveAndReturn);
        }
        if let Some(s) = second
            && w.effect_type(e) == ty::IMMUNITY
            && w.effect_integer(e, 0)? == s
            && from_item(w, e, ty::IMMUNITY, c)
        {
            return Ok(Visit::RemoveAndReturn);
        }
        Ok(Visit::Next)
    })
}

/// Freedom of movement: four immunities (22): 6, 9, 10 and 24, each with
/// "any race", siblings = loading.
fn freedom_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    for immunity in [6, 9, 10, 0x18] {
        let e = equipped(w, c, ty::IMMUNITY)?;
        w.set_effect_integer(e, 0, immunity);
        w.set_effect_integer(e, 1, any_race(w)?);
        w.apply_effect(c.creature, e, c.loading, c.loading)?;
    }
    Ok(0)
}

/// Its removal: from the immunity index, stopping past 22: every immunity from
/// the item for 6, 9, 10 or 24 - the walk goes on after each, as the game's does (no restart:
/// the list has moved up under it).
fn freedom_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let mut i = w.first_index(c.creature, ty::IMMUNITY)? as usize;
    loop {
        let list = w.effects(c.creature)?;
        let Some(&e) = list.get(i) else { return Ok(0) };
        if w.effect_type(e) > ty::IMMUNITY {
            return Ok(0);
        }
        if from_item(w, e, ty::IMMUNITY, c) && matches!(w.effect_integer(e, 0)?, 6 | 9 | 10 | 0x18) {
            let before = list.len();
            let id = w.effect_id(e);
            w.remove_effect_by_id(c.creature, id)?;
            if w.effects(c.creature)?.len() < before {
                continue;
            }
        }
        i += 1;
    }
}

/// Regeneration (35) and Force point regeneration (54): one effect made first
/// the cost value (0: destroyed). Regenerate (7): the value, 6000 (int 1), the property type
/// (int 4).
fn regeneration_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = w.new_effect(true)?;
    let value = c.property.cost_value as i32;
    if value <= 0 {
        w.discard_effect(e);
        return Ok(0);
    }
    let id = w.item_id(c.item);
    w.set_effect_creator(e, id)?;
    w.set_effect_type(e, ty::REGENERATE);
    set_equipped(w, e);
    w.set_effect_integer(e, 0, value);
    w.set_effect_integer(e, 1, 6000);
    w.set_effect_integer(e, 4, c.property.kind as i32);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Its removal: from 0 with no stop: a regenerate from the item with the value.
fn regeneration_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let value = c.property.cost_value as i32;
    walk(w, c, None, None, |w, e| {
        let ok = w.effect_type(e) == ty::REGENERATE && w.effect_integer(e, 0)? == value && from_item(w, e, ty::REGENERATE, c);
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Blaster bolt deflection up/down: the cost value (0 or
/// less: nothing); effect 92 / 93: the subtype, the value.
fn deflect_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16) -> Answer<u32> {
    let value = c.property.cost_value as i32;
    if value <= 0 {
        return Ok(0);
    }
    let e = equipped(w, c, kind)?;
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    w.set_effect_integer(e, 1, value);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Removes the matching blaster bolt deflection effect (int 0 = subtype, int 1 = cost_value).
fn deflect_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, kind: u16) -> Answer<u32> {
    let subtype = c.property.subtype as i32;
    let value = c.property.cost_value as i32;
    walk(w, c, None, None, |w, e| {
        let ok = w.effect_type(e) == kind
            && w.effect_integer(e, 0)? == subtype
            && w.effect_integer(e, 1)? == value
            && from_item(w, e, kind, c);
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Disguise: effect 62: the appearance (subtype), 0.
fn disguise_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = equipped(w, c, ty::DISGUISE)?;
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    w.set_effect_integer(e, 1, 0);
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Its removal: from 0 with no stop.
fn disguise_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let subtype = c.property.subtype as i32;
    walk(w, c, None, None, |w, e| {
        let ok = w.effect_type(e) == ty::DISGUISE && w.effect_integer(e, 0)? == subtype && from_item(w, e, ty::DISGUISE, c);
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Bonus feat: nothing for a creature without stats; effect 83 (not built
/// with the creator first): the feat, siblings = loading.
fn bonus_feat_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    if !w.has_stats(c.creature) {
        return Ok(0);
    }
    let e = w.new_effect(true)?;
    w.set_effect_type(e, ty::BONUS_FEAT);
    set_equipped(w, e);
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    let id = w.item_id(c.item);
    w.set_effect_creator(e, id)?;
    w.apply_effect(c.creature, e, c.loading, c.loading)?;
    Ok(0)
}

/// Its removal: from 0 with no stop.
fn bonus_feat_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    if !w.has_stats(c.creature) {
        return Ok(0);
    }
    let subtype = c.property.subtype as i32;
    let id = w.item_id(c.item);
    walk(w, c, None, None, |w, e| {
        let ok = w.effect_type(e) == ty::BONUS_FEAT && w.effect_creator(e) == id && w.effect_integer(e, 0)? == subtype && w.effect_subtype(e) & 7 == DURATION_EQUIPPED;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// True seeing: effect 72.
fn true_seeing_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let e = equipped(w, c, ty::TRUE_SEEING)?;
    w.apply_effect(c.creature, e, c.loading, 0)?;
    Ok(0)
}

/// Its removal: from 0 with no stop.
fn true_seeing_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let id = w.item_id(c.item);
    walk(w, c, None, None, |w, e| {
        let ok = w.effect_type(e) == ty::TRUE_SEEING && w.effect_creator(e) == id && w.effect_subtype(e) & 7 == DURATION_EQUIPPED;
        Ok(if ok { Visit::RemoveAndReturn } else { Visit::Next })
    })
}

/// Special walk: two magical effects, 58 (the walk type, subtype) and 59
/// siblings = loading.
fn special_walk_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let id = w.item_id(c.item);
    let e = w.new_effect(true)?;
    let s = w.effect_subtype(e);
    w.set_effect_subtype(e, s & !0x18 | KIND_MAGICAL);
    w.set_effect_creator(e, id)?;
    w.set_effect_type(e, ty::WALK_58);
    w.set_effect_integer(e, 0, c.property.subtype as i32);
    set_equipped(w, e);
    w.apply_effect(c.creature, e, c.loading, c.loading)?;
    let f = w.new_effect(true)?;
    let s = w.effect_subtype(f);
    w.set_effect_subtype(f, s & !0x18 | KIND_MAGICAL);
    w.set_effect_creator(f, id)?;
    w.set_effect_type(f, ty::WALK_59);
    set_equipped(w, f);
    w.apply_effect(c.creature, f, c.loading, c.loading)?;
    Ok(0)
}

/// Its removal: from the type-58 index, stopping past 59: a 58 from the item with
/// the walk type and equipped is removed and the walk goes on (no restart); a 59 from the item
/// equipped, is removed and the walk ends.
fn special_walk_remove<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let subtype = c.property.subtype as i32;
    let id = w.item_id(c.item);
    let mut i = w.first_index(c.creature, ty::WALK_58)? as usize;
    loop {
        let list = w.effects(c.creature)?;
        let Some(&e) = list.get(i) else { return Ok(0) };
        let kind = w.effect_type(e);
        if kind > ty::WALK_59 {
            return Ok(0);
        }
        let mine = w.effect_creator(e) == id && w.effect_subtype(e) & 7 == DURATION_EQUIPPED;
        if kind == ty::WALK_58 && mine && w.effect_integer(e, 0)? == subtype {
            let x = w.effect_id(e);
            w.remove_effect_by_id(c.creature, x)?;
        } else if kind == ty::WALK_59 && mine {
            let x = w.effect_id(e);
            w.remove_effect_by_id(c.creature, x)?;
            return Ok(0);
        }
        i += 1;
    }
}

/// Light: with a live Light property on the item (
/// either list), effect 54 with 5000, siblings = loading. Its removal does
/// nothing.
fn light_apply<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>) -> Answer<u32> {
    let upgrades = w.item_upgrades(c.item);
    let has = w.active_properties(c.item).iter().chain(&w.passive_properties(c.item)).any(|p| live(p, upgrades) && p.kind == 29);
    if !has {
        return Ok(0);
    }
    let e = equipped(w, c, ty::LIGHT)?;
    w.set_effect_integer(e, 0, 5000);
    w.apply_effect(c.creature, e, c.loading, c.loading)?;
    Ok(0)
}

/// Door cutting, door sabering, sniper bonus, rapid shot: the item's
/// flag = 1 (with an item). They have no removal: the flags stay once the item has been
/// equipped.
fn item_flag<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, flag: ItemFlag) -> Answer<u32> {
    w.set_item_flag(c.item, flag);
    Ok(0)
}

fn dex_bonus<W: PropertyWorld + ?Sized>(w: &mut W, c: &Call<W::Creature, W::Item>, sign: i32) -> Answer<u32> {
    let value = w.item_dex_bonus(c.item).wrapping_add(sign.wrapping_mul(c.property.cost_value as i32));
    w.set_item_dex_bonus(c.item, value);
    Ok(0)
}

pub fn dampen<W: PropertyWorld + ?Sized>(w: &mut W, c: W::Creature, on: bool) {
    let b = w.dampen_counter(c);
    w.set_dampen_counter(c, if on { b.wrapping_add(1) } else { b.wrapping_sub(1) });
}
