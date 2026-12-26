//! A handler is `(list handler, object, effect, loading game)` and answers 1 here: the
//! effect is not kept. The object and effect are Options: the game reads through a null one, so
//! None is Left.

use tsl_rules::{Answer, EffectGroup, Left, Need, stats};

use crate::creature_field::{DYING, LAST_DAMAGER, POISONED};
use crate::round::INVALID;
use crate::*;

/// The damage effect's type, the types the handlers look for, and the effect types they make.
const HEAL_FORCE_POINTS: i32 = 0x36;
const POISON: u16 = 35;
const SET_STATE: u16 = 8;
const ELEMENTAL_SHIELD: u16 = 0x3d;
const TEMPORARY_84: u16 = 0x54;
/// Duration type "temporary".
const TEMPORARY: u16 = 1;
/// The set-state effects (integer 0) a hit wakes: mind trick and droid scramble.
const MIND_TRICK: i32 = 0x12;
const DROID_SCRAMBLE: i32 = 0x13;
/// The creature's script slot for being damaged.
pub const SCRIPT_DAMAGED: u8 = 4;
/// Feedback messages: Force points healed, hit points healed.
const FEEDBACK_FORCE_HEALED: u16 = 0xe4;
const FEEDBACK_HEALED: u16 = 0x97;
/// The animations the damage handler starts or tests.
const ANIMATIONS_CASTING: [u32; 3] = [0x271f, 0x2720, 0x2af8];
const ANIMATIONS_READY: [u32; 2] = [10000, 0x2711];
const ANIMATION_CAST_BROKEN: u16 = 0x271e;
const ANIMATION_HIT_REACTION: u16 = 0x283e;
const ANIMATION_READY_HIT: u16 = 0x2727;
/// The physical damage types' bits.
const PHYSICAL: i32 = 0x4007;
/// The damage effect's integers.
mod int {
    pub const TOTAL: usize = 14;
    pub const DELAY: usize = 0x10;
    pub const FLAGS: usize = 0x11;
    pub const WORKED_OUT: usize = 0x13;
    pub const SHIELD_FLAG: usize = 0x14;
    pub const NO_MESSAGE: usize = 0x15;
}

/// CGameEffect::GetInteger on an effect (unchecked in the game: past the count is Left).
fn int_of<W: CombatWorld + ?Sized>(w: &W, e: W::Effect, i: usize) -> Answer<i32> {
    if i as i32 >= w.effect_int_count(e) {
        return Err(Left);
    }
    Ok(w.effect_int(e, i))
}

/// A creature that is a party member at 0 hit points or fewer (GetCurrentHitPoints(0) below 1):
/// the handlers leave it alone.
fn hurt_party_member<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    Ok(w.party_member(c) != 0 && w.current_hit_points(c)? < 1)
}

/// OnEffectApplied's dispatch for the handlers here (types 38 and 39, and the death effect's,
/// 19: `death::apply_death`): None for any other.
pub fn on_apply<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Option<Answer<u32>> {
    match w.effect_type(e?) {
        effect_type::DAMAGE => Some(apply_damage(w, o, e, loading)),
        effect_type::HEAL => Some(apply_heal(w, o, e)),
        effect_type::DEATH => Some(crate::death::apply_death(w, o, e, loading)),
        effect_type::LIGHTSABER_THROW => Some(apply_lightsaber_throw(w, o, e, loading)),
        _ => None,
    }
}

// --- a door's damage -------------------------------------------------------------------------------

/// The events the door/placeable branch queues: play an animation (9), signal a script event
/// (10), and destroy a broken placeable (11).
const EVENT_PLAY_ANIMATION: u32 = 9;
const EVENT_SIGNAL: u32 = 10;
const EVENT_DESTROY: u32 = 11;
/// The script event types for OnDamaged (4) and OnDeath (10).
const SCRIPT_EVENT_DAMAGED: u16 = 4;
const SCRIPT_EVENT_DEATH: u16 = 10;
/// Delay (ms) before a bashed placeable executes DESTROY_OBJECT (ClosePlaceable + SpawnBodyBag + Delete).
const PLACEABLE_DESTROY_DELAY_MS: u32 = 500;
/// The closed door's animation and the placeable's (0x2726, 0x275c: the ones the handler plays
/// back), the bashed-open placeable animation (0x275b), and the damaged recoil animation (0x271e).
const ANIMATION_DOOR_CLOSED: u32 = 0x2726;
const ANIMATION_PLACEABLE_OPEN: u32 = 0x275b;
const ANIMATION_PLACEABLE_CLOSED: u32 = 0x275c;
const ANIMATION_DAMAGED: u32 = 0x271e;

pub fn object_do_damage<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object, damage: i32) -> Answer<()> {
    if w.object_plot(o) != 0 {
        return Ok(());
    }
    let hp = (w.hit_points_alone(o)? as i32).wrapping_sub(damage);
    let hp = if w.min_one_hp(o) != 0 && hp < 1 { 1 } else { hp };
    w.set_hit_points_field(o, hp);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn damage_door<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object, creator: u32, total: i32, amounts: &[i32; 15], worked_out: i32, flags: i32) -> Answer<u32> {
    if !w.objects_modelled() {
        return Err(Left);
    }
    let id = w.object_id(o);
    let is_door = w.door_by_id(id)?.is_some();
    let is_placeable = !is_door && w.placeable_by_id(id)?.is_some();
    if !is_door && !is_placeable {
        return Err(Left);
    }
    // : the creator as a creature (CServerExoApp::GetCreatureByGameObjectID).
    let attacker = w.creature_by_object_id(creator)?;
    let mut total = total;
    let animation_before = if worked_out == 0 {
        let power = if flags & PHYSICAL == 0 { 6 } else { 0 };
        total = damage::damage_immunity(w, o, attacker, total, flags as u16, 0, 0)?;
        total = damage::damage_resistance(w, o, attacker, total, flags as u16, 0, 0, 0)?;
        if power != 6 {
            total = damage::damage_reduction(w, o, attacker, total, power as u8, 0, 0)?;
        }
        Some(w.object_animation(o)?)
    } else {
        None
    };
    // : the client's note when the creator is the client's player creature.
    if w.client_player_creature_id()? == client_id(creator) {
        w.client_note(client_id(id), 0, total);
    }
    object_do_damage(w, o, total)?;
    let dead = w.object_dead(o)?;
    // Non-lethal hit on a closed door/placeable: recoil into 0x271e and restore closed animation.
    // Skip restoring closed animation when the hit breaks the door/locker open so the open
    // transition plays cleanly without snapping back to closed.
    if !dead
        && let Some(animation) = animation_before
        && (animation == ANIMATION_DOOR_CLOSED || animation == ANIMATION_PLACEABLE_CLOSED)
    {
        w.add_event(0, 0, creator, id, EVENT_PLAY_ANIMATION, EventData::Value(animation))?;
        w.set_object_animation(o, ANIMATION_DAMAGED)?;
    }
    // : OnDamaged (a script event 4 from the creator, delta 0, with SetInteger(0, the damage) at ).
    w.add_script_event_integer(creator, id, EVENT_SIGNAL, SCRIPT_EVENT_DAMAGED, total)?;
    // : the combat message (the creator, the object, the effect's integers), and for a creature
    // attacker its combat state and the message.
    if let Some(a) = attacker {
        let mut message = Message::new(0).object(0, creator).object(1, id);
        for (i, &amount) in amounts.iter().enumerate() {
            message = message.int(i, amount as u32);
        }
        w.set_combat_state(a, INVALID)?;
        w.broadcast_combat(a, message, 0)?;
    }
    // : GetDead == 1:
    // - Door: set plot, unlock and open.
    // - Container placeable (`open_on_bash`): clamp HP to 0 (empty health bar), set plot, unlock
    //   and swing open (`0x275b`) in place without deleting into a Remains pouch.
    // - Other destructible placeables: fire OnDeath and schedule DESTROY_OBJECT.
    if dead {
        w.set_object_plot(o, 1)?;
        if is_door {
            w.door_unlock_open(o, creator)?;
        } else if w.placeable_opens_on_bash(o) {
            w.set_hit_points_field(o, 0);
            w.set_object_animation(o, ANIMATION_PLACEABLE_OPEN)?;
            w.placeable_bash_open(o, creator)?;
            w.add_event(0, 0, creator, id, EVENT_SIGNAL, EventData::ScriptEvent(SCRIPT_EVENT_DEATH))?;
        } else {
            w.add_event(0, 0, creator, id, EVENT_SIGNAL, EventData::ScriptEvent(SCRIPT_EVENT_DEATH))?;
            w.add_event(0, PLACEABLE_DESTROY_DELAY_MS, creator, id, EVENT_DESTROY, EventData::Value(0))?;
        }
        if let Some(a) = attacker {
            w.clear_all_actions(a, 1)?;
        }
    }
    Ok(1)
}

// --- heal -----------------------------------------------------------------------------------------

/// Type 39: integer 0 the amount, 1 the kind (0x36: Force points, else hit
/// points), 2 non-zero: no feedback. Never kept.
pub fn apply_heal<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let answer = heal_body(w, o, e);
    if answer.is_err() {
        w.left_at("heal");
    }
    answer
}

fn heal_body<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let e = e.need()?;
    let silent = int_of(w, e, 2)?;
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(1) };
    let mut amount = int_of(w, e, 0)?;
    if int_of(w, e, 1)? == HEAL_FORCE_POINTS {
        let Some(s) = w.creature_stats(c) else { return Ok(1) };
        // The current Force points as the game adds them: and the unsigned, as a short.
        let now = (w.force_points(s) as i32 + w.force_points_bonus(s) as i32) as i16 as i32;
        let max = tsl_rules::creature::max_force_points(w, c)? as i32;
        if now + amount > max {
            amount = max - now;
        }
        w.set_current_force_points(s, (now + amount) as i16)?;
        let id = w.creature_id(c);
        w.send_feedback(c, FEEDBACK_FORCE_HEALED, Some(Message::new(0).object(0, id).int(0, amount as u32)));
        return Ok(1);
    }
    if w.object_dead(o)? || hurt_party_member(w, c)? {
        return Ok(1);
    }
    let hp = w.hit_points_alone(o)? as i32;
    let max = w.object_max_hit_points(o)? as i32;
    if hp + amount > max {
        amount = max - hp;
    }
    let id = w.creature_id(c);
    let client = client_id(id);
    if w.client_tracks(client)? {
        w.client_note(client, 1, amount);
    }
    // Co-op: a guest's creature that is healed sees the number.
    w.guest_note(id, client, 1, amount);
    let hp = w.hit_points_alone(o)? as i32;
    hp::set_current_hit_points(w, o, hp + amount);
    if silent == 0 {
        let message = Message::new(0).object(0, id).int(0, amount as u32);
        w.send_feedback(c, FEEDBACK_HEALED, Some(message.clone()));
        let creator = w.effect_creator(e);
        if let Some(other) = w.creature_by_object_id(creator)?
            && other != c
        {
            w.send_feedback(other, FEEDBACK_HEALED, Some(message));
        }
    }
    // Every temporary type-84 effect on the creature goes (the walk starts over after each).
    let mut i = 0;
    while (i as i32) < w.effect_count(c) {
        let x = w.effect(c, i);
        let kind = w.effect_type(x);
        if kind > TEMPORARY_84 {
            break;
        }
        if kind == TEMPORARY_84 && w.effect_subtype(x)? & 7 == TEMPORARY {
            let effect_id = w.effect_id(x);
            w.remove_effect_by_id(o, effect_id)?;
            i = 0;
        } else {
            i += 1;
        }
    }
    Ok(1)
}

// --- damage ---------------------------------------------------------------------------------------

/// Type 38 on a creature; never kept. See for the integers.
pub fn apply_damage<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
    let mut stage = "arguments";
    let answer = damage_stages(w, o, e, loading, &mut stage);
    if answer.is_err() {
        w.left_at(stage);
    }
    answer
}

/// The damage handler's body: `stage` names the step it is in, for the reason a call is left.
fn damage_stages<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32, stage: &mut &'static str) -> Answer<u32> {
    let (o, e) = (o.need()?, e.need()?);
    *stage = "creature and dead check";
    let creature = w.object_creature(o)?;
    let hurt = match creature {
        Some(c) => hurt_party_member(w, c)?,
        None => false,
    };
    if w.object_dead(o)? || hurt {
        return Ok(1);
    }
    *stage = "integers (count or plot)";
    let plot = w.object_plot(o);
    let mut amounts = [0i32; 15];
    for (i, amount) in amounts.iter_mut().enumerate() {
        *amount = int_of(w, e, i)?;
        if (plot != 0 || w.debug_fixed_damage()) && *amount > -1 {
            *amount = 0;
        }
    }
    let mut total = amounts[int::TOTAL];
    if total == 0 && plot == 0 {
        return Ok(1);
    }
    let delay = int_of(w, e, int::DELAY)?;
    let flags = int_of(w, e, int::FLAGS)?;
    let worked_out = int_of(w, e, int::WORKED_OUT)?;
    let shield_flag = int_of(w, e, int::SHIELD_FLAG)?;
    let no_message = if w.effect_int_count(e) > int::NO_MESSAGE as i32 { int_of(w, e, int::NO_MESSAGE)? } else { 0 };
    // The debug string of the combat log rides along in the messages: not modelled.
    *stage = "debug log or creature";
    if w.combat_debug_log() {
        return Err(Left);
    }
    let creator = w.effect_creator(e);
    // A door or a placeable (AsSWSCreature null) takes its own path: a door's is standalone
    // (`damage_door`), where the world holds doors; a placeable's is not.
    let Some(c) = creature else {
        *stage = "a door's damage";
        return damage_door(w, o, creator, total, &amounts, worked_out, flags);
    };
    *stage = "attacker lookup";
    let creator_object = w.object_by_id(creator)?;
    let attacker = match creator_object {
        Some(x) => w.object_creature(x)?,
        None => None,
    };
    *stage = "immunity, resistance, reduction";
    if worked_out == 0 {
        let power = if flags & PHYSICAL == 0 { 6 } else { 0 };
        total = damage::damage_immunity(w, o, attacker, total, flags as u16, 0, 0)?;
        total = damage::damage_resistance(w, o, attacker, total, flags as u16, 0, 0, 0)?;
        if power != 6 {
            total = damage::damage_reduction(w, o, attacker, total, power as u8, 0, 0)?;
        }
        for amount in amounts.iter_mut() {
            if *amount > -1 {
                *amount = total;
            }
        }
    }
    *stage = "poison, last hostile actor";
    w.set_creature_field(c, LAST_DAMAGER, creator);
    // The poison's own damage (a type-35 effect with this effect's id on it) leaves the last
    // hostile actor alone.
    let mut own = false;
    if w.creature_field(c, POISONED) != 0 {
        let id = w.effect_id(e);
        for i in 0..w.effect_count(c) as usize {
            let x = w.effect(c, i);
            if w.effect_type(x) == POISON && w.effect_id(x) == id {
                own = true;
                break;
            }
        }
    }
    if !own {
        set_last_hostile_actor(w, c, creator, 0)?;
    }
    *stage = "last damage";
    for (i, &amount) in amounts.iter().enumerate() {
        w.set_last_damage(c, i, amount)?;
    }
    *stage = "damage shields";
    if shield_flag == 0 && worked_out != 0 {
        damage_shields(w, c, attacker)?;
    }
    // A total below 1 skips the hit points, the concentration check and the reaction.
    if total >= 1 {
        *stage = "mind effects";
        remove_mind_effects(w, c, o)?;
        let from_player = w.client_player_creature_id()? == client_id(creator);
        if from_player {
            w.client_note(client_id(w.creature_id(c)), 0, total);
        }
        // Co-op: a guest's creature that dealt the damage sees the number over the target (a
        // creature hurting itself sees the one `hp` gives).
        if creator != w.creature_id(c) {
            w.guest_note(creator, client_id(w.creature_id(c)), 0, total);
        }
        *stage = "hit points";
        hp::apply_damage_to_hit_points(w, c, total, from_player as u32)?;
        *stage = "concentration";
        if ANIMATIONS_CASTING.contains(&w.animation_dword(c)) {
            concentration(w, c, total, loading)?;
        }
        *stage = "hit reaction";
        if worked_out == 0 && !stats::debilitated(w, c, true)? {
            if amounts[7] < 1 && amounts[9] < 1 {
                w.set_animation(c, ANIMATION_HIT_REACTION)?;
            } else if ANIMATIONS_READY.contains(&w.animation_dword(c)) {
                let r = round::round_of(w, c)?;
                if w.round_get(r, RoundValue::Paused) == 0 {
                    round::set_paused(w, r, 1, creator);
                    round::set_pause_timer(w, r, delay, 0);
                    round::decrement_round_length(w, c, delay, 0)?;
                }
                w.set_animation(c, ANIMATION_READY_HIT)?;
            }
        }
    }
    *stage = "damaged script";
    if w.creature_field(c, DYING) == 0 && !w.dead(c)? && !hurt_party_member(w, c)? {
        let id = w.creature_id(c);
        if !w.party_is_leader(id)? {
            w.run_script(c, SCRIPT_DAMAGED)?;
        }
    }
    *stage = "combat message";
    if no_message == 0 {
        let id = w.creature_id(c);
        match creator_object {
            None => {
                let mut message = Message::new(0).object(0, id);
                for (i, &amount) in amounts.iter().enumerate() {
                    message = message.int(i, amount as u32);
                }
                w.broadcast_combat(c, message, 1)?;
            }
            Some(_) => {
                let mut message = Message::new(0).object(0, creator).object(1, id);
                for (i, &amount) in amounts.iter().enumerate() {
                    message = message.int(i, amount as u32);
                }
                w.broadcast_combat(c, message.clone(), 0)?;
                if let Some(a) = attacker {
                    let (mine, theirs) = (stats_faction(w, c)?, stats_faction(w, a)?);
                    if mine != theirs {
                        w.broadcast_combat(a, message, 0)?;
                    }
                }
            }
        }
    }
    *stage = "death effect";
    if w.dead(c)? || hurt_party_member(w, c)? {
        // The death effect: integer 0 is 1 for a creator that is a creature whose current
        // attack isn't ranged.
        let mut death = NewEffect::new(effect_type::DEATH, creator);
        if let Some(a) = attacker
            && let Some(r) = w.combat_round(a)
        {
            let at = w.round_field(r, tsl_rules::RoundField::CurrentAttack) as u8;
            let attack = w.attack(r, at);
            if w.attack_ranged(attack) == 0 {
                death = death.int(0, 1);
            }
        }
        death = death.int(1, 1);
        w.apply_new_effect(c, death, loading, 0)?;
    }
    Ok(1)
}

