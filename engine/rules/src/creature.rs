//! The creature (rules batch 2): maximum hit points and Force points, levelling up, which
//! skills and powers a creature can use.

use crate::stats::{ac_feat_mod, class_level, class_slots, debilitated, dex_mod, has_feat, level, level_stats, skill_rank, spell_known};
use crate::tables::{class_can_use_skill, class_natural_ac, is_jedi, multiplier_set, scaled_bonus};
use crate::*;

/// Feats: toughness (+2, improved; +1), +25 (once for the PC, per level for others), and
/// +4/+3/+2 hit points per level for others.
const FEAT_IMPROVED_TOUGHNESS: u16 = 0x7c;
const FEAT_TOUGHNESS: u16 = 0x54;
const FEAT_HIT_POINTS_25: u16 = 0xce;
const HIT_POINT_FEATS: [(u16, i32); 3] = [(0xe1, 4), (0xe0, 3), (0x5f, 2)];
/// +40 maximum Force points.
const FEAT_FORCE_POINTS_40: u16 = 0x74;
/// The race without Force points.
const RACE_DROID: u16 = 5;
const FORCE_BONUS_CLASSES: [u8; 3] = [4, 15, 12];
const EFFECT_FORCE_BONUS_50: u16 = 109;

/// Whether a PC's numbers come from its level-up records: an NPC isn't being played in its
/// place.
fn plays_itself<W: Server + ?Sized>(w: &W) -> Answer<bool> {
    Ok(w.played_npc()? == -1)
}

/// A PC's level-up record (GetLevelStats); the game reads through it unchecked.
fn level_record<W: CreatureStats + ?Sized>(w: &W, s: W::Stats, index: u8) -> Answer<W::LevelRecord> {
    level_stats(w, s, index).need()
}

/// CSWSCreature::GetMaxHitPoints(include toughness). A PC playing
/// itself: each level's rolled hit points plus the CON modifier (at least 1), plus toughness
/// per level, plus 25 once. Anyone else: the creature's base maximum plus (CON modifier +
/// toughness + 25 + the per-level feats) times its level, but at least its level (plus the
/// feats times its level).
pub fn max_hit_points<W: World + ?Sized>(w: &W, c: W::Creature, toughness: bool) -> Answer<i16> {
    let stats = w.creature_stats(c).need()?;
    let con = w.ability_modifier(stats, Ability::Con) as i32;
    let toughness_bonus = || {
        if !toughness {
            0
        } else if has_feat(w, stats, FEAT_IMPROVED_TOUGHNESS) {
            2
        } else if has_feat(w, stats, FEAT_TOUGHNESS) {
            1
        } else {
            0
        }
    };
    if w.is_pc(stats) == 1 && plays_itself(w)? {
        let level = level(w, stats, false)?;
        let mut total = 0i32;
        for i in 0..level {
            let record = level_record(w, stats, i)?;
            let hp = (w.level_record_hit_points(record) as i32 + con).max(1);
            total = total.wrapping_add(hp + toughness_bonus());
        }
        if has_feat(w, stats, FEAT_HIT_POINTS_25) {
            total = total.wrapping_add(25);
        }
        return Ok(total as i16);
    }
    let mut per_level = toughness_bonus();
    if has_feat(w, stats, FEAT_HIT_POINTS_25) {
        per_level += 25;
    }
    if let Some(&(_, bonus)) = HIT_POINT_FEATS.iter().find(|(feat, _)| has_feat(w, stats, *feat)) {
        per_level += bonus;
    }
    let base = w.base_max_hit_points(c) as i32;
    let level = level(w, stats, false)? as i32;
    let total = if base.wrapping_add(con.wrapping_mul(level)) < level {
        level.wrapping_add(level.wrapping_mul(per_level))
    } else {
        base.wrapping_add(con.wrapping_add(per_level).wrapping_mul(level))
    };
    Ok(total as i16)
}

/// GetMaxHitPoints through the creature's dispatch table, as other functions call it: this one when
/// the slot is CSWSCreature's, else left to the game.
pub fn max_hit_points_virtual<W: World + ?Sized>(w: &W, c: W::Creature, toughness: bool) -> Answer<i16> {
    if !w.own_max_hit_points(c) {
        return Err(Left);
    }
    max_hit_points(w, c, toughness)
}

