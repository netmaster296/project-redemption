use tsl_rules::combat::{base_of, has_lightsaber, held, is_lightsaber};
use tsl_rules::stats::{SLOT_LEFT, SLOT_RIGHT, base_attack_bonus, class_level, debilitated, effect_immunity, has_feat, has_spell};
use tsl_rules::versus::{armor_class_versus, attack_modifier_versus, weapon_attack_type};
use tsl_rules::BaseItemField;

use crate::resolve::current;
use crate::*;

pub const ATTACK_ROLL: u16 = 0xc1;
pub const ATTACK_MODIFIER: u16 = 0xc2;
pub const ATTACK_NATURAL_20: u16 = 0xd8;
pub const ATTACK_NATURAL_1: u16 = 0xdc;
pub const CRIT_THREAT: u16 = 0xf0;
pub const CRIT_ROLLED: u16 = 0xf4;
pub const CRIT_ROLL: u16 = 0xf8;
pub const CRIT_CONFIRMED: u16 = 0xfc;
pub const CRIT_MULTIPLIER: u16 = 0x101;
pub const ATTACK_AC: u16 = 0x104;
const DEFLECT_ROLL: u16 = 0x158;
const DEFLECT_AGAINST: u16 = 0x15c;
const DEFLECT_FEAT: u16 = 0x160;
const DEFLECT_FEAT_BONUS: u16 = 0x161;
const DEFLECT_EFFECTS: u16 = 0x162;
const DEFLECT_RESULT: u16 = 0x163;
const DEFLECT_BASE_ATTACK: u16 = 0x164;
const DEFLECT_ARMOR_CHECK: u16 = 0x165;
const DEFLECT_TOTAL: u16 = 0x168;
const DEFLECT_POWER_BONUS: u16 = 0x16c;
const DEFLECT_POWER: u16 = 0x16d;
const DEFLECT_FORM_BONUS: u16 = 0x170;
const DEFLECT_FORM: u16 = 0x174;
const DEFLECT_CLASS_FEAT: u16 = 0x178;
const DEFLECT_CLASS_BONUS: u16 = 0x179;
const DEFLECT_PENALTY_FEAT: u16 = 0x17a;
const DEFLECT_PENALTY: u16 = 0x17b;

/// The results.
pub mod result {
    pub const HIT: u8 = 1;
    pub const CRITICAL: u8 = 2;
    pub const AUTOMATIC: u8 = 3;
    pub const MISS: u8 = 4;
    pub const DEFLECTED: u8 = 8;
    pub const DEFLECTED_BACK: u8 = 9;
    pub const PARRIED_BY_POWER: u8 = 10;
}

/// Feats: sneak attack I-X (0x3c-0x45); deflection (0x37, 0x18 improved +6, 1 +3); the class
/// feat 0xa8 (class 0xb: half its level); the attacker's penalty feats 0xf4-0xf0 (-10..-2).
const SNEAK_FEATS: std::ops::RangeInclusive<u16> = 0x3c..=0x45;
const FEAT_DEFLECT: u16 = 0x37;
const FEAT_DEFLECT_IMPROVED: u16 = 0x18;
const FEAT_DEFLECT_BASIC: u16 = 1;
const FEAT_CLASS_DEFLECT: u16 = 0xa8;
const CLASS_DEFLECT: u8 = 0xb;
const PENALTY_FEATS: [(u16, u8, i32); 5] = [(0xf4, 0xf6, 10), (0xf3, 0xf8, 8), (0xf2, 0xfa, 6), (0xf1, 0xfc, 4), (0xf0, 0xfe, 2)];
/// Force powers that deflect (0xa2, 0xa3: +3).
const POWER_DEFLECT_A: i32 = 0xa2;
const POWER_DEFLECT_B: i32 = 0xa3;
/// Lightsaber forms.
const FORM_ATTACK_CRIT: i32 = 0x104;
const FORM_DEFENSE_CRIT: i32 = 0x105;
const FORM_CONFIRM: i32 = 0x108;
/// The weapon's base item damage flags: bit 12, a weapon a lightsaber can deflect.
const DEFLECTABLE: u32 = 1 << 12;
const BEHIND: f64 = 0.707;
const SNEAK_RANGE: f64 = 10.0;
const NORMALIZE_EPSILON: f64 = 1e-9;

