//! KOTOR II's rules without the game: CSWRules' tables, CSWSCreatureStats (abilities, levels
//! saves, skills, feats, Force powers, hit and Force points), the effects' bonuses
//! (CSWSCreature::GetTotalEffectBonus and its stacking), weapons and critical hits, the attack
//! and damage bonuses, a creature against another (GetArmorClassVersus
//! GetAttackModifierVersus, GetDamageBonus) and the dice, as the game computes them.
//!
//! The functions are written against traits that say what each one reads, in the game's terms
//! (the classes' and objects' fields, by what they mean), and nothing else: no memory, no
//! globals. Two implementations exist:
//! - legacy-hook's (`rules/memory.rs`) reads the running game's memory at the fields'
//! offsets, lazily, and records the writes instead of making them; its dispatched answer the
//! game's functions with these, in verification (compared with the game's own answer) and
//! then in replace mode. That is how every function here is verified.
//! - tsl-sim's (`rules.rs`) reads tsl-world's creatures, items and tables as the game's loaders
//! loaded them, so the standalone engine's creatures get the answers the game's get.
//!
//! Handles name what the rules point at (a creature, its stats, an item, an effect, a combat
//! round's attack...): addresses in the runtime, ids or indexes in tsl-sim. `Answer<T>` is
//! `Err(Left)` where the adapter can't be sure of an answer (a dispatch table it doesn't know, a
//! pointer the game would read through null, a step that would call back into the game):
//! the game answers those (walkmesh's `Bad` is the same idea). is the map.

#![forbid(unsafe_code)]

pub mod attributes;
pub mod combat;
pub mod creature;
pub mod dice;
pub mod effect_extra;
pub mod effect_handlers;
pub mod effect_last;
pub mod effect_list;
pub mod effect_rest;
pub mod effect_small;
pub mod effect_spawn;
pub mod effect_state;
pub mod effect_ticks;
pub mod effects;
pub mod game_effect;
pub mod levelup;
pub mod payloads;
pub mod stagger;
pub mod stats;
pub mod stats_rest;
pub mod tables;
pub mod versus;
pub mod world_timer;

#[cfg(test)]
mod regression_tests;

/// The answer is left to the game: the adapter (or the function) can't be sure of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left;

impl std::fmt::Display for Left {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("left to the game")
    }
}

impl std::error::Error for Left {}

pub type Answer<T> = Result<T, Left>;

/// An Option that must be there: None is left to the game (where the game would read through
/// null, or the adapter can't tell).
pub trait Need<T> {
    #[track_caller]
    fn need(self) -> Answer<T>;
}

thread_local! {
    /// Where the last `need` on a None was called (a failure's only trace: `Left` carries nothing).
    static LAST_NEED: std::cell::Cell<Option<&'static std::panic::Location<'static>>> = const { std::cell::Cell::new(None) };
}

/// Forgets the last failed `need` (a caller that wants to attribute the next `Left`).
pub fn clear_need_failure() {
    LAST_NEED.with(|l| l.set(None));
}

/// The call site of the last `need` that found None on this thread since `clear_need_failure`.
pub fn last_need_failure() -> Option<&'static std::panic::Location<'static>> {
    LAST_NEED.with(|l| l.get())
}

impl<T> Need<T> for Option<T> {
    #[track_caller]
    fn need(self) -> Answer<T> {
        match self {
            Some(v) => Ok(v),
            None => {
                LAST_NEED.with(|l| l.set(Some(std::panic::Location::caller())));
                Err(Left)
            }
        }
    }
}

// --- names for the game's fields -------------------------------------------------------------

/// The abilities as effects and GetTotalEffectBonus number them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ability {
    Str = 0,
    Dex = 1,
    Con = 2,
    Int = 3,
    Wis = 4,
    Cha = 5,
}

impl Ability {
    pub const ALL: [Ability; 6] = [Ability::Str, Ability::Dex, Ability::Con, Ability::Int, Ability::Wis, Ability::Cha];

    pub fn index(self) -> u8 {
        self as u8
    }

    /// The ability numbered `i` (0-5), as GetAbilityScore's argument names them.
    pub fn from_index(i: i32) -> Option<Ability> {
        Ability::ALL.get(usize::try_from(i).ok()?).copied()
    }
}

/// The three saves, as effects number them (1 fortitude, 2 reflex, 3 will).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Save {
    Fort = 1,
    Reflex = 2,
    Will = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FeatList {
    Feats,
    BonusFeats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AcPart {
    /// : the NaturalAC the template sets.
    NaturalAc,
    /// : worn armor's own.
    Armor,
    /// : a shield's own.
    Shield,
    ArmorBonus,
    ArmorPenalty,
    Deflection,
    DeflectionPenalty,
    ShieldBonus,
    ShieldPenalty,
    NaturalBonus,
    NaturalPenalty,
    DodgeBonus,
    DodgePenalty,
}

impl AcPart {
    /// Its offset in CSWSCreatureStats.
    pub fn offset(self) -> usize {
        match self {
            AcPart::NaturalAc => 0xf9,
            AcPart::Armor => 0xfa,
            AcPart::Shield => 0xfb,
            AcPart::ArmorBonus => 0xfc,
            AcPart::ArmorPenalty => 0xfd,
            AcPart::Deflection => 0xfe,
            AcPart::DeflectionPenalty => 0xff,
            AcPart::ShieldBonus => 0x100,
            AcPart::ShieldPenalty => 0x101,
            AcPart::NaturalBonus => 0x102,
            AcPart::NaturalPenalty => 0x103,
            AcPart::DodgeBonus => 0x104,
            AcPart::DodgePenalty => 0x105,
        }
    }
}

/// A CSWClass per-level table (a byte for each level 1-60).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClassTable {
    /// : the base attack bonus.
    Attack,
    Fort,
    Will,
    Reflex,
    /// : the spell gain table by level (CSWClass::LoadSpellGainTable fills it for the
    /// Jedi classes from CLS_SPGN_JEDI's NumSpellLevels: 1 at every level; zeros elsewhere).
    SpellGain,
    /// : the spells known table (the same loader, from ClassPowerGain's column for the
    /// class: 1 or 2 by level; LoadSpellKnownTable itself is never called).
    SpellKnown,
}

/// The kinds of effect whose first index in the creature's sorted effect list the stats keep
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectGroup {
    /// : armor class (types 48/49).
    ArmorClass,
    /// : attack (10/11).
    Attack,
    /// : damage reduction (12).
    Reduction,
    /// : damage resistance (2).
    Resistance,
    /// : damage (13/14).
    Damage,
    /// : invisibility (47) and on to stealth (63).
    Invisibility,
    /// : abilities (36/37).
    Ability,
    /// : skills (55/56).
    Skill,
    /// : saves (26/27).
    Save,
    /// : immunities (22).
    Immunity,
    /// : elemental shields (61).
    ElementalShield,
    ForceImmunity,
}

