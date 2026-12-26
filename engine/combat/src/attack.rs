use tsl_rules::stats::{has_feat, level};
use tsl_rules::versus::weapon_attack_type;

use crate::deliver::{is_deflected, is_hit, is_miss};
use crate::resolve::{current, killing_blow_melee, killing_blow_ranged, resolve_damage};
use crate::roll::{magnitude, normalize, put16, put32, put8, resolve_attack_roll, resolve_parry};
use crate::round::{self, INVALID, round_of};
use crate::special::{melee_special_attacks, ranged_special_attacks};
use crate::*;

const ATTACK_POINT: u16 = 0x68;
const ATTACK_TRAVEL: u16 = 0x10;
/// CSWSCreature : the attack's "first attack" flag the resolver consumes.
const FIELD_11CC: CreatureField = CreatureField(0x11cc, 4);
/// The Martial Arts stun feats and chances (the melee resolver's, after the special attacks).
const STUN_FEATS: [(u16, i32); 3] = [(0xd3, 0x14), (0xd2, 0xf), (0xd1, 10)];
const EFFECT_STUN: u16 = 0x3c;
const STUN_SECONDS: f32 = 0.1;
/// CSWSCreatureStats : the flat damage bonus counter the resolvers raise on a hit that
/// would kill.
const STATS_FLAT_DAMAGE_BONUS: u16 = 0x120;
/// The bolt's speed (m/s) for the travel time: 42, or 37 for a thrown weapon.
const BOLT_SPEED: f32 = 42.0;
const THROW_SPEED: f32 = 37.0;

pub fn note_result_class<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, result: u8) {
    if is_hit(result) {
        w.set_last_result_class(c, 0);
    } else if is_miss(result) {
        w.set_last_result_class(c, 1);
    } else if is_deflected(result) {
        w.set_last_result_class(c, 2);
    }
}

/// CSWSCreatureStats raised (up to 6) when the hits' damage reaches the target's hit
/// points (the resolvers' end).
fn count_killing_damage<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, hits_damage: i32) -> Answer<()> {
    let stats = w.creature_stats(c).need()?;
    let hp = match w.object_creature(target)? {
        Some(victim) => w.current_hit_points(victim)? as i32,
        None => w.object_hit_points(target)? as i32,
    };
    let counter = w.stats_byte(stats, STATS_FLAT_DAMAGE_BONUS) as i8;
    if hp <= hits_damage && counter != -1 && counter < 6 {
        w.set_flat_damage_bonus(stats, counter + 1);
    }
    Ok(())
}

/// What ResolveAttack decided before a resolver runs: the target was none the attack can take
/// (the round unpaused, the ready animation played), or the swings go to the ranged or the melee
/// resolver (by the right-hand weapon's base item).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolverStep<O> {
    Unpaused,
    Ranged(O),
    Melee(O),
}

/// up to the resolver: no object, or one that is neither creature, door nor
/// placeable, unpauses the round and plays the ready animation (the attack-resolving note is
/// the replay's); else the attack target is set, the activities cleared (4), and the weapon in
/// the right hand picks the ranged or the melee resolver. A caller whose adapter cannot run the
/// dice (the runtime plan) takes the decision as a record; [`resolve_attack`] makes the swings.
pub fn resolve_attack_until_resolver<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32) -> Answer<ResolverStep<W::Object>> {
    w.attack_resolving(c, target_id);
    let r = round_of(w, c)?;
    let target = w.object_by_id(target_id)?;
    let kind = match target {
        Some(o) => {
            if w.object_creature(o)?.is_some() || w.object_breakable(o)? {
                Some(o)
            } else {
                None
            }
        }
        None => None,
    };
    let Some(target) = kind else {
        round::set_paused(w, r, 0, INVALID);
        round::set_pause_timer(w, r, 0, 0);
        w.set_animation(c, round::ANIMATION_READY)?;
        return Ok(ResolverStep::Unpaused);
    };
    w.set_creature_field(c, creature_field::ATTACK_TARGET, target_id);
    w.combat_activity(c, 4)?;
    let ranged = tsl_rules::combat::held(w, c, tsl_rules::stats::SLOT_RIGHT)?.map(|item| tsl_rules::combat::base_of(w, Some(item))).transpose()?.is_some_and(|base| w.base_field(base, tsl_rules::BaseItemField::Ranged) != 0);
    Ok(if ranged { ResolverStep::Ranged(target) } else { ResolverStep::Melee(target) })
}

