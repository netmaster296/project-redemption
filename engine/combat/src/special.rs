//! The special attacks: (melee: Martial Arts' knockdown on an unarmed hit, Power
//! Attack, Flurry, Critical Strike, Whirlwind) and (ranged: Rapid Shot's
//! stagger, Sniper Shot, Power Blast, Multi-Shot), each on the first swing or shot of the
//! current attack. They build the effects the attack carries to its target (the attack's
//! effects list) and the attacker's own (ApplyEffect at once), roll the target's saving
//! throws and note the outcome in the attack.

use tsl_rules::stats::{dex_mod, feat_remaining_uses, has_feat, level};
use tsl_rules::Ability;

use crate::data::damage_slot;
use crate::deliver::is_hit;
use crate::resolve::current;
use crate::roll::{put32, put8};
use crate::*;

/// CSWSCombatAttackData: the special outcome note and
/// its flag.
const NOTE_SPECIAL_OUTCOME: u16 = 0x145;
const NOTE_SPECIAL_FLAG: u16 = 0x154;
/// Effect types: knockdown (8), paralysis (0x1d), visuals (0x1e), the AC/attack modifier of a
/// special attack (0x31), damage (0x26), stun (0x3c), Whirlwind's (0x74), Rapid Shot's (0x75).
const EFFECT_KNOCKDOWN: u16 = 8;
const EFFECT_PARALYZE: u16 = 0x1d;
const EFFECT_SPECIAL_MODIFIER: u16 = 0x31;
const EFFECT_STUN: u16 = 0x3c;
const EFFECT_WHIRLWIND: u16 = 0x74;
const EFFECT_RAPID_SHOT: u16 = 0x75;
/// Durations: 0.1 s (0x3dcccccd), 3 s, 6 s.
const STUN_SECONDS: f32 = 0.1;
const MODIFIER_SECONDS: f32 = 3.0;
const KNOCKDOWN_SECONDS: f32 = 6.0;
/// The modifier effect's integer 5.
const MODIFIER_INT5: i32 = 0x4007;
/// Martial Arts' feats and the knockdown chances by rank.
const MARTIAL_ARTS: [u16; 3] = [0xdf, 0xde, 0xdd];
const MARTIAL_CHANCE: [i32; 3] = [10, 0xf, 0x14];
/// Rapid Shot's feats.
const RAPID_SHOT: [u16; 3] = [0xe6, 0xe5, 0xe4];
/// Weapon classes the ranged special attacks apply to.
const RANGED_CLASSES: [u8; 3] = [5, 6, 7];

/// The rank of a three-feat ladder (best first): 3, 2, 1 or 0.
fn ladder<W: CombatWorld + ?Sized>(w: &W, s: W::Stats, feats: [u16; 3]) -> i32 {
    if has_feat(w, s, feats[0]) {
        3
    } else if has_feat(w, s, feats[1]) {
        2
    } else if has_feat(w, s, feats[2]) {
        1
    } else {
        0
    }
}

/// CSWRules' : the race count ("any race").
fn any_race<W: CombatWorld + ?Sized>(w: &W) -> Answer<i32> {
    Ok(w.race_count()? as i32)
}

/// The special attack's modifier effect on the attacker (type 0x31, 3 s, integers 0, 1 =
/// `amount`, 2 = any race, 5 = 0x4007), applied at once.
fn apply_modifier<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, amount: i32) -> Answer<()> {
    let own = w.creature_id(c);
    let effect = NewEffect::new(EFFECT_SPECIAL_MODIFIER, own).temporary(MODIFIER_SECONDS).int(0, 0).int(1, amount).int(2, any_race(w)?).int(5, MODIFIER_INT5);
    w.apply_new_effect(c, effect, 0, 0)
}

/// The target's saving throw against a special attack: fortitude, the DC, versus the
/// attacker, into the attacker's attack. True when it failed.
fn save_failed<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Creature, dc: i32) -> Answer<bool> {
    let own = w.creature_id(c);
    Ok(crate::saves::saving_throw_roll(w, target, 1, dc as u16, 0, own, 1)? == 0)
}