/// A base item's fields the rules read (CSWBaseItem, 200 bytes, from baseitems.2da).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaseItemField {
    /// (byte): 1-4 hand weapons of growing size, 3 double-bladed, 7 thrown.
    WieldType,
    /// (byte): can be wielded alongside another weapon.
    TwoWeapon,
    /// (DWORD): damage flags.
    DamageFlags,
    /// (byte): 1 for armor (ModelType).
    IsArmor,
    /// (byte): a ranged weapon.
    Ranged,
    /// (byte): its size.
    Size,
    NumDice,
    DieToRoll,
    /// (byte).
    CriticalThreat,
    /// (byte).
    CriticalMultiplier,
    /// (byte): armor class.
    ArmorClass,
    /// (byte): AmmunitionType, the weapon's row of ammunitiontypes.2da.
    AmmunitionType,
    /// (byte): ItemType (0x13 and 0x14 are the unarmed kinds).
    ItemType,
    /// (byte): the most of the DEX modifier armor allows.
    MaxDex,
    /// (WORD): the weapon specialization feat.
    SpecializationFeat,
    /// (WORD): the weapon focus feat.
    FocusFeat,
}

/// CSWSCombatRound's fields the rules read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoundField {
    /// (byte): the current attack's index.
    CurrentAttack,
    /// (int): the round has an off-hand attack.
    Offhand,
    /// (int): attacks this round.
    AttackCount,
    /// (DWORD): off-hand attacks counted (GetAttackModifierVersus adds to it).
    OffhandAttacks,
    /// (int): extra attacks.
    ExtraAttacks,
    /// (int): extra attacks of another kind.
    OtherExtraAttacks,
    /// (byte): a state (0xd: total defense).
    State,
}

/// The notes the attack functions leave in the current CSWSCombatAttackData for the combat
/// log, by their offset (their names are what they hold). All are bytes but `Offhand` and
/// `Form`, DWORDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Note {
    // GetAttackModifierVersus.
    Strength = 0xc3,
    Dexterity = 0xc4,
    Special = 0xc6,
    BaseAttack = 0xc7,
    Offhand = 0xc8,
    TwoWeaponPenalty = 0xcc,
    TwoWeaponSize = 0xcd,
    TwoWeaponFeatBonus = 0xce,
    TwoWeaponFeat = 0xcf,
    EmptyHandBonus = 0xd0,
    EmptyHandFeat = 0xd1,
    PointBlank = 0xd2,
    AgainstRanged = 0xd3,
    FocusAndSaber = 0xd4,
    Effects = 0xd5,
    PartyFeats = 0xe0,
    RangedFeat = 0xe1,
    RangedBonus = 0xe2,
    AuraAgainstPower = 0xe3,
    AuraAgainst = 0xe4,
    AuraForPower = 0xe5,
    AuraFor = 0xe6,
    LeaderCharisma = 0xe7,
    Form = 0xe8,
    FormBonus = 0xec,
    // GetArmorClassVersus.
    AcArmor = 0x105,
    AcDex = 0x106,
    AcDexModifier = 0x107,
    AcNatural = 0x108,
    AcNaturalBonus = 0x109,
    AcDodge = 0x10a,
    AcFeats = 0x10b,
    AcDebilitated = 0x10c,
    // GetDamageBonus.
    DamageStrength = 0x114,
    DamageSpecialization = 0x115,
}

impl Note {
    /// Its offset in CSWSCombatAttackData.
    pub fn offset(self) -> usize {
        self as u16 as usize
    }

    /// Its width in bytes.
    pub fn width(self) -> u8 {
        match self {
            Note::Offhand | Note::Form => 4,
            _ => 1,
        }
    }
}

/// The ranges of notes a function's game version may write (in verification compares them; the
/// self-test puts them back): GetArmorClassVersus's, GetAttackModifierVersus's two and
/// GetDamageBonus's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteRange {
    /// 8 bytes.
    ArmorClass,
    /// 0x13 bytes.
    AttackModifierA,
    /// 0xd bytes.
    AttackModifierB,
    /// 2 bytes.
    Damage,
}

impl NoteRange {
    /// (offset, length) in CSWSCombatAttackData.
    pub fn span(self) -> (usize, usize) {
        match self {
            NoteRange::ArmorClass => (0x105, 8),
            NoteRange::AttackModifierA => (0xc3, 0x13),
            NoteRange::AttackModifierB => (0xe0, 0xd),
            NoteRange::Damage => (0x114, 2),
        }
    }
}

/// An entry of a creature's spell-like abilities (12 bytes: spell, ready, uses at +8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellLike {
    pub spell: i32,
    pub ready: i32,
    pub uses: u8,
}

// --- the traits ---------------------------------------------------------------------------------

/// What the rules point at. The DLL's handles are addresses; tsl-sim's are ids and indexes.
pub trait Handles {
    /// CSWSCreatureStats.
    type Stats: Copy + PartialEq;
    /// CSWSCreature.
    type Creature: Copy + PartialEq;
    /// A CGameObject: what `versus` arguments name (a creature, a placeable, an item...).
    type Object: Copy + PartialEq;
    /// CSWSItem.
    type Item: Copy + PartialEq;
    /// CSWInventory (a creature's equipped slots).
    type Inventory: Copy;
    /// A base item (CSWBaseItem).
    type BaseItem: Copy + PartialEq;
    /// CSWClass (the rules' class definitions).
    type Class: Copy;
    /// CSWSpell.
    type Spell: Copy;
    /// CSWFeat.
    type Feat: Copy;
    /// CGameEffect.
    type Effect: Copy + PartialEq;
    /// CSWSCombatRound.
    type Round: Copy;
    /// CSWSCombatAttackData.
    type Attack: Copy;
    /// CSWItemProperty (0x1c bytes).
    type Property: Copy;
    /// CSWLevelStats (a PC's record of a level-up).
    type LevelRecord: Copy;
    /// A creature's visible-list entry ({id, flags}).
    type Visible: Copy;
    /// CSWSPlaceable.
    type Placeable: Copy;
}

