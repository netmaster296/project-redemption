//! Casts in the simulation: ActionUseTalentOnObject / AtLocation through
//! tsl-combat's `cast` over tsl-world's view (the round's spell action and the combat node)
//! AIActionCombat's case 9 (combat.rs), the cast action (0xf, `cast_action`), AI event 8 (the
//! impact: the caster's spell fields and the spells.2da ImpactScript run as the caster), and
//! the routines the spell scripts call, answered from the fields the simulation wrote (a field
//! it never wrote is the game's: the recordings' casts came from fights the simulation may not
//! have run the same way).

use tsl_combat::cast::{self, CastNode, CastState, QueuedNode, Talent, UseTalent, field};
use tsl_combat::{CreatureField, Left};
use tsl_nwscript::commands::actions::{GROUP_NEW, Outcome, kind};
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;
use tsl_world::cast_view::{CastFacts, CastRecord};

use crate::actions::{Called, Node, Param, move_params};
use crate::area::Thing;
use crate::events::{self, Data, ScriptEvent};
use crate::script::{Answer as HostAnswer, ENGINE_EVENT, ENGINE_TALENT, Engine, Observer, Runner};

/// An observer for the calls that run no script.
struct Quiet;

impl Observer for Quiet {}

/// TSL_CAST_TRACE set: what the casts did, on stderr.
pub(crate) fn trace(what: impl FnOnce() -> String) {
    if std::env::var_os("TSL_CAST_TRACE").is_some() {
        eprintln!("cast: {}", what());
    }
}

/// What a cast asks about the area: the creatures' personal spaces, the caster's visible list,
/// every object's type byte, area and position.
pub fn facts(runner: &Runner, caster: u32) -> CastFacts {
    let mut f = CastFacts::default();
    if let Some(area) = runner.server.area.as_ref() {
        for (id, t) in &area.objects {
            if let Thing::Creature(c) = t {
                f.personal_spaces.insert(id.0, c.pathfind.personal_space);
            }
            let o = t.object();
            f.objects.insert(id.0, (crate::host::thing_kind(t), o.area.0, o.position()));
        }
    }
    if let Some(s) = runner.server.state(caster) {
        for e in &s.perception.visible {
            f.visible.insert((caster, e.id), e.flags);
        }
        // The item casts ask GetNodeById and the queue's head (item_cast.rs).
        f.queues.insert(caster, s.actions.nodes.iter().map(|n| n.kind).collect());
    }
    // CSWPartyTable : the simulation keeps no tutorial flags.
    f.party_table_flags = Some(0);
    f
}

/// A talent engine value's fields (the default structure: CScriptTalent's constructor).
fn talent_of(runner: &Runner, value: Option<&Value>) -> Option<Talent> {
    match value? {
        Value::Engine(k, 0) if *k == ENGINE_TALENT => Some(Talent { kind: -1, id: -1, class: 0, item: INVALID, property: -1, caster_level: 0xff, meta: 0xff }),
        Value::Engine(k, h) if *k == ENGINE_TALENT => match runner.engine_value(*h)? {
            Engine::Talent { kind, id, item, property, class, caster_level, meta } => Some(Talent { kind: *kind, id: *id, class: *class, item: *item, property: *property, caster_level: *caster_level, meta: *meta }),
            _ => None,
        },
        _ => None,
    }
}

