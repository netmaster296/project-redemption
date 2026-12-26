use crate::fake::*;
use crate::members::*;
use crate::table::*;
use crate::*;

/// The 201TEL shape: the player (1) at (5, 6, 0) facing +y in area 0x10, Atton (10) and Mira (20)
/// members with their creatures, two items (0x50, 0x51) in the party's repository.
fn switching() -> Fake {
    let mut f = Fake::new();
    for (npc, id) in [(0, 10), (7, 20)] {
        set_dword(&mut f, element(at::AVAILABLE, npc), 1);
        f.add(id, Creature { tag: format!("npc{npc}").into_bytes(), hp: 8, puppet: -1, client: true, level: 3, xp: 3000, ..Creature::default() });
        add_npc_to_party(&mut f, npc, id).unwrap();
    }
    f.cm(1).position = [5.0, 6.0, 0.0];
    f.cm(1).orientation = [0.0, 1.0, 0.0];
    f.cm(1).area = Some(0x10);
    f.cm(20).position = [9.0, 9.0, 0.0];
    f.party_items = vec![0x50, 0x51];
    f.steps.clear();
    f.calls.clear();
    f
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

#[test]
fn switching_to_what_is_played_already_or_to_no_one_changes_nothing() {
    let mut f = switching();
    assert_eq!(switch::switch_player_character(&mut f, -1), Ok(1), "-1 while the player plays its own");
    assert_eq!(switch::switch_player_character(&mut f, 3), Ok(0), "an NPC that isn't available");
    assert_eq!(switch::switch_player_character(&mut f, 12), Ok(0), "past the NPCs");
    set_dword(&mut f, at::CONTROLLED, 7);
    f.steps.clear();
    assert_eq!(switch::switch_player_character(&mut f, 7), Ok(1), "the NPC played already");
    assert!(f.steps.is_empty() && f.calls.is_empty(), "{:?}", f.steps);
}

/// The player to Mira when her creature exists and she has left the party (the party select
/// screen's order): GAMEINPROGRESS:PC written, Mira's creature stays where it is (no placing),
/// the player's creature fades and goes, then the common end; Atton, the one member left, is
/// removed and deleted.
#[test]
fn the_player_switches_to_an_npc_whose_creature_stands_in_the_area() {
    let mut f = switching();
    assert_eq!(remove_npc_from_party(&mut f, 7), Ok(1));
    f.calls.clear();
    assert_eq!(switch::switch_player_character(&mut f, 7), Ok(1));
    assert_eq!(
        strs(&f.calls),
        [
            "save_pc_file 1",
            "fade 1",
            "delete 1",
            "clear_client_party",
            "set_in_party 20 1",
            "is_pc 20 1",
            "controlled 20 1",
            "possessor 80 20",
            "possessor 81 20",
            "first_player 20",
            "game_object 20",
            "remove_effects 10",
            "save_npc 0",
            "fade 10",
            "delete 10",
        ]
    );
    assert_eq!((int(&f, at::CONTROLLED), int(&f, at::LEADER), member_count(&f)), (7, -1, 0));
    assert_eq!(f.c(20).position, [9.0, 9.0, 0.0], "an existing creature isn't moved");
    assert_eq!((npc_object(&f, 0), npc_object(&f, 7)), (INVALID, 20));
    assert_eq!(f.pc_file.as_ref().map(|c| c.tag.clone()), Some(b"pc".to_vec()), "the player written as GAMEINPROGRESS:PC");
}

/// Mira still a member when the switch comes (a script's call): Mira is unlinked from MEMBERS
/// WITHOUT deleting her newly controlled PC creature, while other members (Atton) are removed
/// and deleted cleanly.
#[test]
fn a_target_still_in_the_party_is_unlinked_without_deleting_new_pc() {
    let mut f = switching();
    assert_eq!(switch::switch_player_character(&mut f, 7), Ok(1));
    let tail: Vec<&str> = strs(&f.calls).into_iter().rev().take(4).rev().collect();
    assert_eq!(tail, ["remove_effects 10", "save_npc 0", "fade 10", "delete 10"], "only non-target member removed");
    assert_eq!((int(&f, at::CONTROLLED), npc_object(&f, 7), member_count(&f)), (7, 20, 0));
    assert!(f.creature_exists(20), "newly controlled PC creature must stay alive");
    assert!(!f.creature_exists(10), "former companion removed");
}

/// The player to an NPC with no creature: GetNPCObject makes it from AVAILNPC (GAMEINPROGRESS:
/// added and removed round the load, AI level 3), and it takes the player's place and facing
/// through.
#[test]
fn an_npc_without_a_creature_is_made_and_takes_the_players_place() {
    let mut f = switching();
    f.npc_files.insert(2, Creature { tag: b"npc2".to_vec(), hp: 5, puppet: -1, ..Creature::default() });
    set_dword(&mut f, element(at::AVAILABLE, 2), 1);
    assert_eq!(switch::switch_player_character(&mut f, 2), Ok(1));
    let made = 101;
    let head: Vec<String> = ["save_pc_file 1", "gip true", "gip false", "ai 101 3", "fade 1", "delete 1", "clear_client_party", "set_in_party 101 1", "is_pc 101 1", "controlled 101 1"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(f.calls[..10], head[..]);
    let placed = f.calls.iter().position(|c| c.starts_with("add_to_area_plain")).unwrap();
    assert_eq!(f.calls[placed], format!("add_to_area_plain {made} 0x10 [5.0, 6.0, 0.0]"));
    assert!(f.calls[placed - 1].starts_with("possessor") && f.calls[placed + 1] == "first_player 101");
    assert_eq!(f.c(made).orientation, [0.0, 1.0, 0.0], "the player's facing");
    assert_eq!((int(&f, at::CONTROLLED), npc_object(&f, 2), member_count(&f)), (2, made, 0));
}

/// Back to the player's own character from Mira: her creature loses IsPC and and is
/// written, a new creature is loaded from "PC" with GAMEINPROGRESS: added round the load, takes
/// her place, and her creature is removed.
#[test]
fn back_to_the_players_own_character() {
    let mut f = switching();
    remove_npc_from_party(&mut f, 7).unwrap();
    switch::switch_player_character(&mut f, 7).unwrap();
    f.cm(20).area = Some(0x10);
    f.cm(20).position = [7.0, 8.0, 0.0];
    f.calls.clear();
    assert_eq!(switch::switch_player_character(&mut f, -1), Ok(1));
    assert_eq!(
        strs(&f.calls),
        [
            "is_pc 20 0",
            "controlled 20 0",
            "save_npc 7",
            "new_creature 101",
            "gip true",
            "load_template 101 PC",
            "gip false",
            "fade 20",
            "delete 20",
            "clear_client_party",
            "set_in_party 101 1",
            "is_pc 101 1",
            "controlled 101 1",
            "possessor 80 101",
            "possessor 81 101",
            "add_to_area_plain 101 0x10 [7.0, 8.0, 0.0]",
            "first_player 101",
            "game_object 101",
        ]
    );
    assert_eq!((int(&f, at::CONTROLLED), npc_object(&f, 7), f.pc, f.player_object), (-1, INVALID, 101, 101));
    assert_eq!(f.c(101).tag, b"pc".to_vec(), "loaded from what was written");
}

/// The failures: a PC file that doesn't load deletes the new creature, balances GAMEINPROGRESS,
/// restores the current NPC's PC flags, and answers 0; a GAMEINPROGRESS:PC that can't be written
/// answers 0 before anything else.
#[test]
fn a_pc_that_fails_to_load_or_to_be_written_answers_0() {
    let mut f = switching();
    remove_npc_from_party(&mut f, 7).unwrap();
    switch::switch_player_character(&mut f, 7).unwrap();
    f.pc_file = None;
    f.calls.clear();
    let counted = dword(&f, at::GAME_IN_PROGRESS);
    assert_eq!(switch::switch_player_character(&mut f, -1), Ok(0));
    assert_eq!(
        strs(&f.calls),
        ["is_pc 20 0", "controlled 20 0", "save_npc 7", "new_creature 101", "gip true", "load_template 101 PC", "gip false", "delete 101", "is_pc 20 1", "controlled 20 1"]
    );
    assert_eq!(dword(&f, at::GAME_IN_PROGRESS), counted, "RemoveGameInProgress is balanced on failed load");
    assert_eq!(int(&f, at::CONTROLLED), 7, "still Mira");
    assert!(f.creature_exists(20), "old PC creature stays alive");

    let mut f = switching();
    remove_npc_from_party(&mut f, 7).unwrap();
    f.pc_write_fails = true;
    f.calls.clear();
    assert_eq!(switch::switch_player_character(&mut f, 7), Ok(0));
    assert_eq!(strs(&f.calls), ["save_pc_file 1"]);
}

/// From one NPC to another: the player's creature (GetPlayerCreatureId: the NPC played) loses
/// IsPC and and its NPC is written; the old NPC's creature goes through.
#[test]
fn from_one_npc_to_another() {
    let mut f = switching();
    remove_npc_from_party(&mut f, 7).unwrap();
    remove_npc_from_party(&mut f, 0).unwrap();
    switch::switch_player_character(&mut f, 7).unwrap();
    f.calls.clear();
    assert_eq!(switch::switch_player_character(&mut f, 0), Ok(1));
    assert_eq!(strs(&f.calls[..6]), ["is_pc 20 0", "controlled 20 0", "save_npc 7", "fade 20", "delete 20", "clear_client_party"]);
    assert_eq!((int(&f, at::CONTROLLED), npc_object(&f, 7), f.pc), (0, INVALID, 10));
}

/// What the game dereferences without a test: no creature for the first player's game object,
/// the played NPC's creature gone, the player's creature gone.
#[test]
fn the_switch_declines_what_the_game_would_crash_on() {
    let mut f = switching();
    f.player_object = 99;
    assert_eq!(switch::switch_player_character(&mut f, 7), Err(Left));
    let mut f = switching();
    set_dword(&mut f, at::CONTROLLED, 7);
    f.creatures.remove(&20);
    assert_eq!(switch::switch_player_character(&mut f, -1), Err(Left));
    let mut f = switching();
    set_dword(&mut f, at::CONTROLLED, 0);
    f.pc = 99;
    assert_eq!(switch::switch_player_character(&mut f, 7), Err(Left));
}

/// No repository: no item is touched.
#[test]
fn without_a_repository_no_item_changes_hands() {
    let mut f = switching();
    f.no_repository = true;
    remove_npc_from_party(&mut f, 7).unwrap();
    switch::switch_player_character(&mut f, 7).unwrap();
    assert!(!f.calls.iter().any(|c| c.starts_with("possessor")));
}

/// CreateParty's member loop calls through `World::spawn_member` (the standalone flow unless
/// a world makes the game's call): over the fake it is the standalone spawn, as before.
#[test]
fn create_party_spawns_through_the_callee_boundary() {
    let mut f = switching();
    f.npc_files.insert(0, f.c(10).clone());
    f.npc_files.insert(7, f.c(20).clone());
    f.creatures.remove(&10);
    f.creatures.remove(&20);
    clear_npc_objects(&mut f);
    f.calls.clear();
    create_party(&mut f).unwrap();
    let first = f.calls.iter().position(|c| c.starts_with("faction")).unwrap();
    assert_eq!(f.calls[first - 1], "ai 101 3", "GetNPCObject's creation, then the faction");
    assert_eq!((npc_object(&f, 0), npc_object(&f, 7)), (101, 102));
}

#[test]
fn failed_npc_load_does_not_delete_old_pc() {
    let mut f = switching();
    // NPC 4 is available, has no creature in the area, and has NO saved file -> load fails.
    set_dword(&mut f, element(at::AVAILABLE, 4), 1);
    f.calls.clear();
    assert_eq!(switch::switch_player_character(&mut f, 4), Ok(0));
    assert!(f.creature_exists(1), "old PC creature must survive failed switch");
    assert!(!f.calls.iter().any(|c| c == "delete 1"));
    assert_eq!(int(&f, at::CONTROLLED), -1);
}