/// The stats' (the faction the combat message is sent for).
fn stats_faction<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<u32> {
    w.stats_faction(w.creature_stats(c).need()?)
}

/// on a creature: the set-state effects that are a mind trick or a droid scramble
/// (type 8, integer 0 = 0x12 or 0x13) are removed by id; the walk goes on past a removal.
fn remove_mind_effects<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, o: W::Object) -> Answer<()> {
    let mut i = 0;
    while (i as i32) < w.effect_count(c) {
        let x = w.effect(c, i);
        let kind = w.effect_type(x);
        if kind > SET_STATE {
            break;
        }
        if kind == SET_STATE {
            let first = int_of(w, x, 0)?;
            if first == MIND_TRICK || first == DROID_SCRAMBLE {
                let id = w.effect_id(x);
                w.remove_effect_by_id(o, id)?;
            }
        }
        i += 1;
    }
    Ok(())
}

/// The concentration check of a creature damaged mid-cast: RollDice(1, 20) against the damage
/// + 10 + the caster level (at least 1); a failure breaks the cast.
fn concentration<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, total: i32, loading: u32) -> Answer<()> {
    let Some(level) = w.concentration_level(c)? else { return Ok(()) };
    let roll = roll_dice(w, 1, 20)? as i32;
    w.find_new_target(c, 4.0, INVALID_OBJECT, INVALID_OBJECT)?;
    let dc = (total + 10 + (level & 0xff)).max(1);
    if roll < dc {
        w.drop_action_node(c)?;
        w.set_animation(c, ANIMATION_CAST_BROKEN)?;
        w.cancel_cast(c)?;
        let id = w.creature_id(c);
        let visual = NewEffect::new(effect_type::VISUAL, id).int(0, 0);
        w.apply_new_effect(c, visual, loading, 0)?;
    }
    Ok(())
}

/// ((creature, attacker)): each elemental shield (type 0x3d) on the creature
/// reflects damage at the attacker - a damage effect (21 integers: the shield's amount in the
/// slot of its damage type, -1 elsewhere, integer 16 = 1000) and a visual (instant, integer 0 =
/// 0), applied to the attacker with the shield's owner as creator.
fn damage_shields<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, attacker: Option<W::Creature>) -> Answer<()> {
    let Some(attacker) = attacker else { return Ok(()) };
    let s = w.creature_stats(c).need()?;
    let owner = w.creature_id(c);
    let mut i = w.first_effect(s, EffectGroup::ElementalShield) as usize;
    while (i as i32) < w.effect_count(c) {
        let x = w.effect(c, i);
        let kind = w.effect_type(x);
        if kind > ELEMENTAL_SHIELD {
            break;
        }
        if kind == ELEMENTAL_SHIELD {
            let flat = int_of(w, x, 0)?;
            let mut row = int_of(w, x, 1)?;
            let damage_type = int_of(w, x, 2)?;
            if row > 5 {
                // The damage cost table's NumDice and Die for the row (a cell that isn't there
                // leaves the game's locals unset: Left).
                let (dice, _) = w.int_entry(Table::DamageCost, row, c"NumDice")?;
                let (sides, _) = w.int_entry(Table::DamageCost, row, c"Die")?;
                let roll = roll_dice(w, dice.need()? as u8, sides.need()? as u8)?;
                row = roll as i32;
            }
            let amount = flat.wrapping_add(row);
            let slot = data::damage_slot(w, damage_type)?;
            let mut damage = NewEffect::new(effect_type::DAMAGE, owner);
            damage.integers = 0x15;
            for k in 0..14 {
                damage = damage.int(k, if k as i32 == slot { amount } else { -1 });
            }
            damage = damage.int(int::TOTAL as u32, amount).int(int::DELAY as u32, 1000).int(int::FLAGS as u32, damage_type);
            w.apply_new_effect(attacker, damage, 0, 0)?;
            let visual = NewEffect::new(effect_type::VISUAL, owner).int(0, 0);
            w.apply_new_effect(attacker, visual, 0, 0)?;
        }
        i += 1;
    }
    Ok(())
}

/// The creature field CSWSObject::SetLastHostileActor writes.
const LAST_HOSTILE: CreatureField = CreatureField(0x17c, 4);
const TYPE_CREATURE: u8 = 5;
const TYPE_AREA_OF_EFFECT: u8 = 0xb;

/// CSWSObject::SetLastHostileActor(actor, direct) on a creature: `direct` 1 stores
/// the actor. Else a plot object forgets it; an actor that isn't found changes nothing; an area
/// of effect stands for its creator, and a creature other than the object itself for itself
/// the actor must be a creature that isn't dead or a hurt party member, and not of the object's
/// faction while the object is a creature in an area; anything else stores OBJECT_INVALID.
pub fn set_last_hostile_actor<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, actor: u32, direct: u32) -> Answer<()> {
    let o = w.creature_as_object(c);
    if direct == 1 {
        w.set_creature_field(c, LAST_HOSTILE, actor);
        return Ok(());
    }
    if w.object_plot(o) == 1 {
        w.set_creature_field(c, LAST_HOSTILE, INVALID_OBJECT);
        return Ok(());
    }
    let Some(found) = w.object_by_id(actor)? else { return Ok(()) };
    let mut resolved = None;
    match w.object_type_byte(found)? {
        TYPE_AREA_OF_EFFECT => {
            let creator = w.area_of_effect_creator(found)?;
            resolved = w.creature_by_object_id(creator)?;
        }
        TYPE_CREATURE if w.object_id(found) != w.creature_id(c) => resolved = w.object_creature(found)?,
        _ => {}
    }
    let Some(a) = resolved else {
        w.set_creature_field(c, LAST_HOSTILE, INVALID_OBJECT);
        return Ok(());
    };
    if !w.dead(a)? && !hurt_party_member(w, a)? {
        if w.area_of(c)? != 0 {
            let (theirs, mine) = (stats_faction(w, a)?, stats_faction(w, c)?);
            if theirs == mine {
                return Ok(());
            }
        }
        let id = w.creature_id(a);
        w.set_creature_field(c, LAST_HOSTILE, id);
        return Ok(());
    }
    w.set_creature_field(c, LAST_HOSTILE, INVALID_OBJECT);
    Ok(())
}

// --- lightsaber throw ---------------------------------------------------

/// Force powers (0xa2, 0xa3) checked before setting creature (`LIGHTSABER_THROW = 1`).
const THROW_SKIP_SPELLS: [i32; 2] = [0xa2, 0xa3];
/// Spell ids whose CastTime scales the lightsaber throw flight: 0x31 (Throw Lightsaber)
/// when effect integer 0 is 0, else 4 (Advanced Throw Lightsaber).
const SPELL_THROW_LIGHTSABER: i32 = 0x31;
const SPELL_ADVANCED_THROW_LIGHTSABER: i32 = 4;
/// AI event id 5.
const EVENT_APPLY_EFFECT: u32 = 5;
/// Visual effects queued per leg: 6000 (0x1770) flight beam, 6001 (0x1771) hit impact.
const VFX_LIGHTSABER_FLIGHT: i32 = 0x1770;
const VFX_LIGHTSABER_HIT: i32 = 0x1771;
/// Energy damage flag (0x1000 = 1 << 12) and its slot (0xc).
const DAMAGE_FLAG_ENERGY: u16 = 0x1000;
const DAMAGE_SLOT_ENERGY: u32 = 0xc;
const THROW_TIME_SCALE: f64 = 2000.0;
const THROW_LEVEL_HALF: f64 = 0.5;

/// - `next = if i <= 3 && ids[i]!= INVALID_OBJECT { i } else { 0 }`.
/// - When `objs[next]` is present, queue a temporary visual effect (`6000`, `int[2]=0`
/// `obj[0]=ids[i-1]`, `obj[1]=creature.id`) at `elapsed_ms` via `AddEventDeltaTime` (event 5)
/// compute `seg_ms = ftol((dist(from, to) as f64 / speed as f64) * 2000.0)`.
/// - When `next!= 0` (outbound hit leg), roll `ftol(GetLevel(0) as f64 * 0.5)d6`, run
/// `DoDamageResistance` (flags `0x1000`, simulate 0, feedback 0, notes 1) then
/// `DoDamageImmunity` (flags `0x1000`, simulate 0, feedback 0) on a creature target, and queue
/// at `elapsed_ms + seg_ms` a temporary damage effect (21 ints, 0..15 = -1, 0xc = dmg
/// 0xe = dmg, 0x10 = 0, 0x13 = 1, 0x14 = 1, creator `ids[0]`) followed by an instant hit
/// visual effect (`6001`, `int[2]=0`, `obj[0]=creature.id`).
/// - Advance `elapsed_ms = elapsed_ms.wrapping_add(seg_ms)`.
pub fn apply_lightsaber_throw<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, _loading: u32) -> Answer<u32> {
    let mut stage = "arguments";
    let answer = lightsaber_throw_stages(w, o, e, &mut stage);
    if answer.is_err() {
        w.left_at(stage);
    }
    answer
}