/// A byte of the attack data, zero-extended.
pub(crate) fn get8<W: Attacks + ?Sized>(w: &W, a: W::Attack, offset: u16) -> u32 {
    w.attack_get(a, AttackField::At(offset, 1))
}

/// A byte, sign-extended.
pub(crate) fn get8s<W: Attacks + ?Sized>(w: &W, a: W::Attack, offset: u16) -> i32 {
    get8(w, a, offset) as u8 as i8 as i32
}

pub(crate) fn put8<W: Attacks + ?Sized>(w: &mut W, a: W::Attack, offset: u16, value: u32) {
    w.attack_set(a, AttackField::At(offset, 1), value);
}

pub(crate) fn put16<W: Attacks + ?Sized>(w: &mut W, a: W::Attack, offset: u16, value: u32) {
    w.attack_set(a, AttackField::At(offset, 2), value);
}

pub(crate) fn put32<W: Attacks + ?Sized>(w: &mut W, a: W::Attack, offset: u16, value: u32) {
    w.attack_set(a, AttackField::At(offset, 4), value);
}

/// : the critical notes cleared, in the game's store order.
pub fn clear_critical_notes<W: Attacks + ?Sized>(w: &mut W, a: W::Attack) {
    put8(w, a, CRIT_THREAT, 0);
    put32(w, a, CRIT_ROLLED, 0);
    put8(w, a, CRIT_ROLL, 0);
    put32(w, a, CRIT_CONFIRMED, 0);
    put8(w, a, 0x100, 0);
    put8(w, a, CRIT_MULTIPLIER, 0);
}

/// a - b, each difference stored as a float (fld b; fsubr a; fstp dword).
pub fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (a[i] as f64 - b[i] as f64) as f32)
}

/// vector_magnitude: z² + (y² + x²) at double precision, stored as a float, its
/// square root, stored as a float.
pub fn magnitude(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(|c| c as f64);
    let squares = (z * z + (y * y + x * x)) as f32;
    (squares as f64).sqrt() as f32
}

/// normalize: (1, 0, 0) below a magnitude of 1e-9; else each component times the
/// reciprocal (1 / magnitude, stored as a float), each stored as a float.
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let m = magnitude(v);
    if (m as f64) < NORMALIZE_EPSILON {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0 / m as f64) as f32;
    v.map(|c| (inverse as f64 * c as f64) as f32)
}

/// a.z·b.z + (a.y·b.y + a.x·b.x) at double precision, stored as a float (the x87 sequence the
/// sneak attack and parry checks share).
pub fn facing_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let p: [f64; 3] = std::array::from_fn(|i| a[i] as f64 * b[i] as f64);
    (p[2] + (p[1] + p[0])) as f32
}

/// The x87 compare `fcomp; fnstsw; test ah, 0x41; jp skip`: return value <= the constant (not when
/// greater or unordered).
pub fn at_most(x: f32, limit: f64) -> bool {
    (x as f64) <= limit
}

/// The x87 compare `fcomp; fnstsw; test ah, 5; jp skip`: return value < the constant.
pub fn below(x: f32, limit: f64) -> bool {
    (x as f64) < limit
}

/// : a lightsaber in the right or the left hand (Left without an inventory).
pub fn lightsaber_in_hand<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    let mut found = false;
    for slot in [SLOT_RIGHT, SLOT_LEFT] {
        if let Some(item) = held(w, c, slot)?
            && is_lightsaber(w, item)
        {
            found = true;
        }
    }
    Ok(found)
}

/// CSWCCreature::GetForceShield on the creature's client creature: integer 0 of
/// its first Force shield effect (type 107; the walk stops past the type), 0 for none.
fn force_shield<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<i32> {
    for i in 0..w.effect_count(c).max(0) as usize {
        let e = w.effect(c, i);
        let kind = w.effect_type(e);
        if kind == effect_type::FORCE_SHIELD {
            if w.effect_int_count(e) < 1 {
                return Err(Left);
            }
            return Ok(w.effect_int(e, 0));
        }
        if kind > effect_type::FORCE_SHIELD {
            return Ok(0);
        }
    }
    Ok(0)
}