/// ActionUseTalentOnObject(talent, target) / ActionUseTalentAtLocation(talent, location)
/// : a talent of type 0 or more, called by a creature, goes through
/// AddUseTalent*Actions; the cast's round action and combat node come from the view's record, a
/// feat attack is ActionAttack's with the feat. An item's use and a skill aren't modelled.
pub fn use_talent(runner: &mut Runner, me: u32, name: &str, a: &[Value]) -> Called {
    let Some(talent) = talent_of(runner, a.first()) else {
        trace(|| format!("{me:#x} {name}: a talent not made here ({:?})", a.first()));
        return Called::NotModelled("a talent not made here");
    };
    if talent.kind < 0 || runner.creature_of(me).is_none() {
        trace(|| format!("{me:#x} {name}: {talent:?}, a creature caller {}", runner.creature_of(me).is_some()));
        return Called::Done;
    }
    let at_location = name == "ActionUseTalentAtLocation";
    let position = if at_location {
        match runner.location(a, 1) {
            Some((p, _)) => Some(p),
            None => return Called::NotModelled("arguments of unexpected types"),
        }
    } else {
        None
    };
    let target = match a.get(1) {
        Some(Value::Object(t)) => *t,
        _ if at_location => INVALID,
        _ => return Called::NotModelled("arguments of unexpected types"),
    };
    let f = facts(runner, me);
    let result = crate::combat::with_view_facts(runner, &mut Quiet, Some(me), true, Some(f), |v| match position {
        Some(p) => cast::use_talent_at_location(v, ObjectId(me), talent, p),
        None => cast::use_talent_on_object(v, ObjectId(me), talent, target),
    });
    trace(|| format!("{me:#x} {name} {talent:?} at {target:#x}: {result:?}"));
    match result {
        Some(Ok(UseTalent::Feat { target, feat })) => {
            crate::combat::add_attack_actions_queued(runner, me, target, feat, 0, 1);
            Called::Done
        }
        Some(Ok(UseTalent::UseItem { item, property, clear })) => {
            let (at, location) = match position {
                Some(p) => (INVALID, p),
                None => (target, runner.thing(target).map_or([0.0; 3], |t| t.object().position())),
            };
            crate::item_cast::use_item(runner, me, item, property as u8, at, location, clear)
        }
        Some(Ok(UseTalent::Skill { skill })) => {
            let loc = position.unwrap_or_else(|| runner.thing(target).map_or([0.0; 3], |t| t.object().position()));
            runner.use_skill(me, skill, 0, target, loc, INVALID, 0);
            Called::Done
        }
        Some(Ok(_)) => Called::Done,
        Some(Err(Left)) => Called::NotModelled("a cast the lift leaves to the game"),
        None => Called::NotModelled("no combat view"),
    }
}

/// Client 6/0x12 cast message handler.
pub fn add_cast_spell_actions(runner: &mut Runner, creature: u32, args: &[u32; 18]) -> u32 {
    if runner.creature_of(creature).is_none() {
        return 0;
    }
    // Unarmed Circuit Cage-Match rules forbid Force powers (while keeping Polar Plateau Vision
    // Force powers 100% enabled!).
    if crate::phase_a::is_unarmed_ring_bout(runner) {
        return 0;
    }
    let params = cast::CastParams {
        spell: args[0],
        class: args[1],
        domain: args[2],
        meta: args[3],
        spontaneous: args[4],
        position: [args[5], args[6], args[7]],
        target: args[8],
        arg9: args[9],
        area_target: args[10],
        fake: args[12],
        projectile: args[13] as u8,
        instant: args[14],
        feat: args[15],
        caster_level: args[16] as u8,
    };
    let front = args[11] != 0;
    let from_round = args[17] != 0;
    let f = facts(runner, creature);
    let result = crate::combat::with_view_facts(runner, &mut Quiet, Some(creature), true, Some(f), |v| {
        cast::add_cast_spell_actions(v, ObjectId(creature), &params, front, from_round)
    });
    trace(|| format!("{creature:#x} AddCastSpellActions(spell={}, class={}, target={:#x}): {result:?}", params.spell, params.class, params.target));
    match result {
        Some(Ok(v)) => v,
        _ => 0,
    }
}

/// The cast node's parameters (AddAction(0xf, ...)'s order).
fn node_of(node: &Node) -> CastNode {
    CastNode {
        spell: node.word(0),
        class: node.word(1),
        domain: node.word(2),
        meta: node.word(3),
        spontaneous: node.word(4),
        target: node.object(5),
        position: [node.word(6), node.word(7), node.word(8)],
        flags: node.word(9),
        feat: node.word(10),
        caster_level: node.word(11),
    }
}

fn params_of(n: &CastNode) -> Vec<Param> {
    vec![
        Param::Int(n.spell as i32),
        Param::Int(n.class as i32),
        Param::Int(n.domain as i32),
        Param::Int(n.meta as i32),
        Param::Int(n.spontaneous as i32),
        Param::Object(n.target),
        Param::Float(f32::from_bits(n.position[0])),
        Param::Float(f32::from_bits(n.position[1])),
        Param::Float(f32::from_bits(n.position[2])),
        Param::Int(n.flags as i32),
        Param::Int(n.feat as i32),
        Param::Int(n.caster_level as i32),
    ]
}

