use tsl_rules::effects::{Bonus, effect_bonus, save_bonus_by_share};
use tsl_rules::stats::{FEAT_SAVES_BY_HIT_POINTS, effect_immunity, fort_save, has_feat, reflex_save, will_save};
use tsl_rules::alignment_group;

use crate::resolve::current;
use crate::roll::put8;
use crate::*;

const NOTE_SAVE: u16 = 0x144;
const NOTE_KIND: u16 = 0x146;
const NOTE_ROLL: u16 = 0x147;
const NOTE_BONUS: u16 = 0x148;
const NOTE_BASE: u16 = 0x149;
const NOTE_TOTAL: u16 = 0x14a;
const NOTE_DC: u16 = 0x14b;
const NOTE_OUTCOME: u16 = 0x14c;
/// The spell kinds the Force power immunity covers.
const POWER_USER_TYPES: [u8; 2] = [1, 2];

pub fn saving_throw_roll<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, save: u8, dc: u16, kind: u8, versus_id: u32, into_attack: u32) -> Answer<u8> {
    let stats = w.creature_stats(c).need()?;
    let base = match save {
        1 => fort_save(w, stats, true)?,
        2 => reflex_save(w, stats, true)?,
        3 => will_save(w, stats, true)?,
        _ => return Ok(0),
    } as u8 as i8 as i32;
    let versus_object = w.object_by_id(versus_id)?;
    // GetTotalEffectBonus(3, versus, &extra, 0, 0, save, kind, 0xff, 0xff, 0, 0): the game's
    // `extra` is its own local.
    let mut bonus = effect_bonus(w, c, versus_object, Bonus::Save { kind: save, versus: kind })?;
    let versus = match versus_object {
        Some(o) => w.object_creature(o)?,
        None => None,
    };
    // : the alignment zone of the room under the creature's position - only in
    // areas that have zones; those are left to the game.
    if w.area_has_alignment_zones(c)? {
        return Err(Left);
    }
    let zone = 0i32;
    match alignment_group(w.alignment(stats)) {
        2 => bonus = bonus.wrapping_add(zone),
        3 => bonus = bonus.wrapping_sub(zone),
        _ => {}
    }
    if has_feat(w, stats, FEAT_SAVES_BY_HIT_POINTS) {
        if !w.floats_exact() {
            return Err(Left);
        }
        let current_hp = w.current_hit_points(c)? as i32;
        let maximum = tsl_rules::creature::max_hit_points_virtual(w, c, true)? as i32;
        bonus = bonus.wrapping_add(save_bonus_by_share(current_hp, maximum));
    }
    if bonus > 60 {
        bonus = 60;
    }
    let roll = roll_dice(w, 1, 20)? as i32;
    let own_id = w.creature_id(c);
    let message = Message::new(1).int(0, save as u32).int(1, kind as u32).int(2, roll as u32).int(3, bonus as u32).int(4, base as u32).int(5, dc as u32).int(6, own_id);
    if into_attack == 0 {
        if w.is_player_creature(own_id)? {
            w.broadcast_save(c, message.clone());
        }
        if own_id != versus_id && let Some(v) = versus {
            w.broadcast_save(v, message);
        }
    } else {
        // The game reads the versus creature's round unchecked.
        let v = versus.need()?;
        let (_, attack) = current(w, v)?;
        w.add_message(attack, AttackList::Messages, message);
    }
    let total = base.wrapping_add(bonus).wrapping_add(roll);
    let notes = match versus {
        Some(v) => Some(current(w, v)?.1),
        None => None,
    };
    if let Some(notes) = notes {
        put8(w, notes, NOTE_SAVE, save as u32);
        put8(w, notes, NOTE_KIND, kind as u32);
        put8(w, notes, NOTE_ROLL, roll as u32);
        put8(w, notes, NOTE_BONUS, bonus as u32);
        put8(w, notes, NOTE_BASE, base as u32);
        put8(w, notes, NOTE_TOTAL, total as u32);
        put8(w, notes, NOTE_DC, dc as u32);
    }
    let outcome = |w: &mut W, value: u8| -> Answer<u8> {
        if let Some(notes) = notes {
            put8(w, notes, NOTE_OUTCOME, value as u32);
        }
        Ok(value)
    };
    if total >= dc as i32 {
        return outcome(w, 1);
    }
    let covered = if let Some(&(_, number)) = immunity::SAVE_KINDS.iter().find(|(k, _)| *k == kind) {
        Some(number)
    } else if kind == immunity::POWER_KIND {
        let spell = w.casting_spell(c);
        let mut covered = None;
        if spell != -1
            && let Some(entry) = w.spell(spell)
            && POWER_USER_TYPES.contains(&w.spell_user_type(entry))
        {
            covered = Some(immunity::POWER);
        }
        covered
    } else {
        None
    };
    if let Some(number) = covered
        && effect_immunity(w, stats, number, versus)?
    {
        return outcome(w, 2);
    }
    outcome(w, 0)
}
