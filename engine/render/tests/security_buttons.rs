//! Before this the viewer printed "its callback isn't modelled" for the button, sent nothing, and
//! the prologue's every lock stayed shut (the scout's runs/p02).

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_render::action_lists::Act;
use tsl_render::input::SecurityCall;
use tsl_sim::dialogue;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::{Thing, door};
use tsl_world::chargen::{Character, Rand, Tables};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// The character generation's quick character (as the sim's new_game_session.rs makes it).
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

/// The player put at `at`, the sign barks the spot's triggers start let play out (each
/// ActionStartConversation clears the leader's queue).
fn put_at(r: &mut Runner, lenient: &mut Lenient, pc: u32, at: [f32; 3]) {
    r.set_position(pc, at);
    for _ in 0..10 {
        frames(r, lenient, 1);
        play_conversation(r, lenient);
    }
}

/// The objects tagged `tag`, with their positions, in the area's list.
fn tagged(r: &Runner, tag: &str) -> Vec<(u32, [f32; 3])> {
    let area = r.server.area.as_ref().unwrap();
    area.list.iter().map(|id| id.0).filter(|&id| dialogue::tag_of(r, id).is_some_and(|t| t.eq_ignore_ascii_case(tag.as_bytes()))).map(|id| (id, r.thing(id).unwrap().object().position())).collect()
}

fn door_state(r: &Runner, id: u32) -> (bool, bool) {
    match r.thing(id) {
        Some(Thing::Door(d)) => (d.locked != 0, d.current_open_state != door::CLOSED),
        _ => panic!("no door {id:#x}"),
    }
}

fn log(r: &Runner) -> Vec<String> {
    r.server.presentation.log.iter().filter(|l| l.starts_with("actions: ")).cloned().collect()
}

/// What the viewer does for a slot's callback before it sends: the callback's own clear of the player
/// character's actions (CSWCObject::ClearAllActions), then the frame through the server's handler.
fn press(r: &mut Runner, pc: u32, call: &SecurityCall) {
    if call.clears {
        r.clear_all_actions(pc, true);
    }
    let out = r.handle_client_frame(1, pc, &call.frame);
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
}

/// The three callbacks as the engine has them: the door's clears the player's actions and holds the auto-pause
/// the container's does neither, the item's clears and takes the entry's 0x40000000 flag off the item, and
/// all three send 6/0xc: the object, then the item (OBJECT_INVALID, 0x7f000000, without one).
#[test]
fn the_three_callbacks_send_6_0xc_as_expected() {
    let door = SecurityCall::door(0xb);
    assert_eq!((door.clears, door.holds), (true, true));
    assert_eq!(door.frame, [0x70, 0x06, 0x0c, 0x0b, 0, 0, 0, 0, 0, 0, 0x7f]);
    let container = SecurityCall::placeable(0x2c);
    assert_eq!((container.clears, container.holds), (false, false));
    assert_eq!(container.frame, [0x70, 0x06, 0x0c, 0x2c, 0, 0, 0, 0, 0, 0, 0x7f]);
    let item = SecurityCall::item(0xb, 0x4000_0123);
    assert_eq!((item.clears, item.holds), (true, false));
    assert_eq!(item.frame, [0x70, 0x06, 0x0c, 0x0b, 0, 0, 0, 0x23, 0x01, 0, 0]);
    // The entry's Act in action_lists.rs is what chooses between them.
    assert_ne!(Act::Security, Act::SecurityItem);
}

/// Each of the three Security-locked doors of the main hold: the button's message queues the unlock
/// T3-M4's roll opens the lock and the door opens, and the roll is in the log.
#[test]
fn the_security_button_unlocks_and_opens_each_of_the_main_holds_doors() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let doors = tagged(&r, "001ebodrsec");
    assert_eq!(doors.len(), 3, "{doors:?}");
    for (id, at) in doors {
        assert_eq!(door_state(&r, id), (true, false), "door {id:#x} starts locked and shut");
        // The player at the door's use point (GetUseRange), as a walk to it leaves him.
        let (point, _) = r.use_range(pc, id).unwrap_or_else(|| panic!("no use point for door {id:#x} at {at:?}"));
        put_at(&mut r, &mut lenient, pc, [point[0], point[1], point[2]]);
        r.server.presentation.log.clear();
        press(&mut r, pc, &SecurityCall::door(id));
        // The Security animation and the timing bar (1.5 s), then the roll.
        let mut opened = false;
        for _ in 0..12 {
            frames(&mut r, &mut lenient, 1);
            play_conversation(&mut r, &mut lenient);
            if door_state(&r, id) == (false, true) {
                opened = true;
                break;
            }
        }
        let lines = log(&r).join("\n");
        assert!(opened, "door {id:#x}: {:?}; the player is at {:?}, queue {:?}\n{lines}", door_state(&r, id), r.thing(pc).map(|t| t.object().position()), r.server.state(pc).map(|s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>()));
        assert!(lines.contains("the Security roll is 20 (taken out of combat)") && lines.contains("against DC 21: the lock opens"), "{lines}");
    }
}

