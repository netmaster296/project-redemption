//! What the engine does and these tests pin: the blast is the lock attempt, it deals no damage (the script
//! k_trp_generic runs only when a creature opens or attacks the armed door before the 3 s are up).

use std::path::PathBuf;

use tsl_actions::mines::mine_kind;
use tsl_net::toserver::client::use_item;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::party_world::Call as PartyCall;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

/// A party item that lays a mine (a trap kit whose first active property is of type 0x2e): its id and traps.2da row.
fn trap_kit(r: &Runner) -> Option<(u32, u16)> {
    r.server.party.items.iter().find(|i| i.object.tag.to_ascii_lowercase().starts_with(b"g_i_trapkit") && i.properties[0].first().is_some_and(|p| p.kind == 0x2e)).map(|i| (i.object.id.0, i.properties[0][0].subtype))
}

/// The area's first door, made a locked, key-required door like the Ebon Hawk's engine room door (lock DC 1), with the
/// player standing 2 m from it.
fn the_engine_door(r: &mut Runner, pc: u32, nth: usize) -> Option<u32> {
    let area = r.server.area.as_ref().unwrap();
    // (The objects are a hash map: the closed doors without a trap by id, so that every run takes the same.)
    let mut doors: Vec<u32> = area.objects.iter().filter_map(|(id, t)| matches!(t, Thing::Door(d) if d.trap_flag == 0 && d.current_open_state == 0).then_some(id.0)).collect();
    doors.sort_unstable();
    let door = *doors.get(nth)?;
    let at = area.get(ObjectId(door)).unwrap().object().position();
    if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(door)) {
        d.locked = 1;
        d.key_required = 1;
        d.open_lock_diff = 4;
        d.open_lock_dc = 1;
        d.open_state = 0;
    }
    r.set_position(pc, [at[0] + 2.0, at[1], at[2]]);
    Some(door)
}

/// A runner with the player's mine button pressed on a door: the first door (by id) the player can reach and the set
/// finishes on, within 10 s. `row` makes the kit's traps.2da row. (runner, lenient, player, door, kit)
fn armed_door(row: Option<u16>) -> Option<(Runner, Lenient, u32, u32, u32)> {
    for nth in 0..12 {
        let (mut r, mut lenient) = runner()?;
        let pc = tsl_sim::dialogue::player_creature(&r);
        let Some((kit, _)) = trap_kit(&r) else {
            eprintln!("no trap kit in the party's items; skipped");
            return None;
        };
        if let (Some(row), Some(i)) = (row, r.server.party.items.iter_mut().find(|i| i.object.id.0 == kit)) {
            i.properties[0][0].subtype = row;
        }
        let Some(door) = the_engine_door(&mut r, pc, nth) else { break };
        let at = r.server.area.as_ref().unwrap().get(ObjectId(door)).unwrap().object().position();
        // (The slot's run clears the player's queue after the callback; the server reads the message after that.)
        r.clear_all_actions(pc, false);
        let out = r.handle_client_frame(1, pc, &use_item(kit, 0, 0, door, at));
        assert!(out.handled.is_ok(), "{out:?}");
        assert!(out.unmodelled.is_empty(), "the use-item message is modelled now: {:?}", out.unmodelled);
        let queued: Vec<u32> = r.server.state(pc).unwrap().actions.nodes.iter().map(|n| n.kind).collect();
        assert_eq!(queued, [mine_kind::SET as u32], "the set action is queued for the kit");
        let mut frames = 0;
        while door_state(&r, door).1 == 0 && frames < 300 {
            r.frame(33_333, &mut lenient);
            frames += 1;
        }
        if door_state(&r, door).1 == 1 {
            return Some((r, lenient, pc, door, kit));
        }
    }
    panic!("no door of the area could be armed within 10 s");
}

fn door_state(r: &Runner, door: u32) -> (u32, u32, u8) {
    match r.server.area.as_ref().unwrap().get(ObjectId(door)) {
        Some(Thing::Door(d)) => (d.locked, d.trap_flag, d.current_open_state),
        _ => panic!("no door"),
    }
}

fn run_ms(r: &mut Runner, lenient: &mut Lenient, ms: u32) {
    for _ in 0..(ms * 30 / 1000) {
        r.frame(33_333, lenient);
    }
}

fn blast_lines(r: &Runner) -> Vec<(bool, i32, i32, i32, u32)> {
    r.server.party.calls.iter().filter_map(|c| if let PartyCall::BlastMessage { success, total, rank, roll, dc } = c { Some((*success, *total, *rank, *roll, *dc)) } else { None }).collect()
}

