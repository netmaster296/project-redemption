use tsl_rules::combat::{base_of, has_lightsaber, held};
use tsl_rules::stats::{SLOT_LEFT, SLOT_RIGHT, debilitated};
use tsl_rules::BaseItemField;

use crate::deliver::{deliver, is_deflected, is_hit, is_miss};
use crate::roll::{get8, put16, put32};
use crate::*;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// A round's length (ms).
pub const ROUND_LENGTH: i32 = 3000;
/// Animations: the combat idle (0x2711), the attack (0x2719), the hit reaction (0x271e),
/// the dodge (0x271b), the deflection (0x271c), the stand (10000).
pub const ANIMATION_READY: u16 = 0x2711;
pub const ANIMATION_ATTACK: u16 = 0x2719;
pub const ANIMATION_HIT: u16 = 0x271e;
pub const ANIMATION_DODGE: u16 = 0x271b;
pub const ANIMATION_DEFLECT: u16 = 0x271c;
pub const ANIMATION_STAND: u16 = 10000;
const ATTACK_FIELD_4: u16 = 0x04;
const ATTACK_DELAY: u16 = 0x08;
const ATTACK_TRAVEL: u16 = 0x10;
const ATTACK_REACTION: u16 = 0x12;
const ATTACK_FIELD_14: u16 = 0x14;
const ATTACK_POINT: u16 = 0x68;
const ATTACK_FORCED: u16 = 0xb8;
const ATTACK_FORCED_ANIMATION: u16 = 0xbc;
pub const ENTRY_SIZE: usize = 0xe8;
const ENTRY_DELAY: usize = 0x0c;
/// The feats that add an attack: Flurry (0xb, 0x5b, 0x35) and Rapid Shot (0x1e, 0x5c, 0x1a).
const EXTRA_ATTACK_FEATS: [u16; 6] = [0xb, 0x5b, 0x35, 0x1e, 0x5c, 0x1a];
/// The lightsaber form that adds an attack.
const FORM_EXTRA_ATTACK: i32 = 0x108;
pub const SCRIPT_ROUND_END: u8 = 6;
const AI_STATE_ATTACKING: [u8; 2] = [1, 0x10];
/// The spells a combat action keeps its activity for.
pub const KEEP_ACTIVITY_SPELLS: [u32; 6] = [0xb5, 200, 0xb6, 0xb8, 0xc9, 0x10d];
/// The script event an attack on a plot door or placeable sends (type 0x22, event 10).
const SCRIPT_EVENT_ATTACKED: u16 = 0x22;
const AI_EVENT_SCRIPT: u32 = 10;

fn get<W: Rounds + ?Sized>(w: &W, r: W::Round, v: RoundValue) -> u32 {
    w.round_get(r, v)
}

/// The creature's round (Left without one).
pub fn round_of<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<W::Round> {
    w.combat_round(c).need()
}

/// The creature is dead (the virtual IsDead).
fn dead<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    w.dead(c)
}

/// A party member at no hit points: down but not dead (the checks pair it with IsDead).
fn down<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    Ok(w.party_member(c) != 0 && w.current_hit_points(c)? < 1)
}

/// then the AsSWSObject / AsSWSCreature casts: the object and, when it is
/// one, the creature.
type Found<W> = Option<(<W as Handles>::Object, Option<<W as Handles>::Creature>)>;

fn object_and_creature<W: CombatWorld + ?Sized>(w: &W, id: u32) -> Answer<Found<W>> {
    let Some(o) = w.object_by_id(id)? else { return Ok(None) };
    Ok(Some((o, w.object_creature(o)?)))
}

// --- the pause ------------------------------------------------------------------------------------

pub fn set_paused<W: CombatWorld + ?Sized>(w: &mut W, r: W::Round, paused: u32, by: u32) {
    w.round_set(r, RoundValue::Paused, paused);
    w.round_set(r, RoundValue::PausedBy, by);
    if get(w, r, RoundValue::PauseFixed) != 0 && paused == 0 {
        w.round_set(r, RoundValue::PauseFixed, 0);
    }
}

/// CSWSCombatRound::SetPauseTimer(ms, fixed): a fixed timer is set; else 0 clears it, and
/// the ms replace a timer at or below 0 or add to one above.
pub fn set_pause_timer<W: CombatWorld + ?Sized>(w: &mut W, r: W::Round, ms: i32, fixed: u32) {
    w.round_set(r, RoundValue::PauseFixed, fixed);
    if fixed == 0 {
        if ms == 0 {
            w.round_set(r, RoundValue::PauseTimer, 0);
        }
        let timer = get(w, r, RoundValue::PauseTimer) as i32;
        let value = if timer < 1 { ms } else { timer.wrapping_add(ms) };
        w.round_set(r, RoundValue::PauseTimer, value as u32);
    } else {
        w.round_set(r, RoundValue::PauseTimer, ms as u32);
    }
}

// --- the attack counts ---------------------------------------------------------------------------

/// : the attacks this round: one, the extra attacks (at
/// most two), one more for Flurry or Rapid Shot, one more in form 0x108 with a lightsaber.
pub fn attack_count<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, feat: u16) -> Answer<u32> {
    let r = round_of(w, c)?;
    let mut n = 1u32;
    let extra = get(w, r, RoundValue::MoreExtraAttacks) as i32;
    n = n.wrapping_add(if extra < 3 { extra } else { 2 } as u32);
    if EXTRA_ATTACK_FEATS.contains(&feat) {
        n += 1;
    }
    if has_lightsaber(w, c)? && w.active_form(c) == FORM_EXTRA_ATTACK {
        n += 1;
    }
    w.round_set(r, RoundValue::Attacks, n);
    Ok(n)
}

/// : the two-weapon extra attack: a right-hand weapon no bigger than
/// the creature with a left-hand weapon that can be wielded (base item +9 and +8 set), or a
/// double-bladed one (wield type 3).
pub fn two_weapon_attack<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<u32> {
    let r = round_of(w, c)?;
    let mut extra = 0u32;
    if let Some(right) = held(w, c, SLOT_RIGHT)? {
        let base = base_of(w, Some(right))?;
        let size = w.base_field(base, BaseItemField::Size) as i32;
        if size.wrapping_sub(w.size(c)) < 1 {
            if let Some(left) = held(w, c, SLOT_LEFT)? {
                let left_base = base_of(w, Some(left))?;
                if w.base_field(left_base, BaseItemField::TwoWeapon) != 0 && w.base_field(left_base, BaseItemField::WieldType) != 0 {
                    extra = 1;
                }
            }
        } else if w.base_field(base, BaseItemField::WieldType) == 3 {
            extra = 1;
        }
    }
    w.round_set(r, RoundValue::ExtraThisRound, extra);
    Ok(extra)
}

pub fn start_attack_counts<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, feat: u16) -> Answer<()> {
    attack_count(w, c, feat)?;
    two_weapon_attack(w, c)?;
    let r = round_of(w, c)?;
    w.set_offhand_attacks(r, 0);
    w.round_set(r, RoundValue::CounterAec, 0);
    Ok(())
}

/// : the attacks plus the two-weapon one.
pub fn swings<W: CombatWorld + ?Sized>(w: &W, r: W::Round) -> i32 {
    (get(w, r, RoundValue::Attacks) as i32).wrapping_add(get(w, r, RoundValue::ExtraThisRound) as i32)
}

// --- start and end -------------------------------------------------------------------------------

/// CSWSCombatRound::StartCombatRound(target, engaged, master, feat, no next round).
pub fn start_combat_round<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, engaged: u32, master: u32, feat: u16, no_next_round: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    w.round_set(r, RoundValue::MasterFlag, engaged);
    w.round_set(r, RoundValue::SlaveFlag, master);
    if engaged != 0 && master == 0 {
        let active = get(w, r, RoundValue::Active);
        end_combat_round(w, c, active)?;
    }
    if master == 0 {
        w.round_set(r, RoundValue::Master, target);
    } else {
        w.round_set(r, RoundValue::Master, own);
        if engaged != 0 {
            w.round_set(r, RoundValue::Slave, target);
            if let Some(other) = w.creature_by_object_id(target)? {
                let theirs = round_of(w, other)?;
                let (m, s) = (get(w, r, RoundValue::Master), get(w, r, RoundValue::Slave));
                w.round_set(theirs, RoundValue::Master, m);
                w.round_set(theirs, RoundValue::Slave, s);
                w.round_set(theirs, RoundValue::Timer, 0);
            }
        }
    }
    w.round_set(r, RoundValue::Active, 1);
    w.round_set(r, RoundValue::Timer, 0);
    w.round_set(r, RoundValue::Paused, 0);
    w.round_set(r, RoundValue::PauseTimer, 0);
    w.round_set(r, RoundValue::PausedBy, INVALID);
    w.round_set(r, RoundValue::SpellRound, 0);
    w.round_set(r, RoundValue::FlagA8c, 0);
    w.round_set(r, RoundValue::NoNextRound, no_next_round);
    w.round_set(r, RoundValue::Length, ROUND_LENGTH as u32);
    w.clear_all_attacks(r)?;
    start_attack_counts(w, c, feat)?;
    w.round_set(r, RoundValue::EngagedTarget, if own == target { INVALID } else { target });
    w.round_set(r, RoundValue::Target, target);
    w.round_set(r, RoundValue::RoundFlag, 1);
    w.round_set(r, RoundValue::CantHurtSent, 0);
    w.lock_orientation(c, target)?;
    w.set_creature_field(c, creature_field::ROUND_KIND, 3);
    Ok(())
}