/// CSWRules (`g_pRules`) and its tables. Left where there are no rules yet.
pub trait Tables: Handles {
    /// Ok once the game has made its rules (`g_pRules`).
    fn rules(&self) -> Answer<()>;
    /// : the number of feats.
    fn feat_count(&self) -> Answer<u16>;
    /// The feat entry for an id below the count.
    fn feat_entry(&self, id: u16) -> Self::Feat;
    /// Bit 4 of the feat's flags: it's defined.
    fn feat_defined(&self, feat: Self::Feat) -> bool;
    /// Its uses per day.
    fn feat_uses_per_day(&self, feat: Self::Feat) -> u8;
    /// : the number of races, which effects also use for "any race".
    fn race_count(&self) -> Answer<u8>;
    /// : the number of skills.
    fn skill_count(&self) -> Answer<u8>;
    /// The class with this id; None where that works out to
    /// no class (the game's address 0).
    fn class(&self, id: u8) -> Answer<Option<Self::Class>>;
    /// A race's adjustment to an ability.
    fn race_adjustment(&self, race: u16, ability: Ability) -> Answer<i8>;
    /// A skill's key ability; None where that
    /// works out to no skill.
    fn skill_key_ability(&self, skill: u16) -> Answer<Option<i32>>;
    /// A skill's flags (bit 1 usable untrained, bit 2 armor check penalty, bit 3 every
    /// class may use it); None where that works out to no skill.
    fn skill_flags(&self, skill: u16) -> Answer<Option<u32>>;
    /// CSWSpellArray::GetSpell as the engine functions call it (world.rs's spell_def): None
    /// without rules or spells, or for an id past them.
    fn spell(&self, id: i32) -> Option<Self::Spell>;
    /// The spell's base Force point cost.
    fn spell_force_cost(&self, spell: Self::Spell) -> u8;
    /// Its side: 'G' light, 'E' dark.
    fn spell_side(&self, spell: Self::Spell) -> i8;
    /// Its UserType: 1 and 2 are the kinds the Force-power save immunity covers.
    fn spell_user_type(&self, spell: Self::Spell) -> u8;
    /// forceadjust.2da's GoodCost (light) or EvilCost multiplier at a row (alignment / 10).
    fn force_adjust(&self, row: i32, light: bool) -> Answer<f32>;
    /// The experience table.
    fn experience_for_level(&self, level: u8) -> Answer<u32>;
    /// CSWRules::GetDifficultyOption(option, level): the byte + level × 6 + option.
    fn difficulty_option(&self, option: u32, level: u32) -> Answer<u8>;
    /// autobalance.2da's float at a MultiplierSet row and a column by name, as
    /// C2DA::GetFLOATEntry reads it.
    fn autobalance(&self, set: u8, column: &[u8]) -> Answer<f32>;
    /// A class's per-level table entry for a level 1-60.
    fn class_table_byte(&self, class: Self::Class, table: ClassTable, level: u8) -> u8;
    /// A class's natural armor class at a level 1-60; None for a
    /// class without the table.
    fn class_natural_ac(&self, class: Self::Class, level: u8) -> Option<i8>;
    fn class_skill_count(&self, class: Self::Class) -> u16;
    /// The skill of class skill entry `i` (u16 at +0).
    fn class_skill(&self, class: Self::Class, i: u16) -> u16;
    /// What class skill entry `i` holds at +4.
    fn class_skill_value(&self, class: Self::Class, i: u16) -> u32;
}

/// CSWSCreatureStats' fields.
pub trait CreatureStats: Handles {
    /// : its creature (None for none).
    fn stats_creature(&self, s: Self::Stats) -> Option<Self::Creature>;
    fn is_pc(&self, s: Self::Stats) -> i32;
    fn experience(&self, s: Self::Stats) -> u32;
    /// : the class slots used.
    fn class_count(&self, s: Self::Stats) -> u8;
    /// A class slot's class id, level and drained levels.
    fn slot_class(&self, s: Self::Stats, slot: u8) -> u8;
    fn slot_level(&self, s: Self::Stats, slot: u8) -> u8;
    fn slot_drained(&self, s: Self::Stats, slot: u8) -> u8;
    /// A class slot's known talents of a kind (lists of {data, u16 count} + slot ×
    /// 0x28 + kind × 0xc; kind 0 is Force powers).
    fn known_count(&self, s: Self::Stats, slot: u8, kind: u8) -> u16;
    fn known(&self, s: Self::Stats, slot: u8, kind: u8, i: u16) -> i32;
    fn race(&self, s: Self::Stats) -> u16;
    /// A base ability score and its cached modifier.
    fn ability_base(&self, s: Self::Stats, ability: Ability) -> u8;
    fn ability_modifier(&self, s: Self::Stats, ability: Ability) -> i8;
    /// Active Undivided (Purple) Balance Charisma bonus (`0`, `1` Baseline, or `3` Mastery).
    fn balance_charisma_bonus(&self, _s: Self::Stats) -> i32 {
        0
    }
    /// Active Section 7.4 Undivided Prestige Mastery ability bonus (`+3 INT` Echo Duelist,
    /// `+3 WIS` Echo Historian, `+3 CHA` Echo Manipulator) stacked atop Base `+3 CHA` inside
    /// `35..=65` @ Tier 2 when the Exile holds the matching prestige class slot (`0x0b/0x0d/0x0c`).
    fn undivided_prestige_ability_bonus(&self, _s: Self::Stats, _ability: Ability) -> i32 {
        0
    }
    fn ac_part(&self, s: Self::Stats, part: AcPart) -> i8;
    /// : a fixed base attack bonus (0: from the classes).
    fn fixed_attack_bonus(&self, s: Self::Stats) -> u8;
    /// : a flat damage bonus (-1 none; FuryDamageBonus).
    fn flat_damage_bonus(&self, s: Self::Stats) -> i8;
    /// The combat information bytes UpdateCombatInformation's helpers read, + i (i 0-4).
    fn combat_info_byte(&self, s: Self::Stats, i: u8) -> u8;
    /// : the stats' maximum Force points (ForcePoints).
    fn base_max_force_points(&self, s: Self::Stats) -> i16;
    fn force_points(&self, s: Self::Stats) -> i16;
    fn force_points_bonus(&self, s: Self::Stats) -> u16;
    /// The index of the first effect of a kind in the creature's sorted list.
    fn first_effect(&self, s: Self::Stats, group: EffectGroup) -> u16;
    /// : the spell-like abilities' count, None without a list.
    fn spell_like_count(&self, s: Self::Stats) -> Option<i32>;
    fn spell_like(&self, s: Self::Stats, i: usize) -> SpellLike;
    /// : whether it has skill ranks (a pointer), and a skill's rank (unchecked).
    fn has_skill_ranks(&self, s: Self::Stats) -> bool;
    fn skill_rank(&self, s: Self::Stats, skill: u8) -> i8;
    fn armor_check_penalty(&self, s: Self::Stats, i: u8) -> i8;
    fn alignment(&self, s: Self::Stats) -> i16;
    fn save_bonus(&self, s: Self::Stats, save: Save) -> i8;
    /// A feat list's length and element.
    fn feat_list_len(&self, s: Self::Stats, list: FeatList) -> i32;
    fn feat_list_at(&self, s: Self::Stats, list: FeatList, i: usize) -> u16;
    /// The feat use records.
    fn feat_use_count(&self, s: Self::Stats) -> i32;
    fn feat_use_feat(&self, s: Self::Stats, i: usize) -> u16;
    fn feat_use_used(&self, s: Self::Stats, i: usize) -> u8;
    fn level_record_count(&self, s: Self::Stats) -> i32;
    fn level_record(&self, s: Self::Stats, i: usize) -> Option<Self::LevelRecord>;
    fn level_record_hit_points(&self, r: Self::LevelRecord) -> u8;
    fn level_record_force_points(&self, r: Self::LevelRecord) -> u8;
}

