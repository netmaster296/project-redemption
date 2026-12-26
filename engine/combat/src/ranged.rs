//! A ranged attack's delivery: on the attacker, when the current
//! attack's first history entry is due. The attack data event (for a shot that was fired)
//! the attack's messages as events, a miss's bolt flying to the landing point, a landed bolt's
//! damage (a deflected one flies elsewhere; one deflected back hurts the attacker through its
//! own resistance and immunity), the attack's effects and self-events as events, and the
//! clients told of the bolt.

use tsl_rules::stats::{SLOT_LEFT, SLOT_RIGHT, effect_immunity, has_feat};
use tsl_rules::versus::damage_flags;
use tsl_rules::{BaseItemField, combat::base_of, combat::held};

use crate::attack::{deflected_point, travel_time};
use crate::damage::{damage_immunity, damage_resistance};
use crate::data::{base_damage, damage_slot};
use crate::deliver::{DAMAGE_INTEGERS, EFFECT_DAMAGE, event, is_deflected};
use crate::roll::{put32, put8};
use crate::round::ENTRY_SIZE;
use crate::*;

/// The visual of a bolt in flight (effect 30, integer 0 = 0xfc0, the landing point as its
/// floats), an apply event to the area after the travel time.
fn bolt_visual<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, point: [f32; 3], travel: u32) -> Answer<()> {
    let attacker = w.creature_id(c);
    let mut effect = NewEffect::new(effect_type::VISUAL, attacker).int(0, 0xfc0);
    effect.floats = vec![(0, point[0]), (1, point[1]), (2, point[2])];
    // AddEventDeltaTime's object is `*(GetArea + 0x124)`, the id.
    let area = w.area_of(c)?;
    let area = w.area_id(area)?;
    w.add_event(0, travel, attacker, area, event::APPLY_EFFECT, EventData::Effect(effect))
}

/// on the attacker: a knockdown effect delivered
/// notes in the attack that the target was immune to the special attack behind it
/// by the attack's.
fn knockdown_immunity_note<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32) -> Answer<()> {
    let Some(victim) = w.creature_by_id(target_id)? else { return Ok(()) };
    let (_, attack) = crate::resolve::current(w, c)?;
    let stats = w.creature_stats(victim).need()?;
    let immune = |w: &W, kind: u8| effect_immunity(w, stats, kind, Some(c));
    let feats = |w: &W, list: &[u16]| list.iter().any(|&f| has_feat(w, stats, f));
    let noted = match w.attack_get(attack, AttackField::At(0x145, 1)) as u8 {
        1 => immune(w, 0x10)?,
        2 => immune(w, 4)? || feats(w, &[0x62, 99, 100, 200]),
        4 => immune(w, 0xc)? || feats(w, &[99, 100]),
        5 => immune(w, 6)? || feats(w, &[100]),
        6 => immune(w, 0xd)?,
        8 => feats(w, &[200]),
        0xe => immune(w, 0x1c)?,
        0x10 => immune(w, 0x21)?,
        0x12 => immune(w, 1)?,
        _ => false,
    };
    if noted {
        put32(w, attack, 0x150, 1);
    }
    Ok(())
}

fn entry_u32(entry: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(entry[at..at + 4].try_into().unwrap_or([0; 4]))
}

