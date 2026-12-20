//! A viewer that plays voice-overs times a conversation by them ("Dialogue
//! voice-over"): Atton's first line on the 201TEL save. Without a voice-over the line is timed
//! by its text; with one, the entry's delay is the node's and the
//! wait flags' sound holds the next list until the viewer says the voice-over has ended
//! (`client.voice_playing`, IsSoundPlayingInDialog), whatever the text's length. Needs the
//! install and the 201TEL test save; skipped without them.

use std::path::PathBuf;
use std::rc::Rc;

use tsl_sim::dialogue::{self, PLAYER, VoiceEvent};
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn atton(voiced: bool) -> Option<(Runner, u32)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.is_dir() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut r, 2000, &mut Quiet);
    let owner = *tsl_sim::dialogue_walk::owners_of(&r, "atton").first().expect("Atton is in 201TEL");
    let pc = dialogue::player_creature(&r);
    if voiced {
        r.server.dialogue.voice_exists = Some(Rc::new(|_| true));
    }
    assert!(dialogue::start(&mut r, &mut Quiet, owner, pc, "", 0));
    Some((r, owner))
}

/// Game time (ms) from the start until the first entry's reply list is offered, with a viewer
/// whose voice-over lasts `vo_ms` (None: no voice-over at all). Also the resrefs started.
fn first_list_after(vo_ms: Option<u32>) -> Option<(u32, Vec<String>)> {
    let (mut r, owner) = atton(vo_ms.is_some())?;
    let (mut now, mut started_at, mut started) = (0u32, None::<u32>, Vec::new());
    let first = r.server.dialogue.take_voice_events();
    for e in first {
        if let VoiceEvent::Start { resref, .. } = e {
            started.push(resref);
            started_at = Some(0);
        }
    }
    while now < 120_000 {
        dialogue::advance(&mut r, &mut Quiet, false, 100);
        now += 100;
        for e in r.server.dialogue.take_voice_events() {
            match e {
                VoiceEvent::Start { resref, .. } => {
                    started.push(resref);
                    started_at = Some(now);
                }
                VoiceEvent::Stop => started_at = None,
            }
        }
        // The viewer: the voice-over plays for `vo_ms` from when it started.
        if let (Some(t0), Some(len)) = (started_at, vo_ms) {
            r.server.dialogue.client.voice_playing = now - t0 < len;
        }
        if dialogue::view(&mut r).is_some_and(|v| v.replies.iter().any(|x| x.3)) {
            let _ = (owner, PLAYER);
            return Some((now, started));
        }
    }
    panic!("no reply list in two minutes (voice {vo_ms:?}, started {started:?})");
}

#[test]
fn a_line_with_a_voice_over_lasts_as_long_as_it_plays() {
    let Some((plain, none)) = first_list_after(None) else { return };
    assert!(none.is_empty(), "no events without a voice-over hook");
    let (short, started) = first_list_after(Some(2_000)).expect("runs");
    let (long, _) = first_list_after(Some(25_000)).expect("runs");
    println!("first list: no voice {plain} ms, a 2 s voice-over {short} ms, a 25 s one {long} ms; started {started:?}");
    assert!(!started.is_empty() && !started[0].is_empty(), "the first line starts its voice-over: {started:?}");
    // The long voice-over holds the list for its length (plus the frame it ends in).
    assert!((25_000..=25_400).contains(&long), "{long}");
    // A short one does not keep it past the node's own delay: the list comes with the voice.
    assert!(short < long);
}
