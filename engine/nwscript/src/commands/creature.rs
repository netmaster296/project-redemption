//! The creature engine functions over tsl-rules: CSWVirtualMachineCommands' handlers that look
//! an object up, check what it is, and ask CSWSCreature / CSWSCreatureStats (GetAbilityScore
//! GetHitDice, GetHasSpell, GetSkillRank,...). The rules themselves are tsl-rules' (checked
//! three ways by legacy-hook's rules equivalence); what's here is each handler's own part: the
//! lookup, the type tests and the answers for anything else, as legacy-hook's world.rs had them
//! (which were checked against the game live).
//!
//! Two implementations of the traits: legacy-hook's over the game's memory (tsl-rules'
//! `Memory` and the object array), tsl-sim's over tsl-world's creatures (`RulesView`).
//! Every handler answers `Err(Left)` where the game would read through a null pointer or the
//! adapter can't tell: the caller leaves those to the game (the runtime) or doesn't model them
//! (tsl-sim).

use tsl_rules::{Ability, Answer, Left, Need, Save, World, creature, stats};

use super::kind;

/// An object as the handlers find it: CServerExoApp::GetGameObject's object, its type byte,
/// and its AsSWSCreature (None: null).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found<C> {
    pub kind: u8,
    pub creature: Option<C>,
}

/// What the handlers ask besides tsl-rules' traits.
pub trait ScriptObjects<W: World + ?Sized> {
    /// The object with this id: Ok(None) when there is none.
    fn script_object(&self, w: &W, id: u32) -> Answer<Option<Found<W::Creature>>>;
    /// CSWSCreatureStats : the gender (a byte).
    fn gender(&self, w: &W, s: W::Stats) -> u8;
    /// CSWSCreatureStats : the subrace (a byte).
    fn subrace(&self, w: &W, s: W::Stats) -> u8;
    /// A non-creature object's GetCurrentHitPoints(0) (current plus bonus, as a short) or
    /// GetMaxHitPoints, through its own class.
    fn object_hit_points(&self, w: &W, id: u32, maximum: bool) -> Answer<i16>;
    /// A non-creature object's GetDead.
    fn object_dead(&self, w: &W, id: u32) -> Answer<bool>;
    fn object_save(&self, _w: &W, _id: u32, _kind: u8, _save: Save) -> Answer<u8> {
        Err(Left)
    }
}

/// CServerExoAppInternal::GetCreatureByGameObjectID: the object when its type byte
/// is a creature's (and AsSWSCreature answers), else none.
pub fn creature_by_id<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<Option<W::Creature>> {
    Ok(match o.script_object(w, id)? {
        Some(Found { kind: kind::CREATURE, creature }) => creature,
        _ => None,
    })
}

/// The object's AsSWSCreature, whatever its type byte (handlers that cast without testing it).
fn any_creature<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<Option<W::Creature>> {
    Ok(o.script_object(w, id)?.and_then(|f| f.creature))
}

/// The creature's stats: the game reads through a null one unchecked.
fn stats_of<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<W::Stats> {
    w.creature_stats(c).need()
}

/// GetAbilityScore(creature, ability): a creature's STR, DEX, CON, INT, WIS or CHA
/// score (GetSTRStat and the others: base + effects + race, at least 3) as a byte; 0 for an
/// object without a CSWSCreature or another ability number.
pub fn ability_score<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32, ability: i32) -> Answer<i32> {
    let Some(c) = any_creature(w, o, id)? else { return Ok(0) };
    let Some(ability) = Ability::from_index(ability) else { return Ok(0) };
    Ok(stats::ability_score(w, stats_of(w, c)?, ability)? as i32)
}

/// GetAbilityModifier(ability, creature): the stats' modifier (a signed byte); DEX's
/// (CSWSCreatureStats::GetDEXMod(0)) at most 0 while debilitated; 0 for no creature or another
/// ability number.
pub fn ability_modifier<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, ability: i32, id: u32) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(0) };
    let Some(a) = Ability::from_index(ability) else { return Ok(0) };
    let mut value = w.ability_modifier(stats_of(w, c)?, a) as i32;
    if a == Ability::Dex && stats::debilitated(w, c, true)? {
        value = value.min(0);
    }
    Ok(value)
}

/// GetHitDice(creature): CSWSCreatureStats::GetLevel(0) for an object above an area
/// with a CSWSCreature, else 0.
pub fn hit_dice<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    let Some(found) = o.script_object(w, id)? else { return Ok(0) };
    if found.kind <= kind::LAST_WITHOUT_POSITION {
        return Ok(0);
    }
    let Some(c) = found.creature else { return Ok(0) };
    Ok(stats::level(w, stats_of(w, c)?, false)? as i32)
}

