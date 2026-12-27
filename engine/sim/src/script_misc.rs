//! Script routines that read or write a field of one object, or ask the area one question
//! answered over tsl-world as the game answers them. The DLL's world.rs / queries.rs read the
//! same fields from the game's memory (checked live there); each routine's handler address is
//! on its arm. The replays are the check here: `tours` / `scripts replay` count each routine's
//! answers against the recordings.
//!
//! - **The caller's fields**: GetTotalDamageDealt (the damage of the last damage effect, by
//! type, that tsl-combat's damage handler left in the creature).
//! - **An object's flags**: SetMinOneHP, SetPlotFlag.
//! - **A creature's numbers**: GetXP, SetBonusForcePoints and AddBonusForcePoints
//! ModifyFortitudeSavingThrowBase / ModifyReflexSavingThrowBase / ModifyWillSavingThrowBase.
//! - **A location**: GetFacingFromLocation.
//! - **A trap's** (a trigger's, a placeable's or a door's): GetIsTrapped, GetTrapDisarmable
//! GetTrapDetectable, GetTrapOneShot, GetTrapBaseType, GetTrapCreator, and
//! GetOwnerDemolitionsSkill.
//! - **Effects taken off**: ClearAllEffects ( on the caller: every effect that
//! isn't permanent or innate, immediately), RemoveEffect and RemoveEffectByID (the matching
//! effects are hidden from scripts at once and a REMOVE_EFFECT event, due now, takes them off
//! by their id: `remove_effect_event`, delivered by `Runner::deliver`).
//! - **A sound object's**: SoundObjectPlay, SoundObjectStop and SoundObjectFadeAndStop (its
//! active flag; the playing and the fade are the clients').
//! - **A creature's**: GetBlockingCreature and GetFoundEnemyCreature (the creature last walked
//! around and the hostile one a dispatched failed on, in the creature's path request)
//! IsStealthed (the activity bit), GetHasSkill (tsl-rules' can-use-skill), GetSpellTarget and
//! GetHealTarget / SetHealTarget (fields of the creature the combat round keeps)
//! GetCombatActionsPending (its action queue has a head), ChangeToStandardFaction (the
//! faction a creature, placeable or trigger belongs to).
//! - **The area's**: HasLineOfSight (CSWSArea::ClearLineOfSight, no list mode)
//! GetRandomDestination (two rand calls for a point round the creature, and tries that
//! TestDirectLine reaches).
//! - **The server's**: GetGameDifficulty, GetSpellBaseForcePointCost (spells.2da's row).
//!
//! What is left (`Answer::NotModelled`): an object the simulation doesn't have as a creature
//! where the game would read its fields, and the damage dealt of an object that isn't a creature.

use tsl_combat::CreatureField;
use tsl_nwscript::commands::{INVALID, kind};
use tsl_nwscript::vm::Value;
use tsl_rules::game_effect::GameEffect;
use tsl_rules::{Creatures, Effects, Left, Need};
use tsl_world::ObjectId;
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::events::Data;
use crate::script::{Answer as HostAnswer, Engine, Observer, Runner};

const NOT_MODELLED: fn(&'static str) -> HostAnswer = HostAnswer::NotModelled;

/// The routines this module answers.
pub const ROUTINES: &[&str] = &[
    "GetTotalDamageDealt",
    "GetBlockingCreature",
    "GetFoundEnemyCreature",
    "IsStealthed",
    "GetHasSkill",
    "SetMinOneHP",
    "GetGameDifficulty",
    "HasLineOfSight",
    "GetSpellTarget",
    "GetHealTarget",
    "SetHealTarget",
    "GetCombatActionsPending",
    "GetSpellBaseForcePointCost",
    "ChangeToStandardFaction",
    "ChangeFaction",
    "AdjustReputation",
    "SetPlotFlag",
    "GetXP",
    "SetBonusForcePoints",
    "AddBonusForcePoints",
    "ModifyFortitudeSavingThrowBase",
    "ModifyReflexSavingThrowBase",
    "ModifyWillSavingThrowBase",
    "GetFacingFromLocation",
    "GetRandomDestination",
    "SoundObjectPlay",
    "SoundObjectStop",
    "SoundObjectFadeAndStop",
    "GetIsTrapped",
    "GetTrapDisarmable",
    "GetTrapDetectable",
    "GetTrapOneShot",
    "GetTrapBaseType",
    "GetTrapCreator",
    "GetOwnerDemolitionsSkill",
    "ClearAllEffects",
    "RemoveEffect",
    "RemoveEffectByID",
    "RemoveEffectByExactMatch",
    // srv-cre-script-creatures (tsl-nwscript's creature_routines / item_routines).
    "GetGoldPieceValue",
    "GetItemACValue",
    "GetHasFeatEffect",
    "GetPlaceableIllumination",
    "SetMaxHitPoints",
    "GetEncounterActive",
    "SetEncounterActive",
    "GetEncounterSpawnsMax",
    "SetEncounterSpawnsMax",
    "GetEncounterSpawnsCurrent",
    "SetEncounterSpawnsCurrent",
    "SetEncounterDifficulty",
    "GetEncounterDifficulty",
    "GetFirstAttacker",
    "GetNextAttacker",
    // The door script a_plasmachk's (and every item property check's).
    "GetItemHasItemProperty",
    // Scripted mid-area autosave (e.g. before boss fights and ambushes).
    "DoSinglePlayerAutoSave",
];

/// CSWSCreature bit 0: stealth mode on (the creature's activity flags).
const MODE_STEALTH: u32 = 1;

fn push_int(v: i32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Int(v)])
}

