//! Needs the install and the 001EBO test save (TSL_GAME_DIR, TSL_TEST_SAVES, or their usual
//! places); skipped without them.

use std::path::PathBuf;

use tsl_nwscript::commands::actions::kind;
use tsl_nwscript::vm::Value;
use tsl_sim::actions::Param;
use tsl_sim::dialogue;
use tsl_sim::dialogue_start::{self, Started};
use tsl_sim::script::{Observer, Quiet, RunInfo, Runner};
use tsl_sim::server::Server;

const INVALID: u32 = 0x7f00_0000;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

/// The 001EBO save loaded (without its load run). None without the install or save.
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

fn kinds(r: &Runner, id: u32) -> Vec<u32> {
    r.server.state(id).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect()).unwrap_or_default()
}

fn by_tag(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

/// 851NIH's opening: the area's OnEnter (851nih_enter) from the player assigns
/// ActionStartConversation(the player) - with bIgnoreStartRange 0 - to "ravagerintro", an
/// invisible placeable whose own conversation is 851mand. The GIT's 56 creatures' OnEnters run
/// first, before the player joins (the recording's runs 7139-7194 answer GetFirstPC with 701KOR's
/// player), and start nothing; the player's own (run 8326, GetEnteringObject and GetFirstPC both
/// the new player) does. The handler queues action 0x18 with ints 1 and 1 (no walk) and sets the
/// GUI's dialog state; the placeable's update runs the action (AIActionDialogObject: the dialogue
/// event to the player), the player's OnDialogue begins the conversation in the first frame.
#[test]
fn the_ravagers_cutscene_starts_from_its_placeables_action() {
    let Some((mut r, save)) = loaded() else { return };
    r.server.enter_module(&save, "851NIH").expect("851NIH loads");
    r.scripts.clear();
    let intro = by_tag(&r, "ravagerintro");
    assert_eq!(r.object_kind(intro), Some(9), "a placeable");
    assert_eq!(r.server.dialogue.gui_state, 0, "a new module starts with the dialog state clear");
    // The module's own events: the GIT creatures' OnEnters, OnModuleLoad.
    r.queue_load_events();
    r.run_due_events(&mut Quiet);
    assert!(r.server.player_override.is_some(), "the player hasn't joined");
    assert_eq!(kinds(&r, intro), Vec::<u32>::new(), "nothing started before the player joins");
    // The player joins: the party's events, the area's OnEnter from the player among them.
    assert!(tsl_sim::load::player_joins(&mut r));
    assert_eq!(r.server.player_override, None);
    r.run_due_events(&mut Quiet);
    let pc = dialogue::player_creature(&r);
    // The node AddAction got: the target, "", private 0, 1, 1, OBJECT_INVALID.
    let node = r.server.state(intro).and_then(|s| s.actions.nodes.front().cloned()).expect("the placeable's action");
    assert_eq!(node.kind, kind::DIALOG_OBJECT);
    assert_eq!(node.params, vec![Param::Object(pc), Param::String(Vec::new()), Param::Int(0), Param::Int(1), Param::Int(1), Param::Object(INVALID)]);
    assert_eq!(r.server.dialogue.gui_state, 1);
    assert_eq!(r.server.dialogue.stats.actions_queued, 1);
    // The placeable was at level 0 (its constructor's; the simulation doesn't raise placeables
    // to 1, load.rs), so keeps it and its level is 3 now.
    assert_eq!(r.server.dialogue.object(intro).ai_byte, 0);
    assert_eq!(r.server.ai.levels.get(&intro), Some(&3));
    // A second call while the state is set queues nothing.
    let args = [Value::Object(pc)];
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, intro, &args), Started::DialogState);
    assert_eq!(kinds(&r, intro), vec![kind::DIALOG_OBJECT]);
    tsl_sim::load::set_leader(&mut r, &mut Quiet);
    for _ in 0..3 {
        if dialogue::running(&r).is_some() {
            break;
        }
        r.frame(33_333, &mut Quiet);
    }
    assert_eq!(dialogue::running(&r), Some(intro), "851mand runs, owned by the placeable");
    assert_eq!(r.server.dialogue.owned(intro).map(|d| d.resref.clone()).as_deref(), Some("851mand"));
    assert!(r.server.dialogue.stats.dialogue_events >= 1);
    assert_eq!(r.server.dialogue.stats.last_event, (intro, pc));
    // It began in the frame's AI update, before the frame's client update: the client doesn't
    // have the area's objects yet, so answers status 10 and entry 0 waits
    // (pending), as the recording's BeginConversation run holds none of the entry's scripts.
    let o = r.server.dialogue.object(intro);
    assert_eq!((o.pending, o.pending_entry), (1, 0), "the first entry waits for the client");
    assert_eq!(r.server.dialogue.stats.entries, 0);
    // The client loop after it (UpdateDialog) sends it.
    let mut frames = 0;
    while r.server.dialogue.stats.entries == 0 && frames < 300 {
        dialogue::update(&mut r, &mut Quiet);
        if r.server.dialogue.stats.entries == 0 {
            r.frame(33_333, &mut Quiet);
            frames += 1;
        }
    }
    // At the first: the frame's client update has given the client the area's objects.
    assert_eq!((frames, r.server.dialogue.stats.entries), (0, 1));
}