/// A queued node's parameter as the simulation's queue keeps it (a float keeps its bits).
fn param_of(p: tsl_combat::heads::ActionParam) -> Param {
    match p {
        tsl_combat::heads::ActionParam::Int(v) => Param::Int(v as i32),
        tsl_combat::heads::ActionParam::Float(v) => Param::Float(v),
        tsl_combat::heads::ActionParam::Object(v) => Param::Object(v),
    }
}

/// The cast action (0xf) at a creature's queue head: AIActionCastSpell over the view, the
/// node's flag (`clearable`) carried, the milliseconds since the action began.
pub fn cast_action(runner: &mut Runner, id: u32, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
    if crate::phase_a::is_unarmed_ring_bout(runner) {
        return Outcome::Failed;
    }
    let started = runner.server.state(id).map_or((0, 0), |s| s.actions.started);
    let now = runner.now();
    let elapsed = runner.server.clock.subtract(now, started).map_or(0, |d| d.0.wrapping_mul(runner.server.clock.day_ms).wrapping_add(d.1));
    let mut state = CastState { flag_70: node.clearable as u32, elapsed, flag_set: false };
    let cast_node = node_of(node);
    let f = facts(runner, id);
    let result = crate::combat::with_view_facts(runner, observer, Some(id), true, Some(f), |v| cast::cast_spell_action(v, ObjectId(id), &cast_node, &mut state));
    node.clearable = state.flag_70 != 0;
    trace(|| format!("{id:#x} cast {} at {:#x} after {elapsed} ms: {result:?}", cast_node.spell, cast_node.target));
    match result {
        Some(Ok(cast::IN_PROGRESS)) => Outcome::InProgress,
        Some(Ok(cast::DONE)) => Outcome::Complete,
        Some(Ok(_)) => Outcome::Failed,
        _ => {
            *runner.stats.actions_not_modelled.entry(kind::CAST_SPELL).or_default() += 1;
            Outcome::Failed
        }
    }
}

/// What a cast handed on, carried out: the nodes into the queue, the combat node, AI event 8,
/// the orientations.
pub fn apply_record(runner: &mut Runner, record: CastRecord) {
    for (c, front, n) in record.nodes {
        let id = c.0;
        if runner.server.state(id).is_none() {
            continue;
        }
        let (k, group, params, moves) = match n {
            QueuedNode::Cast { group, node } => (kind::CAST_SPELL, group, params_of(&node), false),
            QueuedNode::FacePoint { group, position } => (kind::CHANGE_FACING_POINT, group, position.map(Param::Float).to_vec(), false),
            QueuedNode::FaceObject { group, target } => (kind::CHANGE_FACING_OBJECT, group, vec![Param::Object(target)], false),
            // The point check's parameters as AddCastSpellActions pushes them (tsl-combat's
            // `queued_action`: at the front an eighth of type float holding the word 1, at the end
            // seven).
            QueuedNode::CheckPoint { group, .. } => {
                let cast::QueuedAction::Action { params, .. } = cast::queued_action(front, &n) else { unreachable!("a point check is an action") };
                (kind::CHECK_MOVE_TO_POINT_RADIUS, group, params.iter().map(|p| param_of(*p)).collect(), false)
            }
            QueuedNode::CheckObject { group, target, range, flag } => (kind::CHECK_MOVE_TO_OBJECT_RADIUS, group, vec![Param::Object(target), Param::Int(1), Param::Float(range), Param::Float(range), Param::Int(1), Param::Int(flag as i32), Param::Int(1)], false),
            QueuedNode::Move { group, position, area, target, range } => {
                let flags = tsl_nwscript::commands::actions::move_flags(1, 0, 0.0, 0, 0, 0, 0, 0);
                (kind::MOVE_TO_POINT, group, move_params(position, area, target, flags, range, 0, 0.0, [0.0; 2], (0, 0)), true)
            }
        };
        if moves {
            let m = &mut runner.server.state_mut(id).motion;
            m.movement_state = 2;
            m.clear_target();
        }
        let queue = runner.queue_mut(id);
        if front {
            queue.add_to_front(k, group, params);
        } else {
            queue.add(k, group, params);
        }
    }
    for c in record.combat_nodes {
        if runner.server.state(c.0).is_some() && !runner.server.state(c.0).is_some_and(|s| s.actions.has(kind::COMBAT)) {
            runner.queue_mut(c.0).add(kind::COMBAT, GROUP_NEW, vec![Param::Int(1)]);
        }
    }
    for (c, spell, target, point, ms) in record.cast_visuals {
        runner.server.vfx.requests.push(crate::vfx::Request::Cast {
            caster: c.0,
            spell,
            target,
            point,
            travel_ms: (ms != 0).then_some(ms),
        });
    }
    for (c, ms, impact) in record.impacts {
        let s = &mut runner.server;
        s.events.add_delta(&s.clock, 0, ms, c.0, c.0, events::kind::SPELL_IMPACT, Data::Impact(Box::new(impact)));
    }
    for (c, direction) in record.orientations {
        if let Some(area) = runner.server.area.as_mut()
            && let Some(t) = area.objects.get_mut(&c)
        {
            t.object_mut().set_orientation(direction.map(f32::to_bits));
        }
    }
}