fn push_object(v: u32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Object(v)])
}

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn object(args: &[Value], i: usize) -> Option<u32> {
    match args.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

/// Three floats from `i`: a vector argument.
fn vector(args: &[Value], i: usize) -> Option<[f32; 3]> {
    let f = |k: usize| match args.get(i + k)? {
        Value::Float(v) => Some(*v),
        _ => None,
    };
    Some([f(0)?, f(1)?, f(2)?])
}

/// One of `ROUTINES`, answered for `me` (OBJECT_SELF); None for another routine.
pub fn answer(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    if !ROUTINES.contains(&routine) {
        return None;
    }
    Some(arm(runner, observer, me, routine, args).unwrap_or(NOT_MODELLED("arguments of unexpected types")))
}

fn arm(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    Some(match routine {
        "GetTotalDamageDealt" => total_damage_dealt(runner, me),
        "GetBlockingCreature" => path_object(runner, object(args, 0)?, crate::walk::AVOIDED),
        "GetFoundEnemyCreature" => path_object(runner, object(args, 0)?, crate::walk::PATH_FAILED_ON),
        // IsStealthed: the creature's activity flags bit 0; 0 for anything
        // that isn't a creature.
        "IsStealthed" => {
            let id = object(args, 0)?;
            push_int((runner.creature_of(id).is_some() && crate::combat::field(runner, id, tsl_combat::cast::field::ACTIVITY_1120) & MODE_STEALTH != 0) as i32)
        }
        "GetHasSkill" => has_skill(runner, int(args, 0)?, object(args, 1)?),
        "SetMinOneHP" => set_min_one_hp(runner, object(args, 0)?, int(args, 1)?),
        // GetGameDifficulty: the client options' difficulty byte, which the server
        // reads the same setting of (0 easy, 1 normal, 2 hard).
        "GetGameDifficulty" => push_int(runner.server.rules.difficulty as i32),
        "HasLineOfSight" => has_line_of_sight(runner, me, vector(args, 0)?, vector(args, 3)?, [object(args, 6)?, object(args, 7)?]),
        "GetSpellTarget" => creature_object(runner, object(args, 0)?, SPELL_TARGET),
        "GetHealTarget" => creature_object(runner, object(args, 0)?, HEAL_TARGET),
        "SetHealTarget" => {
            let (healer, target) = (object(args, 0)?, object(args, 1)?);
            set_creature_field(runner, healer, HEAL_TARGET, target);
            HostAnswer::Push(Vec::new())
        }
        "GetCombatActionsPending" => {
            let id = object(args, 0)?;
            push_int((runner.creature_of(id).is_some() && runner.server.state(id).is_some_and(|s| !s.actions.nodes.is_empty())) as i32)
        }
        // GetSpellBaseForcePointCost: the spell's spells.2da row.
        // A spell that isn't in the array leaves the handler's local unwritten: left.
        "GetSpellBaseForcePointCost" => {
            let spell = usize::try_from(int(args, 0)?).ok();
            match spell.and_then(|i| runner.server.rules.rule_tables.as_ref()?.spells.get(i)) {
                Some(s) => push_int(s.force_cost as i32),
                None => NOT_MODELLED("a spell outside the spells array (the handler's local is unwritten)"),
            }
        }
        "ChangeToStandardFaction" => change_to_standard_faction(runner, observer, object(args, 0)?, int(args, 1)?),
        "ChangeFaction" => change_faction(runner, observer, object(args, 0)?, object(args, 1)?),
        "AdjustReputation" => adjust_reputation(runner, observer, object(args, 0)?, object(args, 1)?, int(args, 2)?),
        "SetPlotFlag" => set_object_field(runner, object(args, 0)?, "SetPlotFlag", |o, v| o.plot = v, int(args, 1)? as u32),
        // GetXP: the stats' experience; 0 for anything that isn't a creature.
        "GetXP" => {
            let id = object(args, 0)?;
            push_int(runner.creature_of(id).map_or(0, |c| c.data.stats.experience as i32))
        }
        // SetBonusForcePoints and AddBonusForcePoints: the creature's
        // set or added to (the in-game notice for the creature the player controls is
        // the client's).
        "SetBonusForcePoints" | "AddBonusForcePoints" => {
            let (id, value) = (object(args, 0)?, int(args, 1)?);
            if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                let c = &mut c.data;
                c.bonus_force_points = if routine == "AddBonusForcePoints" { c.bonus_force_points.wrapping_add(value as u32) } else { value as u32 };
            }
            HostAnswer::Push(Vec::new())
        }
        "ModifyFortitudeSavingThrowBase" | "ModifyReflexSavingThrowBase" | "ModifyWillSavingThrowBase" => {
            let (id, change) = (object(args, 0)?, int(args, 1)?);
            if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                let stats = &mut c.data.stats;
                let byte = match routine {
                    "ModifyFortitudeSavingThrowBase" => &mut stats.fort_bonus,
                    "ModifyReflexSavingThrowBase" => &mut stats.ref_bonus,
                    _ => &mut stats.will_bonus,
                };
                *byte = byte.wrapping_add(change as u8);
            }
            HostAnswer::Push(Vec::new())
        }
        // GetFacingFromLocation: atan2 of the orientation's y and x in double, stored
        // as a float, times 180 / pi, stored as a float (no turn into 0..360).
        "GetFacingFromLocation" => {
            let Some(Value::Engine(crate::script::ENGINE_LOCATION, handle)) = args.first() else { return None };
            match runner.engine_value(*handle) {
                Some(Engine::Location { orientation, .. }) if !(orientation[0].is_nan() || orientation[1].is_nan()) => {
                    let angle = (orientation[1] as f64).atan2(orientation[0] as f64) as f32;
                    HostAnswer::Push(vec![Value::Float((angle as f64 * tsl_nwscript::builtins::RADIANS_TO_DEGREES) as f32)])
                }
                _ => NOT_MODELLED("a location the facing can't be worked out from"),
            }
        }
        "GetRandomDestination" => random_destination(runner, object(args, 0)?, int(args, 1)?),
        // GetGoldPieceValue: an item's GetCost (tsl-items' item_cost), 0 for anything else.
        "GetGoldPieceValue" => {
            use tsl_nwscript::commands::item_routines::{self as routine_ops, ItemReads, Property};
            struct Costs<'a>(crate::items::SimItems<'a>);
            impl ItemReads for Costs<'_> {
                fn item_cost(&self, id: u32) -> Option<Option<u32>> {
                    if tsl_items::World::kind(&self.0, id) != Some(tsl_items::Kind::Item) {
                        return Some(None);
                    }
                    tsl_items::World::item_cost(&self.0, id).ok().map(Some)
                }
                fn item_armour(&self, _: u32) -> Option<Option<(i32, Vec<Property>)>> {
                    None
                }
            }
            let costs = Costs(crate::items::SimItems::new(runner));
            routine_ops::gold_piece_value(&costs, object(args, 0)?).map_or(NOT_MODELLED("an item whose cost the simulation can't work out"), push_int)
        }
        // GetItemHasItemProperty: an active property (CSWSItem::GetActiveProperty) whose
        // upgrade slot is none (0xff) or one the item has
        // is of the type, else any property of the passive list is; 0 for no item.
        "GetItemHasItemProperty" => {
            let (id, property) = (object(args, 0)?, int(args, 1)?);
            let has = crate::host::find_item(&runner.server, id).is_some_and(|item| {
                let usable = |slot: u8| slot == 0xff || (1u32 << (slot & 0x1f)) & item.upgrades != 0;
                item.properties[0].iter().any(|p| usable(p.upgrade_type) && p.kind as i32 == property) || item.properties[1].iter().any(|p| p.kind as i32 == property)
            });
            push_int(has as i32)
        }
        // DoSinglePlayerAutoSave: sets CServerExoAppInternal so MainLoop writes slot 1 AUTOSAVE.
        "DoSinglePlayerAutoSave" => {
            runner.server.autosave_pending = true;
            HostAnswer::Push(Vec::new())
        }
        "GetItemACValue" => NOT_MODELLED("an item's armour class the simulation doesn't keep"),
        // GetHasFeatEffect: the feat's SpellId (CSWRules' feat +4) isn't in the
        // simulation's rule tables; an object without effects answers 0 either way.
        "GetHasFeatEffect" => {
            let id = object(args, 1)?;
            match runner.thing(id) {
                None if runner.object_kind(id).is_none() => push_int(0),
                Some(Thing::Creature(c)) if c.data.effects.is_empty() => push_int(0),
                _ => NOT_MODELLED("a feat's SpellId the simulation's rule tables don't keep"),
            }
        }
        // GetPlaceableIllumination: CSWSPlaceable::GetLightIsOn (tsl-world's).
        "GetPlaceableIllumination" => {
            let id = object(args, 0)?;
            match runner.thing(id) {
                Some(Thing::Placeable(p)) => push_int(p.light_is_on(&runner.server.rules) as i32),
                _ => push_int(0),
            }
        }
        // SetMaxHitPoints: creature_routines' writes on the object's CSWSObject.
        "SetMaxHitPoints" => {
            use tsl_nwscript::commands::creature_routines as routine_ops;
            let (id, hp) = (object(args, 0)?, int(args, 1)?);
            match runner.object_kind(id) {
                None | Some(kind::MODULE | kind::AREA) => {}
                Some(_) => {
                    let Some(thing) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) else {
                        return Some(NOT_MODELLED("SetMaxHitPoints on an object outside the area"));
                    };
                    let o = thing.object_mut();
                    for (at, v) in routine_ops::max_hit_points_writes(hp, o.min_one_hp != 0) {
                        match at {
                            routine_ops::SWS_MAX_HIT_POINTS => o.max_hp = v as u32,
                            _ => o.current_hp = v as u32,
                        }
                    }
                }
            }
            HostAnswer::Push(Vec::new())
        }
        "GetEncounterActive" | "GetEncounterSpawnsMax" | "GetEncounterSpawnsCurrent" | "GetEncounterDifficulty" => {
            let id = if !args.is_empty() { object(args, 0)? } else { INVALID };
            let v = match runner.thing(id) {
                Some(Thing::Encounter(e)) => match routine {
                    "GetEncounterActive" => e.active as i32,
                    "GetEncounterSpawnsMax" => e.respawns as i32,
                    "GetEncounterSpawnsCurrent" => e.current_spawns as i32,
                    _ => e.difficulty as i32,
                },
                _ => 0,
            };
            push_int(v)
        }
        "SetEncounterActive" | "SetEncounterSpawnsMax" | "SetEncounterSpawnsCurrent" | "SetEncounterDifficulty" => {
            let number = match routine {
                "SetEncounterActive" => 277,
                "SetEncounterSpawnsMax" => 279,
                "SetEncounterSpawnsCurrent" => 281,
                _ => 296,
            };
            let id = if args.len() > 1 { object(args, 1)? } else { INVALID };
            set_encounter(runner, observer, number, int(args, 0)?, id)
        }
        // GetFirstAttacker / GetNextAttacker: OBJECT_INVALID whatever the creature's
        // attacker list holds; the list itself is read by nothing else, so it
        // isn't kept.
        "GetFirstAttacker" | "GetNextAttacker" => push_object(tsl_nwscript::commands::creature_routines::ATTACKER_PUSHED),
        "SoundObjectPlay" | "SoundObjectStop" | "SoundObjectFadeAndStop" => {
            let id = object(args, 0)?;
            let pc = crate::dialogue::player_creature(runner);
            let player = runner.creature_of(pc).map(|_| pc).zip(runner.server.area.as_ref().map(|a| a.header.id.0));
            let crate::server::Server { area, presentation, .. } = &mut runner.server;
            if let Some(Thing::Sound(sound)) = area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                use tsl_world::area_objects_life as life;
                let mut clients = crate::presentation::SoundClients { player, sound: id, out: &mut presentation.sound_traffic };
                match routine {
                    "SoundObjectPlay" => life::sound_play(sound, &mut clients),
                    "SoundObjectStop" => life::sound_stop(sound, &mut clients),
                    _ => {
                        // : ROUND(seconds * 1000.0) with the control word set to truncate, the low dword (the standalone flow's
                        // truncate64_low in tsl-nwscript's presentation.rs).
                        let seconds = match args.get(1) {
                            Some(Value::Float(f)) => f64::from(*f) * 1000.0,
                            _ => 0.0,
                        };
                        let ms = if seconds.is_nan() || seconds >= 9_223_372_036_854_775_808.0 || seconds < -9_223_372_036_854_775_808.0 { 0 } else { seconds.trunc() as i64 as i32 };
                        life::sound_fade_and_stop(sound, &mut clients, ms as u32);
                    }
                }
            }
            HostAnswer::Push(Vec::new())
        }
        // The trap routines: the trigger's, the placeable's or
        // the door's field, the routine's default for any other object (0; -1 for the base type
        // OBJECT_INVALID for the creator, which only a trigger has).
        "GetIsTrapped" | "GetTrapDisarmable" | "GetTrapDetectable" | "GetTrapOneShot" | "GetTrapBaseType" | "GetTrapCreator" | "GetOwnerDemolitionsSkill" => {
            trap_field(runner, routine, object(args, 0)?)
        }
        "ClearAllEffects" => clear_all_effects(runner, observer, me),
        "RemoveEffect" => {
            let wanted = match args.get(1)? {
                Value::Engine(crate::script::ENGINE_EFFECT, 0) => GameEffect::new(0, 1),
                Value::Engine(crate::script::ENGINE_EFFECT, h) => match runner.engine_value(*h)? {
                    Engine::Effect(e) => (**e).clone(),
                    _ => return None,
                },
                _ => return None,
            };
            mark_for_removal(runner, me, object(args, 0)?, |e| e.id == wanted.id)
        }
        // RemoveEffectByID: the effects whose first integer is the number.
        "RemoveEffectByID" => {
            let number = int(args, 1)?;
            mark_for_removal(runner, me, object(args, 0)?, |e| e.int(0) == Some(number))
        }
        // RemoveEffectByExactMatch: removes effects matching type, subtype, ints, floats, strings
        // (used by a_swapimplant for Mandalore's combat implants).
        "RemoveEffectByExactMatch" => {
            let wanted = match args.get(1)? {
                Value::Engine(crate::script::ENGINE_EFFECT, 0) => GameEffect::new(0, 1),
                Value::Engine(crate::script::ENGINE_EFFECT, h) => match runner.engine_value(*h)? {
                    Engine::Effect(e) => (**e).clone(),
                    _ => return None,
                },
                _ => return None,
            };
            mark_for_removal(runner, me, object(args, 0)?, |e| {
                e.kind == wanted.kind
                    && e.subtype == wanted.subtype
                    && e.ints == wanted.ints
                    && e.floats == wanted.floats
                    && e.strings == wanted.strings
            })
        }
        _ => return None,
    })
}

