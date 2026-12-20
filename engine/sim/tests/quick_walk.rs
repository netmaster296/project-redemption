//! The quick walk in tsl-sim: a creature a client steers walks by
//! WalkUpdateLocation_QuickWalk, which
//! AIActionMoveToPoint starts (QuickWalk(1) once the path is found) and UpdateState's quick
//! walks take on (QuickWalk(0) each frame), over installed modules. Needs the install; passes
//! without checking anything when it isn't there.
//!
//! Two differences are the game's, and the check allows for them:
//! - While the steered creature plans (movement state 2, its move at the head), UpdateState's
//! quick walks already run its QuickWalk(0): over the request's empty path the ease is 0.1, so
//! its walk starts from 0.1 and ramps up a second's worth a second. The unsteered walk
//! is given the same to start from (and the steered one is checked to have had it).
//! - AIActionMoveToPoint, run every update for the unsteered creature, stops it within 0.1 of its
//! goal (`Stop::AlreadyThere`, put on the goal); the steered creature's AIActionMoveToPoint
//! answers at once while it walks (movement state 0), so it walks on to its path's end. There
//! the unsteered walk's positions but the goal it was put on are the first of the steered
//! one's.
//!
//! Each walk is one update of the creature (its queue empty) 40 ms before the move, so the first
//! update of the move is 40 ms after the last too.

use std::path::Path;

use tsl_nwscript::commands::actions::kind;
use tsl_sim::actions::move_params;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::walk::{NEW, Stop};
use tsl_world::ObjectId;

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
/// Modules with creatures standing about (the walks' own set).
const MODULES: [&str; 4] = ["101per", "201tel", "301nar", "601dan"];
/// The time between updates: whole milliseconds, so both walks see the same time each step.
const STEP_US: u64 = 40_000;
const STEPS: usize = 750;

fn load(game: &Path, module: &str) -> Result<(Runner, Lenient), String> {
    let server = Server::load_module(game, module)?;
    let defs = tsl_sim::script::definitions(game)?;
    let mut r = Runner::new(server, defs);
    // Steering here is the tests' own (`steer`), party members' too.
    r.steer_party = false;
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Ok((r, lenient))
}

/// What one walk did: the positions it went through (each new one once), its facing, and
/// movement state at the end, how it ended, and the step its move left the queue.
#[derive(Debug, PartialEq)]
struct Walk {
    positions: Vec<[u32; 3]>,
    facing: [u32; 3],
    speed: u32,
    stop: Option<Stop>,
    done_at: Option<usize>,
    start_speed: Option<u32>,
    /// The step it first moved in.
    first_move: Option<usize>,
}

const PLANNING_EASE: f32 = 0.1;

fn bits(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

fn position(r: &Runner, id: u32) -> ([f32; 3], [f32; 3]) {
    let c = r.server.area.as_ref().and_then(|a| a.creature(ObjectId(id))).expect("creature");
    (c.data.object.position(), c.data.object.orientation())
}

fn moving(r: &Runner, id: u32) -> bool {
    r.server.state(id).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == kind::MOVE_TO_POINT))
}

/// `id` told to walk (or run) to `goal`, then updated every 40 ms: steered, UpdateState's quick
/// walks (every level) and then its AI update; else its AI update alone.
fn walk(r: &mut Runner, lenient: &mut Lenient, id: u32, goal: [f32; 3], run: bool, steered: bool) -> Walk {
    r.steer(id, steered);
    r.server.state_mut(id).actions.nodes.clear();
    r.server.clock.advance(STEP_US);
    r.update_actions(id, lenient);
    r.server.state_mut(id).motion.stop = None;
    r.server.state_mut(id).motion.speed = PLANNING_EASE;
    let area = r.server.area_id();
    let params = move_params(goal, area, tsl_nwscript::commands::INVALID, u32::from(run), 0.0, 0, 0.0, [0.0; 2], (0, 0));
    r.add_move_to_front(id, NEW, params);
    let mut out = Walk { positions: vec![bits(position(r, id).0)], facing: [0; 3], speed: 0, stop: None, done_at: None, start_speed: None, first_move: None };
    for step in 0..STEPS {
        r.server.clock.advance(STEP_US);
        if steered {
            for level in (0..5).rev() {
                tsl_sim::walk::quick_walks(r, level, lenient);
            }
        }
        r.update_actions(id, lenient);
        let p = bits(position(r, id).0);
        if out.positions.last() != Some(&p) {
            out.positions.push(p);
        }
        // as the walk sets off (the step before its first move).
        if out.positions.len() == 1 {
            out.start_speed = r.server.state(id).map(|s| s.motion.speed.to_bits());
        } else {
            out.first_move.get_or_insert(step);
        }
        if !moving(r, id) {
            out.done_at = Some(step);
            break;
        }
    }
    let (_, facing) = position(r, id);
    let s = r.server.state(id).expect("state");
    out.facing = bits(facing);
    out.speed = s.motion.speed.to_bits();
    out.stop = s.motion.stop;
    out
}