/// CSWSCreature's (and its CSWSObject's) fields, and its effects.
pub trait Creatures: Handles {
    /// (None for none).
    fn creature_stats(&self, c: Self::Creature) -> Option<Self::Stats>;
    fn creature_id(&self, c: Self::Creature) -> u32;
    /// AsSWSObject (a creature's own object); None for none.
    fn creature_object(&self, c: Self::Creature) -> Answer<Option<Self::Object>>;
    fn position(&self, c: Self::Creature) -> [f32; 3];
    /// (a short): the maximum hit points before the computed parts.
    fn base_max_hit_points(&self, c: Self::Creature) -> i16;
    /// CSWSObject::GetCurrentHitPoints(0): current plus bonus.
    fn current_hit_points(&self, c: Self::Creature) -> Answer<i16>;
    /// The creature's virtual GetDead.
    fn dead(&self, c: Self::Creature) -> Answer<bool>;
    /// Whether its virtual GetMaxHitPoints is CSWSCreature's own (the function here).
    fn own_max_hit_points(&self, c: Self::Creature) -> bool;
    /// : its effects, sorted by type.
    fn effect_count(&self, c: Self::Creature) -> i32;
    fn effect(&self, c: Self::Creature, i: usize) -> Self::Effect;
    fn multiplier_set(&self, c: Self::Creature) -> u8;
    fn level_at_spawn(&self, c: Self::Creature) -> u8;
    /// : a combat stance (2: +3 damage, 3: +7).
    fn stance(&self, c: Self::Creature) -> u8;
    fn size(&self, c: Self::Creature) -> i32;
    fn attack_target(&self, c: Self::Creature) -> u32;
    fn attempted_attack_target(&self, c: Self::Creature) -> u32;
    /// : armor proficiency (bits 1, 3, 4) and the invisibility it sees (bits 0-2).
    fn sight_and_armor_flags(&self, c: Self::Creature) -> u8;
    /// : held (anything but 0, 1 and 0x10 debilitates).
    fn held_state(&self, c: Self::Creature) -> u8;
    /// CSWSCreature::GetVisibleListElement(id): its visible-list entry for the object.
    fn visible_entry(&self, c: Self::Creature, id: u32) -> Answer<Option<Self::Visible>>;
    /// The entry's seen flag (bit 0 of +4).
    fn visible_seen(&self, v: Self::Visible) -> bool;
    fn combat_round(&self, c: Self::Creature) -> Option<Self::Round>;
    /// : dies only at -10 (the difficulty adjustment's PC side).
    fn dying(&self, c: Self::Creature) -> i32;
    /// : 1 debilitated when asked; 0 in total defense.
    fn state_flag(&self, c: Self::Creature) -> u8;
    /// : the active form (lightsaber forms 0x102-0x108, Force forms...).
    fn active_form(&self, c: Self::Creature) -> i32;
    /// : its equipped items (None for none).
    fn inventory(&self, c: Self::Creature) -> Option<Self::Inventory>;
    fn party_member(&self, c: Self::Creature) -> i32;
    /// : a bonus to its maximum Force points.
    fn force_points_bonus_max(&self, c: Self::Creature) -> i32;
    /// : who it's in conversation with (an object id).
    fn conversation(&self, c: Self::Creature) -> u32;
    /// Whether its area changes Force point costs by position.
    fn area_has_alignment_zones(&self, c: Self::Creature) -> Answer<bool>;
    fn alignment_zone(&self, _c: Self::Creature) -> Answer<i32> {
        Ok(0)
    }
    /// AsSWSCreature of an object (None for one that isn't a creature).
    fn object_creature(&self, o: Self::Object) -> Answer<Option<Self::Creature>>;
    /// CGameEffect: its type (+8), creator id, spell id and integers (
    /// GetInteger unchecked).
    fn effect_type(&self, e: Self::Effect) -> u16;
    fn effect_creator(&self, e: Self::Effect) -> u32;
    fn effect_spell(&self, e: Self::Effect) -> i32;
    fn effect_int(&self, e: Self::Effect, n: usize) -> i32;
}

/// CSWSItem, CSWInventory, base items and item properties.
pub trait Items: Handles {
    /// CSWInventory::GetItemInSlot(slot bit): the item in the slot (None for none).
    fn item_in_slot(&self, inventory: Self::Inventory, slot: u32) -> Answer<Option<Self::Item>>;
    /// CSWItem::GetBaseItem: its base item (None for a type the table doesn't have).
    fn item_base(&self, item: Self::Item) -> Answer<Option<Self::BaseItem>>;
    /// : its base item type (lightsabers 8-10).
    fn item_base_type(&self, item: Self::Item) -> i32;
    /// : its id.
    fn item_id(&self, item: Self::Item) -> u32;
    /// : its own bonus to the DEX armor allows.
    fn item_dex_bonus(&self, item: Self::Item) -> i32;
    fn item_special(&self, item: Self::Item, which: u8) -> i32;
    /// : the upgrade slots filled (bits).
    fn item_upgrades(&self, item: Self::Item) -> u32;
    fn property_count(&self, item: Self::Item, list: u8) -> i32;
    fn property(&self, item: Self::Item, list: u8, i: usize) -> Self::Property;
    /// CSWItemProperty: type (+0), subtype (+2), value (+6), the upgrade slot it needs (
    /// 0xff none).
    fn property_type(&self, p: Self::Property) -> u16;
    fn property_subtype(&self, p: Self::Property) -> u16;
    fn property_value(&self, p: Self::Property) -> u16;
    fn property_upgrade_slot(&self, p: Self::Property) -> u8;
    /// A base item's field, zero-extended.
    fn base_field(&self, b: Self::BaseItem, field: BaseItemField) -> u32;
}