/// The client creature's facing against the attacker's orientation (the parry checks): at most
/// 0, they face each other. Left without the client creature.
fn facing_each_other<W: CombatWorld + ?Sized>(w: &W, attacker: W::Creature, defender: W::Creature) -> Answer<bool> {
    if !w.floats_exact() {
        return Err(Left);
    }
    let facing = w.client_facing(defender)?.need()?;
    Ok(at_most(facing_dot(facing, w.orientation(attacker)), 0.0))
}

/// The inventory slot of a hand (0 right, 1 left; anything else: none).
fn hand_slot(hand: i32) -> u32 {
    match hand {
        0 => SLOT_RIGHT,
        1 => SLOT_LEFT,
        _ => 0,
    }
}

// --- ResolveAttackRoll ----------------------------------------------------------------------------

pub fn resolve_attack_roll<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>, forced: u32, result: u8) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    let (round, attack) = current(w, c)?;
    let stats = w.creature_stats(c).need()?;
    let defender = w.object_creature(target)?;
    clear_critical_notes(w, attack);
    let offhand = w.round_get(round, RoundValue::Offhand);
    let kind = weapon_attack_type(w, round)?;
    w.attack_set(attack, AttackField::Kind, kind);
    let mut d20 = roll_dice(w, 1, 20)? as i32;
    let forced_d20 = w.forced_d20();
    if forced_d20 != 0 {
        d20 = forced_d20;
    }
    let modifier = attack_modifier_versus(w, stats, defender)?.wrapping_add(w.int_combat_bonus(c));
    let mut ac = 0i32;
    if let Some(defender) = defender {
        let defender_stats = w.creature_stats(defender).need()?;
        let int_ac = (w.int_combat_bonus(defender) + 1) / 2;
        ac = (armor_class_versus(w, defender_stats, c, false)? as i16 as i32).wrapping_add(int_ac);
        put8(w, attack, ATTACK_AC, ac as u32);
        resolve_sneak_attack(w, c, Some(defender))?;
    }
    if forced != 0 {
        w.attack_set(attack, AttackField::Result, result as u32);
        return Ok(());
    }
    if w.attack_get(attack, AttackField::Automatic) != 0 {
        w.attack_set(attack, AttackField::Result, result::AUTOMATIC as u32);
        put8(w, attack, ATTACK_ROLL, 20);
        put8(w, attack, ATTACK_MODIFIER, modifier as u32);
        return Ok(());
    }
    if w.assured_hit(c) != 0 {
        w.attack_set(attack, AttackField::Result, result::HIT as u32);
        put8(w, attack, ATTACK_ROLL, d20 as u32);
        put8(w, attack, ATTACK_MODIFIER, modifier as u32);
        return Ok(());
    }
    put8(w, attack, ATTACK_ROLL, d20 as u32);
    put8(w, attack, ATTACK_MODIFIER, modifier as u32);
    let hit = d20.wrapping_add(modifier) >= ac;
    if resolve_deflection(w, c, target, hit as u32)? != 0 {
        return Ok(());
    }
    if d20 == 1 {
        w.attack_set(attack, AttackField::Result, result::MISS as u32);
        put32(w, attack, ATTACK_NATURAL_1, 1);
        return Ok(());
    }
    put32(w, attack, ATTACK_NATURAL_1, 0);
    if d20.wrapping_add(modifier) < ac && d20 != 20 {
        w.attack_set(attack, AttackField::Result, result::MISS as u32);
        return Ok(());
    }
    put32(w, attack, ATTACK_NATURAL_20, (d20 == 20) as u32);
    let mut threat = tsl_rules::combat::critical_threat(w, stats, offhand != 0)?;
    let form = w.active_form(c);
    if form == FORM_ATTACK_CRIT && has_lightsaber(w, c)? {
        if threat < 20 {
            threat += 1;
        }
    } else if form == FORM_DEFENSE_CRIT && has_lightsaber(w, c)? && threat > 1 {
        threat -= 1;
    }
    put8(w, attack, CRIT_THREAT, threat as u32);
    if d20 < threat {
        put32(w, attack, CRIT_ROLLED, 0);
        put32(w, attack, CRIT_CONFIRMED, 0);
        put8(w, attack, CRIT_ROLL, 0);
        put8(w, attack, CRIT_MULTIPLIER, 0);
        w.attack_set(attack, AttackField::Result, result::HIT as u32);
        return Ok(());
    }
    put32(w, attack, CRIT_ROLLED, 1);
    let mut confirm = roll_dice(w, 1, 20)? as i32;
    put8(w, attack, CRIT_ROLL, confirm as u32);
    if w.active_form(c) == FORM_CONFIRM && has_lightsaber(w, c)? {
        confirm += 4;
    }
    if confirm.wrapping_add(modifier) < ac {
        put32(w, attack, CRIT_CONFIRMED, 0);
        put8(w, attack, CRIT_MULTIPLIER, 0);
        w.attack_set(attack, AttackField::Result, result::HIT as u32);
        return Ok(());
    }
    put32(w, attack, CRIT_CONFIRMED, 1);
    let multiplier = tsl_rules::combat::critical_multiplier(w, stats, offhand != 0)?;
    put8(w, attack, CRIT_MULTIPLIER, multiplier as u32);
    if let Some(defender) = defender {
        let defender_stats = w.creature_stats(defender).need()?;
        if effect_immunity(w, defender_stats, immunity::CRITICAL_HIT, Some(c))? {
            let message = Message::new(0).object(0, w.creature_id(defender)).int(0, 0x7e);
            w.add_message(attack, AttackList::Messages, message);
            w.attack_set(attack, AttackField::Result, result::HIT as u32);
            return Ok(());
        }
    }
    w.attack_set(attack, AttackField::Result, result::CRITICAL as u32);
    Ok(())
}

