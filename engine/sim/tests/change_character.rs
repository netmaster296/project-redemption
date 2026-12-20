//! The client's change of character over the simulation (sa-control-follows-party; needs the install and
//! the 201TEL test save, skipped without them): CClientExoAppInternal::ChangeCharacter calls
//! CSWParty::SetLeader, which in the one-process exe makes the server's player play the new
//! first character (CSWSPlayer::SetGameObject), sets the table's leader and runs k_hen_leadchng on it
//! then ChangeCharacter resets the follow data at the new leader and takes its follow-leader action off
//! (RemoveAction(0x3d)). Nothing gives the old leader a follow action: AddCharacter gave every slot but the
//! first one, and SetLeader adds none.

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::actions::kind;
use tsl_nwscript::vm::Value;
use tsl_sim::party_world::{client_set_leader, drop_follow_action, reset_all_follow_data};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

fn telos() -> Option<Runner> {
    let var = |v: &str, d: &str| std::env::var_os(v).map(PathBuf::from).unwrap_or_else(|| d.into());
    let game = var("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = var("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn object(r: &mut Runner, name: &str) -> u32 {
    match r.engine_call(name, &[], INVALID) {
        Answer::Push(v) => match v.as_slice() {
            [Value::Object(o)] => *o,
            other => panic!("{name}: {other:?}"),
        },
        other => panic!("{name}: {other:?}"),
    }
}

fn follows(r: &Runner, id: u32) -> usize {
    r.server.state(id).map_or(0, |s| s.actions.nodes.iter().filter(|n| n.kind == kind::FOLLOW_LEADER).count())
}

/// Tab (ChangeCharacter(-2) from ChangeCharacterToNextLivingPartyMember): the second slot leads, the slots
/// turn once, the player plays it (GetFirstPC), the table's leader is its NPC number, k_hen_leadchng runs on
/// it; ChangeCharacter's RemoveAction(0x3d) takes its follow action off. The old leader gets none.
#[test]
fn tab_hands_control_to_the_next_character() {
    let Some(mut r) = telos() else { return };
    let slots = r.server.party.client_slots.clone();
    assert_eq!(slots.len(), 3, "the 201TEL party: {slots:x?}");
    let (player, second, third) = (slots[0], slots[1], slots[2]);
    assert_eq!(r.server.party.controlled_creature(), player);
    // The player holds the one the load's AddCharacter gave it until its next update (party.rs's load test).
    let player_follows = follows(&r, player);
    let second_follows = follows(&r, second);
    eprintln!("follow actions after the load: player {player_follows}, second {second_follows}, third {}", follows(&r, third));

    let set = client_set_leader(&mut r, -2).unwrap();
    assert_eq!((set.before, set.after), (player, second));
    assert_eq!(set.slots, [second, third, player], "the first slot goes to the end");
    assert_eq!(r.server.party.client_slots, [second, third, player]);
    assert_eq!(r.server.party.controlled_creature(), second, "CSWSPlayer::SetGameObject");
    assert_eq!(object(&mut r, "GetFirstPC"), second);
    assert_eq!(object(&mut r, "GetPartyLeader"), second);
    let npc = r.server.party.npcs[r.server.party.creatures.iter().position(|&c| c == second).unwrap()];
    assert_eq!(r.server.party.leader_npc(), npc, "the table's leader");
    assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, -1, "(the NPC the player plays in its place) is SwitchPlayerCharacter's alone");
    assert_eq!(set.scripts, [("k_hen_leadchng".to_string(), second)]);
    // The player's own creature stays the party's first (the table's), only the control moved.
    assert_eq!(r.server.party.creatures[0], player);

    let at = r.server.area.as_ref().unwrap().creature(tsl_world::ObjectId(second)).unwrap().data.object.position();
    reset_all_follow_data(&mut r, at, 0.0).unwrap();
    assert_eq!(drop_follow_action(&mut r, second), second_follows > 0, "the new leader's follow-leader action, when it had one");
    assert_eq!(follows(&r, second), 0);
    assert!(!drop_follow_action(&mut r, second), "none left");
    assert_eq!(follows(&r, player), player_follows, "SetLeader gives the old leader no follow action");

    // Tab again: the third, which holds AddCharacter's follow action, leads and loses it.
    assert!(follows(&r, third) > 0, "AddCharacter gave the third slot its follow action");
    let set = client_set_leader(&mut r, -2).unwrap();
    assert_eq!((set.after, r.server.party.controlled_creature()), (third, third));
    assert!(drop_follow_action(&mut r, third));
    assert_eq!(follows(&r, third), 0);
}

/// A party button's ChangeCharacter(slot) and SetLeader(-3): a slot number leads that slot; -3 the first slot
/// whose creature is a PC (stats IsPC): the player's own character again. The same first slot changes
/// nothing and runs no script; a code of 0 does nothing.
#[test]
fn a_slot_or_the_first_pc_leads() {
    let Some(mut r) = telos() else { return };
    let slots = r.server.party.client_slots.clone();
    let (player, second, third) = (slots[0], slots[1], slots[2]);
    let set = client_set_leader(&mut r, 2).unwrap();
    assert_eq!(set.after, third);
    assert_eq!(r.server.party.client_slots, [third, player, second], "two turns");
    assert_eq!(r.server.party.controlled_creature(), third);
    let set = client_set_leader(&mut r, -3).unwrap();
    assert_eq!(set.after, player, "the first PC");
    assert_eq!(r.server.party.controlled_creature(), player);
    assert_eq!(r.server.party.leader_npc(), -1);
    let set = client_set_leader(&mut r, 0).unwrap();
    assert_eq!((set.before, set.after, set.scripts.len()), (player, player, 0));
    let set = client_set_leader(&mut r, -3).unwrap();
    assert!(set.scripts.is_empty(), "the first slot did not change: no k_hen_leadchng");
    assert!(r.server.party.client_follow.image.is_none(), "no follow image is kept while the follow movement is off");
}

/// V: CSWPartyTable::SetSoloMode(!solo, 1) through the routine's lift.
#[test]
fn solo_mode_flips_in_the_party_table() {
    let Some(mut r) = telos() else { return };
    let solo = |r: &Runner| r.server.party.table.as_ref().unwrap().solo_mode;
    let before = solo(&r);
    r.engine_call("SetSoloMode", &[Value::Int(!before as i32)], INVALID);
    assert_eq!(solo(&r), !before);
    r.engine_call("SetSoloMode", &[Value::Int(before as i32)], INVALID);
    assert_eq!(solo(&r), before);
}

/// After Tab the character the player now controls is "the party's leader" for the subareas a move enters
/// (CSWSCreature::UpdateSubareasOnMoveTo asks the client party's index of the mover, not the party table's first
/// creature): it walking into 201TEL's linked door `urban` moves the game to 202TEL, and the player's own
/// character, no longer first, moves nothing.
#[test]
fn the_controlled_member_takes_the_transition() {
    let Some(mut r) = telos() else { return };
    let mut lenient = Lenient::new(&r.scripts.defs);
    let slots = r.server.party.client_slots.clone();
    let (player, second) = (slots[0], slots[1]);
    let urban = r.server.area.as_ref().unwrap().things().find(|t| matches!(t, tsl_sim::Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(b"urban"))).map(|t| t.object().id.0).expect("201TEL's door urban");
    let o = *r.server.area.as_ref().unwrap().door_outlines.get(&tsl_world::ObjectId(urban)).expect("the door's outline");
    let centre = [(o[0][0] + o[2][0]) / 2.0, (o[0][1] + o[2][1]) / 2.0, o[0][2]];
    let area = r.server.area_id();
    let pending = |r: &Runner| r.server.state(area).and_then(|s| s.handler_fields.get(&(0x2f8, 4)).copied()).unwrap_or(0);
    let at = |r: &Runner, id: u32| r.thing(id).map(|t| t.object().position()).unwrap();

    client_set_leader(&mut r, -2).unwrap();
    assert_eq!(r.server.party.controlled_creature(), second);
    // The player's own character, now the last slot, walks in: no event.
    let from = at(&r, player);
    r.update_subareas_on_move(player, from, centre, tsl_sim::subarea::Crossing::Walked, false);
    for _ in 0..20 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!((pending(&r), r.transitions.len()), (0, 0), "a character the player no longer controls moved the game");
    // The one it controls walks in: the transition's pending, then the module move.
    let from = at(&r, second);
    r.update_subareas_on_move(second, from, centre, tsl_sim::subarea::Crossing::Walked, false);
    r.frame(33_333, &mut lenient);
    assert_eq!(pending(&r), 1, "the area's transition pending");
    for _ in 0..20 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!(r.transitions, [tsl_sim::transition::Destination { module: "202tel".into(), tag: b"from_201tel".to_vec() }]);
}
