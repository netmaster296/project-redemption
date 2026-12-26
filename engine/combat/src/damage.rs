use tsl_rules::combat::find_property;
use tsl_rules::effects::{attack_effects, attack_kind as effects_attack_kind};
use tsl_rules::stats::{SLOT_LEFT, SLOT_RIGHT, has_feat};
use tsl_rules::tables::{multiplier_set, server_difficulty_option, spawn_level};
use tsl_rules::versus::{current_attack_weapon, damage_bonus, damage_flags, weapon_attack_type};
use tsl_rules::{BaseItemField, EffectGroup, ftol};

use crate::data::{add_damage, damage_slot};
use crate::resolve::current;
use crate::roll::{get8, get8s, put8};
use crate::*;

const NOTE_DICE: u16 = 0x110;
const NOTE_BONUS: u16 = 0x111;
const NOTE_BONUS_2: u16 = 0x112;
const NOTE_SNEAK: u16 = 0x113;
const NOTE_STR: u16 = 0x114;
const NOTE_SPECIALIZATION: u16 = 0x115;
const NOTE_RESIST_FEAT: u16 = 0x116;
const NOTE_RESIST_PERCENT: u16 = 0x117;
const NOTE_RESIST_TYPE: u16 = 0x118;
const NOTE_RESIST_AFTER_FEAT: u16 = 0x119;
const NOTE_RESIST_AFTER_PERCENT: u16 = 0x11a;
const NOTE_EFFECTS: u16 = 0x120;
/// Item property types: on-hit damage dice (0x33, monster weapons), massive criticals (0x31),
/// no damage (0x1f).
const PROPERTY_MONSTER_DAMAGE: u16 = 0x33;
const PROPERTY_MASSIVE_CRITICAL: u16 = 0x31;
const PROPERTY_NO_DAMAGE: u16 = 0x1f;
/// Base item kinds (ItemType) that are unarmed.
const UNARMED_KINDS: [u8; 2] = [0x13, 0x14];
/// The feats: sneak attack I-X (0x3c-0x45, 1-10 d6); resistance by percent (0x98/0xab 15%,
/// 0x97/0xaa 10%, 0x96/0xa9 5%), 0x7b (10%, at least 2), flat (0xe1, 0xe0, 0x5f).
const SNEAK_FEATS: [(u16, u8); 10] = [(0x45, 10), (0x44, 9), (0x43, 8), (0x42, 7), (0x41, 6), (0x40, 5), (0x3f, 4), (0x3e, 3), (0x3d, 2), (0x3c, 1)];
const PERCENT_15: f64 = 0.15000000596046448;
const PERCENT_10: f64 = 0.10000000149011612;
const PERCENT_5: f64 = 0.05000000074505806;
/// Special attacks that resistance's integer 4 multiplies against.
const RESIST_SPECIALS: [u16; 3] = [0x1c, 0x11, 0x53];
/// The stacking slots (GetTotalEffectBonus's, 108 of them).
const SLOTS: usize = 0x6c;

/// CGameEffect::GetInteger (unchecked in the game: past the count is left to it).
fn int_of<W: CombatWorld + ?Sized>(w: &W, e: W::Effect, i: usize) -> Answer<i32> {
    if i as i32 >= w.effect_int_count(e) {
        return Err(Left);
    }
    Ok(w.effect_int(e, i))
}

/// C2DA::GetINTEntry(row, column) on one of the rules' tables: Some(value) when stored, None
/// when the out-value is left as it was.
fn table_int<W: CombatWorld + ?Sized>(w: &W, table: Table, row: i32, column: &'static std::ffi::CStr) -> Answer<Option<i32>> {
    Ok(w.int_entry(table, row, column)?.0)
}

// --- DoDamageImmunity, DoDamageResistance, DoDamageReduction ----------------------------------------

/// CSWSObject::DoDamageImmunity(attacker, damage, flags, simulate, feedback) (
/// dispatch table 0xac): the object's immunity to the flags' damage types (GetDamageImmunityByFlags
/// the lowest among them, -100..=100) takes its percent off (at least 1 when positive; a
/// negative one adds); unless simulating, a positive immunity sends message 0x3e (the amount
/// taken off, the flags; the object's id) - into the attacker's attack with feedback 1 and an
/// attacker, else as feedback to the object (a creature) and to the attacker.
pub fn damage_immunity<W: CombatWorld + ?Sized>(w: &mut W, object: W::Object, attacker: Option<W::Creature>, damage: i32, flags: u16, simulate: u32, feedback: u32) -> Answer<i32> {
    let immunity = w.damage_immunity_by_flags(object, flags)? as i32;
    let taken = immunity.wrapping_mul(damage) / 100;
    let left = if immunity > 0 { damage.wrapping_sub(taken.max(1)) } else { damage.wrapping_sub(taken) };
    if simulate == 0 && immunity > 0 {
        let message = Message::new(0).int(0, 0x3e).int(1, damage.wrapping_sub(left) as u32).int(2, flags as u32).object(0, w.object_id(object));
        if feedback == 1 && let Some(attacker) = attacker {
            let (_, attack) = current(w, attacker)?;
            w.add_message(attack, AttackList::Messages, message);
        } else {
            if let Some(creature) = w.object_creature(object)? {
                w.send_feedback(creature, 0x3e, Some(message.clone()));
            }
            if let Some(attacker) = attacker {
                w.send_feedback(attacker, 0x3e, Some(message));
            }
        }
    }
    Ok(left)
}