// --- the sneak attack -----------------------------------------------------------------------------

/// on the attacker: with a sneak attack feat (0x3c-0x45), the
/// current attack is a sneak attack against a target that is debilitated, or doesn't
/// see the attacker (not in its visible list, or not seen there) - for a ranged attack only
/// within 10 m - or, seeing it, faces away from it (the target's facing against the direction
/// from the target to the attacker, normalized: their dot product below 0.707; ranged again
/// only within 10 m). A target that can't see the attacker but is immune to sneak attacks or
/// critical hits gets a message instead (0x86). Nothing without a target.
pub fn resolve_sneak_attack<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Creature>) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    let stats = w.creature_stats(c).need()?;
    let (_, attack) = current(w, c)?;
    let ranged = w.attack_get(attack, AttackField::Ranged) as i32;
    if !SNEAK_FEATS.into_iter().any(|feat| has_feat(w, stats, feat)) {
        return Ok(());
    }
    let mut distance = 0.0f32;
    if ranged != 0 {
        if !w.floats_exact() {
            return Err(Left);
        }
        distance = magnitude(difference(w.position(c), w.position(target)));
    }
    let mut unaware = debilitated(w, target, true)?;
    if !unaware {
        let entry = w.visible_entry(target, w.creature_id(c))?;
        let seen = entry.is_some_and(|e| w.visible_seen(e));
        // Unseen: within 10 m for a ranged attack (kind 1 exactly), at any range in melee.
        if !seen && ((ranged == 1 && at_most(distance, SNEAK_RANGE)) || ranged == 0) {
            unaware = true;
        }
    }
    if !unaware {
        if !w.floats_exact() {
            return Err(Left);
        }
        let toward = normalize(difference(w.position(c), w.position(target)));
        let facing = normalize(w.orientation(target));
        if below(facing_dot(toward, facing), BEHIND) && (ranged == 0 || at_most(distance, SNEAK_RANGE)) {
            w.attack_set(attack, AttackField::SneakAttack, 1);
        }
        return Ok(());
    }
    let target_stats = w.creature_stats(target).need()?;
    if effect_immunity(w, target_stats, immunity::SNEAK_ATTACK, Some(c))? || effect_immunity(w, target_stats, immunity::CRITICAL_HIT, Some(c))? {
        let message = Message::new(0).object(0, w.creature_id(target)).int(0, 0x86);
        w.add_message(attack, AttackList::Messages, message);
    } else {
        w.attack_set(attack, AttackField::SneakAttack, 1);
    }
    Ok(())
}

