//! Conversations walked over the test saves' modules (`tsl_sim::dialogue_walk`): every DLG of
//! each module's own archives, started on the object whose conversation it is (or a stand-in),
//! advanced through its lines and answered with a fixed reply policy (the first live reply,
//! then again with the last), until it ends or goes round. After every step the conversation
//! must be in a state the game's own code can hold (an entry or reply past its array, a reply
//! offered that isn't one of the entry's links, a pending entry past the entries, a finished
//! conversation its owner still holds, a player or PC speaker that doesn't exist, steps that
//! recurse without end are the problems counted). Needs the install and the test saves
//! (TSL_GAME_DIR, TSL_TEST_SAVES, or their usual places); skipped without them.

use std::path::{Path, PathBuf};

use tsl_sim::dialogue_walk::{self, Began, Policy, Walk};
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn game_dir() -> PathBuf {
    env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" })
}

fn saves_dir() -> PathBuf {
    env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" })
}

/// The save's module loaded and its load run for two seconds of game time (the party placed,
/// the creatures spawned), then every DLG of the module walked with the policy.
fn walk_module(game: &Path, save: &Path, policy: Policy) -> (String, Vec<Walk>) {
    let server = Server::load_save(game, save).expect("the save loads");
    let defs = tsl_sim::script::definitions(game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut r, 2000, &mut Quiet);
    let module = r.server.module.name.clone();
    let pc = tsl_sim::dialogue::player_creature(&r);
    let mut walks = Vec::new();
    for name in dialogue_walk::module_dialogues(game, &module) {
        let owners = dialogue_walk::owners_of(&r, &name);
        let owner = owners.first().copied().unwrap_or_else(|| dialogue_walk::stand_in_owner(&r));
        walks.push(dialogue_walk::walk(&mut r, &mut Quiet, &name, owner, pc, policy, 120));
    }
    (module, walks)
}

#[test]
fn every_dialogue_of_the_test_modules_walks_without_reaching_a_state_the_game_cannot() {
    let (game, saves) = (game_dir(), saves_dir());
    if !game.is_dir() || !saves.is_dir() {
        eprintln!("no install or test saves; skipped");
        return;
    }
    let mut problems = Vec::new();
    let (mut dialogues, mut conversations, mut ended, mut looped, mut stalled) = (0, 0, 0, 0, 0);
    for save in ["001EBO", "101PER", "201TEL", "301NAR", "601DAN"] {
        let dir = saves.join(save);
        if !dir.is_dir() {
            eprintln!("{save}: no test save; skipped");
            continue;
        }
        for policy in [Policy::First, Policy::Last] {
            let (module, walks) = walk_module(&game, &dir, policy);
            let ran = walks.iter().filter(|w| w.began == Began::Conversation).count();
            eprintln!(
                "{module} ({policy:?}): {} dialogues, {ran} conversations ran, {} ended, {} looped, {} stalled, {} problems",
                walks.len(),
                walks.iter().filter(|w| w.ended).count(),
                walks.iter().filter(|w| w.looped).count(),
                walks.iter().filter(|w| w.stalled.is_some()).count(),
                walks.iter().map(|w| w.problems.len()).sum::<usize>()
            );
            for w in &walks {
                dialogues += 1;
                conversations += (w.began == Began::Conversation) as usize;
                ended += w.ended as usize;
                looped += w.looped as usize;
                stalled += w.stalled.is_some() as usize;
                for p in &w.problems {
                    problems.push(format!("{module} {} ({policy:?}, owner {:#x}): {p}", w.resref, w.owner));
                }
                // A walk that began must have gone somewhere: ended, gone round, or stalled
                // on something only the client or an unmodelled action lifts.
                if w.began == Began::Conversation && !w.ended && !w.looped && w.stalled.is_none() {
                    problems.push(format!("{module} {} ({policy:?}): the conversation neither ended, looped nor stalled", w.resref));
                }
            }
        }
    }
    eprintln!("{dialogues} walks: {conversations} conversations, {ended} ended, {looped} looped, {stalled} stalled");
    assert!(problems.is_empty(), "{} states the game can't hold:\n{}", problems.len(), problems.join("\n"));
    assert!(conversations >= 60, "{conversations} conversations ran (expected the test modules' usual 60 or more)");
    // What ends, ends cleanly: the dialogue freed, the owner's fields cleared.
    assert!(ended >= conversations / 2, "{ended} of {conversations} conversations ended");
}

/// The reply policy is the caller's: the same conversation answered first and last takes
/// different paths where it offers a choice, and both paths are states the game can hold.
#[test]
fn the_reply_policy_is_a_parameter() {
    let (game, saves) = (game_dir(), saves_dir());
    let dir = saves.join("201TEL");
    if !game.is_dir() || !dir.is_dir() {
        eprintln!("no install or test save; skipped");
        return;
    }
    let (_, first) = walk_module(&game, &dir, Policy::First);
    let (_, last) = walk_module(&game, &dir, Policy::Last);
    assert_eq!(first.len(), last.len());
    let mut differ = 0;
    for (a, b) in first.iter().zip(&last) {
        assert_eq!(a.resref, b.resref);
        assert!(a.problems.is_empty() && b.problems.is_empty(), "{}: {:?} {:?}", a.resref, a.problems, b.problems);
        if a.began == Began::Conversation && a.picks != b.picks {
            differ += 1;
        }
    }
    assert!(differ > 0, "no conversation of 201TEL offered a choice");
}