/// A creature field holding an object id: cleared when the object is gone or dead.
fn forget_dead<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, field: CreatureField) -> Answer<()> {
    let id = w.creature_field(c, field);
    match w.object_by_id(id)? {
        None => w.set_creature_field(c, field, INVALID),
        Some(o) => {
            if w.object_dead(o)? {
                w.set_creature_field(c, field, INVALID);
            }
        }
    }
    Ok(())
}

/// CSWSCombatRound::EndCombatRound(flag): the round's state reset, a slave's released, the
/// engaged target forgotten when gone (and whether it was, with the target to attack next),
/// the ready animation, the attacks cleared, the creature's target fields cleared of the dead,
/// combat mode off (not the player's creature), the OnCombatRoundEnd script (with the flag,
/// when the first queued action isn't a 1, no spell round, a next round allowed, not the
/// player's creature, alive), the player's auto-pause, the player's next attack actions, and
/// the "last round" fields.
pub fn end_combat_round<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, flag: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    w.round_set(r, RoundValue::Active, 0);
    w.round_set(r, RoundValue::Timer, 0);
    w.round_set(r, RoundValue::Length, 0);
    w.round_set(r, RoundValue::Paused, 0);
    w.round_set(r, RoundValue::PausedBy, INVALID);
    w.round_set(r, RoundValue::PauseTimer, 0);
    w.round_set(r, RoundValue::Target, INVALID);
    w.round_set(r, RoundValue::ExtraAttacks, 0);
    w.round_set(r, RoundValue::AttacksStarted, 0);
    if w.creature_field(c, creature_field::FORCE_REGEN) != 0 {
        w.restore_force_points(c)?;
    }
    let mut first_is_not_one = true;
    if get(w, r, RoundValue::SlaveFlag) != 0 {
        let slave_id = get(w, r, RoundValue::Slave);
        if let Some(slave) = w.creature_by_object_id(slave_id)? {
            let theirs = round_of(w, slave)?;
            set_paused(w, theirs, 0, INVALID);
            set_pause_timer(w, theirs, 0, 0);
            w.round_set(theirs, RoundValue::MasterFlag, 0);
            w.round_set(theirs, RoundValue::Master, INVALID);
        }
    }
    let mut target_gone = 0u32;
    let mut next_target = INVALID;
    let engaged = get(w, r, RoundValue::EngagedTarget);
    if engaged != INVALID {
        match object_and_creature(w, engaged)? {
            None => w.round_set(r, RoundValue::EngagedTarget, INVALID),
            Some((o, Some(creature))) => {
                if dead(w, creature)? || down(w, creature)? {
                    w.round_set(r, RoundValue::EngagedTarget, INVALID);
                    target_gone = 1;
                    let field = if get(w, r, RoundValue::SpellRound) == 0 { creature_field::LAST_ATTACK_TARGET } else { creature_field::SECOND_TARGET };
                    next_target = w.creature_field(c, field);
                }
                let _ = o;
            }
            Some((o, None)) => {
                if w.object_blocks_attacks(o)? {
                    w.round_set(r, RoundValue::EngagedTarget, INVALID);
                }
            }
        }
    }
    w.set_animation(c, ANIMATION_READY)?;
    w.clear_all_attacks(r)?;
    for field in [creature_field::LAST_ATTACK_TARGET, creature_field::SECOND_TARGET, creature_field::ATTACK_TARGET, creature_field::FIELD_56C, creature_field::ATTACKER_WHEN_DOWN] {
        forget_dead(w, c, field)?;
    }
    w.end_of_round_cleanup(c)?;
    // The player character, or a co-op guest's creature: both choose their own next round.
    let primary = w.player_character_id()? == own;
    let player = primary || w.is_player_character(own)?;
    if !player {
        w.set_combat_mode(c, 0)?;
    }
    if flag != 0 && w.first_queued_action_kind(c)? == Some(1) {
        first_is_not_one = false;
    }
    if flag != 0 && first_is_not_one && get(w, r, RoundValue::FlagA8c) == 0 && get(w, r, RoundValue::NoNextRound) == 0 && !player && !dead(w, c)? && !down(w, c)? {
        w.run_script(c, SCRIPT_ROUND_END)?;
    }
    if flag != 0 && primary {
        w.auto_pause_round_end(c)?;
    }
    if get(w, r, RoundValue::NoNextRound) == 0 && player && flag != 0 {
        let spell = get(w, r, RoundValue::SpellRound);
        create_new_attack_actions(w, c, target_gone, spell, next_target)?;
    }
    let target = w.creature_field(c, creature_field::ATTACK_TARGET);
    w.set_creature_field(c, creature_field::LAST_ROUND_TARGET, target);
    let kind = w.creature_field(c, creature_field::ROUND_KIND);
    w.set_creature_field(c, creature_field::LAST_ROUND_KIND, kind);
    if get(w, r, RoundValue::SpellRound) != 0 {
        let v = w.creature_field(c, creature_field::SPELL_ROUND_FIELD);
        w.set_creature_field(c, creature_field::LAST_SPELL_ROUND_FIELD, v);
        w.set_creature_field(c, creature_field::FIELD_1068, 0);
        w.round_set(r, RoundValue::SpellRound, 0);
    }
    let special = w.creature_field(c, creature_field::LAST_SPECIAL);
    if special != 0 {
        w.set_creature_field(c, creature_field::LAST_ROUND_SPECIAL, special);
    }
    w.round_set(r, RoundValue::FlagAd4, 1);
    w.round_set(r, RoundValue::FlagAd8, 1);
    Ok(())
}

// --- the timers ----------------------------------------------------------------------------------

/// CSWSCombatRound::IncrementTimer(ms): the timer up; an expired round ends (a spell round
/// unless its first action is a 0xf; a master's with its master forgotten), a negative timer
/// ends it too, and a master whose own round expired lets go of itself.
pub fn increment_timer<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, ms: i32) -> Answer<()> {
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    let timer = (get(w, r, RoundValue::Timer) as i32).wrapping_add(ms);
    w.round_set(r, RoundValue::Timer, timer as u32);
    let active = get(w, r, RoundValue::Active) != 0;
    let expired = timer >= get(w, r, RoundValue::Length) as i32;
    let spell = get(w, r, RoundValue::SpellRound) != 0;
    let master = get(w, r, RoundValue::MasterFlag) != 0;
    let slave = get(w, r, RoundValue::SlaveFlag) != 0;
    if active && expired && spell {
        // CSWSCombatRound::IncrementTimer: keep a spell round open while the
        // creature's object action queue head is still `CAST_SPELL` (0xf).
        if w.first_queued_action_kind(c)? != Some(0xf) {
            end_combat_round(w, c, 1)?;
        }
    } else if active && expired && !(master && !slave) {
        end_combat_round(w, c, 1)?;
    } else if active && expired {
        w.round_set(r, RoundValue::Master, INVALID);
        end_combat_round(w, c, 1)?;
    } else if timer < 0 {
        end_combat_round(w, c, 1)?;
    } else if master && !slave && get(w, r, RoundValue::Master) == own {
        w.round_set(r, RoundValue::MasterFlag, 0);
        w.round_set(r, RoundValue::Master, INVALID);
    }
    Ok(())
}

