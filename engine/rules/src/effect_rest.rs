//! - type 7, regenerate: the world time into integers 2-3 (UpdateEffectList ticks
//! from them)
//! - the summon's and the party creature's removal: on
//! the creature in the effect's object 1
//! - type 57: on a player character, an instant effect of float 0 >= 0.1 becomes a
//! temporary type 0x39 effect lasting |6 / float 0| s
//! - type 82's removal, negative level: a class slot's drained levels given back
//! - type 74, darkness: an invisibility (0x2f) and a blindness (0x49) copy
//! - type 73's removal, blindness: the vision byte without the removed
//! bits, with the other blindness effects' back.
//!
//! What stays the game's (and why) is listed in, round 11.

use crate::effect_state::{Copied, Made, Plan, StateWorld, Step};
use crate::game_effect::DURATION_BITS;
use crate::{Answer, CreatureEffectField, Need};

// --- the types and constants -------------------------------------------------------------------

pub const TYPE_SUMMON: u16 = 6;
pub const TYPE_REGENERATE: u16 = 7;
pub const TYPE_FORCE_RESISTANCE_UP: u16 = 0x21;
pub const TYPE_FORCE_RESISTANCE_DOWN: u16 = 0x22;
pub const TYPE_57: u16 = 0x39;
pub const TYPE_TIME_STOP: u16 = 0x40;
pub const TYPE_BLINDNESS: u16 = 0x49;
pub const TYPE_DARKNESS: u16 = 0x4a;
pub const TYPE_80: u16 = 0x50;
pub const TYPE_81: u16 = 0x51;
pub const TYPE_NEGATIVE_LEVEL: u16 = 0x52;
pub const TYPE_PARTY_CREATURE: u16 = 0x59;

/// Clamped to `i8::MAX` (127) so storing into `combat_info_byte` never wraps negative.
pub const FORCE_RESISTANCE_MOST: i32 = 127;
/// The immunity Force resistance down asks.
pub const IMMUNITY_FORCE_RESISTANCE_DOWN: u8 = 0x1a;
/// The summon's removal takes the creature in the effect's object 1.
pub const SUMMON_OBJECT: usize = 1;
/// The object types 80 and 81 look at.
pub const OBJECT_CREATURE: u8 = 5;
pub const OBJECT_PLACEABLE: u8 = 9;
/// Type 80 on a placeable: CServerAIMaster::AddEventDeltaTime(0, 2000, the effect's creator, the
/// placeable, 11, 0).
pub const PLACEABLE_EVENT_DELAY: u32 = 2000;
pub const PLACEABLE_EVENT: u32 = 0xb;
/// Darkness's copies: invisibility with integer 0 = 2 and integer 1 = "any race", blindness with
/// integer 0 = 8.
pub const DARKNESS_INVISIBILITY: i32 = 2;
pub const DARKNESS_BLINDNESS: i32 = 8;
/// Type 57: float 0 at least 0.1; the made
/// effect lasts |6.0 / float 0| s.
pub const T57_LEAST: f64 = 0.100_000_001_490_116_12;
pub const T57_SPAN: f64 = 6.0;

/// The game functions round 11 calls that leave no read the plan makes: carried out by the world
/// (the runtime calls them at their addresses; tsl-world records them for the simulation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestCall<C> {
    /// on the creature : its actions cleared, a visual (type 30) applied to
    /// its area at its position, and the AI master's event 11 to destroy it (tsl-actions'
    /// object_ai.rs).
    Unsummon(C),
    TogglePause(u8),
    HoldTimeStop(u32),
    ReleaseTimeStop(u32),
    /// on the creature : a commandable creature's action 0x34.
    Action34(C),
    Action35(C, u32),
    /// CServerAIMaster::AddEventDeltaTime(0, delay, creator, target, kind, 0).
    QueueEvent { delay_ms: u32, creator: u32, target: u32, kind: u32 },
}

fn plan<O, C>(ret: u32, o: Option<O>, c: Option<C>, steps: Vec<Step<C>>) -> Plan<O, C> {
    Plan { ret, object: o, creature: c, steps }
}

fn done<O, C>(ret: u32) -> Plan<O, C> {
    plan(ret, None, None, Vec::new())
}

// --- the plans ---------------------------------------------------------------------------------