/// The combat tutorial's box (cont_sensor_drds, OpenLockDC 33 with OpenLockDiff 0): a container's button, the
/// same message; T3-M4's rank and the 20 taken out of combat beat its DC, the box unlocks, and the use that
/// follows opens it (a PC uses a placeable it unlocked).
#[test]
fn the_container_button_unlocks_the_combat_box() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let boxes = tagged(&r, "cont_sensor_drds");
    let (id, at) = *boxes.first().expect("the combat box");
    let locked = |r: &Runner| match r.thing(id) {
        Some(Thing::Placeable(p)) => p.locked != 0,
        _ => panic!("no placeable"),
    };
    assert!(locked(&r), "the box starts locked");
    let (point, _) = r.use_range(pc, id).unwrap_or_else(|| panic!("no use point for the box at {at:?}"));
    put_at(&mut r, &mut lenient, pc, [point[0], point[1], point[2]]);
    r.server.presentation.log.clear();
    press(&mut r, pc, &SecurityCall::placeable(id));
    let mut unlocked = false;
    for _ in 0..15 {
        frames(&mut r, &mut lenient, 1);
        play_conversation(&mut r, &mut lenient);
        if !locked(&r) {
            unlocked = true;
            break;
        }
    }
    let lines = log(&r).join("\n");
    assert!(unlocked, "the box stays locked; the player is at {:?}\n{lines}", r.thing(pc).map(|t| t.object().position()));
    // The field says OpenLockDC 33, but OpenLockDiff 0 is the band rule (21 plus the level's part
    // only at 100%), as tsl-sim's lock.rs `unlock_dc` has it: the roll is against 21.
    assert!(lines.contains("against DC 21: the lock opens"), "{lines}");
}

/// A button on something the player can't pick: a locked door whose roll fails says why the lock held (the
/// roll and the DC), once for the attempt. A key-required door (the cockpit's 001EBODr1) takes the same
/// message and the unlock fails with OnFailToOpen and feedback 0xf, as the engine has it (the menu never offers
/// the button there: needs KeyRequired clear).
#[test]
fn a_key_required_door_is_not_opened_by_the_message() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = after_the_intro(&game);
    let pc = dialogue::player_creature(&r);
    let (id, at) = *tagged(&r, "001ebodr1").first().expect("the cockpit door");
    let (point, _) = r.use_range(pc, id).unwrap_or_else(|| panic!("no use point for the cockpit door at {at:?}"));
    put_at(&mut r, &mut lenient, pc, [point[0], point[1], point[2]]);
    press(&mut r, pc, &SecurityCall::door(id));
    for _ in 0..4 {
        frames(&mut r, &mut lenient, 1);
        play_conversation(&mut r, &mut lenient);
    }
    assert_eq!(door_state(&r, id), (true, false), "a key door stays shut and locked");
}

/// A new game started in `module`, its load run and ten seconds more: the player where the module puts him.
fn new_game_in(game: &Path, module: &str) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, module, &bic(game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    frames(&mut r, &mut lenient, 10);
    (r, lenient)
}

/// Peragus: each locked container of 101PER (a locked placeable with an inventory, the only kind the menu gives a
/// Security button: list 1 asks the server placeable's ), the player at its use point, the
/// button's message: the unlock action runs to its roll (`AIActionUnlockObject`'s line) and the roll opens it or
/// says by how much it held; the one that opens lets its window be taken from (Take All), as the player does. A
/// locked placeable with no inventory (a console) has no such button (its list is Bash alone) and is not pressed.
/// (102PER's centercylinder and 103PER's millowplstccylin, run the same way once: 20 + rank 4 = 24 against 21, both
/// opened.)
#[test]
fn the_button_reaches_the_roll_on_every_locked_container_of_101per() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game_in(&game, "101PER");
    // The module's opening (the awakening conversation) played out: it holds the player where he starts.
    for _ in 0..6 {
        play_conversation(&mut r, &mut lenient);
        frames(&mut r, &mut lenient, 5);
    }
    let pc = dialogue::player_creature(&r);
    let locked: Vec<(u32, bool, String)> = r
        .server
        .area
        .as_ref()
        .unwrap()
        .list
        .iter()
        .filter_map(|&id| match r.thing(id.0) {
            Some(Thing::Placeable(p)) if p.locked != 0 => Some((id.0, p.has_inventory != 0, String::from_utf8_lossy(&p.object.tag).into_owned())),
            _ => None,
        })
        .collect();
    assert!(locked.iter().filter(|l| l.1).count() >= 3, "{locked:?}");
    let (mut opened, mut silent) = (0, Vec::new());
    for (id, inventory, tag) in locked {
        if !inventory {
            eprintln!("101PER: {tag} ({id:#x}) is locked and has no inventory: no Security button (list 0: Bash)");
            continue;
        }
        let (point, _) = r.use_range(pc, id).unwrap_or_else(|| panic!("no use point for {tag} ({id:#x})"));
        put_at(&mut r, &mut lenient, pc, [point[0], point[1], point[2]]);
        r.server.presentation.log.clear();
        press(&mut r, pc, &SecurityCall::placeable(id));
        let mut roll = None;
        for _ in 0..8 {
            frames(&mut r, &mut lenient, 1);
            play_conversation(&mut r, &mut lenient);
            if let Some(l) = log(&r).into_iter().find(|l| l.contains("the Security roll is")) {
                roll = Some(l);
                break;
            }
        }
        match roll {
            Some(l) => {
                opened += usize::from(l.contains("the lock opens"));
                eprintln!("101PER: {tag} ({id:#x}): the Security roll is{}", l.split("the Security roll is").nth(1).unwrap_or_default());
            }
            None => silent.push(format!("{tag} ({id:#x}): no roll in 8 s: {:?}", log(&r))),
        }
        // What a player does next: Take All (the window an unlocked container opens) and the queue's end.
        tsl_sim::items::close_container_from_player(&mut r, id, true);
        r.clear_all_actions(pc, true);
        frames(&mut r, &mut lenient, 1);
    }
    // Each rolled (d20 in combat, 20 taken out of it: whether the lock opens depends on the dice, not on the button).
    assert!(silent.is_empty(), "{silent:#?}");
    eprintln!("101PER: {opened} of the locked containers opened");
}