/// CSWSCombatRound::DecrementPauseTimer(ms): without the master object
/// the round ends; else the pause timer down, and at or below 0 (unless fixed) the pause is
/// over.
pub fn decrement_pause_timer<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, ms: i32) -> Answer<()> {
    let r = round_of(w, c)?;
    let master = get(w, r, RoundValue::Master);
    if master != INVALID && w.object_by_id(master)?.is_none() {
        w.round_set(r, RoundValue::Master, INVALID);
        return end_combat_round(w, c, 1);
    }
    let timer = (get(w, r, RoundValue::PauseTimer) as i32).wrapping_sub(ms);
    w.round_set(r, RoundValue::PauseTimer, timer as u32);
    if timer < 1 && get(w, r, RoundValue::PauseFixed) == 0 {
        w.round_set(r, RoundValue::PauseTimer, 0);
        set_paused(w, r, 0, INVALID);
    }
    Ok(())
}

/// CSWSCombatRound::DecrementRoundLength(ms, flag) on an active round: a length the ms
/// overrun by up to the thousand less what was lost grows to ms + 1 (the loss unchanged by
/// the game's own arithmetic), or with the flag to ms; the queued actions' due times and the
/// timer are scaled to what is left of the length (`rescaled`: each as its share of the length,
/// a float, times the length less the ms; every due time 0 for a length at or below 0, the
/// timer's share 1.0 for a length of 0); the length loses the ms (at least 0).
pub fn decrement_round_length<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, ms: i32, flag: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    if get(w, r, RoundValue::Active) == 0 {
        return Ok(());
    }
    let length = get(w, r, RoundValue::Length) as i32;
    let lost = get(w, r, RoundValue::LengthLost) as i32;
    let lost_b = get(w, r, RoundValue::LengthLostB) as i32;
    if length.wrapping_sub(ms) < 0 && ms.wrapping_sub(length) <= 1000i32.wrapping_sub(lost) {
        let new_length = ms.wrapping_sub(length).wrapping_add(1).wrapping_add(length);
        w.round_set(r, RoundValue::Length, new_length as u32);
        let new_lost = ms.wrapping_sub(new_length).wrapping_add(1).wrapping_add(lost);
        w.round_set(r, RoundValue::LengthLost, new_lost as u32);
    } else if length.wrapping_sub(ms) < 0 && flag != 0 {
        let new_length = ms.wrapping_sub(length).wrapping_add(length);
        w.round_set(r, RoundValue::Length, new_length as u32);
        let new_lost_b = ms.wrapping_sub(new_length).wrapping_add(lost_b);
        w.round_set(r, RoundValue::LengthLostB, new_lost_b as u32);
    }
    let length = get(w, r, RoundValue::Length) as i32;
    let left = length.wrapping_sub(ms);
    w.round_actions_rescale(r, length, left)?;
    let timer = get(w, r, RoundValue::Timer) as i32;
    w.round_set(r, RoundValue::Timer, rescaled_timer(timer, length, left) as u32);
    if length.wrapping_sub(ms) < 0 {
        let new_length = ms.wrapping_sub(length).wrapping_add(length);
        w.round_set(r, RoundValue::Length, new_length as u32);
        let lost = get(w, r, RoundValue::LengthLost) as i32;
        w.round_set(r, RoundValue::LengthLost, ms.wrapping_sub(new_length).wrapping_add(lost) as u32);
    }
    let length = get(w, r, RoundValue::Length) as i32;
    w.round_set(r, RoundValue::Length, length.wrapping_sub(ms) as u32);
    Ok(())
}

/// `part` / `whole` as DecrementRoundLength works it out: `fild`, `fidiv` at the x87's 53 bits
/// stored as a float.
fn share_of(part: i32, whole: i32) -> f32 {
    (part as f64 / whole as f64) as f32
}

/// A queued action's due time after DecrementRoundLength (`length` is the round's, grown when
/// the ms overran it; `left` the length less the ms): 0 for a length at or below 0, else its
/// share of the length (a float) times what is left, truncated (`_ftol`; the product is exact
/// at 53 bits).
pub fn rescaled(due: i32, length: i32, left: i32) -> i32 {
    if length < 1 {
        return 0;
    }
    tsl_rules::ftol(left as f64 * share_of(due, length) as f64)
}

/// The round timer after DecrementRoundLength: its share of the length (1.0 for a length of 0;
/// a negative length divides too) times what is left, truncated.
pub fn rescaled_timer(timer: i32, length: i32, left: i32) -> i32 {
    let share = if length == 0 { 1.0 } else { share_of(timer, length) };
    tsl_rules::ftol(left as f64 * share as f64)
}

/// : whether a duration still fits the round: not while
/// paused by someone else with the pause still running; in an active round only when the
/// thousand less what was lost plus what's left of the length covers it.
pub fn duration_fits<W: CombatWorld + ?Sized>(w: &W, r: W::Round, id: u32, duration: i32, offset: i32) -> bool {
    let timer = get(w, r, RoundValue::Timer) as i32;
    if get(w, r, RoundValue::Paused) == 1 && get(w, r, RoundValue::PausedBy) != id && offset.wrapping_add(timer) < timer.wrapping_add(get(w, r, RoundValue::PauseTimer) as i32) {
        return false;
    }
    if get(w, r, RoundValue::Active) == 1 {
        let left = 1000i32.wrapping_sub(get(w, r, RoundValue::LengthLost) as i32).wrapping_add((get(w, r, RoundValue::Length) as i32).wrapping_sub(timer.wrapping_add(offset)));
        return left >= duration;
    }
    true
}

// --- the actions ---------------------------------------------------------------------------------

/// CSWSCombatRound::AddAttackAction(target, feat, p4, 0x5dc, p6): against an object that is
/// there, alive, not an open door or one at no hit points, nor a placeable at none: an attack
/// action (feat attacks are kind 0xb) with the attack animation, half of the base plus 3000
/// as its duration; and the creature's last attack target when it had none.
pub fn add_attack_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, feat: u16, param_84: u32, flag_c: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let Some((o, creature)) = object_and_creature(w, target)? else { return Ok(()) };
    if w.object_dead(o)? {
        return Ok(());
    }
    let mut valid = true;
    if let Some(door) = w.door_by_id(target)?
        && (w.object_blocks_attacks(door)? || w.object_hit_points(door)? < 1)
    {
        valid = false;
    }
    if creature.is_none()
        && w.door_by_id(target)?.is_none()
        && let Some(placeable) = w.placeable_by_id(target)?
    {
        let _ = placeable;
        if w.object_hit_points(o)? < 1 {
            valid = false;
        }
    }
    if !valid {
        return Ok(());
    }
    let action = RoundActionData {
        kind: if feat == 0 { 1 } else { 0xb },
        feat: if feat == 0 { 0 } else { feat as u32 },
        param_84,
        animation: ANIMATION_ATTACK,
        duration: w.round_duration_base().wrapping_add(ROUND_LENGTH) / 2,
        flag_c,
        target,
        // ClearData's.
        flag_18: 1,
        ..RoundActionData::default()
    };
    w.round_action_push(r, action)?;
    if w.creature_field(c, creature_field::LAST_ATTACK_TARGET) == INVALID {
        w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, target);
    }
    Ok(())
}

pub fn add_attack_action_with<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, extra: [u32; 3]) -> Answer<()> {
    let r = round_of(w, c)?;
    let action = RoundActionData {
        kind: 1,
        target,
        animation: ANIMATION_ATTACK,
        duration: w.round_duration_base().wrapping_add(ROUND_LENGTH) / 2,
        flag_18: 1,
        extra: Some(extra),
        ..RoundActionData::default()
    };
    w.round_action_push(r, action)?;
    if w.creature_field(c, creature_field::LAST_ATTACK_TARGET) == INVALID {
        w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, target);
    }
    Ok(())
}

pub fn add_move_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, point: [u32; 3], run: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let mut a = RoundActionData::cleared();
    a.set_field(0x10, 1, 0xc);
    a.set_field(0x54, 4, run);
    a.set_field(0x14, 4, target);
    a.set_field(0x38, 4, point[0]);
    a.set_field(0x3c, 4, point[1]);
    a.set_field(0x40, 4, point[2]);
    w.round_action_push(r, a)
}

pub const EQUIP_DURATION: i32 = 0x5dc;

/// The equip and unequip actions' common part: DecrementRoundLength(1500, 1), then a ClearData'd
/// action of `kind` with due 0, the words given, duration 1500 and the item as target, put before
/// the list's head.
fn add_equipping_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, kind: u8, item: u32, words: &[(usize, u32)]) -> Answer<()> {
    decrement_round_length(w, c, EQUIP_DURATION, 1)?;
    let r = round_of(w, c)?;
    let mut a = RoundActionData::cleared();
    a.set_field(0x10, 1, kind as u32);
    a.set_field(0, 4, 0);
    for &(offset, value) in words {
        a.set_field(offset, 4, value);
    }
    a.set_field(8, 4, EQUIP_DURATION as u32);
    a.set_field(0x14, 4, item);
    w.round_action_push_front(r, a)
}