// --- deflection -----------------------------------------------------------------------------------

/// What IsProjectileParryable answers and leaves in its out-parameters: *full (set to 1 first,
/// 0 when only Force power 0xa2 deflects) and *shield (set when a Force shield was checked).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parry {
    pub parried: bool,
    pub shield: Option<u32>,
    pub full: u32,
}

/// CSWSCreature::IsProjectileParryable(target, hit, shield check, &shield, &full, hand) on the
/// attacker: whether a ranged attack's bolt can be stopped by the target creature. A target
/// with a deflection feat (0x37, 1, 0x18), not debilitated, with a client creature, a
/// lightsaber in either hand and none being thrown, facing the attacker (its client facing
/// against the attacker's orientation, at most 0) parries a weapon whose base item has bit 12
/// (the hand: by the attack's kind when -1). Else, on a hit when asked, a Force shield (effect
/// 107 on the target, through its client creature) stops weapons whose ammunitiontypes.2da row
/// has ShieldHit, and *shield gets its value. Else the deflection powers (0xa2, 0xa3) do, facing
/// the attacker and not debilitated or throwing; with only 0xa2, *full = 0.
pub fn is_projectile_parryable<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, hit: u32, shield_check: u32, hand: i32) -> Answer<Parry> {
    let mut out = Parry { parried: false, shield: None, full: 1 };
    let (_, attack) = current(w, c)?;
    let Some(defender) = w.object_creature(target)? else { return Ok(out) };
    if w.attack_get(attack, AttackField::Ranged) == 0 {
        return Ok(out);
    }
    let defender_stats = w.creature_stats(defender).need()?;
    let mut hand = hand;
    let deflects = has_feat(w, defender_stats, FEAT_DEFLECT) || has_feat(w, defender_stats, FEAT_DEFLECT_BASIC) || has_feat(w, defender_stats, FEAT_DEFLECT_IMPROVED);
    if deflects && !debilitated(w, defender, true)? && w.client_facing(defender)?.is_some() && lightsaber_in_hand(w, defender)? && w.throwing_lightsaber(defender) == 0 {
        if hand == -1 {
            match w.attack_get(attack, AttackField::Kind) as u8 {
                1 => hand = 0,
                2 => hand = 1,
                _ => {}
            }
        }
        let weapon = held(w, c, hand_slot(hand))?;
        let mut deflectable = false;
        if let Some(weapon) = weapon {
            let base = base_of(w, Some(weapon))?;
            deflectable = w.base_field(base, BaseItemField::DamageFlags) & DEFLECTABLE != 0;
        }
        if deflectable && facing_each_other(w, c, defender)? {
            out.parried = true;
        }
    }
    if !out.parried && shield_check != 0 && hit != 0 && w.client_facing(defender)?.is_some() && force_shield(w, defender)? != 0 {
        if let Some(weapon) = held(w, c, hand_slot(hand))? {
            let row = w.base_field(base_of(w, Some(weapon))?, BaseItemField::AmmunitionType) as i32;
            if w.int_entry(Table::AmmunitionTypes, row, c"ShieldHit")?.0.unwrap_or(0) != 0 {
                out.parried = true;
            }
        }
        out.shield = Some(force_shield(w, defender)? as u32);
    }
    let power_a = has_spell(w, defender_stats, 0, POWER_DEFLECT_A, false)?;
    let power_b = has_spell(w, defender_stats, 0, POWER_DEFLECT_B, false)?;
    if !out.parried && (power_a || power_b) && !debilitated(w, defender, true)? && w.throwing_lightsaber(defender) == 0 {
        // The game reads the client creature here unchecked: facing_each_other is Left without.
        if facing_each_other(w, c, defender)? {
            out.parried = true;
            if power_a && !power_b {
                out.full = 0;
            }
        }
    }
    Ok(out)
}