/// ClearAllEffects (on the calling object): from the end of its list
/// each effect that is not innate or permanent (duration types 4 and 3) and not of type 9 is
/// taken off (RemoveEffect: tsl-rules' lift), the scan starting again from the end of what is
/// left; a list that had effects leaves the object commandable. Only creatures hold
/// effects here. That is this simulation's own limit, not the game's: the engine applies effects to a
/// door or placeable too. ApplyEffectToObject answers "not modelled" for any object that is no
/// creature, so the list of a door or placeable the script runs on (101PER's prison door
/// 103PER's HK50AMBUSH placeable in a_101perjump) is empty here, and the function of an empty list
/// does nothing; the line it leaves says so. A creature the simulation holds no stats for is
/// declined, as before.
fn clear_all_effects(runner: &mut Runner, observer: &mut dyn Observer, me: u32) -> HostAnswer {
    match runner.object_kind(me) {
        None => return HostAnswer::Push(Vec::new()),
        Some(kind::CREATURE) if runner.creature_of(me).is_some() => {}
        Some(kind::CREATURE) => return NOT_MODELLED("the effects of a creature the simulation holds no stats for"),
        Some(_) => {
            if let Some(state) = runner.server.states.get_mut(&me) {
                state.looping_visuals.clear();
            }
            let line = format!(
                "ClearAllEffects on {}: cleared non-creature looping visuals (doors/placeables)",
                crate::action_log::who(runner, me)
            );
            crate::action_log::note_keyed(runner, (me, 0, "ClearAllEffects"), line);
            return HostAnswer::Push(Vec::new());
        }
    }
    let done = crate::combat::with_view(runner, observer, |v| -> tsl_rules::Answer<bool> {
        let o = ObjectId(me);
        let mut effects = v.object_effects(o)?;
        if effects.is_empty() {
            return Ok(false);
        }
        let (mut at, mut steps) = (effects.len(), 0);
        while at > 0 {
            at -= 1;
            let e = effects[at];
            if !matches!(v.effect_subtype(e) & 7, 3 | 4) && v.effect_type(e) != 9 {
                // The game's loop would never end on an effect that stays; this one gives up.
                steps += 1;
                if steps > MAX_CLEAR_STEPS {
                    return Err(Left);
                }
                tsl_rules::effect_list::remove_effect(v, o, e)?;
                effects = v.object_effects(o)?;
                at = effects.len();
            }
        }
        Ok(true)
    });
    match done {
        Some(Ok(had_effects)) => {
            if had_effects {
                runner.server.state_mut(me).commandable = true;
            }
            HostAnswer::Push(Vec::new())
        }
        _ => NOT_MODELLED("an effect the rules can't take off"),
    }
}