/// CSWSCombatRound and its attacks; what the attack functions write in them.
pub trait CombatRounds: Handles {
    /// : the round's creature (None for none).
    fn round_creature(&self, r: Self::Round) -> Option<Self::Creature>;
    fn round_field(&self, r: Self::Round, field: RoundField) -> u32;
    /// CSWSCombatRound::GetAttack(i): +4 + i × 0x17c (unchecked).
    fn attack(&self, r: Self::Round, i: u8) -> Self::Attack;
    /// CSWSCombatAttackData: the kind of attack (a byte: 0 not set, 1 main hand, 2 off
    /// hand, 3-5 other weapons, 6/8 extra, 7 unarmed), ranged, the special attack
    fn attack_kind(&self, a: Self::Attack) -> u8;
    fn attack_ranged(&self, a: Self::Attack) -> i32;
    fn attack_special(&self, a: Self::Attack) -> u16;
    /// A note's current value (its low byte for the DWORD ones).
    fn note(&self, a: Self::Attack, note: Note) -> u8;
    /// Writes a note (`value` cut to the note's width).
    fn set_note(&mut self, a: Self::Attack, note: Note, value: u32);
    /// Writes the round's off-hand attack counter.
    fn set_offhand_attacks(&mut self, r: Self::Round, value: u32);
    /// The game's version of the function may write these notes (in verification compares them
    /// the self-test restores them). Nothing to do where writes are simply made.
    fn may_write_notes(&mut self, _a: Self::Attack, _range: NoteRange) {}
    /// ... the round's off-hand attack counter.
    fn may_write_offhand_attacks(&mut self, _r: Self::Round) {}
}

/// The server around the creatures: object lookups, the party, the client's party (the
/// attacker's party feats look there), the level cap and difficulty, globals, rand.
pub trait Server: Handles {
    /// CServerExoApp::GetCreatureByGameObjectID (None for an id that isn't a creature).
    fn creature_by_id(&self, id: u32) -> Answer<Option<Self::Creature>>;
    /// CServerExoApp::GetItemByGameObjectID.
    fn item_by_id(&self, id: u32) -> Answer<Option<Self::Item>>;
    /// CServerExoApp::GetPlaceableByGameObjectID.
    fn placeable_by_id(&self, id: u32) -> Answer<Option<Self::Placeable>>;
    /// CSWSPlaceable : a computer's bonus to skill 0 in conversation with it.
    fn placeable_skill_bonus(&self, p: Self::Placeable) -> i32;
    /// The global number G_PC_LEVEL.
    fn pc_level(&self) -> Answer<i32>;
    /// CSWPartyTable : an NPC played in the player's place (-1 none).
    fn played_npc(&self) -> Answer<i32>;
    /// The party table's members (count +0, NPC numbers from +8).
    fn party_count(&self) -> Answer<i32>;
    fn party_member_npc(&self, i: usize) -> u32;
    fn npc_available(&self, npc: u32) -> u32;
    fn npc_object(&self, npc: u32) -> u32;
    /// The client's party (CClientExoApp's CSWParty): its count, a character's client object
    /// id, and that character's server creature (Left where the game would look it up).
    fn client_party_count(&self) -> Answer<i32>;
    fn client_party_id(&self, i: usize) -> u32;
    fn client_party_creature(&self, i: usize) -> Answer<Self::Creature>;
    fn max_level(&self) -> Answer<i32>;
    fn difficulty_level(&self) -> Answer<u32>;
    /// The combat debug log is being written (the versus functions then build its strings).
    fn combat_debug_log(&self) -> bool;
    /// The Steam achievement GetSkillRank unlocks (skill 4 at 30 for the PC) is unlocked.
    fn skill_achievement_unlocked(&self) -> bool;
    /// rand's seed (MSVC's, per thread).
    fn rand_seed(&self) -> Answer<u32>;
    fn set_rand_seed(&mut self, seed: u32);
    /// The game's version may change the seed.
    fn may_write_rand_seed(&mut self) {}
}

/// Everything the rules read.
pub trait World: Tables + CreatureStats + Creatures + Items + CombatRounds + Server {}

impl<T: Tables + CreatureStats + Creatures + Items + CombatRounds + Server> World for T {}

// --- effects -----------------------------------------------------------------------------------

/// The creature fields the effect handlers change (CSWSCreature, and CSWSObject's bonus hit
/// points), by what they hold. Values go through as u32: a WORD or BYTE field takes the low
/// bits, the movement rate is an f32's bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreatureEffectField {
    /// CSWSObject (DWORD): bonus hit points (temporary hit points add to it
    /// GetCurrentHitPoints reads it as a short).
    BonusHitPoints,
    /// (DWORD): the combat information is out of date.
    CombatDirty,
    /// (effect 46).
    Silenced,
    Hasted,
    Slowed,
    /// (101).
    AssuredHit,
    DeflectionHasAmount,
    AssuredDeflection,
    Flag53,
    Flag59,
    /// (BYTE): bit 0 sees invisible (70).
    Vision,
    Poisoned,
    Diseased,
    /// (WORD): the AI state mask (23).
    AiState,
    /// (100).
    LightsaberThrow,
    /// (f32): the movement rate factor (28, 29).
    MovementRate,
    /// (BYTE, 58).
    Byte58,
    /// (98).
    Flag98,
}

impl CreatureEffectField {
    /// Its offset in the creature (CSWSCreature, whose CSWSObject part is at 0).
    pub fn offset(self) -> usize {
        match self {
            CreatureEffectField::BonusHitPoints => 0xe8,
            CreatureEffectField::CombatDirty => 0x384,
            CreatureEffectField::Silenced => 0xfd0,
            CreatureEffectField::Hasted => 0xfd4,
            CreatureEffectField::Slowed => 0xfd8,
            CreatureEffectField::AssuredHit => 0xfdc,
            CreatureEffectField::DeflectionHasAmount => 0xfe0,
            CreatureEffectField::AssuredDeflection => 0xfe4,
            CreatureEffectField::Flag53 => 0xfec,
            CreatureEffectField::Flag59 => 0xff0,
            CreatureEffectField::Vision => 0xff4,
            CreatureEffectField::Poisoned => 0x10f4,
            CreatureEffectField::Diseased => 0x10f8,
            CreatureEffectField::AiState => 0x1114,
            CreatureEffectField::LightsaberThrow => 0x1128,
            CreatureEffectField::MovementRate => 0x112c,
            CreatureEffectField::Byte58 => 0x1134,
            CreatureEffectField::Flag98 => 0x11c4,
        }
    }

