use tsl_rules::ftol;
use tsl_rules::tables::server_difficulty_option;

use crate::deliver::party_member_id;
use crate::*;

/// The difficulty option "MinHP1".
const OPTION_MIN_HP_1: u32 = 5;

pub fn set_current_hit_points<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object, hp: i32) {
    w.set_hit_points_field(o, hp);
    if w.min_one_hp(o) != 0 && hp < 1 {
        w.set_hit_points_field(o, 1);
    }
}

/// CSWSObject::DoDamage(damage): current hit points (GetCurrentHitPoints(1)) less the
/// damage.
pub fn do_damage<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object, damage: i32) -> Answer<()> {
    let hp = w.hit_points_alone(o)? as i32;
    set_current_hit_points(w, o, hp.wrapping_sub(damage));
    Ok(())
}

/// on a creature: the damage as it lands. A party member
/// or a creature flagged "dies at -10" takes it times difficultyopt.2da's MULTIPLIER for the
/// client's difficulty (truncated; when the cell is there); anyone outside the party times the
/// debug multiplier when above 1. Temporary hit points (type 15 effects, from the stats' index)
/// absorb it - an effect that runs out is removed - and keeps what they have left. With
/// MinHP1 on, a flagged creature keeps at least 1 hit point. The client notes damage to the
/// player's creature (unless from the player); then DoDamage.
pub fn apply_damage_to_hit_points<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, damage: i32, from_player: u32) -> Answer<()> {
    let mut damage = damage;
    let id = w.creature_id(c);
    let object = w.creature_as_object(c);
    if (party_member_id(w, id)? || w.dying(c) != 0)
        && let Some(multiplier) = w.difficulty_multiplier()?
    {
        if !w.floats_exact() {
            return Err(Left);
        }
        damage = ftol(damage as f64 * multiplier as f64);
    }
    let debug = w.debug_damage_multiplier();
    if w.party_member(c) == 0 && debug > 1 {
        damage = damage.wrapping_mul(debug);
    }
    if w.bonus_hit_points(c) > 0 {
        let mut left = 0i32;
        if w.effect_count(c) > 0 {
            let stats = w.creature_stats(c).need()?;
            let mut i = w.temporary_hit_points_start(stats) as usize;
            while (i as i32) < w.effect_count(c) {
                let effect = w.effect(c, i);
                let kind = w.effect_type(effect);
                if kind > effect_type::TEMPORARY_HIT_POINTS {
                    break;
                }
                if kind == effect_type::TEMPORARY_HIT_POINTS {
                    if w.effect_int_count(effect) < 1 {
                        return Err(Left);
                    }
                    let amount = w.effect_int(effect, 0);
                    if amount > damage {
                        let rest = amount.wrapping_sub(damage);
                        damage = 0;
                        w.set_effect_int(effect, 0, rest);
                        left = left.wrapping_add(rest);
                    } else {
                        // RemoveEffectById: the effect is spent (the game's loop then goes on
                        // over the list as it stands; the removal shifts the next effect into
                        // this index, which the game's `i += 1` steps over).
                        let effect_id = w.effect_id(effect);
                        w.remove_effect_by_id(object, effect_id)?;
                        damage = damage.wrapping_sub(amount);
                    }
                }
                i += 1;
            }
        }
        w.set_bonus_hit_points(c, left);
    }
    if server_difficulty_option(w, OPTION_MIN_HP_1)? == 1 && w.dying(c) == 1 {
        let hp = w.hit_points_alone(object)? as i32;
        if hp.wrapping_sub(damage) < 1 {
            damage = hp - 1;
            if damage < 0 {
                damage = 0;
            }
        }
    }
    let client = client_id(id);
    if w.client_player_creature_id()? == client && from_player == 0 {
        w.client_note(client, 0, damage);
    }
    // Co-op: a guest's creature that takes the damage sees the number as the host's does. The
    // creator is not asked: the damage handler's own note is the dealt one, and a creature hurting
    // itself is the one number this one.
    w.guest_note(id, client, 0, damage);
    do_damage(w, object, damage)
}
