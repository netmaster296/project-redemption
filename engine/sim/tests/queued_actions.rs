//! What stopped them, each pinned here against the engine:
//! - AIActionMoveToPoint reads the node's stop distance (parameter 6) and drops it
//! only when the goal is *within* it and out of sight; tsl-sim dropped it unless
//! the goal was within it and in sight, so every use or open from farther than its range
//! planned to the exact use point, which lies in the wall margin (the hyperdrive's: 0.07 m
//! from the corridor's wall): the path-point planner moved the goal to a safe spot and the next
//! update's goal check restarted the request at the old goal, a plan that ended `NoPath`
//! every cycle, forever
//! - the log said nothing of it: every action that fails, is dropped or waits now says why
//! (`scripts: actions:...`, tsl-sim's `action_log`).

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::vm::Value;
use tsl_sim::dialogue;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::chargen::{Character, Rand, Tables};

const USE: u32 = 0x28;

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// The character generation's quick character (as new_game_session.rs makes it).
fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

fn by_tag(r: &Runner, tag: &str) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).find(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).unwrap_or_else(|| panic!("no {tag}"))
}

fn frames(r: &mut Runner, lenient: &mut Lenient, seconds: u32) {
    for _ in 0..seconds * 30 {
        r.frame(33_333, lenient);
    }
}

/// The conversation up played on: a line clicked through, the first live reply taken.
fn play_conversation(r: &mut Runner, lenient: &mut Lenient) {
    for _ in 0..200 {
        let Some(owner) = dialogue::running(r) else { break };
        dialogue::advance(r, lenient, true, 30_000);
        let Some(v) = dialogue::view(r) else { break };
        if let Some((link, _, _, _)) = v.replies.iter().find(|x| x.3) {
            dialogue::reply(r, lenient, owner, dialogue::PLAYER, *link);
        }
        r.frame(33_333, lenient);
    }
}

/// A new game in 001EBO, the intro conversation clicked through (its first reply each time, the
/// choice "[Continue the Prologue.]") and ten seconds more: the player is T3-M4 where the
/// prologue's first room leaves him.
fn after_the_intro(game: &Path) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, "001EBO", &bic(game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    frames(&mut r, &mut lenient, 3);
    play_conversation(&mut r, &mut lenient);
    frames(&mut r, &mut lenient, 10);
    (r, lenient)
}

/// The player put at `at` (as the audit's jump does), then the sign barks the spot's triggers
/// start let play out, as a player waits them out before clicking (each ActionStartConversation
/// clears the leader's queued actions).
fn put_at(r: &mut Runner, lenient: &mut Lenient, pc: u32, at: [f32; 3]) {
    r.set_position(pc, at);
    for _ in 0..10 {
        frames(r, lenient, 1);
        play_conversation(r, lenient);
    }
}

fn log(r: &Runner) -> Vec<String> {
    r.server.presentation.log.iter().filter(|l| l.starts_with("actions: ")).cloned().collect()
}

/// A player's click on `target`, again after each sign bark that takes the leader's queue
/// : the engine room's sign starts its bark as the player walks in. `done` says
/// when to stop looking; the seconds the last click ran.
fn click_until(r: &mut Runner, lenient: &mut Lenient, pc: u32, target: u32, routine: &str, done: &dyn Fn(&Runner) -> bool) -> bool {
    for _ in 0..4 {
        r.engine_call(routine, &[Value::Object(target)], pc);
        for _ in 0..40 {
            frames(r, lenient, 1);
            if done(r) {
                return true;
            }
            if dialogue::running(r).is_some() {
                // A bark: let it end, then click again.
                play_conversation(r, lenient);
                break;
            }
            if r.server.state(pc).is_some_and(|s| s.actions.nodes.is_empty()) {
                break;
            }
        }
    }
    false
}