    /// Its width in bytes.
    pub fn width(self) -> u8 {
        match self {
            CreatureEffectField::Vision | CreatureEffectField::Byte58 => 1,
            CreatureEffectField::AiState => 2,
            _ => 4,
        }
    }
}

/// The stats fields the effect handlers change besides the armor class parts and Force points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatsEffectField {
    /// (signed BYTE): what enemies get to hit this creature (24).
    EnemyAttackBonus,
    /// (BYTE): Force Fury's damage bonus (111: 0 while on, 0xff after).
    FuryDamageBonus,
    /// (DWORD): Force Fury's rank (111: 7-9 for its spells).
    FuryRank,
}

impl StatsEffectField {
    pub fn offset(self) -> usize {
        match self {
            StatsEffectField::EnemyAttackBonus => 0x107,
            StatsEffectField::FuryDamageBonus => 0x120,
            StatsEffectField::FuryRank => 0x124,
        }
    }

    pub fn width(self) -> u8 {
        match self {
            StatsEffectField::FuryRank => 4,
            _ => 1,
        }
    }
}

/// The effect types whose first index in a creature's sorted effect list the stats keep, and
/// where (CSWSCreatureStats u16 fields; CSWSCreature::UpdateEffectPtrs's table, in its order).
pub const EFFECT_STARTS: [(u16, usize); 26] = [
    (0x30, 0x13a),
    (0x0a, 0x13c),
    (0x0c, 0x13e),
    (0x02, 0x140),
    (0x0d, 0x142),
    (0x17, 0x144),
    (0x43, 0x148),
    (0x2f, 0x14c),
    (0x3f, 0x14a),
    (0x24, 0x150),
    (0x21, 0x14e),
    (0x46, 0x152),
    (0x47, 0x154),
    (0x4b, 0x156),
    (0x4c, 0x158),
    (0x49, 0x15a),
    (0x3a, 0x15c),
    (0x41, 0x15e),
    (0x32, 0x160),
    (0x3d, 0x162),
    (0x37, 0x164),
    (0x1a, 0x166),
    (0x01, 0x168),
    (0x16, 0x16a),
    (0x3b, 0x16c),
    (0x1d, 0x16e),
];

/// What the effect handlers read and change on effects, objects, creatures and their stats
/// . The DLL's handlers run on it recording their writes (shadow compares them
/// with the game's, replace makes them); tsl-world's make them.
pub trait Effects: World {
    // CGameEffect.
    fn effect_id(&self, e: Self::Effect) -> u64;
    /// : the duration type (bits 0-2) and kind (bits 3-4).
    fn effect_subtype(&self, e: Self::Effect) -> u16;
    /// : seconds (an f32's bits).
    fn effect_duration(&self, e: Self::Effect) -> u32;
    /// : made with an id.
    fn effect_with_id(&self, e: Self::Effect) -> u32;
    /// GetInteger(i) where the effect has integer i; Left past its count or without integers
    /// (the game reads whatever is there).
    fn effect_integer(&self, e: Self::Effect, i: usize) -> Answer<i32>;
    /// SetInteger(i) for an integer the effect has.
    fn set_effect_integer(&mut self, e: Self::Effect, i: usize, value: i32);
    fn set_effect_flag_88(&mut self, e: Self::Effect, value: u32);
    fn effect_expiry(&self, e: Self::Effect) -> [u32; 2];
    fn set_effect_expiry(&mut self, e: Self::Effect, expiry: [u32; 2]);

    // CSWSObject.
    /// A creature as the CSWSObject it is.
    fn object_of(&self, c: Self::Creature) -> Self::Object;
    fn object_id(&self, o: Self::Object) -> u32;
    /// : plot (handlers refuse decreases on plot objects).
    fn object_plot(&self, o: Self::Object) -> i32;
    /// Its type byte says creature (ApplyEffect's creature steps go by it).
    fn object_is_creature(&self, o: Self::Object) -> bool;
    /// : the effect list (Left where the game would read through a null entry).
    fn object_effects(&self, o: Self::Object) -> Answer<Vec<Self::Effect>>;
    fn object_flag_214(&self, o: Self::Object) -> u32;
    /// : only visual and icon effects applied since it was set.
    fn only_visuals(&self, o: Self::Object) -> u32;
    fn set_only_visuals(&mut self, o: Self::Object, value: u32);
    /// Whether the object's damage immunities are read
    /// through CSWSObject's GetDamageImmunity (slot 0xb0) and are there; Left otherwise is the
    /// caller's call.
    fn damage_immunities_native(&self, o: Self::Object) -> bool;
    /// Whether its GetDamageImmunityByFlags (slot 0xb4) is CSWSObject's.
    fn damage_immunity_by_flags_native(&self, o: Self::Object) -> bool;
    /// The raw byte for a damage type bit (0-14), where `damage_immunities_native`.
    fn damage_immunity_raw(&self, o: Self::Object, bit: u8) -> i8;
    fn set_damage_immunity_raw(&mut self, o: Self::Object, bit: u8, value: u8);

    // CSWSCreature.
    fn creature_effect_field(&self, c: Self::Creature, f: CreatureEffectField) -> u32;
    fn set_creature_effect_field(&mut self, c: Self::Creature, f: CreatureEffectField, value: u32);
    /// (u64): the poisoning effect's id.
    fn poison_effect(&self, c: Self::Creature) -> u64;
    fn set_poison_effect(&mut self, c: Self::Creature, id: u64);
    /// CSWSCreature::SendFeedbackMessage(message, no data).
    fn send_feedback(&mut self, c: Self::Creature, message: u32);
    /// GetCurrentHitPoints(1) (the virtual, slot 0x9c): the hit points alone (CSWSObject
    /// as a short), Left for a class whose function isn't CSWSObject's.
    fn current_hit_points_alone(&self, c: Self::Creature) -> Answer<i16>;
    /// CSWSObject : never below 1 hit point.
    fn min_one_hp(&self, o: Self::Object) -> u32;
    /// CSWSObject (SetCurrentHitPoints writes it).
    fn set_current_hit_points_field(&mut self, o: Self::Object, value: i32);