pub fn current_attack_bytes<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<(u8, u8)> {
    let (_, attack) = current(w, c)?;
    Ok((w.attack_get(attack, AttackField::Result) as u8, w.attack_get(attack, AttackField::At(0x3c, 1)) as u8))
}

/// on the attacker: a lightsaber deflection of the current attack. If
/// IsProjectileParryable (no shield check) says the target can, an assured deflection (target
/// ) deflects; else the target rolls a d20 plus its deflection feat
/// (+6 0x18, +3 1), Force power 0xa3 (+3), half its level in class 0xb (feat 0xa8, a lightsaber
/// in the right hand), its lightsaber form (0x103 -5, 0x104 +4, 0x105 -4, 0x106 +2, 0x107 +1)
/// less the attacker's penalty feat (0xf4-0xf0: -10..-2), plus its base attack bonus, its
/// armor check parts and its deflection effects (92 up, 93 down), against the attack's roll
/// plus modifier: at least that deflects (result 8), 6 more and IsProjectileParryable's "full"
/// deflects it back (9). Every part is noted in the attack. Answers whether it deflected.
pub fn resolve_deflection<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, hit: u32) -> Answer<u32> {
    let (_, attack) = current(w, c)?;
    let parry = is_projectile_parryable(w, c, target, hit, 0, -1)?;
    let mut deflected = false;
    let mut back = false;
    if parry.parried && let Some(defender) = w.object_creature(target)? {
        let (assured, deflects_back) = w.assured_deflection(defender);
        if assured != 0 {
            deflected = true;
            if deflects_back != 0 {
                back = true;
            }
        } else {
            let stats = w.creature_stats(defender).need()?;
            let mut roll = roll_dice(w, 1, 20)? as i32;
            put8(w, attack, DEFLECT_ROLL, roll as u32);
            if has_feat(w, stats, FEAT_DEFLECT_IMPROVED) {
                roll += 6;
                put8(w, attack, DEFLECT_FEAT, FEAT_DEFLECT_IMPROVED as u32);
                put8(w, attack, DEFLECT_FEAT_BONUS, 6);
            } else if has_feat(w, stats, FEAT_DEFLECT_BASIC) {
                roll += 3;
                put8(w, attack, DEFLECT_FEAT, FEAT_DEFLECT_BASIC as u32);
                put8(w, attack, DEFLECT_FEAT_BONUS, 3);
            }
            if has_spell(w, stats, 0, POWER_DEFLECT_B, false)? {
                roll += 3;
                put8(w, attack, DEFLECT_POWER, POWER_DEFLECT_B as u32);
                put8(w, attack, DEFLECT_POWER_BONUS, 3);
            }
            if has_feat(w, stats, FEAT_CLASS_DEFLECT) && has_lightsaber(w, defender)? {
                for slot in 0u8..2 {
                    let class = if slot < w.class_count(stats) { w.slot_class(stats, slot) } else { 0xff };
                    if class == CLASS_DEFLECT {
                        let level = class_level(w, stats, slot, false) as i32;
                        let half = ((level + 1) / 2) as u8;
                        roll += half as i32;
                        put8(w, attack, DEFLECT_CLASS_FEAT, FEAT_CLASS_DEFLECT as u32);
                        put8(w, attack, DEFLECT_CLASS_BONUS, half as u32);
                        break;
                    }
                }
            }
            if has_lightsaber(w, defender)? {
                let form = w.active_form(defender);
                let bonus = match form {
                    0x103 => Some(-5),
                    0x104 => Some(4),
                    0x105 => Some(-4),
                    0x106 => Some(2),
                    0x107 => Some(1),
                    _ => None,
                };
                if let Some(bonus) = bonus {
                    roll += bonus;
                    put32(w, attack, DEFLECT_FORM, form as u32);
                    put32(w, attack, DEFLECT_FORM_BONUS, bonus as u32);
                }
            }
            let attacker_stats = w.creature_stats(c).need()?;
            for (feat, noted, penalty) in PENALTY_FEATS {
                if has_feat(w, attacker_stats, feat) {
                    put8(w, attack, DEFLECT_PENALTY_FEAT, feat as u32);
                    put8(w, attack, DEFLECT_PENALTY, noted as u32);
                    roll -= penalty;
                    break;
                }
            }
            let base = base_attack_bonus(w, stats)?;
            roll = roll.wrapping_add(base as i32);
            put8(w, attack, DEFLECT_BASE_ATTACK, base);
            let check = (w.armor_check_penalty(stats, 0) as i32 + w.armor_check_penalty(stats, 1) as i32) as i8;
            roll = roll.wrapping_add(check as i32);
            put8(w, attack, DEFLECT_ARMOR_CHECK, check as u8 as u32);
            let mut effects = 0i32;
            for i in 0..w.effect_count(defender).max(0) as usize {
                let effect = w.effect(defender, i);
                let kind = w.effect_type(effect);
                if kind == effect_type::DEFLECTION_UP || kind == effect_type::DEFLECTION_DOWN {
                    if w.effect_int_count(effect) < 2 {
                        return Err(Left);
                    }
                    let amount = w.effect_int(effect, 1);
                    effects = if kind == effect_type::DEFLECTION_UP { amount.wrapping_add(effects) } else { effects.wrapping_sub(amount) };
                }
            }
            roll = roll.wrapping_add(effects);
            put8(w, attack, DEFLECT_EFFECTS, effects as u32);
            put32(w, attack, DEFLECT_TOTAL, roll as u32);
            let against = (get8(w, attack, ATTACK_ROLL) as i32).wrapping_add(get8s(w, attack, ATTACK_MODIFIER));
            put32(w, attack, DEFLECT_AGAINST, against as u32);
            if roll >= against {
                deflected = true;
                if roll >= against.wrapping_add(6) && parry.full != 0 {
                    back = true;
                }
            }
        }
    }
    if deflected {
        let r = if back { result::DEFLECTED_BACK } else { result::DEFLECTED };
        w.attack_set(attack, AttackField::Result, r as u32);
        put8(w, attack, DEFLECT_RESULT, r as u32);
    }
    Ok(deflected as u32)
}