/// GetCurrentHitPoints / GetMaxHitPoints(object): a creature's current
/// hit points (plus their bonus, as a short) or CSWSCreature::GetMaxHitPoints(1); any other
/// object above an area its own; 0 for no object or an area or module.
pub fn hit_points<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32, maximum: bool) -> Answer<i32> {
    let Some(found) = o.script_object(w, id)? else { return Ok(0) };
    if found.kind <= kind::LAST_WITHOUT_POSITION {
        return Ok(0);
    }
    Ok(match found.creature {
        Some(c) if maximum => creature::max_hit_points_virtual(w, c, true)? as i32,
        Some(c) => w.current_hit_points(c)? as i32,
        None => o.object_hit_points(w, id, maximum)? as i32,
    })
}

/// GetCurrentForcePoints / GetMaxForcePoints(creature): the stats' Force
/// points plus their bonus as a short, or CSWSCreature::GetMaxForcePoints; 0 for anything but
/// a creature.
pub fn force_points<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32, maximum: bool) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(0) };
    if maximum {
        return Ok(creature::max_force_points(w, c)? as i32);
    }
    let s = stats_of(w, c)?;
    Ok((w.force_points(s) as i32 + w.force_points_bonus(s) as i32) as i16 as i32)
}

/// What the class handler is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassQuery {
    /// GetClassByPosition(position from 1, creature): the class there, CLASS_TYPE_INVALID (255)
    /// past the creature's classes or for a class above 0x20.
    ClassAt,
    /// GetLevelByPosition: that slot's level, 0 past the creature's classes.
    LevelAt,
    /// GetLevelByClass(class, creature): the level of the slot (of the two, the first) holding
    /// the class; both slots are looked at whatever the class count.
    LevelOf,
}

/// The class handler: 0 for no creature, whatever the query.
pub fn class_query<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, n: i32, id: u32, query: ClassQuery) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(0) };
    let s = stats_of(w, c)?;
    let count = w.class_count(s) as i32;
    let class = |i: i32| if i < count { w.slot_class(s, i as u8) as i32 } else { 0xff };
    let level = |i: i32| if i < count { w.slot_level(s, i as u8) as i32 } else { 0 };
    Ok(match query {
        ClassQuery::ClassAt if (1..=count).contains(&n) && class(n - 1) <= 0x20 => class(n - 1),
        ClassQuery::ClassAt => 0xff,
        ClassQuery::LevelAt if (1..=count).contains(&n) => level(n - 1),
        ClassQuery::LevelAt => 0,
        ClassQuery::LevelOf => (0..2).rev().find(|&i| class(i) == n).map_or(0, level),
    })
}

/// GetHasFeat(feat, creature) / GetFeatAcquired: uses of the feat left today (above
/// 0), or the feat merely had; 0 for an object without a CSWSCreature.
pub fn has_feat<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, feat: i32, id: u32, acquired_only: bool) -> Answer<i32> {
    let Some(c) = any_creature(w, o, id)? else { return Ok(0) };
    let s = stats_of(w, c)?;
    let feat = feat as u16;
    Ok(if acquired_only { stats::has_feat(w, s, feat) } else { stats::feat_remaining_uses(w, s, feat)? > 0 } as i32)
}

/// GetSpellAcquired(spell, creature): any of the creature's classes knows the Force
/// power (HasSpell without the cost check); 0 for no creature.
pub fn spell_acquired<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, spell: i32, id: u32) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(0) };
    Ok(stats::spell_known(w, stats_of(w, c)?, 0, spell) as i32)
}

/// GetHasSpell(spell, creature): CSWSCreatureStats::HasSpell(0, spell, 1): known and
/// affordable; 0 for no creature.
pub fn has_spell<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, spell: i32, id: u32) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(0) };
    Ok(stats::has_spell(w, stats_of(w, c)?, 0, spell, true)? as i32)
}

/// GetSkillRank / GetSkillRankBase(skill, object): CSWSCreatureStats::GetSkillRank
/// (skill as a byte, no opponent) as a signed byte; -1 for an object without a CSWSCreature.
pub fn skill_rank<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, skill: i32, id: u32, base_only: bool) -> Answer<i32> {
    let Some(c) = any_creature(w, o, id)? else { return Ok(-1) };
    let rank = stats::skill_rank(w, stats_of(w, c)?, skill as u8, None, base_only)?;
    Ok(rank as i8 as i32)
}

