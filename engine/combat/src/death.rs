//! The handler is `(list handler, object, effect, loading game)` and answers 1: the
//! effect is never kept. A door or a placeable (the rules' worlds hold creatures only) is Left
//! and so is every read the game does unchecked past what the effect has. Not standalone, with
//! reasons: the debug log line (a timestamp and the creature's name, built and dropped: it has
//! no effect); and the draw of `rand` that ends the creature's path is made (it moves the
//! seed) though its value only chooses a string nothing reads.

use tsl_rules::effect_extra::is_beam;
use tsl_rules::game_effect::script_type;
use tsl_rules::{Answer, Left, Need, stats};

use crate::creature_field::{AMBIENT_STATE, ENCOUNTER, ENCOUNTER_LEFT, FIELD_1C0, IS_DESTROYABLE, LAST_KILLER, STATE_FLAGS};
use crate::round::{INVALID, round_of};
use crate::*;

/// The creature's script slot for dying.
pub const SCRIPT_DEATH: u8 = 10;
/// Feedback message 0x7f: the immunity that kept a magical death off.
const FEEDBACK_DEATH_IMMUNE: u16 = 0x7f;
/// The immunity is asked for.
const IMMUNITY_DEATH_MAGIC: u8 = 0x20;
/// The duration types (an effect's subtype & 7) a death leaves alone: 4 and 3.
const KEPT_DURATIONS: [u16; 2] = [4, 3];
/// The hit points a dead creature is left with.
const DEAD_HIT_POINTS: i32 = -11;
/// The standing animation; the ambient states the death picks from (3 or 4) and the form bytes
/// that keep theirs; the animations that turn a pick into 0xe.
const ANIMATION_STAND: u16 = 10000;
const AMBIENT_FORMS_KEPT: [u32; 3] = [3, 4, 0xe];
const AMBIENT_REPLACED_BY: u32 = 0xe;
const AMBIENT_ANIMATIONS: [u32; 3] = [0x279b, 0x2785, 0x28a0];
/// The visual a death with integer 0 set plays, and the voice chat it broadcasts.
const DEATH_VISUAL: i32 = 0x1773;
const VOICE_DEATH: u32 = 0x10;
/// removefxondeath.2da's row value that stands for beams: a visual effect that is one.
const ROW_BEAM_VISUALS: i32 = 0x15;
/// AI event types: a CScriptEvent (10) and the object's destruction (11), and the script event
/// type a dying party member signals the module with.
const EVENT_SCRIPT: u32 = 10;
const EVENT_DESTROY: u32 = 11;
const SCRIPT_EVENT_TYPE: u16 = 10;
/// The seconds the destruction waits when appearance.2da has no DestroyObjectDelay.
const DEFAULT_DESTROY_DELAY: f32 = 3.0;
/// The most effects the removal walk goes through before the world is declared stuck (a removal
/// that leaves its effect there would loop for ever in the game).
const REMOVAL_STEPS: usize = 100_000;

fn int_of<W: CombatWorld + ?Sized>(w: &W, e: W::Effect, i: usize) -> Answer<i32> {
    if i as i32 >= w.effect_int_count(e) {
        return Err(Left);
    }
    Ok(w.effect_int(e, i))
}

/// How the creature's part of the handler ended.
enum Ended {
    /// Went through to the end: `rand` is drawn.
    Dead,
    /// A magical death its immunity turned away: no more is done.
    Immune,
}

/// Type 19 (OnApplyDeath) on an object; never kept.
pub fn apply_death<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
    let mut stage = "arguments";
    let answer = death_stages(w, o, e, loading, &mut stage);
    if answer.is_err() {
        w.left_at(stage);
    }
    answer
}

/// The handler's body; `stage` names the step it is in, for the reason a call is left.
fn death_stages<W: CombatWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32, stage: &mut &'static str) -> Answer<u32> {
    let (o, e) = (o.need()?, e.need()?);
    let creator = w.effect_creator(e);
    *stage = "plot or never below 1";
    if w.object_plot(o) != 0 {
        return Ok(1);
    }
    if w.min_one_hp(o) != 0 {
        hp::set_current_hit_points(w, o, 1);
        return Ok(1);
    }
    *stage = "not a creature (a door or a placeable)";
    let Some(c) = w.object_creature(o)? else { return Err(Left) };
    *stage = "unlock and clear the actions";
    w.release_orientation_lock(c)?;
    w.clear_all_actions(c, 1)?;
    let killer = w.creature_by_object_id(creator)?;
    // A creature already dead (its AI state word cleared) goes no further.
    if w.creature_field(c, STATE_FLAGS) != 0
        && let Ended::Immune = dying(w, o, c, e, creator, killer, loading, stage)?
    {
        return Ok(1);
    }
    *stage = "closing rand()";
    rand(w)?;
    Ok(1)
}

