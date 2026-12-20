//! Needs the install and the 001EBO and 301NAR-party test saves (TSL_GAME_DIR, TSL_TEST_SAVES, or their usual places)
//! skipped without them.

use std::path::PathBuf;

use tsl_nwscript::commands::actions::kind;
use tsl_nwscript::vm::Value;
use tsl_sim::dialogue::{self, STUCK_MS};
use tsl_sim::dialogue_start::{self, Started};
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner_of(save: &str) -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let saves = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.is_dir() || !saves.is_dir() {
        eprintln!("no install or {save} test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &saves).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    Some(Runner::new(server, defs))
}

/// 001EBO loaded and run for 500 ms of its load: the player, the party and the module's creatures are there.
fn ebo() -> Option<Runner> {
    let mut r = runner_of("001EBO")?;
    tsl_sim::load::run_load(&mut r, 500, &mut Quiet);
    Some(r)
}

/// Two creatures that take commands and are not in the party, as ActionStartConversation callers.
fn two_callers(r: &Runner) -> (u32, u32) {
    let ids: Vec<u32> = r
        .server
        .area
        .as_ref()
        .unwrap()
        .list
        .iter()
        .map(|id| id.0)
        .filter(|&id| r.creature_of(id).is_some() && !r.party_member(id) && r.commandable(id))
        .take(2)
        .collect();
    (ids[0], ids[1])
}

/// The conversation lines the server logged (module_change.rs's log, which redemption prints as `scripts:...`).
fn log(r: &Runner) -> Vec<String> {
    r.server.presentation.log.iter().filter(|l| l.starts_with("conversation: ")).cloned().collect()
}

/// The first queueing takes the state from 0 to 1 and says who and in which frame; a second call is refused and the
/// refusal says who holds the state, since which frame, and that the holder's action is still queued, not started.
#[test]
fn a_refusal_names_who_holds_the_dialog_state() {
    let Some(mut r) = ebo() else { return };
    let pc = dialogue::player_creature(&r);
    let (a, b) = two_callers(&r);
    r.server.dialogue.gui_state = 0;
    r.server.dialogue.hold = None;
    r.server.presentation.log.clear();
    let frame = r.server.dialogue.frames;
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, a, &[Value::Object(pc)]), Started::Queued);
    let hold = r.server.dialogue.hold.clone().expect("the queueing recorded its holder");
    assert_eq!(hold.frame, frame);
    let name_a = format!("{a:#x} ({})", String::from_utf8_lossy(&dialogue::tag_of(&r, a).unwrap_or_default()));
    assert!(hold.by.starts_with(&format!("ActionStartConversation of {name_a}")), "{}", hold.by);
    let lines = log(&r);
    assert!(lines.iter().any(|l| l.starts_with("conversation: dialog state 0 -> 1 by ActionStartConversation of ") && l.ends_with(&format!("(frame {frame})"))), "{lines:?}");
    // A few frames later (the callers' actions held back so the state stays), the second caller is refused.
    r.server.presentation.log.clear();
    r.server.dialogue.frames += 3;
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, b, &[Value::Object(pc)]), Started::DialogState);
    let refusal = log(&r).into_iter().find(|l| l.contains("queues nothing")).expect("the refusal is logged");
    assert!(refusal.contains(&format!("held by {}", hold.by)), "{refusal}");
    assert!(refusal.contains(&format!("since frame {frame} (3 frames")), "{refusal}");
    assert!(refusal.contains(&format!("a conversation action is queued on {name_a}")), "{refusal}");
}

/// The close says who had held the state: 301NAR-party's Tienn Tubb, started by StartConversation, ended by a reply and
/// deleted at the head of the next frame.
#[test]
fn the_close_says_who_held_the_state_and_for_how_long() {
    let Some(mut r) = runner_of("301NAR-party") else { return };
    tsl_sim::load::run_load(&mut r, 2000, &mut Quiet);
    let tienn = *tsl_sim::dialogue_walk::owners_of(&r, "tienn").first().expect("Tienn Tubb is in 301NAR");
    let pc = dialogue::player_creature(&r);
    r.server.presentation.log.clear();
    assert!(dialogue::start(&mut r, &mut Quiet, tienn, pc, "", 0));
    dialogue::advance(&mut r, &mut Quiet, false, 20_000);
    assert_eq!(dialogue::running(&r), Some(tienn));
    let entry = r.server.dialogue.owned(tienn).expect("running").get(tsl_dialogue::Field::CurrentEntry);
    assert_eq!(dialogue::reply_dialog(&mut r, &mut Quiet, tienn, dialogue::PLAYER, -1, 0, entry, 0), 1);
    r.server.presentation.log.clear();
    r.frame(33_333, &mut Quiet);
    assert_eq!(dialogue::running(&r), None);
    let closed = log(&r).into_iter().find(|l| l.contains("dialog state 1 -> 0")).expect("the close is logged");
    assert!(closed.contains("by CloseDialog of tienn"), "{closed}");
    assert!(closed.contains("held by StartConversation of tienn"), "{closed}");
    assert!(closed.contains("since frame ") && closed.contains(" ms of game time)"), "{closed}");
    assert!(r.server.dialogue.hold.is_none(), "nobody holds it any more");
}