/// on the attacker: a ranged attack's bolt stopped by the
/// target (IsProjectileParryable with the shield check): the result is 8, or 10 when a Force
/// shield did it. Answers whether it was.
pub fn resolve_parry<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: W::Object, hit: u32, hand: i32) -> Answer<u32> {
    let parry = is_projectile_parryable(w, c, target, hit, 1, hand)?;
    if parry.parried {
        let (_, attack) = current(w, c)?;
        let r = if parry.shield.unwrap_or(0) == 0 { result::DEFLECTED } else { result::PARRIED_BY_POWER };
        w.attack_set(attack, AttackField::Result, r as u32);
    }
    Ok(parry.parried as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_round_like_the_x87_steps() {
        assert_eq!(magnitude([3.0, 4.0, 0.0]), 5.0);
        assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([0.0, 2.0, 0.0]), [0.0, 1.0, 0.0]);
        // 1/3 is stored as a float before it multiplies.
        let n = normalize([3.0, 0.0, 0.0]);
        assert_eq!(n[0], ((1.0f64 / 3.0) as f32 as f64 * 3.0) as f32);
        assert_eq!(facing_dot([1.0, 0.0, 0.0], [0.707, 0.0, 0.0]), 0.707);
        assert!(!below(0.707f32, BEHIND), "0.707 as a float is above 0.707");
        assert!(at_most(10.0, SNEAK_RANGE) && !at_most(10.000001, SNEAK_RANGE));
        assert!(!at_most(f32::NAN, 0.0) && !below(f32::NAN, BEHIND));
    }

    #[test]
    fn differences_are_floats() {
        let d = difference([1.0e8, 0.5, -2.0], [1.0, 0.25, 2.0]);
        assert_eq!(d, [(1.0e8f64 - 1.0) as f32, 0.25, -4.0]);
    }
}