pub fn add_equip_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, item: u32, slot: u32, p3: u32, p4: u32) -> Answer<()> {
    if w.item_by_id(item)?.is_none() {
        return Ok(());
    }
    add_equipping_action(w, c, 6, item, &[(0x84, p4), (0x1c, slot), (0x54, p3)])
}

pub fn add_unequip_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, item: u32, repository: u32, p3: u32) -> Answer<()> {
    if let Some(found) = w.item_by_id(item)?
        && w.can_unequip_weapon(c, found)? == 0
    {
        return Ok(());
    }
    add_equipping_action(w, c, 7, item, &[(0x20, repository), (0x54, p3)])
}

/// Whether a right-hand item is a melee weapon a choreographed pair can use: its base item not
/// ranged and its wield type (+8) neither 1 nor 8.
fn choreographable<W: CombatWorld + ?Sized>(w: &W, item: W::Item) -> Answer<bool> {
    let base = base_of(w, Some(item))?;
    let wield = w.base_field(base, BaseItemField::WieldType) as u8;
    let ranged = w.base_field(base, BaseItemField::Ranged) as u8;
    Ok(ranged == 0 && wield != 1 && wield != 8)
}

/// The feat ResolveChoreographedState asks of two unarmed creatures.
pub const CHOREOGRAPHY_FEAT: u16 = 0xcf;

pub fn resolve_choreographed_state<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32) -> Answer<u32> {
    match held(w, c, SLOT_RIGHT)? {
        Some(item) => {
            if !choreographable(w, item)? {
                return Ok(0);
            }
            let Some((_, Some(victim))) = object_and_creature(w, target)? else { return Ok(0) };
            let Some(theirs) = held(w, victim, SLOT_RIGHT)? else { return Ok(0) };
            Ok(choreographable(w, theirs)? as u32)
        }
        None => {
            let stats = w.creature_stats(c).need()?;
            if !tsl_rules::stats::has_feat(w, stats, CHOREOGRAPHY_FEAT) {
                return Ok(0);
            }
            let Some((_, Some(victim))) = object_and_creature(w, target)? else { return Ok(0) };
            if held(w, victim, SLOT_RIGHT)?.is_some() {
                return Ok(0);
            }
            let theirs = w.creature_stats(victim).need()?;
            Ok(tsl_rules::stats::has_feat(w, theirs, CHOREOGRAPHY_FEAT) as u32)
        }
    }
}

