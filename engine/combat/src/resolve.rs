use tsl_rules::RoundField;

use crate::data::{add_base_damage, damage_of, set_damage, total_damage};
use crate::*;

/// The creature's current attack and its round (Left without a round: the game reads through
/// null).
pub(crate) fn current<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<(W::Round, W::Attack)> {
    let round = w.combat_round(c).need()?;
    Ok((round, w.attack(round, w.round_field(round, RoundField::CurrentAttack) as u8)))
}

pub fn resolve_damage<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, fixed: u32, amount: u32) -> Answer<()> {
    let (round, attack) = current(w, c)?;
    let sneak = w.attack_get(attack, AttackField::SneakAttack);
    let critical = w.attack_get(attack, AttackField::Result) as u8 == 2;
    let offhand = w.round_field(round, RoundField::Offhand);
    let gui = w.in_game_gui_flag()?;
    let party = gui && w.party_member(c) != 0;
    if w.object_plot(target) != 0 || party || w.debug_fixed_damage() || fixed != 0 {
        let damage = if fixed != 0 { amount as i32 } else { 0 };
        add_base_damage(w, attack, damage);
        let flags = tsl_rules::versus::damage_flags(w, c)?;
        return set_damage(w, attack, flags as u16, damage);
    }
    let stats = w.creature_stats(c).need()?;
    let damage = crate::damage::damage_roll(w, stats, Some(target), offhand, critical as u32, sneak, 0, 1)?;
    // The game asks a creature target's hit points here and drops the answer.
    if let Some(victim) = w.object_creature(target)? {
        w.current_hit_points(victim)?;
    }
    add_base_damage(w, attack, damage);
    w.on_hit_properties(c, target, offhand, critical as u32)?;
    w.on_hit_visuals(c, target)?;
    if critical {
        w.voice_chat(c, 0x11)?;
    }
    Ok(())
}

pub fn on_hit_visuals<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>) -> Answer<()> {
    let (_, attack) = current(w, c)?;
    let attacker = w.creature_id(c);
    for bit in 3..14 {
        if damage_of(w, attack, 1 << bit) <= 0 {
            continue;
        }
        let column = if w.attack_get(attack, AttackField::Ranged) != 0 { c"RangedEffect" } else { c"VisualEffect" };
        let visual = w.int_entry(Table::DamageVisuals, bit, column)?.0.unwrap_or(0);
        w.add_effect(attack, AttackList::Effects, NewEffect { kind: effect_type::VISUAL, duration_type: 0, creator: attacker, integers: NewEffect::INTEGERS, ints: vec![(0, visual)], flags: 0, duration: 0.0, objects: Vec::new(), linked: Vec::new(), floats: Vec::new() })?;
    }
    // : a byte, so never its -1 case.
    if (8..=10).contains(&(w.attack_get(attack, AttackField::Result) as u8)) {
        let creator = w.object_id(target.need()?);
        w.add_effect(attack, AttackList::Effects, NewEffect { kind: effect_type::VISUAL, duration_type: 0, creator, integers: NewEffect::INTEGERS, ints: vec![(0, 0xfb7)], flags: 0, duration: 0.0, objects: Vec::new(), linked: Vec::new(), floats: Vec::new() })?;
    }
    Ok(())
}

/// The death effect a coup de grace adds to the attack's effects (type 19 from
/// duration type 0 from, integers 0 = 0 and 1 = 1).
fn death_effect(attacker: u32) -> NewEffect {
    NewEffect { kind: effect_type::DEATH, duration_type: 0, creator: attacker, integers: NewEffect::INTEGERS, ints: vec![(0, 0), (1, 1)], flags: 0, duration: 0.0, objects: Vec::new(), linked: Vec::new(), floats: Vec::new() }
}

pub fn killing_blow_melee<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    let (_, attack) = current(w, c)?;
    let total = total_damage(w, attack);
    if total >= w.object_hit_points(target)? as i32 {
        w.attack_set(attack, AttackField::KillingBlow, 1);
    }
    if w.object_creature(target)?.is_some() && w.attack_get(attack, AttackField::Automatic) != 0 {
        let attacker = w.creature_id(c);
        w.add_effect(attack, AttackList::Effects, death_effect(attacker))?;
    }
    Ok(())
}

/// The squared distance between two positions as the game computes it: the difference
/// (Vector::operator-, each component a float), then x² + y² + z² on the x87 at 53 bits
/// stored as a float.
pub fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] as f64 * d[0] as f64 + d[1] as f64 * d[1] as f64 + d[2] as f64 * d[2] as f64) as f32
}

/// Within 10 m: the squared distance at most 10.0 × 10.0 (a float), as fcompp decides it (a NaN
/// is not).
pub fn within_ten_meters(distance_squared: f32) -> bool {
    distance_squared <= 100.0
}

pub fn killing_blow_ranged<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    let (round, attack) = current(w, c)?;
    let total = total_damage(w, attack);
    let offhand = (w.attack_get(attack, AttackField::Kind) as u8 == 2) as u32;
    if let Some(victim) = w.object_creature(target)? {
        let automatic = w.attack_get(attack, AttackField::Automatic) == 1;
        if total >= w.current_hit_points(victim)? as i32 || automatic {
            w.attack_set(attack, AttackField::KillingBlow, 1);
        }
        // (The game takes the difference either way; only an automatic hit uses it.)
        if automatic {
            if !w.floats_exact() {
                return Err(Left);
            }
            if within_ten_meters(distance_squared(w.position(c), w.object_position(target))) {
                let attacker = w.creature_id(c);
                w.add_effect(attack, AttackList::Effects, death_effect(attacker))?;
            }
        }
    } else if total >= w.object_hit_points(target)? as i32 {
        w.attack_set(attack, AttackField::KillingBlow, 1);
    }
    if total <= 0 && w.round_get(round, RoundValue::CantHurtSent) == 0 && !can_hurt(w, c, w.object_id(target), offhand)? {
        w.add_message(attack, AttackList::Messages, Message::new(3).int(0, 0x75));
        w.round_set(round, RoundValue::CantHurtSent, 1);
    }
    Ok(())
}

pub fn can_hurt<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32, offhand: u32) -> Answer<bool> {
    let target = w.object_by_id(target_id)?;
    if let Some(t) = target
        && w.object_plot(t) == 1
    {
        return Ok(false);
    }
    let stats = w.creature_stats(c).need()?;
    let roll = crate::damage::damage_roll(w, stats, target, offhand, 0, 0, 1, 0)?;
    let estimate = crate::damage::damage_estimate(w, c, target)?;
    Ok(estimate.wrapping_add(roll) > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_floats_of_x87_sums() {
        assert_eq!(distance_squared([3.0, 4.0, 0.0], [0.0, 0.0, 0.0]), 25.0);
        assert!(within_ten_meters(distance_squared([10.0, 0.0, 0.0], [0.0, 0.0, 0.0])));
        assert!(!within_ten_meters(distance_squared([10.0001, 0.0, 0.0], [0.0, 0.0, 0.0])));
        assert!(!within_ten_meters(f32::NAN));
        // The sum is rounded to a float once, at the end.
        let a = [0.1f32, 0.2, 0.3];
        let exact = (0.1f32 as f64).powi(2) + (0.2f32 as f64).powi(2) + (0.3f32 as f64).powi(2);
        assert_eq!(distance_squared(a, [0.0; 3]), exact as f32);
    }
}
