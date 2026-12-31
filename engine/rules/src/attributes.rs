//! CSWSCreature::UpdateAttributesOnEffect(effect):
//! after an ability effect (types 36, 37) is applied or removed, the ability in its integer 0
//! is worked out again (GetXStat: base, effects, race) and its cached modifier
//! (CalcStatModifier) stored; then by ability:
//! - STR, DEX: the combat information is out of date
//! - CON: the hit points follow the maximum's change (SetCurrentHitPoints, Min1HP), and a
//! creature that died of it (GetDead, or a party member at 0 hit points or below) gets a death
//! effect from the effect's creator, as an event (AddEventDeltaTime, event 5)
//! - INT: AdjustSpellUsesPerDay
//! - WIS, CHA: the current Force points follow the maximum's change, AdjustSpellUsesPerDay.
//!
//! CSWSCreatureStats::AdjustSpellUsesPerDay is here too: for each Jedi class slot
//! the slot's spell slots become the class's spells per day at its level (0 for every KOTOR II
//! class: their spell gain tables are empty), and when that lost some, the uses lose as many
//! (not below 0).

use crate::creature::{max_force_points, max_hit_points_virtual};
use crate::stats::ability_score_base_and_effects;
use crate::tables::{is_jedi, stat_modifier};
use crate::{Ability, Answer, ClassTable, CreatureEffectField, EffectLists, Need};

/// The ability effects' types.
const ABILITY_INCREASE: u16 = 36;
const ABILITY_DECREASE: u16 = 37;
/// The death effect's type.
const TYPE_DEATH: u16 = 19;

/// What UpdateAttributesOnEffect read before it changed anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Before {
    /// The effect's integer 0: the ability (0 STR .. 5 CHA; anything else does nothing).
    pub ability: i32,
    /// CON: dead (GetDead), a party member at 0 hit points or below, GetMaxHitPoints(1),
    /// GetCurrentHitPoints(1).
    pub dead: bool,
    pub party_down: bool,
    pub max_hit_points: i16,
    pub hit_points: i16,
    /// WIS, CHA: GetMaxForcePoints and the stats' current Force points.
    pub max_force_points: i16,
    pub force_points: i16,
    /// INT, WIS, CHA: each class slot's (spell uses, spell slots) as AdjustSpellUsesPerDay
    /// finds them.
    pub spells: Vec<(u8, u8)>,
}

/// The first half: None when there's nothing to do (no effect, or not an ability effect).
pub fn before<W: EffectLists + ?Sized>(w: &W, c: W::Creature, e: Option<W::Effect>) -> Answer<Option<Before>> {
    let Some(e) = e else { return Ok(None) };
    let kind = w.effect_type(e);
    if kind != ABILITY_INCREASE && kind != ABILITY_DECREASE {
        return Ok(None);
    }
    let ability = w.effect_integer(e, 0)?;
    let mut b = Before { ability, dead: false, party_down: false, max_hit_points: 0, hit_points: 0, max_force_points: 0, force_points: 0, spells: Vec::new() };
    match ability {
        2 => {
            b.dead = w.dead(c)?;
            b.party_down = w.party_member(c) != 0 && w.current_hit_points(c)? < 1;
            b.max_hit_points = max_hit_points_virtual(w, c, true)?;
            b.hit_points = w.current_hit_points_alone(c)?;
        }
        3..=5 => {
            let s = w.creature_stats(c).need()?;
            if ability != 3 {
                b.max_force_points = max_force_points(w, c)?;
                b.force_points = w.force_points(s);
            }
            b.spells = (0..w.class_count(s)).map(|slot| (w.slot_spell_uses(s, slot), w.slot_spell_slots(s, slot))).collect();
        }
        _ => {}
    }
    Ok(Some(b))
}

/// CalcStatModifier(GetXStat) into the stats' cached modifier (excluding dynamic Balance CHA
/// so leaving the Balance Zone never leaves a stale cached CHA modifier).
fn recompute<W: EffectLists + ?Sized>(w: &mut W, s: W::Stats, ability: Ability) -> Answer<()> {
    let m = stat_modifier(ability_score_base_and_effects(w, s, ability)?) as i8;
    w.set_ability_modifier(s, ability, m);
    Ok(())
}