pub fn plan_regenerate<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    let (day, time) = w.world_time()?;
    // SetInteger doesn't check the index.
    w.effect_integer(e, 3)?;
    Ok(plan(0, Some(o), Some(c), vec![Step::OwnInt(2, day as i32), Step::OwnInt(3, time as i32)]))
}

pub fn plan_force_resistance_up<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let s = w.creature_stats(c);
    let mut amount = w.effect_integer(e.need()?, 0)?;
    if amount > FORCE_RESISTANCE_MOST {
        amount = FORCE_RESISTANCE_MOST;
    } else if amount < 0 {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    let mut steps = vec![Step::Field(CreatureEffectField::CombatDirty, 1)];
    let now = w.combat_info_byte(s.need()?, 3) as i8 as i32;
    if amount > now {
        steps.push(Step::ForceResistance { decrease: false, value: amount as u8 });
    }
    Ok(plan(0, Some(o), Some(c), steps))
}

pub fn plan_force_resistance_down<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    let s = w.creature_stats(c).need()?;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    if crate::stats::effect_immunity(w, s, IMMUNITY_FORCE_RESISTANCE_DOWN, creator)? {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    let mut amount = w.effect_integer(e, 0)?;
    if amount < 0 || w.object_plot(o) != 0 {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    if amount > FORCE_RESISTANCE_MOST {
        amount = FORCE_RESISTANCE_MOST;
    }
    let mut steps = vec![Step::Field(CreatureEffectField::CombatDirty, 1)];
    if (w.combat_info_byte(s, 4) as i8 as i32) <= amount {
        steps.push(Step::ForceResistance { decrease: true, value: amount as u8 });
    }
    Ok(plan(0, Some(o), Some(c), steps))
}

/// The removals' walk of the object's list from its start: the strongest other Force resistance
/// up (integer 0 of a 0x21) and the last other down (a 0x22), stopping past type 0x22. `other`
/// says which entries count (33's removal skips its effect by id for every entry, 34's by
/// pointer for the two types only).
fn force_resistance_walk<W: StateWorld + ?Sized>(w: &W, effects: &[W::Effect], other: impl Fn(W::Effect) -> Answer<bool>, by_id_first: bool) -> Answer<(i32, i32)> {
    let (mut best_up, mut best_down) = (0i32, 0i32);
    for &x in effects {
        if by_id_first && !other(x)? {
            continue;
        }
        let kind = w.effect_type(x);
        if kind == TYPE_FORCE_RESISTANCE_UP || kind == TYPE_FORCE_RESISTANCE_DOWN {
            if !by_id_first && !other(x)? {
                continue;
            }
            let v = w.effect_integer(x, 0)?.clamp(0, FORCE_RESISTANCE_MOST);
            if kind == TYPE_FORCE_RESISTANCE_DOWN {
                best_down = best_down.max(v);
            } else {
                best_up = best_up.max(v);
            }
        } else if kind > TYPE_FORCE_RESISTANCE_DOWN {
            break;
        }
    }
    Ok((best_up, best_down))
}

pub fn plan_force_resistance_up_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let effects = w.object_effects(o)?;
    let (best_up, _) = force_resistance_walk(w, &effects, |x| Ok(w.effect_id(x) != w.effect_id(e.need()?)), true)?;
    w.creature_stats(c).need()?;
    let steps = vec![Step::Field(CreatureEffectField::CombatDirty, 1), Step::ForceResistance { decrease: false, value: best_up as u8 }];
    Ok(plan(1, Some(o), Some(c), steps))
}

pub fn plan_force_resistance_down_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let effects = w.object_effects(o)?;
    let (_, best_down) = force_resistance_walk(w, &effects, |x| Ok(Some(x) != e), false)?;
    w.creature_stats(c).need()?;
    let steps = vec![Step::Field(CreatureEffectField::CombatDirty, 1), Step::ForceResistance { decrease: true, value: best_down as u8 }];
    Ok(plan(1, Some(o), Some(c), steps))
}

pub fn plan_summon_removal<W: StateWorld + ?Sized>(w: &W, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let id = w.effect_object(e.need()?, SUMMON_OBJECT);
    let Some(c) = w.creature_by_id(id)? else { return Ok(done(1)) };
    Ok(plan(1, Some(w.object_of(c)), Some(c), vec![Step::Rest(RestCall::Unsummon(c))]))
}

