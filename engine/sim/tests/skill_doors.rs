use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_sim::dialogue;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::chargen::{Character, Rand, Tables};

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

/// A new game in 001EBO, the intro conversation clicked through, ten seconds more: the player is T3-M4
/// where the prologue's first room leaves him.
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

/// The player put at `at`, then the sign barks the spot's triggers start let play out (each
/// ActionStartConversation clears the leader's queue).
fn put_at(r: &mut Runner, lenient: &mut Lenient, pc: u32, at: [f32; 3]) {
    r.set_position(pc, at);
    for _ in 0..10 {
        frames(r, lenient, 1);
        play_conversation(r, lenient);
    }
}

/// The main hold's door nearest the player's new-game spot in the hold: id 0xb at (49.76, 39.76).
fn near_door(r: &Runner) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.list
        .iter()
        .map(|id| id.0)
        .filter(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(b"001ebodrsec")))
        .find(|&id| (r.thing(id).unwrap().object().position()[0] - 49.7567).abs() < 0.1)
        .expect("the door at 49.76, 39.76")
}

/// The click as the client sends it (6/0x3, the door's id and the open-door kind 0x2725).
fn click(door: u32) -> Vec<u8> {
    let mut frame = vec![0x70u8, 0x06, 0x03];
    frame.extend(door.to_le_bytes());
    frame.extend([0x25, 0x27]);
    frame
}

fn log(r: &Runner) -> Vec<String> {
    r.server.presentation.log.iter().cloned().collect()
}

/// A plain click on a Security-locked door, the player at the spot the scout's drive left him (0.8 m from it
/// 0.23 m from its use point): the open walks to the use point, fails for want of a key
/// posts OnFailToOpen and the door's a_compdlg starts its conversation, secdoor2. A guard (it passes on
/// master's code too: the scout's silence was the viewer's route, below), with the reason line the viewer
/// prints for the failed action.
#[test]
fn a_click_on_a_security_door_posts_on_fail_to_open_and_starts_its_hint() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let door = near_door(&r);
    put_at(&mut r, &mut lenient, pc, [49.713, 40.573, 1.8]);
    r.log = Some(Vec::new());
    r.server.presentation.log.clear();
    let wanted = format!("a_compdlg for {door:#x}");
    let mut ran = false;
    'clicks: for _ in 0..4 {
        let out = r.handle_client_frame(dialogue::PLAYER, pc, &click(door));
        assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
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
        }
    }
    let lines = log(&r).join("\n");
    assert!(ran, "OnFailToOpen (a_compdlg) never ran for the door:\n{lines}");
    assert!(lines.contains("AIActionOpenDoor: a locked door and no key: OnFailToOpen posted") && lines.contains(&format!("on {door:#x} (001ebodrsec)")), "{lines}");
    assert!(lines.contains(&format!("ActionStartConversation of {door:#x} (001ebodrsec)")) && lines.contains("secdoor2"), "the door's hint conversation: {lines}");
}

/// A walk that never brings the creature into the door's use range loops silently: the open goes back to
/// the head behind a new walk every pass (each in a new group, so the stuck-queue watch's signature never
/// holds). The player held where he stands (the viewer does it while a route holds him: `follow_server`) and a
/// click: the log says, at the first pass and the tenth, that the open is out of range, where the creature
/// stands and the use point it is sent to.
#[test]
fn an_open_that_never_gets_in_range_says_so() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let door = near_door(&r);
    let held = [49.713, 40.573, 1.8];
    put_at(&mut r, &mut lenient, pc, held);
    // The sign trigger at the spot (tr_sign_main) fires when the creature first moves there and clears the
    // leader's queue: a first click lets it, as the scout's drive had already.
    let hold = |r: &mut Runner, lenient: &mut Lenient, seconds: u32| {
        for _ in 0..seconds * 30 {
            // The viewer's sync_player puts the creature back where the player's route has it, each frame.
            r.set_position(pc, held);
            r.frame(33_333, lenient);
        }
    };
    r.handle_client_frame(dialogue::PLAYER, pc, &click(door));
    hold(&mut r, &mut lenient, 2);
    play_conversation(&mut r, &mut lenient);
    r.clear_all_actions(pc, true);
    r.server.presentation.log.clear();
    let out = r.handle_client_frame(dialogue::PLAYER, pc, &click(door));
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
    hold(&mut r, &mut lenient, 12);
    let lines = log(&r);
    let said: Vec<&String> = lines.iter().filter(|l| l.contains("AIActionOpenDoor: out of the door's use range")).collect();
    assert!(!said.is_empty(), "the loop is silent:\n{}", lines.join("\n"));
    let first = said[0];
    assert!(first.contains("of 0xd5 (t3m4) on ") && first.contains(&format!("{door:#x} (001ebodrsec)")) && first.contains("the game's test at"), "{first}");
    assert!(first.contains("it stands at (49.71, 40.57, 1.80), the use point is (49.76, 40.80, 1.80) within 0.10 m"), "{first}");
    assert!(said.iter().any(|l| l.ends_with("[the 10th time]")), "the tenth pass says so: {said:#?}");
    // One line for the first and one for the tenth, not one a pass.
    assert!(said.len() <= 3, "{} lines for a loop: {said:#?}", said.len());
}