/// : no item in either hand, and one in a creature weapon slot
/// (0x4000, 0x8000 or 0x10000, asked in that order).
pub fn creature_weapons_only<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    if held(w, c, SLOT_RIGHT)?.is_some() || held(w, c, SLOT_LEFT)?.is_some() {
        return Ok(false);
    }
    for slot in [0x4000, 0x8000, 0x1_0000] {
        if held(w, c, slot)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

// --- the history ---------------------------------------------------------------------------------

/// The ranges an entry copies from the attack (entry offset, attack offset, length).
const ENTRY_COPIES: [(usize, u16, usize); 4] = [(0x50, 0xc0, 0x30), (0x80, 0xf0, 0x1d), (0xa0, 0x110, 0x30), (0xd0, 0x140, 0x18)];

fn entry_put32(entry: &mut [u8], at: usize, v: u32) {
    entry[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn entry_put16(entry: &mut [u8], at: usize, v: u16) {
    entry[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn entry_get32(entry: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(entry[at..at + 4].try_into().unwrap_or([0; 4]))
}

fn entry_get16(entry: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(entry[at..at + 2].try_into().unwrap_or([0; 2]))
}

/// The common part of and : the entry's result, special and kind
/// the fifteen damage shorts moved out of the attack (each left -1) and the notes copied.
fn entry_common<W: CombatWorld + ?Sized>(w: &mut W, a: W::Attack, entry: &mut [u8]) {
    entry[4] = w.attack_get(a, AttackField::Result) as u8;
    entry_put16(entry, 6, w.attack_get(a, AttackField::Special) as u16);
    entry[8] = w.attack_get(a, AttackField::Kind) as u8;
    for i in 0..15u16 {
        let v = w.attack_get(a, AttackField::At(0x1c + 2 * i, 2)) as u16;
        entry_put16(entry, 0x30 + 2 * i as usize, v);
        w.attack_set(a, AttackField::At(0x1c + 2 * i, 2), 0xffff);
    }
    for (to, from, len) in ENTRY_COPIES {
        for i in 0..len {
            entry[to + i] = w.attack_get(a, AttackField::At(from + i as u16, 1)) as u8;
        }
    }
}

/// : a melee swing's entry pushed.
pub fn history_push_melee<W: CombatWorld + ?Sized>(w: &mut W, a: W::Attack, swing: i32, delay: u32) -> Answer<()> {
    let mut entry = vec![0u8; ENTRY_SIZE];
    entry_put32(&mut entry, 0, swing as u32);
    entry_put32(&mut entry, ENTRY_DELAY, delay);
    entry_common(w, a, &mut entry);
    w.history_push(a, &entry)
}

/// : a shot's entry pushed, with the bolt's
/// travel time, landing point and hand.
pub fn history_push_ranged<W: CombatWorld + ?Sized>(w: &mut W, a: W::Attack, shot: i32, delay: u32, fired: u32, landed: u32, hand: u32) -> Answer<()> {
    let mut entry = vec![0u8; ENTRY_SIZE];
    entry_put32(&mut entry, 0, shot as u32);
    entry_put32(&mut entry, ENTRY_DELAY, delay);
    entry_put32(&mut entry, 0x10, fired);
    entry_put32(&mut entry, 0x14, landed);
    entry_put32(&mut entry, 0x18, 1);
    entry_put32(&mut entry, 0x1c, w.attack_get(a, AttackField::At(ATTACK_TRAVEL, 2)));
    for i in 0..3u16 {
        entry_put32(&mut entry, 0x20 + 4 * i as usize, w.attack_get(a, AttackField::At(ATTACK_POINT + 4 * i, 4)));
    }
    entry_put32(&mut entry, 0x2c, hand);
    entry_common(w, a, &mut entry);
    w.history_push(a, &entry)
}

/// : the attack's fields back from an entry.
pub fn restore_from_entry<W: CombatWorld + ?Sized>(w: &mut W, a: W::Attack, entry: &[u8]) {
    if entry.len() < ENTRY_SIZE {
        return;
    }
    w.attack_set(a, AttackField::Result, entry[4] as u32);
    w.attack_set(a, AttackField::Special, entry_get16(entry, 6) as u32);
    w.attack_set(a, AttackField::Kind, entry[8] as u32);
    for i in 0..3u16 {
        put32(w, a, ATTACK_POINT + 4 * i, entry_get32(entry, 0x20 + 4 * i as usize));
    }
    put16(w, a, ATTACK_TRAVEL, entry_get16(entry, 0x1c) as u32);
    put32(w, a, ATTACK_FIELD_4, entry_get32(entry, 0x10));
    for i in 0..15u16 {
        w.attack_set(a, AttackField::At(0x1c + 2 * i, 2), entry_get16(entry, 0x30 + 2 * i as usize) as u32);
    }
    for (from, to, len) in ENTRY_COPIES {
        for i in 0..len {
            w.attack_set(a, AttackField::At(to + i as u16, 1), entry[from + i] as u32);
        }
    }
}

/// : the first entry (or a blank one) is due when its delay is
/// below the attack's delay less the pause timer (an unsigned compare).
pub fn history_due<W: CombatWorld + ?Sized>(w: &W, a: W::Attack, pause_timer: i32) -> Answer<bool> {
    let delay = if w.history_len(a) > 0 { entry_get32(&w.history_first(a)?, ENTRY_DELAY) } else { 0 };
    let attack_delay = w.attack_get(a, AttackField::At(ATTACK_DELAY, 2));
    Ok(delay < attack_delay.wrapping_sub(pause_timer as u32))
}

/// then and : the first entry restored into the
/// attack, delivered, and dropped.
fn deliver_first<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, a: W::Attack) -> Answer<()> {
    let entry = if w.history_len(a) > 0 { w.history_first(a)? } else { vec![0u8; ENTRY_SIZE] };
    restore_from_entry(w, a, &entry);
    let ranged = w.attack_get(a, AttackField::Ranged);
    let target = w.attack_get(a, AttackField::Target);
    deliver(w, c, ranged, target)?;
    if w.history_len(a) > 0 {
        w.history_pop_front(a)?;
    }
    Ok(())
}

// --- the tick ------------------------------------------------------------------------------------

/// on a creature with a round, once per AI update: unpaused, the
/// timer runs; a fixed pause only counts down; else the pause counts down and the first
/// history entry is delivered when due - or, the pause over, every entry is delivered, the
/// creature (and its slave) unpaused with the overrun, and a dead or downed engaged target
/// ends the round.
pub fn tick<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    let Some(r) = w.combat_round(c) else { return Ok(()) };
    if w.paused()? {
        return Ok(());
    }
    let ms = w.creature_field(c, creature_field::UPDATE_MS) as i32;
    if get(w, r, RoundValue::Paused) == 0 {
        return increment_timer(w, c, ms);
    }
    if get(w, r, RoundValue::PauseFixed) != 0 {
        return decrement_pause_timer(w, c, ms);
    }
    let a = w.attack(r, get(w, r, RoundValue::CurrentAttack) as u8);
    let remaining = (get(w, r, RoundValue::PauseTimer) as i32).wrapping_sub(ms);
    if remaining > 0 {
        decrement_pause_timer(w, c, ms)?;
        if w.history_len(a) < 1 {
            return Ok(());
        }
        let pause = get(w, r, RoundValue::PauseTimer) as i32;
        if !history_due(w, a, pause)? {
            return Ok(());
        }
        return deliver_first(w, c, a);
    }
    while w.history_len(a) > 0 {
        deliver_first(w, c, a)?;
    }
    unpause(w, c, remaining.wrapping_neg())?;
    if get(w, r, RoundValue::SlaveFlag) != 0
        && let Some(slave) = w.creature_by_object_id(get(w, r, RoundValue::Slave))?
    {
        unpause(w, slave, remaining.wrapping_neg())?;
    }
    let engaged = get(w, r, RoundValue::EngagedTarget);
    let mut ended = false;
    if let Some((o, creature)) = object_and_creature(w, engaged)? {
        if w.object_dead(o)? {
            ended = true;
        } else if let Some(creature) = creature
            && down(w, creature)?
        {
            ended = true;
        }
    }
    if ended {
        end_combat_round(w, c, 1)?;
    }
    Ok(())
}

/// : the pause over, the timer run on, and the creature's
/// cleared; a creature alive, in a stationary animation, not debilitated, with a next round
/// allowed goes to its ready animation. Answers whether it did.
pub fn unpause<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, ms: i32) -> Answer<bool> {
    let r = round_of(w, c)?;
    set_paused(w, r, 0, INVALID);
    set_pause_timer(w, r, 0, 0);
    increment_timer(w, c, ms)?;
    w.round_set(r, RoundValue::ByteB24, 0);
    w.set_creature_field(c, creature_field::NOT_PARTY, 0);
    if !dead(w, c)? && !down(w, c)? && animation_stationary(w.animation_kind(c) as u16) && !debilitated(w, c, true)? && get(w, r, RoundValue::NoNextRound) == 0 {
        let animation = w.pause_ready_animation(c)?;
        w.set_animation(c, animation)?;
        return Ok(true);
    }
    Ok(false)
}

/// CSWSObject::AnimationStationary(animation): not one of the moving ones.
pub fn animation_stationary(animation: u16) -> bool {
    !matches!(animation, 0x2712 | 0x2713 | 0x2714 | 0x275e | 0x275f | 0x2765 | 0x2764 | 0x2767 | 0x2766 | 0x276d | 0x276e | 0x2795)
}

/// : a combat animation (0x271f..=0x2724
/// 0x274d, 0x28a1, 11000).
pub fn combat_animation(animation: u16) -> bool {
    if animation < 0x2758 {
        if animation < 0x2756 {
            if animation < 0x271f {
                return false;
            }
            if animation > 0x2724 && animation != 0x274d {
                return false;
            }
        }
        true
    } else {
        animation == 0x28a1 || animation == 11000
    }
}

fn reaction(result: u8) -> Option<u16> {
    if is_hit(result) {
        Some(ANIMATION_HIT)
    } else if is_deflected(result) {
        Some(ANIMATION_DEFLECT)
    } else if is_miss(result) {
        Some(ANIMATION_DODGE)
    } else {
        None
    }
}

/// The resolvers' common tail: the attack's delay is the pause, the attacker's round length
/// loses it, the target's reaction animation is chosen, and - the target not debilitated, the
/// pause fitting the target's round or a
/// forced attack, and the attacker's round engaged - the target plays it and the
/// *target's* round length loses the pause. `ranged` is the ranged tail's: when nothing landed
/// the target without a lightsaber in hand, not in a combat animation and in an engaged round
/// dodges, else stands ready.
fn resolver_tail<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>, pause: i32, forced: u32, ranged: Option<u32>) -> Answer<()> {
    let Some(target) = target else { return Ok(()) };
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    let a = w.attack(r, get(w, r, RoundValue::CurrentAttack) as u8);
    put16(w, a, ATTACK_DELAY, pause as u32);
    if ranged.is_some() {
        put16(w, a, ATTACK_TRAVEL, 0);
    }
    decrement_round_length(w, c, pause, 0)?;
    let Some(victim) = w.object_creature(target)? else { return Ok(()) };
    let theirs = round_of(w, victim)?;
    let result = w.attack_get(a, AttackField::Result) as u8;
    let debilitated_now = debilitated(w, victim, true)?;
    w.round_set(r, RoundValue::DebilitatedAtResolve, debilitated_now as u32);
    match ranged {
        None => {
            if let Some(animation) = reaction(result) {
                put16(w, a, ATTACK_REACTION, animation as u32);
            }
        }
        Some(landed) => {
            let standing = landed == 0 && !crate::roll::lightsaber_in_hand(w, victim)? && !combat_animation(w.animation_kind(victim) as u16) && get(w, theirs, RoundValue::MasterFlag) != 0;
            put16(w, a, ATTACK_REACTION, if standing { ANIMATION_DODGE } else { ANIMATION_READY } as u32);
        }
    }
    if debilitated_now {
        put16(w, a, ATTACK_REACTION, ANIMATION_READY as u32);
        return Ok(());
    }
    let fits = duration_fits(w, theirs, own, pause, 0);
    let plays = match ranged {
        None => {
            if (!fits && forced == 0) || get(w, r, RoundValue::MasterFlag) == 0 {
                put16(w, a, ATTACK_REACTION, ANIMATION_READY as u32);
                false
            } else {
                true
            }
        }
        Some(_) => fits && get(w, r, RoundValue::MasterFlag) != 0,
    };
    if plays {
        put16(w, a, ATTACK_FIELD_14, pause as u32);
        put16(w, a, ATTACK_TRAVEL, 0);
        let animation = get8(w, a, ATTACK_REACTION) | (get8(w, a, ATTACK_REACTION + 1) << 8);
        w.set_animation(victim, animation as u16)?;
        decrement_round_length(w, victim, pause, 0)?;
    }
    Ok(())
}

/// : the melee resolver's tail.
pub fn melee_tail<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>, pause: i32, forced: u32) -> Answer<()> {
    resolver_tail(w, c, target, pause, forced, None)
}

/// : the ranged resolver's tail.
pub fn ranged_tail<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: Option<W::Object>, pause: i32, landed: u32) -> Answer<()> {
    resolver_tail(w, c, target, pause, 0, Some(landed))
}

pub fn note_forced<W: CombatWorld + ?Sized>(w: &mut W, a: W::Attack, forced: u32, forced_animation: u32) {
    if forced != 0 {
        put32(w, a, ATTACK_FORCED, 1);
        put32(w, a, ATTACK_FORCED_ANIMATION, forced_animation);
    }
}

// --- the creature's actions ----------------------------------------------------------------------

/// : the creature stops attacking - no orientation lock, the stand animation
/// combat mode off, the specials of the attacks from the current one cleared.
pub fn stop_attacking<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    w.lock_orientation(c, INVALID)?;
    w.set_animation(c, ANIMATION_STAND)?;
    w.set_combat_mode(c, 0)?;
    let r = round_of(w, c)?;
    let count = swings(w, r);
    let mut i = get(w, r, RoundValue::CurrentAttack) as i32;
    while i < count {
        let a = w.attack(r, i as u8);
        if w.attack_get(a, AttackField::Special) != 0 {
            w.attack_set(a, AttackField::Special, 0);
        }
        i += 1;
    }
    w.stop_attacking_extra(c)
}