/// on the attacker.
pub fn ranged_delivery<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32) -> Answer<()> {
    let round = w.combat_round(c).need()?;
    let index = w.round_get(round, RoundValue::CurrentAttack);
    let attack = w.attack(round, index as u8);
    let attacker = w.creature_id(c);
    let travel = w.attack_get(attack, AttackField::At(0x10, 2));
    let entry = if w.history_len(attack) > 0 { w.history_first(attack)? } else { vec![0u8; ENTRY_SIZE] };
    let (fired, landed, hand) = (entry_u32(&entry, 0x10), entry_u32(&entry, 0x14), entry_u32(&entry, 0x2c));
    if fired != 0 {
        w.add_event(0, index, attacker, target_id, event::ATTACK, EventData::Attack(attack))?;
    }
    for j in 0..w.list_len(attack, AttackList::Messages).max(0) as usize {
        let message = w.list_entry(attack, AttackList::Messages, j);
        w.add_event(0, travel, attacker, target_id, event::MESSAGE, EventData::Entry(message))?;
    }
    w.set_list_len(attack, AttackList::Messages, 0);
    let point = |w: &W| -> [f32; 3] { std::array::from_fn(|i| f32::from_bits(w.attack_get(attack, AttackField::At(0x68 + 4 * i as u16, 4)))) };
    if landed == 0 {
        let p = point(w);
        bolt_visual(w, c, p, travel)?;
    } else {
        let mut damages = true;
        let mut back = false;
        let victim = w.creature_by_id(target_id)?;
        let result = w.attack_get(attack, AttackField::Result) as u8;
        if is_deflected(result) && victim.is_some() {
            if result == 8 || result == 10 {
                damages = false;
                let target = w.object_by_id(target_id)?.need()?;
                let p = deflected_point(w, c, target)?;
                let t = travel_time(w, c, p, false) as u32;
                bolt_visual(w, c, p, t)?;
                for (i, v) in p.iter().enumerate() {
                    put32(w, attack, 0x68 + 4 * i as u16, v.to_bits());
                }
                put32(w, attack, 0x18, t);
            } else {
                back = true;
            }
        }
        if damages {
            let mut effect = NewEffect::new(EFFECT_DAMAGE, attacker);
            effect.integers = DAMAGE_INTEGERS;
            for slot in 0..15 {
                effect = effect.int(slot as u32, signed(w, attack, AttackField::Damage(slot)));
            }
            effect = effect.int(0x10, travel as i32).int(0x13, 1).int(0x14, 1).int(0x15, 1);
            if !back {
                w.add_event(0, travel, attacker, target_id, event::APPLY_EFFECT, EventData::Effect(effect))?;
            } else if victim.is_some() {
                let own = w.creature_as_object(c);
                let base = base_damage(w, attack);
                let flags = damage_flags(w, c)? as u16;
                let v = damage_resistance(w, own, Some(c), base, flags, 0, 0, 0)?;
                let v = damage_immunity(w, own, Some(c), v, flags, 0, 0)?;
                let slot = damage_slot(w, flags as i32)?;
                effect = effect.int(slot as u32, v).int(0xe, v);
                w.add_event(0, travel.wrapping_mul(2), target_id, attacker, event::APPLY_EFFECT, EventData::Effect(effect))?;
            }
        }
        let mut j = 0usize;
        while (j as i32) < w.list_len(attack, AttackList::Effects) {
            let e = w.list_entry(attack, AttackList::Effects, j);
            if back {
                w.add_event(0, travel.wrapping_mul(2), target_id, attacker, event::APPLY_EFFECT, EventData::Entry(e))?;
            } else if damages {
                w.add_event(0, travel, attacker, target_id, event::APPLY_EFFECT, EventData::Entry(e))?;
                if w.entry_effect_kind(e)?.0 == 8 {
                    knockdown_immunity_note(w, c, target_id)?;
                }
            }
            w.clear_list_entry(attack, AttackList::Effects, j);
            j += 1;
        }
        w.set_list_len(attack, AttackList::Effects, 0);
        for j in 0..w.list_len(attack, AttackList::SelfEvents).max(0) as usize {
            let e = w.list_entry(attack, AttackList::SelfEvents, j);
            w.add_event(0, travel, attacker, attacker, event::SELF, EventData::Entry(e))?;
        }
        w.set_list_len(attack, AttackList::SelfEvents, 0);
    }
    // : the clients told of the bolt from the hand's
    // weapon.
    let slot = match hand {
        0 => SLOT_RIGHT,
        1 => SLOT_LEFT,
        _ => 0,
    };
    if let Some(item) = held(w, c, slot)? {
        put32(w, attack, 0x74, w.item_id(item));
        let result = if landed == 0 { 4 } else { w.attack_get(attack, AttackField::Result) as u8 };
        let base = base_of(w, Some(item))?;
        let ammunition = w.base_field(base, BaseItemField::AmmunitionType) as u8;
        let special = w.attack_get(attack, AttackField::Special) as u16;
        let sniper = matches!(special, 0x12 | 0x1d | 0x52);
        let field_18 = w.attack_get(attack, AttackField::At(0x18, 4));
        let p = point(w);
        put8(w, attack, 0x5c, result as u32);
        w.client_shoot(c, target_id, p, travel, result, hand, ammunition, sniper, field_18)?;
    }
    Ok(())
}