fn attacker_level<W: CombatWorld + ?Sized>(w: &W, stats: W::Stats) -> Answer<i32> {
    Ok(level(w, stats, false)? as i32)
}

/// on the attacker: the melee special
/// attacks of the first swing against a target. Answers whether the target was knocked down
/// or stunned (the resolver then skips Martial Arts' knockdown).
pub fn melee_special_attacks<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, swing: i32, target: Option<W::Object>) -> Answer<bool> {
    let mut knocked = false;
    let Some(target) = target else { return Ok(false) };
    if swing != 0 {
        return Ok(false);
    }
    let (_, attack) = current(w, c)?;
    let stats = w.creature_stats(c).need()?;
    let own = w.creature_id(c);
    let kind = w.attack_get(attack, AttackField::Kind) as u8;
    let result = w.attack_get(attack, AttackField::Result) as u8;
    let victim = w.object_creature(target)?;
    if kind == 7 || kind == 8 {
        let rank = ladder(w, stats, MARTIAL_ARTS);
        if rank != 0
            && is_hit(result)
            && let Some(victim) = victim
        {
            let roll = roll_dice(w, rank as u8, 6)? as i32;
            let mut damage = NewEffect::new(effect_type::DAMAGE, own);
            damage.integers = 0x16;
            for i in 0..0xf {
                damage = damage.int(i, -1);
            }
            let slot = damage_slot(w, 7)?;
            damage = damage.int(7, roll).int(0xe, roll).int(0x10, 0).int(0x11, slot).int(0x13, 1).int(0x14, 1).int(0x15, 0);
            w.add_effect(attack, AttackList::Effects, damage)?;
            let paralyze = NewEffect::new(EFFECT_PARALYZE, own).flagged(8).int(0, 0x32).temporary(KNOCKDOWN_SECONDS);
            let level = attacker_level(w, stats)?;
            if !w.immune_to_effect(victim, EFFECT_PARALYZE, 0x32, own)? {
                let chance = rand(w)? % 100;
                let within = chance < MARTIAL_CHANCE[rank as usize - 1];
                if within && save_failed(w, c, victim, level + 0xf)? {
                    w.add_effect(attack, AttackList::Effects, paralyze)?;
                }
            }
        }
    }
    let mut special = w.attack_get(attack, AttackField::Special) as u16;
    if special != 0 {
        if feat_remaining_uses(w, stats, special)? == 0 {
            special = 0;
            w.attack_set(attack, AttackField::Special, 0);
        }
        match special {
            8 | 0x13 | 0x51 => {
                apply_modifier(w, c, 5)?;
                if is_hit(result) && let Some(victim) = victim {
                    let knockdown = NewEffect::new(EFFECT_KNOCKDOWN, own).int(0, 4).temporary(KNOCKDOWN_SECONDS);
                    let strength = w.ability_modifier(stats, Ability::Str) as i32;
                    let level = attacker_level(w, stats)?;
                    if !w.immune_to_effect(victim, EFFECT_KNOCKDOWN, 4, own)? && save_failed(w, c, victim, level + strength)? {
                        w.add_effect(attack, AttackList::Effects, knockdown)?;
                        put8(w, attack, NOTE_SPECIAL_OUTCOME, 4);
                        knocked = true;
                    }
                    put32(w, attack, NOTE_SPECIAL_FLAG, 1);
                }
            }
            0xb | 0x5b => {
                let amount = match special {
                    0xb => 2,
                    0x5b => 1,
                    _ => 0,
                };
                apply_modifier(w, c, amount)?;
            }
            0x11 | 0x1c | 0x53 => {
                if is_hit(result)
                    && let Some(victim) = victim
                    && result == 2
                {
                    let stun = NewEffect::new(EFFECT_STUN, own).temporary(STUN_SECONDS);
                    let strength = w.ability_modifier(stats, Ability::Str) as i32;
                    let level = attacker_level(w, stats)?;
                    if !w.immune_to_effect(victim, EFFECT_STUN, 0, own)? && save_failed(w, c, victim, level + strength * 2)? {
                        w.add_effect(attack, AttackList::Effects, stun)?;
                        put8(w, attack, NOTE_SPECIAL_OUTCOME, 0xe);
                        knocked = true;
                    }
                    put32(w, attack, NOTE_SPECIAL_FLAG, 1);
                }
            }
            0xdc if is_hit(result) && victim.is_some() => {
                let visual = NewEffect::new(effect_type::VISUAL, own).flagged(8).int(0, 0x1f41);
                w.add_effect(attack, AttackList::Effects, visual)?;
                let whirlwind = NewEffect::new(EFFECT_WHIRLWIND, own);
                w.add_effect(attack, AttackList::Effects, whirlwind)?;
            }
            _ => {}
        }
    }
    Ok(knocked)
}

