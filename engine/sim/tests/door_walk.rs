//! The queued OpenDoor walk at an unreachable use point ( "Walks to
//! doors and some uses"): needs the install and the 101PER test save; skipped without them.
//!
//! From the wake spot the medbay's doors' use points are out of the path graph (the medbay
//! door is locked closed, and the game's own pathfinder answers the same requests failed:
//! `walkmesh-reference --paths` with ORACLE_PATH_REQUEST, 0 different). The move must therefore
//! end the way the engine ends it, every cycle: failure branch stands the creature
//! (READY), starts the next move from here (GOAL=here, GOAL_AREA), waits the pathfinding wait
//! (AddPathfindingWaitActionToFront: 0.1 for a client object, 2 to 4 seconds otherwise), fails
//! the move, and the door action re-queues the group - the retry never ends. A test for
//! walk.rs: if the failure branch leaves the goal at the use point instead of moving it here
//! the failed request keeps DONE with an empty path: the next move "arrives" where it stands
//! without planning again and the queue cycles at half-second cadence (the audit's 0.5 s cycle).
//! The other test pins the good case: a player 3.5 m from a locked hatch walks to its use
//! point, and the open group runs to its end (OnFailToOpen, no walk left in the queue).

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::walk::Stop;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("101PER");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 101PER test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn door(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.things()
        .find_map(|t| match t {
            Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(tag.as_bytes()) => Some(d.object.id.0),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no door {tag}"))
}

/// A door of `tag` whose use point is the farthest from the player: from the wake spot none of
/// them is reachable (the path graph is cut by the locked doors), and the farthest is the one
/// that takes its full 100 planner steps per cycle rather than failing by luck.
fn far_door(r: &Runner, tag: &str, pc: u32) -> u32 {
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let area = r.server.area.as_ref().unwrap();
    let mut doors: Vec<(u32, f32)> = area
        .things()
        .filter_map(|t| match t {
            Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(tag.as_bytes()) => Some(d.object.id.0),
            _ => None,
        })
        .map(|id| {
            let (use_pt, _) = r.use_range(pc, id).expect("use range");
            (id, ((use_pt[0] - at[0]).powi(2) + (use_pt[1] - at[1]).powi(2)).sqrt())
        })
        .collect();
    doors.sort_by(|a, b| b.1.total_cmp(&a.1));
    assert!(!doors.is_empty(), "no door {tag}");
    doors[0].0
}

#[test]
fn unreachable_open_door_cycles_no_path_as_expected() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let at0 = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let id = far_door(&r, "peragusdoor1", pc);
    match r.engine_call("ActionOpenDoor", &[Value::Object(id)], pc) {
        Answer::Push(_) => {}
        other => panic!("ActionOpenDoor: {other:?}"),
    }
    let mut no_path = 0;
    let mut arrived = 0;
    let mut goal_pinned_here = false;
    for _ in 0..420 {
        r.frame(33_333, &mut lenient);
        if let Some(stop) = r.server.state_mut(pc).motion.stop.take() {
            match stop {
                Stop::NoPath => {
                    no_path += 1;
                    // failure branch: the request's goal is now where the
                    // creature stands (walk.rs with tsl-walkmesh's move_to_point.rs:523-526).
                    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
                    let p = r.server.state(pc).unwrap().motion.path.as_ref().expect("the request survives the failure");
                    let goal = p.info.v(tsl_walkmesh::pathfind::field::GOAL);
                    goal_pinned_here |= (goal[0] - at[0]).abs() < 1e-3 && (goal[1] - at[1]).abs() < 1e-3;
                }
                Stop::Arrived => arrived += 1,
                _ => {}
            }
        }
    }
    assert!(goal_pinned_here, "the failed move left the request's goal at the player, not at the use point");
    // the game's cadence: every cycle the move plans its 100 steps, fails, waits its
    // pathfinding wait and is re-queued: no arrival, and the retry never ends.
    assert_eq!(arrived, 0, "the player must not arrive at an unreachable use point");
    assert!(no_path >= 2, "the engine re-plans and fails the move every cycle, saw {no_path} NoPath ends");
    assert!(!r.server.state(pc).unwrap().actions.nodes.is_empty(), "the door group keeps re-queuing");
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    assert_eq!(at, at0, "the player never moved");
    assert_eq!(r.stats.planner_refusals, 0, "the planner refused no request (a refusal is a model gap)");
    let _ = door(&r, "peragusdoor1");
}

#[test]
fn near_locked_hatch_walks_and_fails_to_open() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let id = door(&r, "medclosetdoor");
    let (use_pt, _) = r.use_range(pc, id).unwrap();
    let dpos = {
        let area = r.server.area.as_ref().unwrap();
        match area.get(ObjectId(id)) {
            Some(Thing::Door(d)) => d.object.position(),
            _ => panic!("door gone"),
        }
    };
    let mut spot = None;
    'ring: for radius in [3.5f32, 4.0, 4.5, 5.0] {
        for k in 0..16 {
            let a = std::f32::consts::TAU * k as f32 / 16.0;
            let c = [dpos[0] + radius * a.cos(), dpos[1] + radius * a.sin(), dpos[2]];
            if r.server.area.as_ref().unwrap().walkmesh.position_walkable(c).unwrap_or(false) {
                spot = Some(c);
                break 'ring;
            }
        }
    }
    let spot = spot.expect("a walkable spot near the hatch");
    r.set_position(pc, spot);
    match r.engine_call("ActionOpenDoor", &[Value::Object(id)], pc) {
        Answer::Push(_) => {}
        other => panic!("ActionOpenDoor: {other:?}"),
    }
    for _ in 0..300 {
        r.frame(33_333, &mut lenient);
        if r.server.state(pc).unwrap().actions.nodes.is_empty() {
            break;
        }
    }
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty(), "the open group ran to its end");
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    // The walk stops short by the node's range with the request's step tolerance
    // (ComputeStepTolerance: ftol(1.1 / 0.5) = 2 cells); what matters is that it walked the
    // 3.5 m and the open ran in range (the group ended with the locked door's OnFailToOpen).
    // In range is GetIsInUseRange's: the use point nearest the walker where it stands
    // not the one it started from (GetUseRange picks the nearer of the door's two each time).
    let _ = use_pt;
    assert!(r.in_use_range(pc, id, 0.0), "the player walked to the use point: at {at:?}, the nearest use point {:?}", r.use_range(pc, id));
    assert!(((at[0] - spot[0]).powi(2) + (at[1] - spot[1]).powi(2)).sqrt() >= 1.0, "the player moved");
    // The last walk ends where the closed door's blocking polygon stops it (Blocked, the
    // walk's door test posts it) or at the path's end; either way the player stood in front
    // of the hatch and the open ran there (locked: OnFailToOpen, the group ending).
    assert!(matches!(r.server.state(pc).unwrap().motion.stop, Some(Stop::Arrived | Stop::Blocked)), "the walk ended at the door");
    let area = r.server.area.as_ref().unwrap();
    match area.get(ObjectId(id)) {
        Some(Thing::Door(d)) => {
            assert_eq!(d.locked, 1, "a locked hatch without the key stays locked");
            assert_eq!(d.open_state, 0, "and closed");
        }
        _ => panic!("door gone"),
    }
    assert_eq!(r.stats.planner_refusals, 0, "the planner refused no request (a refusal is a model gap)");
}

