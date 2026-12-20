//! The conversation: c_talkedto fails, so entry 0, whose only reply (73) has no text: the
//! window answers it itself (CGuiInGame::UpdateDialog's auto-advance, ReplyDialog on the
//! owner), and reply 73's third link leads to entry 43, the first reply list. The driver
//! answered it with 20/3 naming second argument, the PC speaker: the server's
//! handler calls CSWSObject::ReplyDialog on the object the message names, and ReplyDialog on
//! the player's creature drops it. The sessions' stats froze at
//! HandleReply 1 (reply 73) and ReplyDialog 2. Sent for the owner (CGuiInGame, what
//! the fixed driver sends), the reply goes through: reply 68, entry 32 and its list.
//!
//! Entries 43 and 32 wait for a sound: their speaker is the owner, a Sullustan (AlienRaceOwner
//! 20), with Emotion 4, so LoadDialog gives them the alien voice-over (AVO_SullCmntM, about 7 s)
//! and, their Delay being -1, wait flags 2. That held nothing in the stalled sessions: entry
//! 43's list was up about 0.1 s after the driver queued the conversation (it answered 2.1 s
//! after, 2 s after the list). Consistent with the engine: with the sound system deactivated (the
//! window inactive) streaming playback pauses a new stream at once, and a paused stream reports
//! stopped status (8), which IsSoundPlayingInDialog (status == 4) doesn't count as playing. The sim's client can hold such
//! a line (`SimClient`: a stream that never ends); a skip gets past it.
//!
//! Needs the install and the 301NAR-party test save (TSL_GAME_DIR, TSL_TEST_SAVES, or their
//! usual places); skipped without them.

use std::path::PathBuf;

use tsl_sim::dialogue::{self, PLAYER, SimClient};
use tsl_sim::dialogue_walk;
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// (the entry shown, the replies offered: link, reply index, live) after up to `ms` of game
/// time, the player clicking through each line when `skip`.
fn after(r: &mut Runner, skip: bool, ms: u32) -> (Option<u32>, Vec<(u32, u32, bool)>) {
    dialogue::advance(r, &mut Quiet, skip, ms);
    let v = dialogue::view(r).expect("the conversation still runs");
    (v.entry.map(|e| e.0), v.replies.iter().map(|&(link, reply, _, live)| (link, reply, live)).collect())
}

/// The save loaded, its load run, Tienn's conversation started as the talk session started
/// it (StartConversation with no resref: the owner's own, tienn.dlg) and taken to entry 43's
/// reply list: (the runner, Tienn, the player's creature). None without the install or save.
fn at_the_first_list() -> Option<(Runner, u32, u32)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.is_dir() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut r, 2000, &mut Quiet);
    let tienn = *dialogue_walk::owners_of(&r, "tienn").first().expect("Tienn Tubb is in 301NAR");
    let pc = dialogue::player_creature(&r);
    assert_ne!(tienn, pc);
    assert!(dialogue::start(&mut r, &mut Quiet, tienn, pc, "", 0), "StartConversation answers 1");
    assert_eq!(dialogue::running(&r), Some(tienn));
    // Entry 0 and its one reply without text, which the window answers itself.
    let (shown, replies) = after(&mut r, false, 20_000);
    assert_eq!((shown, replies.clone()), (Some(0), vec![(0, 73, true)]), "entry 0 and reply 73");
    let v = dialogue::view(&mut r).expect("running");
    assert!(v.replies[0].2.trim().is_empty(), "reply 73 has no text: {:?}", v.replies[0].2);
    assert_eq!(dialogue::reply(&mut r, &mut Quiet, tienn, PLAYER, 0), 1, "the window's auto-advance");
    // Entry 43's list: link 0 (c_global_eq) not live, link 1 (reply 68) the first live one.
    let (shown, replies) = after(&mut r, false, 20_000);
    assert_eq!(shown, Some(43), "the first reply list is entry 43's");
    assert_eq!(replies.iter().find(|r| r.2).map(|r| (r.0, r.1)), Some((1, 68)), "link 1 is the first live reply: {replies:?}");
    Some((r, tienn, pc))
}

#[test]
fn a_reply_sent_for_the_pc_speaker_is_dropped_and_the_second_list_never_comes() {
    let Some((mut r, tienn, pc)) = at_the_first_list() else { return };
    let entry_43 = after(&mut r, false, 0);
    // The driver as it was: 20/3 for second argument, the player's creature.
    // ReplyDialog on it: no dialogue there, nothing happens (CSWSObject::ReplyDialog
    // returns 0 before HandleReply).
    assert_eq!(dialogue::reply(&mut r, &mut Quiet, pc, PLAYER, 1), 0, "dropped");
    assert_eq!(after(&mut r, false, 60_000), entry_43, "a minute later: still entry 43's list, no second list");
    let d = r.server.dialogue.owned(tienn).expect("Tienn still owns it");
    assert_eq!(d.get(tsl_dialogue::Field::CurrentEntry), 43);
    // The fixed driver: the same reply for the owner the window shows.
    assert_eq!(dialogue::reply(&mut r, &mut Quiet, tienn, PLAYER, 1), 1);
    assert_eq!(after(&mut r, false, 30_000), (Some(32), vec![(0, 58, true)]), "entry 32 and its one reply (58)");
}

#[test]
fn a_held_voice_over_holds_entry_32s_list_until_a_skip() {
    let Some((mut r, tienn, _)) = at_the_first_list() else { return };
    let d = r.server.dialogue.owned(tienn).expect("Tienn owns it");
    let (e43, e32) = (&d.dlg.entries[43], &d.dlg.entries[32]);
    for (n, e) in [(43, e43), (32, e32)] {
        assert_eq!(e.wait_flags, 2, "entry {n}: the alien voice-over and Delay -1 make it wait for the sound");
        assert_ne!(e.sound_exists & 2, 0, "entry {n}'s voice-over is the Sullustan one (AlienVO.2da)");
    }
    assert_eq!((d.dlg.skippable, e32.unskippable), (1, 0), "a skip may end it");
    // A client whose voice-over never ends holds entry 32's list...
    r.server.dialogue.client = SimClient { voice_never_ends: true, ..SimClient::default() };
    assert_eq!(dialogue::reply(&mut r, &mut Quiet, tienn, PLAYER, 1), 1);
    let (shown, replies) = after(&mut r, false, 60_000);
    assert_eq!((shown, replies.len()), (Some(32), 0), "entry 32 up, its list held by the sound");
    // ...until a skip (SetDialogSkip: the window's click, the driver's skip_stuck_line after 10 s).
    assert_eq!(after(&mut r, true, 2_000), (Some(32), vec![(0, 58, true)]));
}