/// The creature's action kinds CSWSCreature::ClearAction undoes for combat: the attack (0xc),
/// the casts (0xf, 0x2e) and the combat mode (0x32).
pub const ACTION_ATTACK: u16 = 0xc;
pub const ACTION_CAST: u16 = 0xf;
pub const ACTION_ITEM_CAST: u16 = 0x2e;
pub const ACTION_COMBAT_MODE: u16 = 0x32;
/// The round's spell actions (kind 2, CSWSCombatRound::RemoveSpellAction's).
const ROUND_SPELL_ACTION: u8 = 2;
const FIELD_1074: CreatureField = CreatureField(0x1074, 4);

pub fn clear_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, kind: u16, head: bool) -> Answer<()> {
    match kind {
        ACTION_ATTACK => {
            w.set_creature_field(c, creature_field::ATTACK_TARGET, INVALID);
            w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, INVALID);
            w.set_animation(c, ANIMATION_STAND)?;
        }
        ACTION_CAST | ACTION_ITEM_CAST => {
            w.set_creature_field(c, creature_field::SECOND_TARGET, INVALID);
            w.set_creature_field(c, creature_field::FIELD_56C, INVALID);
            let r = round_of(w, c)?;
            w.round_actions_remove_kind(r, ROUND_SPELL_ACTION)?;
            if kind == ACTION_CAST {
                w.set_creature_field(c, creature_field::FIELD_1068, 0);
            }
            w.set_animation(c, ANIMATION_STAND)?;
            if kind == ACTION_ITEM_CAST {
                w.set_creature_field(c, FIELD_1074, 0);
            }
        }
        ACTION_COMBAT_MODE => w.set_combat_mode(c, 0)?,
        _ => {}
    }
    if w.orientation_lock(c)? != INVALID {
        w.lock_orientation(c, INVALID)?;
    }
    if head {
        w.set_creature_field(c, OBJECT_FIELD_C0, 0);
        w.set_creature_field(c, OBJECT_FIELD_C4, 0);
    }
    Ok(())
}

pub fn forget_targets_when_idle<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) {
    for field in [creature_field::LAST_ATTACK_TARGET, creature_field::ATTACK_TARGET, creature_field::SECOND_TARGET, creature_field::FIELD_56C] {
        if w.creature_field(c, field) != INVALID {
            w.set_creature_field(c, field, INVALID);
        }
    }
}

const OBJECT_FIELD_C0: CreatureField = CreatureField(0xc0, 4);
const OBJECT_FIELD_C4: CreatureField = CreatureField(0xc4, 4);

/// : the creature turns to a new target: the action's target (when
/// given), the orientation lock, the last attack target when none, the queued attack
/// actions re-targeted, the attack flag set.
pub fn retarget<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32) -> Answer<()> {
    w.lock_orientation(c, target)?;
    w.set_creature_field(c, creature_field::FACING_OBJECT, target);
    w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, target);
    let r = round_of(w, c)?;
    w.round_actions_retarget(r, target)?;
    w.set_creature_field(c, creature_field::ATTACK_FLAG, 1);
    Ok(())
}

/// The battle cry BroadcastBattleCry sends: to the client of the server's player creature (its id), the
/// voice chat 1..5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleCry {
    pub player: u32,
    pub chat: u8,
}

/// BroadcastBattleCry's reach: heard within 30 m, `fld; fmul` of it stored as a float.
pub const BATTLE_CRY_RANGE: f32 = 30.0;

/// : (900.0), `fld` it, `fcompp` with dotProd's float
/// `test ah, 1; jne` past the cry: heard unless 900.0 is below the squared distance or they are
/// unordered.
pub fn battle_cry_heard(d2: f32) -> bool {
    let reach = BATTLE_CRY_RANGE * BATTLE_CRY_RANGE;
    d2 <= reach
}

/// : `rand % 5` (`cdq; idiv 5`, rand never negative) 0..3 the chats 1..4, else 5.
pub fn battle_cry_chat(draw: i32) -> u8 {
    match draw % 5 {
        0 => 1,
        1 => 2,
        2 => 3,
        3 => 4,
        _ => 5,
    }
}

/// The player's creature is looked up as a creature (CServerExoApp::GetCreatureByGameObjectID): the game's
/// player objects are creatures; any other object is Left.
pub fn battle_cry<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<Option<BattleCry>> {
    let area = w.area_of(c)?;
    if area == 0 {
        return Ok(None);
    }
    let player = w.server_player_creature_id()?;
    if player == INVALID {
        return Ok(None);
    }
    let listener = w.creature_by_object_id(player)?.need()?;
    if w.area_of(listener)? != area {
        return Ok(None);
    }
    // Vector::operator-=(&d, player + 0x94, this + 0x94), dotProd(d, d).
    let d = crate::heads::sub(w.object_position(w.creature_as_object(listener)), w.object_position(w.creature_as_object(c)));
    if !battle_cry_heard(crate::heads::dot(d, d)) {
        return Ok(None);
    }
    let chat = battle_cry_chat(rand(w)?);
    Ok(Some(BattleCry { player, chat }))
}

/// CSWSCreature::AddAttackActions, the queued path (p8 = 0: ActionAttack's): with p4 and
/// p6 the actions and attacks cleared; the attack action queued in the round; the action
/// manager (4) when not in combat; the combat action (0x3f) at the front when none is
/// queued. Answers 1.
pub fn add_attack_actions_queued<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, feat: u16, p4: u32, p6: u32) -> Answer<u32> {
    let r = round_of(w, c)?;
    if p4 != 0 && p6 != 0 {
        w.clear_all_actions(c, 1)?;
        w.round_actions_clear(r)?;
        w.clear_all_attacks(r)?;
    }
    add_attack_action(w, c, target, feat, p4, 1)?;
    if w.creature_field(c, creature_field::IN_COMBAT) == 0 {
        w.action_manager(c, 4)?;
    }
    if !w.has_combat_node(c)? {
        w.add_combat_node_front(c)?;
    }
    Ok(1)
}

#[allow(clippy::too_many_arguments)]
pub fn add_attack_actions<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, _feat: u16, p5: u32, p6: u32, p7: u32, params: AttackActionParams) -> Answer<u32> {
    let own = w.creature_id(c);
    let ai_state = w.creature_field(c, CreatureField(0xff5, 1)) as u8;
    let attacking_state = AI_STATE_ATTACKING.contains(&ai_state);
    if w.creature_field(c, CreatureField(0xec, 4)) == 0 && !attacking_state {
        return Ok(0);
    }
    if let Some(entry) = w.visible_entry(c, target)?
        && w.visible_flags(entry)? >> 2 & 3 == 1
    {
        return Ok(0);
    }
    if target != INVALID
        && let Some((_, Some(_))) = object_and_creature(w, target)?
        && w.ai_state_reputation(c, target)? == 1
        && !attacking_state
    {
        w.send_feedback(c, 0xbb, None);
        return Ok(0);
    }
    if p6 != 0 {
        w.clear_all_actions(c, 1)?;
    }
    if target != INVALID {
        w.queue_attack_action(c, p7 != 0, params)?;
        if let Some(victim) = w.creature_by_object_id(target)?
            && (w.dying(victim) == 1 || w.party_is_leader(target)?)
        {
            w.set_creature_field(victim, creature_field::ATTACKER_WHEN_DOWN, own);
        }
        w.set_combat_state(c, own)?;
        if w.creature_by_object_id(target)?.is_some() {
            let not_party = (w.party_member(c) == 0) as u32;
            w.set_creature_field(c, creature_field::NOT_PARTY, not_party);
        }
        if w.creature_field(c, creature_field::IN_COMBAT) == 0 && w.dying(c) == 1 {
            if rand(w)? & 3 < 3 {
                w.broadcast_battle_cry(c)?;
            }
        } else if w.party_member(c) == 1 && rand(w)? % 10 == 0 {
            w.broadcast_battle_cry(c)?;
        }
        if w.creature_field(c, creature_field::LAST_ATTACK_TARGET) == INVALID {
            w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, target);
        }
        w.set_creature_field(c, creature_field::ATTACK_FLAG, p5);
    }
    if let Some(door) = w.door_by_id(target)?
        && w.object_plot(door) == 1
    {
        w.add_event(0, 0, own, target, AI_EVENT_SCRIPT, EventData::ScriptEvent(SCRIPT_EVENT_ATTACKED))?;
    }
    if w.placeable_by_id(target)?.is_some()
        && let Some(o) = w.object_by_id(target)?
        && w.object_plot(o) == 1
    {
        w.add_event(0, 0, own, target, AI_EVENT_SCRIPT, EventData::ScriptEvent(SCRIPT_EVENT_ATTACKED))?;
    }
    Ok(1)
}