/// How many effects ClearAllEffects takes off before it declines (the game's loop has no end for
/// one whose removal is refused).
const MAX_CLEAR_STEPS: usize = 10_000;

/// RemoveEffect and RemoveEffectByID: each effect of the object's list that
/// `matches` is marked and a
/// REMOVE_EFFECT event with a copy of it is posted to the object from the caller, due now.
fn mark_for_removal(runner: &mut Runner, me: u32, target: u32, matches: impl Fn(&GameEffect) -> bool) -> HostAnswer {
    match runner.object_kind(target) {
        None | Some(kind::MODULE | kind::AREA) => return HostAnswer::Push(Vec::new()),
        Some(kind::CREATURE) if runner.creature_of(target).is_some() => {}
        Some(_) => return NOT_MODELLED("the effects of an object that isn't a creature"),
    }
    let Some(Thing::Creature(creature)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(target))) else {
        return NOT_MODELLED("a creature outside the area");
    };
    let mut found = Vec::new();
    for e in creature.data.effects.iter_mut() {
        if matches(&e.data) {
            e.data.with_id = 0;
            found.push(e.data.clone());
        }
    }
    for e in found {
        let s = &mut runner.server;
        s.events.add_delta(&s.clock, 0, 0, me, target, crate::events::kind::REMOVE_EFFECT, Data::Effect(Box::new(e)));
    }
    HostAnswer::Push(Vec::new())
}