/// CSWSObject::DoDamageResistance(attacker, damage, flags, simulate, feedback, notes) (
/// dispatch table 0xa8): the object's best damage resistance effect (type 2) whose types (integer 0)
/// share a bit with the flags absorbs its amount (integer 1); its integer 3 sharing a bit
/// doubles what the hit uses up of a limited one (integer 2), and so does integer 4 = 1 against
/// three special attacks; a limited one loses that (or is removed when spent) unless
/// simulating, and a message goes to the attacker's attack (0x3f, or 0x42 limited - the other
/// paths build messages with an unset integer and are left to the game). A creature's feats
/// then take off 15/10/5% (0x98, 0x97, 0x96 and their pairs), 10% at least 2 (0x7b) and a flat
/// 8/5/2 (0xe1, 0xe0, 0x5f; the first two plus a share of the rest), noted in the attacker's
/// attack with `notes`. At least 0 is left.
#[allow(clippy::too_many_arguments)]
pub fn damage_resistance<W: CombatWorld + ?Sized>(w: &mut W, object: W::Object, attacker: Option<W::Creature>, damage: i32, flags: u16, simulate: u32, feedback: u32, notes: u32) -> Answer<i32> {
    let creature = w.object_creature(object)?;
    let count = |w: &W| match creature {
        Some(c) => w.effect_count(c),
        None => w.object_effect_count(object),
    };
    let effect_at = |w: &W, i: usize| -> Answer<W::Effect> {
        match creature {
            Some(c) => Ok(w.effect(c, i)),
            None => w.object_effect(object, i),
        }
    };
    let mut overall = 0i32;
    let mut chosen = 0usize;
    let mut doubled = false;
    let mut note_bits = 0i32;
    if count(w) > 0 {
        for bit in 0..15u32 {
            if (flags as i32) >> bit & 1 == 0 {
                continue;
            }
            let mut best = 0i32;
            let mut best_index = 0usize;
            let start = match creature {
                Some(c) => w.first_effect(w.creature_stats(c).need()?, EffectGroup::Resistance) as usize,
                None => 0,
            };
            let mut i = start;
            while (i as i32) < count(w) {
                let effect = effect_at(w, i)?;
                let kind = w.effect_type(effect);
                if kind > effect_type::RESISTANCE {
                    break;
                }
                if kind == effect_type::RESISTANCE {
                    let (types, amount) = (int_of(w, effect, 0)?, int_of(w, effect, 1)?);
                    if (flags as i32) & types != 0 && amount > best {
                        best = amount;
                        best_index = i;
                    }
                    if (flags as i32) & int_of(w, effect, 3)? != 0 {
                        doubled = true;
                    }
                }
                i += 1;
            }
            if best > overall {
                overall = best;
                chosen = best_index;
            }
            if notes != 0 {
                note_bits = (flags as i32) >> bit;
            }
        }
    }
    if overall != 0 {
        let effect = effect_at(w, chosen)?;
        let limit = int_of(w, effect, 2)?;
        let mut times = if doubled { 2 } else { 1 };
        if let Some(attacker) = attacker
            && int_of(w, effect, 4)? == 1
        {
            let (_, attack) = current(w, attacker)?;
            let special = w.attack_get(attack, AttackField::Special) as u16;
            if RESIST_SPECIALS.contains(&special) {
                times += 1;
            }
        }
        let used = damage.wrapping_mul(times);
        if limit != 0 {
            let rest = limit.wrapping_sub(used);
            if rest > 0 {
                if simulate == 0 {
                    w.set_effect_int(effect, 2, rest);
                }
            } else {
                overall = limit;
                if simulate == 0 {
                    let id = w.effect_id(effect);
                    w.remove_effect_by_id(object, id)?;
                }
            }
        }
        if simulate == 0 {
            let mut message = Message::new(0).object(0, w.object_id(object));
            let shown = used.min(overall);
            let kind = if limit == 0 {
                message = message.int(0, 0x3f).int(1, shown as u32);
                0x3f
            } else if limit.wrapping_sub(used) > 0 {
                message = message.int(0, 0x42).int(1, shown as u32).int(2, limit.wrapping_sub(shown) as u32);
                0x42
            } else {
                message = message.int(0, 0x42).int(1, limit as u32).int(2, 0);
                0x42
            };
            if feedback == 1
                && let Some(attacker) = attacker
            {
                let (_, attack) = current(w, attacker)?;
                w.add_message(attack, AttackList::Messages, message);
            } else {
                if let Some(c) = creature {
                    w.send_feedback(c, kind, Some(message.clone()));
                }
                if let Some(attacker) = attacker {
                    w.send_feedback(attacker, kind, Some(message));
                }
            }
        }
    }
    let mut damage = damage;
    if let Some(c) = creature {
        let stats = w.creature_stats(c).need()?;
        let percent = if has_feat(w, stats, 0x98) || has_feat(w, stats, 0xab) {
            Some(PERCENT_15)
        } else if has_feat(w, stats, 0x97) || has_feat(w, stats, 0xaa) {
            Some(PERCENT_10)
        } else if has_feat(w, stats, 0x96) || has_feat(w, stats, 0xa9) {
            Some(PERCENT_5)
        } else {
            None
        };
        if let Some(p) = percent {
            damage = damage.wrapping_sub(ftol(damage as f64 * p));
        }
        if has_feat(w, stats, 0x7b) {
            let off = ftol(damage as f64 * PERCENT_10).max(2);
            damage = damage.wrapping_sub(off);
            if notes != 0 {
                let (_, attack) = current(w, attacker.need()?)?;
                put8(w, attack, NOTE_RESIST_AFTER_FEAT, damage as u32);
                put8(w, attack, NOTE_RESIST_FEAT, off as u32);
                put8(w, attack, NOTE_RESIST_TYPE, note_bits as u32);
            }
        }
        let mut flat = 0i32;
        if has_feat(w, stats, 0xe1) {
            flat = 8;
            if damage.wrapping_sub(8) > 0 {
                flat = damage.wrapping_sub(8).wrapping_mul(10) / 100 + 8;
            }
            damage = damage.wrapping_sub(flat);
        } else if has_feat(w, stats, 0xe0) {
            flat = 5;
            if damage.wrapping_sub(5) > 0 {
                flat = damage.wrapping_sub(5).wrapping_mul(5) / 100 + 5;
            }
            damage = damage.wrapping_sub(flat);
        } else if has_feat(w, stats, 0x5f) {
            flat = 2;
            damage = damage.wrapping_sub(2);
        }
        if flat > 0 && notes != 0 {
            let (_, attack) = current(w, attacker.need()?)?;
            put8(w, attack, NOTE_RESIST_AFTER_PERCENT, damage as u32);
            put8(w, attack, NOTE_RESIST_PERCENT, flat as u32);
            put8(w, attack, NOTE_RESIST_TYPE, note_bits as u32);
        }
    }
    Ok(if damage.wrapping_sub(overall) > 0 { damage.wrapping_sub(overall) } else { 0 })
}

