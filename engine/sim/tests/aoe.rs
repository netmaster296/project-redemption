use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::aoe::{self, Branch, Candidate, Circle, Entry, Step};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn creature(id: u32, x: f32, holds: bool) -> Entry {
    Entry { id: ObjectId(id), exists: true, kind: 5, position: [x, 0.0, 0.0], holds }
}

#[test]
fn segment_projection_clamps_to_the_segment() {
    assert_eq!(aoe::segment_project([0.0; 3], [10.0, 0.0, 0.0], [4.0, 3.0, 0.0]), [4.0, 0.0, 0.0]);
    assert_eq!(aoe::segment_project([0.0; 3], [10.0, 0.0, 0.0], [-4.0, 3.0, 0.0]), [0.0; 3]);
    assert_eq!(aoe::segment_project([0.0; 3], [10.0, 0.0, 0.0], [14.0, 3.0, 0.0]), [10.0, 0.0, 0.0]);
    assert_eq!(aoe::segment_project([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [9.0; 3]), [1.0, 2.0, 3.0]);
}

#[test]
fn segment_projection_sums_the_squares_at_full_width() {
    let p = aoe::segment_project([-1.0, -25.679682, 9.249363], [23.061733, 10.033463, 0.0], [-9.672529, 6.6017036, -18.03825]);
    assert_eq!(p, [13.841623, -3.6513023, 3.5442228]);
}

#[test]
fn creatures_enter_and_leave_a_circle() {
    let circle = Circle { position: [0.0; 3], radius: 5.0 };
    let entries = [creature(1, -4.0, false), creature(2, 0.0, true), creature(3, 3.0, false), creature(4, 4.5, true)];
    let steps = aoe::update_sub_areas(circle, &entries, None);
    assert_eq!(
        steps,
        vec![Step::Add(ObjectId(1)), Step::Event { entered: true, creature: ObjectId(1) }, Step::Add(ObjectId(3)), Step::Event { entered: true, creature: ObjectId(3) }]
    );
    let mut far = creature(1, 0.0, true);
    far.position = [0.0, 6.0, 0.0];
    let entries = [far, creature(2, 0.0, true)];
    let steps = aoe::update_sub_areas(circle, &entries, None);
    assert_eq!(steps, vec![Step::Remove(ObjectId(1)), Step::Event { entered: false, creature: ObjectId(1) }]);
}

#[test]
fn an_object_past_the_circle_ends_the_walk() {
    let circle = Circle { position: [0.0; 3], radius: 5.0 };
    let entries = [creature(1, 1.0, false), creature(2, 20.0, false), creature(3, 21.0, false)];
    let steps = aoe::update_sub_areas(circle, &entries, None);
    assert_eq!(steps.len(), 2);
}

#[test]
fn a_creature_passed_through_is_entered_and_left_at_once() {
    let circle = Circle { position: [0.0; 3], radius: 12.0 };
    let steps = aoe::update_sub_areas(circle, &[creature(7, 10.0, false)], Some([30.0, 0.0, 0.0]));
    // : added and sent an entered event, then (taken as outside) removed and
    // sent a left event, in that order.
    assert_eq!(
        steps,
        vec![Step::Add(ObjectId(7)), Step::Event { entered: true, creature: ObjectId(7) }, Step::Remove(ObjectId(7)), Step::Event { entered: false, creature: ObjectId(7) }]
    );
}

#[test]
fn remove_from_sub_areas_takes_out_the_holders_inside() {
    let entries = [creature(1, 1.0, true), creature(2, 2.0, false), creature(3, 50.0, true)];
    let steps = aoe::remove_from_sub_areas(&entries, |p| p[0] < 10.0);
    assert_eq!(steps, vec![Step::Remove(ObjectId(1)), Step::Event { entered: false, creature: ObjectId(1) }]);
}

#[test]
fn the_walk_of_a_trigger_and_an_encounter() {
    let entries = [creature(1, 0.0, false), creature(2, 1.0, false), creature(3, 2.0, false), creature(4, 9.0, false)];
    let inside = |p: [f32; 3]| Ok(p[0] < 5.0);
    let take = |_| Candidate::Take;
    let w = aoe::walk(Branch::Trigger, true, 1, 0, 0, (0.0, 5.0), &entries, inside, take).unwrap();
    assert_eq!((w.found, w.write), (Some(ObjectId(1)), Some(1)));
    let w = aoe::walk(Branch::Trigger, false, 1, 0, 3, (0.0, 5.0), &entries, inside, take).unwrap();
    assert_eq!((w.found, w.write), (None, Some(0)));
    let w = aoe::walk(Branch::Trigger, true, 1, 1, 0, (0.0, 5.0), &entries, inside, take).unwrap();
    assert_eq!((w.found, w.write), (None, None));
    // An encounter's next starts one past its stored index, and tests only the first of the type.
    let w = aoe::walk(Branch::Encounter, false, 1, 0, 0, (0.0, 5.0), &entries, inside, take).unwrap();
    assert_eq!((w.found, w.write), (Some(ObjectId(2)), Some(2)));
    let outside_first = |p: [f32; 3]| Ok(p[0] > 0.5 && p[0] < 5.0);
    let w = aoe::walk(Branch::Encounter, true, 1, 0, 0, (0.0, 5.0), &entries, outside_first, take).unwrap();
    assert_eq!(w.found, None, "the first creature is outside: the walk ends");
    let w = aoe::walk(Branch::Trigger, true, 1, 0, 0, (0.0, 5.0), &entries, inside, |id| if id.0 == 1 { Candidate::Skip } else { Candidate::Take }).unwrap();
    assert_eq!(w.found, Some(ObjectId(2)));
    assert!(aoe::walk(Branch::Trigger, true, 1, 0, 0, (0.0, 5.0), &entries, inside, |_| Candidate::NotCreature).is_err());
    let mut gone = entries;
    gone[0].exists = false;
    assert!(aoe::walk(Branch::Trigger, false, 1, 0, 0, (0.0, 5.0), &gone, inside, take).is_err());
}

#[test]
fn the_type_filter_is_exact() {
    assert!(aoe::type_matches(1, 5) && !aoe::type_matches(1, 6) && aoe::type_matches(0x7fff, 1) && aoe::type_matches(0x20, 0xc) && !aoe::type_matches(0, 5));
}

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn push(a: Answer) -> Vec<Value> {
    match a {
        Answer::Push(v) => v,
        other => panic!("{other:?}"),
    }
}

fn object_of(v: Vec<Value>) -> u32 {
    match v.as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_trigger_finds_the_creature_standing_in_it() {
    let Some((mut r, _)) = runner() else { return };
    let player = r.server.party.creatures[0];
    let area = r.server.area.as_ref().unwrap();
    let mut chosen = None;
    for t in area.things() {
        let Thing::Trigger(t) = t else { continue };
        if t.points.len() < 3 || t.is_transition != 0 {
            continue;
        }
        let n = t.points.len() as f32;
        let c = (0..3).map(|i| t.points.iter().map(|p| f32::from_bits(p[i])).sum::<f32>() / n).collect::<Vec<_>>();
        let at = [c[0], c[1], c[2]];
        let shape = tsl_sim::subarea::Subareas::shape(area, t.object.id).unwrap();
        if shape.contains(at, 1.0) == Ok(true) {
            chosen = Some((t.object.id.0, at));
            break;
        }
    }
    let Some((trigger, at)) = chosen else {
        eprintln!("no trigger with an interior point; skipped");
        return;
    };
    r.server.area.as_mut().unwrap().set_position(ObjectId(player), at.map(f32::to_bits), true);
    let args = [Value::Object(trigger), Value::Int(1), Value::Int(0)];
    let found = object_of(push(r.engine_call("GetFirstInPersistentObject", &args, trigger)));
    assert!(found != INVALID, "the creature in the trigger is found");
    let mut seen = vec![found];
    for _ in 0..40 {
        let next = object_of(push(r.engine_call("GetNextInPersistentObject", &args, trigger)));
        if next == INVALID {
            break;
        }
        seen.push(next);
    }
    assert!(seen.contains(&player), "{seen:?}");
    let args = [Value::Object(trigger), Value::Int(1), Value::Int(1)];
    assert_eq!(object_of(push(r.engine_call("GetFirstInPersistentObject", &args, trigger))), INVALID);
}

/// CSWSTrigger's constructor calls CServerAIMaster::AddObject(0), so each trigger is in the AI list and its AIUpdate
/// runs: a sign trigger's script queues ActionStartConversation in the trigger's own queue.
#[test]
fn every_trigger_is_in_the_ai_list() {
    let Some((r, _)) = runner() else { return };
    let area = r.server.area.as_ref().unwrap();
    let triggers: Vec<u32> = area.things().filter_map(|t| if let Thing::Trigger(t) = t { Some(t.object.id.0) } else { None }).collect();
    assert!(!triggers.is_empty());
    for t in triggers {
        assert!(r.server.ai.lists[0].contains(&t), "trigger {t:#x} is not in the AI list");
    }
}

const CIRCLE_2DA: &str = "2DA V2.0\n\n    SHAPE RADIUS WIDTH LENGTH ONENTER ONEXIT HEARTBEAT LABEL\n0   C     5.0    ****  ****   ****    ****   testhb    Test_AoE\n";

#[test]
fn a_persistent_effect_on_a_creature_enters_beats_and_ends() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let player = r.server.party.creatures[0];
    r.server.rules.rule_tables.as_mut().unwrap().persistent = Some(tsl_world::c2da::C2da::load(CIRCLE_2DA.as_bytes()).unwrap());
    let effect = push(r.engine_call("EffectAreaOfEffect", &[Value::Int(0), Value::String(String::new()), Value::String("testhb".into()), Value::String(String::new())], player));
    let before = r.server.area.as_ref().unwrap().subareas.len();
    let done = r.engine_call("ApplyEffectToObject", &[Value::Int(1), effect[0].clone(), Value::Object(player), Value::Float(12.0)], player);
    assert!(matches!(done, Answer::Push(_)), "{done:?}");
    let area = r.server.area.as_ref().unwrap();
    assert_eq!(area.subareas.len(), before + 1);
    let aoe_id = *area.subareas.last().unwrap();
    let Some(Thing::AreaOfEffect(a)) = area.get(aoe_id) else { panic!("an area of effect") };
    assert_eq!((a.shape, f32::from_bits(a.radius), a.linked_to_object, a.creator), (0, 5.0, player, player));
    assert_eq!(a.scripts[0], b"testhb");
    assert_eq!(&a.object.tag, b"test_aoe");
    assert!(r.server.state(player).unwrap().subareas.contains(&aoe_id));
    r.frame(33_333, &mut lenient);
    assert_eq!(r.server.state(aoe_id.0).unwrap().records.entering, player);
    let args = [Value::Object(aoe_id.0), Value::Int(1), Value::Int(0)];
    let mut seen = vec![object_of(push(r.engine_call("GetFirstInPersistentObject", &args, aoe_id.0)))];
    while *seen.last().unwrap() != INVALID && seen.len() < 40 {
        seen.push(object_of(push(r.engine_call("GetNextInPersistentObject", &args, aoe_id.0))));
    }
    assert!(seen.contains(&player), "{seen:?}");
    // Everyone found stands inside the circle (and the player's own subarea list holds it).
    for &id in seen.iter().filter(|&&i| i != INVALID) {
        let d = r.thing(id).unwrap().object().position();
        let c = r.thing(player).unwrap().object().position();
        assert!(((d[0] - c[0]).powi(2) + (d[1] - c[1]).powi(2)).sqrt() <= 5.1);
    }
    assert_eq!(object_of(push(r.engine_call("GetAreaOfEffectCreator", &[Value::Object(aoe_id.0)], player))), player);
    for _ in 0..(8 * 30) {
        r.frame(33_333, &mut lenient);
    }
    assert!(r.stats.missing_scripts.get("testhb").copied().unwrap_or(0) >= 1, "{:?}", r.stats.missing_scripts);
    for _ in 0..(8 * 30) {
        r.frame(33_333, &mut lenient);
    }
    assert!(r.thing(aoe_id.0).is_none(), "the area of effect ended with its effect");
    assert!(!r.server.area.as_ref().unwrap().subareas.contains(&aoe_id));
    assert!(!r.server.state(player).unwrap().subareas.contains(&aoe_id), "the creature left it (RemoveFromSubAreas)");
}