/// CSWSCreature::EventHandler's 0xe (REMOVE_EFFECT): RemoveEffectById on the effect's id.
pub fn remove_effect_event(runner: &mut Runner, object: u32, effect: GameEffect, observer: &mut dyn Observer) {
    if runner.creature_of(object).is_none() {
        return;
    }
    let _ = crate::combat::with_view(runner, observer, |v| tsl_rules::effect_list::remove_effect_by_id(v, ObjectId(object), effect.id));
}

/// The trap routines' answer for the object: its trap fields by kind.
fn trap_field(runner: &Runner, routine: &str, id: u32) -> HostAnswer {
    let thing = runner.server.area.as_ref().and_then(|a| a.objects.get(&ObjectId(id)));
    let default = match routine {
        "GetTrapBaseType" => -1,
        _ => 0,
    };
    if routine == "GetTrapCreator" {
        return push_object(match thing {
            Some(Thing::Trigger(t)) => t.creator,
            _ => INVALID,
        });
    }
    let value = match (routine, thing) {
        // An object the area doesn't hold that isn't one of the three kinds: the default. A trap
        // holder that exists but isn't in the area can't be read.
        (_, None) => match runner.object_kind(id) {
            Some(kind::TRIGGER | kind::PLACEABLE | kind::DOOR) => return NOT_MODELLED("a trap holder outside the area"),
            _ => default,
        },
        ("GetIsTrapped", Some(Thing::Trigger(t))) => t.is_trap as i32,
        ("GetIsTrapped", Some(Thing::Placeable(p))) => p.trap_flag as i32,
        ("GetIsTrapped", Some(Thing::Door(d))) => d.trap_flag as i32,
        ("GetTrapDisarmable", Some(Thing::Trigger(t))) => t.trap_disarmable as i32,
        ("GetTrapDisarmable", Some(Thing::Placeable(p))) => p.trap_disarmable as i32,
        ("GetTrapDisarmable", Some(Thing::Door(d))) => d.trap_disarmable as i32,
        ("GetTrapDetectable", Some(Thing::Trigger(t))) => t.trap_detectable as i32,
        ("GetTrapDetectable", Some(Thing::Placeable(p))) => p.trap_detectable as i32,
        ("GetTrapDetectable", Some(Thing::Door(d))) => d.trap_detectable as i32,
        ("GetTrapOneShot", Some(Thing::Trigger(t))) => t.trap_one_shot as i32,
        ("GetTrapOneShot", Some(Thing::Placeable(p))) => p.trap_one_shot as i32,
        ("GetTrapOneShot", Some(Thing::Door(d))) => d.trap_one_shot as i32,
        ("GetTrapBaseType", Some(Thing::Trigger(t))) => t.trap_type as i32,
        ("GetTrapBaseType", Some(Thing::Placeable(p))) => p.trap_type as i32,
        ("GetTrapBaseType", Some(Thing::Door(d))) => d.trap_type as i32,
        ("GetOwnerDemolitionsSkill", Some(Thing::Trigger(t))) => t.owner_demolitions as i32,
        ("GetOwnerDemolitionsSkill", Some(Thing::Placeable(p))) => p.owner_demolitions as i32,
        ("GetOwnerDemolitionsSkill", Some(Thing::Door(d))) => d.owner_demolitions as i32,
        _ => default,
    };
    push_int(value)
}

