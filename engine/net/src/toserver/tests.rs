//! The handlers over a fake world: the recorded client frames, and the calls the frequent
//! messages make.

use super::fake::{AREA, Fake, PC};
use super::input::{ASSIST_ARGS, OPEN_DOOR, UNATTACKABLE_BOOLEAN, UNATTACKABLE_TAG, attack_args};
use super::inventory::RESUME_ARGS;
use super::*;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn run(world: &mut Fake, frame: &[u8]) -> Res<Handled> {
    handle(world, 1, frame)
}

#[test]
fn attack_queues_the_attack_and_sets_the_target() {
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("700602060000805c00")).unwrap();
    assert_eq!(h.ret, Some(1));
    assert_eq!(
        w.calls,
        vec![
            Call::AddAttackActions { creature: PC, target: 6, args: attack_args(0x5c) },
            Call::WriteAttackTarget554 { creature: PC, target: 6 },
        ]
    );
    assert_eq!(attack_args(0x5c), [0x5c, 1, 0, 0, 0, 0, 1, 0x2719, 0x5dc, 1, 0, 0, 4, 0]);
    let kinds: Vec<_> = h.reads.iter().map(|r| (r.kind, r.at, r.value)).collect();
    assert_eq!(kinds, vec![(ReadKind::Object, 0, 6), (ReadKind::Word, 4, 0x5c)]);
}

#[test]
fn the_party_joins_an_attack_unless_solo() {
    let frame = hex("700602060000805c00");
    let party = |solo: u32| {
        Fake::permissive()
            .with(Ask::PartyMember(PC), 1)
            .with(Ask::ClientPartyCount, 3)
            .with(Ask::ClientPartyMember(1), 0x20)
            .with(Ask::ClientPartyMember(2), 0x21)
            .with(Ask::AttemptedTarget(0x21), 6)
            .with(Ask::SoloMode, solo)
    };
    let mut w = party(0);
    run(&mut w, &frame).unwrap();
    assert_eq!(
        w.calls,
        vec![
            Call::AddAttackActions { creature: PC, target: 6, args: attack_args(0x5c) },
            Call::AddAttackActions { creature: 0x20, target: 6, args: ASSIST_ARGS },
            Call::WriteAttackTarget554 { creature: 0x20, target: 6 },
            Call::WriteAttackTarget554 { creature: PC, target: 6 },
        ]
    );
    // Co-op answers "solo" for a guest's attack (coop_orders.rs): only the attacker.
    let mut w = party(1);
    run(&mut w, &frame).unwrap();
    assert_eq!(w.calls.len(), 2);
}

#[test]
fn nihilus_cant_be_attacked_while_his_boolean_is_set() {
    let mut w = Fake::permissive().with(Ask::ModuleTagObject(UNATTACKABLE_TAG), 6).with(Ask::LocalBoolean(6, UNATTACKABLE_BOOLEAN), 1);
    let h = run(&mut w, &hex("700602060000805c00")).unwrap();
    assert_eq!(h.ret, Some(0));
    assert!(w.calls.is_empty());
}

#[test]
fn doors_open_and_close() {
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("7006030a0000802527")).unwrap();
    assert_eq!(h.ret, Some(1));
    assert_eq!(OPEN_DOOR, 0x2725);
    assert_eq!(w.calls, vec![Call::ActionManager { creature: PC, n: 2 }, Call::AddOpenDoorAction { object: PC, door: 0xa, flag: 0 }]);
    let mut w = Fake::permissive();
    run(&mut w, &hex("7006030a0000802627")).unwrap();
    assert_eq!(w.calls[1], Call::AddCloseDoorAction { object: PC, door: 0xa, flag: 0 });
}

#[test]
fn a_player_without_a_creature_gets_nothing_done() {
    let mut w = Fake::permissive().with(Ask::IsCreature(PC), 0);
    let h = run(&mut w, &hex("7006030a0000802527")).unwrap();
    assert_eq!(h.ret, Some(0));
    assert!(w.calls.is_empty());
    // set: the same.
    let mut w = Fake::permissive().with(Ask::Creature10f0(PC), 1);
    run(&mut w, &hex("7006030a0000802527")).unwrap();
    assert!(w.calls.is_empty());
}