/// CSWSCreature::AIActionCombat's attack case (the 0x3f action at the queue's head): paused
/// or with the game paused, 1. The round's first due action, when none has started this
/// round, is taken (its kind kept and; the activity set unless it is a
/// 10 or 0xd or a spell of a kept kind): an attack (1 or 0xb) becomes the creature's attack
/// action through AddAttackActions, answering 4. Nothing due: 2 when the round is inactive
/// else 1. Other kinds (3, 6, 7, 9, 10: a pause, an equip, an unequip, a cast, a
/// re-target) are Left.
pub fn combat_action<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<u32> {
    let r = round_of(w, c)?;
    if get(w, r, RoundValue::Paused) != 0 || w.paused()? {
        return Ok(1);
    }
    let head = w.round_action_head(r)?;
    if head.is_none() || get(w, r, RoundValue::AttacksStarted) as i32 > 0 {
        if get(w, r, RoundValue::Active) == 0 {
            return Ok(2);
        }
        return Ok(1);
    }
    let Some(head) = head else { return Ok(1) };
    w.round_action_pop(r)?;
    w.round_set(r, RoundValue::ActionKind, head.kind as u32);
    w.round_set(r, RoundValue::ByteB24, head.kind as u32);
    if head.kind != 10 && head.kind != 0xd && !KEEP_ACTIVITY_SPELLS.contains(&head.spell) {
        w.set_activity(c, 1)?;
    }
    match head.kind {
        1 | 0xb => {
            let mut params = AttackActionParams { target: head.target, kind: head.kind as u32, animation: head.animation as u32, duration: head.duration, flag: head.flag_c, special: head.feat as u16, forced_result: 4, ..AttackActionParams::default() };
            let feat = head.feat as u16;
            let (feat, special) = match head.extra {
                None => (feat, feat),
                Some(extra) => {
                    params.forced = 1;
                    params.forced_a = extra[0];
                    params.forced_result = extra[1];
                    params.forced_b = extra[2];
                    (0, 0)
                }
            };
            params.special = special;
            // AddAttackActions(target, feat, 0, 0, 0, 1, 1,...) at and : p5 0, p6 0 (no
            // ClearAllActions), p7 1 (AddActionToFront), p8 1 (the attack path).
            add_attack_actions(w, c, head.target, feat, 0, 0, 1, params)?;
            Ok(4)
        }
        _ => Err(Left),
    }
}

/// AIActionCombat with the cast's case (9) as well: over a world that can cast
/// (`cast::Casts`), the round's spell action becomes the cast's nodes.
pub fn combat_action_with_casts<W: crate::cast::CastWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<u32> {
    let r = round_of(w, c)?;
    if get(w, r, RoundValue::Paused) == 0
        && !w.paused()?
        && get(w, r, RoundValue::AttacksStarted) as i32 <= 0
        && let Some(head) = w.round_action_head(r)?
        && head.kind == crate::cast::ROUND_SPELL
    {
        let Some(params) = head.cast else { return Err(Left) };
        w.round_action_pop(r)?;
        w.round_set(r, RoundValue::ActionKind, head.kind as u32);
        w.round_set(r, RoundValue::ByteB24, head.kind as u32);
        if !KEEP_ACTIVITY_SPELLS.contains(&head.spell) {
            w.set_activity(c, 1)?;
        }
        return crate::cast::combat_action_cast(w, c, &params);
    }
    combat_action(w, c)
}

/// CSWSCreature::CreateNewAttackActions(target gone, spell round, previous target): the
/// player's next attack. The engaged target (or the previous one in a spell round) is kept
/// when it is a living creature the player is hostile to (reputation at most 10); a target
/// gone, or one that is the player, or no target with actions queued, asks the AI for a new
/// one (within the maximum attack range plus two; first excluding the target just lost) and
/// turns to it, or stops attacking. Then the attack action (a re-target action when the
/// round's last action was a 0xd).
pub fn create_new_attack_actions<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target_gone: u32, spell_round: u32, previous: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    let mut target = if spell_round == 0 { get(w, r, RoundValue::EngagedTarget) } else { w.creature_field(c, creature_field::SECOND_TARGET) };
    let mut gone = target_gone;
    let mut add_action = false;
    let mut new_target = false;
    let queue_empty = w.round_action_first(r)?.is_none();
    if target == INVALID || !queue_empty {
        if target == INVALID && queue_empty {
            gone = 1;
        }
    } else {
        add_action = true;
        match object_and_creature(w, target)? {
            None => {
                w.round_set(r, RoundValue::EngagedTarget, INVALID);
                add_action = false;
            }
            Some((_, None)) => {}
            Some((_, Some(victim))) => {
                if !dead(w, victim)? && !down(w, victim)? && !dead(w, c)? && !down(w, c)? {
                    if w.reputation(c, target)? < 0xb {
                        if spell_round != 0 {
                            // : after a spell round against a hostile target
                            // only auto-queue a follow-up basic attack if the target is within
                            // = `MaxAttackRange(victim, 0, 1) + 2.0`.
                            let d = crate::heads::sub(
                                w.object_position(w.creature_as_object(victim)),
                                w.object_position(w.creature_as_object(c)),
                            );
                            let range = w.max_attack_range(c, target, 0, 1)? + 2.0;
                            if crate::heads::dot(d, d) > range * range {
                                add_action = false;
                            }
                        }
                    } else if target == own {
                        add_action = true;
                        new_target = true;
                    } else {
                        // Non-hostile ally (e.g. healing/buffing a companion): never queue an attack.
                        add_action = false;
                    }
                } else {
                    add_action = false;
                }
            }
        }
    }
    if gone != 0 {
        new_target = true;
        add_action = true;
    }
    if new_target {
        let mut found = INVALID;
        if w.creature_by_object_id(previous)?.is_some() {
            let range = w.max_attack_range(c, own, 0, 1)? + 2.0;
            found = w.find_new_target(c, range, previous, own)?;
        }
        if found == INVALID {
            let range = w.max_attack_range(c, own, 0, 1)? + 2.0;
            found = w.find_new_target(c, range, own, INVALID)?;
        }
        if found == INVALID {
            stop_attacking(w, c)?;
            add_action = false;
        } else if let Some((_, Some(_))) = object_and_creature(w, found)? {
            retarget(w, c, found)?;
            target = found;
            w.client_set_last_target(found)?;
        } else {
            stop_attacking(w, c)?;
            add_action = false;
        }
    }
    if add_action && queue_empty {
        if get(w, r, RoundValue::ActionKind) == 0xd {
            let action = RoundActionData { kind: 0xd, animation: ANIMATION_READY, duration: w.round_duration_base().wrapping_add(ROUND_LENGTH), target, ..RoundActionData::default() };
            w.round_action_push(r, action)?;
        } else {
            add_attack_action(w, c, target, 0, 0, 1)?;
            if w.creature_field(c, creature_field::FIELD_554) == target {
                w.set_creature_field(c, creature_field::FIELD_554, INVALID);
            }
        }
    }
    Ok(())
}

/// What the attack action's combat tail answers: the action's result (1 continue, 2 done).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackStart {
    pub result: u32,
}