fn lightsaber_throw_stages<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, stage: &mut &'static str) -> Answer<u32> {
    let o = o.need()?;
    *stage = "creature";
    let Some(c) = w.object_creature(o)? else { return Ok(0) };
    let s = w.creature_stats(c).need()?;
    *stage = "skip spells";
    if !stats::has_spell(w, s, 0, THROW_SKIP_SPELLS[0], false)? && !stats::has_spell(w, s, 0, THROW_SKIP_SPELLS[1], false)? {
        w.set_creature_field(c, creature_field::LIGHTSABER_THROW, 1);
    }
    *stage = "right-hand item";
    let inv = w.inventory(c).need()?;
    if w.item_in_slot(inv, stats::SLOT_RIGHT)?.is_none() {
        return Ok(0);
    }
    *stage = "effect fields and spell";
    let e = e.need()?;
    if !w.floats_exact() {
        return Err(Left);
    }
    let ids = [w.object_id(o), w.effect_object_id(e, 0)?, w.effect_object_id(e, 1)?, w.effect_object_id(e, 2)?];
    let advanced = int_of(w, e, 0)?;
    let spell_id = if advanced != 0 { SPELL_ADVANCED_THROW_LIGHTSABER } else { SPELL_THROW_LIGHTSABER };
    let cast_time = w.spell_cast_time(spell_id)?;
    *stage = "target lookups";
    let mut objs: [Option<W::Object>; 4] = [None; 4];
    if ids[0] != INVALID_OBJECT {
        for k in 0..4 {
            objs[k] = w.object_by_id(ids[k])?;
        }
    }
    *stage = "distance and speed";
    let leg_dist = |a: W::Object, b: W::Object| roll::magnitude(roll::difference(w.object_position(a), w.object_position(b)));
    let mut total_dist = 0.0f32;
    let mut return_dist = 0.0f32;
    if let Some(o1) = objs[1] {
        let o0 = objs[0].need()?;
        total_dist = (leg_dist(o0, o1) as f64 + total_dist as f64) as f32;
        return_dist = total_dist;
    }
    if let (Some(o1), Some(o2)) = (objs[1], objs[2]) {
        let o0 = objs[0].need()?;
        total_dist = (leg_dist(o1, o2) as f64 + total_dist as f64) as f32;
        return_dist = leg_dist(o0, o2);
    }
    if let (Some(o2), Some(o3)) = (objs[2], objs[3]) {
        let o0 = objs[0].need()?;
        total_dist = (leg_dist(o2, o3) as f64 + total_dist as f64) as f32;
        return_dist = leg_dist(o0, o3);
    }
    total_dist = (total_dist as f64 + return_dist as f64) as f32;
    let speed = ((total_dist as f64 / cast_time as f64) * THROW_TIME_SCALE) as f32;
    w.set_creature_field(c, creature_field::LIGHTSABER_THROW_SPEED, speed.to_bits());

    *stage = "flight legs";
    let caster_id = w.creature_id(c);
    let mut elapsed_ms: i32 = 0;
    for i in 1usize..=4 {
        let Some(from_obj) = objs[i - 1] else { break };
        let from_id = ids[i - 1];
        let next_idx = if i <= 3 && ids[i] != INVALID_OBJECT { i } else { 0 };
        let Some(to_obj) = objs[next_idx] else { continue };
        let to_id = ids[next_idx];

        let flight_vfx = NewEffect::new(effect_type::VISUAL, INVALID_OBJECT)
            .temporary(0.0)
            .int(0, VFX_LIGHTSABER_FLIGHT)
            .int(2, 0)
            .object(0, from_id)
            .object(1, caster_id);
        let seg_dist = roll::magnitude(roll::difference(w.object_position(from_obj), w.object_position(to_obj)));
        let seg_ms = tsl_rules::ftol((seg_dist as f64 / speed as f64) * THROW_TIME_SCALE);
        w.add_event(0, elapsed_ms as u32, from_id, to_id, EVENT_APPLY_EFFECT, EventData::Effect(flight_vfx))?;

        if next_idx != 0 {
            let level = stats::level(w, s, false)?;
            let dice = tsl_rules::ftol(level as f64 * THROW_LEVEL_HALF) as u8;
            let mut dmg = roll_dice(w, dice, 6)? as i32;
            if w.object_creature(to_obj)?.is_some() {
                dmg = damage::damage_resistance(w, to_obj, Some(c), dmg, DAMAGE_FLAG_ENERGY, 0, 0, 1)?;
                dmg = damage::damage_immunity(w, to_obj, Some(c), dmg, DAMAGE_FLAG_ENERGY, 0, 0)?;
            }
            let mut dmg_fx = NewEffect::new(effect_type::DAMAGE, ids[0]).temporary(0.0);
            dmg_fx.integers = 0x15;
            for k in 0..15u32 {
                dmg_fx = dmg_fx.int(k, -1);
            }
            dmg_fx = dmg_fx
                .int(DAMAGE_SLOT_ENERGY, dmg)
                .int(int::TOTAL as u32, dmg)
                .int(int::DELAY as u32, 0)
                .int(int::WORKED_OUT as u32, 1)
                .int(int::SHIELD_FLAG as u32, 1);

            let hit_vfx = NewEffect::new(effect_type::VISUAL, INVALID_OBJECT)
                .int(0, VFX_LIGHTSABER_HIT)
                .int(2, 0)
                .object(0, caster_id);

            let impact_ms = elapsed_ms.wrapping_add(seg_ms) as u32;
            w.add_event(0, impact_ms, from_id, to_id, EVENT_APPLY_EFFECT, EventData::Effect(dmg_fx))?;
            w.add_event(0, impact_ms, from_id, to_id, EVENT_APPLY_EFFECT, EventData::Effect(hit_vfx))?;
        }
        elapsed_ms = elapsed_ms.wrapping_add(seg_ms);
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tsl_rules::{Ability, AcPart, BaseItemField, ClassTable, FeatList, Note, RoundField, Save, SpellLike};

    #[derive(Clone, Debug)]
    struct MockObj {
        id: u32,
        is_creature: bool,
        is_pc: i32,
        abilities: [u8; 6],
        pos: [f32; 3],
        level: u8,
        known_spells: Vec<i32>,
        feats: Vec<u16>,
        has_right_item: bool,
        energy_immunity: i8,
        fields: HashMap<CreatureField, u32>,
    }

    impl MockObj {
        fn creature(id: u32, pos: [f32; 3], level: u8) -> Self {
            Self {
                id,
                is_creature: true,
                is_pc: 0,
                abilities: [10; 6],
                pos,
                level,
                known_spells: Vec::new(),
                feats: Vec::new(),
                has_right_item: true,
                energy_immunity: 0,
                fields: HashMap::new(),
            }
        }
    }

    #[derive(Clone, Debug)]
    struct MockEffect {
        kind: u16,
        ints: Vec<i32>,
        objs: [u32; 3],
    }

    type MockEvent = (u32, u32, u32, u32, u32, EventData<u32, u32>);

    struct MockWorld {
        objects: HashMap<u32, MockObj>,
        effect: MockEffect,
        cast_times: HashMap<i32, i32>,
        rand_seed: u32,
        events: Vec<MockEvent>,
        feedbacks: Vec<(u32, u16, Option<Message>)>,
        attack_notes: HashMap<(u16, u8), u32>,
    }

    impl MockWorld {
        fn new(caster: MockObj, targets: Vec<MockObj>, advanced: i32, obj_ids: [u32; 3]) -> Self {
            let mut objects = HashMap::new();
            objects.insert(caster.id, caster);
            for t in targets {
                objects.insert(t.id, t);
            }
            let mut cast_times = HashMap::new();
            cast_times.insert(SPELL_THROW_LIGHTSABER, 1000);
            cast_times.insert(SPELL_ADVANCED_THROW_LIGHTSABER, 1500);
            Self {
                objects,
                effect: MockEffect { kind: effect_type::LIGHTSABER_THROW, ints: vec![advanced], objs: obj_ids },
                cast_times,
                rand_seed: 0x1234_5678,
                events: Vec::new(),
                feedbacks: Vec::new(),
                attack_notes: HashMap::new(),
            }
        }
    }

    impl Handles for MockWorld {
        type Object = u32;
        type Creature = u32;
        type Stats = u32;
        type Item = u32;
        type Inventory = u32;
        type Property = u32;
        type BaseItem = u32;
        type Effect = u32;
        type Round = u32;
        type Attack = u32;
        type Class = u32;
        type Feat = u32;
        type Spell = u32;
        type LevelRecord = u32;
        type Visible = u32;
        type Placeable = u32;
    }

    impl tsl_rules::Tables for MockWorld {
        fn rules(&self) -> Answer<()> { Ok(()) }
        fn feat_count(&self) -> Answer<u16> { Ok(0) }
        fn feat_entry(&self, _: u16) -> u32 { 0 }
        fn feat_defined(&self, _: u32) -> bool { false }
        fn feat_uses_per_day(&self, _: u32) -> u8 { 0 }
        fn race_count(&self) -> Answer<u8> { Ok(1) }
        fn skill_count(&self) -> Answer<u8> { Ok(1) }
        fn class(&self, _: u8) -> Answer<Option<u32>> { Ok(None) }
        fn race_adjustment(&self, _: u16, _: Ability) -> Answer<i8> { Ok(0) }
        fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
        fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
        fn spell(&self, _: i32) -> Option<u32> { None }
        fn spell_force_cost(&self, _: u32) -> u8 { 0 }
        fn spell_side(&self, _: u32) -> i8 { 0 }
        fn spell_user_type(&self, _: u32) -> u8 { 0 }
        fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
        fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
        fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
        fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
        fn class_table_byte(&self, _: u32, _: ClassTable, _: u8) -> u8 { 0 }
        fn class_natural_ac(&self, _: u32, _: u8) -> Option<i8> { None }
        fn class_skill_count(&self, _: u32) -> u16 { 0 }
        fn class_skill(&self, _: u32, _: u16) -> u16 { 0 }
        fn class_skill_value(&self, _: u32, _: u16) -> u32 { 0 }
    }

    impl tsl_rules::CreatureStats for MockWorld {
        fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
        fn is_pc(&self, s: u32) -> i32 { self.objects[&s].is_pc }
        fn experience(&self, _: u32) -> u32 { 0 }
        fn class_count(&self, _: u32) -> u8 { 1 }
        fn slot_class(&self, _: u32, _: u8) -> u8 { 0 }
        fn slot_level(&self, s: u32, _: u8) -> u8 { self.objects[&s].level }
        fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
        fn known_count(&self, s: u32, slot: u8, kind: u8) -> u16 {
            if slot == 0 && kind == 0 { self.objects[&s].known_spells.len() as u16 } else { 0 }
        }
        fn known(&self, s: u32, _: u8, _: u8, i: u16) -> i32 { self.objects[&s].known_spells[i as usize] }
        fn race(&self, _: u32) -> u16 { 0 }
        fn ability_base(&self, s: u32, ability: Ability) -> u8 { self.objects[&s].abilities[ability.index() as usize] }
        fn ability_modifier(&self, _: u32, _: Ability) -> i8 { 0 }
        fn ac_part(&self, _: u32, _: AcPart) -> i8 { 0 }
        fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
        fn flat_damage_bonus(&self, _: u32) -> i8 { 0 }
        fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
        fn base_max_force_points(&self, _: u32) -> i16 { 0 }
        fn force_points(&self, _: u32) -> i16 { 0 }
        fn force_points_bonus(&self, _: u32) -> u16 { 0 }
        fn first_effect(&self, _: u32, _: EffectGroup) -> u16 { 0 }
        fn spell_like_count(&self, _: u32) -> Option<i32> { Some(0) }
        fn spell_like(&self, _: u32, _: usize) -> SpellLike { SpellLike { spell: 0, ready: 0, uses: 0 } }
        fn has_skill_ranks(&self, _: u32) -> bool { false }
        fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
        fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
        fn alignment(&self, _: u32) -> i16 { 50 }
        fn save_bonus(&self, _: u32, _: Save) -> i8 { 0 }
        fn feat_list_len(&self, s: u32, list: FeatList) -> i32 {
            if matches!(list, FeatList::Feats) { self.objects[&s].feats.len() as i32 } else { 0 }
        }
        fn feat_list_at(&self, s: u32, _: FeatList, i: usize) -> u16 { self.objects[&s].feats[i] }
        fn feat_use_count(&self, _: u32) -> i32 { 0 }
        fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
        fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
        fn level_record_count(&self, _: u32) -> i32 { 0 }
        fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
        fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
        fn level_record_force_points(&self, _: u32) -> u8 { 0 }
    }

    impl tsl_rules::Creatures for MockWorld {
        fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
        fn creature_id(&self, c: u32) -> u32 { c }
        fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
        fn position(&self, c: u32) -> [f32; 3] { self.objects[&c].pos }
        fn base_max_hit_points(&self, _: u32) -> i16 { 50 }
        fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
        fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn own_max_hit_points(&self, _: u32) -> bool { true }
        fn effect_count(&self, _: u32) -> i32 { 0 }
        fn effect(&self, _: u32, _: usize) -> u32 { 0 }
        fn multiplier_set(&self, _: u32) -> u8 { 0 }
        fn level_at_spawn(&self, _: u32) -> u8 { 1 }
        fn stance(&self, _: u32) -> u8 { 0 }
        fn size(&self, _: u32) -> i32 { 3 }
        fn attack_target(&self, _: u32) -> u32 { INVALID_OBJECT }
        fn attempted_attack_target(&self, _: u32) -> u32 { INVALID_OBJECT }
        fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
        fn held_state(&self, _: u32) -> u8 { 0 }
        fn visible_entry(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn visible_seen(&self, _: u32) -> bool { false }
        fn combat_round(&self, c: u32) -> Option<u32> { Some(c) }
        fn dying(&self, _: u32) -> i32 { 0 }
        fn state_flag(&self, _: u32) -> u8 { 0 }
        fn active_form(&self, _: u32) -> i32 { 0 }
        fn inventory(&self, c: u32) -> Option<u32> { Some(c) }
        fn party_member(&self, _: u32) -> i32 { 0 }
        fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
        fn conversation(&self, _: u32) -> u32 { INVALID_OBJECT }
        fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn object_creature(&self, o: u32) -> Answer<Option<u32>> {
            Ok(self.objects.get(&o).filter(|x| x.is_creature).map(|x| x.id))
        }
        fn effect_type(&self, _: u32) -> u16 { self.effect.kind }
        fn effect_creator(&self, _: u32) -> u32 { INVALID_OBJECT }
        fn effect_spell(&self, _: u32) -> i32 { -1 }
        fn effect_int(&self, _: u32, n: usize) -> i32 { self.effect.ints[n] }
    }

    impl tsl_rules::Items for MockWorld {
        fn item_in_slot(&self, inv: u32, slot: u32) -> Answer<Option<u32>> {
            Ok((slot == stats::SLOT_RIGHT && self.objects[&inv].has_right_item).then_some(0x500))
        }
        fn item_base(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn item_base_type(&self, _: u32) -> i32 { 8 }
        fn item_id(&self, i: u32) -> u32 { i }
        fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
        fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
        fn item_upgrades(&self, _: u32) -> u32 { 0 }
        fn property_count(&self, _: u32, _: u8) -> i32 { 0 }
        fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
        fn property_type(&self, _: u32) -> u16 { 0 }
        fn property_subtype(&self, _: u32) -> u16 { 0 }
        fn property_value(&self, _: u32) -> u16 { 0 }
        fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
        fn base_field(&self, _: u32, _: BaseItemField) -> u32 { 0 }
    }

    impl tsl_rules::CombatRounds for MockWorld {
        fn round_creature(&self, r: u32) -> Option<u32> { Some(r) }
        fn round_field(&self, _: u32, _: RoundField) -> u32 { 0 }
        fn attack(&self, _: u32, _: u8) -> u32 { 0 }
        fn attack_kind(&self, _: u32) -> u8 { 0 }
        fn attack_ranged(&self, _: u32) -> i32 { 0 }
        fn attack_special(&self, _: u32) -> u16 { 0 }
        fn note(&self, _: u32, _: Note) -> u8 { 0 }
        fn set_note(&mut self, _: u32, _: Note, _: u32) {}
        fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
    }

    impl tsl_rules::Server for MockWorld {
        fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> {
            Ok(self.objects.get(&id).filter(|o| o.is_creature).map(|o| o.id))
        }
        fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
        fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
        fn pc_level(&self) -> Answer<i32> { Ok(1) }
        fn played_npc(&self) -> Answer<i32> { Ok(-1) }
        fn party_count(&self) -> Answer<i32> { Ok(1) }
        fn party_member_npc(&self, _: usize) -> u32 { 0 }
        fn npc_available(&self, _: u32) -> u32 { 0 }
        fn npc_object(&self, _: u32) -> u32 { INVALID_OBJECT }
        fn client_party_count(&self) -> Answer<i32> { Ok(0) }
        fn client_party_id(&self, _: usize) -> u32 { INVALID_OBJECT }
        fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(Left) }
        fn max_level(&self) -> Answer<i32> { Ok(50) }
        fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
        fn combat_debug_log(&self) -> bool { false }
        fn skill_achievement_unlocked(&self) -> bool { false }
        fn rand_seed(&self) -> Answer<u32> { Ok(self.rand_seed) }
        fn set_rand_seed(&mut self, seed: u32) { self.rand_seed = seed; }
    }

    impl Attacks for MockWorld {
        fn attack_get(&self, _: u32, _: AttackField) -> u32 { 0 }
        fn attack_set(&mut self, _: u32, field: AttackField, value: u32) {
            if let AttackField::At(off, width) = field {
                self.attack_notes.insert((off, width), value);
            }
        }
    }

    impl Rounds for MockWorld {
        fn round_get(&self, _: u32, _: RoundValue) -> u32 { 0 }
        fn round_set(&mut self, _: u32, _: RoundValue, _: u32) {}
    }

    impl Objects for MockWorld {
        fn object_id(&self, o: u32) -> u32 { o }
        fn object_position(&self, o: u32) -> [f32; 3] { self.objects[&o].pos }
        fn object_plot(&self, _: u32) -> i32 { 0 }
        fn object_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
        fn creature_as_object(&self, c: u32) -> u32 { c }
        fn object_by_id(&self, id: u32) -> Answer<Option<u32>> { Ok(self.objects.contains_key(&id).then_some(id)) }
    }

    impl Lists for MockWorld {
        type Entry = u32;
        fn list_len(&self, _: u32, _: AttackList) -> i32 { 0 }
        fn list_entry(&self, _: u32, _: AttackList, _: usize) -> u32 { 0 }
        fn clear_list_entry(&mut self, _: u32, _: AttackList, _: usize) {}
        fn set_list_len(&mut self, _: u32, _: AttackList, _: i32) {}
    }

    impl Events for MockWorld {
        fn add_event(&mut self, days: u32, ms: u32, caller: u32, object: u32, kind: u32, data: EventData<u32, u32>) -> Answer<()> {
            self.events.push((days, ms, caller, object, kind, data));
            Ok(())
        }
        fn apply_effect(&mut self, _: u32, _: u32, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn feedback(&mut self, _: u32, _: Feedback, _: Option<u32>, _: Message) {}
        fn client_note(&mut self, _: u32, _: u8, _: i32) {}
        fn server_player_creature_id(&self) -> Answer<u32> { Ok(INVALID_OBJECT) }
        fn client_player_creature_id(&self) -> Answer<u32> { Ok(INVALID_OBJECT) }
        fn difficulty_multiplier(&self) -> Answer<Option<f32>> { Ok(None) }
    }

    impl Out for MockWorld {
        fn add_message(&mut self, _: u32, _: AttackList, _: Message) {}
        fn add_effect(&mut self, _: u32, _: AttackList, _: NewEffect) -> Answer<()> { Ok(()) }
        fn send_feedback(&mut self, c: u32, msg: u16, data: Option<Message>) {
            self.feedbacks.push((c, msg, data));
        }
        fn broadcast_save(&mut self, _: u32, _: Message) {}
    }

    impl TwoDas for MockWorld {
        fn int_entry(&self, _: Table, _: i32, _: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
        fn int_entry_labelled(&self, _: Table, _: &[u8], _: i32) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
        fn int_entry_labelled_named(&self, _: Table, _: &[u8], _: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
        fn string_entry_labelled(&self, _: Table, _: &[u8], _: &'static std::ffi::CStr) -> Answer<Vec<u8>> { Ok(Vec::new()) }
    }

    impl Settings for MockWorld {
        fn floats_exact(&self) -> bool { true }
        fn set_slot_global(&mut self, _: i32) {}
        fn debug_fixed_damage(&self) -> bool { false }
        fn in_game_gui_flag(&self) -> Answer<bool> { Ok(false) }
        fn forced_d20(&self) -> i32 { 0 }
        fn debug_damage_multiplier(&self) -> i32 { 1 }
    }

    impl Fields for MockWorld {
        fn creature_field(&self, c: u32, field: CreatureField) -> u32 { *self.objects[&c].fields.get(&field).unwrap_or(&0) }
        fn set_creature_field(&mut self, c: u32, field: CreatureField, value: u32) {
            self.objects.get_mut(&c).unwrap().fields.insert(field, value);
        }
        fn property_param1_value(&self, _: u32) -> u8 { 0 }
        fn stats_byte(&self, _: u32, _: u16) -> u8 { 0 }
        fn orientation(&self, _: u32) -> [f32; 3] { [1.0, 0.0, 0.0] }
        fn assured_hit(&self, _: u32) -> i32 { 0 }
        fn assured_deflection(&self, _: u32) -> (i32, i32) { (0, 0) }
        fn throwing_lightsaber(&self, c: u32) -> i32 { self.creature_field(c, creature_field::LIGHTSABER_THROW) as i32 }
        fn casting_spell(&self, _: u32) -> i32 { -1 }
        fn client_facing(&self, _: u32) -> Answer<Option<[f32; 3]>> { Ok(None) }
        fn effect_int_count(&self, _: u32) -> i32 { self.effect.ints.len() as i32 }
        fn set_effect_int(&mut self, _: u32, _: usize, _: i32) {}
        fn remove_effect_by_id(&mut self, _: u32, _: u64) -> Answer<()> { Ok(()) }
        fn effect_id(&self, _: u32) -> u64 { 1 }
        fn damage_immunity_by_flags(&self, o: u32, flags: u16) -> Answer<i8> {
            Ok(if flags == DAMAGE_FLAG_ENERGY { self.objects[&o].energy_immunity } else { 0 })
        }
        fn object_max_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
        fn hit_points_alone(&self, _: u32) -> Answer<i16> { Ok(50) }
        fn set_hit_points_field(&mut self, _: u32, _: i32) {}
        fn min_one_hp(&self, _: u32) -> u32 { 0 }
        fn bonus_hit_points(&self, _: u32) -> i16 { 0 }
        fn set_bonus_hit_points(&mut self, _: u32, _: i32) {}
        fn object_breakable(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn object_is_item(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn item_breaks_objects(&self, _: u32) -> u32 { 0 }
        fn is_player_creature(&self, _: u32) -> Answer<bool> { Ok(false) }
        fn temporary_hit_points_start(&self, _: u32) -> u16 { 0 }
        fn set_flat_damage_bonus(&mut self, _: u32, _: i8) {}
        fn set_last_special(&mut self, _: u32, _: u32) {}
        fn set_last_result_class(&mut self, _: u32, _: u32) {}
        fn last_result_class(&self, _: u32) -> i32 { 0 }
        fn animation_kind(&self, _: u32) -> u32 { 0 }
        fn strength_modifier(&self, _: u32) -> i8 { 0 }
        fn effect_object_id(&self, _: u32, index: usize) -> Answer<u32> { Ok(self.effect.objs[index]) }
        fn spell_cast_time(&self, spell: i32) -> Answer<i32> { self.cast_times.get(&spell).copied().need() }
    }

    impl History for MockWorld {
        fn history_len(&self, _: u32) -> i32 { 0 }
        fn history_first(&self, _: u32) -> Answer<Vec<u8>> { Err(Left) }
        fn history_push(&mut self, _: u32, _: &[u8]) -> Answer<()> { Ok(()) }
        fn history_pop_front(&mut self, _: u32) -> Answer<()> { Ok(()) }
    }

    impl Calls for MockWorld {
        fn on_hit_properties(&mut self, _: u32, _: u32, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn on_hit_visuals(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn voice_chat(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn ranged_delivery(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn attack_animation(&mut self, _: u32, _: u32, _: u32, _: u16, _: u32, _: u32) -> Answer<Vec<u8>> { Ok(Vec::new()) }
        fn weapon_discharge_row(&mut self, _: u32, _: u16) -> Answer<Vec<u8>> { Ok(Vec::new()) }
        fn apply_new_effect(&mut self, _: u32, _: NewEffect, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn immune_to_effect(&mut self, _: u32, _: u16, _: i32, _: u32) -> Answer<bool> { Ok(false) }
    }


    #[test]
    fn lightsaber_throw_single_and_multi_target_legs_and_timing() {
        // Caster at origin (level 10 -> 5d6), target 1 at (3, 4, 0) [dist 5], target 2 at (3, 16, 0) [dist 12].
        // Return dist from t2 (3, 16, 0) to caster (0, 0, 0) = sqrt(9 + 256) = sqrt(265).
        let caster = MockObj::creature(0x100, [0.0, 0.0, 0.0], 10);
        let t1 = MockObj::creature(0x201, [3.0, 4.0, 0.0], 4);
        let mut t2 = MockObj::creature(0x202, [3.0, 16.0, 0.0], 4);
        t2.feats.push(0x5f); // flat 2 energy resistance
        t2.energy_immunity = 50; // 50% energy immunity (applied AFTER resistance!)
        let mut w = MockWorld::new(caster, vec![t1, t2], 1, [0x201, 0x202, INVALID_OBJECT]);
        let ans = apply_lightsaber_throw(&mut w, Some(0x100), Some(1), 0).unwrap();
        assert_eq!(ans, 0);
        assert_eq!(w.creature_field(0x100, creature_field::LIGHTSABER_THROW), 1);

        let d01 = 5.0f32;
        let d12 = 12.0f32;
        let d02 = (265.0f64).sqrt() as f32;
        let total = ((d01 + d12) as f64 + d02 as f64) as f32;
        // Advanced throw uses spell 4 (cast_time = 1500).
        let speed = ((total as f64 / 1500.0) * 2000.0) as f32;
        assert_eq!(w.creature_field(0x100, creature_field::LIGHTSABER_THROW_SPEED), speed.to_bits());

        // 3 legs: caster->t1 (flight + dmg + hit), t1->t2 (flight + dmg + hit), t2->caster (flight only) = 7 events.
        assert_eq!(w.events.len(), 7);
        let t01 = tsl_rules::ftol((d01 as f64 / speed as f64) * 2000.0) as u32;
        let t12 = tsl_rules::ftol((d12 as f64 / speed as f64) * 2000.0) as u32;
        // Leg 1: flight at 0, dmg & hit at t01.
        assert_eq!((w.events[0].1, w.events[0].2, w.events[0].3, w.events[0].4), (0, 0x100, 0x201, 5));
        assert_eq!((w.events[1].1, w.events[1].2, w.events[1].3, w.events[1].4), (t01, 0x100, 0x201, 5));
        assert_eq!((w.events[2].1, w.events[2].2, w.events[2].3, w.events[2].4), (t01, 0x100, 0x201, 5));
        // Leg 2: flight at t01, dmg & hit at t01 + t12.
        assert_eq!((w.events[3].1, w.events[3].2, w.events[3].3, w.events[3].4), (t01, 0x201, 0x202, 5));
        assert_eq!((w.events[4].1, w.events[4].2, w.events[4].3, w.events[4].4), (t01 + t12, 0x201, 0x202, 5));
        assert_eq!((w.events[5].1, w.events[5].2, w.events[5].3, w.events[5].4), (t01 + t12, 0x201, 0x202, 5));
        // Leg 3 (return): flight at t01 + t12, from t2 back to caster.
        assert_eq!((w.events[6].1, w.events[6].2, w.events[6].3, w.events[6].4), (t01 + t12, 0x202, 0x100, 5));

        // Verify resistance (flat -2) ran BEFORE immunity (50%) on leg 2's damage roll.
        let mut seed = 0x1234_5678u32;
        let mut roll5d6 = || {
            let mut sum = 0i32;
            for _ in 0..5 {
                let (next, v) = tsl_rules::dice::rand_step(seed);
                seed = next;
                sum += (v % 6) + 1;
            }
            sum
        };
        let roll1 = roll5d6();
        let roll2 = roll5d6();
        let after_res = (roll2 - 2).max(0);
        let after_imm = after_res - ((50 * after_res) / 100).max(1);
        let EventData::Effect(ref dmg1) = w.events[1].5 else { panic!() };
        let EventData::Effect(ref dmg2) = w.events[4].5 else { panic!() };
        assert_eq!(dmg1.integers, 0x15);
        assert_eq!(dmg1.creator, 0x100);
        assert_eq!(dmg1.duration_type, 1);
        assert!(dmg1.ints.contains(&(0xc, roll1)));
        assert!(dmg1.ints.contains(&(0xe, roll1)));
        assert!(dmg2.ints.contains(&(0xc, after_imm)));
        assert!(dmg2.ints.contains(&(0xe, after_imm)));
        // Hit VFX is instant (duration_type 0), 0x1771, obj[0] = caster.
        let EventData::Effect(ref hit1) = w.events[2].5 else { panic!() };
        assert_eq!((hit1.kind, hit1.duration_type, hit1.creator), (effect_type::VISUAL, 0, INVALID_OBJECT));
        assert_eq!(hit1.ints, vec![(0, VFX_LIGHTSABER_HIT), (2, 0)]);
        assert_eq!(hit1.objects, vec![(0, 0x100)]);
    }

    #[test]
    fn lightsaber_throw_guards_skip_spells_weapon_and_missing_targets() {
        // Non-creature returns 0 immediately.
        let mut non_cre = MockObj::creature(0x10, [0.0; 3], 6);
        non_cre.is_creature = false;
        let mut w = MockWorld::new(non_cre, vec![], 0, [INVALID_OBJECT; 3]);
        assert_eq!(apply_lightsaber_throw(&mut w, Some(0x10), Some(1), 0).unwrap(), 0);
        assert!(w.events.is_empty());

        // HasSpell(0, 0xa2, 0) or (0, 0xa3, 0) prevents setting; no right-hand item stops before events.
        for skip in [0xa2, 0xa3] {
            let mut c = MockObj::creature(0x10, [0.0; 3], 6);
            c.known_spells.push(skip);
            c.has_right_item = false;
            let mut w = MockWorld::new(c, vec![], 0, [INVALID_OBJECT; 3]);
            assert_eq!(apply_lightsaber_throw(&mut w, Some(0x10), Some(1), 0).unwrap(), 0);
            assert_eq!(w.creature_field(0x10, creature_field::LIGHTSABER_THROW), 0);
            assert!(w.events.is_empty());
        }

        // Without 0xa2/0xa3 and without right-hand weapon: IS still set before the weapon exit.
        let mut c = MockObj::creature(0x10, [0.0; 3], 6);
        c.has_right_item = false;
        let mut w = MockWorld::new(c, vec![], 0, [INVALID_OBJECT; 3]);
        assert_eq!(apply_lightsaber_throw(&mut w, Some(0x10), Some(1), 0).unwrap(), 0);
        assert_eq!(w.creature_field(0x10, creature_field::LIGHTSABER_THROW), 1);
        assert!(w.events.is_empty());

        // Non-creature target (e.g. door) skips DoDamageResistance/Immunity and uses spell 0x31 when int[0] == 0.
        let c = MockObj::creature(0x10, [0.0; 3], 8);
        let mut door = MockObj::creature(0x20, [10.0, 0.0, 0.0], 1);
        door.is_creature = false;
        door.energy_immunity = 100; // ignored because AsSWSCreature is null!
        let mut w = MockWorld::new(c, vec![door], 0, [0x20, INVALID_OBJECT, INVALID_OBJECT]);
        assert_eq!(apply_lightsaber_throw(&mut w, Some(0x10), Some(1), 0).unwrap(), 0);
        // total_dist = 10 + 10 = 20, spell 0x31 cast_time = 1000 -> speed = (20 / 1000) * 2000 = 40.0.
        assert_eq!(w.creature_field(0x10, creature_field::LIGHTSABER_THROW_SPEED), 40.0f32.to_bits());
        assert_eq!(w.events.len(), 4); // flight, dmg, hit, return flight
        let EventData::Effect(ref dmg) = w.events[1].5 else { panic!() };
        assert!(dmg.ints.iter().any(|&(k, v)| k == 0xc && v > 0));
    }


    #[test]
    fn dump_creature_stats_reads_pc_flag_and_all_six_abilities() {
        let mut pc = MockObj::creature(0x10, [0.0; 3], 5);
        pc.is_pc = 1;
        // Ability::index order: Str=0, Dex=1, Con=2, Int=3, Wis=4, Cha=5.
        pc.abilities = [16, 14, 12, 18, 2, 8];
        let mut npc = MockObj::creature(0x20, [0.0; 3], 3);
        npc.is_pc = 0;
        npc.abilities = [10, 11, 12, 13, 14, 15];
        let w = MockWorld::new(pc, vec![npc], 0, [INVALID_OBJECT; 3]);
        let dump_pc = state::dump_creature_stats(&w, 0x10, |_| "Exile".to_string()).unwrap();
        assert_eq!(
            dump_pc,
            state::CreatureStatsDump {
                full_name: "Exile".to_string(),
                is_pc: "TRUE",
                strength: 16,
                intelligence: 18,
                wisdom: 3, // clamped to min 3 by GetWISStat
                dexterity: 14,
                constitution: 12,
                charisma: 8,
            }
        );
        let dump_npc = state::dump_creature_stats(&w, 0x20, |_| "Kreia".to_string()).unwrap();
        assert_eq!(dump_npc.is_pc, "FALSE");
        assert_eq!((dump_npc.strength, dump_npc.intelligence, dump_npc.wisdom, dump_npc.dexterity, dump_npc.constitution, dump_npc.charisma), (10, 13, 14, 11, 12, 15));
    }

    #[test]
    fn on_apply_dispatches_lightsaber_throw_type_100() {
        let c = MockObj::creature(0x10, [0.0; 3], 6);
        let t = MockObj::creature(0x20, [6.0, 0.0, 0.0], 2);
        let mut w = MockWorld::new(c, vec![t], 0, [0x20, INVALID_OBJECT, INVALID_OBJECT]);
        let dispatched = on_apply(&mut w, Some(0x10), Some(1), 0);
        assert_eq!(dispatched, Some(Ok(0)), "on_apply must dispatch LIGHTSABER_THROW (type 100)");
        assert_eq!(w.creature_field(0x10, creature_field::LIGHTSABER_THROW), 1);
        assert_eq!(w.events.len(), 4);
    }

    #[test]
    fn damage_shields_sets_total_and_flags_on_retaliation_effect() {
        // Build a lightweight world with one active DAMAGE_SHIELD effect (type 96) on defender 0x20.
        struct ShieldWorld {
            inner: MockWorld,
            applied: Vec<(u32, NewEffect)>,
        }
        impl Handles for ShieldWorld {
            type Object = u32; type Creature = u32; type Stats = u32; type Item = u32;
            type Inventory = u32; type Property = u32; type BaseItem = u32; type Effect = u32;
            type Round = u32; type Attack = u32; type Class = u32; type Feat = u32;
            type Spell = u32; type LevelRecord = u32; type Visible = u32; type Placeable = u32;
        }
        impl tsl_rules::Tables for ShieldWorld {
            fn rules(&self) -> Answer<()> { self.inner.rules() }
            fn feat_count(&self) -> Answer<u16> { self.inner.feat_count() }
            fn feat_entry(&self, i: u16) -> u32 { self.inner.feat_entry(i) }
            fn feat_defined(&self, f: u32) -> bool { self.inner.feat_defined(f) }
            fn feat_uses_per_day(&self, f: u32) -> u8 { self.inner.feat_uses_per_day(f) }
            fn race_count(&self) -> Answer<u8> { self.inner.race_count() }
            fn skill_count(&self) -> Answer<u8> { self.inner.skill_count() }
            fn class(&self, id: u8) -> Answer<Option<u32>> { self.inner.class(id) }
            fn race_adjustment(&self, r: u16, a: Ability) -> Answer<i8> { self.inner.race_adjustment(r, a) }
            fn skill_key_ability(&self, s: u16) -> Answer<Option<i32>> { self.inner.skill_key_ability(s) }
            fn skill_flags(&self, s: u16) -> Answer<Option<u32>> { self.inner.skill_flags(s) }
            fn spell(&self, id: i32) -> Option<u32> { self.inner.spell(id) }
            fn spell_force_cost(&self, s: u32) -> u8 { self.inner.spell_force_cost(s) }
            fn spell_side(&self, s: u32) -> i8 { self.inner.spell_side(s) }
            fn spell_user_type(&self, s: u32) -> u8 { self.inner.spell_user_type(s) }
            fn force_adjust(&self, r: i32, l: bool) -> Answer<f32> { self.inner.force_adjust(r, l) }
            fn experience_for_level(&self, l: u8) -> Answer<u32> { self.inner.experience_for_level(l) }
            fn difficulty_option(&self, o: u32, l: u32) -> Answer<u8> { self.inner.difficulty_option(o, l) }
            fn autobalance(&self, s: u8, c: &[u8]) -> Answer<f32> { self.inner.autobalance(s, c) }
            fn class_table_byte(&self, c: u32, t: ClassTable, l: u8) -> u8 { self.inner.class_table_byte(c, t, l) }
            fn class_natural_ac(&self, c: u32, l: u8) -> Option<i8> { self.inner.class_natural_ac(c, l) }
            fn class_skill_count(&self, c: u32) -> u16 { self.inner.class_skill_count(c) }
            fn class_skill(&self, c: u32, i: u16) -> u16 { self.inner.class_skill(c, i) }
            fn class_skill_value(&self, c: u32, i: u16) -> u32 { self.inner.class_skill_value(c, i) }
        }
        impl tsl_rules::CreatureStats for ShieldWorld {
            fn stats_creature(&self, s: u32) -> Option<u32> { self.inner.stats_creature(s) }
            fn is_pc(&self, s: u32) -> i32 { self.inner.is_pc(s) }
            fn experience(&self, s: u32) -> u32 { self.inner.experience(s) }
            fn class_count(&self, s: u32) -> u8 { self.inner.class_count(s) }
            fn slot_class(&self, s: u32, k: u8) -> u8 { self.inner.slot_class(s, k) }
            fn slot_level(&self, s: u32, k: u8) -> u8 { self.inner.slot_level(s, k) }
            fn slot_drained(&self, s: u32, k: u8) -> u8 { self.inner.slot_drained(s, k) }
            fn known_count(&self, s: u32, k: u8, d: u8) -> u16 { self.inner.known_count(s, k, d) }
            fn known(&self, s: u32, k: u8, d: u8, i: u16) -> i32 { self.inner.known(s, k, d, i) }
            fn race(&self, s: u32) -> u16 { self.inner.race(s) }
            fn ability_base(&self, s: u32, a: Ability) -> u8 { self.inner.ability_base(s, a) }
            fn ability_modifier(&self, s: u32, a: Ability) -> i8 { self.inner.ability_modifier(s, a) }
            fn ac_part(&self, s: u32, p: AcPart) -> i8 { self.inner.ac_part(s, p) }
            fn fixed_attack_bonus(&self, s: u32) -> u8 { self.inner.fixed_attack_bonus(s) }
            fn flat_damage_bonus(&self, s: u32) -> i8 { self.inner.flat_damage_bonus(s) }
            fn combat_info_byte(&self, s: u32, i: u8) -> u8 { self.inner.combat_info_byte(s, i) }
            fn base_max_force_points(&self, s: u32) -> i16 { self.inner.base_max_force_points(s) }
            fn force_points(&self, s: u32) -> i16 { self.inner.force_points(s) }
            fn force_points_bonus(&self, s: u32) -> u16 { self.inner.force_points_bonus(s) }
            fn first_effect(&self, s: u32, g: EffectGroup) -> u16 { self.inner.first_effect(s, g) }
            fn spell_like_count(&self, s: u32) -> Option<i32> { self.inner.spell_like_count(s) }
            fn spell_like(&self, s: u32, i: usize) -> SpellLike { self.inner.spell_like(s, i) }
            fn has_skill_ranks(&self, s: u32) -> bool { self.inner.has_skill_ranks(s) }
            fn skill_rank(&self, s: u32, k: u8) -> i8 { self.inner.skill_rank(s, k) }
            fn armor_check_penalty(&self, s: u32, i: u8) -> i8 { self.inner.armor_check_penalty(s, i) }
            fn alignment(&self, s: u32) -> i16 { self.inner.alignment(s) }
            fn save_bonus(&self, s: u32, v: Save) -> i8 { self.inner.save_bonus(s, v) }
            fn feat_list_len(&self, s: u32, l: FeatList) -> i32 { self.inner.feat_list_len(s, l) }
            fn feat_list_at(&self, s: u32, l: FeatList, i: usize) -> u16 { self.inner.feat_list_at(s, l, i) }
            fn feat_use_count(&self, s: u32) -> i32 { self.inner.feat_use_count(s) }
            fn feat_use_feat(&self, s: u32, i: usize) -> u16 { self.inner.feat_use_feat(s, i) }
            fn feat_use_used(&self, s: u32, i: usize) -> u8 { self.inner.feat_use_used(s, i) }
            fn level_record_count(&self, s: u32) -> i32 { self.inner.level_record_count(s) }
            fn level_record(&self, s: u32, i: usize) -> Option<u32> { self.inner.level_record(s, i) }
            fn level_record_hit_points(&self, r: u32) -> u8 { self.inner.level_record_hit_points(r) }
            fn level_record_force_points(&self, r: u32) -> u8 { self.inner.level_record_force_points(r) }
        }
        impl tsl_rules::Creatures for ShieldWorld {
            fn creature_stats(&self, c: u32) -> Option<u32> { self.inner.creature_stats(c) }
            fn creature_id(&self, c: u32) -> u32 { self.inner.creature_id(c) }
            fn creature_object(&self, c: u32) -> Answer<Option<u32>> { self.inner.creature_object(c) }
            fn position(&self, c: u32) -> [f32; 3] { self.inner.position(c) }
            fn base_max_hit_points(&self, c: u32) -> i16 { self.inner.base_max_hit_points(c) }
            fn current_hit_points(&self, c: u32) -> Answer<i16> { self.inner.current_hit_points(c) }
            fn dead(&self, c: u32) -> Answer<bool> { self.inner.dead(c) }
            fn own_max_hit_points(&self, c: u32) -> bool { self.inner.own_max_hit_points(c) }
            fn effect_count(&self, c: u32) -> i32 { i32::from(c == 0x20) }
            fn effect(&self, _: u32, _: usize) -> u32 { 1 }
            fn multiplier_set(&self, c: u32) -> u8 { self.inner.multiplier_set(c) }
            fn level_at_spawn(&self, c: u32) -> u8 { self.inner.level_at_spawn(c) }
            fn stance(&self, c: u32) -> u8 { self.inner.stance(c) }
            fn size(&self, c: u32) -> i32 { self.inner.size(c) }
            fn attack_target(&self, c: u32) -> u32 { self.inner.attack_target(c) }
            fn attempted_attack_target(&self, c: u32) -> u32 { self.inner.attempted_attack_target(c) }
            fn sight_and_armor_flags(&self, c: u32) -> u8 { self.inner.sight_and_armor_flags(c) }
            fn held_state(&self, c: u32) -> u8 { self.inner.held_state(c) }
            fn visible_entry(&self, c: u32, id: u32) -> Answer<Option<u32>> { self.inner.visible_entry(c, id) }
            fn visible_seen(&self, v: u32) -> bool { self.inner.visible_seen(v) }
            fn combat_round(&self, c: u32) -> Option<u32> { self.inner.combat_round(c) }
            fn dying(&self, c: u32) -> i32 { self.inner.dying(c) }
            fn state_flag(&self, c: u32) -> u8 { self.inner.state_flag(c) }
            fn active_form(&self, c: u32) -> i32 { self.inner.active_form(c) }
            fn inventory(&self, c: u32) -> Option<u32> { self.inner.inventory(c) }
            fn party_member(&self, c: u32) -> i32 { self.inner.party_member(c) }
            fn force_points_bonus_max(&self, c: u32) -> i32 { self.inner.force_points_bonus_max(c) }
            fn conversation(&self, c: u32) -> u32 { self.inner.conversation(c) }
            fn area_has_alignment_zones(&self, c: u32) -> Answer<bool> { self.inner.area_has_alignment_zones(c) }
            fn object_creature(&self, o: u32) -> Answer<Option<u32>> { self.inner.object_creature(o) }
            fn effect_type(&self, _: u32) -> u16 { ELEMENTAL_SHIELD }
            fn effect_creator(&self, _: u32) -> u32 { 0x20 }
            fn effect_spell(&self, _: u32) -> i32 { -1 }
            fn effect_int(&self, _: u32, n: usize) -> i32 { [5, 0, DAMAGE_FLAG_ENERGY as i32][n] } // flat 5, bonus 0, Energy
        }
        impl tsl_rules::Items for ShieldWorld {
            fn item_in_slot(&self, i: u32, s: u32) -> Answer<Option<u32>> { self.inner.item_in_slot(i, s) }
            fn item_base(&self, i: u32) -> Answer<Option<u32>> { self.inner.item_base(i) }
            fn item_base_type(&self, i: u32) -> i32 { self.inner.item_base_type(i) }
            fn item_id(&self, i: u32) -> u32 { self.inner.item_id(i) }
            fn item_dex_bonus(&self, i: u32) -> i32 { self.inner.item_dex_bonus(i) }
            fn item_special(&self, i: u32, w: u8) -> i32 { self.inner.item_special(i, w) }
            fn item_upgrades(&self, i: u32) -> u32 { self.inner.item_upgrades(i) }
            fn property_count(&self, i: u32, l: u8) -> i32 { self.inner.property_count(i, l) }
            fn property(&self, i: u32, l: u8, k: usize) -> u32 { self.inner.property(i, l, k) }
            fn property_type(&self, p: u32) -> u16 { self.inner.property_type(p) }
            fn property_subtype(&self, p: u32) -> u16 { self.inner.property_subtype(p) }
            fn property_value(&self, p: u32) -> u16 { self.inner.property_value(p) }
            fn property_upgrade_slot(&self, p: u32) -> u8 { self.inner.property_upgrade_slot(p) }
            fn base_field(&self, b: u32, f: BaseItemField) -> u32 { self.inner.base_field(b, f) }
        }
        impl tsl_rules::CombatRounds for ShieldWorld {
            fn round_creature(&self, r: u32) -> Option<u32> { self.inner.round_creature(r) }
            fn round_field(&self, r: u32, f: RoundField) -> u32 { self.inner.round_field(r, f) }
            fn attack(&self, r: u32, i: u8) -> u32 { self.inner.attack(r, i) }
            fn attack_kind(&self, a: u32) -> u8 { self.inner.attack_kind(a) }
            fn attack_ranged(&self, a: u32) -> i32 { self.inner.attack_ranged(a) }
            fn attack_special(&self, a: u32) -> u16 { self.inner.attack_special(a) }
            fn note(&self, a: u32, n: Note) -> u8 { self.inner.note(a, n) }
            fn set_note(&mut self, a: u32, n: Note, v: u32) { self.inner.set_note(a, n, v) }
            fn set_offhand_attacks(&mut self, r: u32, v: u32) { self.inner.set_offhand_attacks(r, v) }
        }
        impl tsl_rules::Server for ShieldWorld {
            fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.creature_by_id(id) }
            fn item_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.item_by_id(id) }
            fn placeable_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.placeable_by_id(id) }
            fn placeable_skill_bonus(&self, p: u32) -> i32 { self.inner.placeable_skill_bonus(p) }
            fn pc_level(&self) -> Answer<i32> { self.inner.pc_level() }
            fn played_npc(&self) -> Answer<i32> { self.inner.played_npc() }
            fn party_count(&self) -> Answer<i32> { self.inner.party_count() }
            fn party_member_npc(&self, i: usize) -> u32 { self.inner.party_member_npc(i) }
            fn npc_available(&self, n: u32) -> u32 { self.inner.npc_available(n) }
            fn npc_object(&self, n: u32) -> u32 { self.inner.npc_object(n) }
            fn client_party_count(&self) -> Answer<i32> { self.inner.client_party_count() }
            fn client_party_id(&self, i: usize) -> u32 { self.inner.client_party_id(i) }
            fn client_party_creature(&self, i: usize) -> Answer<u32> { self.inner.client_party_creature(i) }
            fn max_level(&self) -> Answer<i32> { self.inner.max_level() }
            fn difficulty_level(&self) -> Answer<u32> { self.inner.difficulty_level() }
            fn combat_debug_log(&self) -> bool { self.inner.combat_debug_log() }
            fn skill_achievement_unlocked(&self) -> bool { self.inner.skill_achievement_unlocked() }
            fn rand_seed(&self) -> Answer<u32> { self.inner.rand_seed() }
            fn set_rand_seed(&mut self, seed: u32) { self.inner.set_rand_seed(seed) }
        }
        impl Attacks for ShieldWorld {
            fn attack_get(&self, a: u32, f: AttackField) -> u32 { self.inner.attack_get(a, f) }
            fn attack_set(&mut self, a: u32, f: AttackField, v: u32) { self.inner.attack_set(a, f, v) }
        }
        impl Rounds for ShieldWorld {
            fn round_get(&self, r: u32, v: RoundValue) -> u32 { self.inner.round_get(r, v) }
            fn round_set(&mut self, r: u32, v: RoundValue, x: u32) { self.inner.round_set(r, v, x) }
        }
        impl Objects for ShieldWorld {
            fn object_id(&self, o: u32) -> u32 { self.inner.object_id(o) }
            fn object_position(&self, o: u32) -> [f32; 3] { self.inner.object_position(o) }
            fn object_plot(&self, o: u32) -> i32 { self.inner.object_plot(o) }
            fn object_hit_points(&self, o: u32) -> Answer<i16> { self.inner.object_hit_points(o) }
            fn creature_as_object(&self, c: u32) -> u32 { self.inner.creature_as_object(c) }
            fn object_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.object_by_id(id) }
        }
        impl Lists for ShieldWorld {
            type Entry = u32;
            fn list_len(&self, a: u32, l: AttackList) -> i32 { self.inner.list_len(a, l) }
            fn list_entry(&self, a: u32, l: AttackList, i: usize) -> u32 { self.inner.list_entry(a, l, i) }
            fn clear_list_entry(&mut self, a: u32, l: AttackList, i: usize) { self.inner.clear_list_entry(a, l, i) }
            fn set_list_len(&mut self, a: u32, l: AttackList, n: i32) { self.inner.set_list_len(a, l, n) }
        }
        impl Events for ShieldWorld {
            fn add_event(&mut self, d: u32, m: u32, c: u32, o: u32, k: u32, data: EventData<u32, u32>) -> Answer<()> { self.inner.add_event(d, m, c, o, k, data) }
            fn apply_effect(&mut self, o: u32, e: u32, l: u32, r: u32) -> Answer<()> { self.inner.apply_effect(o, e, l, r) }
            fn feedback(&mut self, c: u32, f: Feedback, o: Option<u32>, m: Message) { self.inner.feedback(c, f, o, m) }
            fn client_note(&mut self, c: u32, k: u8, v: i32) { self.inner.client_note(c, k, v) }
            fn server_player_creature_id(&self) -> Answer<u32> { self.inner.server_player_creature_id() }
            fn client_player_creature_id(&self) -> Answer<u32> { self.inner.client_player_creature_id() }
            fn difficulty_multiplier(&self) -> Answer<Option<f32>> { self.inner.difficulty_multiplier() }
        }
        impl Out for ShieldWorld {
            fn add_message(&mut self, a: u32, l: AttackList, m: Message) { self.inner.add_message(a, l, m) }
            fn add_effect(&mut self, a: u32, l: AttackList, e: NewEffect) -> Answer<()> { self.inner.add_effect(a, l, e) }
            fn send_feedback(&mut self, c: u32, m: u16, d: Option<Message>) { self.inner.send_feedback(c, m, d) }
            fn broadcast_save(&mut self, c: u32, m: Message) { self.inner.broadcast_save(c, m) }
        }
        impl TwoDas for ShieldWorld {
            fn int_entry(&self, t: Table, r: i32, c: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { self.inner.int_entry(t, r, c) }
            fn int_entry_labelled(&self, t: Table, l: &[u8], i: i32) -> Answer<(Option<i32>, bool)> { self.inner.int_entry_labelled(t, l, i) }
            fn int_entry_labelled_named(&self, t: Table, l: &[u8], c: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { self.inner.int_entry_labelled_named(t, l, c) }
            fn string_entry_labelled(&self, t: Table, l: &[u8], c: &'static std::ffi::CStr) -> Answer<Vec<u8>> { self.inner.string_entry_labelled(t, l, c) }
        }
        impl Settings for ShieldWorld {
            fn floats_exact(&self) -> bool { self.inner.floats_exact() }
            fn set_slot_global(&mut self, v: i32) { self.inner.set_slot_global(v) }
            fn debug_fixed_damage(&self) -> bool { self.inner.debug_fixed_damage() }
            fn in_game_gui_flag(&self) -> Answer<bool> { self.inner.in_game_gui_flag() }
            fn forced_d20(&self) -> i32 { self.inner.forced_d20() }
            fn debug_damage_multiplier(&self) -> i32 { self.inner.debug_damage_multiplier() }
        }
        impl Fields for ShieldWorld {
            fn creature_field(&self, c: u32, f: CreatureField) -> u32 { self.inner.creature_field(c, f) }
            fn set_creature_field(&mut self, c: u32, f: CreatureField, v: u32) { self.inner.set_creature_field(c, f, v) }
            fn property_param1_value(&self, p: u32) -> u8 { self.inner.property_param1_value(p) }
            fn stats_byte(&self, s: u32, o: u16) -> u8 { self.inner.stats_byte(s, o) }
            fn orientation(&self, c: u32) -> [f32; 3] { self.inner.orientation(c) }
            fn assured_hit(&self, c: u32) -> i32 { self.inner.assured_hit(c) }
            fn assured_deflection(&self, c: u32) -> (i32, i32) { self.inner.assured_deflection(c) }
            fn throwing_lightsaber(&self, c: u32) -> i32 { self.inner.throwing_lightsaber(c) }
            fn casting_spell(&self, c: u32) -> i32 { self.inner.casting_spell(c) }
            fn client_facing(&self, c: u32) -> Answer<Option<[f32; 3]>> { self.inner.client_facing(c) }
            fn effect_int_count(&self, _: u32) -> i32 { 3 }
            fn set_effect_int(&mut self, e: u32, i: usize, v: i32) { self.inner.set_effect_int(e, i, v) }
            fn remove_effect_by_id(&mut self, o: u32, id: u64) -> Answer<()> { self.inner.remove_effect_by_id(o, id) }
            fn effect_id(&self, e: u32) -> u64 { self.inner.effect_id(e) }
            fn damage_immunity_by_flags(&self, o: u32, f: u16) -> Answer<i8> { self.inner.damage_immunity_by_flags(o, f) }
            fn object_max_hit_points(&self, o: u32) -> Answer<i16> { self.inner.object_max_hit_points(o) }
            fn hit_points_alone(&self, o: u32) -> Answer<i16> { self.inner.hit_points_alone(o) }
            fn set_hit_points_field(&mut self, o: u32, v: i32) { self.inner.set_hit_points_field(o, v) }
            fn min_one_hp(&self, o: u32) -> u32 { self.inner.min_one_hp(o) }
            fn bonus_hit_points(&self, c: u32) -> i16 { self.inner.bonus_hit_points(c) }
            fn set_bonus_hit_points(&mut self, c: u32, v: i32) { self.inner.set_bonus_hit_points(c, v) }
            fn object_breakable(&self, o: u32) -> Answer<bool> { self.inner.object_breakable(o) }
            fn object_is_item(&self, o: u32) -> Answer<bool> { self.inner.object_is_item(o) }
            fn item_breaks_objects(&self, o: u32) -> u32 { self.inner.item_breaks_objects(o) }
            fn is_player_creature(&self, o: u32) -> Answer<bool> { self.inner.is_player_creature(o) }
            fn temporary_hit_points_start(&self, c: u32) -> u16 { self.inner.temporary_hit_points_start(c) }
            fn set_flat_damage_bonus(&mut self, s: u32, v: i8) { self.inner.set_flat_damage_bonus(s, v) }
            fn set_last_special(&mut self, c: u32, v: u32) { self.inner.set_last_special(c, v) }
            fn set_last_result_class(&mut self, c: u32, v: u32) { self.inner.set_last_result_class(c, v) }
            fn last_result_class(&self, c: u32) -> i32 { self.inner.last_result_class(c) }
            fn animation_kind(&self, c: u32) -> u32 { self.inner.animation_kind(c) }
            fn strength_modifier(&self, s: u32) -> i8 { self.inner.strength_modifier(s) }
            fn effect_object_id(&self, e: u32, i: usize) -> Answer<u32> { self.inner.effect_object_id(e, i) }
            fn spell_cast_time(&self, s: i32) -> Answer<i32> { self.inner.spell_cast_time(s) }
        }
        impl History for ShieldWorld {
            fn history_len(&self, c: u32) -> i32 { self.inner.history_len(c) }
            fn history_first(&self, c: u32) -> Answer<Vec<u8>> { self.inner.history_first(c) }
            fn history_push(&mut self, c: u32, b: &[u8]) -> Answer<()> { self.inner.history_push(c, b) }
            fn history_pop_front(&mut self, c: u32) -> Answer<()> { self.inner.history_pop_front(c) }
        }
        impl Calls for ShieldWorld {
            fn on_hit_properties(&mut self, c: u32, t: u32, w: u32, a: u32) -> Answer<()> { self.inner.on_hit_properties(c, t, w, a) }
            fn on_hit_visuals(&mut self, c: u32, t: u32) -> Answer<()> { self.inner.on_hit_visuals(c, t) }
            fn voice_chat(&mut self, c: u32, v: u32) -> Answer<()> { self.inner.voice_chat(c, v) }
            fn ranged_delivery(&mut self, c: u32, t: u32) -> Answer<()> { self.inner.ranged_delivery(c, t) }
            fn attack_animation(&mut self, c: u32, t: u32, w: u32, a: u16, d: u32, f: u32) -> Answer<Vec<u8>> { self.inner.attack_animation(c, t, w, a, d, f) }
            fn weapon_discharge_row(&mut self, c: u32, a: u16) -> Answer<Vec<u8>> { self.inner.weapon_discharge_row(c, a) }
            fn apply_new_effect(&mut self, target: u32, effect: NewEffect, _: u32, _: u32) -> Answer<()> {
                self.applied.push((target, effect));
                Ok(())
            }
            fn immune_to_effect(&mut self, c: u32, k: u16, s: i32, cr: u32) -> Answer<bool> { self.inner.immune_to_effect(c, k, s, cr) }
        }
        let attacker = MockObj::creature(0x10, [0.0; 3], 5);
        let defender = MockObj::creature(0x20, [1.0, 0.0, 0.0], 5);
        let mut w = ShieldWorld { inner: MockWorld::new(attacker, vec![defender], 0, [INVALID_OBJECT; 3]), applied: Vec::new() };
        damage_shields(&mut w, 0x20, Some(0x10)).unwrap();
        // Emits the shield visual effect and the retaliatory DAMAGE effect onto attacker 0x10.
        let (target, eff) = w.applied.iter().find(|(_, e)| e.kind == effect_type::DAMAGE).expect("DAMAGE effect applied");
        assert_eq!(*target, 0x10);
        // Slot 14 (int::TOTAL) must be 5 (NOT overwritten with -1!), and slot 0x11 (int::FLAGS) must be DAMAGE_FLAG_ENERGY!
        assert!(eff.ints.iter().any(|&(k, v)| k == int::TOTAL as u32 && v == 5), "int::TOTAL missing or wrong: {:?}", eff.ints);
        assert!(eff.ints.iter().any(|&(k, v)| k == int::FLAGS as u32 && v == DAMAGE_FLAG_ENERGY as i32), "int::FLAGS missing: {:?}", eff.ints);
    }

    #[test]
    fn decrement_pause_timer_counts_down_when_master_is_invalid() {
        struct RoundMock {
            inner: MockWorld,
            paused: u32,
            timer: i32,
            master: u32,
            slave_flag: u32,
        }
        impl Handles for RoundMock {
            type Object = u32; type Creature = u32; type Stats = u32; type Item = u32;
            type Inventory = u32; type Property = u32; type BaseItem = u32; type Effect = u32;
            type Round = u32; type Attack = u32; type Class = u32; type Feat = u32;
            type Spell = u32; type LevelRecord = u32; type Visible = u32; type Placeable = u32;
        }
        impl tsl_rules::Tables for RoundMock {
            fn rules(&self) -> Answer<()> { Ok(()) }
            fn feat_count(&self) -> Answer<u16> { Ok(0) }
            fn feat_entry(&self, _: u16) -> u32 { 0 }
            fn feat_defined(&self, _: u32) -> bool { false }
            fn feat_uses_per_day(&self, _: u32) -> u8 { 0 }
            fn race_count(&self) -> Answer<u8> { Ok(1) }
            fn skill_count(&self) -> Answer<u8> { Ok(1) }
            fn class(&self, _: u8) -> Answer<Option<u32>> { Ok(None) }
            fn race_adjustment(&self, _: u16, _: Ability) -> Answer<i8> { Ok(0) }
            fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
            fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
            fn spell(&self, _: i32) -> Option<u32> { None }
            fn spell_force_cost(&self, _: u32) -> u8 { 0 }
            fn spell_side(&self, _: u32) -> i8 { 0 }
            fn spell_user_type(&self, _: u32) -> u8 { 0 }
            fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
            fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
            fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
            fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
            fn class_table_byte(&self, _: u32, _: ClassTable, _: u8) -> u8 { 0 }
            fn class_natural_ac(&self, _: u32, _: u8) -> Option<i8> { None }
            fn class_skill_count(&self, _: u32) -> u16 { 0 }
            fn class_skill(&self, _: u32, _: u16) -> u16 { 0 }
            fn class_skill_value(&self, _: u32, _: u16) -> u32 { 0 }
        }
        impl tsl_rules::CreatureStats for RoundMock {
            fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
            fn is_pc(&self, _: u32) -> i32 { 0 }
            fn experience(&self, _: u32) -> u32 { 0 }
            fn class_count(&self, _: u32) -> u8 { 1 }
            fn slot_class(&self, _: u32, _: u8) -> u8 { 0 }
            fn slot_level(&self, _: u32, _: u8) -> u8 { 1 }
            fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
            fn known_count(&self, _: u32, _: u8, _: u8) -> u16 { 0 }
            fn known(&self, _: u32, _: u8, _: u8, _: u16) -> i32 { 0 }
            fn race(&self, _: u32) -> u16 { 0 }
            fn ability_base(&self, _: u32, _: Ability) -> u8 { 10 }
            fn ability_modifier(&self, _: u32, _: Ability) -> i8 { 0 }
            fn ac_part(&self, _: u32, _: AcPart) -> i8 { 0 }
            fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
            fn flat_damage_bonus(&self, _: u32) -> i8 { 0 }
            fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
            fn base_max_force_points(&self, _: u32) -> i16 { 0 }
            fn force_points(&self, _: u32) -> i16 { 0 }
            fn force_points_bonus(&self, _: u32) -> u16 { 0 }
            fn first_effect(&self, _: u32, _: EffectGroup) -> u16 { 0 }
            fn spell_like_count(&self, _: u32) -> Option<i32> { Some(0) }
            fn spell_like(&self, _: u32, _: usize) -> SpellLike { SpellLike { spell: 0, ready: 0, uses: 0 } }
            fn has_skill_ranks(&self, _: u32) -> bool { false }
            fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
            fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
            fn alignment(&self, _: u32) -> i16 { 50 }
            fn save_bonus(&self, _: u32, _: Save) -> i8 { 0 }
            fn feat_list_len(&self, _: u32, _: FeatList) -> i32 { 0 }
            fn feat_list_at(&self, _: u32, _: FeatList, _: usize) -> u16 { 0 }
            fn feat_use_count(&self, _: u32) -> i32 { 0 }
            fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
            fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
            fn level_record_count(&self, _: u32) -> i32 { 0 }
            fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
            fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
            fn level_record_force_points(&self, _: u32) -> u8 { 0 }
        }
        impl tsl_rules::Creatures for RoundMock {
            fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
            fn creature_id(&self, c: u32) -> u32 { c }
            fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
            fn position(&self, c: u32) -> [f32; 3] { self.inner.position(c) }
            fn base_max_hit_points(&self, _: u32) -> i16 { 50 }
            fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn own_max_hit_points(&self, _: u32) -> bool { true }
            fn effect_count(&self, _: u32) -> i32 { 0 }
            fn effect(&self, _: u32, _: usize) -> u32 { 0 }
            fn multiplier_set(&self, _: u32) -> u8 { 0 }
            fn level_at_spawn(&self, _: u32) -> u8 { 1 }
            fn stance(&self, _: u32) -> u8 { 0 }
            fn size(&self, _: u32) -> i32 { 3 }
            fn attack_target(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn attempted_attack_target(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
            fn held_state(&self, _: u32) -> u8 { 0 }
            fn visible_entry(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn visible_seen(&self, _: u32) -> bool { false }
            fn combat_round(&self, c: u32) -> Option<u32> { Some(c) }
            fn dying(&self, _: u32) -> i32 { 0 }
            fn state_flag(&self, _: u32) -> u8 { 0 }
            fn active_form(&self, _: u32) -> i32 { 0 }
            fn inventory(&self, c: u32) -> Option<u32> { Some(c) }
            fn party_member(&self, _: u32) -> i32 { 0 }
            fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
            fn conversation(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn object_creature(&self, o: u32) -> Answer<Option<u32>> { self.inner.object_creature(o) }
            fn effect_type(&self, _: u32) -> u16 { 0 }
            fn effect_creator(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn effect_spell(&self, _: u32) -> i32 { -1 }
            fn effect_int(&self, _: u32, _: usize) -> i32 { 0 }
        }
        impl tsl_rules::Items for RoundMock {
            fn item_in_slot(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn item_base(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn item_base_type(&self, _: u32) -> i32 { 0 }
            fn item_id(&self, i: u32) -> u32 { i }
            fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
            fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
            fn item_upgrades(&self, _: u32) -> u32 { 0 }
            fn property_count(&self, _: u32, _: u8) -> i32 { 0 }
            fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
            fn property_type(&self, _: u32) -> u16 { 0 }
            fn property_subtype(&self, _: u32) -> u16 { 0 }
            fn property_value(&self, _: u32) -> u16 { 0 }
            fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
            fn base_field(&self, _: u32, _: BaseItemField) -> u32 { 0 }
        }
        impl tsl_rules::CombatRounds for RoundMock {
            fn round_creature(&self, r: u32) -> Option<u32> { Some(r) }
            fn round_field(&self, _: u32, _: RoundField) -> u32 { 0 }
            fn attack(&self, _: u32, _: u8) -> u32 { 0 }
            fn attack_kind(&self, _: u32) -> u8 { 0 }
            fn attack_ranged(&self, _: u32) -> i32 { 0 }
            fn attack_special(&self, _: u32) -> u16 { 0 }
            fn note(&self, _: u32, _: Note) -> u8 { 0 }
            fn set_note(&mut self, _: u32, _: Note, _: u32) {}
            fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
        }
        impl tsl_rules::Server for RoundMock {
            fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.creature_by_id(id) }
            fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
            fn pc_level(&self) -> Answer<i32> { Ok(1) }
            fn played_npc(&self) -> Answer<i32> { Ok(-1) }
            fn party_count(&self) -> Answer<i32> { Ok(1) }
            fn party_member_npc(&self, _: usize) -> u32 { 0 }
            fn npc_available(&self, _: u32) -> u32 { 0 }
            fn npc_object(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn client_party_count(&self) -> Answer<i32> { Ok(0) }
            fn client_party_id(&self, _: usize) -> u32 { INVALID_OBJECT }
            fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(Left) }
            fn max_level(&self) -> Answer<i32> { Ok(50) }
            fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
            fn combat_debug_log(&self) -> bool { false }
            fn skill_achievement_unlocked(&self) -> bool { false }
            fn rand_seed(&self) -> Answer<u32> { Ok(1) }
            fn set_rand_seed(&mut self, _: u32) {}
        }
        impl Attacks for RoundMock {
            fn attack_get(&self, _: u32, _: AttackField) -> u32 { 0 }
            fn attack_set(&mut self, _: u32, _: AttackField, _: u32) {}
        }
        impl Rounds for RoundMock {
            fn round_get(&self, _: u32, v: RoundValue) -> u32 {
                match v {
                    RoundValue::Paused => self.paused,
                    RoundValue::PauseTimer => self.timer as u32,
                    RoundValue::Master => self.master,
                    RoundValue::SlaveFlag => self.slave_flag,
                    _ => 0,
                }
            }
            fn round_set(&mut self, _: u32, v: RoundValue, x: u32) {
                match v {
                    RoundValue::Paused => self.paused = x,
                    RoundValue::PauseTimer => self.timer = x as i32,
                    RoundValue::Master => self.master = x,
                    RoundValue::SlaveFlag => self.slave_flag = x,
                    _ => {}
                }
            }
        }
        impl Objects for RoundMock {
            fn object_id(&self, o: u32) -> u32 { o }
            fn object_position(&self, o: u32) -> [f32; 3] { self.inner.object_position(o) }
            fn object_plot(&self, _: u32) -> i32 { 0 }
            fn object_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn creature_as_object(&self, c: u32) -> u32 { c }
            fn object_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.object_by_id(id) }
        }
        impl Lists for RoundMock {
            type Entry = u32;
            fn list_len(&self, _: u32, _: AttackList) -> i32 { 0 }
            fn list_entry(&self, _: u32, _: AttackList, _: usize) -> u32 { 0 }
            fn clear_list_entry(&mut self, _: u32, _: AttackList, _: usize) {}
            fn set_list_len(&mut self, _: u32, _: AttackList, _: i32) {}
        }
        impl Events for RoundMock {
            fn add_event(&mut self, _: u32, _: u32, _: u32, _: u32, _: u32, _: EventData<u32, u32>) -> Answer<()> { Ok(()) }
            fn apply_effect(&mut self, _: u32, _: u32, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn feedback(&mut self, _: u32, _: Feedback, _: Option<u32>, _: Message) {}
            fn client_note(&mut self, _: u32, _: u8, _: i32) {}
            fn server_player_creature_id(&self) -> Answer<u32> { Ok(INVALID_OBJECT) }
            fn client_player_creature_id(&self) -> Answer<u32> { Ok(INVALID_OBJECT) }
            fn difficulty_multiplier(&self) -> Answer<Option<f32>> { Ok(None) }
        }
        impl Out for RoundMock {
            fn add_message(&mut self, _: u32, _: AttackList, _: Message) {}
            fn add_effect(&mut self, _: u32, _: AttackList, _: NewEffect) -> Answer<()> { Ok(()) }
            fn send_feedback(&mut self, _: u32, _: u16, _: Option<Message>) {}
            fn broadcast_save(&mut self, _: u32, _: Message) {}
        }
        impl TwoDas for RoundMock {
            fn int_entry(&self, _: Table, _: i32, _: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
            fn int_entry_labelled(&self, _: Table, _: &[u8], _: i32) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
            fn int_entry_labelled_named(&self, _: Table, _: &[u8], _: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
            fn string_entry_labelled(&self, _: Table, _: &[u8], _: &'static std::ffi::CStr) -> Answer<Vec<u8>> { Ok(Vec::new()) }
        }
        impl Settings for RoundMock {
            fn floats_exact(&self) -> bool { true }
            fn set_slot_global(&mut self, _: i32) {}
            fn debug_fixed_damage(&self) -> bool { false }
            fn in_game_gui_flag(&self) -> Answer<bool> { Ok(false) }
            fn forced_d20(&self) -> i32 { 0 }
            fn debug_damage_multiplier(&self) -> i32 { 1 }
        }
        impl Fields for RoundMock {
            fn creature_field(&self, c: u32, f: CreatureField) -> u32 { self.inner.creature_field(c, f) }
            fn set_creature_field(&mut self, c: u32, f: CreatureField, v: u32) { self.inner.set_creature_field(c, f, v) }
            fn property_param1_value(&self, _: u32) -> u8 { 0 }
            fn stats_byte(&self, _: u32, _: u16) -> u8 { 0 }
            fn orientation(&self, _: u32) -> [f32; 3] { [1.0, 0.0, 0.0] }
            fn assured_hit(&self, _: u32) -> i32 { 0 }
            fn assured_deflection(&self, _: u32) -> (i32, i32) { (0, 0) }
            fn throwing_lightsaber(&self, _: u32) -> i32 { 0 }
            fn casting_spell(&self, _: u32) -> i32 { -1 }
            fn client_facing(&self, _: u32) -> Answer<Option<[f32; 3]>> { Ok(None) }
            fn effect_int_count(&self, _: u32) -> i32 { 0 }
            fn set_effect_int(&mut self, _: u32, _: usize, _: i32) {}
            fn remove_effect_by_id(&mut self, _: u32, _: u64) -> Answer<()> { Ok(()) }
            fn effect_id(&self, _: u32) -> u64 { 1 }
            fn damage_immunity_by_flags(&self, _: u32, _: u16) -> Answer<i8> { Ok(0) }
            fn object_max_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn hit_points_alone(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn set_hit_points_field(&mut self, _: u32, _: i32) {}
            fn min_one_hp(&self, _: u32) -> u32 { 0 }
            fn bonus_hit_points(&self, _: u32) -> i16 { 0 }
            fn set_bonus_hit_points(&mut self, _: u32, _: i32) {}
            fn object_breakable(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn object_is_item(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn item_breaks_objects(&self, _: u32) -> u32 { 0 }
            fn is_player_creature(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn temporary_hit_points_start(&self, _: u32) -> u16 { 0 }
            fn set_flat_damage_bonus(&mut self, _: u32, _: i8) {}
            fn set_last_special(&mut self, _: u32, _: u32) {}
            fn set_last_result_class(&mut self, _: u32, _: u32) {}
            fn last_result_class(&self, _: u32) -> i32 { 0 }
            fn animation_kind(&self, _: u32) -> u32 { 0 }
            fn strength_modifier(&self, _: u32) -> i8 { 0 }
            fn effect_object_id(&self, _: u32, _: usize) -> Answer<u32> { Ok(INVALID_OBJECT) }
            fn spell_cast_time(&self, _: i32) -> Answer<i32> { Ok(1000) }
        }
        impl History for RoundMock {
            fn history_len(&self, _: u32) -> i32 { 0 }
            fn history_first(&self, _: u32) -> Answer<Vec<u8>> { Err(Left) }
            fn history_push(&mut self, _: u32, _: &[u8]) -> Answer<()> { Ok(()) }
            fn history_pop_front(&mut self, _: u32) -> Answer<()> { Ok(()) }
        }
        impl Calls for RoundMock {
            fn on_hit_properties(&mut self, _: u32, _: u32, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn on_hit_visuals(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn voice_chat(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn ranged_delivery(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn attack_animation(&mut self, _: u32, _: u32, _: u32, _: u16, _: u32, _: u32) -> Answer<Vec<u8>> { Ok(Vec::new()) }
            fn weapon_discharge_row(&mut self, _: u32, _: u16) -> Answer<Vec<u8>> { Ok(Vec::new()) }
            fn apply_new_effect(&mut self, _: u32, _: NewEffect, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn immune_to_effect(&mut self, _: u32, _: u16, _: i32, _: u32) -> Answer<bool> { Ok(false) }
        }
        let mut w = RoundMock {
            inner: MockWorld::new(MockObj::creature(0x10, [0.0; 3], 5), vec![], 0, [INVALID_OBJECT; 3]),
            paused: 1,
            timer: 1000,
            master: INVALID_OBJECT,
            slave_flag: 0,
        };
        // Ground-targeted AoE / equip pause (Master == INVALID_OBJECT) must count down cleanly!
        round::decrement_pause_timer(&mut w, 0x10, 400).unwrap();
        assert_eq!((w.paused, w.timer), (1, 600), "must stay paused and count down instead of aborting on frame 1");
        round::decrement_pause_timer(&mut w, 0x10, 700).unwrap();
        assert_eq!((w.paused, w.timer), (0, 0), "clears pause once timer expires");
    }

    #[test]
    fn death_schedule_destruction_removes_from_encounter_even_when_i0_is_zero() {
        let mut w = MockWorld::new(MockObj::creature(0x10, [0.0; 3], 5), vec![], 0, [INVALID_OBJECT; 3]);
        // Set encounter id and mark creature alive (STATE_FLAGS != 0), IS_DESTROYABLE = 0 -> forces i0 = 0!
        w.set_creature_field(0x10, creature_field::ENCOUNTER, 0x90);
        w.set_creature_field(0x10, creature_field::STATE_FLAGS, 1);
        w.set_creature_field(0x10, creature_field::IS_DESTROYABLE, 0);
        // Set death effect with i0 = 0 (ranged/mine/FPS kill), i2 = 0.
        w.effect = MockEffect { kind: effect_type::DEATH, ints: vec![0, 0, 0], objs: [INVALID_OBJECT; 3] };

        struct DeathMock {
            inner: MockWorld,
            removed: Vec<(u32, u32)>,
        }
        impl Handles for DeathMock {
            type Object = u32; type Creature = u32; type Stats = u32; type Item = u32;
            type Inventory = u32; type Property = u32; type BaseItem = u32; type Effect = u32;
            type Round = u32; type Attack = u32; type Class = u32; type Feat = u32;
            type Spell = u32; type LevelRecord = u32; type Visible = u32; type Placeable = u32;
        }
        impl tsl_rules::Tables for DeathMock {
            fn rules(&self) -> Answer<()> { Ok(()) }
            fn feat_count(&self) -> Answer<u16> { Ok(0) }
            fn feat_entry(&self, _: u16) -> u32 { 0 }
            fn feat_defined(&self, _: u32) -> bool { false }
            fn feat_uses_per_day(&self, _: u32) -> u8 { 0 }
            fn race_count(&self) -> Answer<u8> { Ok(1) }
            fn skill_count(&self) -> Answer<u8> { Ok(1) }
            fn class(&self, _: u8) -> Answer<Option<u32>> { Ok(None) }
            fn race_adjustment(&self, _: u16, _: Ability) -> Answer<i8> { Ok(0) }
            fn skill_key_ability(&self, _: u16) -> Answer<Option<i32>> { Ok(None) }
            fn skill_flags(&self, _: u16) -> Answer<Option<u32>> { Ok(None) }
            fn spell(&self, _: i32) -> Option<u32> { None }
            fn spell_force_cost(&self, _: u32) -> u8 { 0 }
            fn spell_side(&self, _: u32) -> i8 { 0 }
            fn spell_user_type(&self, _: u32) -> u8 { 0 }
            fn force_adjust(&self, _: i32, _: bool) -> Answer<f32> { Ok(1.0) }
            fn experience_for_level(&self, _: u8) -> Answer<u32> { Ok(0) }
            fn difficulty_option(&self, _: u32, _: u32) -> Answer<u8> { Ok(0) }
            fn autobalance(&self, _: u8, _: &[u8]) -> Answer<f32> { Ok(1.0) }
            fn class_table_byte(&self, _: u32, _: ClassTable, _: u8) -> u8 { 0 }
            fn class_natural_ac(&self, _: u32, _: u8) -> Option<i8> { None }
            fn class_skill_count(&self, _: u32) -> u16 { 0 }
            fn class_skill(&self, _: u32, _: u16) -> u16 { 0 }
            fn class_skill_value(&self, _: u32, _: u16) -> u32 { 0 }
        }
        impl tsl_rules::CreatureStats for DeathMock {
            fn stats_creature(&self, s: u32) -> Option<u32> { Some(s) }
            fn is_pc(&self, _: u32) -> i32 { 0 }
            fn experience(&self, _: u32) -> u32 { 0 }
            fn class_count(&self, _: u32) -> u8 { 1 }
            fn slot_class(&self, _: u32, _: u8) -> u8 { 0 }
            fn slot_level(&self, _: u32, _: u8) -> u8 { 1 }
            fn slot_drained(&self, _: u32, _: u8) -> u8 { 0 }
            fn known_count(&self, _: u32, _: u8, _: u8) -> u16 { 0 }
            fn known(&self, _: u32, _: u8, _: u8, _: u16) -> i32 { 0 }
            fn race(&self, _: u32) -> u16 { 0 }
            fn ability_base(&self, _: u32, _: Ability) -> u8 { 10 }
            fn ability_modifier(&self, _: u32, _: Ability) -> i8 { 0 }
            fn ac_part(&self, _: u32, _: AcPart) -> i8 { 0 }
            fn fixed_attack_bonus(&self, _: u32) -> u8 { 0 }
            fn flat_damage_bonus(&self, _: u32) -> i8 { 0 }
            fn combat_info_byte(&self, _: u32, _: u8) -> u8 { 0 }
            fn base_max_force_points(&self, _: u32) -> i16 { 0 }
            fn force_points(&self, _: u32) -> i16 { 0 }
            fn force_points_bonus(&self, _: u32) -> u16 { 0 }
            fn first_effect(&self, _: u32, _: EffectGroup) -> u16 { 0 }
            fn spell_like_count(&self, _: u32) -> Option<i32> { Some(0) }
            fn spell_like(&self, _: u32, _: usize) -> SpellLike { SpellLike { spell: 0, ready: 0, uses: 0 } }
            fn has_skill_ranks(&self, _: u32) -> bool { false }
            fn skill_rank(&self, _: u32, _: u8) -> i8 { 0 }
            fn armor_check_penalty(&self, _: u32, _: u8) -> i8 { 0 }
            fn alignment(&self, _: u32) -> i16 { 50 }
            fn save_bonus(&self, _: u32, _: Save) -> i8 { 0 }
            fn feat_list_len(&self, _: u32, _: FeatList) -> i32 { 0 }
            fn feat_list_at(&self, _: u32, _: FeatList, _: usize) -> u16 { 0 }
            fn feat_use_count(&self, _: u32) -> i32 { 0 }
            fn feat_use_feat(&self, _: u32, _: usize) -> u16 { 0 }
            fn feat_use_used(&self, _: u32, _: usize) -> u8 { 0 }
            fn level_record_count(&self, _: u32) -> i32 { 0 }
            fn level_record(&self, _: u32, _: usize) -> Option<u32> { None }
            fn level_record_hit_points(&self, _: u32) -> u8 { 0 }
            fn level_record_force_points(&self, _: u32) -> u8 { 0 }
        }
        impl tsl_rules::Creatures for DeathMock {
            fn creature_stats(&self, c: u32) -> Option<u32> { Some(c) }
            fn creature_id(&self, c: u32) -> u32 { c }
            fn creature_object(&self, c: u32) -> Answer<Option<u32>> { Ok(Some(c)) }
            fn position(&self, c: u32) -> [f32; 3] { self.inner.position(c) }
            fn base_max_hit_points(&self, _: u32) -> i16 { 50 }
            fn current_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn dead(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn own_max_hit_points(&self, _: u32) -> bool { true }
            fn effect_count(&self, _: u32) -> i32 { 0 }
            fn effect(&self, _: u32, _: usize) -> u32 { 0 }
            fn multiplier_set(&self, _: u32) -> u8 { 0 }
            fn level_at_spawn(&self, _: u32) -> u8 { 1 }
            fn stance(&self, _: u32) -> u8 { 0 }
            fn size(&self, _: u32) -> i32 { 3 }
            fn attack_target(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn attempted_attack_target(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn sight_and_armor_flags(&self, _: u32) -> u8 { 0 }
            fn held_state(&self, _: u32) -> u8 { 0 }
            fn visible_entry(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn visible_seen(&self, _: u32) -> bool { false }
            fn combat_round(&self, c: u32) -> Option<u32> { Some(c) }
            fn dying(&self, _: u32) -> i32 { 0 }
            fn state_flag(&self, _: u32) -> u8 { 0 }
            fn active_form(&self, _: u32) -> i32 { 0 }
            fn inventory(&self, c: u32) -> Option<u32> { Some(c) }
            fn party_member(&self, _: u32) -> i32 { 0 }
            fn force_points_bonus_max(&self, _: u32) -> i32 { 0 }
            fn conversation(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn area_has_alignment_zones(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn object_creature(&self, o: u32) -> Answer<Option<u32>> { self.inner.object_creature(o) }
            fn effect_type(&self, e: u32) -> u16 { self.inner.effect_type(e) }
            fn effect_creator(&self, e: u32) -> u32 { self.inner.effect_creator(e) }
            fn effect_spell(&self, e: u32) -> i32 { self.inner.effect_spell(e) }
            fn effect_int(&self, e: u32, n: usize) -> i32 { self.inner.effect_int(e, n) }
        }
        impl tsl_rules::Items for DeathMock {
            fn item_in_slot(&self, _: u32, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn item_base(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn item_base_type(&self, _: u32) -> i32 { 0 }
            fn item_id(&self, i: u32) -> u32 { i }
            fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
            fn item_special(&self, _: u32, _: u8) -> i32 { 0 }
            fn item_upgrades(&self, _: u32) -> u32 { 0 }
            fn property_count(&self, _: u32, _: u8) -> i32 { 0 }
            fn property(&self, _: u32, _: u8, _: usize) -> u32 { 0 }
            fn property_type(&self, _: u32) -> u16 { 0 }
            fn property_subtype(&self, _: u32) -> u16 { 0 }
            fn property_value(&self, _: u32) -> u16 { 0 }
            fn property_upgrade_slot(&self, _: u32) -> u8 { 0xff }
            fn base_field(&self, _: u32, _: BaseItemField) -> u32 { 0 }
        }
        impl tsl_rules::CombatRounds for DeathMock {
            fn round_creature(&self, r: u32) -> Option<u32> { Some(r) }
            fn round_field(&self, _: u32, _: RoundField) -> u32 { 0 }
            fn attack(&self, _: u32, _: u8) -> u32 { 0 }
            fn attack_kind(&self, _: u32) -> u8 { 0 }
            fn attack_ranged(&self, _: u32) -> i32 { 0 }
            fn attack_special(&self, _: u32) -> u16 { 0 }
            fn note(&self, _: u32, _: Note) -> u8 { 0 }
            fn set_note(&mut self, _: u32, _: Note, _: u32) {}
            fn set_offhand_attacks(&mut self, _: u32, _: u32) {}
        }
        impl tsl_rules::Server for DeathMock {
            fn creature_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.creature_by_id(id) }
            fn item_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn placeable_by_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn placeable_skill_bonus(&self, _: u32) -> i32 { 0 }
            fn pc_level(&self) -> Answer<i32> { Ok(1) }
            fn played_npc(&self) -> Answer<i32> { Ok(-1) }
            fn party_count(&self) -> Answer<i32> { Ok(1) }
            fn party_member_npc(&self, _: usize) -> u32 { 0 }
            fn npc_available(&self, _: u32) -> u32 { 0 }
            fn npc_object(&self, _: u32) -> u32 { INVALID_OBJECT }
            fn client_party_count(&self) -> Answer<i32> { Ok(0) }
            fn client_party_id(&self, _: usize) -> u32 { INVALID_OBJECT }
            fn client_party_creature(&self, _: usize) -> Answer<u32> { Err(Left) }
            fn max_level(&self) -> Answer<i32> { Ok(50) }
            fn difficulty_level(&self) -> Answer<u32> { Ok(1) }
            fn combat_debug_log(&self) -> bool { false }
            fn skill_achievement_unlocked(&self) -> bool { false }
            fn rand_seed(&self) -> Answer<u32> { self.inner.rand_seed() }
            fn set_rand_seed(&mut self, seed: u32) { self.inner.set_rand_seed(seed) }
        }
        impl Attacks for DeathMock {
            fn attack_get(&self, _: u32, _: AttackField) -> u32 { 0 }
            fn attack_set(&mut self, _: u32, _: AttackField, _: u32) {}
        }
        impl Rounds for DeathMock {
            fn round_get(&self, _: u32, _: RoundValue) -> u32 { 0 }
            fn round_set(&mut self, _: u32, _: RoundValue, _: u32) {}
        }
        impl Objects for DeathMock {
            fn object_id(&self, o: u32) -> u32 { o }
            fn object_position(&self, o: u32) -> [f32; 3] { self.inner.object_position(o) }
            fn object_plot(&self, _: u32) -> i32 { 0 }
            fn object_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn creature_as_object(&self, c: u32) -> u32 { c }
            fn object_by_id(&self, id: u32) -> Answer<Option<u32>> { self.inner.object_by_id(id) }
        }
        impl Lists for DeathMock {
            type Entry = u32;
            fn list_len(&self, _: u32, _: AttackList) -> i32 { 0 }
            fn list_entry(&self, _: u32, _: AttackList, _: usize) -> u32 { 0 }
            fn clear_list_entry(&mut self, _: u32, _: AttackList, _: usize) {}
            fn set_list_len(&mut self, _: u32, _: AttackList, _: i32) {}
        }
        impl Events for DeathMock {
            fn add_event(&mut self, d: u32, m: u32, c: u32, o: u32, k: u32, data: EventData<u32, u32>) -> Answer<()> { self.inner.add_event(d, m, c, o, k, data) }
            fn apply_effect(&mut self, _: u32, _: u32, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn feedback(&mut self, _: u32, _: Feedback, _: Option<u32>, _: Message) {}
            fn client_note(&mut self, _: u32, _: u8, _: i32) {}
            fn server_player_creature_id(&self) -> Answer<u32> { Ok(INVALID_OBJECT) }
            fn client_player_creature_id(&self) -> Answer<u32> { Ok(INVALID_OBJECT) }
            fn difficulty_multiplier(&self) -> Answer<Option<f32>> { Ok(None) }
        }
        impl Out for DeathMock {
            fn add_message(&mut self, _: u32, _: AttackList, _: Message) {}
            fn add_effect(&mut self, _: u32, _: AttackList, _: NewEffect) -> Answer<()> { Ok(()) }
            fn send_feedback(&mut self, _: u32, _: u16, _: Option<Message>) {}
            fn broadcast_save(&mut self, _: u32, _: Message) {}
        }
        impl TwoDas for DeathMock {
            fn int_entry(&self, _: Table, _: i32, _: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
            fn int_entry_labelled(&self, _: Table, _: &[u8], _: i32) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
            fn int_entry_labelled_named(&self, _: Table, _: &[u8], _: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)> { Ok((None, false)) }
            fn string_entry_labelled(&self, _: Table, _: &[u8], _: &'static std::ffi::CStr) -> Answer<Vec<u8>> { Ok(Vec::new()) }
            fn float_entry(&self, _: Table, _: i32, _: &'static std::ffi::CStr) -> Answer<(f32, bool)> { Ok((0.0, false)) }
            fn table_rows(&self, _: Table) -> Answer<i32> { Ok(0) }
        }
        impl Settings for DeathMock {
            fn floats_exact(&self) -> bool { true }
            fn set_slot_global(&mut self, _: i32) {}
            fn debug_fixed_damage(&self) -> bool { false }
            fn in_game_gui_flag(&self) -> Answer<bool> { Ok(false) }
            fn forced_d20(&self) -> i32 { 0 }
            fn debug_damage_multiplier(&self) -> i32 { 1 }
        }
        impl Fields for DeathMock {
            fn creature_field(&self, c: u32, f: CreatureField) -> u32 { self.inner.creature_field(c, f) }
            fn set_creature_field(&mut self, c: u32, f: CreatureField, v: u32) { self.inner.set_creature_field(c, f, v) }
            fn property_param1_value(&self, _: u32) -> u8 { 0 }
            fn stats_byte(&self, _: u32, _: u16) -> u8 { 0 }
            fn orientation(&self, _: u32) -> [f32; 3] { [1.0, 0.0, 0.0] }
            fn assured_hit(&self, _: u32) -> i32 { 0 }
            fn assured_deflection(&self, _: u32) -> (i32, i32) { (0, 0) }
            fn throwing_lightsaber(&self, _: u32) -> i32 { 0 }
            fn casting_spell(&self, _: u32) -> i32 { -1 }
            fn client_facing(&self, _: u32) -> Answer<Option<[f32; 3]>> { Ok(None) }
            fn effect_int_count(&self, e: u32) -> i32 { self.inner.effect_int_count(e) }
            fn set_effect_int(&mut self, _: u32, _: usize, _: i32) {}
            fn remove_effect_by_id(&mut self, _: u32, _: u64) -> Answer<()> { Ok(()) }
            fn effect_id(&self, _: u32) -> u64 { 1 }
            fn damage_immunity_by_flags(&self, _: u32, _: u16) -> Answer<i8> { Ok(0) }
            fn object_max_hit_points(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn hit_points_alone(&self, _: u32) -> Answer<i16> { Ok(50) }
            fn set_hit_points_field(&mut self, _: u32, _: i32) {}
            fn min_one_hp(&self, _: u32) -> u32 { 0 }
            fn bonus_hit_points(&self, _: u32) -> i16 { 0 }
            fn set_bonus_hit_points(&mut self, _: u32, _: i32) {}
            fn object_breakable(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn object_is_item(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn item_breaks_objects(&self, _: u32) -> u32 { 0 }
            fn is_player_creature(&self, _: u32) -> Answer<bool> { Ok(false) }
            fn temporary_hit_points_start(&self, _: u32) -> u16 { 0 }
            fn set_flat_damage_bonus(&mut self, _: u32, _: i8) {}
            fn set_last_special(&mut self, _: u32, _: u32) {}
            fn set_last_result_class(&mut self, _: u32, _: u32) {}
            fn last_result_class(&self, _: u32) -> i32 { 0 }
            fn animation_kind(&self, _: u32) -> u32 { 0 }
            fn strength_modifier(&self, _: u32) -> i8 { 0 }
            fn effect_object_id(&self, _: u32, _: usize) -> Answer<u32> { Ok(INVALID_OBJECT) }
            fn spell_cast_time(&self, _: i32) -> Answer<i32> { Ok(1000) }
            fn effect_subtype(&self, _: u32) -> Answer<u16> { Ok(0) }
            fn appearance_row(&self, _: u32) -> Answer<u16> { Ok(0) }
            fn animation_dword(&self, _: u32) -> u32 { 0 }
        }
        impl History for DeathMock {
            fn history_len(&self, _: u32) -> i32 { 0 }
            fn history_first(&self, _: u32) -> Answer<Vec<u8>> { Err(Left) }
            fn history_push(&mut self, _: u32, _: &[u8]) -> Answer<()> { Ok(()) }
            fn history_pop_front(&mut self, _: u32) -> Answer<()> { Ok(()) }
        }
        impl Calls for DeathMock {
            fn creature_by_object_id(&self, _: u32) -> Answer<Option<u32>> { Ok(None) }
            fn on_hit_properties(&mut self, _: u32, _: u32, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn on_hit_visuals(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn voice_chat(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn ranged_delivery(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn attack_animation(&mut self, _: u32, _: u32, _: u32, _: u16, _: u32, _: u32) -> Answer<Vec<u8>> { Ok(Vec::new()) }
            fn weapon_discharge_row(&mut self, _: u32, _: u16) -> Answer<Vec<u8>> { Ok(Vec::new()) }
            fn apply_new_effect(&mut self, _: u32, _: NewEffect, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn immune_to_effect(&mut self, _: u32, _: u16, _: i32, _: u32) -> Answer<bool> { Ok(false) }
            fn release_orientation_lock(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn clear_all_actions(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn note_temp_killed(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn award_kill_experience(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn join_first_faction(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn end_combat_round(&mut self, _: u32, _: u32) -> Answer<()> { Ok(()) }
            fn run_script(&mut self, _: u32, _: u8) -> Answer<()> { Ok(()) }
            fn set_animation(&mut self, _: u32, _: u16) -> Answer<()> { Ok(()) }
            fn auto_close_panels(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn update_action_queue(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn encounter_remove(&mut self, c: u32, enc: u32) -> Answer<bool> {
                self.removed.push((c, enc));
                Ok(true)
            }
            fn death_auto_pause(&mut self, _: u32) -> Answer<()> { Ok(()) }
            fn player_death_gui(&mut self, _: u32) -> Answer<()> { Ok(()) }
        }
        let mut dm = DeathMock { inner: w, removed: Vec::new() };
        assert_eq!(death::apply_death(&mut dm, Some(0x10), Some(1), 0), Ok(1));
        assert_eq!(dm.removed, vec![(0x10, 0x90)], "encounter_remove must fire even when i0 == 0");
    }
}