/// The second half.
pub fn after<W: EffectLists + ?Sized>(w: &mut W, c: W::Creature, e: W::Effect, b: &Before) -> Answer<()> {
    let s = w.creature_stats(c).need()?;
    match b.ability {
        0 | 1 => {
            recompute(w, s, if b.ability == 0 { Ability::Str } else { Ability::Dex })?;
            w.set_creature_effect_field(c, CreatureEffectField::CombatDirty, 1);
        }
        2 => {
            recompute(w, s, Ability::Con)?;
            let max = max_hit_points_virtual(w, c, true)?;
            let o = w.object_of(c);
            set_current_hit_points(w, o, b.hit_points as i32 + (max as i32 - b.max_hit_points as i32));
            // Died of it: a death effect from the effect's creator, as an event.
            let died = if !b.dead && w.dead(c)? {
                true
            } else {
                !b.party_down && w.party_member(c) != 0 && w.current_hit_points(c)? < 1
            };
            if died {
                let creator = w.effect_creator(e);
                w.schedule_death(c, creator)?;
            }
        }
        3 => {
            recompute(w, s, Ability::Int)?;
            adjust_spell_uses_per_day(w, s, &b.spells)?;
        }
        4 | 5 => {
            recompute(w, s, if b.ability == 4 { Ability::Wis } else { Ability::Cha })?;
            let max = max_force_points(w, c)?;
            let next = (b.force_points as i32 + (max as i32 - b.max_force_points as i32)).clamp(0, i16::MAX as i32) as i16;
            w.set_force_points(s, next);
            adjust_spell_uses_per_day(w, s, &b.spells)?;
        }
        _ => {}
    }
    Ok(())
}

/// UpdateAttributesOnEffect whole.
pub fn update_attributes_on_effect<W: EffectLists + ?Sized>(w: &mut W, c: W::Creature, e: Option<W::Effect>) -> Answer<()> {
    match (before(w, c, e)?, e) {
        (Some(b), Some(e)) => after(w, c, e, &b),
        _ => Ok(()),
    }
}

/// CSWSObject::SetCurrentHitPoints(hp): the hit points, at least 1 for a Min1HP
/// object.
pub fn set_current_hit_points<W: EffectLists + ?Sized>(w: &mut W, o: W::Object, hp: i32) {
    let hp = if w.min_one_hp(o) != 0 && hp < 1 { 1 } else { hp };
    w.set_current_hit_points_field(o, hp);
}

/// The death effect UpdateAttributesOnEffect schedules: CGameEffect(1), type 19, the duration
/// bits cleared, integer 1 set to 1 (SetCreator(creator) besides), for the adapters that make
/// one.
pub fn death_effect_fields() -> (u16, u16, usize, i32) {
    (TYPE_DEATH, !crate::game_effect::DURATION_BITS, 1, 1)
}

/// CSWClass's spells per day at a level : 0xff (none) for level 0 or
/// past 50, or where the spell gain table's byte for the level isn't above 0; else the spells
/// known table's byte.
pub fn class_spells_per_day<W: EffectLists + ?Sized>(w: &W, class: W::Class, level: u8) -> u8 {
    if level == 0 || level > 0x32 {
        return 0xff;
    }
    if w.class_table_byte(class, ClassTable::SpellGain, level) > 0 { w.class_table_byte(class, ClassTable::SpellKnown, level) } else { 0xff }
}

/// : the spells per day a class slot gets at its level (its class's
/// 0 where the class has no entry or the table says none; the CHA bonus only counts for a spell
/// level above 0, never here).
pub fn slot_spells_per_day<W: EffectLists + ?Sized>(w: &W, s: W::Stats, slot: u8) -> Answer<u8> {
    let class = if slot < w.class_count(s) { w.slot_class(s, slot) } else { 0xff };
    let Some(def) = w.class(class)? else { return Ok(0) };
    // : the slot's level (0 past the count).
    let level = if slot < w.class_count(s) { w.slot_level(s, slot) } else { 0 };
    let v = class_spells_per_day(w, def, level);
    Ok(if v == 0xff { 0 } else { v })
}

/// CSWSCreatureStats::AdjustSpellUsesPerDay with `spells` the slots' (uses, slots)
/// before: each Jedi slot's spell slots become its spells per day, and when they went down the
/// uses go down as much (0 when they'd go below).
pub fn adjust_spell_uses_per_day<W: EffectLists + ?Sized>(w: &mut W, s: W::Stats, spells: &[(u8, u8)]) -> Answer<()> {
    for slot in 0..w.class_count(s) {
        let class = w.slot_class(s, slot);
        if !is_jedi(class as i32) {
            continue;
        }
        let (uses, slots) = spells.get(slot as usize).copied().unwrap_or((w.slot_spell_uses(s, slot), w.slot_spell_slots(s, slot)));
        let per_day = slot_spells_per_day(w, s, slot)?;
        let change = per_day as i32 - slots as i32;
        w.set_slot_spell_slots(s, slot, per_day);
        if change < 0 {
            let left = (uses as i32 + change).max(0) as u8;
            w.set_slot_spell_uses(s, slot, left);
        }
    }
    Ok(())
}
