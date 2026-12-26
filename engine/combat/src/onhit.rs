//! The weapon's on-hit properties: on the attacker after a hit's damage
//! roll. Each on-hit property (type 0x20) of the current attack's weapon that the item's
//! upgrades allow is tried: a chance (its own, or iprp_onhitdur.2da's EffectChance when
//! iprp_onhit.2da says the parameter is a duration), the target's saving throw against the
//! property's DC (cost table 25's Value; 20 without), and a handler that builds the effects
//! the attack carries (linked trees of visuals and the condition, with the duration in
//! rounds times three seconds).

use tsl_rules::versus::current_attack_weapon;

use crate::resolve::current;
use crate::*;

/// Item property type 0x20: on hit, and 0x30: monster on hit.
const PROPERTY_ON_HIT: u16 = 0x20;
const PROPERTY_ON_MONSTER_HIT: u16 = 0x30;
/// The cost table the DC comes from.
const COST_TABLE_DC: u8 = 0x19;
/// The DC when the cost table has no value.
const DEFAULT_DC: i32 = 0x14;
/// Effect types the handlers use: the condition (8), death (0x13), visuals (0x1e), a bonus
/// (0x23), item damage (0x25), stun (0x3c), a duration carrier (0x43).
const EFFECT_CONDITION: u16 = 8;
const EFFECT_DEATH: u16 = 0x13;
const EFFECT_VISUAL: u16 = 0x1e;
const EFFECT_BONUS: u16 = 0x23;
const EFFECT_ITEM: u16 = 0x25;
const EFFECT_STUN: u16 = 0x3c;
const EFFECT_CARRIER: u16 = 0x43;
/// Seconds per round of a property's duration; the fixed 30 s of handlers 6 and 7's visuals.
const ROUND_SECONDS: f32 = 3.0;
const THIRTY_SECONDS: f32 = 30.0;
const STUN_SECONDS: f32 = 0.1;

/// A subtype's table row: a duration handler or a plain one, whether
/// a save is rolled, its type and kind, and the chance (100 means always, 0 means none
/// unless the parameter table gives one).
#[derive(Clone, Copy)]
struct Entry {
    duration: bool,
    save: bool,
    save_type: u8,
    save_kind: u8,
    chance: i32,
}

const fn entry(duration: bool, save: bool, save_type: u8, save_kind: u8, chance: i32) -> Entry {
    Entry { duration, save, save_type, save_kind, chance }
}

/// The twelve subtypes.
const ENTRIES: [Entry; 12] = [
    entry(true, true, 3, 10, 0),
    entry(true, true, 3, 10, 0),
    entry(true, true, 1, 0x12, 0),
    entry(true, true, 3, 10, 0),
    entry(true, true, 3, 8, 0),
    entry(true, true, 3, 0, 0),
    entry(false, true, 2, 0, 100),
    entry(false, false, 1, 0xc, 100),
    entry(false, true, 1, 4, 0),
    entry(false, true, 1, 4, 0),
    entry(false, false, 0, 0, 100),
    entry(false, true, 1, 0, 100),
];

fn pair(creator: u32, a: u16, a0: i32, b: u16, b0: i32) -> NewEffect {
    NewEffect::link(creator, NewEffect::new(a, creator).int(0, a0), NewEffect::new(b, creator).int(0, b0))
}

fn chain(creator: u32, link: NewEffect, kind: u16, int0: i32) -> NewEffect {
    NewEffect::link(creator, link, NewEffect::new(kind, creator).int(0, int0))
}

/// The duration handlers' end: temporary for rounds × 3 s, flags 8, UpdateLinked, added to
/// the attack's effects.
fn add_timed<W: CombatWorld + ?Sized>(w: &mut W, attack: W::Attack, link: NewEffect, rounds: i32) -> Answer<()> {
    let link = link.temporary(rounds as f32 * ROUND_SECONDS).flagged(8);
    w.add_effect(attack, AttackList::Effects, link)
}

/// on the attacker.
pub fn on_hit_properties<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    let Some(victim) = w.object_creature(target)? else { return Ok(()) };
    let (round, attack) = current(w, c)?;
    let own = w.creature_id(c);
    let victim_id = w.creature_id(victim);
    let mut weapon = None;
    if w.inventory(c).is_some() {
        let kind = w.attack_get(attack, AttackField::Kind);
        weapon = current_attack_weapon(w, round, kind)?;
    }
    let Some(weapon) = weapon else { return Ok(()) };
    let upgrades = w.item_upgrades(weapon);
    let count = w.property_count(weapon, 1);
    let mut i = 0;
    while i < count {
        let property = w.property(weapon, 1, i as usize);
        i += 1;
        let slot = w.property_upgrade_slot(property);
        let allowed = slot == 0xff || (1u32 << (slot & 0x1f)) & upgrades != 0;
        if !allowed || (w.property_type(property) != PROPERTY_ON_HIT && w.property_type(property) != PROPERTY_ON_MONSTER_HIT) {
            continue;
        }
        let subtype = w.property_subtype(property);
        let Some(e) = ENTRIES.get(subtype as usize).copied() else { continue };
        let (mut chance, mut rounds) = (e.chance, 0i32);
        let param = w.property_param1_value(property) as i32;
        // "Param1ResRef" of the subtype's row: 1 means the parameter is a duration row.
        let (resref, found) = w.int_entry(Table::OnHit, subtype as i32, c"Param1ResRef")?;
        if found && resref == Some(1) {
            if let Some(v) = w.int_entry(Table::OnHitParams, param, c"EffectChance")?.0 {
                chance = v;
            }
            if let Some(v) = w.int_entry(Table::OnHitParams, param, c"DurationRounds")?.0 {
                rounds = v;
            }
        }
        let cost = w.property_value(property) as i32;
        let mut dc = DEFAULT_DC;
        let (value, found) = w.int_entry(Table::Cost(COST_TABLE_DC), cost, c"Value")?;
        if found {
            dc = value.unwrap_or(0);
        }
        let passes = |w: &mut W| -> Answer<bool> {
            if e.save {
                Ok(crate::saves::saving_throw_roll(w, victim, e.save_type, dc as u16, e.save_kind, own, 1)? == 0)
            } else {
                Ok(true)
            }
        };
        if !e.duration {
            if (chance == 100 || rand(w)? % 100 < chance) && passes(w)? {
                plain_handler(w, attack, own, victim, victim_id, subtype, property, param)?;
            }
        } else if chance > 0 && rounds > 0 && rand(w)? % 100 < chance && passes(w)? {
            duration_handler(w, attack, own, subtype, rounds)?;
        }
    }
    Ok(())
}