#[test]
fn talking_queues_the_conversation() {
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("70060802000080")).unwrap();
    assert_eq!(h.ret, Some(1));
    let params = vec![Param::Object(2), Param::Str(Vec::new()), Param::Int(0), Param::Int(1), Param::Int(0), Param::Object(INVALID)];
    assert_eq!(
        w.calls,
        vec![
            Call::ActionManager { creature: PC, n: 8 },
            Call::SetAiLevel { object: PC, level: 1 },
            Call::AddAction { object: PC, kind: 0x18, group: 0xffff, params },
        ]
    );
}

#[test]
fn using_an_item_on_a_target() {
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("700609e802000000010000000001000000fdffffff00000000")).unwrap();
    assert_eq!(h.ret, Some(0));
    assert_eq!(
        w.calls,
        vec![
            Call::ActionManager { creature: PC, n: 1 },
            Call::UseItem { creature: PC, item: 0x2e8, property: 0, sub: 0, target: 0x7fff_fffd, location: [0; 3], area: AREA, flag: 1 },
        ]
    );
    // An item that can't be used: the feedback message.
    let mut w = Fake::permissive().returning("UseItem", 0);
    run(&mut w, &hex("700609e802000000010000000001000000fdffffff00000000")).unwrap();
    assert_eq!(w.calls.last(), Some(&Call::Feedback { creature: PC, kind: 0x17, ids: None }));
    // A location (the third BOOL): three floats.
    let mut w = Fake::permissive().with(Ask::InCombat(PC), 1);
    let frame = hex("70060912030000000100000000010000002a00008001000000e3dbf2c19ffabac1675b703f");
    run(&mut w, &frame).unwrap();
    let Call::UseItem { location, target, .. } = &w.calls[0] else { panic!("{:?}", w.calls) };
    assert_eq!(*target, 0x2a);
    assert_eq!(location.map(f32::from_bits), [f32::from_bits(0xc1f2_dbe3), f32::from_bits(0xc1ba_fa9f), f32::from_bits(0x3f70_5b67)]);
}

#[test]
fn casting_a_power_on_a_target() {
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("700612090000000000000121000080")).unwrap();
    assert_eq!(h.ret, Some(0));
    let args = [9, 0, 0, 0, 0, 0, 0, 0, 0x21, 1, 0, 1, 0, 0, 0, u32::MAX, 0xff, 0];
    assert_eq!(w.calls, vec![Call::ActionManager { creature: PC, n: 1 }, Call::AddCastSpellActions { creature: PC, args }]);
    // A party member while the party table's bit 1 is set: the area's event too.
    let mut w = Fake::permissive().with(Ask::PartyMember(PC), 1).with(Ask::PartyTable250, 1);
    run(&mut w, &hex("700612090000000000000121000080")).unwrap();
    assert_eq!(
        &w.calls[2..],
        &[
            Call::WritePartyTable24c { value: 1 },
            Call::AddEvent { caller: AREA, object: AREA, kind: 10, event: ScriptEvent { kind: 0xb, integers: vec![(0, 0xfa1)] } },
        ]
    );
    // A power the creature can't cast: nothing.
    let mut w = Fake::permissive().with(Ask::CanCast { creature: PC, spell: 9, a: 0, b: 0, c: 0 }, 0);
    run(&mut w, &hex("700612090000000000000121000080")).unwrap();
    assert!(w.calls.is_empty());
}

#[test]
fn use_and_unlock() {
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("70060b06040080")).unwrap().ret, Some(1));
    assert_eq!(w.calls, vec![Call::ActionManager { creature: PC, n: 2 }, Call::AddUseObjectAction { object: PC, target: 0x406 }]);
    let mut w = Fake::permissive().with(Ask::IsDoor(0x33), 1).with(Ask::DoorLocked(0x33), 1);
    assert_eq!(run(&mut w, &hex("70060c330000800000007f")).unwrap().ret, Some(1));
    assert_eq!(
        w.calls,
        vec![Call::ActionManager { creature: PC, n: 2 }, Call::AddUnlockObjectAction { object: PC, target: 0x33, item: INVALID, flag: 0 }]
    );
}