/// The hyperdrive from the engine room's corridor, 8 m north of it: the player walks to its use
/// point, OnUsed (a_compdlg) runs and the repair conversation starts. With the stop distance
/// dropped the plan ended NoPath every cycle and the player never moved.
#[test]
fn t3m4_uses_the_hyperdrive_from_the_engine_room_and_the_repair_conversation_starts() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    assert_eq!(r.creature_of(pc).map(|c| c.data.stats.appearance_type), Some(2), "T3-M4 after the switch");
    let drive = by_tag(&r, "Hyperdrive");
    put_at(&mut r, &mut lenient, pc, [49.57, 20.0, 1.88]);
    r.server.presentation.log.clear();
    let started = click_until(&mut r, &mut lenient, pc, drive, "ActionInteractObject", &|r| dialogue::running(r) == Some(drive));
    let lines = log(&r).join("\n");
    assert!(started, "no conversation started; the player is at {:?}, queue {:?}\n{lines}", r.thing(pc).map(|t| t.object().position()), r.server.state(pc).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()));
    assert_eq!(r.server.dialogue.owned(drive).map(|d| d.resref.to_ascii_lowercase()).as_deref(), Some("hyper"));
    let at = r.thing(pc).unwrap().object().position();
    assert!(at[1] > 11.0 && at[1] < 13.5, "the player stands at the hyperdrive's use point, not at {at:?}");
}

/// The move's stop distance (AIActionMoveToPoint parameter 6) stays while the goal is farther
/// than it, as the engine has it.
#[test]
fn a_far_use_keeps_its_stop_distance() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let drive = by_tag(&r, "Hyperdrive");
    put_at(&mut r, &mut lenient, pc, [49.57, 20.0, 1.88]);
    // The use's first run adds the move with the use range (0.75 + the radius 0.4).
    let mut seen = None;
    'clicks: for _ in 0..4 {
        r.engine_call("ActionInteractObject", &[Value::Object(drive)], pc);
        for _ in 0..120 {
            r.frame(33_333, &mut lenient);
            let queued_use = r.server.state(pc).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == USE));
            if let Some(p) = r.server.state(pc).and_then(|s| s.motion.path.as_ref()) {
                let stop = p.info.f(tsl_walkmesh::pathfind::field::STOP_SHORT);
                if stop != 0.0 && queued_use {
                    seen = Some(stop);
                    break 'clicks;
                }
            }
        }
        play_conversation(&mut r, &mut lenient);
    }
    assert_eq!(seen, Some(1.15), "the request's stop distance is the use range");
}

/// A walk that ends where the pathfinder cannot find a way says so: the move, the start and
/// the goal, the pathfinder's functions, and the queue still waiting after six seconds, once
/// each. The player at the hyperdrive's far side (the corridor's dead end, behind its footprint)
/// has no path to its use point.
#[test]
fn a_use_with_no_path_says_why_and_what_it_waits_for() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let drive = by_tag(&r, "Hyperdrive");
    put_at(&mut r, &mut lenient, pc, [49.57, 7.24, 1.88]);
    r.server.presentation.log.clear();
    r.engine_call("ActionInteractObject", &[Value::Object(drive)], pc);
    frames(&mut r, &mut lenient, 12);
    let lines = log(&r);
    let no_path: Vec<&String> = lines.iter().filter(|l| l.contains("found no path")).collect();
    assert!(!no_path.is_empty(), "{lines:#?}");
    let line = no_path[0];
    assert!(line.contains("MoveToPoint of 0xd5 (t3m4)") && line.contains("internal") && line.contains("(target 0x8e (hyperdrive)"), "{line}");
    // The retry loop is the game's (a pathfinding wait and the move again): the same line comes
    // again only at its 10th time, not each time.
    assert!(no_path.len() <= 2, "{} lines for a retry loop: {lines:#?}", no_path.len());
    let failed = lines.iter().filter(|l| l.contains("AIActionMoveToPoint") && l.contains("failed, RunActions deletes it")).count();
    assert!(failed >= 1, "RunActions' answer 3 is logged too: {lines:#?}");
    let waiting: Vec<&String> = lines.iter().filter(|l| l.contains("has stood at")).collect();
    assert_eq!(waiting.len(), 1, "one line for the action still waiting: {lines:#?}");
    assert!(waiting[0].contains("AIActionUseObject") && waiting[0].contains("on 0x8e (hyperdrive)") && waiting[0].contains("the last move ended NoPath"), "{}", waiting[0]);
}

/// ClearAllActions on the player's queue (a bark's ActionStartConversation clears the leader's
/// actions) says which actions it dropped and who asked.
#[test]
fn a_cleared_queue_names_what_it_dropped() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let drive = by_tag(&r, "Hyperdrive");
    put_at(&mut r, &mut lenient, pc, [49.57, 20.0, 1.88]);
    r.server.presentation.log.clear();
    r.engine_call("ActionInteractObject", &[Value::Object(drive)], pc);
    frames(&mut r, &mut lenient, 1);
    r.clear_all_actions(pc, false);
    let lines = log(&r);
    let line = lines.iter().find(|l| l.contains("ClearAllActions on 0xd5 (t3m4) dropped")).unwrap_or_else(|| panic!("{lines:#?}"));
    assert!(line.contains("0x28") && line.contains("asked by"), "the use is among them and the asker is named: {line}");
}