pub fn plan_time_stop<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let state = w.active_pause_state()?;
    let o = o.need()?;
    let c = w.object_creature(o)?;
    match state {
        0 => {
            let id = w.object_id(o);
            Ok(plan(0, Some(o), c, vec![Step::Rest(RestCall::HoldTimeStop(id)), Step::Rest(RestCall::TogglePause(1))]))
        }
        1 => {
            let e = e.need()?;
            let now = w.active_time(o)?;
            let expiry = w.expiry_after(now, w.effect_duration(e))?;
            let effects = w.object_effects(o)?;
            match effects.iter().position(|&x| w.effect_type(x) == TYPE_TIME_STOP) {
                Some(index) => Ok(plan(1, Some(o), c, vec![Step::ListedExpiry { index, expiry }])),
                None => Ok(plan(0, Some(o), c, Vec::new())),
            }
        }
        _ => Ok(done(0)),
    }
}

pub fn plan_time_stop_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let c = w.object_creature(o)?;
    let id = w.object_id(o);
    Ok(plan(1, Some(o), c, vec![Step::Rest(RestCall::TogglePause(1)), Step::Rest(RestCall::ReleaseTimeStop(id))]))
}

pub fn plan_type57<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let s = w.creature_stats(c).need()?;
    if w.is_pc(s) == 0 {
        return Ok(done(1));
    }
    let e = e.need()?;
    let mut steps = Vec::new();
    let float0 = w.effect_float(e, 0);
    let f = f32::from_bits(float0) as f64;
    if w.effect_subtype(e) & DURATION_BITS == crate::game_effect::DURATION_INSTANT && f >= T57_LEAST {
        let duration = ((T57_SPAN / f) as f32 as f64).abs() as f32;
        let made = Made { kind: TYPE_57, creator: Some(w.effect_creator(e)), duration_type: crate::effect_state::DURATION_TEMPORARY, magical: false, spell: None, int0: None, duration: Some(duration.to_bits()), keep_with_id: true };
        steps.push(Step::NewWithFloat { made, float0, loading });
    }
    Ok(plan(0, Some(o), Some(c), steps))
}

pub fn plan_type80<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    match w.object_type_byte(o) {
        OBJECT_CREATURE => {
            let c = w.object_creature(o)?.need()?;
            Ok(plan(1, Some(o), Some(c), vec![Step::ClearAllActions, Step::Rest(RestCall::Action35(c, 0))]))
        }
        OBJECT_PLACEABLE => {
            let creator = w.effect_creator(e.need()?);
            let target = w.object_id(o);
            Ok(plan(1, Some(o), None, vec![Step::Rest(RestCall::QueueEvent { delay_ms: PLACEABLE_EVENT_DELAY, creator, target, kind: PLACEABLE_EVENT })]))
        }
        _ => Ok(done(1)),
    }
}

pub fn plan_type81<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    if w.object_type_byte(o) != OBJECT_CREATURE {
        return Ok(done(1));
    }
    let c = w.object_creature(o)?.need()?;
    Ok(plan(1, Some(o), Some(c), vec![Step::ClearAllActions, Step::Rest(RestCall::Action34(c))]))
}

pub fn plan_negative_level_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let e = e.need()?;
    let slot = w.effect_integer(e, 1)? as u8;
    let s = w.creature_stats(c).need()?;
    let drained = crate::stats::class_drained_levels(w, s, slot) as i32;
    let value = drained.wrapping_sub(w.effect_integer(e, 0)?);
    Ok(plan(1, Some(o), Some(c), vec![Step::Drained { slot, value: value as u8 }]))
}

pub fn plan_darkness<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    let any = w.race_count()? as i32;
    // The copies have the effect's integers; SetInteger(1) must find one.
    w.effect_integer(e, 1)?;
    let steps = vec![
        Step::Copy { copy: Copied::of(crate::effect_state::TYPE_INVISIBILITY, &[(0, DARKNESS_INVISIBILITY), (1, any)]), loading },
        Step::Copy { copy: Copied::of(TYPE_BLINDNESS, &[(0, DARKNESS_BLINDNESS)]), loading },
    ];
    Ok(plan(0, Some(o), Some(c), steps))
}