/// Step 3: the creature (whose AI state word isn't 0) dies.
#[allow(clippy::too_many_arguments)]
fn dying<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object, c: W::Creature, e: W::Effect, creator: u32, killer: Option<W::Creature>, loading: u32, stage: &mut &'static str) -> Answer<Ended> {
    let id = w.creature_id(c);
    *stage = "temp killed note";
    w.note_temp_killed(c)?;
    *stage = "spell immunity";
    if w.effect_subtype(e)? & 0x18 == 8 {
        let s = w.creature_stats(c).need()?;
        if stats::effect_immunity(w, s, IMMUNITY_DEATH_MAGIC, killer)? && w.effect_spell(e) != -1 {
            let message = Message::new(0).object(0, id);
            if let Some(k) = killer {
                w.send_feedback(k, FEEDBACK_DEATH_IMMUNE, Some(message.clone()));
            }
            w.send_feedback(c, FEEDBACK_DEATH_IMMUNE, Some(message));
            return Ok(Ended::Immune);
        }
    }
    // The destroy delay is read up front: nothing the handler does changes the table or the
    // creature's appearance, and a Left must come before the first thing that can't be undone.
    *stage = "destroy delay";
    let delay_ms = destroy_delay(w, c)?;
    *stage = "integers";
    let mut i0 = int_of(w, e, 0)?;
    let i2 = int_of(w, e, 2)?;
    *stage = "killer, experience and faction";
    w.set_creature_field(c, LAST_KILLER, creator);
    if i2 == 0 {
        w.award_kill_experience(c)?;
    }
    if w.party_member(c) == 0 {
        w.join_first_faction(c)?;
    }
    if w.creature_field(c, IS_DESTROYABLE) == 0 {
        i0 = 0;
    }
    *stage = "end of the combat round";
    w.end_combat_round(c, 0)?;
    let round = round_of(w, c)?;
    w.round_set(round, RoundValue::EngagedTarget, INVALID);
    *stage = "OnDeath script";
    w.run_script(c, SCRIPT_DEATH)?;
    *stage = "ambient animation";
    if !AMBIENT_FORMS_KEPT.contains(&w.creature_field(c, AMBIENT_STATE)) {
        let draw = rand(w)?;
        set_ambient_state(w, c, if draw & 1 == 0 { 4 } else { 3 });
        w.set_animation(c, ANIMATION_STAND)?;
    }
    *stage = "state and hit points";
    w.set_creature_field(c, FIELD_1C0, 0);
    w.set_creature_field(c, STATE_FLAGS, 0);
    drop_to_dead(w, o)?;
    w.auto_close_panels(c)?;
    w.update_action_queue(c)?;
    *stage = "effects";
    remove_effects(w, o, c)?;
    drop_to_dead(w, o)?;
    *stage = "destruction events";
    schedule_destruction(w, o, c, id, creator, i0, i2, delay_ms, loading, stage)?;
    *stage = "voice chat";
    w.voice_chat(c, VOICE_DEATH)?;
    *stage = "client interface";
    w.death_auto_pause(c)?;
    w.player_death_gui(c)?;
    Ok(Ended::Dead)
}

/// GetCurrentHitPoints(1) above -11: SetCurrentHitPoints(-11) (the object isn't kept alive:
/// step 1 went by it).
fn drop_to_dead<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object) -> Answer<()> {
    if w.hit_points_alone(o)? as i32 > DEAD_HIT_POINTS {
        hp::set_current_hit_points(w, o, DEAD_HIT_POINTS);
    }
    Ok(())
}