/// GetRacialType(creature): the stats' race (a short) for a creature by its type
/// byte, else 0.
pub fn racial_type<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    match o.script_object(w, id)? {
        Some(Found { kind: kind::CREATURE, creature }) => Ok(w.race(stats_of(w, creature.need()?)?) as i32),
        _ => Ok(0),
    }
}

/// GetGender(creature): the stats' gender, -1 for no creature.
pub fn gender<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(-1) };
    Ok(o.gender(w, stats_of(w, c)?) as i32)
}

/// GetSubRace(creature): the stats' subrace; for anything but a creature with stats
/// the game pushes an uninitialized local (left).
pub fn subrace<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    let c = creature_by_id(w, o, id)?.need()?;
    Ok(o.subrace(w, stats_of(w, c)?) as i32)
}

/// GetGoodEvilValue (routine 125) and GetAlignmentGoodEvil (127): the stats'
/// alignment (a short), or ALIGNMENT_* (3 evil below 0x29, 1 neutral below 0x3c, else 2 good)
/// -1 for no object, an area or a module.
pub fn good_evil<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32, raw: bool) -> Answer<i32> {
    let Some(found) = o.script_object(w, id)? else { return Ok(-1) };
    if found.kind <= kind::LAST_WITHOUT_POSITION {
        return Ok(-1);
    }
    let alignment = w.alignment(stats_of(w, found.creature.need()?)?);
    Ok(match alignment {
        a if raw => a as i32,
        a if a < 0x29 => 3,
        a if a < 0x3c => 1,
        _ => 2,
    })
}

/// GetIsDead(object): a creature by its GetDead or a party member at 0 hit points or
/// below; anything else by its own GetDead; a missing object counts as dead.
pub fn is_dead<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    let Some(found) = o.script_object(w, id)? else { return Ok(1) };
    Ok(match found.creature {
        Some(c) => w.dead(c)? || (w.party_member(c) != 0 && w.current_hit_points(c)? <= 0),
        None => o.object_dead(w, id)?,
    } as i32)
}

/// GetIsDebilitated(creature): CSWSCreature::IsDebilitated(0); 0 for no creature.
pub fn is_debilitated<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    let Some(c) = creature_by_id(w, o, id)? else { return Ok(0) };
    Ok(stats::debilitated(w, c, false)? as i32)
}

pub fn creature_size<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    Ok(creature_by_id(w, o, id)?.map_or(0, |c| w.size(c)))
}

/// GetFortitudeSavingThrow / GetReflexSavingThrow / GetWillSavingThrow(object) (
/// ): a creature (by its type byte) with a CSWSCreature and stats, the stats'
/// GetFortSavingThrow / GetReflexSavingThrow / GetWillSavingThrow(0) as a signed byte; a door
/// or placeable (by type) its own byte; 0 for anything else (a creature without stats too).
pub fn saving_throw<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32, save: Save) -> Answer<i32> {
    let Some(found) = o.script_object(w, id)? else { return Ok(0) };
    match found.kind {
        kind::CREATURE => {
            let Some(s) = found.creature.and_then(|c| w.creature_stats(c)) else { return Ok(0) };
            let value = match save {
                Save::Fort => stats::fort_save(w, s, false)?,
                Save::Reflex => stats::reflex_save(w, s, false)?,
                Save::Will => stats::will_save(w, s, false)?,
            };
            Ok(value as i8 as i32)
        }
        kind::DOOR | kind::PLACEABLE => Ok(o.object_save(w, id, found.kind, save)? as i32),
        _ => Ok(0),
    }
}

/// GetAC(object, for future use): a creature's (by type, its AsSWSCreature unchecked)
/// CSWSCreature::GetArmorClass as a short; 0 for an item, placeable or door; -1 for anything
/// else (no object, an area or module, a trigger,...).
pub fn armor_class<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32) -> Answer<i32> {
    let Some(found) = o.script_object(w, id)? else { return Ok(-1) };
    Ok(match found.kind {
        kind::CREATURE => creature::armor_class(w, found.creature.need()?)? as i32,
        kind::ITEM | kind::PLACEABLE | kind::DOOR => 0,
        _ => -1,
    })
}

/// GetIsImmune's last immunity type plus one.
pub const IMMUNITY_TYPES: i32 = 0x22;