/// The name of a door's script slot (as the module's GIT has it).
fn door_script(r: &Runner, door: u32, label: &str) -> String {
    let Some(tsl_sim::Thing::Door(d)) = r.thing(door) else { panic!("no door {door:#x}") };
    let i = tsl_world::door::SCRIPTS.iter().position(|&l| l == label).expect("a door script");
    String::from_utf8_lossy(&d.scripts[i]).into_owned()
}

#[test]
fn a_locked_door_a_room_away_is_walked_to_and_its_on_fail_to_open_runs() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let door = by_tag(&r, "001ebodr1");
    let script = door_script(&r, door, "OnFailToOpen");
    assert!(!script.is_empty(), "the door has an OnFailToOpen script");
    r.log = Some(Vec::new());
    r.server.presentation.log.clear();
    let wanted = format!("{script} for {door:#x}");
    let ran = click_until(&mut r, &mut lenient, pc, door, "ActionOpenDoor", &|r| r.log.as_ref().is_some_and(|l| l.iter().any(|line| line.trim_start().starts_with(&wanted))));
    let lines = log(&r).join("\n");
    assert!(ran, "OnFailToOpen ({script}) never ran for the door; the player is at {:?}, queue {:?}\n{lines}", r.thing(pc).map(|t| t.object().position()), r.server.state(pc).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()));
    let at = r.thing(pc).unwrap().object().position();
    let door_at = r.thing(door).unwrap().object().position();
    let d = ((at[0] - door_at[0]).powi(2) + (at[1] - door_at[1]).powi(2)).sqrt();
    assert!(d < 3.0, "the player stands in front of the door ({d:.2} m away)");
    let lines = log(&r);
    assert!(lines.iter().any(|l| l.contains("AIActionOpenDoor: a locked door and no key") && l.contains("internal") && l.contains("on 0xa (001ebodr1)")), "{lines:#?}");
}

/// A party member below 1 hit point who is told to use something is refused by the use's own first
/// test (AIActionUseObject : the user's GetDead, or a party member's GetCurrentHitPoints(0)
/// under 1), and the log names it; the live points, not the save's raw field, are what it reads.
#[test]
fn a_use_by_a_party_member_at_zero_points_names_the_test_that_refused_it() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let drive = by_tag(&r, "Hyperdrive");
    put_at(&mut r, &mut lenient, pc, [49.57, 20.0, 1.88]);
    // The raw field says 24; the live points are 0.
    match r.server.area.as_mut().unwrap().objects.get_mut(&tsl_world::ObjectId(pc)) {
        Some(tsl_sim::Thing::Creature(c)) => c.data.object.current_hp = 0,
        _ => panic!("no player"),
    }
    r.server.presentation.log.clear();
    r.engine_call("ActionInteractObject", &[Value::Object(drive)], pc);
    frames(&mut r, &mut lenient, 2);
    let lines = log(&r);
    let line = lines.iter().find(|l| l.contains("AIActionUseObject") && l.contains("failed")).unwrap_or_else(|| panic!("{lines:#?}"));
    assert!(line.contains("internal") && line.contains("GetCurrentHitPoints(0)") && line.contains("on 0x8e (hyperdrive)"), "{line}");
}

/// A call that adds nothing to the player's queue (the creature does not take commands: a
/// SetCommandable(FALSE), a conversation's hold) says so: the click that "does nothing".
#[test]
fn an_action_call_that_adds_nothing_says_so() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let drive = by_tag(&r, "Hyperdrive");
    frames(&mut r, &mut lenient, 1);
    r.server.state_mut(pc).commandable = false;
    r.server.presentation.log.clear();
    r.engine_call("ActionInteractObject", &[Value::Object(drive)], pc);
    r.engine_call("ActionInteractObject", &[Value::Object(drive)], pc);
    let lines = log(&r);
    let said: Vec<&String> = lines.iter().filter(|l| l.contains("ActionInteractObject on 0xd5 (t3m4) added nothing")).collect();
    assert_eq!(said.len(), 1, "once, for the two calls: {lines:#?}");
    assert!(said[0].contains("takes commands: false"), "{}", said[0]);
}