/// CSWSObject::DoDamageReduction(attacker, damage, power, simulate, feedback) (
/// dispatch table 0xa4): the object's damage reduction effect (type 12) with the greatest amount
/// (integer 0; integer 1 the power that gets through it). A limited one (integer 2) is used up
/// by the damage whatever the power (removed when spent); against a lower power the amount
/// comes off (at least 0 left) and, unless simulating, a message goes to the attacker's attack
/// (0x40, or 0x43 limited; the other paths are left to the game). Without one: a creature's
/// damage at least 0, anything else's as it is.
pub fn damage_reduction<W: CombatWorld + ?Sized>(w: &mut W, object: W::Object, attacker: Option<W::Creature>, damage: i32, power: u8, simulate: u32, feedback: u32) -> Answer<i32> {
    let creature = w.object_creature(object)?;
    let Some(c) = creature else {
        // No effects reachable for an object that isn't a creature: as it is.
        return Ok(damage);
    };
    let count = w.effect_count(c);
    let mut i = w.first_effect(w.creature_stats(c).need()?, EffectGroup::Reduction) as usize;
    let mut best: Option<(usize, i32, i32)> = None;
    let mut best_amount = 0i32;
    if count > 0 {
        while (i as i32) < count {
            let effect = w.effect(c, i);
            let kind = w.effect_type(effect);
            if kind > effect_type::REDUCTION {
                break;
            }
            if kind == effect_type::REDUCTION {
                let (amount, other) = (int_of(w, effect, 0)?, int_of(w, effect, 1)?);
                if amount > best_amount {
                    best_amount = amount;
                    best = Some((i, amount, other));
                }
            }
            i += 1;
        }
    }
    let Some((index, mut amount, other)) = best else { return Ok(damage.max(0)) };
    let effect = w.effect(c, index);
    let limit = int_of(w, effect, 2)?;
    if limit != 0 {
        if limit.wrapping_sub(damage) > 0 {
            if simulate == 0 {
                w.set_effect_int(effect, 2, limit.wrapping_sub(damage));
            }
        } else {
            amount = limit;
            if simulate == 0 {
                let id = w.effect_id(effect);
                w.remove_effect_by_id(object, id)?;
            }
        }
    }
    if simulate == 0 && (power as i32) < other {
        let shown = damage.min(amount);
        let mut message = Message::new(0).object(0, w.object_id(object));
        let kind = if limit == 0 {
            message = message.int(0, 0x40).int(1, shown as u32);
            0x40
        } else if limit.wrapping_sub(damage) > 0 {
            message = message.int(0, 0x43).int(1, shown as u32).int(2, limit.wrapping_sub(shown) as u32);
            0x43
        } else {
            message = message.int(0, 0x43).int(1, limit as u32).int(2, 0);
            0x43
        };
        if feedback == 1
            && let Some(attacker) = attacker
        {
            let (_, attack) = current(w, attacker)?;
            w.add_message(attack, AttackList::Messages, message);
        } else {
            w.send_feedback(c, kind, Some(message.clone()));
            if let Some(attacker) = attacker {
                w.send_feedback(attacker, kind, Some(message));
            }
        }
    }
    if (power as i32) >= other {
        return Ok(damage);
    }
    Ok(if damage.wrapping_sub(amount) > 0 { damage.wrapping_sub(amount) } else { 0 })
}