/// GetIsImmune(creature, immunity, versus): for an object with a CSWSCreature
/// (whatever its type) and an immunity of 1..=0x21, its stats' GetEffectImmunity(immunity
/// the versus creature by id or none); 0 otherwise.
pub fn is_immune<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, id: u32, immunity: i32, versus: u32) -> Answer<i32> {
    let versus = creature_by_id(w, o, versus)?;
    let Some(c) = any_creature(w, o, id)? else { return Ok(0) };
    if !(1..IMMUNITY_TYPES).contains(&immunity) {
        return Ok(0);
    }
    Ok(stats::effect_immunity(w, stats_of(w, c)?, immunity as u8, versus)? as i32)
}

/// The routines here, by name.
pub const ROUTINES: &[&str] = &[
    "GetAbilityScore",
    "GetAbilityModifier",
    "GetHitDice",
    "GetCurrentHitPoints",
    "GetMaxHitPoints",
    "GetCurrentForcePoints",
    "GetMaxForcePoints",
    "GetClassByPosition",
    "GetLevelByPosition",
    "GetLevelByClass",
    "GetHasFeat",
    "GetFeatAcquired",
    "GetSpellAcquired",
    "GetHasSpell",
    "GetSkillRank",
    "GetSkillRankBase",
    "GetRacialType",
    "GetGender",
    "GetSubRace",
    "GetGoodEvilValue",
    "GetAlignmentGoodEvil",
    "GetIsDead",
    "GetIsDebilitated",
    "GetCreatureSize",
    "GetFortitudeSavingThrow",
    "GetReflexSavingThrow",
    "GetWillSavingThrow",
    "GetAC",
    "GetIsImmune",
];

/// One of ROUTINES with its arguments (ints and object ids as the VM pops them), answered.
/// None: not one of these, or arguments of other types.
pub fn answer<W: World + ?Sized, O: ScriptObjects<W> + ?Sized>(w: &W, o: &O, routine: &str, ints: &[i32], objects: &[u32]) -> Option<Answer<i32>> {
    let int = |i: usize| ints.get(i).copied();
    let obj = |i: usize| objects.get(i).copied();
    Some(match routine {
        "GetAbilityScore" => ability_score(w, o, obj(0)?, int(0)?),
        "GetAbilityModifier" => ability_modifier(w, o, int(0)?, obj(0)?),
        "GetHitDice" => hit_dice(w, o, obj(0)?),
        "GetCurrentHitPoints" => hit_points(w, o, obj(0)?, false),
        "GetMaxHitPoints" => hit_points(w, o, obj(0)?, true),
        "GetCurrentForcePoints" => force_points(w, o, obj(0)?, false),
        "GetMaxForcePoints" => force_points(w, o, obj(0)?, true),
        "GetClassByPosition" => class_query(w, o, int(0)?, obj(0)?, ClassQuery::ClassAt),
        "GetLevelByPosition" => class_query(w, o, int(0)?, obj(0)?, ClassQuery::LevelAt),
        "GetLevelByClass" => class_query(w, o, int(0)?, obj(0)?, ClassQuery::LevelOf),
        "GetHasFeat" => has_feat(w, o, int(0)?, obj(0)?, false),
        "GetFeatAcquired" => has_feat(w, o, int(0)?, obj(0)?, true),
        "GetSpellAcquired" => spell_acquired(w, o, int(0)?, obj(0)?),
        "GetHasSpell" => has_spell(w, o, int(0)?, obj(0)?),
        "GetSkillRank" => skill_rank(w, o, int(0)?, obj(0)?, false),
        "GetSkillRankBase" => skill_rank(w, o, int(0)?, obj(0)?, true),
        "GetRacialType" => racial_type(w, o, obj(0)?),
        "GetGender" => gender(w, o, obj(0)?),
        "GetSubRace" => subrace(w, o, obj(0)?),
        "GetGoodEvilValue" => good_evil(w, o, obj(0)?, true),
        "GetAlignmentGoodEvil" => good_evil(w, o, obj(0)?, false),
        "GetIsDead" => is_dead(w, o, obj(0)?),
        "GetIsDebilitated" => is_debilitated(w, o, obj(0)?),
        "GetCreatureSize" => creature_size(w, o, obj(0)?),
        "GetFortitudeSavingThrow" => saving_throw(w, o, obj(0)?, Save::Fort),
        "GetReflexSavingThrow" => saving_throw(w, o, obj(0)?, Save::Reflex),
        "GetWillSavingThrow" => saving_throw(w, o, obj(0)?, Save::Will),
        "GetAC" => armor_class(w, o, obj(0)?),
        "GetIsImmune" => is_immune(w, o, obj(0)?, int(0)?, obj(1)?),
        _ => return None,
    })
}

/// A Left as an answer to leave (for callers that want an Option).
pub fn left<T>(a: Answer<T>) -> Option<T> {
    a.map_err(|Left| ()).ok()
}