/// on the
/// attacker: [`resolve_attack_until_resolver`], then the ranged or melee resolver, then
/// [`resolve_attack_after_resolver`]. Split there so a caller whose resolver is someone else's (the
/// DLL's journal calls the game's, "The heads committed") runs the same two halves
/// around it.
#[allow(clippy::too_many_arguments)]
pub fn resolve_attack<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32, flag: u32, pause: i32, forced: u32, forced_a: u32, forced_result: u32, forced_b: u32) -> Answer<()> {
    let target = match resolve_attack_until_resolver(w, c, target_id)? {
        ResolverStep::Unpaused => return Ok(()),
        ResolverStep::Ranged(target) => {
            ranged_resolver(w, c, target, flag, pause, forced, forced_a, forced_result, forced_b)?;
            target
        }
        ResolverStep::Melee(target) => {
            melee_resolver(w, c, target, flag, pause, forced, forced_a, forced_result, forced_b)?;
            target
        }
    };
    resolve_attack_after_resolver(w, c, target)
}

pub fn resolve_attack_after_resolver<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object) -> Answer<()> {
    if let Some(victim) = w.object_creature(target)?
        && w.creature_field(c, FIELD_11CC) != 0
    {
        let stats = w.creature_stats(victim).need()?;
        if w.is_pc(stats) == 0 && !w.party_is_leader(w.creature_id(victim))? {
            return Ok(());
        }
        w.set_creature_field(c, FIELD_11CC, u32::MAX);
    }
    Ok(())
}

/// The client's animation pick for a swing, through `Calls`, then combatanimations.2da's
/// column swing + 1 of the row it named: the swing's delay.
fn swing_delay<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_id: u32, special: u16, forced: u32, forced_animation: u32, swing: i32) -> Answer<u32> {
    let kind = w.animation_kind(c) & 0xffff;
    let label = w.attack_animation(c, target_id, kind, special, forced, forced_animation)?;
    let (value, _) = w.int_entry_labelled(Table::CombatAnimations, &label, swing + 1)?;
    Ok(value.unwrap_or(0) as u32)
}

/// on the attacker: each swing of the current attack against the target - the target, the
/// weapon's attack kind, the off hand from the extra attacks on, the attack roll, the
/// animation's delay, the special attacks, Martial Arts' stun on an unarmed first swing, on
/// a hit the damage and the killing blow, the history entry, the result class; then the
/// killing-damage counter, the last special, the tail and the forced note.
#[allow(clippy::too_many_arguments)]
pub fn melee_resolver<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, _flag: u32, pause: i32, forced: u32, forced_animation: u32, forced_result: u32, forced_amount: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    let a = w.attack(r, w.round_get(r, RoundValue::CurrentAttack) as u8);
    let target_id = w.object_id(target);
    let swings = round::swings(w, r);
    let mut hits_damage = 0i32;
    let mut swing = 0;
    while swing < swings {
        w.attack_set(a, AttackField::Target, target_id);
        let kind = weapon_attack_type(w, r)?;
        w.attack_set(a, AttackField::Kind, kind);
        let attacks = w.round_get(r, RoundValue::Attacks) as u8 as i32;
        w.round_set(r, RoundValue::Offhand, (attacks <= swing) as u32);
        resolve_attack_roll(w, c, Some(target), forced, forced_result as u8)?;
        let special = w.attack_get(a, AttackField::Special) as u16;
        let delay = swing_delay(w, c, target_id, special, forced, forced_animation, swing)?;
        let knocked = melee_special_attacks(w, c, swing, Some(target))?;
        let result = w.attack_get(a, AttackField::Result) as u8;
        let kind = w.attack_get(a, AttackField::Kind) as u8;
        let victim = w.object_creature(target)?;
        if is_hit(result)
            && let Some(victim) = victim
            && !knocked
            && (kind == 7 || kind == 8)
            && swing == 0
        {
            let stats = w.creature_stats(c).need()?;
            let chance = STUN_FEATS.iter().find(|(feat, _)| has_feat(w, stats, *feat)).map_or(0, |&(_, chance)| chance);
            if chance != 0 {
                let stun = NewEffect::new(EFFECT_STUN, own).temporary(STUN_SECONDS);
                // The DC is the attacker's level + 15 (GetLevel(0) on its own stats).
                let own_level = level(w, stats, false)? as i32;
                if !w.immune_to_effect(victim, EFFECT_STUN, 0, own)? && crate::saves::saving_throw_roll(w, victim, 1, (own_level + 0xf) as u16, 0, own, 1)? == 0 && rand(w)? % 100 < chance {
                    w.add_effect(a, AttackList::Effects, stun)?;
                    put8(w, a, 0x145, 0xe);
                }
                put32(w, a, 0x154, 1);
            }
        }
        if is_hit(result) {
            resolve_damage(w, c, target, forced, forced_amount)?;
            let damage = crate::data::base_damage(w, a);
            if damage > 0 {
                hits_damage = hits_damage.wrapping_add(damage);
            }
            killing_blow_melee(w, c, w.object_creature(target)?.map(|v| w.creature_as_object(v)))?;
        }
        round::history_push_melee(w, a, swing, delay)?;
        let result = w.attack_get(a, AttackField::Result) as u8;
        note_result_class(w, c, result);
        swing += 1;
    }
    count_killing_damage(w, c, target, hits_damage)?;
    let special = w.attack_get(a, AttackField::Special);
    w.set_last_special(c, special);
    round::melee_tail(w, c, Some(target), pause, forced)?;
    round::note_forced(w, a, forced, forced_animation);
    Ok(())
}

