//! Needs the install and the 101PER test save; skipped without them.

use std::path::PathBuf;

use tsl_sim::Walkmesh;
use tsl_nwscript::vm::Value;
use tsl_sim::dialogue;
use tsl_sim::script::{Answer, Engine, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::{Area, Thing};
use tsl_walkmesh::{DirectLine, Walker, WalkerObjects};
use tsl_world::ObjectId;

fn loaded() -> Option<Runner> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("101PER");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or no 101PER test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 500, &mut lenient);
    Some(r)
}

fn run(r: &mut Runner, seconds: u32) {
    let mut lenient = Lenient::new(&r.scripts.defs);
    for _ in 0..seconds * 30 {
        r.frame(33_333, &mut lenient);
    }
}

/// The placeables with `tag` and where they stand.
fn placeables(r: &Runner, tag: &[u8]) -> Vec<(u32, [f32; 3])> {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().filter_map(|&id| match area.get(id) {
        Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag) => Some((id.0, p.object.position())),
        _ => None,
    }).collect()
}

fn direct_line<W: Walkmesh>(area: &Area<W>, walker: &Walker, from: [f32; 3], to: [f32; 3]) -> DirectLine {
    tsl_walkmesh::test_direct_line(&area.walkmesh, from, to, walker.radius, walker.height, &mut WalkerObjects { objects: area, walker }).expect("TestDirectLine")
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

#[test]
fn a_destroyed_blocker_leaves_its_doorway_open_to_walks() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let walker = {
        let c = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap();
        Walker::new(pc, c.pathfind.radius, c.pathfind.personal_space, c.pathfind.height)
    };
    // The first administration door: the PeragusDoor1 of the medical bay's corridor, its blocker beside it.
    let blockers = placeables(&r, b"doorinvblk");
    assert!(blockers.len() >= 2, "101PER's PeragusDoor1 doors each have a blocker: {blockers:?}");
    let (blocker, at) = *blockers.iter().min_by(|a, b| a.1[0].partial_cmp(&b.1[0]).unwrap()).unwrap();
    // The player stands at the door's near side (the scouts' spot) and walks to a point beyond it, 7.6 m from the player.
    let (near, beyond) = ([-20.5f32, -21.0, 9.05], [-16.0f32, -26.0, 9.05]);
    assert!(flat(near, at) < 4.0 && flat(beyond, at) < 4.0, "the blocker at {at:?} stands between {near:?} and {beyond:?}");
    r.set_position(pc, near);
    let boxes_before = r.server.area.as_ref().unwrap().statics.len();
    assert!(r.server.area.as_ref().unwrap().statics.iter().any(|b| b.id == blocker), "the blocker has its static box");
    assert_eq!(direct_line(r.server.area.as_ref().unwrap(), &walker, near, beyond), DirectLine::Object, "the blocker is in the doorway while it stands");
    // The door opens; its OnOpen (a_removedoorblk) destroys the blocker.
    let opened = r.engine_call("ActionOpenDoor", &[Value::Object(nearest_door(&r, at))], pc);
    assert!(matches!(opened, Answer::Push(_)), "{opened:?}");
    run(&mut r, 8);
    assert!(placeables(&r, b"doorinvblk").iter().all(|b| b.0 != blocker), "the opened door's script destroyed its blocker");
    let area = r.server.area.as_ref().unwrap();
    // Its static box went with it, as RemoveFromArea takes it: no box names an id with no object.
    assert_eq!(area.statics.len(), boxes_before - 1, "one static box fewer");
    let orphans: Vec<u32> = area.statics.iter().filter(|b| area.get(ObjectId(b.id)).is_none()).map(|b| b.id).collect();
    assert!(orphans.is_empty(), "static boxes with no object: {orphans:?}");
    // The doorway is open to a walk again, and the player's queued move through it goes.
    let player_now = area.creature(ObjectId(pc)).unwrap().data.object.position();
    assert_eq!(direct_line(area, &walker, near, beyond), DirectLine::Clear, "the doorway after the blocker is gone");
    let goal = Value::Engine(tsl_sim::script::ENGINE_LOCATION, r.new_engine(Engine::Location { position: [-13.1, -28.0, 9.05], orientation: [1.0, 0.0, 0.0] }));
    let queued = r.engine_call("ActionMoveToLocation", &[goal, Value::Int(0)], pc);
    assert!(matches!(queued, Answer::Push(_)), "{queued:?}");
    run(&mut r, 15);
    let end = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    eprintln!("the player from {player_now:?} to {end:?}");
    assert!(flat(end, beyond) < flat(player_now, beyond) && end[1] < -24.0, "the player walked through the doorway: {player_now:?} -> {end:?}");
}

/// The nearest door to `at`.
fn nearest_door(r: &Runner, at: [f32; 3]) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().filter_map(|&id| match area.get(id) {
        Some(Thing::Door(d)) => Some((id.0, flat(d.object.position(), at))),
        _ => None,
    }).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).expect("a door").0
}

#[test]
fn an_open_door_action_on_an_open_door_says_why_it_does_nothing() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let at = placeables(&r, b"doorinvblk").into_iter().min_by(|a, b| a.1[0].partial_cmp(&b.1[0]).unwrap()).expect("a blocker").1;
    r.set_position(pc, [-20.5, -21.0, 9.05]);
    let door = nearest_door(&r, at);
    assert!(matches!(r.engine_call("ActionOpenDoor", &[Value::Object(door)], pc), Answer::Push(_)));
    run(&mut r, 8);
    let state = |r: &Runner| match r.server.area.as_ref().unwrap().get(ObjectId(door)) {
        Some(Thing::Door(d)) => (d.current_open_state, d.object.animation),
        _ => panic!("the door"),
    };
    let opened = state(&r);
    assert_ne!(opened.0, tsl_sim::door::CLOSED, "the door opened");
    r.server.presentation.log.clear();
    assert!(matches!(r.engine_call("ActionOpenDoor", &[Value::Object(door)], pc), Answer::Push(_)));
    run(&mut r, 3);
    assert_eq!(state(&r), opened, "the open door stays as it was");
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty(), "the action ended");
    let said: Vec<&String> = r.server.presentation.log.iter().filter(|l| l.contains("open door") && l.contains("ends at once: the door is not closed")).collect();
    assert_eq!(said.len(), 1, "one line says why: {:?}", r.server.presentation.log);
    assert!(said[0].contains("0x2726") || said[0].contains("the test at"), "{said:?}");
}