/// Handlers 0-5 (duration in rounds).
fn duration_handler<W: CombatWorld + ?Sized>(w: &mut W, attack: W::Attack, own: u32, subtype: u16, rounds: i32) -> Answer<()> {
    match subtype {
        0 => {
            w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_VISUAL, own).int(0, 0x5e))?;
            let l = pair(own, EFFECT_CONDITION, 6, EFFECT_VISUAL, 7);
            let l = chain(own, l, EFFECT_VISUAL, 0xcf);
            let l = chain(own, l, EFFECT_CARRIER, 0x1b);
            add_timed(w, attack, l, rounds)
        }
        1 => {
            let l = pair(own, EFFECT_CONDITION, 4, EFFECT_VISUAL, 0xd0);
            let l = chain(own, l, EFFECT_VISUAL, 0xcf);
            let l = chain(own, l, EFFECT_CARRIER, 0x1d);
            add_timed(w, attack, l, rounds)
        }
        2 => {
            let l = pair(own, EFFECT_CONDITION, 5, EFFECT_VISUAL, 0xe8);
            let l = chain(own, l, EFFECT_VISUAL, 0x52);
            let l = chain(own, l, EFFECT_VISUAL, 0xcf);
            let l = chain(own, l, EFFECT_CARRIER, 0xf);
            add_timed(w, attack, l, rounds)
        }
        3 => {
            let l = pair(own, EFFECT_CONDITION, 1, EFFECT_VISUAL, 0xd0);
            let l = chain(own, l, EFFECT_VISUAL, 0xcf);
            let l = chain(own, l, EFFECT_CARRIER, 0x11);
            add_timed(w, attack, l, rounds)
        }
        4 => {
            let l = pair(own, EFFECT_CONDITION, 2, EFFECT_VISUAL, 0xda);
            let l = chain(own, l, EFFECT_VISUAL, 0xcf);
            let l = chain(own, l, EFFECT_CARRIER, 6);
            add_timed(w, attack, l, rounds)
        }
        5 => {
            w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_VISUAL, own).int(0, 0x5f))?;
            let l = pair(own, 3, 0, EFFECT_VISUAL, 0xcf);
            let l = chain(own, l, EFFECT_CARRIER, 0x1c);
            add_timed(w, attack, l, rounds)
        }
        _ => Ok(()),
    }
}

/// Handlers 6-11 (the property itself).
#[allow(clippy::too_many_arguments)]
fn plain_handler<W: CombatWorld + ?Sized>(w: &mut W, attack: W::Attack, own: u32, victim: W::Creature, victim_id: u32, subtype: u16, property: W::Property, param: i32) -> Answer<()> {
    match subtype {
        6 => {
            w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_VISUAL, own).int(0, 0x5b).temporary(THIRTY_SECONDS))?;
            let item = NewEffect::new(EFFECT_ITEM, own).int(0, param).int(1, 1);
            let flags = if w.property_type(property) == 0x30 { 0x10 } else { 0x18 };
            let l = chain(own, item, EFFECT_CARRIER, 0x1c).temporary(THIRTY_SECONDS).flagged(flags);
            w.add_effect(attack, AttackList::Effects, l)?;
            let message = Message::new(0).object(0, victim_id).int(0, 0x8e).int(1, param as u32).int(2, 1).float(0, THIRTY_SECONDS);
            w.add_message(attack, AttackList::Messages, message);
            Ok(())
        }
        7 => {
            let mut l = pair(own, EFFECT_BONUS, param, EFFECT_CARRIER, 0x17);
            l.duration_type = 2;
            l.flags = 8;
            w.add_effect(attack, AttackList::Effects, l)
        }
        8 => {
            let stats = w.creature_stats(victim).need()?;
            if w.race(stats) as i32 == param {
                w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_VISUAL, own).int(0, 0x32))?;
                w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_DEATH, own).int(0, 0).int(1, 1))?;
            }
            Ok(())
        }
        9 => {
            let stats = w.creature_stats(victim).need()?;
            if tsl_rules::alignment_group(w.alignment(stats)) == param {
                w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_VISUAL, own).int(0, 0x32))?;
                w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_DEATH, own).int(0, 0).int(1, 1))?;
            }
            Ok(())
        }
        10 => w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_DEATH, own).int(0, 0).int(1, 1)),
        11 => w.add_effect(attack, AttackList::Effects, NewEffect::new(EFFECT_STUN, own).temporary(STUN_SECONDS)),
        _ => Ok(()),
    }
}