#[test]
fn a_mine_on_a_locked_door_blasts_its_lock_open() {
    // The Ebon Hawk's mine: traps.2da row 3 (TRAP_FRAGMENTATION_MINE_MINOR, G_I_TRAPKIT004).
    let Some((mut r, mut lenient, pc, door, kit)) = armed_door(Some(3)) else { return };
    // (The mine button asks the area first: one mine of the party's is below the cap of 15.)
    assert_eq!(r.player_can_set_mines(pc), Some(true));
    let hp = r.creature_of(pc).unwrap().data.object.current_hp;
    assert!(r.server.party.items.iter().find(|i| i.object.id.0 == kit).is_none_or(|i| i.stack_size >= 1), "the kit is a stack or gone");
    let trigger = r.server.state(door).unwrap().trap_trigger;
    assert!(trigger != 0 && r.thing(trigger).is_some(), "the mine's trigger lies on the door");
    assert_eq!(door_state(&r, door).0, 1, "still locked");
    assert!(blast_lines(&r).is_empty() || door_state(&r, door).2 == 0, "nothing has gone off yet, or the door has not opened");
    run_ms(&mut r, &mut lenient, 4500);

    let lines = blast_lines(&r);
    assert_eq!(lines.len(), 1, "one blast attempt: {lines:?}");
    let (success, total, rank, strength, dc) = lines[0];
    let want_strength = tsl_actions::mines::severity(3);
    assert_eq!((strength, dc), (want_strength, 1), "the mine's strength and the lock's DC (OpenLockDC 1, normal difficulty)");
    assert_eq!(total, 20 + rank / 2 + want_strength, "the attempt is 20 + rank/2 + strength");
    assert!(success, "{total} against 1");
    let (locked, trap, open) = door_state(&r, door);
    assert_eq!((locked, trap), (0, 0), "unlocked, and the trap is spent");
    assert_ne!(open, 0, "the door is open");
    assert_eq!(r.creature_of(pc).unwrap().data.object.current_hp, hp, "the blast deals no damage to the player 2 m away");
    let mines = r.server.state(r.server.area.as_ref().unwrap().header.id.0).and_then(|s| s.mines.clone()).unwrap_or_default();
    assert!(!mines.contains(&door), "off the area's list of mines");
    assert!(r.thing(trigger).is_none(), "the mine's trigger is gone");
}

#[test]
fn the_blast_deletes_the_mine_s_trigger_with_its_fade_out_of_1() {
    let Some((mut r, mut lenient, _pc, door, _kit)) = armed_door(Some(3)) else { return };
    let trigger = r.server.state(door).unwrap().trap_trigger;
    let at = r.thing(trigger).unwrap().object().position();
    let _ = tsl_sim::presentation::take_trap_triggers_deleted(&mut r);
    run_ms(&mut r, &mut lenient, 4500);
    assert!(r.thing(trigger).is_none(), "the mine's trigger is gone");
    let deleted = tsl_sim::presentation::take_trap_triggers_deleted(&mut r);
    assert_eq!(deleted, [tsl_sim::presentation::TrapTriggerDeleted { trigger, mode: 1, trap_type: 3, position: at }], "one delete with SetFadeOutTime(1)");
    // Without client updates the fade is the object's own (SetFadeOutTime's branch when the player has no LUO).
    assert_eq!(r.server.state(trigger).map(|s| s.fade[2]), Some(1));
}

#[test]
fn a_trap_kit_used_in_an_area_that_takes_no_more_mines_queues_nothing() {
    let Some((mut r, _lenient)) = runner() else { return };
    let pc = tsl_sim::dialogue::player_creature(&r);
    let Some((kit, _)) = trap_kit(&r) else { return };
    let door = the_engine_door(&mut r, pc, 0).expect("a door");
    // Fifteen mines of the party's in the area.
    let area = r.server.area.as_ref().unwrap().header.id.0;
    let mut made = Vec::new();
    for i in 0..15u32 {
        let id = 0x7000_0000 + i;
        let mut t = tsl_world::trigger::Trigger::new(ObjectId(id));
        t.is_trap = 1;
        t.set_by_player_party = 1;
        r.server.area.as_mut().unwrap().objects.insert(ObjectId(id), Thing::Trigger(Box::new(t)));
        made.push(id);
    }
    r.server.state_mut(area).mines = Some(made);
    assert_eq!(r.player_can_set_mines(pc), Some(false));
    let at = r.server.area.as_ref().unwrap().get(ObjectId(door)).unwrap().object().position();
    r.clear_all_actions(pc, false);
    let out = r.handle_client_frame(1, pc, &use_item(kit, 0, 0, door, at));
    assert!(out.handled.is_ok(), "{out:?}");
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty(), "no set action: the area has 15 of the party's mines");
    assert!(
        out.sent.iter().any(|c| matches!(c, tsl_net::toserver::Call::Feedback { kind: 0x17, .. })),
        "the player is told the item can't be used (feedback 0x17): {:?}",
        out.sent
    );
}