#[test]
fn a_skill_on_a_target() {
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("7006070100a7000080000000000000000000000000")).unwrap().ret, Some(0));
    assert_eq!(
        w.calls,
        vec![Call::UseSkill { creature: PC, skill: 1, sub: 0, target: 0xa7, location: [0; 3], area: AREA, item: INVALID, flag: 0 }]
    );
    // UseSkill reads the area's id untested.
    let mut w = Fake::permissive().with(Ask::Area(PC), NONE);
    assert!(matches!(run(&mut w, &hex("7006070100a7000080000000000000000000000000")), Err(Decline::Refused(_))));
}

#[test]
fn equip_and_unequip_on_the_screen_member_or_the_sender() {
    let item = || Fake::permissive().with(Ask::IsItem(0x38d), 1);
    let mut w = item();
    assert_eq!(run(&mut w, &hex("700c018d03008000040000")).unwrap().ret, Some(1));
    assert_eq!(
        w.calls,
        vec![
            Call::ClearAllActions { object: PC, flag: 1 },
            Call::RoundRemoveAllActions { creature: PC },
            Call::AddEquipItemActions { creature: PC, item: 0x38d, args: [0x400, 1, 1, 0, 1, 0, 0] },
        ]
    );
    // The host's equip screen shows party member 2: that creature, and the attack it was on.
    let mut w = item().with(Ask::EquipScreenMember, 2).with(Ask::PartyNpc(2), 0x30).with(Ask::RoundTarget(0x30), 9);
    run(&mut w, &hex("700c078d0300800000007f")).unwrap();
    assert_eq!(
        w.calls,
        vec![
            Call::ClearAllActions { object: 0x30, flag: 1 },
            Call::RoundRemoveAllActions { creature: 0x30 },
            Call::AddUnequipActions { creature: 0x30, item: 0x38d, args: [INVALID, 1, 1, 0, 0, 0] },
            Call::AddAttackActions { creature: 0x30, target: 9, args: RESUME_ARGS },
        ]
    );
    // An item the slot doesn't take: the client is told.
    let mut w = item().with(Ask::BaseItemSlots(0x38d), 0x10);
    assert_eq!(run(&mut w, &hex("700c018d03008000040000")).unwrap().ret, Some(0));
    assert_eq!(w.calls, vec![Call::InventoryCancel { what: Cancel::Equip, player: 1, item: 0x38d, slot: 0x400 }]);
}

#[test]
fn the_small_handlers() {
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("70140304000000000000000001000000")).unwrap().ret, Some(1));
    assert_eq!(w.calls, vec![Call::ReplyDialog { object: 4, player: 1, link: 0, abort: 0, entry: 1, last: 0 }]);

    let mut w = Fake::permissive().with(Ask::Kind(0x406), 9);
    assert_eq!(run(&mut w, &hex("7019020604008001000000")).unwrap().ret, Some(1));
    assert_eq!(w.calls, vec![Call::PlaceableCloseInventory { placeable: 0x406, by: PC, flag: 1 }]);

    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("700e02")).unwrap().ret, Some(1));
    assert_eq!(w.calls, vec![Call::PartyList { player: 1, creature: Some(PC) }]);
    // A creature without a faction (co-op's blank creature): the game dereferences null.
    let mut w = Fake::permissive().with(Ask::FactionCount(PC), NONE);
    assert!(matches!(run(&mut w, &hex("700e02")), Err(Decline::Refused(_))));

    let mut w = Fake::permissive().with(Ask::ServerMode, 2).with(Ask::PlayerLoadState(1), 1).with(Ask::PauseState(2), 1);
    assert_eq!(run(&mut w, &hex("700403")).unwrap().ret, Some(1));
    assert_eq!(
        w.calls,
        vec![
            Call::WritePlayerLoadState { player: 1, value: 2 },
            Call::MovePlayerToArea { player: 1 },
            Call::PlayerListAdd { player: 1 },
            Call::PlayerListAll { player: 1 },
            Call::SendPauseState { kind: 2 },
        ]
    );

    let mut w = Fake::permissive();
    run(&mut w, &hex("700100")).unwrap();
    assert_eq!(w.calls, vec![Call::ServerStatus { player: 1 }]);
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("700d0101")).unwrap().ret, Some(1));
    assert_eq!(w.calls, vec![Call::InventoryGuiSetOpen { player: 1, open: 1 }]);
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("701c0a")).unwrap().ret, Some(1));
    assert_eq!(w.calls, vec![Call::JournalSend { player: 1 }]);
}