// --- GetTotalEffectBonus's damage case --------------------------------------------------------------

struct Stacks {
    value_up: [i32; SLOTS],
    value_down: [i32; SLOTS],
    spell_up: [i32; SLOTS],
    spell_down: [i32; SLOTS],
    flags_up: [i32; SLOTS],
    flags_down: [i32; SLOTS],
}

/// The damage case's results besides its answer: `*extra` and `*damage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectDamage {
    pub value: i32,
    pub extra: i32,
    pub damage: i32,
}

/// CSWSCreature::GetTotalEffectBonus(2, versus, &extra, physical, simulate, -, -, -, -, off
/// hand, &damage): the creature's damage increase and decrease effects
/// (types 13/14, from the stats' index while the type is at most 14) that apply - their attack
/// kind (integer 5: any, this one, or for extra attacks 1/3 and 7), not from an object other
/// than the versus item's own (the versus object cast as an item), race (2) and alignment
/// group (4); physical (`physical` 0) or other damage (1), by the types in integer 1 - stack:
/// those for one kind of attack add up per damage slot (their amount, or above 5 a row of the
/// damage cost table: its dice, rolled (times the critical multiplier on a critical hit) or at
/// their maximum when simulating); those for any attack stack by spell and rank (each spell's
/// first effect, unless a later one's rank is lower than the last typed effect's - a stale
/// comparison the game makes). The typed bonuses go through the target's damage immunity and
/// resistance and into the attack (AddDamage per type, unless simulating; decreases always)
/// the others too for non-physical damage, else they are the `damage` out-value. Answers
/// increases less decreases, each at most 108.
pub fn effect_bonus_damage<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, versus: Option<W::Object>, physical: u32, simulate: u32, offhand: u32) -> Answer<EffectDamage> {
    let stats = w.creature_stats(c).need()?;
    let (_, attack) = current(w, c)?;
    let mut extra = 0i32;
    // The kind of attack: the current one's, unless none or simulating.
    let mut kind = w.attack_get(attack, AttackField::Kind) as i32;
    if kind == 0 || simulate != 0 {
        let inventory = w.inventory(c).need()?;
        kind = if offhand == 0 && w.item_in_slot(inventory, SLOT_RIGHT)?.is_some() {
            1
        } else if offhand == 0 {
            7
        } else {
            2
        };
    }
    let versus_creature = match versus {
        Some(o) => w.object_creature(o)?,
        None => None,
    };
    let (race, group) = match versus_creature {
        Some(v) => {
            let theirs = w.creature_stats(v).need()?;
            (w.race(theirs) as i32, tsl_rules::alignment_group(w.alignment(theirs)))
        }
        None => (-1, -1),
    };
    let any_race = w.race_count()? as i32;
    let versus_restricts = match versus {
        Some(o) => w.object_is_item(o)?,
        None => false,
    };
    let versus_id = versus.map_or(0, |o| w.object_id(o));

    let mut s = Stacks { value_up: [-1; SLOTS], value_down: [-1; SLOTS], spell_up: [-1; SLOTS], spell_down: [-1; SLOTS], flags_up: [0; SLOTS], flags_down: [0; SLOTS] };
    let mut up_by_type = [0i32; 15];
    let mut down_by_type = [0i32; 15];
    // The function's locals that carry over from one effect to the next.
    let (mut rank, mut v474, mut dice, mut sides) = (0i32, 0i32, 0i32, 0i32);

    if w.effect_count(c) > 0 {
        let mut i = w.first_effect(stats, EffectGroup::Damage) as usize;
        while (i as i32) < w.effect_count(c) {
            let effect = w.effect(c, i);
            let kind_of = w.effect_type(effect);
            if kind_of > effect_type::DAMAGE_DECREASE {
                break;
            }
            i += 1;
            let flags = int_of(w, effect, 1)?;
            let (effect_race, alignment, effect_kind) = (int_of(w, effect, 2)?, int_of(w, effect, 4)?, int_of(w, effect, 5)?);
            let mut applies = effect_kind == attack_kind::ANY || effect_kind == kind;
            if versus_restricts && versus_id != w.effect_creator(effect) {
                applies = false;
            }
            if kind == 6 && (effect_kind == attack_kind::MAIN || effect_kind == attack_kind::OTHER) {
                applies = true;
            }
            if kind == 8 && effect_kind == attack_kind::UNARMED {
                applies = true;
            }
            let filters = (effect_race == any_race || effect_race == race) && (alignment == 0 || alignment == group) && applies;
            let physical_bits = flags & 1 != 0 || flags >> 1 & 1 != 0 || flags >> 2 & 1 != 0;
            let matched = filters && (((physical == 0 && physical_bits) || flags >> 3 != 0) || (physical == 1 && !physical_bits));
            if !matched {
                continue;
            }
            let slot = damage_slot(w, flags)?;
            if kind_of == effect_type::DAMAGE_INCREASE {
                if effect_kind != attack_kind::ANY {
                    if let Some(r) = table_int(w, Table::DamageCost, int_of(w, effect, 0)?, c"Rank")? {
                        rank = r;
                    }
                    v474 = int_of(w, effect, 0)?;
                    let mut value = 0i32;
                    if v474 > 5 {
                        if let Some(n) = table_int(w, Table::DamageCost, v474, c"NumDice")? {
                            dice = n;
                        }
                        if let Some(d) = table_int(w, Table::DamageCost, v474, c"Die")? {
                            sides = d;
                        }
                        if simulate != 0 {
                            value = dice.wrapping_mul(sides);
                            extra = extra.wrapping_add(dice.wrapping_sub(value));
                        } else {
                            let times = if w.attack_get(attack, AttackField::Result) as u8 == 2 { tsl_rules::combat::critical_multiplier(w, stats, offhand != 0)? } else { 1 };
                            for _ in 0..times.max(0) {
                                value = value.wrapping_add(roll_dice(w, dice as u8, sides as u8)? as i32);
                            }
                        }
                    } else {
                        value = v474;
                    }
                    let at = usize::try_from(slot).ok().filter(|&s| s < 15).need()?;
                    up_by_type[at] = up_by_type[at].wrapping_add(value);
                } else {
                    stack_by_spell(w, effect, flags, rank, &mut v474, &mut s.value_up, &mut s.spell_up, &mut s.flags_up)?;
                }
            } else if kind_of == effect_type::DAMAGE_DECREASE {
                if effect_kind != attack_kind::ANY {
                    let at = usize::try_from(slot).ok().filter(|&s| s < 15).need()?;
                    let eff_val = int_of(w, effect, 0)?;
                    let eff_rank = table_int(w, Table::DamageCost, eff_val, c"Rank")?.unwrap_or(rank);
                    let cur_rank = if down_by_type[at] != 0 {
                        table_int(w, Table::DamageCost, down_by_type[at], c"Rank")?.unwrap_or(0)
                    } else {
                        -1
                    };
                    if eff_rank > cur_rank {
                        down_by_type[at] = eff_val;
                    }
                } else {
                    stack_by_spell(w, effect, flags, rank, &mut v474, &mut s.value_down, &mut s.spell_down, &mut s.flags_down)?;
                }
            }
        }
    }

    // The typed bonuses: through the target's immunity and resistance into the attack.
    let (mut total_up, mut total_down, mut untyped_up, mut untyped_down) = (0i32, 0i32, 0i32, 0i32);
    for i in 0..15 {
        let flag = 1u32 << i;
        if up_by_type[i] > 0 {
            let mut v = up_by_type[i];
            if let Some(o) = versus {
                v = damage_immunity(w, o, Some(c), v, flag as u16, simulate, 1)?;
                v = damage_resistance(w, o, Some(c), v, flag as u16, simulate, 1, 0)?;
            }
            if simulate == 0 {
                add_damage(w, attack, flag as u16, v, true)?;
            }
            total_up = total_up.wrapping_add(v);
        }
        let mut v = 0;
        if down_by_type[i] > 0 {
            v = down_by_type[i];
            if simulate == 0 {
                add_damage(w, attack, flag as u16, v.wrapping_neg(), true)?;
            }
        }
        total_down = total_down.wrapping_add(v);
    }
    // The untyped ones.
    for k in 0..SLOTS {
        if s.value_up[k] != -1 {
            let uflag = s.flags_up[k] as u16;
            let slot = damage_slot(w, s.flags_up[k])?;
            let v = slot_value(w, s.value_up[k], simulate, &mut dice, &mut sides)?;
            if physical == 1 {
                if !(0..=2).contains(&slot) {
                    let mut v = v;
                    if let Some(o) = versus {
                        v = damage_immunity(w, o, Some(c), v, uflag, simulate, 1)?;
                        v = damage_resistance(w, o, Some(c), v, uflag, simulate, 1, 0)?;
                    }
                    if simulate == 0 {
                        add_damage(w, attack, uflag, v, true)?;
                    }
                    untyped_up = untyped_up.wrapping_add(v);
                }
            } else {
                untyped_up = untyped_up.wrapping_add(v);
            }
        }
        if s.value_down[k] != -1 {
            let slot = damage_slot(w, s.flags_down[k])?;
            let v = slot_value(w, s.value_down[k], simulate, &mut dice, &mut sides)?;
            if physical == 1 {
                if !(0..=2).contains(&slot) && simulate == 0 {
                    add_damage(w, attack, s.flags_down[k] as u16, v.wrapping_neg(), true)?;
                }
            } else {
                untyped_down = untyped_down.wrapping_add(v);
            }
        }
    }
    let up = total_up.wrapping_add(untyped_up).min(SLOTS as i32);
    let down = total_down.wrapping_add(untyped_down).min(SLOTS as i32);
    Ok(EffectDamage { value: up.wrapping_sub(down), extra, damage: untyped_up.wrapping_sub(untyped_down) })
}