pub fn weapon_discharge_row<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, label: &[u8]) -> Answer<Vec<u8>> {
    let droid = w.int_entry_labelled_named(Table::WeaponDischarge, label, c"Droid")?.0.unwrap_or(0);
    let appearance = w.appearance_row(c)?;
    if droid != 0 {
        let race = w.string_entry(Table::Appearance, appearance as i32, c"RACE")?;
        let mut row = w.string_entry_by_labels(Table::DroidDischarge, &race, label)?;
        row.push(b'_');
        row.extend_from_slice(label);
        return Ok(row);
    }
    if appearance == 3 {
        let mut row = b"3_".to_vec();
        row.extend_from_slice(label);
        return Ok(row);
    }
    Ok(label.to_vec())
}

/// weapondischarge.2da's row named by the client (or the forced animation), through
/// GetWeaponDischargeRow: its Shots, its column shot + 4 (a shot's delay) and SwitchMask's digit
/// at the shot (the hand).
struct Discharge {
    label: Vec<u8>,
}

impl Discharge {
    fn int<W: CombatWorld + ?Sized>(&self, w: &W, column: &'static std::ffi::CStr) -> Answer<i32> {
        Ok(w.int_entry_labelled_named(Table::WeaponDischarge, &self.label, column)?.0.unwrap_or(0))
    }
    fn delay<W: CombatWorld + ?Sized>(&self, w: &W, shot: i32) -> Answer<u32> {
        Ok(w.int_entry_labelled(Table::WeaponDischarge, &self.label, shot + 4)?.0.unwrap_or(0) as u32)
    }
    /// CSWSCreature::GetWeaponDischargeHand: SwitchMask's character at the shot as a number
    /// (CExoString::SubString(shot, 1).AsINT; 0 past the end).
    fn hand<W: CombatWorld + ?Sized>(&self, w: &W, shot: i32) -> Answer<u32> {
        let mask = w.string_entry_labelled(Table::WeaponDischarge, &self.label, c"SwitchMask")?;
        let Some(&ch) = usize::try_from(shot).ok().and_then(|i| mask.get(i)) else { return Ok(0) };
        Ok(if ch.is_ascii_digit() { (ch - b'0') as u32 } else { 0 })
    }
}