const SPELL_TARGET: CreatureField = CreatureField(0x56c, 4);
const HEAL_TARGET: CreatureField = CreatureField(0x5ac, 4);

/// An object field of a creature the combat round keeps, OBJECT_INVALID while unwritten.
fn creature_object(runner: &Runner, id: u32, key: CreatureField) -> HostAnswer {
    if runner.creature_of(id).is_none() {
        return push_object(INVALID);
    }
    match crate::combat::field(runner, id, key) {
        0 => push_object(INVALID),
        v => push_object(v),
    }
}

fn set_creature_field(runner: &mut Runner, id: u32, key: CreatureField, value: u32) {
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        let fields = &mut c.data.combat_round.creature_fields;
        match fields.iter_mut().find(|f| f.0 == key.0) {
            Some(f) => f.1 = value,
            None => fields.push((key.0, value)),
        }
    }
}

fn change_to_standard_faction(runner: &mut Runner, observer: &mut dyn Observer, id: u32, faction: i32) -> HostAnswer {
    let done = HostAnswer::Push(Vec::new());
    if !(1..=runner.server.factions.count).contains(&faction) {
        return done;
    }
    let faction = faction as u32;
    let mut changed_creature = false;
    {
        let Some(area) = runner.server.area.as_mut() else { return done };
        match area.objects.get_mut(&ObjectId(id)) {
            Some(Thing::Creature(c)) if c.data.stats.is_pc == 0 => {
                c.data.stats.faction = faction;
                changed_creature = true;
            }
            Some(Thing::Placeable(p)) => p.faction = faction,
            Some(Thing::Trigger(t)) => t.faction = faction,
            _ => {}
        }
    }
    if changed_creature {
        // If no longer hostile to the player, halt combat cleanly so surrendering/reformed NPCs stop swinging.
        // Preserve scripted/looping death animations (`0x27ac` DEAD_FRONT, `0x2716`, `0x2718` — e.g.
        // `105per/k_coorta_dmg` playing `ActionPlayAnimation(30, 1.0, -1.0)` right before
        // `ChangeToStandardFaction(OBJECT_SELF, 5)`) so `cancel_combat` does not stand corpses back up!
        let prev_death_anim = runner
            .server
            .state(id)
            .map(|s| s.motion.animation)
            .filter(|a| tsl_walkmesh::set_animation::DEATH_ANIMATIONS.contains(a))
            .or_else(|| {
                runner
                    .creature_of(id)
                    .map(|c| c.data.object.animation)
                    .filter(|a| tsl_walkmesh::set_animation::DEATH_ANIMATIONS.contains(a))
            });
        let pc = crate::dialogue::player_creature(runner);
        if pc != INVALID && runner.reputation(id, pc).is_some_and(|rep| rep > 10) {
            crate::combat::set_combat_state(runner, id, 0, 1, 0, observer);
            let _ = crate::combat::cancel_combat(runner, id, 0, observer);
            runner.app_clear_all_actions(id);
            crate::combat::release_attackers(runner, id, observer);
            if let Some(anim) = prev_death_anim {
                if let Some(area) = runner.server.area.as_mut()
                    && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
                {
                    c.data.object.set_animation(anim);
                }
                let m = &mut runner.server.state_mut(id).motion;
                m.animation = anim;
                m.anim_serial = m.anim_serial.wrapping_add(1);
            }
        }
    }
    done
}

/// ChangeFaction(oObjectToChangeFaction, oMemberOfFactionToJoin) (routine 173).
fn change_faction(runner: &mut Runner, observer: &mut dyn Observer, id: u32, member: u32) -> HostAnswer {
    let target_faction = runner.thing(member).and_then(|t| match t {
        Thing::Creature(c) => Some(c.data.stats.faction as i32),
        Thing::Placeable(p) => Some(p.faction as i32),
        Thing::Trigger(tr) => Some(tr.faction as i32),
        _ => None,
    });
    match target_faction {
        Some(f) => change_to_standard_faction(runner, observer, id, f),
        None => HostAnswer::Push(Vec::new()),
    }
}