/// : an effect of this type among the creature's (any of them, unsorted).
pub fn has_effect_type<W: Creatures + ?Sized>(w: &W, c: W::Creature, kind: u32) -> bool {
    let count = w.effect_count(c);
    (0..count.max(0) as usize).any(|i| w.effect_type(w.effect(c, i)) as u32 == kind)
}

/// : one of the creature's classes is a Jedi class.
pub fn has_jedi_class<W: CreatureStats + ?Sized>(w: &W, s: W::Stats) -> bool {
    class_slots(w, s).any(|(_, class)| is_jedi(class as i32))
}

/// +50 for a Force bonus class (any slot) under effect 109.
fn force_class_bonus<W: World + ?Sized>(w: &W, s: W::Stats, c: W::Creature) -> i32 {
    let any = class_slots(w, s).any(|(_, class)| FORCE_BONUS_CLASSES.contains(&class));
    if any && has_effect_type(w, c, EFFECT_FORCE_BONUS_50 as u32) { 50 } else { 0 }
}

/// CSWSCreature::GetMaxForcePoints: 0 for droids. A PC playing itself whose last
/// class is a Jedi one: each level's rolled points plus the WIS modifier (at least 1; a level
/// that rolled none adds none), +40 by feat, the creature's bonus and 50 by class and effect
/// not below 0. Anyone else with a Jedi class: the stats' maximum plus WIS modifier times
/// level, the same bonuses (all as a short), at least the level.
pub fn max_force_points<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<i16> {
    Ok(max_force_points_register(w, c)? as i16)
}

pub fn max_force_points_register<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<u32> {
    let stats = w.creature_stats(c).need()?;
    if w.race(stats) == RACE_DROID {
        return Ok(0);
    }
    let level = level(w, stats, false)?;
    let wis = w.ability_modifier(stats, Ability::Wis) as i32;
    let bonus = w.force_points_bonus_max(c);
    if w.is_pc(stats) != 0 && plays_itself(w)? {
        let count = w.class_count(stats);
        let last = count.wrapping_sub(1);
        let class = if last < count { w.slot_class(stats, last) } else { 0xff };
        if !is_jedi(class as i32) {
            return Ok(0);
        }
        let mut sum = 0i32;
        for i in 0..level {
            let record = level_record(w, stats, i)?;
            let rolled = w.level_record_force_points(record) as i32;
            if rolled != 0 {
                sum = sum.wrapping_add((rolled + wis).max(1));
            }
        }
        if has_feat(w, stats, FEAT_FORCE_POINTS_40) {
            sum = sum.wrapping_add(40);
        }
        sum = sum.wrapping_add(bonus).wrapping_add(force_class_bonus(w, stats, c));
        return Ok(sum.max(0) as u32);
    }
    let mut points = (w.base_max_force_points(stats) as i32 + wis * level as i32) as i16;
    if has_feat(w, stats, FEAT_FORCE_POINTS_40) {
        points = (points as i32 + 40) as i16;
    }
    points = (points as i32).wrapping_add(bonus) as i16;
    points = (points as i32 + force_class_bonus(w, stats, c)) as i16;
    if !has_jedi_class(w, stats) {
        return Ok(0);
    }
    let result = if level as i32 > points as i32 { level as u16 } else { points as u16 };
    Ok((points as i32 as u32 & 0xffff_0000) | result as u32)
}

/// CSWSCreatureStats::CanLevelUp: below the level cap, with the experience for the
/// next level, alive (the creature's GetDead) and, for a party member, above 0 hit points.
pub fn can_level_up<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<bool> {
    let level = level(w, s, false)?;
    if level as i32 >= w.max_level()? {
        return Ok(false);
    }
    let needed = w.experience_for_level(level)?;
    if w.experience(s) < needed {
        return Ok(false);
    }
    let creature = w.stats_creature(s).need()?;
    if w.dead(creature)? {
        return Ok(false);
    }
    if w.party_member(creature) != 0 && w.current_hit_points(creature)? <= 0 {
        return Ok(false);
    }
    Ok(true)
}