#[test]
fn unknown_players_and_other_frames() {
    let mut w = Fake::permissive().with(Ask::PlayerExists(1), 0);
    let h = run(&mut w, &hex("700602060000805c00")).unwrap();
    assert_eq!((h.ret, h.read), (Some(1), 0));
    // Not a player-to-server frame.
    let mut w = Fake::permissive();
    assert_eq!(run(&mut w, &hex("500602")).unwrap().ret, Some(0));
    assert!(matches!(run(&mut w, &hex("7006")), Err(Decline::Refused(_))));
    // An unknown major: 0, nothing read.
    assert_eq!(run(&mut w, &hex("7050010203")).unwrap(), Handled { ret: Some(0), read: 0, reads: vec![], major: 0x50, minor: 1 });
}

#[test]
fn short_messages_give_up_after_their_reads() {
    // 6/2 with the word missing: the object is read, the word overflows, nothing is done.
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("70060206000080")).unwrap();
    assert_eq!((h.ret, h.read), (Some(0), 6));
    assert!(w.calls.is_empty());
    // A byte too many: underflow, the same.
    let mut w = Fake::permissive();
    let h = run(&mut w, &hex("700602060000805c0000")).unwrap();
    assert_eq!((h.ret, h.read), (Some(0), 6));
    assert!(w.calls.is_empty());
}

#[test]
fn walk_to_waypoint_steps_in_a_fight() {
    // 6/1: (target, point, mode, BOOL, BOOL, byte, object).
    let mut frame = hex("700601");
    frame.extend(INVALID.to_le_bytes());
    for v in [1.0f32, 0.0, 0.0] {
        frame.extend(v.to_bits().to_le_bytes());
    }
    frame.push(1);
    frame.extend(0u32.to_le_bytes());
    frame.extend(0u32.to_le_bytes());
    frame.push(0);
    frame.extend(INVALID.to_le_bytes());
    // Not fighting: the move.
    let mut w = Fake::permissive().with(Ask::Path(PC, waypoint::path::FIRST_OBJECT), 0);
    assert_eq!(run(&mut w, &frame).unwrap().ret, Some(1));
    let names: Vec<_> = w.calls.iter().map(super::fake::name).collect();
    assert_eq!(names, ["PathResetAtEnd", "ComputeAiState", "SetCombatMode", "RoundReset", "ActionManager", "AddMoveToPointAction"]);
    // Fighting a foe straight ahead (the point 1 m on, the foe 2 m on): a forward step (2).
    let mut w = Fake::permissive()
        .with(Ask::AiState(PC), 2)
        .with(Ask::AiStateObject(PC), 0x44)
        .with(Ask::Position(0x44, 0), 2.0f32.to_bits())
        .with(Ask::Path(PC, waypoint::path::FIRST_OBJECT), 0);
    run(&mut w, &frame).unwrap();
    assert_eq!(w.calls.last(), Some(&Call::DoCombatStep { creature: PC, kind: 2, ms: 500, target: 0x44 }));
}

#[test]
fn normalize_and_dot_round_like_the_game() {
    assert_eq!(normalize([3.0, 4.0, 0.0]), [0.6, 0.8, 0.0]);
    assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    assert_eq!(dot([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), 32.0);
}