/// An untyped effect stacked by spell: the same spell and types keep their first slot unless the
/// slot's rank (the damage cost table's, of its value) is below `rank` (the last typed
/// increase's); a new one takes the first free slot.
#[allow(clippy::too_many_arguments)]
fn stack_by_spell<W: CombatWorld + ?Sized>(w: &W, effect: W::Effect, flags: i32, rank: i32, v474: &mut i32, values: &mut [i32; SLOTS], spells: &mut [i32; SLOTS], kinds: &mut [i32; SLOTS]) -> Answer<()> {
    let spell = w.effect_spell(effect);
    let mut found = false;
    if spell != -1 {
        for k in 0..SLOTS {
            if spells[k] == spell && kinds[k] == flags {
                found = true;
                if let Some(r) = table_int(w, Table::DamageCost, values[k], c"Rank")? {
                    *v474 = r;
                }
                if rank > *v474 {
                    values[k] = int_of(w, effect, 0)?;
                    break;
                }
            }
        }
    }
    if !found && let Some(k) = values.iter().position(|&v| v == -1) {
        spells[k] = spell;
        values[k] = int_of(w, effect, 0)?;
        kinds[k] = flags;
    }
    Ok(())
}

/// A stacked slot's value: as it is up to 5, else its row's dice - at their maximum when
/// simulating (exactly 1), else rolled. The dice carry over in the game's locals.
fn slot_value<W: CombatWorld + ?Sized>(w: &mut W, value: i32, simulate: u32, dice: &mut i32, sides: &mut i32) -> Answer<i32> {
    if value <= 5 {
        return Ok(value);
    }
    if let Some(n) = table_int(w, Table::DamageCost, value, c"NumDice")? {
        *dice = n;
    }
    if let Some(d) = table_int(w, Table::DamageCost, value, c"Die")? {
        *sides = d;
    }
    if simulate == 1 { Ok(dice.wrapping_mul(*sides)) } else { Ok(roll_dice(w, *dice as u8, *sides as u8)? as i32) }
}