/// The level a PC's experience reaches: from GetLevel(0) up while the experience
/// covers the next level and the cap allows; anyone else's level as it is.
pub fn experience_level<W: World + ?Sized>(w: &W, s: W::Stats) -> Answer<u8> {
    let mut level = level(w, s, false)?;
    if w.is_pc(s) == 1 {
        let experience = w.experience(s);
        while experience >= w.experience_for_level(level)? && (level as i32) < w.max_level()? {
            level = level.wrapping_add(1);
        }
    }
    Ok(level)
}

/// The skill numbers that mean skill 1 to this check.
const SKILL_1_ALIASES: [u8; 3] = [100, 101, 102];
/// Skill 2 is usable with these Force powers known, or this feat.
const SKILL_2_POWERS_ANY: [i32; 3] = [0x9c, 0x9d, 0x9e];
const FEAT_SKILL_2: u16 = 0xc9;

/// CSWSCreatureStats::: whether the creature can use a skill (100-102
/// meaning skill 1): skill 2 with a power or feat for it; a skill usable untrained if one of
/// the creature's classes can use it (by the skill number as given); else with ranks in it.
pub fn can_use_skill<W: World + ?Sized>(w: &W, s: W::Stats, given: u8) -> Answer<bool> {
    let skill = if SKILL_1_ALIASES.contains(&given) { 1 } else { given };
    if skill >= w.skill_count()? {
        return Ok(false);
    }
    if skill == 2 && (SKILL_2_POWERS_ANY.iter().any(|&power| spell_known(w, s, 0, power)) || has_feat(w, s, FEAT_SKILL_2)) {
        return Ok(true);
    }
    let flags = w.skill_flags(skill as u16)?.need()?;
    if flags >> 1 & 1 != 0 {
        for (_, class) in class_slots(w, s) {
            let def = w.class(class)?.need()?;
            if class_can_use_skill(w, def, given as u16)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    Ok(skill_rank(w, s, skill, None, true)? as i8 > 0)
}

/// CSWSCreature::GetArmorClass, which SaveStats writes as ArmorClass: 10 plus the
/// classes' natural armor class at their levels (and ArmorMult times the spawn level for a
/// scaled creature that isn't a party member), plus the armor, shield and deflection parts with
/// their bonuses less penalties (each as a signed byte), the dodge bonus less penalty (at most
/// 10), the natural bonus less penalty plus NaturalAC (a signed byte), GetDEXMod(armor) and
/// GetTotalACFeatMod; 4 less while debilitated (flagged too). All in a short, as the game sums.
pub fn armor_class<W: World + ?Sized>(w: &W, c: W::Creature) -> Answer<i16> {
    let s = w.creature_stats(c).need()?;
    let mut natural = 0i16;
    for (slot, class) in class_slots(w, s).collect::<Vec<_>>() {
        let def = w.class(class)?.need()?;
        natural = natural.wrapping_add(class_natural_ac(w, def, class_level(w, s, slot, false) as i32)? as i16);
    }
    if let Some(set) = multiplier_set(w, c) {
        natural = natural.wrapping_add(scaled_bonus(w, c, set, b"ArmorMult")? as i16);
    }
    let part = |p: AcPart| w.ac_part(s, p) as i32;
    let byte = |v: i32| v as i8 as i16;
    let dodge = part(AcPart::DodgeBonus) - part(AcPart::DodgePenalty);
    let dodge = if dodge < 0xb { dodge as i8 } else { 10 };
    let mut ac = 10i16
        .wrapping_add(natural)
        .wrapping_add(byte(part(AcPart::Armor) + (part(AcPart::ArmorBonus) - part(AcPart::ArmorPenalty))))
        .wrapping_add(byte(part(AcPart::Shield) + (part(AcPart::ShieldBonus) - part(AcPart::ShieldPenalty))))
        .wrapping_add(byte(part(AcPart::Deflection) - part(AcPart::DeflectionPenalty)))
        .wrapping_add(dodge as i16);
    ac = ac.wrapping_add(byte((part(AcPart::NaturalBonus) - part(AcPart::NaturalPenalty)) + part(AcPart::NaturalAc)));
    ac = ac.wrapping_add(dex_mod(w, s, true)? as i8 as i16);
    ac = ac.wrapping_add(ac_feat_mod(w, s)? as i8 as i16);
    if debilitated(w, c, true)? {
        ac = ac.wrapping_sub(4);
    }
    Ok(ac)
}