/// AIActionPhysicalAttacks from ResolveEngagedState on (the attacker in range with a line of
/// sight): with the game paused or the round paused, 1; the engaged/master states resolved
/// and the round started (a choreographed animation 0x277d for a creature target when
/// engaged, else the attack animation); an inactive round answers 1; the special attack set
/// in the current attack (a feat attack, or a throw, with a right-hand weapon, or feat 0xcf
/// or Whirlwind unarmed - unless the creature's says no); the animation, the last
/// attack target, the pause (by the creature, for the duration; a master's slave paused
/// too), the attacks started; a next target replaces the target; the orientation
/// lock; then ResolveAttack for a target within the maximum range (or a turret). Answers 2.
#[allow(clippy::too_many_arguments)]
pub fn attack_action_tail<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, params: &AttackActionParams, target_is_creature: bool, in_range: bool, is_turret: bool, lightsaber_throw: u32) -> Answer<AttackStart> {
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    let mut target = params.target;
    if w.paused()? || get(w, r, RoundValue::Paused) != 0 {
        return Ok(AttackStart { result: 1 });
    }
    let engaged = resolve_engaged_state(w, c, target)?;
    let master = resolve_master_state(w, c, target, engaged)?;
    let mut animation = params.animation as u16;
    if engaged == 0 {
        animation = ANIMATION_ATTACK;
        start_combat_round(w, c, target, 0, master as u32, params.special, params.forced)?;
    } else {
        if target_is_creature {
            animation = crate::animation::KIND_CHOREOGRAPHED;
        }
        if master {
            start_combat_round(w, c, target, engaged, 1, params.special, params.forced)?;
            if let Some(victim) = w.creature_by_object_id(target)? {
                start_combat_round(w, victim, own, engaged, 0, 0, params.forced)?;
                w.set_creature_field(victim, creature_field::NOT_PARTY, 1);
            }
        }
    }
    if get(w, r, RoundValue::Active) == 0 {
        return Ok(AttackStart { result: 1 });
    }
    let a = w.attack(r, get(w, r, RoundValue::CurrentAttack) as u8);
    if (params.kind == 0xb || lightsaber_throw != 0) && w.creature_field(c, creature_field::NO_SPECIAL) as u16 == 0 {
        let stats = w.creature_stats(c).need()?;
        if held(w, c, SLOT_RIGHT)?.is_none() {
            if (params.kind == 0xb && params.special == 0xdc) || (tsl_rules::stats::has_feat(w, stats, 0xcf) && params.kind == 0xb && lightsaber_throw == 0) {
                w.attack_set(a, AttackField::Special, params.special as u32);
            }
        } else {
            w.attack_set(a, AttackField::Special, params.special as u32);
        }
    }
    w.set_animation(c, animation)?;
    w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, target);
    set_paused(w, r, 1, own);
    set_pause_timer(w, r, params.duration, 0);
    let started = get(w, r, RoundValue::AttacksStarted);
    w.round_set(r, RoundValue::AttacksStarted, started.wrapping_add(1));
    if engaged != 0 {
        if !master {
            if let Some(victim) = w.creature_by_object_id(target)? {
                let theirs = round_of(w, victim)?;
                let slave = get(w, theirs, RoundValue::Slave);
                set_paused(w, theirs, 1, slave);
                set_pause_timer(w, theirs, params.duration, 0);
            }
        } else if let Some(slave) = w.creature_by_object_id(get(w, r, RoundValue::Slave))? {
            let theirs = round_of(w, slave)?;
            let m = get(w, theirs, RoundValue::Master);
            set_paused(w, theirs, 1, m);
            set_pause_timer(w, theirs, params.duration, 1);
        }
    }
    let next = get(w, r, RoundValue::NextTarget);
    if next != INVALID {
        retarget(w, c, next)?;
        w.round_set(r, RoundValue::NextTarget, INVALID);
        target = next;
    }
    w.lock_orientation(c, target)?;
    if in_range || is_turret {
        crate::attack::resolve_attack(w, c, target, params.flag, params.duration, params.forced, params.forced_a, params.forced_result, params.forced_b)?;
    }
    Ok(AttackStart { result: 2 })
}

/// CSWSCombatRound::ResolveEngagedState(target): 1 when the target creature has no active
/// round and no last attack target, or its last or second target is this creature, or an
/// active round with no last target - except for the player's creature, where it is 0 with
/// neither target, or when its targets are others; 0 for a debilitated target or no creature.
pub fn resolve_engaged_state<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32) -> Answer<u32> {
    let own = w.creature_id(c);
    let Some((_, Some(victim))) = object_and_creature(w, target)? else { return Ok(0) };
    let theirs = round_of(w, victim)?;
    let last = w.creature_field(victim, creature_field::LAST_ATTACK_TARGET);
    let second = w.creature_field(victim, creature_field::SECOND_TARGET);
    let active = get(w, theirs, RoundValue::Active) != 0;
    let mut engaged = 0u32;
    if !active && last == INVALID {
        engaged = 1;
    }
    if last == own || second == own {
        engaged = 1;
    }
    if active && last == INVALID {
        engaged = 1;
    }
    if w.player_character_id()? == target {
        if last == INVALID && second == INVALID {
            engaged = 0;
        }
        // : a last target that is someone else is no pair either (the standalone flow
        // had no else here).
        if last == INVALID || last == own {
            if second == INVALID || second == own {
                let third = w.creature_field(victim, creature_field::FIELD_554);
                if third != INVALID && third != own {
                    engaged = 0;
                }
            } else {
                engaged = 0;
            }
        } else {
            engaged = 0;
        }
    }
    // A debilitated target isn't engaged (IsDebilitated(1) on the target).
    if debilitated(w, victim, true)? {
        engaged = 0;
    }
    Ok(engaged)
}

/// CSWSCombatRound::ResolveMasterState(target, engaged): when engaged, this creature is the
/// master when the target creature has no last attack target, or has this one and no slave
/// flag; a party member always is.
pub fn resolve_master_state<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, engaged: u32) -> Answer<bool> {
    let own = w.creature_id(c);
    if engaged == 0 {
        return Ok(false);
    }
    let Some((_, Some(victim))) = object_and_creature(w, target)? else { return Ok(false) };
    let theirs = round_of(w, victim)?;
    let last = w.creature_field(victim, creature_field::LAST_ATTACK_TARGET);
    let mut master = last == INVALID;
    if last == own && get(w, theirs, RoundValue::SlaveFlag) == 0 {
        master = true;
    }
    if w.party_member(c) != 0 {
        master = true;
    }
    Ok(master)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battle_cry_is_heard_within_thirty_metres_and_picks_one_of_five() {
        assert_eq!(BATTLE_CRY_RANGE * BATTLE_CRY_RANGE, 900.0);
        assert!(battle_cry_heard(900.0));
        assert!(battle_cry_heard(0.0));
        assert!(!battle_cry_heard(f32::from_bits(900.0f32.to_bits() + 1)));
        assert!(!battle_cry_heard(f32::NAN));
        assert_eq!((0..10).map(battle_cry_chat).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 1, 2, 3, 4, 5]);
        assert_eq!(battle_cry_chat(0x16ac), 5);
        assert_eq!(battle_cry_chat(0x57aa), 3);
    }

    #[test]
    fn animation_classes_follow_the_tables() {
        assert!(animation_stationary(0x2711));
        assert!(!animation_stationary(0x2712));
        assert!(!animation_stationary(0x2795));
        assert!(combat_animation(0x271f) && combat_animation(0x2724) && combat_animation(0x274d));
        assert!(!combat_animation(0x2725) && !combat_animation(0x2711));
        assert!(combat_animation(0x2756) && combat_animation(0x2757) && !combat_animation(0x2758));
        assert!(combat_animation(0x28a1) && combat_animation(11000));
    }

    /// DecrementRoundLength scales the timer and the due times (fild/fidiv stored as a
    /// float, fild/fmul, _ftol); the standalone flow had set both to the length's remainder, which only
    /// agrees when they equal the length (the live arena's damage handler: a hit's pause on a
    /// round half run).
    #[test]
    fn decrement_round_length_scales_the_timer_and_the_due_times() {
        // 2000 of 3000 ms run, a 500 ms pause: 2/3 (a float) of the 2500 left.
        assert_eq!(rescaled_timer(2000, 3000, 2500), 1666);
        assert_eq!(rescaled_timer(3000, 3000, 2500), 2500);
        assert_eq!(rescaled_timer(0, 3000, 2500), 0);
        // A length of 0: the share is 1.0, and a negative remainder stays negative.
        assert_eq!(rescaled_timer(700, 0, -500), -500);
        assert_eq!(rescaled_timer(-300, -600, 900), 450);
        assert_eq!(rescaled(1000, 3000, 1499), 499);
        assert_eq!(rescaled(1500, 3000, 1499), 749);
        assert_eq!(rescaled(1500, 0, 1499), 0);
        assert_eq!(rescaled(1500, -10, 1499), 0);
        // The float share: 1/3 as a float is a little over a third.
        assert_eq!(rescaled(1, 3, 3_000_000), 1_000_000);
        assert_eq!(rescaled(1, 3, 30_000_000), 10_000_000);
    }

    #[test]
    fn entries_round_trip_their_words() {
        let mut e = vec![0u8; ENTRY_SIZE];
        entry_put32(&mut e, 0xc, 0x1234_5678);
        entry_put16(&mut e, 6, 0xabcd);
        assert_eq!(entry_get32(&e, 0xc), 0x1234_5678);
        assert_eq!(entry_get16(&e, 6), 0xabcd);
    }
}