/// CSWSCreature::SetAmbientAnimationState(state): a 3 or a 4 becomes 0xe while the
/// animation is one of three; stored in the form byte.
fn set_ambient_state<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, state: u32) {
    let mut state = state;
    if matches!(state, 3 | 4) && AMBIENT_ANIMATIONS.contains(&w.animation_dword(c)) {
        state = AMBIENT_REPLACED_BY;
    }
    w.set_creature_field(c, AMBIENT_STATE, state);
}

/// appearance.2da's DestroyObjectDelay for the creature's appearance (3.0 s where the cell isn't
/// found) in milliseconds: the product is stored as a float and truncated.
fn destroy_delay<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<i32> {
    let row = w.appearance_row(c)?;
    let (value, found) = w.float_entry(Table::Appearance, row as i32, c"DestroyObjectDelay")?;
    let seconds = if found { value } else { DEFAULT_DESTROY_DELAY };
    let ms = (seconds as f64 * 1000.0) as f32;
    Ok(ms as i64 as i32)
}

/// The walk over the creature's effects from index 0: duration types 4 and 3 and the effects
/// IsEffectToIgnoreOnDeath names stay; any other is removed by id and the walk starts over.
fn remove_effects<W: CombatWorld + ?Sized>(w: &mut W, o: W::Object, c: W::Creature) -> Answer<()> {
    let mut i = 0usize;
    let mut steps = 0usize;
    while (i as i32) < w.effect_count(c) {
        steps += 1;
        if steps > REMOVAL_STEPS {
            return Err(Left);
        }
        let x = w.effect(c, i);
        if KEPT_DURATIONS.contains(&(w.effect_subtype(x)? & 7)) || ignored_on_death(w, x)? {
            i += 1;
        } else {
            let id = w.effect_id(x);
            w.remove_effect_by_id(o, id)?;
            i = 0;
        }
    }
    Ok(())
}

/// CSWSEffectListHandler::IsEffectToIgnoreOnDeath(effect): a row of
/// removefxondeath.2da whose EffectType is the effect's script constant, or is 0x15 for a
/// visual effect (type 30) that is a beam.
pub fn ignored_on_death<W: CombatWorld + ?Sized>(w: &W, x: W::Effect) -> Answer<bool> {
    let rows = w.table_rows(Table::RemoveFxOnDeath)?;
    for row in 0..rows {
        let (value, found) = w.int_entry(Table::RemoveFxOnDeath, row, c"EffectType")?;
        if !found {
            continue;
        }
        let value = value.need()?;
        let constant = script_type(w.effect_type(x), || int_of(w, x, 0).ok()).need()?;
        if constant == value {
            return Ok(true);
        }
        if value == ROW_BEAM_VISUALS && w.effect_type(x) == effect_type::VISUAL && is_beam(int_of(w, x, 0)? as u16) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The queue's part of a death: a party member at no hit points signals the module; anything
/// else with integer 0 clear is destroyed after the delay; with it set, the creature plays a
/// visual first and leaves its encounter's active count.
#[allow(clippy::too_many_arguments)]
fn schedule_destruction<W: CombatWorld + ?Sized>(w: &mut W, _o: W::Object, c: W::Creature, id: u32, creator: u32, i0: i32, i2: i32, delay_ms: i32, loading: u32, stage: &mut &'static str) -> Answer<()> {
    if w.party_member(c) != 0 && w.current_hit_points(c)? < 1 {
        let module = w.module_id()?;
        return w.add_event(0, 0, id, module, EVENT_SCRIPT, EventData::ScriptEvent(SCRIPT_EVENT_TYPE));
    }
    if i0 == 0 {
        if i2 == 0 {
            w.add_event(0, delay_ms as u32, creator, id, EVENT_DESTROY, EventData::Value(0))?;
        }
        return Ok(());
    }
    *stage = "death visual";
    let visual = NewEffect::new(effect_type::VISUAL, INVALID).int(0, DEATH_VISUAL);
    w.apply_new_effect(c, visual, loading, 0)?;
    if i2 == 0 {
        w.add_event(0, delay_ms as u32, creator, id, EVENT_DESTROY, EventData::Value(0))?;
    }
    *stage = "encounter";
    let encounter = w.creature_field(c, ENCOUNTER);
    if encounter != INVALID && w.encounter_remove(c, encounter)? {
        w.set_creature_field(c, ENCOUNTER_LEFT, 1);
    }
    Ok(())
}
