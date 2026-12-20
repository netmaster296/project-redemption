//! What a path search that cannot finish costs (fix5-path-search-cost).
//!
//! The droids that ScriptEndRound (k_ai_master) sends to a fight from across the closed doors of 101PER (0x1a and
//! 0x22 at (13.9, -41.7) and the like) have no path to it: the links through the doorways are dropped (the invisible
//! blockers), and the graph search runs out of points
//! without finding the goal, round after round, until fails the request at its 100th step.
//!
//! the engine gives each step 1000 microseconds of the timer and reads the timer between rounds, so a
//! step is a few rounds of the search and a failing request costs 100 frames of about a millisecond. tsl-sim's clock
//! (`path::Clock`) counts readings and the walk's budget (`WALK_STEP_BUDGET`) is a thousand of them, so that a plan
//! finishes in the step that starts it: a step of a search that cannot finish is a thousand rounds, and each round
//! asked for the link tests of every point it reached again (50,000 link tests a step: 300 ms a
//! step, 30 s a failing request, 884 steps and 737 s in the fight through the opened PeragusDoor1 with the combat
//! script on). The links of a point are the same in every round of a step (the area does not change between them)
//! so the planner works each point's out once a step (`Planner::links`) and replays it. Nothing else changes: the
//! rounds, the readings, the table, the answers and the notices are the same, which walkmesh-reference checks against
//! the game's own planner (`--paths`) and the first test checks against the planner without the cache.
//!
//! Needs the install and the 101PER test save; skipped without them.

use std::path::PathBuf;
use std::time::Instant;

use tsl_formats::ResType;
use tsl_sim::path::{PathPoints, PathRequest, Paths, STEP_BUDGET, Step};
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::walk::WALK_STEP_BUDGET;
use tsl_walkmesh::Walker;
use tsl_walkmesh::pathfind::Outcome;

/// Droid 0x1a's request in the viewer run of the fight through the opened PeragusDoor1 (the log's "found no path
/// from (4.90, -34.30, 9.06) after 101 steps", to where the player stood).
const FROM: [f32; 3] = [4.90, -34.30, 9.06];
const TO: [f32; 3] = [-15.98, -27.06, 9.05];

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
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
    Some(r)
}

fn points(r: &Runner) -> PathPoints {
    let name = r.server.module.entry_area.to_ascii_lowercase();
    PathPoints::parse(&r.server.resman.read(&name, ResType(3003)).unwrap().unwrap()).expect("101per.pth")
}

fn droid(r: &Runner) -> Walker {
    r.creature_of(0x1a).expect("droid 0x1a of 101PER").pathfind
}

/// The request's steps with `budget`: every step as the planner answered it, and the words the request holds after it.
fn steps(r: &Runner, budget: u64, no_link_cache: bool, count: usize) -> Vec<(Step, Vec<u32>, tsl_walkmesh::pathfind::AreaScratch)> {
    let area = r.server.area.as_ref().unwrap();
    let mut paths = Paths::new(points(r));
    paths.no_link_cache = no_link_cache;
    let mut request = PathRequest::new(&droid(r), FROM, TO, area.header.id.0, 0.0);
    let mut out = Vec::new();
    for _ in 0..count {
        let step = paths.step(area, &mut request, budget).expect("a step");
        let done = step.outcome != Outcome::InProgress;
        out.push((step, request.info.words.clone(), paths.scratch.clone()));
        if done {
            break;
        }
    }
    out
}

/// The cache changes nothing a step answers: the outcome, the timer's readings, the effects, the request's words
/// and the area's scratch (the search table and its counts) after each of the first steps, with the walk's budget
/// (a thousand rounds a step) and the game's (a few): the same as the planner that works every link out again.
#[test]
fn the_links_cache_changes_no_answer_of_a_step() {
    let Some(r) = runner() else { return };
    for budget in [WALK_STEP_BUDGET, STEP_BUDGET] {
        let (cached, plain) = (steps(&r, budget, false, 6), steps(&r, budget, true, 6));
        assert_eq!(cached.len(), plain.len());
        for (k, ((a, a_words, a_scratch), (b, b_words, b_scratch))) in cached.iter().zip(&plain).enumerate() {
            assert_eq!((a.outcome, a.readings, &a.effects), (b.outcome, b.readings, &b.effects), "budget {budget}, step {k}");
            assert_eq!(a_words, b_words, "budget {budget}: the request's words after step {k}");
            assert_eq!(a_scratch, b_scratch, "budget {budget}: the area's scratch after step {k}");
        }
        // And the cache did something: the uncached planner pays for every ask.
        let (a, b) = (&cached[1].0, &plain[1].0);
        assert_eq!((b.links_computed, b.links_replayed), (a.links_computed + a.links_replayed, 0), "budget {budget}: the same asks, answered without the cache");
    }
}

/// A request that cannot finish: 101 steps of the walk's budget fail it as does ("after 101 steps"), and
/// no step works out more points' links than the pocket the droid is in has (81 of the area's 133); the rounds ask
/// for the same links tens of thousands of times.
#[test]
fn a_search_that_cannot_finish_works_each_points_links_out_once_a_step() {
    let Some(r) = runner() else { return };
    let started = Instant::now();
    let all = steps(&r, WALK_STEP_BUDGET, false, 101);
    let spent = started.elapsed();
    assert_eq!(all.len(), 101, "the request is still searching at its 100th step");
    assert_eq!(all[100].0.outcome, Outcome::Failed, "and fails at the 101st");
    assert!(all[..100].iter().all(|(s, _, _)| s.outcome == Outcome::InProgress));
    for (k, (step, _, _)) in all.iter().enumerate() {
        assert_eq!(step.readings, 1001, "step {k}: the same thousand rounds");
        assert!(step.links_computed <= 133, "step {k} worked {} points' links out", step.links_computed);
        assert!(step.links_replayed + step.links_computed >= 50_000, "step {k} asked for {} point's links: the search's rounds are still all run", step.links_replayed + step.links_computed);
    }
    // The same at any step: a step costs what its points' links cost once (the first, with the search's table empty,
    // may reach fewer).
    assert!(all[1..].iter().all(|(s, _, _)| s.links_computed == all[1].0.links_computed));
    // Thirty seconds without the cache in a release build; a few seconds of the search itself with it. Said generously
    // (a debug build or a busy machine) since it is the work counts above that pin it.
    eprintln!("101 steps of a search that cannot finish: {spent:?}");
    assert!(spent.as_secs() < 25, "101 steps took {spent:?}");
}