/// CSWSCreature::CalculateDamagePower(target): GetTotalEffectBonus(1, target,...)
/// the attack effects' total, as a byte.
pub fn damage_power<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, target: Option<W::Object>) -> Answer<u8> {
    let kind = effects_attack_kind(w, c, false, false)?;
    Ok(attack_effects(w, c, target, kind)? as u8)
}

/// : no bonus against no target or a plot one; else the damage effects'
/// bonus for non-physical damage at its maximum (GetTotalEffectBonus(2, target, &extra, 1, 1)).
pub fn damage_estimate<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>) -> Answer<i32> {
    let Some(target) = target else { return Ok(0) };
    if w.object_plot(target) != 0 {
        return Ok(0);
    }
    Ok(effect_bonus_damage(w, c, Some(target), 1, 1, 0)?.value)
}

// --- GetDamageRoll --------------------------------------------------------------------------------

/// The difficulty adjustment's arguments: (against a PC's target, against an NPC's, percent).
#[derive(Clone, Copy)]
struct Difficulty {
    pc: i32,
    npc: i32,
    percent: i32,
}

/// A die total scaled for a creature its template scales (DamageMult times its spawn level less
/// one, truncated, plus one) - as a short.
fn scaled<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, value: i16, multiplier: Option<f32>) -> i16 {
    let Some(m) = multiplier else { return value };
    let level = spawn_level(w, c) - 1;
    (value as i32).wrapping_mul(ftol(level as f64 * m as f64).wrapping_add(1)) as i16
}

/// One roll of the weapon's dice through the difficulty adjustment.
fn rolled<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, dice: i32, sides: i32, maximum: i16, multiplier: Option<f32>, d: Difficulty) -> Answer<i32> {
    let roll = roll_dice(w, dice as u8, sides as u8)? as i16;
    let roll = scaled(w, c, roll, multiplier);
    tsl_rules::dice::difficulty_damage(w, roll as i32, maximum as i32, d.pc, d.npc, d.percent)
}