    // CSWSCreatureStats.
    fn set_ac_part(&mut self, s: Self::Stats, part: AcPart, value: i8);
    /// The cached ability modifier.
    fn set_ability_modifier(&mut self, s: Self::Stats, ability: Ability, value: i8);
    fn stats_effect_field(&self, s: Self::Stats, f: StatsEffectField) -> u32;
    fn set_stats_effect_field(&mut self, s: Self::Stats, f: StatsEffectField, value: u32);
    fn set_force_points(&mut self, s: Self::Stats, value: i16);
    fn set_force_points_bonus(&mut self, s: Self::Stats, value: u16);
    /// The first index of an effect type in EFFECT_STARTS (0 for another type).
    fn effect_start(&self, s: Self::Stats, kind: u16) -> u16;
    fn set_effect_start(&mut self, s: Self::Stats, kind: u16, index: u16);
    /// A class slot's spell uses and spell slots, the
    /// bytes AdjustSpellUsesPerDay keeps.
    fn slot_spell_uses(&self, s: Self::Stats, slot: u8) -> u8;
    fn set_slot_spell_uses(&mut self, s: Self::Stats, slot: u8, value: u8);
    fn slot_spell_slots(&self, s: Self::Stats, slot: u8) -> u8;
    fn set_slot_spell_slots(&mut self, s: Self::Stats, slot: u8, value: u8);

    // The rest.
    /// CSWRules' race entry for `race` sits at address 0 (CSWRules + race * 0x34 wraps
    /// to it): handler 68 refuses the effect. Left without rules.
    fn race_entry_missing(&self, race: u16) -> Answer<bool>;
    /// Float arithmetic here is the game's: the x87 at 53 bits, rounding to nearest (else the
    /// movement handlers are left to the game).
    fn float_math_exact(&self) -> bool;
}

/// What ApplyEffect and the removals need besides: the handler dispatch, the list itself, the
/// world timer, the effects' lifetime, the creator's list of objects its effects are on. An
/// adapter answering Left after a dispatch leaves the call half done: the runtime checks it can
/// before it starts.
pub trait EffectLists: Effects {
    /// CServerAIMaster::OnEffectApplied(object, effect, loading): the list handler's apply
    /// handler for the effect's type; 0 kept, 1 not.
    fn on_effect_applied(&mut self, o: Self::Object, e: Self::Effect, loading: u32) -> Answer<u32>;
    /// OnEffectRemoved(object, effect): 1 to take it off.
    fn on_effect_removed(&mut self, o: Self::Object, e: Self::Effect) -> Answer<u32>;
    /// CWorldTimer::GetWorldTime: (calendar day, time of day).
    fn world_time(&self) -> Answer<(u32, u32)>;
    /// Now plus a duration (an f32's bits): CWorldTimer's GetCalendarDayFromSeconds,
    /// GetTimeOfDayFromSeconds and AddWorldTimes (world_timer.rs models them).
    fn expiry_after(&self, now: (u32, u32), duration: u32) -> Answer<[u32; 2]>;
    /// CExoArrayList<pointer>::Insert(effect, index) on the object's list.
    fn list_insert(&mut self, o: Self::Object, e: Self::Effect, at: i32) -> Answer<()>;
    /// Its RemoveAt(index).
    fn list_remove_at(&mut self, o: Self::Object, at: i32) -> Answer<()>;
    /// ~CGameEffect and operator delete.
    fn destroy_effect(&mut self, e: Self::Effect) -> Answer<()>;
    /// The object's virtual UpdateEffectPtrs (slot 0xd8: a creature's is effect_list.rs's).
    fn update_effect_ptrs(&mut self, o: Self::Object) -> Answer<()>;
    /// Its virtual UpdateAttributesOnEffect(effect) (slot 0xdc).
    fn update_attributes(&mut self, o: Self::Object, e: Self::Effect) -> Answer<()>;
    /// CServerExoApp::GetGameObject(id): the object (None for none).
    fn object_by_id(&self, id: u32) -> Answer<Option<Self::Object>>;
    /// Its virtual AsSWSObject (None: not one).
    fn as_sws_object(&self, o: Self::Object) -> Answer<Option<Self::Object>>;
    /// CExoArrayList<unsigned long>::AddUnique on the creator's (objects its effects
    /// are on).
    fn add_effect_target(&mut self, creator: Self::Object, target: u32) -> Answer<()>;
    /// on the creator: the target goes when none of the creator's effects
    /// is left on it.
    fn release_effect_target(&mut self, creator: Self::Object, target: u32) -> Answer<()>;
    /// RemoveEffectById, as ApplyEffect calls it for a link that failed (the runtime: through the
    /// game's entry, so its own hook sees it).
    fn remove_effect_by_id_nested(&mut self, o: Self::Object, id: u64) -> Answer<u32>;
    /// RemoveEffect, as RemoveEffectByType calls it (the runtime: through the game's entry).
    fn remove_effect_nested(&mut self, o: Self::Object, e: Self::Effect) -> Answer<()>;
    /// UpdateAttributesOnEffect's death: a new CGameEffect(1) of type 19 (death), instant,
    /// SetCreator(creator), integer 1 set to 1, delivered to the creature by an event
    /// (CServerAIMaster::AddEventDeltaTime(0, 0, the effect's creator, creature, 5, effect)).
    fn schedule_death(&mut self, c: Self::Creature, creator: u32) -> Answer<()>;
}

/// What UpdateEffectList needs besides (effect_ticks.rs): the object's active timer, making
/// and applying the regeneration's heal, the poison and disease ticks (not modelled: Left),
/// and a non-creature object's hit points.
pub trait EffectTicks: EffectLists {
    fn object_timer(&self, o: Self::Object) -> Answer<world_timer::WorldTimer>;
    /// A new CGameEffect(1) (its id from the counter), not yet in any list.
    fn new_effect_with_id(&mut self) -> Answer<Self::Effect>;
    fn set_effect_type(&mut self, e: Self::Effect, kind: u16);
    fn set_effect_subtype(&mut self, e: Self::Effect, subtype: u16);
    /// CGameEffect::SetCreator(id).
    fn set_effect_creator(&mut self, e: Self::Effect, id: u32) -> Answer<()>;
    /// ApplyEffect, as UpdateEffectList calls it for the heal (the runtime: through the game's
    /// entry, so its own hook sees it).
    fn apply_effect_nested(&mut self, o: Self::Object, e: Self::Effect, loading: u32, siblings: u32) -> Answer<()>;
    /// For an object that isn't a creature: its virtual GetCurrentHitPoints(1) is below its
    /// GetMaxHitPoints(1) and it isn't GetDead (the regeneration check on placeables and
    /// doors).
    fn object_hurt_alive(&self, o: Self::Object) -> Answer<bool>;
    /// The poison (type 35) and disease (type 5) ticks of UpdateEffectList, on a creature:
    /// Left until they're modelled (the game's function then runs whole).
    fn tick_poison(&mut self, o: Self::Object, e: Self::Effect, now: (u32, u32)) -> Answer<()>;
    fn tick_disease(&mut self, o: Self::Object, e: Self::Effect, now: (u32, u32)) -> Answer<()>;
}

