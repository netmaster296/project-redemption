//! The client's readiness for a conversation's line (the listener, speaker and PC speaker must exist on
//! the client, and the client object's virtual, else status 10 and the entry waits) answered by a
//! viewer's own client (`Dialogues::client_objects`, redemption `--client messages`) instead of the age rule
//! (`client_known_below`). 101kreia's stuntman, made by a script just before its line, reached the render client
//! 300 ms later; the line went out at once and its animation (1201, "Kreia gets up") found no client object.
//!
//! Needs the install and the 001EBO test save (TSL_GAME_DIR, TSL_TEST_SAVES, or their usual places); skipped without.

use std::collections::HashSet;
use std::path::PathBuf;

use tsl_sim::dialogue;
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn loaded() -> Option<(Runner, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO");
    if !game.is_dir() || !save.is_dir() {
        eprintln!("no install or 001EBO test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    Some((Runner::new(server, defs), save))
}

fn by_tag(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

/// 851NIH's opening (dialogue_start.rs's test, where the age rule sends entry 0 at the first UpdateDialog after the
/// frame's client update). With the viewer's client table set and empty, the entry waits frame after frame; once the
/// client has the area's objects, the next UpdateDialog sends it.
#[test]
fn a_line_waits_for_the_viewers_client_to_have_its_speaker() {
    let Some((mut r, save)) = loaded() else { return };
    r.server.enter_module(&save, "851NIH").expect("851NIH loads");
    r.scripts.clear();
    let intro = by_tag(&r, "ravagerintro");
    r.queue_load_events();
    r.run_due_events(&mut Quiet);
    assert!(tsl_sim::load::player_joins(&mut r));
    r.run_due_events(&mut Quiet);
    tsl_sim::load::set_leader(&mut r, &mut Quiet);
    r.server.dialogue.client_objects = Some(HashSet::new());
    for _ in 0..3 {
        if dialogue::running(&r).is_some() {
            break;
        }
        r.frame(33_333, &mut Quiet);
    }
    assert_eq!(dialogue::running(&r), Some(intro));
    for _ in 0..20 {
        dialogue::update(&mut r, &mut Quiet);
        r.frame(33_333, &mut Quiet);
        // The viewer's client has nothing of the area yet.
        r.server.dialogue.client_objects = Some(HashSet::new());
    }
    assert!(r.server.dialogue.client_known_below > intro, "the age rule would have the area's objects by now");
    assert_eq!(r.server.dialogue.stats.entries, 0, "the client has none of the talkers: entry 0 waits (status 10)");
    assert_eq!(r.server.dialogue.object(intro).pending, 1);
    // The client has every object of the area now (the player's, a party member's from the start).
    let all: HashSet<u32> = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).chain(r.server.party.creatures.iter().copied()).collect();
    assert!(all.contains(&intro));
    r.server.dialogue.client_objects = Some(all);
    dialogue::update(&mut r, &mut Quiet);
    assert_eq!(r.server.dialogue.stats.entries, 1, "the client has them: the entry goes out");
}
