use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::vm::Value;
use tsl_sim::dialogue;
use tsl_sim::script::{Answer, Engine, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// The 001EBO test save, loaded and its load run (the player in the cockpit room). None without the save.
fn loaded(game: &Path) -> Option<(Runner, PathBuf)> {
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("001EBO");
    if !save.is_dir() {
        eprintln!("no 001EBO test save; skipped");
        return None;
    }
    let server = Server::load_save(game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 500, &mut lenient);
    Some((r, save))
}

/// The viewer's module change (playsim.rs `enter_at`): the party carried along, the load's events run.
fn enter(r: &mut Runner, save: &Path, module: &str, tag: &[u8]) {
    r.server.enter_module_at(save, module, (!tag.is_empty()).then_some(tag)).expect("the module loads");
    r.scripts.clear();
    r.transitions.clear();
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(r, 0, &mut lenient);
}

fn by_tag(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    let area = r.server.area.as_ref().unwrap();
    area.creature(ObjectId(id)).map(|c| c.data.object.position()).or_else(|| area.get(ObjectId(id)).map(|t| t.object().position())).unwrap_or_else(|| panic!("{id:#x} is not in the area (the player {:#x}, party {:x?})", dialogue::player_creature(r), r.server.party.creatures))
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Frames of 1/30 s for `seconds`.
fn run(r: &mut Runner, seconds: u32) {
    let mut lenient = Lenient::new(&r.scripts.defs);
    for _ in 0..seconds * 30 {
        r.frame(33_333, &mut lenient);
    }
}

/// The reason lines the walk wrote ("MoveToPoint ... found no path"), taken from the presentation log.
fn no_path_lines(r: &mut Runner) -> Vec<String> {
    std::mem::take(&mut r.server.presentation.log).into_iter().filter(|l| l.contains("found no path")).collect()
}

/// The player queues a move to `goal` (the move a use or a click makes; ActionMoveToLocation, the one that needs
/// no use range and no free dialog state) and, after `seconds`, stands away from where he started; returns that
/// distance (as the crow flies: a path round the rooms starts away from its goal) and the "found no path" lines.
fn walk_to(r: &mut Runner, goal: [f32; 3], seconds: u32) -> (f32, Vec<String>) {
    let pc = dialogue::player_creature(r);
    let from = position(r, pc);
    let at = Value::Engine(tsl_sim::script::ENGINE_LOCATION, r.new_engine(Engine::Location { position: goal, orientation: [1.0, 0.0, 0.0] }));
    let queued = r.engine_call("ActionMoveToLocation", &[at, Value::Int(0)], pc);
    assert!(matches!(queued, Answer::Push(_)), "{queued:?}");
    run(r, seconds);
    let (after, lines) = (position(r, pc), no_path_lines(r));
    eprintln!("walk to ({:.2}, {:.2}, {:.2}): from ({:.2}, {:.2}, {:.2}) to ({:.2}, {:.2}, {:.2}), {:.1} m from the goal at {:.1} m: {lines:?}", goal[0], goal[1], goal[2], from[0], from[1], from[2], after[0], after[1], after[2], flat(after, goal), flat(from, goal));
    (flat(from, after), lines)
}

/// The points of the .pth the module's own area loads (LoadPathPoints), counted from the resource manager as
/// the area's load reads them.
fn pth_points(r: &Runner, area: &str) -> usize {
    let bytes = r.server.resman.read(area, ResType(3003)).ok().flatten().unwrap_or_else(|| panic!("{area}.pth"));
    tsl_sim::path::PathPoints::parse(&bytes).expect("a .pth").points.len()
}

/// The path points the runner's planner holds now (None: made by the next request).
fn planner_points(r: &Runner) -> Option<usize> {
    r.server.area_paths.as_ref().map(|p| p.points.points.len())
}

/// The prologue's hull: after a walk in 001EBO (the planner is made there), 001EBO -> 002EBO, the player's walk
/// to the container ProtonMis (18 m away, round the hull's rooms: the direct line is blocked) plans from 002EBO's
/// own path points and the player walks. With 001EBO's points still in the planner it failed at once ("found no
/// path from (4.43,-5.64,10.81) after 1 steps (direct line verdict -1... path point state 1)"), repeated, the
/// move deleting itself, the player never moving. And back into 001EBO (a module kept from the visit, its area
/// made anew as the game's reload from GAMEINPROGRESS does), the planner holds 001EBO's points again.
#[test]
fn the_walk_after_a_module_change_uses_the_new_area_s_path_points() {
    let Some(game) = game() else { return };
    let Some((mut r, save)) = loaded(&game) else { return };
    // In 001EBO the pathfinder is used (a plain walk to the console, round the cockpit's furniture).
    let comcon = by_tag(&r, "comcon");
    let at = position(&r, comcon);
    let (walked, lines) = walk_to(&mut r, at, 3);
    assert!(lines.is_empty(), "001EBO's own walk: {lines:?}");
    assert!(walked > 1.0, "001EBO: the player walked {walked:.2} m toward the console");
    let hold_points = pth_points(&r, "001ebo");
    assert_eq!(planner_points(&r), Some(hold_points), "001EBO's planner holds 001EBO's points");
    // The lift to the hull.
    enter(&mut r, &save, "002ebo", b"From_001ebo");
    assert!(r.server.module.entry_area.eq_ignore_ascii_case("002ebo"));
    assert_eq!(planner_points(&r), None, "the new module's area has no planner yet: its first request reads 002EBO's .pth");
    let hull_points = pth_points(&r, "002ebo");
    assert_ne!(hull_points, hold_points, "the two modules' files differ, or this test shows nothing");
    // The test save's party (Atton and Mira stand round the arrival and are "a creature in the way" of any walk:
    // that is the followers' lane): a new game's player is alone on the hull. They are put aside, off the way.
    let pc = dialogue::player_creature(&r);
    let arrival = position(&r, pc);
    for member in r.server.party.creatures.clone().into_iter().filter(|&m| m != pc) {
        r.set_position(member, [arrival[0] + 9.0, arrival[1] + 3.0, arrival[2]]);
    }
    r.server.presentation.log.clear();
    // ProtonMis's use point, where the scouts' use of it walks to (-10.53, -15.17, 8.30) from the arrival.
    let (walked, lines) = walk_to(&mut r, [-10.53, -15.17, 8.30], 12);
    assert!(lines.is_empty(), "002EBO: the move found no path with the new area's points: {lines:?}");
    assert!(walked > 3.0, "002EBO: the player walked {walked:.2} m toward the missile container");
    assert_eq!(planner_points(&r), Some(hull_points), "002EBO's planner holds 002EBO's points");
    // Back through the lift: 001EBO again.
    enter(&mut r, &save, "001ebo", b"From_002ebo");
    assert_eq!(planner_points(&r), None, "001EBO's area is new again");
    let comcon = by_tag(&r, "comcon");
    let at = position(&r, comcon);
    let (_, lines) = walk_to(&mut r, at, 3);
    assert!(lines.is_empty(), "001EBO again: {lines:?}");
    assert_eq!(planner_points(&r), Some(hold_points), "back in 001EBO the planner holds 001EBO's points");
}