/// A creature field the simulation wrote (None: never written).
fn written(runner: &Runner, id: u32, key: CreatureField) -> Option<u32> {
    runner.creature_of(id)?.data.combat_round.creature_fields.iter().find(|f| f.0 == key.0).map(|f| match key.1 {
        1 => f.1 & 0xff,
        2 => f.1 & 0xffff,
        _ => f.1,
    })
}

pub(crate) fn set(runner: &mut Runner, id: u32, key: CreatureField, value: u32) {
    let Some(area) = runner.server.area.as_mut() else { return };
    if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
        let fields = &mut c.data.combat_round.creature_fields;
        match fields.iter_mut().find(|f| f.0 == key.0) {
            Some(f) => f.1 = value,
            None => fields.push((key.0, value)),
        }
    }
}

// AI event 8 on the caster and script event 2's records
// run tsl-events' lift (creature_events.rs): the spell fields land in the same creature fields
// the routines below answer from.

pub(crate) fn set_effect_spell(runner: &mut Runner, id: u32, spell: i32) {
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        c.data.effect_fields.effect_spell_id = spell;
    }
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

fn push_int(v: i32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Int(v)])
}

fn push_object(v: u32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Object(v)])
}

const NOT_WRITTEN: HostAnswer = HostAnswer::NotModelled("a spell field the simulation never wrote");
const MISSING: HostAnswer = HostAnswer::NotModelled("an object the simulation doesn't have");

/// OBJECT_INVALID, or an object the simulation has.
fn known(runner: &Runner, id: u32) -> bool {
    id == INVALID || runner.object_kind(id).is_some()
}