#[test]
fn a_steered_creature_walks_by_the_quick_walk_as_the_game_walks_the_same_move() {
    let game = Path::new(INSTALL);
    if !game.is_dir() {
        eprintln!("no install; skipped");
        return;
    }
    let mut compared = 0;
    let mut arrived = 0;
    let mut steps = 0;
    let mut failures = Vec::new();
    for module in MODULES {
        let (mut a, mut la) = load(game, module).unwrap();
        let (mut b, mut lb) = load(game, module).unwrap();
        let mut ids: Vec<u32> = a.server.area.as_ref().unwrap().objects.keys().filter(|id| a.creature_of(id.0).is_some()).map(|id| id.0).collect();
        ids.sort();
        for (k, &id) in ids.iter().take(8).enumerate() {
            if a.dead_or_dying(id) {
                continue;
            }
            // 6 m away, in a direction of its own; walking, every other one running.
            let (at, _) = position(&a, id);
            let angle = k as f32 * std::f32::consts::FRAC_PI_4;
            let mut goal = [at[0] + 6.0 * angle.cos(), at[1] + 6.0 * angle.sin(), at[2]];
            goal[2] = a.compute_height(goal);
            let run = k % 2 == 1;
            let unsteered = walk(&mut a, &mut la, id, goal, run, false);
            let steered = walk(&mut b, &mut lb, id, goal, run, true);
            compared += 1;
            steps += unsteered.positions.len();
            if unsteered.stop == Some(Stop::Arrived) {
                arrived += 1;
            }
            let moved = unsteered.positions.len() > 1;
            // The steered walk set off from the ease its planning left.
            let eased = !moved || steered.start_speed == Some(PLANNING_EASE.to_bits());
            let near_goal = unsteered.stop == Some(Stop::AlreadyThere) && moved;
            let same = if near_goal {
                // Stopped by its goal's distance: the same way, as far as it walked.
                steered.positions.starts_with(&unsteered.positions[..unsteered.positions.len() - 1]) && steered.stop == Some(Stop::Arrived)
            } else {
                // A walk that never moved: the steered creature's planning updates still level and
                // normalize its facing (SetOrientation), so only a walk's facing is compared.
                unsteered.positions == steered.positions && (!moved || unsteered.facing == steered.facing) && unsteered.speed == steered.speed && unsteered.stop == steered.stop
            };
            // As many steps from its first move to its end; the quick walk sets off a step after
            // WalkUpdateLocation would.
            let steps_walked = |w: &Walk| w.done_at.zip(w.first_move).map(|(d, f)| d - f);
            let behind = near_goal
                || !moved
                || (steps_walked(&unsteered) == steps_walked(&steered) && unsteered.first_move.map(|f| f + 1) == steered.first_move);
            if !same || !behind || !eased {
                let first = unsteered.positions.iter().zip(&steered.positions).position(|(x, y)| x != y);
                failures.push(format!(
                    "{module} {id:#x} to {goal:?} ({}): unsteered {} positions, {:?} at {:?}; steered {} positions, {:?} at {:?}, from {:?}; first different position {first:?}; end facing {:?} / {:?}, {} / {}",
                    if run { "run" } else { "walk" },
                    unsteered.positions.len(),
                    unsteered.stop,
                    unsteered.done_at,
                    steered.positions.len(),
                    steered.stop,
                    steered.done_at,
                    steered.start_speed.map(f32::from_bits),
                    unsteered.facing.map(f32::from_bits),
                    steered.facing.map(f32::from_bits),
                    f32::from_bits(unsteered.speed),
                    f32::from_bits(steered.speed),
                ));
            }
            // The steered creature stands with its move gone.
            let st = b.server.state(id).unwrap();
            if steered.done_at.is_some() && (st.motion.movement_state != 1 && steered.stop != Some(Stop::NoPath)) {
                failures.push(format!("{module} {id:#x}: steered walk ended in movement state {}", st.motion.movement_state));
            }
            // Both worlds go on from the same state.
            a.steer(id, false);
            b.steer(id, false);
        }
    }
    eprintln!("{compared} moves compared ({arrived} arrived), {steps} positions");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(arrived >= 8 && steps >= 400, "too few walks to say anything: {compared} compared, {arrived} arrived, {steps} positions");
}