/// The handler's other rules on 001EBO's creatures: the client party's first character's
/// queue is cleared on every call (before the checks), the caller's own actions unless it asks
/// to keep them (parameter 14), a caller that doesn't take commands queues nothing, and the
/// conversation's end (CloseDialog) or BeginConversation's failure puts the dialog state back to 0.
#[test]
fn the_handler_clears_the_leader_and_the_caller_and_gates_on_the_dialog_state() {
    let Some((mut r, _)) = loaded() else { return };
    tsl_sim::load::run_load(&mut r, 500, &mut Quiet);
    let pc = dialogue::player_creature(&r);
    let leader = *r.server.party.client_slots.first().expect("a client party");
    let others: Vec<u32> = r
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
    let (a, b) = (others[0], others[1]);
    let wait = |r: &mut Runner, id: u32| r.queue_mut(id).add(kind::WAIT, tsl_nwscript::commands::actions::GROUP_NEW, vec![Param::Float(5.0)]);
    r.server.dialogue.gui_state = 0;
    wait(&mut r, leader);
    wait(&mut r, a);
    let level = r.server.ai.levels.get(&a).copied();
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, a, &[Value::Object(pc)]), Started::Queued);
    assert!(!kinds(&r, leader).contains(&kind::WAIT), "the leader's actions cleared: {:?}", kinds(&r, leader));
    assert_eq!(kinds(&r, a), vec![kind::DIALOG_OBJECT], "the caller's actions cleared, the conversation's queued");
    match level {
        Some(l) if l < 3 => {
            assert_eq!(r.server.dialogue.object(a).ai_byte, l as u8);
            assert_eq!(r.server.ai.levels.get(&a), Some(&3));
        }
        // In no list (0xff) or at 3 or 4: left as it was.
        other => assert_eq!(r.server.ai.levels.get(&a).copied(), other),
    }
    // Set: nothing more, but the leader is still cleared first.
    wait(&mut r, leader);
    wait(&mut r, b);
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, b, &[Value::Object(pc)]), Started::DialogState);
    assert!(!kinds(&r, leader).contains(&kind::WAIT));
    assert_eq!(kinds(&r, b), vec![kind::WAIT]);
    // Clear, keeping the caller's actions (bDontClearAllActions, parameter 14).
    r.server.dialogue.gui_state = 0;
    let mut keep = vec![Value::Object(pc)];
    keep.extend((1..14).map(|i| match i {
        1 | 5..=10 => Value::String(String::new()),
        12 | 13 => Value::Int(-1),
        _ => Value::Int(0),
    }));
    keep.push(Value::Int(1));
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, b, &keep), Started::Queued);
    assert_eq!(kinds(&r, b), vec![kind::WAIT, kind::DIALOG_OBJECT]);
    // A caller that doesn't take commands.
    r.server.dialogue.gui_state = 0;
    r.server.state_mut(a).commandable = false;
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, a, &[Value::Object(pc)]), Started::NotCommandable);
    assert_eq!(r.server.dialogue.gui_state, 0);
}