/// AdjustReputation(oTarget, oSourceFactionMember, nAdjustment) (routine 209).
fn adjust_reputation(runner: &mut Runner, observer: &mut dyn Observer, target: u32, source: u32, adjustment: i32) -> HostAnswer {
    let done = HostAnswer::Push(Vec::new());
    let fac_of = |r: &Runner, obj: u32| -> Option<i32> {
        match r.thing(obj)? {
            Thing::Creature(c) => Some(if c.data.stats.is_pc != 0 || r.party_member(obj) { 0 } else { c.data.stats.faction as i32 }),
            Thing::Placeable(p) => Some(p.faction as i32),
            Thing::Trigger(tr) => Some(tr.faction as i32),
            _ => None,
        }
    };
    let (Some(tf), Some(sf)) = (fac_of(runner, target), fac_of(runner, source)) else {
        return done;
    };
    if let Some(cur) = runner.reputation(source, target) {
        let next = cur.saturating_add(adjustment).clamp(0, 100);
        // Update faction reputation matrix for (source faction -> target faction).
        if sf >= 0 && tf >= 0 && sf <= runner.server.factions.count && tf <= runner.server.factions.count {
            runner.server.factions.set(sf, tf, next);
            if sf == 0 || tf == 0 {
                runner.server.factions.set(tf, sf, next);
            }
        }
        // If reputation moved out of hostile range (> 10), release combat between the two.
        if cur <= 10 && next > 10 {
            crate::combat::clear_hostile_actions_versus(runner, source, Some(target));
            crate::combat::clear_hostile_actions_versus(runner, target, Some(source));
            let _ = crate::combat::cancel_combat(runner, source, 0, observer);
            let _ = crate::combat::cancel_combat(runner, target, 0, observer);
        }
    }
    done
}

/// GetTotalDamageDealt: the caller's damage dealt of each type (CSWSObject
/// 15 integers: the last damage effect's amounts), the positive ones summed; 0 for a caller
/// that isn't an object. The array is a creature's (`effect_fields`) here: another kind of
/// object that exists is left.
fn total_damage_dealt(runner: &Runner, me: u32) -> HostAnswer {
    if runner.object_kind(me).is_none() {
        return push_int(0);
    }
    let Some(c) = runner.creature_of(me) else { return NOT_MODELLED("the damage dealt of an object that isn't a creature") };
    push_int(c.data.effect_fields.last_damage.iter().filter(|&&d| d > 0).fold(0i32, |sum, &d| sum.wrapping_add(d)))
}

/// A field of the creature's path request (CPathfindInformation): OBJECT_INVALID until it has
/// walked (the constructor's value), and for anything that isn't a creature.
fn path_object(runner: &Runner, id: u32, offset: usize) -> HostAnswer {
    if runner.creature_of(id).is_none() {
        return push_object(INVALID);
    }
    push_object(runner.server.state(id).and_then(|s| s.motion.path.as_ref()).map_or(INVALID, |p| p.info.u(offset)))
}

/// GetHasSkill(skill, creature): CSWSCreatureStats' can-use-skill (the
/// skill's low byte) for a creature; 0 for anything else.
fn has_skill(runner: &Runner, skill: i32, id: u32) -> HostAnswer {
    match runner.object_kind(id) {
        Some(kind::CREATURE) => {}
        _ => return push_int(0),
    }
    if runner.creature_of(id).is_none() {
        return NOT_MODELLED("a creature outside the area");
    }
    let Some(area) = runner.server.area.as_ref() else { return NOT_MODELLED("no area") };
    let Some(tables) = runner.server.rules.rule_tables.as_ref() else { return NOT_MODELLED("no rule tables") };
    let creatures = area.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect();
    let view = RulesView::new(tables, creatures, crate::creature_stats::rules_server(runner));
    let usable = view.creature_stats(ObjectId(id)).need().and_then(|s| tsl_rules::creature::can_use_skill(&view, s, skill as u8));
    match usable {
        Ok(usable) => push_int(usable as i32),
        Err(Left) => NOT_MODELLED("left: where the game would read through null"),
    }
}

/// SetMinOneHP(object, flag): the object's is 1 for a nonzero flag, else 0; an
/// object that isn't there is left alone.
fn set_min_one_hp(runner: &mut Runner, id: u32, flag: i32) -> HostAnswer {
    set_object_field(runner, id, "SetMinOneHP", |o, v| o.min_one_hp = v, (flag != 0) as u32)
}

/// A write to a CSWSObject field of the object (`set`), for an object that is one and is in the
/// area; nothing for the module, the area and an id that names nothing.
fn set_object_field(runner: &mut Runner, id: u32, routine: &'static str, set: fn(&mut tsl_world::object::Object, u32), value: u32) -> HostAnswer {
    match runner.object_kind(id) {
        None => {}
        // The module and the area are no CSWSObject.
        Some(kind::MODULE | kind::AREA) => {}
        Some(_) => {
            let Some(thing) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) else {
                return HostAnswer::NotModelled(match routine {
                    "SetPlotFlag" => "SetPlotFlag on an object outside the area",
                    _ => "SetMinOneHP on an object outside the area",
                });
            };
            set(thing.object_mut(), value);
        }
    }
    HostAnswer::Push(Vec::new())
}