/// The routines the spell scripts call; None for another routine.
pub fn answer(runner: &mut Runner, me: u32, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    let creature = |r: &Runner, id: u32| r.creature_of(id).is_some();
    // SetForcePowerUnsuccessful pops two objects from its (int, object): the first pop
    // finds the int and fails, so the script ends and nothing is written (creature_routines).
    if routine == "SetForcePowerUnsuccessful" {
        return Some(HostAnswer::Fail(tsl_nwscript::commands::creature_routines::FORCE_POWER_UNSUCCESSFUL_FAILS));
    }
    // A subject the simulation doesn't have (a recording's object it never made: the game's
    // spawned fighters) is the game's to answer; OBJECT_INVALID itself is answered.
    let subjects: Vec<u32> = match routine {
        "GetSpellTargetObject" | "GetSpellTargetLocation" | "GetSpellSaveDC" | "GetLastSpellCaster" | "GetLastSpell" | "GetLastSpellHarmful" => vec![me],
        "ResistForce" => vec![object(args, 0).unwrap_or(INVALID), object(args, 1).unwrap_or(INVALID)],
        "GetWasForcePowerSuccessful" | "GetLastForcePowerUsed" => vec![object(args, 0).or(object(args, 1)).unwrap_or(INVALID)],
        "GetHasSpellEffect" => vec![object(args, 1).unwrap_or(INVALID)],
        _ => Vec::new(),
    };
    if subjects.iter().any(|&id| !known(runner, id)) {
        return Some(MISSING);
    }
    Some(match routine {
        "GetSpellId" => {
            if !known(runner, me) {
                return Some(MISSING);
            }
            match runner.thing(me) {
                Some(Thing::Creature(_)) => match written(runner, me, field::SPELL) {
                    Some(v) => push_int(v as i32),
                    None => NOT_WRITTEN,
                },
                Some(Thing::Placeable(_)) => {
                    let v = runner.server.state(me).and_then(|s| s.handler_fields.get(&(field::SPELL.0, 4)).copied());
                    push_int(v.map_or(-1, |s| s as i32))
                }
                Some(Thing::AreaOfEffect(a)) => push_int(a.spell_id as i32),
                _ => push_int(-1),
            }
        }
        "GetSpellTargetObject" => match runner.thing(me) {
            None => push_object(INVALID),
            Some(Thing::Creature(_)) => match written(runner, me, field::TARGET) {
                Some(v) => push_object(v),
                None => NOT_WRITTEN,
            },
            Some(Thing::Placeable(_)) => {
                let v = runner.server.state(me).and_then(|s| s.handler_fields.get(&(field::TARGET.0, 4)).copied()).unwrap_or(INVALID);
                push_object(v)
            }
            Some(_) => push_object(INVALID),
        },
        "GetSpellTargetLocation" => match runner.thing(me) {
            Some(Thing::Creature(c)) => {
                let orientation = c.data.object.orientation.map(f32::from_bits);
                let words = [field::LOCATION_X, field::LOCATION_Y, field::LOCATION_Z].map(|f| written(runner, me, f));
                if words.iter().any(Option::is_none) {
                    return Some(NOT_WRITTEN);
                }
                let position = words.map(|w| f32::from_bits(w.unwrap_or(0)));
                let h = runner.new_engine(Engine::Location { position, orientation });
                HostAnswer::Push(vec![Value::Engine(crate::script::ENGINE_LOCATION, h)])
            }
            Some(Thing::Placeable(p)) => {
                let orientation = p.object.orientation.map(f32::from_bits);
                let fallback = p.object.position();
                let position = [field::LOCATION_X, field::LOCATION_Y, field::LOCATION_Z].map(|f| {
                    runner.server.state(me).and_then(|s| s.handler_fields.get(&(f.0, 4)).copied()).map(f32::from_bits)
                });
                let position = [
                    position[0].unwrap_or(fallback[0]),
                    position[1].unwrap_or(fallback[1]),
                    position[2].unwrap_or(fallback[2]),
                ];
                let h = runner.new_engine(Engine::Location { position, orientation });
                HostAnswer::Push(vec![Value::Engine(crate::script::ENGINE_LOCATION, h)])
            }
            _ => {
                let h = runner.new_engine(Engine::Location { position: [0.0; 3], orientation: [0.0; 3] });
                HostAnswer::Push(vec![Value::Engine(crate::script::ENGINE_LOCATION, h)])
            }
        },
        // GetSpellSaveDC: a creature caller's for its spell, an AoE's stored save DC, else 14.
        "GetSpellSaveDC" => match runner.thing(me) {
            None => push_int(14),
            Some(Thing::Creature(_)) => {
                let Some(spell) = written(runner, me, field::SPELL) else { return Some(NOT_WRITTEN) };
                match crate::combat::with_view(runner, &mut Quiet, |v| cast::spell_save_dc(v, ObjectId(me), spell as i32)) {
                    Some(Ok(dc)) => push_int(dc),
                    _ => HostAnswer::NotModelled("a save DC the lift leaves to the game"),
                }
            }
            Some(Thing::AreaOfEffect(a)) => push_int(if a.spell_save_dc != 0 { a.spell_save_dc as i32 } else { 14 }),
            Some(_) => push_int(14),
        },
        // ResistForce(source, target).
        "ResistForce" => {
            let (source, target) = (object(args, 0)?, object(args, 1)?);
            if runner.object_kind(source).is_none() || runner.object_kind(target).is_none() {
                return Some(push_int(0));
            }
            let effective_source = match runner.thing(source) {
                Some(Thing::AreaOfEffect(a)) => a.creator,
                _ => source,
            };
            if !creature(runner, effective_source) || !creature(runner, target) {
                // A placeable/non-creature hazard or non-creature target does not roll Force resistance.
                return Some(push_int(0));
            }
            if written(runner, effective_source, field::SPELL).is_none() && !matches!(runner.thing(me), Some(Thing::AreaOfEffect(_))) {
                return Some(NOT_WRITTEN);
            }
            match crate::combat::with_view(runner, &mut Quiet, |v| cast::resist_force(v, ObjectId(effective_source), ObjectId(target), None)) {
                Some(Ok(v)) => push_int(v),
                _ => push_int(0),
            }
        }
        // GetLastSpellCaster / GetLastSpell / GetLastSpellHarmful: a creature's
        // record of the last spell cast at it.
        "GetLastSpellCaster" | "GetLastSpell" | "GetLastSpellHarmful" => {
            let (key, default) = match routine {
                "GetLastSpellCaster" => (field::LAST_CASTER, Value::Object(INVALID)),
                "GetLastSpell" => (field::LAST_SPELL, Value::Int(-1)),
                _ => (field::LAST_HARMFUL, Value::Int(0)),
            };
            match runner.thing(me) {
                None => HostAnswer::Push(vec![default]),
                Some(Thing::Creature(_)) => match written(runner, me, key) {
                    Some(v) if key == field::LAST_CASTER && !known(runner, v) => MISSING,
                    Some(v) => HostAnswer::Push(vec![match default {
                        Value::Object(_) => Value::Object(v),
                        _ => Value::Int(v as i32),
                    }]),
                    None => NOT_WRITTEN,
                },
                Some(Thing::Placeable(_) | Thing::Door(_)) => HostAnswer::NotModelled("a placeable's or door's last spell"),
                Some(_) => HostAnswer::Push(vec![default]),
            }
        }
        // EventSpellCastAt(caster, spell, harmful): script event 2.
        "EventSpellCastAt" => {
            let (caster, spell, harmful) = (object(args, 0)?, int(args, 1)?, int(args, 2)?);
            let e = ScriptEvent { integers: vec![spell, harmful], objects: vec![caster], ..ScriptEvent::new(crate::events::script_event::SPELL_CAST_AT) };
            let h = runner.new_engine(Engine::Event(e));
            HostAnswer::Push(vec![Value::Engine(ENGINE_EVENT, h)])
        }
        // GetWasForcePowerSuccessful: the creature's (SetForcePowerUnsuccessful
        // never writes it: its handler fails, above); 0 for an object that is not a creature (the
        // handler's local starts at 0 and only a creature found by GetCreatureByGameObjectID changes it).
        "GetWasForcePowerSuccessful" => {
            let id = object(args, 0)?;
            if !creature(runner, id) {
                return Some(push_int(0));
            }
            match written(runner, id, field::FORCE_POWER_RESULT) {
                Some(v) => push_int(v as i32),
                // The creature's constructor stores -1 there, which a world that runs its
                // own casts has no other record to differ from.
                None if runner.live() => push_int(-1),
                None => NOT_WRITTEN,
            }
        }
        "GetLastForcePowerUsed" => {
            let id = object(args, 0)?;
            if !creature(runner, id) {
                return Some(HostAnswer::NotModelled("GetLastForcePowerUsed of an object that isn't a creature"));
            }
            match written(runner, id, tsl_combat::creature_field::LAST_SPELL_ROUND_FIELD) {
                Some(v) => push_int(v as i32),
                None => NOT_WRITTEN,
            }
        }
        // GetHasSpellEffect(spell, object): an effect of the spell on a creature.
        "GetHasSpellEffect" => {
            let (spell, id) = (int(args, 0)?, object(args, 1)?);
            // : never for -1; the object's effects otherwise.
            match runner.thing(id) {
                None => push_int(0),
                Some(_) if spell == -1 => push_int(0),
                Some(Thing::Creature(c)) => push_int(c.data.effects.iter().any(|e| e.data.spell == spell) as i32),
                Some(_) => HostAnswer::NotModelled("GetHasSpellEffect on an object that isn't a creature"),
            }
        }
        _ => return None,
    })
}
