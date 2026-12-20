//! A companion in combat with nothing queued runs its end-of-round script every three seconds (needs the install and the
//! 301NAR-party test save; skipped without them).
//!
//! What a redemption fight on a copy of the save showed (the fix4-fight-replay-drift review, third problem): the player
//! attacked commm3, Atton and Mira each attacked it once, it died, both companions' end-of-round scripts
//! (k_hen_combend01 -> k_ai_master 2003) ran CancelCombat and ActionFollowLeader (no enemy in their visible list was seen
//! the leader's target was the dead one), then a Rodian hit Atton and a Duros hit Mira (k_hen_attacked01 ->
//! k_ai_master 2005, which leaves a creature already in combat alone: in the attack's event handler has put it
//! there) and neither fought back at once. What the engine has to take such a creature on is CSWSCreature::AIUpdate's combat
//! script (in combat, every 3000 ms the creature's ScriptEndRound runs, k_hen_combend01 for a
//! companion; k_ai_master 2003 then picks the leader's target or the nearest enemy it has seen). The simulation runs it in the
//! standalone engine's setup (`Runner::live`: the encounters on, no recording replayed; redemption playsim.rs), for every creature
//! as the engine does, and leaves it off for a replay. This test
//! runs the standalone engine's setup.

use std::path::PathBuf;

use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

const FRAME_US: u64 = 33_333;

fn scene() -> Option<(Runner, Lenient, Vec<u32>)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    // The standalone engine's setup (redemption playsim.rs): live, so AIUpdate's combat script runs (`Runner::combat_script_on`).
    r.enable_encounters();
    assert!(r.combat_script_on(), "the standalone engine's setup runs the combat script");
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    let party = r.server.party.creatures.clone();
    assert!(party.len() >= 3, "the save's party: {party:x?}");
    Some((r, lenient, party))
}

/// How many times each script ran for `id`, from the script log.
fn runs(r: &Runner, script: &str, id: u32) -> usize {
    let line = format!("{script} for {id:#x}");
    r.log.as_ref().map_or(0, |log| log.iter().filter(|l| l.trim_start().starts_with(&line)).count())
}

#[test]
fn a_companion_in_combat_runs_its_end_of_round_script_every_three_seconds() {
    let Some((mut r, mut lenient, party)) = scene() else { return };
    let (atton, mira) = (party[1], party[2]);
    r.log = Some(Vec::new());
    // Two seconds of a quiet party, then Atton is put in combat (a hit from something he has not seen: in the attack's event
    // handler) with nothing queued; Mira stays out of it.
    for _ in 0..60 {
        r.frame(FRAME_US, &mut lenient);
    }
    assert_eq!(runs(&r, "k_hen_combend01", atton), 0, "nothing ran before the combat");
    tsl_sim::combat::set_combat_state(&mut r, atton, 1, 1, 0, &mut lenient);
    for _ in 0..(8 * 30) {
        r.frame(FRAME_US, &mut lenient);
    }
    let atton_runs = runs(&r, "k_hen_combend01", atton);
    // The timer starts at 0, so the first run is at once; with no enemy in sight and no leader
    // target k_ai_master 2003 calls CancelCombat and ActionFollowLeader (the script's own end of the combat), so the combat state, which
    // AIUpdate's script runs only while it holds, is over and no second run follows.
    assert_eq!(atton_runs, 1, "Atton's end-of-round script ran {atton_runs} times in 8 s of combat: {:?}", r.log.as_ref().map(|l| l.iter().filter(|x| x.contains("k_hen_combend01")).cloned().collect::<Vec<_>>()));
    assert!(!tsl_sim::combat::in_combat(&r, atton), "CancelCombat ended Atton's combat");
    assert_eq!(runs(&r, "k_hen_combend01", mira), 0, "Mira was never in combat");
}