/// Frames as the game runs them: a steered creature's move goes through UpdateState's quick
/// walks to its path's end and stands there (movement state 1, the move gone, within a
/// millimetre of the path's last point), its movement state 0 while it walks (an unsteered
/// walker's is -1).
#[test]
fn a_steered_creature_walks_its_moves_to_their_ends_in_frames() {
    let game = Path::new(INSTALL);
    if !game.is_dir() {
        eprintln!("no install; skipped");
        return;
    }
    let (mut r, mut lenient) = load(game, "201tel").unwrap();
    let mut ids: Vec<u32> = r.server.area.as_ref().unwrap().objects.keys().filter(|id| r.creature_of(id.0).is_some()).map(|id| id.0).collect();
    ids.sort();
    let mut arrived = 0;
    for (k, &id) in ids.iter().take(6).enumerate() {
        let (at, _) = position(&r, id);
        let angle = k as f32 * 1.1;
        let mut goal = [at[0] + 5.0 * angle.cos(), at[1] + 5.0 * angle.sin(), at[2]];
        goal[2] = r.compute_height(goal);
        r.steer(id, true);
        r.server.state_mut(id).actions.nodes.clear();
        r.server.state_mut(id).motion.stop = None;
        let area = r.server.area_id();
        r.add_move_to_front(id, NEW, move_params(goal, area, tsl_nwscript::commands::INVALID, 0, 0.0, 0, 0.0, [0.0; 2], (0, 0)));
        let mut walking_state = None;
        for _ in 0..600 {
            r.frame(33_333, &mut lenient);
            let s = r.server.state(id).unwrap();
            if s.motion.stop.is_some() || !moving(&r, id) {
                break;
            }
            if position(&r, id).0 != at {
                walking_state.get_or_insert(s.motion.movement_state);
            }
        }
        let s = r.server.state(id).unwrap();
        if s.motion.stop == Some(Stop::Arrived) {
            arrived += 1;
            assert_eq!(walking_state, Some(0), "{id:#x}: the movement state while it walks");
            assert_eq!(s.motion.movement_state, 1, "{id:#x}: stands at the end");
            assert!(!moving(&r, id), "{id:#x}: the move left the queue");
            assert!(s.motion.arrival.is_some_and(|e| e <= 0.001), "{id:#x}: {:?} from its path's end", s.motion.arrival);
        }
        r.steer(id, false);
    }
    assert!(arrived >= 2, "only {arrived} moves arrived");
}

/// tsl-sim's default (`Runner::steer_party`): the player and the party members are steered, as
/// TestObjectVisible makes the player's own creature and any party member in
/// the game, so their moves are the quick walk's: in frames a member's move walks in movement
/// state 0 and ends standing (1) at its path's end (within a millimetre) with the move gone. With
/// `steer_party` off the same move is WalkUpdateLocation's: AIActionMoveToPoint stops it within 0.1
/// of its goal (`Stop::AlreadyThere`). A creature outside the party is steered only when `steer`
/// says.
#[test]
fn the_party_walks_by_the_quick_walk_by_default() {
    let game = Path::new(INSTALL);
    let save = Path::new("__REDEMPTION_TEST_SAVES__/201TEL");
    if !game.is_dir() || !save.is_dir() {
        eprintln!("no install or 201TEL save; skipped");
        return;
    }
    let walked = |steer_party: bool| {
        let defs = tsl_sim::script::definitions(game).unwrap();
        let mut r = Runner::new(Server::load_save(game, save).unwrap(), defs);
        assert!(r.steer_party, "on by default");
        r.steer_party = steer_party;
        let mut lenient = Lenient::new(&r.scripts.defs);
        tsl_sim::load::run_load(&mut r, 0, &mut lenient);
        let party = r.server.party.creatures.clone();
        assert!(party.len() >= 2, "the save's party: {party:x?}");
        let stranger = r.server.area.as_ref().unwrap().objects.keys().map(|id| id.0).find(|&id| r.creature_of(id).is_some() && !r.party_member(id)).expect("a creature outside the party");
        assert_eq!(party.iter().map(|&id| r.steered(id)).collect::<Vec<_>>(), vec![steer_party; party.len()]);
        assert!(!r.steered(stranger));
        r.steer(stranger, true);
        assert!(r.steered(stranger));
        r.steer(stranger, false);
        // A member told to walk 5 m, its follow action out of the way.
        let id = party[1];
        let (at, _) = position(&r, id);
        let mut goal = [at[0] + 5.0, at[1], at[2]];
        goal[2] = r.compute_height(goal);
        r.server.state_mut(id).actions.nodes.clear();
        r.server.state_mut(id).motion.stop = None;
        let area = r.server.area_id();
        r.add_move_to_front(id, NEW, move_params(goal, area, tsl_nwscript::commands::INVALID, 0, 0.0, 0, 0.0, [0.0; 2], (0, 0)));
        let mut walking_state = None;
        for _ in 0..600 {
            r.frame(33_333, &mut lenient);
            if r.server.state(id).unwrap().motion.stop.is_some() || !moving(&r, id) {
                break;
            }
            if position(&r, id).0 != at {
                walking_state.get_or_insert(r.server.state(id).unwrap().motion.movement_state);
            }
        }
        let s = r.server.state(id).unwrap();
        (walking_state, s.motion.stop, s.motion.movement_state, moving(&r, id), position(&r, id).0 != at, s.motion.arrival)
    };
    let (state, stop, end, still_moving, moved, arrival) = walked(true);
    assert!(moved, "the member walked");
    assert_eq!((state, stop, end, still_moving), (Some(0), Some(Stop::Arrived), 1, false), "steered: the quick walk");
    assert!(arrival.is_some_and(|e| e <= 0.001), "steered: at its path's end ({arrival:?})");
    let unsteered = walked(false);
    assert!(unsteered.4, "the member walked unsteered too");
    assert_eq!(unsteered.1, Some(Stop::AlreadyThere), "unsteered: WalkUpdateLocation's walk, stopped near its goal: {unsteered:?}");
}
