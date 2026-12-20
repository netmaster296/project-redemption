//! ScriptEndRound in the standalone engine (fix5-path-search-cost).
//!
//! CSWSCreature::AIUpdate runs a creature's script of slot 6 (ScriptEndRound: k_def_combend01 ->
//! k_ai_master for the droids, k_hen_combend01 for the party) every 3000 ms while it is in combat. It was standalone
//! and left off because the droids it sends after the player from behind closed doors cost a quarter of a second a frame
//! in path searches that cannot finish. The
//! cost is down to the game's order of work and the script follows `Runner::live`: on where the simulation runs the
//! world's fights itself (the standalone engine: the encounters on, no recording replayed), off in a replay, which keeps
//! the calibration of the recorded fights. Needs the install and the 101PER test save; skipped without them.

use std::path::PathBuf;
use std::time::Instant;

use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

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

/// Lenient, remembering the scripts that were run (name, object).
struct Recording {
    inner: Lenient,
    ran: Vec<(String, u32)>,
}

impl tsl_sim::script::Observer for Recording {
    fn run_started(&mut self, run: &tsl_sim::script::RunInfo) {
        self.ran.push((run.script.clone(), run.self_object));
    }
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        self.inner.call(routine, name, args, ours)
    }
}

/// The client's attack message (6/2) on `target` with `feat`.
fn attack_message(target: u32, feat: u16) -> Vec<u8> {
    let mut f = vec![b'p', 6, 2];
    f.extend_from_slice(&(target | 0x8000_0000).to_le_bytes());
    f.extend_from_slice(&feat.to_le_bytes());
    f
}

/// The first droid of the administration level and the PeragusDoor1 between the player and it.
fn droid_and_door1(r: &Runner) -> (u32, u32) {
    let area = r.server.area.as_ref().unwrap();
    let near = |tag: &[u8], at: [f32; 2]| {
        area.things()
            .filter_map(|t| match t {
                Thing::Creature(c) if c.data.object.tag.eq_ignore_ascii_case(tag) => Some((c.data.object.id.0, c.data.object.position())),
                Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(tag) => Some((d.object.id.0, d.object.position())),
                _ => None,
            })
            .min_by(|a, b| {
                let d = |p: [f32; 3]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
                d(a.1).total_cmp(&d(b.1))
            })
            .expect("the object")
            .0
    };
    (near(b"g_assassindrd01", [-14.5, -29.0]), near(b"peragusdoor1", [-19.2, -22.3]))
}

/// The fight through PeragusDoor1 (the player attacks the droid beyond it) for `seconds`; the scripts that ran and the
/// wall time it took.
fn fight(r: &mut Runner, lenient: Lenient, seconds: u32) -> (Vec<(String, u32)>, std::time::Duration) {
    let mut rec = Recording { inner: lenient, ran: Vec::new() };
    let pc = r.server.party.creatures[0];
    let (droid, door1) = droid_and_door1(r);
    r.set_position(pc, [-27.2, -12.6, 9.06]);
    r.door_event(door1, pc, true, &mut rec);
    for _ in 0..60 {
        r.frame(33_333, &mut rec);
    }
    r.handle_client_frame(1, pc, &attack_message(droid, 8));
    let started = Instant::now();
    for _ in 0..(seconds * 30) {
        r.frame(33_333, &mut rec);
    }
    (rec.ran, started.elapsed())
}

fn ends(ran: &[(String, u32)]) -> (usize, usize) {
    (ran.iter().filter(|(n, _)| n == "k_hen_combend01").count(), ran.iter().filter(|(n, _)| n == "k_def_combend01").count())
}

/// The switch: nothing says, `live` decides; a replay (scripts held for the recording) is not live; an explicit
/// enable or disable beats it either way.
#[test]
fn the_combat_script_follows_live_unless_a_switch_says() {
    let Some((mut r, _)) = runner() else { return };
    // A world with no encounters on and no replay: not the standalone engine's.
    r.combat_script = None;
    assert!(!r.live() && !r.combat_script_on(), "a bare runner is not live: the replays' calibration stays");
    r.enable_encounters();
    assert!(r.live() && r.combat_script_on(), "the encounters on and no recording replayed is the standalone engine: on");
    r.disable_combat_script();
    assert!(r.live() && !r.combat_script_on(), "switched off in the standalone engine (TSL_SIM_COMBAT_SCRIPT=0)");
    r.combat_script = None;
    r.hold_scripts = true;
    assert!(!r.live() && !r.combat_script_on(), "a replay holds its scripts for the recording: off");
    r.enable_combat_script();
    assert!(r.combat_script_on(), "switched on in a test");
}

/// The fight through the opened PeragusDoor1 in the standalone engine's setup (the encounters on, nothing said about the
/// script) and in a replay's (no encounters): in the standalone engine the player's k_hen_combend01 runs (AIUpdate's only
/// way to run it) and the droids' k_def_combend01 more often than without (the combat round's own events run it at a
/// round's end in both), and the wall time is the fight's, not the planner's. Before the planner worked each point's
/// links out once a step this fight took 737 s with the script on against 49 off (the combat-at-doors lane's review: 399 s
/// against 27). The work is counted; the clock is a generous cap.
#[test]
fn the_standalone_engines_fight_runs_the_end_of_round_scripts_at_the_cost_of_a_fight() {
    let Some((mut r, lenient)) = runner() else { return };
    r.combat_script = None;
    r.enable_encounters();
    let (ran, spent) = fight(&mut r, lenient, 30);
    let (player, droids) = ends(&ran);
    assert!(player >= 3, "the player's k_hen_combend01 ran {player} times in 30 s of combat");
    let s = &r.stats;
    eprintln!(
        "30 s of the fight, the script on: {player} player runs, {droids} droid runs; {} path steps ({} ended in no path), {} points' links worked out, {} asked again; the planner took {} ms, the fight {:?}",
        s.path_steps,
        s.path_steps_failed,
        s.path_links_computed,
        s.path_links_replayed,
        s.path_micros / 1000,
        spent
    );
    assert!(s.path_steps > 0, "the droids across the doors search for a path");
    // The cost bound: a step works out the links of no more points than the area has (133 in 101PER), whatever its rounds ask.
    assert!(s.path_links_computed <= s.path_steps * 133, "{} points' links worked out in {} steps", s.path_links_computed, s.path_steps);
    assert!(s.path_links_replayed > 100 * s.path_links_computed, "the rounds ask again for what was worked out: {} against {}", s.path_links_replayed, s.path_links_computed);
    // A step of a search that cannot finish took 300 ms before: 517 of them would have taken 150 s.
    assert!(s.path_micros < 60_000_000, "the planner took {} ms", s.path_micros / 1000);
    assert!(spent.as_secs() < 120, "the fight took {spent:?}");

    // The same fight where the simulation does not run the world's fights (a replay's setup): nothing of AIUpdate's, the
    // call counted as not modelled with the reason, and fewer droid runs.
    let Some((mut off, lenient)) = runner() else { return };
    off.combat_script = None;
    let (ran_off, _) = fight(&mut off, lenient, 30);
    let (player_off, droids_off) = ends(&ran_off);
    assert_eq!(player_off, 0, "not live: the player's end-of-round script does not run");
    assert!(droids > droids_off, "the droids' scripts ran {droids} times live and {droids_off} not live");
    let counted = off.stats.engine_not_modelled.iter().find(|(k, _)| k.contains("the combat script (ScriptEndRound every 3 s")).map(|(_, n)| *n);
    assert!(counted.is_some_and(|n| n > 0), "counted as not modelled: {:?}", off.stats.engine_not_modelled);
}
