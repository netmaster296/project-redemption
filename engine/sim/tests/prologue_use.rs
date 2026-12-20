//! What stopped it: tr_target, the trigger at the room's door, assigns its tutorial bark to
//! itself (AssignCommand(GetObjectByTag("tr_target"), ActionStartConversation(GetFirstPC
//! "target"))). ActionStartConversation's handler sets the GUI's dialog state and
//! queues action 0x18 on the trigger, and only the trigger's AIUpdate (CSWSTrigger::AIUpdate
//! RunActions last) runs it: the simulation never put a trigger in the AI lists, where
//! CSWSTrigger's constructor does (AddObject(0) at ). The action never ran, the dialog
//! state stayed 1, and a_compdlg's call was refused by the same handler's gate (Started::DialogState). The
//! 001EBO test save stands in the same room as a new game's T3-M4 (53.65, 78.97). Needs the
//! install and the save; skipped without them.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::dialogue;
use tsl_sim::dialogue_start::{self, Started};
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

fn by_tag(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

/// The 001EBO test save loaded and its load run (as dialogue_start.rs's tests do). None without
/// the install or the save.
fn loaded() -> Option<Runner> {
    let game = game()?;
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("001EBO");
    if !save.is_dir() {
        eprintln!("no 001EBO test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut r, 500, &mut Quiet);
    Some(r)
}

/// Frames of 1/30 s until `done` or `seconds` have gone: the frames run.
fn frames_until(r: &mut Runner, seconds: u32, done: impl Fn(&Runner) -> bool) -> Option<u32> {
    for n in 0..seconds * 30 {
        if done(r) {
            return Some(n);
        }
        r.frame(33_333, &mut Quiet);
    }
    done(r).then_some(seconds * 30)
}

/// A trigger is in the AI lists at level 0 from its constructor (CSWSTrigger::CSWSTrigger's
/// AddObject(0)), as a door is: their AIUpdates run.
#[test]
fn triggers_and_doors_are_in_the_ai_lists_from_their_constructors() {
    let Some(r) = loaded() else { return };
    let trigger = by_tag(&r, "tr_target");
    assert_eq!(r.object_kind(trigger), Some(7), "a trigger");
    assert_eq!(r.server.ai.levels.get(&trigger), Some(&0));
    let door = by_tag(&r, "001EBODr1");
    assert_eq!(r.object_kind(door), Some(10), "a door");
    assert_eq!(r.server.ai.levels.get(&door), Some(&0));
}

/// tr_target's bark, queued on the trigger as its script does it, runs from the trigger's
/// update and puts the dialog state back; then the console's use walks the player there, OnUsed
/// (a_compdlg) runs and the console's computer conversation (comcon.dlg, owned by the console)
/// starts. Without the trigger in the AI lists the state stays 1 and nothing starts.
#[test]
fn the_console_s_computer_dialogue_starts_after_the_room_s_tutorial_bark() {
    let Some(mut r) = loaded() else { return };
    let trigger = by_tag(&r, "tr_target");
    let console = by_tag(&r, "comcon");
    let pc = dialogue::player_creature(&r);
    assert_eq!(r.server.dialogue.gui_state, 0, "no conversation up after the load");
    assert_eq!(dialogue::running(&r), None);
    // tr_target: AssignCommand(GetObjectByTag("tr_target"), ActionStartConversation(GetFirstPC, "target")).
    let args = [Value::Object(pc), Value::String("target".into())];
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, trigger, &args), Started::Queued);
    assert_eq!(r.server.dialogue.gui_state, 1);
    // The trigger's update runs action 0x18 (a one-liner: the bark), and the state is 0 again.
    let barked = frames_until(&mut r, 3, |r| r.server.dialogue.gui_state == 0 && r.server.state(trigger).is_some_and(|s| s.actions.nodes.is_empty()));
    assert!(barked.is_some(), "the trigger's bark never ran: dialog state {}, its queue {:?}", r.server.dialogue.gui_state, r.server.state(trigger).map(|s| s.actions.nodes.len()));
    // The player uses the console (the client's use input queues the same action, 0x28). Each
    // tutorial bark on the way (the journal's, from tr_sign_exit; tr_target's own again) clears
    // the leader's actions as ActionStartConversation's handler does: the player
    // uses it again, as the user did.
    let mut uses = 0;
    while dialogue::running(&r).is_none() && uses < 4 {
        uses += 1;
        let queued = r.engine_call("ActionInteractObject", &[Value::Object(console)], pc);
        assert!(matches!(queued, tsl_sim::script::Answer::Push(_)), "{queued:?}");
        frames_until(&mut r, 20, |r| dialogue::running(r).is_some() || r.server.state(pc).is_some_and(|s| s.actions.nodes.is_empty()));
        frames_until(&mut r, 1, |r| dialogue::running(r).is_some());
    }
    assert!(dialogue::running(&r).is_some(), "no conversation started after {uses} uses");
    assert_eq!(dialogue::running(&r), Some(console), "the console owns it");
    assert_eq!(r.server.dialogue.owned(console).map(|d| d.resref.clone()).as_deref(), Some("comcon"));
}

/// A call that queues nothing says why, and a call that clears the leader's walk says so: the
/// lines a viewer prints (`scripts: conversation: ...`), so a player's one-line report of "nothing
/// happened" has its reason in the log.
#[test]
fn a_refused_start_and_a_cleared_walk_are_logged() {
    let Some(mut r) = loaded() else { return };
    let trigger = by_tag(&r, "tr_target");
    let console = by_tag(&r, "comcon");
    let pc = dialogue::player_creature(&r);
    r.server.presentation.log.clear();
    // The leader walking to the console: the trigger's call clears it, and says so.
    let queued = r.engine_call("ActionInteractObject", &[Value::Object(console)], pc);
    assert!(matches!(queued, tsl_sim::script::Answer::Push(_)), "{queued:?}");
    let args = [Value::Object(pc), Value::String("target".into())];
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, trigger, &args), Started::Queued);
    let log = std::mem::take(&mut r.server.presentation.log);
    assert!(log.iter().any(|l| l.starts_with("conversation: ActionStartConversation from 0x") && l.contains("(tr_target) clears the leader") && l.contains("1 queued actions")), "{log:?}");
    // A second call while the state is 1 queues nothing, and says why.
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, console, &args), Started::DialogState);
    let log = std::mem::take(&mut r.server.presentation.log);
    // ... and who holds the state: the trigger's own call, queued (dialog_state_hold.rs has the rest of the line).
    assert!(
        log.iter().any(|l| l.contains("(comcon) to ")
            && l.contains("queues nothing: the GUI's dialog state is 1 (a conversation is starting or up); held by ActionStartConversation of ")
            && l.contains("(tr_target) to ")),
        "{log:?}"
    );
}
