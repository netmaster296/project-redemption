//! CreateObject on the 201TEL test save (needs the install and the save; skipped without
//! them): the ids a creature and an item take, their place in the area, the tag table, the
//! AI level and the pending OnSpawn. The tours' recordings
//! check the ids and answers (`replay`: 63 creature calls).

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn runner() -> Option<(Runner, Lenient)> {
    runner_for("201TEL")
}

fn runner_for(name: &str) -> Option<(Runner, Lenient)> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join(name);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or {name} test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Answer {
    r.engine_call(name, args, INVALID)
}

/// Location(position, facing) and CreateObject(kind, template, it).
fn create(r: &mut Runner, kind: i32, template: &str, at: [f32; 3], facing: f32) -> Answer {
    let Answer::Push(v) = call(r, "Location", &[Value::Float(at[0]), Value::Float(at[1]), Value::Float(at[2]), Value::Float(facing)]) else { panic!("Location") };
    call(r, "CreateObject", &[Value::Int(kind), Value::String(template.into()), v[0].clone(), Value::Int(0)])
}

fn made(a: Answer) -> u32 {
    match a {
        Answer::Push(v) => match v.as_slice() {
            [Value::Object(o)] => *o,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn next_id(r: &Runner) -> u32 {
    r.server.ids.next_object[0]
}

#[test]
fn a_creature_takes_the_next_id_and_waits_for_its_spawn() {
    let Some((mut r, _)) = runner() else { return };
    let first = next_id(&r);
    let at = r.server.area.as_ref().unwrap().things().find_map(|t| matches!(t, Thing::Creature(_)).then(|| t.object().position())).unwrap();
    let id = made(create(&mut r, 1, "p_handmaiden", at, 90.0));
    assert_eq!(id, first, "the constructor's id");
    assert!(next_id(&r) > first, "and its items' after it");
    let area = r.server.area.as_ref().unwrap();
    let c = area.creature(ObjectId(id)).expect("in the area");
    assert_eq!(c.data.object.area, area.header.id);
    assert!(area.list.contains(&ObjectId(id)));
    assert!((c.data.object.position()[0] - at[0]).abs() < 20.5 && (c.data.object.position()[1] - at[1]).abs() < 20.5);
    assert_eq!(r.server.state(id).map(|s| s.spawned), Some(false), "OnSpawn runs at its first update");
    assert_eq!(r.server.ai.levels.get(&id), Some(&1));
    let tag = c.data.object.tag.clone();
    assert!(!tag.is_empty());
    let Answer::Push(v) = call(&mut r, "GetObjectByTag", &[Value::String(String::from_utf8_lossy(&tag).into()), Value::Int(0)]) else { panic!() };
    assert!(v.iter().any(|x| matches!(x, Value::Object(o) if r.server.area.as_ref().unwrap().creature(ObjectId(*o)).is_some())));
    // The next one is the id after the creature's items.
    let after = next_id(&r);
    assert_eq!(made(create(&mut r, 1, "p_handmaiden", at, 0.0)), after);
}

#[test]
fn an_item_takes_an_id_and_lies_in_the_area() {
    let Some((mut r, _)) = runner() else { return };
    let first = next_id(&r);
    let id = made(create(&mut r, 2, "g_i_medeqpmnt01", [1.0, 2.0, 3.0], 0.0));
    assert_eq!(id, first);
    assert_eq!(next_id(&r), first + 1);
    let Some(Thing::Item(item)) = r.server.area.as_ref().unwrap().get(ObjectId(id)) else { panic!("an item in the area") };
    assert_eq!(item.object.position(), [1.0, 2.0, 3.0]);
}

#[test]
fn other_types_make_nothing_or_are_not_modelled() {
    let Some((mut r, _)) = runner() else { return };
    let first = next_id(&r);
    // A type the routine has no case for: OBJECT_INVALID, no id taken.
    assert_eq!(made(create(&mut r, 8, "x", [0.0; 3], 0.0)), INVALID);
    assert_eq!(next_id(&r), first);
    // A waypoint and a store are not modelled.
    assert!(matches!(create(&mut r, 0x20, "x", [0.0; 3], 0.0), Answer::NotModelled(_)));
    assert!(matches!(create(&mut r, 0x80, "x", [0.0; 3], 0.0), Answer::NotModelled(_)));
    // A placeable (case 0x40) takes the next id, at the location as given, from its UTP; one whose
    // template is not there is kept too (the handler does not test LoadFromTemplate's answer).
    let id = made(create(&mut r, 0x40, "plc_footlckr", [1.0, 2.0, 3.0], 0.0));
    assert_eq!(id, first);
    let Some(Thing::Placeable(p)) = r.server.area.as_ref().unwrap().get(ObjectId(id)) else { panic!("a placeable in the area") };
    assert_eq!((p.object.position(), p.never_static), ([1.0, 2.0, 3.0], 1));
    let missing = made(create(&mut r, 0x40, "no_such_template", [0.0; 3], 0.0));
    assert_eq!(missing, first + 1);
    assert!(r.server.area.as_ref().unwrap().get(ObjectId(missing)).is_some());
}

#[test]
fn a_template_that_is_not_there_takes_an_id_and_answers_invalid() {
    let Some((mut r, _)) = runner() else { return };
    let first = next_id(&r);
    // Neither the template nor NW_BADGER is in the resources: the constructor's id is gone.
    assert_eq!(made(create(&mut r, 1, "no_such_template", [0.0; 3], 0.0)), INVALID);
    assert_eq!(next_id(&r), first + 1);
}

#[test]
fn a_solo_player_joins_the_client_party_and_a_new_creature_hears_and_sees_it_first() {
    let Some((mut r, _)) = runner() else { return };
    // A party of one with no leader change run: the client's party is empty until a creature
    // is made, when the player is in it (the recorded 851NIH commandos' first two events).
    r.server.party.creatures.truncate(1);
    r.server.party.client_slots.clear();
    let player = r.server.party.creatures[0];
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(player)).unwrap().data.object.position();
    let id = made(create(&mut r, 1, "p_handmaiden", at, 0.0));
    assert_eq!(r.server.party.client_slots, [player]);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.spawn_in(id, false, &mut lenient);
    let entry = r.server.state(id).unwrap().perception.entry(player).expect("the player is on its list");
    assert!(entry.seen());
}