/// on the attacker: the ranged special attacks of the first shot
/// against a target.
pub fn ranged_special_attacks<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>, shot: i32) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    if shot != 0 {
        return Ok(());
    }
    let (_, attack) = current(w, c)?;
    let stats = w.creature_stats(c).need()?;
    let own = w.creature_id(c);
    let result = w.attack_get(attack, AttackField::Result) as u8;
    let victim = w.object_creature(target)?;
    // The weapon class is the client creature's; 0 without one.
    let class = w.client_weapon_class(c)?;
    if RANGED_CLASSES.contains(&class) {
        let rank = ladder(w, stats, RAPID_SHOT);
        if rank != 0
            && is_hit(result)
            && let Some(victim) = victim
            && result == 2
            && rand(w)? % 100 < 0x14
        {
            let effect = NewEffect::new(EFFECT_RAPID_SHOT, own).int(0, rank);
            let level = attacker_level(w, stats)?;
            if !w.immune_to_effect(victim, EFFECT_RAPID_SHOT, rank, own)? && save_failed(w, c, victim, level + 10)? {
                w.add_effect(attack, AttackList::Effects, effect)?;
            }
        }
    }
    let mut special = w.attack_get(attack, AttackField::Special) as u16;
    if special != 0 {
        if feat_remaining_uses(w, stats, special)? == 0 {
            special = 0;
            w.attack_set(attack, AttackField::Special, 0);
        }
        match special {
            0x12 | 0x1d | 0x52 => {
                if is_hit(result)
                    && let Some(victim) = victim
                    && result == 2
                {
                    let stun = NewEffect::new(EFFECT_STUN, own).temporary(STUN_SECONDS);
                    let level = attacker_level(w, stats)?;
                    let dex = dex_mod(w, stats, false)? as i8 as i32;
                    if !w.immune_to_effect(victim, EFFECT_STUN, 0, own)? && save_failed(w, c, victim, level + dex * 2)? {
                        w.add_effect(attack, AttackList::Effects, stun)?;
                        put8(w, attack, NOTE_SPECIAL_OUTCOME, 0xe);
                    }
                    put32(w, attack, NOTE_SPECIAL_FLAG, 1);
                }
            }
            0x14 | 0x1f | 0x4d => {
                apply_modifier(w, c, 5)?;
                if is_hit(result) && let Some(victim) = victim {
                    let knockdown = NewEffect::new(EFFECT_KNOCKDOWN, own).int(0, 4).temporary(KNOCKDOWN_SECONDS);
                    // The stats' byte past the six modifiers.
                    let modifier = w.stats_byte(stats, 0xf4) as i8 as i32;
                    let level = attacker_level(w, stats)?;
                    if !w.immune_to_effect(victim, EFFECT_KNOCKDOWN, 4, own)? && save_failed(w, c, victim, level + modifier)? {
                        w.add_effect(attack, AttackList::Effects, knockdown)?;
                        put8(w, attack, NOTE_SPECIAL_OUTCOME, 4);
                    }
                    put32(w, attack, NOTE_SPECIAL_FLAG, 1);
                }
            }
            0x1a | 0x1e | 0x5c => {
                let amount = match special {
                    0x1a => 1,
                    0x1e => 4,
                    0x5c => 2,
                    _ => 0,
                };
                apply_modifier(w, c, amount)?;
            }
            _ => {}
        }
    }
    Ok(())
}