/// The watchdog: the state 1 for a minute of game time with no conversation window up says so once, naming the holder and what
/// is behind it (no conversation action queued anywhere, or one queued that has not started); a window that stays up for the
/// same time is not a stuck state.
#[test]
fn the_watchdog_says_a_dialog_state_nothing_puts_back() {
    let Some(mut r) = ebo() else { return };
    r.server.dialogue.gui_state = 0;
    r.server.dialogue.hold = None;
    r.server.presentation.log.clear();
    dialogue::set_gui_state(&mut r, 1, "a test writer".to_string());
    let frames = STUCK_MS / 100 + 20;
    for _ in 0..frames / 2 {
        r.frame(100_000, &mut Quiet);
    }
    assert!(!log(&r).iter().any(|l| l.contains("STUCK")), "too early: {:?}", log(&r));
    for _ in 0..frames {
        r.frame(100_000, &mut Quiet);
    }
    let stuck: Vec<String> = log(&r).into_iter().filter(|l| l.contains("STUCK")).collect();
    assert_eq!(stuck.len(), 1, "said once: {stuck:?}");
    assert!(stuck[0].contains("held by a test writer since frame ") && stuck[0].contains("no conversation is up and no conversation action is queued"), "{}", stuck[0]);
    // Put back and taken again: a new hold, a new line a minute later.
    dialogue::set_gui_state(&mut r, 0, "the test".to_string());
    assert!(log(&r).iter().any(|l| l.contains("dialog state 1 -> 0 by the test (frame ") && l.contains("): held by a test writer since frame ")), "{:?}", log(&r));
    dialogue::set_gui_state(&mut r, 1, "another test writer".to_string());
    for _ in 0..frames {
        r.frame(100_000, &mut Quiet);
    }
    assert_eq!(log(&r).iter().filter(|l| l.contains("STUCK")).count(), 2);
}

#[test]
fn a_window_that_stays_up_is_not_a_stuck_state() {
    let Some(mut r) = runner_of("301NAR-party") else { return };
    tsl_sim::load::run_load(&mut r, 2000, &mut Quiet);
    let tienn = *tsl_sim::dialogue_walk::owners_of(&r, "tienn").first().expect("Tienn Tubb is in 301NAR");
    let pc = dialogue::player_creature(&r);
    assert!(dialogue::start(&mut r, &mut Quiet, tienn, pc, "", 0));
    dialogue::advance(&mut r, &mut Quiet, false, 20_000);
    assert_eq!(dialogue::running(&r), Some(tienn));
    r.server.presentation.log.clear();
    for _ in 0..(STUCK_MS / 100 + 50) {
        r.frame(100_000, &mut Quiet);
    }
    assert_eq!(dialogue::running(&r), Some(tienn), "the player has not answered: the window is up");
    assert!(!log(&r).iter().any(|l| l.contains("STUCK")), "{:?}", log(&r));
}

/// A conversation action queued behind something that takes longer than the minute (the caller keeps its other actions:
/// parameter 14): the state is held, the window never comes up, and the watchdog says an action is queued, not that nothing is.
#[test]
fn the_watchdog_says_a_queued_conversation_that_has_not_started() {
    let Some(mut r) = ebo() else { return };
    let pc = dialogue::player_creature(&r);
    // A placeable as the caller: a creature's own AI scripts clear its queue within seconds (ClearAction of the queued
    // conversation puts the state back, and the log then says so: "dialog state 1 -> 0 by ClearAction of ...").
    let a = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.object_kind(id) == Some(9) && r.commandable(id)).expect("a placeable");
    r.server.dialogue.gui_state = 0;
    r.server.dialogue.hold = None;
    r.server.presentation.log.clear();
    r.queue_mut(a).add(kind::WAIT, tsl_nwscript::commands::actions::GROUP_NEW, vec![tsl_sim::actions::Param::Float(300.0)]);
    let mut keep = vec![Value::Object(pc)];
    keep.extend((1..14).map(|i| match i {
        1 | 5..=10 => Value::String(String::new()),
        12 | 13 => Value::Int(-1),
        _ => Value::Int(0),
    }));
    keep.push(Value::Int(1));
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, a, &keep), Started::Queued);
    for _ in 0..(STUCK_MS / 100 + 20) {
        r.frame(100_000, &mut Quiet);
    }
    assert_eq!(dialogue::running(&r), None, "the wait is still running: no conversation started");
    let stuck = log(&r).into_iter().find(|l| l.contains("STUCK")).unwrap_or_else(|| panic!("the watchdog said nothing: {:?}", log(&r)));
    assert!(stuck.contains("a conversation action is queued on ") && !stuck.contains("no conversation action is queued"), "{stuck}");
}

/// Destroying a caller whose ActionStartConversation is still queued releases gui_state back to 0
/// instead of permanently softlocking future conversations (avoiding vanilla's ~CSWSObject leak).
#[test]
fn a_destroyed_callers_queued_conversation_releases_dialog_state() {
    let Some(mut r) = ebo() else { return };
    let pc = dialogue::player_creature(&r);
    let (a, _) = two_callers(&r);
    r.server.dialogue.gui_state = 0;
    r.server.dialogue.hold = None;
    r.server.presentation.log.clear();
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, a, &[Value::Object(pc)]), Started::Queued);
    assert!(r.server.state(a).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == kind::DIALOG_OBJECT)));
    r.destroy(a);
    assert_eq!(dialogue::queued_conversation_actions(&r), Vec::<u32>::new(), "a destroyed object's queue starts nothing");
    assert_eq!(r.server.dialogue.gui_state, 0, "destroying a caller with queued DIALOG_OBJECT releases gui_state");
    assert!(!log(&r).iter().any(|l| l.contains("STUCK")), "{:?}", log(&r));
}