#[test]
fn raw_zero_save_field_live_points_walk() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    {
        let area = r.server.area.as_mut().unwrap();
        match area.objects.get_mut(&ObjectId(pc)) {
            Some(Thing::Creature(c)) => {
                assert_ne!(c.data.party_member, 0, "the player is a party member");
                c.data.current_hit_points_read = 0;
                c.data.object.set_current_hp(20);
            }
            _ => panic!("player gone"),
        }
    }
    assert!(!r.dead_or_dying(pc), "a party member with live hit points is not dying, whatever the save field says");
    let id = door(&r, "medclosetdoor");
    let dpos = {
        let area = r.server.area.as_ref().unwrap();
        match area.get(ObjectId(id)) {
            Some(Thing::Door(d)) => d.object.position(),
            _ => panic!("door gone"),
        }
    };
    let mut spot = None;
    'ring: for radius in [3.5f32, 4.0, 4.5, 5.0] {
        for k in 0..16 {
            let a = std::f32::consts::TAU * k as f32 / 16.0;
            let c = [dpos[0] + radius * a.cos(), dpos[1] + radius * a.sin(), dpos[2]];
            if r.server.area.as_ref().unwrap().walkmesh.position_walkable(c).unwrap_or(false) {
                spot = Some(c);
                break 'ring;
            }
        }
    }
    r.set_position(pc, spot.expect("a walkable spot near the hatch"));
    match r.engine_call("ActionOpenDoor", &[Value::Object(id)], pc) {
        Answer::Push(_) => {}
        other => panic!("ActionOpenDoor: {other:?}"),
    }
    for _ in 0..300 {
        r.frame(33_333, &mut lenient);
        if r.server.state(pc).unwrap().actions.nodes.is_empty() {
            break;
        }
    }
    assert_ne!(r.server.state(pc).unwrap().motion.stop, Some(Stop::CantMove), "the walk did not die at the gate");
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty(), "the open group ran to its end");
}