/// What the poison and disease ticks need besides (payloads.rs): the effects' floats and the
/// rest of their fields, poison.2da and disease.2da, the in-game GUI, copies of effects, the AI
/// master's events, RemoveEffectByType, the saving throw, scripts and floaty text.
pub trait EffectPayloads: EffectTicks {
    /// GetFloat(i) / SetFloat(i) (an f32's bits).
    fn effect_float(&self, e: Self::Effect, i: usize) -> u32;
    fn set_effect_float(&mut self, e: Self::Effect, i: usize, bits: u32);
    fn set_effect_duration(&mut self, e: Self::Effect, bits: u32);
    fn set_effect_spell(&mut self, e: Self::Effect, spell: i32);
    fn set_effect_with_id(&mut self, e: Self::Effect, value: u32);
    /// CGameEffect::SetNumIntegers(n).
    fn set_effect_num_integers(&mut self, e: Self::Effect, n: i32) -> Answer<()>;
    /// A copy of `e` (operator new, CGameEffect(const CGameEffect *)), in no list.
    fn copy_effect(&mut self, e: Self::Effect) -> Answer<Self::Effect>;
    fn table_loaded(&self, poison: bool) -> Answer<bool>;
    /// C2DA::GetINTEntry(row, column) on it: what it writes to the caller's local (None: the
    /// local is left as it was) and whether the cell was found.
    fn table_int(&self, poison: bool, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)>;
    /// GetCExoStringEntry(row, column): the text when found.
    fn table_string(&self, poison: bool, row: i32, column: &[u8]) -> Answer<Option<Vec<u8>>>;
    /// The in-game GUI's (a conversation is active).
    fn gui_busy(&self) -> Answer<bool>;
    /// CServerAIMaster::AddEventDeltaTime(0, 0, creator, target, kind, effect) (kinds 5: apply
    /// the effect; 0xe: remove it).
    fn queue_effect_event(&mut self, creator: u32, target: u32, kind: u32, e: Self::Effect) -> Answer<()>;
    /// CSWSObject::RemoveEffectByType, as ApplyPoisonDamage calls it (the runtime: through the
    /// game's entry).
    fn remove_effect_by_type_nested(&mut self, o: Self::Object, spell: i32, kind: u32, first: i32) -> Answer<()>;
    /// CSWSCreature::SavingThrowRoll(save, DC, kind, versus, 1, 0, 0) != 0 (rand consumed).
    fn saving_throw(&mut self, c: Self::Creature, save: u8, dc: u16, kind: u8, versus: u32) -> Answer<bool>;
    /// : the script run on the object.
    fn run_script(&mut self, name: &[u8], o: Self::Object) -> Answer<()>;
    /// CSWSCreature::DisplayFloatyDataToSelf(data).
    fn floaty_to_self(&mut self, c: Self::Creature, data: u32) -> Answer<()>;
    /// When a disease on the object ticks next (`payloads::PayloadWorld::disease_next_tick`).
    fn disease_next_tick(&self, o: Self::Object, now: (u32, u32)) -> Answer<(u32, u32)>;
}

/// A link's two effects: what the link handler (effect_extra.rs) and
/// CSWSArea::ApplyEffect hand on one by one.
pub trait Links: EffectPayloads {
    /// Linked effect `i` (0-1), handed over to be applied on its own.
    fn take_link(&mut self, e: Self::Effect, i: usize) -> Option<Self::Effect>;
    /// CGameEffect::UpdateLinked: the links take the kind bits, creator, duration, expiry,
    /// spell and id.
    fn update_linked(&mut self, e: Self::Effect) -> Answer<()>;
    /// CGameEffect::SetLinked(0, 0).
    fn clear_links(&mut self, e: Self::Effect);
    /// SetObjectID(i, id).
    fn set_effect_object(&mut self, e: Self::Effect, i: usize, id: u32);
}

/// What CSWSArea::ApplyEffect needs (payloads.rs `area_apply_effect`).
pub trait AreaEffects: Links {
    type Area: Copy;
    /// The area's object id.
    fn area_id(&self, a: Self::Area) -> u32;
    /// The area-of-effect branch whole: a CSWSAreaOfEffectObject made from the effect and
    /// added to the area at the position (Left until modelled).
    fn create_area_of_effect(&mut self, a: Self::Area, e: Self::Effect, position: [u32; 3], orientation: u32) -> Answer<()>;
    /// PlayVisualEffect(visual, position) on the area.
    fn play_visual_effect(&mut self, a: Self::Area, visual: i32, position: [u32; 3]) -> Answer<()>;
    /// CSWSArea::ApplyEffect on a linked effect (the runtime: through the game's entry).
    fn area_apply_effect_nested(&mut self, a: Self::Area, e: Self::Effect, position: [u32; 3], orientation: u32) -> Answer<()>;
}

// --- small shared pieces ------------------------------------------------------------------------

/// A number truncated to an int (the game's _ftol), 0x80000000 when out of range.
pub fn ftol(x: f64) -> i32 {
    if x.is_finite() && x > -2_147_483_649.0 && x < 2_147_483_648.0 { x as i32 } else { i32::MIN }
}

/// The alignment group effects can be limited to: 3 up to 40, 2 from 60, else 1.
pub fn alignment_group(alignment: i16) -> i32 {
    match alignment {
        ..=40 => 3,
        60.. => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ftol_truncates() {
        assert_eq!(ftol(9.0), 9);
        assert_eq!(ftol(8.999), 8);
        assert_eq!(ftol(-0.5), 0);
        assert_eq!(ftol(-1.5), -1);
        assert_eq!(ftol(f64::NAN), i32::MIN);
        assert_eq!(ftol(3e9), i32::MIN);
        // 12 * 0.75 and 17 * 0.65 as the game multiplies them (an int by a float).
        assert_eq!(ftol(12.0 * 0.75f32 as f64), 9);
        assert_eq!(ftol(17.0 * 0.65f32 as f64), 11);
    }

    #[test]
    fn alignment_groups() {
        assert_eq!([0, 40, 41, 59, 60, 100, -5].map(alignment_group), [3, 3, 1, 1, 2, 2, 3]);
    }

    #[test]
    fn notes_have_their_widths() {
        assert_eq!(Note::Form.offset(), 0xe8);
        assert_eq!(Note::Form.width(), 4);
        assert_eq!(Note::AcDebilitated.width(), 1);
    }
}