pub fn plan_blindness_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    let own = e.need()?;
    let mut vision = !(w.effect_integer(own, 0)? as u32) & (w.creature_effect_field(c, CreatureEffectField::Vision) as u8 as u32);
    let s = w.creature_stats(c).need()?;
    let effects = w.object_effects(o)?;
    let mut i = w.effect_start(s, TYPE_BLINDNESS) as usize;
    while i < effects.len() {
        let x = effects[i];
        let kind = w.effect_type(x);
        if kind > TYPE_BLINDNESS {
            break;
        }
        if kind == TYPE_BLINDNESS && x != own {
            vision |= w.effect_integer(x, 0)? as u32;
        }
        i += 1;
    }
    Ok(plan(1, Some(o), Some(c), vec![Step::Field(CreatureEffectField::Vision, vision & 0xff)]))
}

// --- performing what round 11 adds -------------------------------------------------------------

/// The steps of a plan whose object isn't a creature (time stop, type 80 on a placeable): only the
/// steps that need no creature are there.
pub fn perform_object<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, steps: &[Step<W::Creature>]) -> Answer<()> {
    for step in steps {
        match step {
            Step::Rest(call) => w.rest_call(call.clone())?,
            Step::ListedExpiry { index, expiry } => listed_expiry(w, o, *index, *expiry)?,
            // Round 12 (effect_last.rs): 115 on a placeable or a trigger, 116 on any object.
            Step::RemoveById(id) => {
                w.remove_effect_by_id_nested(o, *id)?;
            }
            Step::Last(step) => crate::effect_last::perform_last(w, o, None, None, step)?,
            // Round 13 (effect_spawn.rs): 79 and its removal on a placeable.
            Step::Spawn(step) => crate::effect_spawn::perform_spawn_step(w, o, None, step)?,
            _ => return Err(crate::Left),
        }
    }
    Ok(())
}

/// SetExpiryTime on the effect at `index` of the object's list.
pub fn listed_expiry<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, index: usize, expiry: [u32; 2]) -> Answer<()> {
    let x = *w.object_effects(o)?.get(index).need()?;
    w.set_effect_expiry(x, expiry);
    Ok(())
}

/// A new effect as `Made` says, its float 0 set, applied (type 57's).
pub fn apply_made_with_float<W: StateWorld + ?Sized>(w: &mut W, target: W::Object, made: &Made, float0: u32, loading: u32) -> Answer<()> {
    let x = w.new_effect_with_id()?;
    if let Some(id) = made.creator {
        w.set_effect_creator(x, id)?;
    }
    let subtype = w.effect_subtype(x) & !DURATION_BITS | made.duration_type;
    w.set_effect_subtype(x, subtype);
    w.set_effect_type(x, made.kind);
    w.set_effect_float(x, 0, float0);
    if let Some(bits) = made.duration {
        w.set_effect_duration(x, bits);
    }
    w.apply_effect_nested(target, x, loading, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect_state::Handler;

    #[test]
    fn round_11_is_the_tables_entries() {
        let (apply, remove) = crate::effect_small::handler_tables();
        for h in Handler::ALL.into_iter().filter(|h| h.round11()) {
            let (types, is_apply) = h.types();
            for &k in types {
                let table = if is_apply { apply } else { remove };
                assert_eq!(table[k as usize], h.address(), "{h:?} type {k}");
            }
        }
        // The summon's removal is 89's too.
        assert_eq!(remove[TYPE_SUMMON as usize], remove[TYPE_PARTY_CREATURE as usize]);
        assert_eq!(Handler::of(TYPE_PARTY_CREATURE, false), Some(Handler::SummonRemove));
        // Darkness's removal is the do-nothing, regenerate, 80 and 81 have none.
        assert_eq!(remove[TYPE_DARKNESS as usize], 0x59f6f0);
        for k in [TYPE_REGENERATE, TYPE_80, TYPE_81] {
            assert_eq!(remove[k as usize], 0);
        }
    }

    #[test]
    fn type_57_lasts_six_over_float_0_in_floats() {
        // 6 / 0.7 at double precision rounded to a float, then its fabs.
        let f = 0.7f32;
        let expect = ((6.0f64 / f as f64) as f32).abs();
        assert_eq!(((T57_SPAN / f as f64) as f32 as f64).abs() as f32, expect);
        // The bound is the float 0.1 widened: 0.1f itself passes, the next float down doesn't.
        assert!(0.1f32 as f64 >= T57_LEAST);
        assert!((f32::from_bits(0.1f32.to_bits() - 1) as f64) < T57_LEAST);
    }
}