/// on the attacker: the attack is ranged, its target set, the discharge counter up and noted
/// the discharge row from the client (or forced); for each of its shots: a miss by default, a
/// real shot when rand % the shots left is below the attacks left (then the off hand from
/// the extra attacks, the kind 1 or 2, the attack roll, the ranged special attacks; a hit or
/// a deflection lands); a miss may be parried; the landing point and travel time (a hit's
/// or a deflected bolt's); on a hit or a deflection back, the damage and the killing blow
/// the history entry with the shot's delay and hand. Then the killing-damage counter, the
/// tail and the forced note.
#[allow(clippy::too_many_arguments)]
pub fn ranged_resolver<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, _flag: u32, pause: i32, forced: u32, forced_animation: u32, forced_result: u32, forced_amount: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let a = w.attack(r, w.round_get(r, RoundValue::CurrentAttack) as u8);
    let target_id = w.object_id(target);
    let mut hits_damage = 0i32;
    w.attack_set(a, AttackField::Ranged, 1);
    w.attack_set(a, AttackField::Target, target_id);
    let counter = (w.round_get(r, RoundValue::DischargeCounter) as u8).wrapping_add(1);
    w.round_set(r, RoundValue::DischargeCounter, counter as u32);
    put8(w, a, 0, counter as u32);
    let special = w.attack_get(a, AttackField::Special) as u16;
    let label = if forced == 0 { w.weapon_discharge_row(c, special)? } else { crate::animation::label(forced_animation as i32) };
    let discharge = Discharge { label: weapon_discharge_row(w, c, &label)? };
    let shots = discharge.int(w, c"Shots")?;
    discharge.int(w, c"Hits")?;
    let mut attacks_left = round::swings(w, r) & 0xff;
    let mut fired_count = 0i32;
    let mut any_landed = 0u32;
    let mut shots_left = shots;
    let mut shot = 0;
    while shot < shots {
        let mut landed = 0u32;
        w.attack_set(a, AttackField::Result, 4);
        let fired = rand(w)? % shots_left < attacks_left;
        if fired {
            attacks_left -= 1;
            let attacks = w.round_get(r, RoundValue::Attacks) as u8 as i32;
            let attack_index = fired_count;
            fired_count += 1;
            w.round_set(r, RoundValue::Offhand, (attacks <= attack_index) as u32);
            let offhand = w.round_get(r, RoundValue::Offhand) != 0;
            w.attack_set(a, AttackField::Kind, offhand as u32 + 1);
            resolve_attack_roll(w, c, Some(target), forced, forced_result as u8)?;
            ranged_special_attacks(w, c, Some(target), attack_index)?;
            let result = w.attack_get(a, AttackField::Result) as u8;
            if is_hit(result) || is_deflected(result) {
                landed = 1;
                any_landed = 1;
            }
        }
        let result = w.attack_get(a, AttackField::Result) as u8;
        if is_miss(result) {
            let hand = discharge.hand(w, shot)?;
            landed = resolve_parry(w, c, target, 1, hand as i32)?;
        }
        if landed == 0 {
            deflected_landing(w, c, target)?;
        } else {
            hit_landing(w, c, target)?;
            let result = w.attack_get(a, AttackField::Result) as u8;
            if is_hit(result) {
                resolve_damage(w, c, target, forced, forced_amount)?;
                let damage = crate::data::base_damage(w, a);
                if damage > 0 {
                    hits_damage = hits_damage.wrapping_add(damage);
                }
                killing_blow_ranged(w, c, Some(target))?;
            } else if result == 9 {
                // Deflected back at the shooter: roll weapon damage without passing the Jedi
                // target so the Jedi's shield is never drained and on-hit effects aren't applied
                // to the Jedi; ranged delivery applies the shooter's resistance/immunity instead.
                let stats = w.creature_stats(c).need()?;
                let offhand = w.round_get(r, RoundValue::Offhand);
                let damage = if forced != 0 {
                    forced_amount as i32
                } else {
                    crate::damage::damage_roll(w, stats, None, offhand, 0, 0, 0, 1)?
                };
                crate::data::add_base_damage(w, a, damage);
                let flags = tsl_rules::versus::damage_flags(w, c)?;
                crate::data::set_damage(w, a, flags as u16, damage)?;
            }
        }
        let delay = discharge.delay(w, shot)?;
        let hand = discharge.hand(w, shot)?;
        round::history_push_ranged(w, a, shot, delay, fired as u32, landed, hand)?;
        shots_left -= 1;
        shot += 1;
    }
    count_killing_damage(w, c, target, hits_damage)?;
    round::ranged_tail(w, c, Some(target), pause, any_landed)?;
    round::note_forced(w, a, forced, forced_animation);
    Ok(())
}

/// : the bolt's travel time to a point in ms: the distance over
/// 42 m/s (37 thrown), times 1000, rounded.
pub fn travel_time<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, point: [f32; 3], thrown: bool) -> u16 {
    let d = magnitude(crate::roll::difference(point, w.position(c)));
    let speed = if thrown { THROW_SPEED } else { BOLT_SPEED };
    let ms = ((d / speed) * 1000.0).round_ties_even();
    ms as i64 as u16
}

/// : a landed bolt's reaction animation (hit or deflected), the target's
/// position as the landing point and the travel time to it.
fn hit_landing<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object) -> Answer<()> {
    let (_, a) = current(w, c)?;
    let result = w.attack_get(a, AttackField::Result) as u8;
    if is_hit(result) {
        put16(w, a, 0x12, round::ANIMATION_HIT as u32);
    } else if is_deflected(result) {
        put16(w, a, 0x12, round::ANIMATION_DEFLECT as u32);
    }
    let point = w.object_position(target);
    for i in 0..3u16 {
        put32(w, a, ATTACK_POINT + 4 * i, point[i as usize].to_bits());
    }
    let travel = travel_time(w, c, point, false);
    put16(w, a, ATTACK_TRAVEL, travel as u32);
    Ok(())
}