/// HasLineOfSight(source, target, source object, target object): for a caller that
/// exists, its area's ClearLineOfSight(source, target,.., ignoring the two objects, list mode
/// 0, rooms only when no object is in the way) - tsl-walkmesh's `clear_line_of_sight_whole`
/// 0 for a caller that doesn't exist.
fn has_line_of_sight(runner: &Runner, me: u32, from: [f32; 3], to: [f32; 3], ignore: [u32; 2]) -> HostAnswer {
    if runner.object_kind(me).is_none() {
        return push_int(0);
    }
    let Some(area) = runner.server.area.as_ref() else { return NOT_MODELLED("no area") };
    if area.get(ObjectId(me)).is_none() {
        return NOT_MODELLED("a caller that isn't in the area");
    }
    // Both ignored ids that are objects of the area (any other is no static box to skip).
    let ignored: Vec<u32> = ignore.iter().copied().filter(|&id| area.get(ObjectId(id)).is_some()).collect();
    match tsl_walkmesh::clear_line_of_sight_whole(&area.walkmesh, area, from, to, ignored, None, false) {
        Ok(los) => push_int(los.clear as i32),
        Err(_) => NOT_MODELLED("a walkmesh the line of sight can't read"),
    }
}

/// GetRandomDestination(creature, radius): for a creature in an area, a point
/// round it: x and y are its own plus `rand % (2 * radius) - radius` each (two draws), the
/// height the area's there. The walk to it is tried with TestDirectLine (the creature's radius
/// and height, itself the walker); a way that fails shrinks by a quarter (a float, times
/// 0.75) and, once below 2.5, takes a quarter turn or a half (rand % 3: 0 turns the
/// direction about, 1 is up crossed with it, 2 the same reversed) at the full distance again.
/// It gives up after 22 tries or a distance below 1, and gives the creature's own place; a
/// creature that isn't there gives the zero vector. A radius of 0 divides by zero in the game.
fn random_destination(runner: &mut Runner, id: u32, radius: i32) -> HostAnswer {
    use tsl_nwscript::commands::creature_routines::{self as routine_ops, Declined, Destinations};
    let vector = |v: [f32; 3]| HostAnswer::Push(v.map(Value::Float).to_vec());
    let Some((at, walker)) = runner.creature_of(id).map(|c| (c.data.object.position(), c.pathfind)) else { return vector([0.0; 3]) };

    /// The sim's area for the lift: rand, the area's height and its direct lines for the walker.
    struct Area<'a> {
        runner: &'a mut Runner,
        walker: tsl_walkmesh::Walker,
        failed: Option<&'static str>,
    }
    impl Destinations for Area<'_> {
        fn rand(&mut self) -> i32 {
            self.runner.rand()
        }
        fn compute_height(&mut self, point: [f32; 3]) -> Option<f32> {
            Some(self.runner.compute_height(point))
        }
        fn direct_line_clear(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<bool> {
            let Some(a) = self.runner.server.area.as_ref() else {
                self.failed = Some("no area");
                return None;
            };
            let walker = &self.walker;
            match tsl_walkmesh::test_direct_line(&a.walkmesh, from, to, walker.radius, walker.height, &mut tsl_walkmesh::WalkerObjects { objects: a, walker }) {
                Ok(line) => Some(line == tsl_walkmesh::DirectLine::Clear),
                Err(_) => {
                    self.failed = Some("a walk the walkmesh can't read");
                    None
                }
            }
        }
    }
    let mut area = Area { runner, walker, failed: None };
    match routine_ops::random_destination(&mut area, at, radius) {
        Ok(point) => vector(point),
        Err(Declined::ZeroSpan) => NOT_MODELLED("a radius of 0 (the game divides by zero)"),
        Err(Declined::Unsure) => NOT_MODELLED(area.failed.unwrap_or("a height the walkmesh can't give")),
    }
}

fn set_encounter(runner: &mut Runner, observer: &mut dyn Observer, routine: u16, value: i32, id: u32) -> HostAnswer {
    use tsl_nwscript::commands::creature_routines::{EncounterChange, encounter_change};
    let void = HostAnswer::Push(Vec::new());
    if !matches!(runner.thing(id), Some(Thing::Encounter(_))) {
        return void;
    }
    let Some(change) = encounter_change(routine, value) else { return NOT_MODELLED("not an encounter routine") };
    if let EncounterChange::Active(active) = change {
        if !runner.encounters && active != 0 {
            return NOT_MODELLED("SetEncounterActive's spawn while the encounters don't run");
        }
        if runner.encounters {
            runner.encounter_set_active(id, active as u32, observer);
            return void;
        }
    }
    let server = &mut runner.server;
    let rules = &server.rules;
    if let Some(Thing::Encounter(e)) = server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
        match change {
            EncounterChange::Active(v) => e.active = v as u32,
            EncounterChange::SpawnsMax(v) => e.respawns = v as u32,
            EncounterChange::SpawnsCurrent(v) => e.current_spawns = v as u32,
            EncounterChange::Difficulty(row) => tsl_world::area_objects_life::encounter_set_difficulty(e, rules, row),
        }
    }
    void
}
