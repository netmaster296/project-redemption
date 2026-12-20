//! The 103PER arrival and the space suit locker 90 m away (fix5-path-search-cost, fault 2).
//!
//! The scouts' walk: the player arrives in 103PER at (-91.56, -1.33, 22.38) and uses the SpaceSuitLocker at
//! (-26.2, -64.2): "MoveToPoint... found no path from (-91.56,-1.33,22.38) after 101 steps". The same use worked
//! after a jump beside the locker, so it looked like the sim's step budget cutting a long legal search.
//!
//! It is not. 103per.pth (the module's own file, 14604 bytes in 103per.mod and in the rim) holds path points 4 to 8
//! (the strip along x = -91.5 the arrival stands on) as a group of five that no connection joins to any other of
//! the 107 points: the nearest of them to the player is point 7, 0.1 m away, ClosestPathPoint takes
//! the nearest point a direct line reaches, and searches only the connections, so the search runs
//! out of points and fails it at its 100th step, here and in the engine. A request from a path point
//! outside the group (one the player stands by after a step or two east) finds the locker within four steps with
//! the same budget.
//!
//! Needs the install and the 101PER test save (the module is entered from it); skipped without them.

use std::path::PathBuf;

use tsl_formats::ResType;
use tsl_nwscript::vm::Value;
use tsl_sim::dialogue;
use tsl_sim::path::{PathPoints, PathRequest, Paths};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::walk::WALK_STEP_BUDGET;
use tsl_walkmesh::pathfind::{Outcome, field};
use tsl_world::ObjectId;

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    game.join("chitin.key").exists().then_some(game)
}