/// 301NAR-party loaded and run, Tienn Tubb's conversation started and at its first entry
/// (dialogue_stall.rs's harness, kept short). None without the install or save.
fn at_tienn() -> Option<(Runner, u32, u32)> {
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
    let tienn = *tsl_sim::dialogue_walk::owners_of(&r, "tienn").first().expect("Tienn Tubb is in 301NAR");
    let pc = dialogue::player_creature(&r);
    assert!(dialogue::start(&mut r, &mut Quiet, tienn, pc, "", 0), "StartConversation answers 1");
    dialogue::advance(&mut r, &mut Quiet, false, 20_000);
    assert_eq!(dialogue::running(&r), Some(tienn));
    Some((r, tienn, pc))
}

#[test]
fn an_ended_conversation_closes_before_the_next_frames_actions_run() {
    let Some((mut r, tienn, pc)) = at_tienn() else { return };
    // The end: a row past the list (the way HandleReply ends it, as the lone empty continue does
    // when the window answers it past the replies).
    let entry = r.server.dialogue.owned(tienn).expect("running").get(tsl_dialogue::Field::CurrentEntry);
    assert_eq!(dialogue::reply_dialog(&mut r, &mut Quiet, tienn, dialogue::PLAYER, -1, 0, entry, 0), 1);
    // Still up until DeleteDialog: the close is the client's block, not the reply's.
    assert_eq!(dialogue::running(&r), Some(tienn), "the conversation waits for DeleteDialog");
    assert_eq!(r.server.dialogue.gui_state, 1);
    // The next server frame: the close runs at its head, before the frame's actions.
    r.frame(33_333, &mut Quiet);
    assert_eq!(dialogue::running(&r), None);
    assert_eq!(r.server.dialogue.gui_state, 0);
    // The chained call the ended conversation's script assigned: accepted now.
    let other = r
        .server
        .area
        .as_ref()
        .unwrap()
        .list
        .iter()
        .map(|id| id.0)
        .find(|&id| id != pc && id != tienn && r.creature_of(id).is_some() && r.commandable(id))
        .expect("another commandable creature");
    assert_eq!(dialogue_start::action_start_conversation(&mut r, &mut Quiet, other, &[Value::Object(pc)]), Started::Queued);
}

/// Counts a script's runs with the game time each started at.
struct Runs {
    script: String,
    at: Vec<u32>,
    now: std::rc::Rc<std::cell::Cell<u32>>,
}

impl Observer for Runs {
    fn run_started(&mut self, run: &RunInfo) {
        if run.script.eq_ignore_ascii_case(&self.script) && run.depth == 0 {
            self.at.push(self.now.get());
        }
    }
}

/// CSWSPlaceable::AIUpdate's heartbeat: every 6 s of the time since the last one
/// (the first only fixes the time when the time of day is 6 s or more), and not for a dead
/// placeable.
#[test]
fn a_placeables_heartbeat_runs_every_six_seconds() {
    let Some((mut r, _)) = loaded() else { return };
    tsl_sim::load::run_load(&mut r, 100, &mut Quiet);
    let area = r.server.area.as_ref().unwrap();
    let id = area.list.iter().map(|id| id.0).find(|&id| r.object_kind(id) == Some(9) && r.server.ai.levels.contains_key(&id)).expect("a placeable in an AI list");
    let heartbeat = "k_def_heartbt01";
    if let Some(tsl_sim::area::Thing::Placeable(p)) = r.server.area.as_mut().unwrap().objects.get_mut(&tsl_world::ObjectId(id)) {
        p.scripts[4] = heartbeat.as_bytes().to_vec();
    }
    r.server.state_mut(id).last_heartbeat = (0, 0);
    let now = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut runs = Runs { script: heartbeat.into(), at: Vec::new(), now: now.clone() };
    let time_of_day = r.server.clock.world_time().unwrap().1;
    for f in 0..600u32 {
        now.set(f * 100);
        r.frame(100_000, &mut runs);
    }
    // 60 s: from (0, 0) the first update either runs it at once (time of day below 6 s) or only
    // notes the time; then one every 6 s.
    let expected = if time_of_day < 6000 { 10..=11 } else { 9..=10 };
    assert!(expected.contains(&runs.at.len()), "{} heartbeats at {:?} (time of day {time_of_day})", runs.at.len(), runs.at);
    for w in runs.at.windows(2).skip(1) {
        assert!((5900..=6200).contains(&(w[1] - w[0])), "{:?}", runs.at);
    }
}