/// autobalance.2da's DamageMult for a scaled creature (MultiplierSet, not a party member):
/// None when not scaled.
fn damage_multiplier<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<Option<f32>> {
    let Some(set) = multiplier_set(w, c).filter(|_| w.multiplier_set(c) != 0) else { return Ok(None) };
    let m = w.autobalance(set, b"DamageMult")?;
    Ok((w.party_member(c) == 0).then_some(m))
}

/// A monster weapon's damage row (its property 0x33's value); None without one or with row 0.
fn monster_row<W: CombatWorld + ?Sized>(w: &W, weapon: W::Item) -> Option<i32> {
    let p = find_property(w, weapon, PROPERTY_MONSTER_DAMAGE, 0)?;
    let row = w.property_value(p);
    (row != 0).then_some(row as i32)
}

#[allow(clippy::too_many_arguments)]
pub fn damage_roll<W: CombatWorld + ?Sized>(w: &mut W, stats: W::Stats, target: Option<W::Object>, offhand: u32, critical: u32, sneak: u32, simulate: u32, into_attack: u32) -> Answer<i32> {
    if w.combat_debug_log() {
        return Err(Left);
    }
    let c = w.stats_creature(stats).need()?;
    let (round, attack) = current(w, c)?;
    let inventory = w.inventory(c).need()?;
    let mut weapon = None;
    if offhand != 0 {
        weapon = w.item_in_slot(inventory, SLOT_LEFT)?;
    }
    if weapon.is_none() {
        weapon = current_attack_weapon(w, round, 0)?;
    }
    // The difficulty setting's side.
    let mut d = Difficulty { pc: 0, npc: 0, percent: 100 };
    let target_creature = match target {
        Some(t) => w.object_creature(t)?,
        None => None,
    };
    if let Some(victim) = target_creature {
        let is_pc = w.is_pc(stats);
        if is_pc == 1 && w.dying(victim) == 0 {
            d.pc = 1;
            d.percent = server_difficulty_option(w, 3)? as i32;
        } else if is_pc == 0 && w.dying(victim) == 1 {
            d.npc = 1;
            d.percent = server_difficulty_option(w, 4)? as i32;
        }
    }
    let crit_times = |w: &mut W| -> Answer<i32> { tsl_rules::combat::critical_multiplier(w, stats, offhand != 0) };
    let base = match weapon {
        Some(item) => Some(w.item_base(item)?.need()?),
        None => None,
    };
    let unarmed = weapon.is_none() || base.is_some_and(|b| UNARMED_KINDS.contains(&(w.base_field(b, BaseItemField::ItemType) as u8)));
    let mut total: i16 = 0;
    if unarmed {
        if critical != 0 {
            let mut j = 0;
            while j < crit_times(w)? {
                total = (total as i32).wrapping_add(tsl_rules::dice::unarmed_damage(w, stats, target)?) as i16;
                j += 1;
            }
        } else {
            total = tsl_rules::dice::unarmed_damage(w, stats, target)? as i16;
        }
    } else {
        let (weapon, base) = (weapon.need()?, base.need()?);
        let kind = weapon_attack_type(w, round)?;
        // The dice (the game's locals start at 0 and keep them when a lookup stores nothing).
        let (mut dice, mut sides) = (0i32, 0i32);
        let rolls = if matches!(kind, 3..=5) {
            // A monster weapon: its property 0x33's row of the monster damage table.
            match monster_row(w, weapon) {
                Some(row) => {
                    if let Some(n) = table_int(w, Table::MonsterDamage, row, c"NumDice")? {
                        dice = n;
                    }
                    if let Some(s) = table_int(w, Table::MonsterDamage, row, c"Die")? {
                        sides = s;
                    }
                    true
                }
                None => false,
            }
        } else if simulate != 0 && matches!(kind, 7 | 8) {
            (dice, sides) = (1, 4);
            true
        } else {
            dice = w.base_field(base, BaseItemField::NumDice) as i32;
            sides = w.base_field(base, BaseItemField::DieToRoll) as i32;
            true
        };
        if simulate == 0 {
            if rolls {
                let m = damage_multiplier(w, c)?;
                let maximum = scaled(w, c, dice.wrapping_mul(sides) as i16, m);
                if critical != 0 {
                    let mut j = 0;
                    while j < crit_times(w)? {
                        total = (total as i32).wrapping_add(rolled(w, c, dice, sides, maximum, m, d)?) as i16;
                        j += 1;
                    }
                } else {
                    total = (total as i32).wrapping_add(rolled(w, c, dice, sides, maximum, m, d)?) as i16;
                }
            }
        } else {
            total = dice.wrapping_mul(sides) as i16;
        }
        if find_property(w, weapon, PROPERTY_NO_DAMAGE, 0).is_some() {
            total = 0;
        }
    }
    if into_attack != 0 && total > 0 {
        put8(w, attack, NOTE_DICE, total as u32);
        let flags = damage_flags(w, c)?;
        add_damage(w, attack, flags as u16, total as i32, false)?;
    }
    if sneak != 0 {
        let count = SNEAK_FEATS.iter().find(|(feat, _)| has_feat(w, stats, *feat)).map_or(0, |&(_, n)| n);
        let roll = roll_dice(w, count, 6)? as i32;
        total = (total as i32).wrapping_add(roll) as i16;
        put8(w, attack, NOTE_SNEAK, roll as u32);
    }
    let bonus = (damage_bonus(w, stats, offhand != 0)? as i8 as i32).wrapping_add(w.int_combat_bonus(c));
    put8(w, attack, NOTE_BONUS, bonus as u32);
    put8(w, attack, NOTE_BONUS_2, 0);
    if critical != 0 {
        let (mut strength, mut specialization, mut bonuses) = (0i32, 0i32, 0i32);
        let mut j = 0;
        while j < crit_times(w)? {
            total = (total as i32).wrapping_add(bonus) as i16;
            strength = strength.wrapping_add(get8s(w, attack, NOTE_STR));
            specialization = specialization.wrapping_add(get8(w, attack, NOTE_SPECIALIZATION) as i32);
            bonuses = bonuses.wrapping_add(get8(w, attack, NOTE_BONUS) as i32);
            j += 1;
        }
        put8(w, attack, NOTE_STR, strength as u32);
        put8(w, attack, NOTE_SPECIALIZATION, specialization as u32);
        put8(w, attack, NOTE_BONUS, bonuses as u32);
        total = (total as i32).wrapping_add(get8s(w, attack, NOTE_STR) + get8(w, attack, NOTE_SPECIALIZATION) as i32) as i16;
        if let Some(weapon) = weapon
            && find_property(w, weapon, PROPERTY_MASSIVE_CRITICAL, 0).is_some()
        {
            let upgrades = w.item_upgrades(weapon);
            let count = w.property_count(weapon, 1);
            let mut k = 0;
            while k < count {
                let property = w.property(weapon, 1, k as usize);
                let slot = w.property_upgrade_slot(property);
                let active = slot == 0xff || (1u32.wrapping_shl(slot as u32) & upgrades) != 0;
                if active && w.property_type(property) == PROPERTY_MASSIVE_CRITICAL {
                    let row = w.property_value(property) as i32;
                    let dice = table_int(w, Table::DamageCost, row, c"NumDice")?.need()?;
                    let extra = if dice == 0 {
                        row
                    } else {
                        let sides = table_int(w, Table::DamageCost, row, c"Die")?.need()?;
                        roll_dice(w, dice as u8, sides as u8)? as i32
                    };
                    total = (total as i32).wrapping_add(extra) as i16;
                    let noted = (get8(w, attack, NOTE_BONUS) as i32).wrapping_add(extra);
                    put8(w, attack, NOTE_BONUS, noted as u32);
                }
                k += 1;
            }
        }
    } else {
        total = (total as i32).wrapping_add(bonus) as i16;
        total = (total as i32).wrapping_add(get8s(w, attack, NOTE_STR)) as i16;
        total = (total as i32).wrapping_add(get8(w, attack, NOTE_SPECIALIZATION) as i32) as i16;
    }
    // The damage effects (into the attack, as their types), their untyped part added here.
    let effects = effect_bonus_damage(w, c, target, offhand, simulate, 0)?;
    put8(w, attack, NOTE_EFFECTS, effects.damage as u32);
    total = (total as i32).wrapping_add(effects.damage) as i16;
    if total < 1 {
        total = 1;
        put8(w, attack, NOTE_DICE, 1);
        let flags = damage_flags(w, c)?;
        add_damage(w, attack, flags as u16, 1, false)?;
    }
    let flags = damage_flags(w, c)? as u16;
    if let Some(target) = target {
        let power = damage_power(w, c, Some(target))?;
        total = damage_immunity(w, target, Some(c), total as i32, flags, simulate, 1)? as i16;
        total = damage_resistance(w, target, Some(c), total as i32, flags, simulate, 1, 1)? as i16;
        total = damage_reduction(w, target, Some(c), total as i32, power, simulate, 1)? as i16;
        if w.object_breakable(target)?
            && let Some(weapon) = weapon
            && w.item_breaks_objects(weapon) != 0
        {
            total = w.object_max_hit_points(target)?;
        }
        if total < 0 {
            total = 0;
        }
    }
    Ok(total as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_truncates_like_ftol() {
        assert_eq!(ftol(2.9), 2);
        assert_eq!(ftol(-2.9), -2);
        assert_eq!(ftol(f64::NAN), i32::MIN);
        // 15% of 7 is 1.05 (the float 0.15 widened): 1.
        assert_eq!(ftol(7.0 * PERCENT_15), 1);
        assert_eq!(ftol(20.0 * PERCENT_5), 1);
        assert_eq!(ftol(10.0 * PERCENT_10), 1);
    }
}