/// The 101PER test save entered at 103PER's From_102PER, the load's events run (the module change the viewer makes).
fn in_103per() -> Option<(Runner, PathBuf)> {
    let game = game()?;
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("101PER");
    if !save.is_dir() {
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    r.server.enter_module_at(&save, "103per", Some(b"From_102PER")).expect("103PER loads");
    r.scripts.clear();
    r.transitions.clear();
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    // The arrival's trigger 102exit starts HK-50's conversation (k_102exit); it is played to its end: each line clicked
    // through, the last live reply taken ("Never mind"), as the scouts' drive does.
    for _ in 0..400 {
        r.frame(33_333, &mut lenient);
        let Some(owner) = dialogue::running(&r) else { continue };
        dialogue::advance(&mut r, &mut lenient, true, 30_000);
        let Some(v) = dialogue::view(&mut r) else { continue };
        if let Some((link, _, _, _)) = v.replies.iter().rev().find(|x| x.3) {
            dialogue::reply(&mut r, &mut lenient, owner, dialogue::PLAYER, *link);
        }
    }
    assert!(dialogue::running(&r).is_none(), "the conversation is over");
    // The dialogue window closing is the viewer's: it puts the GUI's dialog state back.
    dialogue::set_gui_state(&mut r, 0, "the test: the dialogue window closed".to_string());
    Some((r, save))
}

fn by_tag(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

fn position(r: &Runner, id: u32) -> [f32; 3] {
    let area = r.server.area.as_ref().unwrap();
    area.creature(ObjectId(id)).map(|c| c.data.object.position()).or_else(|| area.get(ObjectId(id)).map(|t| t.object().position())).expect("in the area")
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn frames(r: &mut Runner, seconds: u32) {
    let mut lenient = Lenient::new(&r.scripts.defs);
    for _ in 0..seconds * 30 {
        r.frame(33_333, &mut lenient);
    }
}

/// The player uses the locker (ActionInteractObject, what the viewer's `use=` queues).
fn use_the_locker(r: &mut Runner) -> u32 {
    let (pc, locker) = (dialogue::player_creature(r), by_tag(r, "SpaceSuitLocker"));
    let queued = r.engine_call("ActionInteractObject", &[Value::Object(locker)], pc);
    assert!(matches!(queued, Answer::Push(_)), "{queued:?}");
    locker
}

/// The party where the game's own HK-50 scripts leave it (the module's intro conversation, a_hk50forcedlg, jumps the
/// player to (-90.69, -7.61, 22.37) and the scout's save has him at (-91.56, -1.33, 22.38) when it is over), the
/// companions beside him: nobody stands in the arrival's trigger 102exit, so k_102exit's conversation does not start.
fn stand_on_the_strip(r: &mut Runner, at: [f32; 3]) {
    let pc = dialogue::player_creature(r);
    r.set_position(pc, at);
    for (k, member) in r.server.party.creatures.clone().into_iter().filter(|&m| m != pc).enumerate() {
        r.set_position(member, [at[0] + 0.5 * (k as f32 + 1.0), at[1] - 2.0, at[2]]);
    }
}

fn no_path_lines(r: &mut Runner) -> Vec<String> {
    std::mem::take(&mut r.server.presentation.log).into_iter().filter(|l| l.contains("found no path")).collect()
}

fn points_of(r: &Runner) -> PathPoints {
    let name = r.server.module.entry_area.to_ascii_lowercase();
    PathPoints::parse(&r.server.resman.read(&name, ResType(3003)).unwrap().unwrap()).expect("103per.pth")
}

/// The file itself: path points 4 to 8 reach only each other (the connections are symmetric in 103per.pth, so
/// the group is closed whichever way they are followed), and every other point is on the far side.
#[test]
fn the_arrival_strip_is_a_group_of_five_path_points_the_file_connects_to_nothing() {
    let Some((mut r, _)) = in_103per() else { return };
    let points = points_of(&r);
    assert_eq!((points.points.len(), points.connections.len()), (107, 208));
    let leads_to = |i: usize| -> Vec<u32> {
        let p = points.points[i];
        (0..p.count).map(|k| points.connections[(p.first + k) as usize]).collect()
    };
    for i in 4..=8usize {
        for to in leads_to(i) {
            assert!((4..=8).contains(&(to as usize)), "point {i} leads to {to} outside the group");
        }
    }
    let outside_leads_in = (0..points.points.len()).filter(|i| !(4..=8).contains(i)).any(|i| leads_to(i).iter().any(|&t| (4..=8).contains(&(t as usize))));
    assert!(!outside_leads_in, "a point outside the group leads into it");
    // The nearest path point to the arrival is in the group: point 7, a tenth of a metre away.
    let pc = dialogue::player_creature(&r);
    stand_on_the_strip(&mut r, [-91.56, -1.33, 22.38]);
    let at = position(&r, pc);
    let nearest = (0..points.points.len()).min_by(|&a, &b| flat([points.points[a].x, points.points[a].y, 0.0], at).total_cmp(&flat([points.points[b].x, points.points[b].y, 0.0], at))).unwrap();
    assert_eq!(nearest, 7, "the player stands at {at:?}");
}

/// The use from the arrival fails, as the game's search must, and the log says which path points: the start's group
/// and the goal's point it is not connected to.
#[test]
fn a_use_from_the_arrival_strip_finds_no_path_and_the_log_says_the_points_are_not_connected() {
    let Some((mut r, _)) = in_103per() else { return };
    let pc = dialogue::player_creature(&r);
    stand_on_the_strip(&mut r, [-91.56, -1.33, 22.38]);
    let at = position(&r, pc);
    r.server.presentation.log.clear();
    let locker = use_the_locker(&mut r);
    frames(&mut r, 6);
    let lines = no_path_lines(&mut r);
    assert!(!lines.is_empty(), "no 'found no path' line: the use found a path from the strip");
    let line = &lines[0];
    assert!(line.contains(&format!("target {locker:#x} (spacesuitlocker)")), "{line}");
    assert!(line.contains("after 101 steps"), "{line}");
    assert!(
        line.contains("; path points: the area's .pth connects the start's point 7 at (-91.53, -1.25) to 5 of 107 points ([4, 5, 6, 7, 8]) and not to the goal's point 56"),
        "the line names the two points and the group: {line}"
    );
    assert!(flat(position(&r, pc), at) < 1.0, "the player did not walk away");
}

/// Not the budget: the same use from a spot the file connects (a step or two east of the strip, by point 9) plans the
/// locker's route within a few steps and walks it, with no "found no path".
#[test]
fn a_use_from_outside_the_strip_plans_the_route_to_the_locker() {
    let Some((mut r, _)) = in_103per() else { return };
    let pc = dialogue::player_creature(&r);
    // Beside path point 9 at (-89.97, -0.76): a clear direct line from the strip, and the nearest point there.
    stand_on_the_strip(&mut r, [-89.9, -0.8, 22.38]);
    r.server.presentation.log.clear();
    let locker = use_the_locker(&mut r);
    let goal = position(&r, locker);
    let before = flat(position(&r, pc), goal);
    frames(&mut r, 8);
    let lines = no_path_lines(&mut r);
    assert!(lines.is_empty(), "the use from point 9's side found no path: {lines:?}");
    let after = flat(position(&r, pc), goal);
    assert!(after < before - 5.0, "the player walked toward the locker: {before:.1} m to {after:.1} m");
}

/// The request alone, with the budget the walk uses: from the group no path in 101 steps, from point 9 a path in four.
#[test]
fn the_planner_finds_the_locker_in_a_few_steps_from_outside_the_group_and_never_from_inside_it() {
    let Some((r, _)) = in_103per() else { return };
    let area = r.server.area.as_ref().unwrap();
    let pc = dialogue::player_creature(&r);
    let walker = r.creature_of(pc).unwrap().pathfind;
    let strip = [-91.56, -1.33, 22.38];
    let goal = [-26.53, -63.49, 22.38];
    let run = |from: [f32; 3]| {
        let mut paths = Paths::new(points_of(&r));
        let mut request = PathRequest::new(&walker, from, goal, area.header.id.0, 1.10);
        let mut steps = 0;
        let outcome = loop {
            let step = paths.step(area, &mut request, WALK_STEP_BUDGET).expect("a step");
            steps += 1;
            if step.outcome != Outcome::InProgress || steps > 101 {
                break step.outcome;
            }
        };
        (outcome, steps, request.info.u(field::START_POINT))
    };
    assert_eq!(run(strip), (Outcome::Failed, 101, 7), "from the arrival strip");
    let (outcome, steps, start_point) = run([-89.97, -0.76, strip[2]]);
    assert_eq!((outcome, start_point), (Outcome::Done, 9), "from point 9");
    assert!(steps <= 6, "{steps} steps");
}