#[test]
fn an_armed_door_opened_before_the_blast_sets_its_trap_off_instead() {
    let Some((mut r, mut lenient, pc, door, _kit)) = armed_door(Some(3)) else { return };
    r.log = Some(Vec::new());
    let hp = r.creature_of(pc).unwrap().data.object.current_hp;
    // A party member 10 m from the door (the frag mine's script reaches 3.3 m round it).
    let far = r.server.party.creatures.iter().copied().find(|&c| c != pc);
    let at = r.server.area.as_ref().unwrap().get(ObjectId(door)).unwrap().object().position();
    let far_hp = far.map(|c| {
        r.set_position(c, [at[0] - 10.0, at[1], at[2]]);
        (c, r.creature_of(c).unwrap().data.object.current_hp)
    });
    // The player opens the door at once: the trap goes off in the door's own script
    // (OnTrapTriggered: k_trp_generic), the door stays locked, and the blast attempt later finds the trap spent.
    r.clear_all_actions(pc, false);
    r.queue_mut(pc).add(tsl_nwscript::commands::actions::kind::OPEN_DOOR, 0xffff, vec![tsl_sim::actions::Param::Object(door), tsl_sim::actions::Param::Int(0)]);
    run_ms(&mut r, &mut lenient, 6000);
    let ran = r.log.as_ref().unwrap().iter().filter(|l| l.contains("k_trp_generic")).count();
    assert_eq!(ran, 1, "the kit's trap script ran once, on the door");
    assert_eq!(r.stats.not_modelled.get("EffectDamage").copied().unwrap_or(0), 0, "{:?}", r.stats.not_modelled);
    // The door's SendFeedbackMessage(0x52, 0) ("You triggered a Mine!") reaches the player's client.
    assert!(r.server.party.calls.iter().any(|c| matches!(c, PartyCall::Feedback { creature, message: 0x52, .. } if *creature == pc)), "the trap's feedback message");
    let hurt = hp - r.creature_of(pc).unwrap().data.object.current_hp;
    assert!((1..=18).contains(&hurt), "the player 2 m from the door is hurt by the frag mine's Reflex-adjusted damage of 18 (half on a save): {hurt}");
    if let Some((c, before)) = far_hp {
        assert_eq!(r.creature_of(c).unwrap().data.object.current_hp, before, "a party member 10 m away is out of its reach");
    }
    let (locked, trap, _) = door_state(&r, door);
    assert_eq!((locked, trap), (1, 0), "still locked, the trap spent");
    assert!(blast_lines(&r).is_empty(), "no blast attempt: the trap was spent when the door was opened");
    let log = r.server.presentation.log.join("
");
    assert!(log.contains("a mine's blast attempt): its trap is already spent"), "the blast that finds nothing says so: {log}");
}

#[test]
fn a_set_action_that_cannot_run_says_why() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = tsl_sim::dialogue::player_creature(&r);
    // A set action for an item nobody has: failed, and the log names the game's test.
    r.clear_all_actions(pc, false);
    r.queue_mut(pc).add(mine_kind::SET as u32, 0xffff, vec![tsl_sim::actions::Param::Object(0x7e00_0001), tsl_sim::actions::Param::Object(0x7f00_0000), tsl_sim::actions::Param::Float(1.0), tsl_sim::actions::Param::Float(2.0), tsl_sim::actions::Param::Float(3.0)]);
    run_ms(&mut r, &mut lenient, 500);
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty(), "the failed action is gone");
    let log = r.server.presentation.log.join("\n");
    assert!(log.contains("AIActionSetMine: the mine item is not there"), "{log}");
}

/// A locked door the player's creature is sent to open: its OnFailToOpen event
/// sends SendFeedbackMessage(0xd, the door's id) to the player's client, which the viewer's AddFeedbackMessage turns
/// into the door's locked sound and its "Locked" text (before this the event was left unmodelled and nothing reached the
/// client: "CSWSDoor's Feedback" in the run's sim gaps). The first door (by id) the creature walks to and fails to open
/// within 20 s, as the mine tests take theirs (a door behind a wall of the test save's area is not reached).
#[test]
fn a_locked_door_the_player_opens_names_itself_to_the_client() {
    for nth in 0..12 {
        let Some((mut r, mut lenient)) = runner() else { return };
        let pc = tsl_sim::dialogue::player_creature(&r);
        let Some(door) = the_engine_door(&mut r, pc, nth) else { break };
        let sent = |r: &Runner| r.server.party.calls.contains(&PartyCall::ObjectFeedback { creature: pc, message: 0xd, object: Some(door) });
        assert!(!sent(&r), "none yet");
        r.engine_call("ActionOpenDoor", &[Value::Object(door)], pc);
        for _ in 0..(20 * 30) {
            if sent(&r) {
                break;
            }
            r.frame(33_333, &mut lenient);
        }
        if sent(&r) {
            assert_eq!(door_state(&r, door).0, 1, "the door is still locked");
            return;
        }
    }
    panic!("no door of the area, locked and opened by the player's creature, named itself to the client (SendFeedbackMessage 0xd)");
}