fn deflected_landing<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object) -> Answer<()> {
    let (_, a) = current(w, c)?;
    let point = deflected_point(w, c, target)?;
    for i in 0..3u16 {
        put32(w, a, ATTACK_POINT + 4 * i, point[i as usize].to_bits());
    }
    let travel = travel_time(w, c, point, false);
    put16(w, a, ATTACK_TRAVEL, travel as u32);
    Ok(())
}

/// vectorComponentMult: each component times a float.
fn scale(v: [f32; 3], k: f32) -> [f32; 3] {
    v.map(|x| k * x)
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [b[0] + a[0], b[1] + a[1], b[2] + a[2]]
}

/// lift of a missed bolt's aim for the squared distance `d2` (a float) and a roll
/// of rand % 1000: t = d2 x 1.5 (the float local) / 100.0 (a double) and s = roll / 1000.0 x t
/// x 0.75 (doubles), each stored as a float, then 1.5 - t / 1.5 + s stored as a float.
pub fn bolt_lift(d2: f32, roll: i32) -> f32 {
    let term = ((d2 as f64 * 1.5) / 100.0) as f32;
    let scatter = (((roll as f64) / 1000.0) * term as f64 * 0.75) as f32;
    ((1.5f64 - term as f64 / 1.5) + scatter as f64) as f32
}

/// : where a missed bolt goes. A sideways offset from the target (its
/// hit radius times 0.6667 for a creature, 0.40002003 for anything else; a bolt a Force
/// power stopped scatters by rand % 3 three times; the side by rand & 1), a lift of the
/// aim by the distance (the squared distance d2 as a float, t = d2 x 1.5 /
/// 100 and s = rand % 1000 / 1000 x t x 0.75 each a float, the aim's z + (1.5 - t / 1.5 + s)
/// the x87 working in doubles between the stores), then the point 1000 m past the aim from the
/// attacker (1.5 m up), or where the line of sight is blocked.
pub fn deflected_point<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object) -> Answer<[f32; 3]> {
    let victim = w.object_creature(target)?;
    let mut sideways = 0.40002003f32;
    let mut spread = 1.0f32;
    if let Some(victim) = victim {
        sideways = w.hit_radius(victim)? * 0.6667;
        let (_, theirs) = current(w, victim)?;
        if w.attack_get(theirs, AttackField::Result) as u8 == 10 {
            let (a, b, d) = (rand(w)? % 3, rand(w)? % 3, rand(w)? % 3);
            spread = (a + b + d) as f32;
        }
    }
    let own = w.position(c);
    let theirs = w.object_position(target);
    let toward = crate::roll::difference(own, theirs);
    let unit = normalize(toward);
    let mut cross = [unit[1] * 1.0 - unit[2] * 0.0, unit[2] * 0.0 - unit[0] * 1.0, unit[0] * 0.0 - unit[1] * 0.0];
    if rand(w)? & 1 != 0 {
        cross = cross.map(|x| -x);
    }
    let cross = scale(cross, spread);
    let offset = scale(cross, sideways);
    let mut aim = add(theirs, offset);
    let d2 = crate::roll::facing_dot(toward, toward);
    let lift = bolt_lift(d2, rand(w)? % 1000);
    aim[2] = (aim[2] as f64 + lift as f64) as f32;
    let from = [own[0], own[1], (own[2] as f64 + 1.5) as f32];
    let direction = normalize(crate::roll::difference(aim, from));
    let far = add(from, scale(direction, 1000.0));
    let (clear, hit) = w.clear_line_of_sight(c, from, far, w.object_id(target))?;
    Ok(if clear { far } else { hit })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missed_bolts_aim_is_lifted_by_its_distance() {
        // at 10 m (d2 = 100): t = 100 x 1.5 / 100 = 1.5, so 1.5 - t / 1.5 = 0.5
        // and the scatter s = roll / 1000 x 1.5 x 0.75 adds 0 to 1.123875.
        assert_eq!(bolt_lift(100.0, 0), 0.5);
        assert_eq!(bolt_lift(100.0, 999), (0.5f64 + (0.999f64 * 1.5 * 0.75) as f32 as f64) as f32);
        // Close in (d2 = 1): t = 0.015 as a float; far off the lift goes negative (d2 = 400: t = 6,
        // 1.5 - 4 = -2.5 before the scatter).
        let t = (1.5f64 / 100.0) as f32;
        assert_eq!(bolt_lift(1.0, 500), ((1.5 - t as f64 / 1.5) + ((0.5 * t as f64 * 0.75) as f32) as f64) as f32);
        assert_eq!(bolt_lift(400.0, 0), -2.5);
    }
}