/// A new game started in `module`, its load run and ten seconds more: the player where the module
/// puts him (the entry the audit's runs from the engine's own arrival saves share).
fn new_game_in(game: &Path, module: &str) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, module, &bic(game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    frames(&mut r, &mut lenient, 10);
    (r, lenient)
}

/// 102PER's shift console (Shftcom: a placeable with PreciseUse whose OnUsed a_compdlg starts the
/// console's conversation): the use walks the player to its action point, GetUseRange's 0.1 for a
/// point a creature can stand at, and the conversation starts.
/// tsl-sim asked for 1.15 m short, and the use's own radius check asked for the walk again, for ever
/// (the audit's 102per-04).
#[test]
fn the_102per_console_is_used_and_its_conversation_starts() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game_in(&game, "102PER");
    let pc = dialogue::player_creature(&r);
    let console = by_tag(&r, "Shftcom");
    put_at(&mut r, &mut lenient, pc, [-12.61, 27.98, 3.36]);
    r.server.presentation.log.clear();
    let started = click_until(&mut r, &mut lenient, pc, console, "ActionInteractObject", &|r| dialogue::running(r) == Some(console));
    let lines = log(&r).join("\n");
    assert!(started, "the console's conversation never started; the player is at {:?}, queue {:?}\n{lines}", r.thing(pc).map(|t| t.object().position()), r.server.state(pc).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()));
}

fn arrival_103per() -> Option<(Runner, Lenient)> {
    let game = game()?;
    let (mut r, mut lenient) = new_game_in(&game, "103PER");
    for _ in 0..400 {
        let Some(owner) = dialogue::running(&r) else { break };
        dialogue::advance(&mut r, &mut lenient, true, 30_000);
        if let Some(v) = dialogue::view(&mut r)
            && let Some((link, _, _, _)) = v.replies.iter().rev().find(|x| x.3)
        {
            dialogue::reply(&mut r, &mut lenient, owner, dialogue::PLAYER, *link);
        }
        r.frame(33_333, &mut lenient);
    }
    assert!(dialogue::running(&r).is_none(), "103PER's entry conversation did not end: the arrival the test needs could not be built");
    frames(&mut r, &mut lenient, 5);
    Some((r, lenient))
}

#[test]
fn the_103per_airlock_door_is_walked_to_and_its_on_fail_to_open_runs() {
    let Some((mut r, mut lenient)) = arrival_103per() else { return };
    let pc = dialogue::player_creature(&r);
    let door = by_tag(&r, "AirlockOuterDoor_103PER");
    let script = door_script(&r, door, "OnFailToOpen");
    assert!(!script.is_empty(), "the door has an OnFailToOpen script");
    put_at(&mut r, &mut lenient, pc, [-26.63, -62.95, 22.38]);
    r.log = Some(Vec::new());
    r.server.presentation.log.clear();
    let wanted = format!("{script} for {door:#x}");
    // The click as the client sends it (6/0x3, the target's id and the two bytes redemption click sends):
    // the server's HandlePlayerToServer input handler queues the open.
    let mut frame = vec![0x70u8, 0x06, 0x03];
    frame.extend(door.to_le_bytes());
    frame.extend([0x25, 0x27]);
    let mut ran = false;
    'clicks: for _ in 0..4 {
        let out = r.handle_client_frame(dialogue::PLAYER, pc, &frame);
        assert!(out.handled.is_ok(), "the server declined the click: {:?}", out.handled);
        for _ in 0..40 {
            frames(&mut r, &mut lenient, 1);
            if r.log.as_ref().is_some_and(|l| l.iter().any(|line| line.trim_start().starts_with(&wanted))) {
                ran = true;
                break 'clicks;
            }
            if dialogue::running(&r).is_some() {
                play_conversation(&mut r, &mut lenient);
                break;
            }
            if r.server.state(pc).is_some_and(|s| s.actions.nodes.is_empty()) {
                break;
            }
        }
    }
    let lines = log(&r).join("\n");
    assert!(ran, "OnFailToOpen ({script}) never ran; the player is at {:?}, queue {:?}\n{lines}", r.thing(pc).map(|t| t.object().position()), r.server.state(pc).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()));
}
