//! The standalone functions over the fake world (fake.rs: creatures by id, the calls recorded).

use crate::death::{self, DOWN_TIME, HOSTILE_CHECK, LAST_TIME};
use crate::fake::*;
use crate::members::*;
use crate::table::*;
use crate::xp::*;
use crate::*;

/// A party of the player (1) and two available NPCs whose creatures exist (Atton 10, Mira 20).
fn party() -> Fake {
    let mut f = Fake::new();
    for (npc, id) in [(0, 10), (7, 20)] {
        set_dword(&mut f, element(at::AVAILABLE, npc), 1);
        f.add(id, Creature { tag: format!("npc{npc}").into_bytes(), hp: 8, puppet: -1, client: true, level: 3, xp: 3000, ..Creature::default() });
    }
    f
}

#[test]
fn availability_selectability_and_the_creature_lookups() {
    let mut f = party();
    assert_eq!((npc_available(&f, 0), npc_available(&f, 1), npc_available(&f, -1), npc_available(&f, 12)), (1, 0, 0, 0));
    assert_eq!(available_count(&f), 2);
    assert_eq!(selectable(&f, 1), 0xff, "an NPC that isn't available");
    set_selectable(&mut f, 0, 1);
    set_selectable(&mut f, 1, 1);
    assert_eq!((selectable(&f, 0), selectable(&f, 1)), (1, 0xff));
    set_npc_object(&mut f, 0, 10);
    set_npc_object(&mut f, 1, 11);
    assert_eq!((npc_object(&f, 0), npc_object(&f, 1)), (10, INVALID), "only an available NPC's slot is written");
    assert_eq!((npc_of(&f, 10), npc_of(&f, 20), npc_of(&f, INVALID)), (0, -1, -1));
    assert!(is_npc_creature(&f, 10) && !is_member_creature(&f, 10));
    assert!(remove_available(&mut f, 7));
    assert!(!remove_available(&mut f, 7));
    // The leader's setter: -1, then the NPC whose creature it is.
    set_leader(&mut f, 10);
    assert_eq!((int(&f, at::LEADER), is_leader(&f, 10), is_leader(&f, 1)), (0, true, false));
    set_leader(&mut f, 1);
    assert_eq!(int(&f, at::LEADER), -1);
    // Influence 0 unlocks achievement 37.
    set_influence(&mut f, 0, 0);
    set_influence(&mut f, 12, 0);
    assert_eq!(f.calls, ["achievement 37"]);
}

#[test]
fn members_join_and_leave_and_get_next_pc_reads_past_the_count() {
    let mut f = party();
    assert_eq!(add_npc_to_party(&mut f, 0, 10), Ok(1));
    assert_eq!(add_npc_to_party(&mut f, 0, 10), Ok(0), "already a member");
    assert_eq!(add_npc_to_party(&mut f, 1, 20), Ok(0), "not available");
    assert_eq!(add_npc_to_party(&mut f, 7, 10), Ok(0), "the creature is Atton's");
    assert_eq!(add_npc_to_party(&mut f, 7, 20), Ok(1));
    assert_eq!((member_count(&f), member(&f, 0), member(&f, 1), npc_object(&f, 7)), (2, 0, 7, 20));
    assert_eq!(add_npc_to_party(&mut f, 3, 30), Ok(0), "two at most");
    assert_eq!(f.c(10).party_member, 1);
    assert!(f.calls.starts_with(&["client_set_in_party 10 1".into(), "set_in_party 10 1".into(), "transfer 10".into(), "clothing 10".into(), "alignment 10".into()]));
    // GetNextPC walks the slots.
    set_dword(&mut f, at::NEXT_PC, 0);
    assert_eq!((next_pc(&mut f), next_pc(&mut f), next_pc(&mut f)), (10, 20, INVALID));
    // Atton leaves: Mira moves up; slot 1 keeps her number.
    f.calls.clear();
    assert_eq!(remove_npc_from_party(&mut f, 0), Ok(1));
    assert_eq!((member_count(&f), member(&f, 0), member(&f, 1)), (1, 7, 7));
    assert_eq!(f.calls, ["remove_effects 10", "save_npc 0"]);
    set_dword(&mut f, at::NEXT_PC, 0);
    assert_eq!((next_pc(&mut f), next_pc(&mut f)), (20, 20), "the slot past the count still answers");
    assert_eq!(remove_npc_from_party(&mut f, 0), Ok(0));
    // To base: a member's creature can't go; a former member's can.
    assert_eq!(remove_npc_object(&mut f, 7, 1), 0);
    f.future_leader = 10;
    assert_eq!(remove_npc_object(&mut f, 0, 1), 1);
    assert_eq!((npc_object(&f, 0), f.future_leader, f.creature_exists(10)), (INVALID, INVALID, false));
    assert_eq!(remove_npc_object(&mut f, 0, 1), 0, "nothing left");
}

#[test]
fn the_first_member_of_a_stealthed_player_puts_the_party_in_solo_mode() {
    let mut f = party();
    f.cm(1).stealth = 1;
    assert_eq!(add_npc_to_party(&mut f, 0, 10), Ok(1));
    assert_eq!(dword(&f, at::SOLO_MODE), 1);
    assert!(!f.calls.iter().any(|c| c.starts_with("stealth_off")), "solo mode on: no unstealthing");
    // The last member leaving turns it off without unstealthing (SetSoloMode(0, 0)).
    assert_eq!(remove_npc_from_party(&mut f, 0), Ok(1));
    assert_eq!(dword(&f, at::SOLO_MODE), 0);
    assert!(!f.calls.iter().any(|c| c.starts_with("stealth_off")));
    // SetSoloMode(0, 1) unstealths the player's creature and the members.
    add_npc_to_party(&mut f, 7, 20).unwrap();
    set_solo_mode(&mut f, 0, 1);
    assert!(f.calls.ends_with(&["stealth_off 1".into(), "stealth_off 20".into()]));
}

#[test]
fn get_npc_object_makes_a_creature_from_the_npc_file_and_raises_it() {
    let mut f = Fake::new();
    set_dword(&mut f, element(at::AVAILABLE, 3), 1);
    assert_eq!(get_npc_object(&mut f, 3, 0, 1), Ok(INVALID), "no creature, none made");
    assert_eq!(get_npc_object(&mut f, 3, 1, 1), Ok(INVALID), "no file");
    assert_eq!(int(&f, at::GAME_IN_PROGRESS), 1, "the failed load leaves the count up, as the game does");
    set_dword(&mut f, at::GAME_IN_PROGRESS, 0);
    f.npc_files.insert(3, Creature { hp: 0, puppet: -1, ..Creature::default() });
    f.calls.clear();
    let id = get_npc_object(&mut f, 3, 1, 1).unwrap();
    assert_eq!((id, npc_object(&f, 3), int(&f, at::GAME_IN_PROGRESS)), (101, 101, 0));
    assert_eq!(f.calls, ["gip true", "gip false", "raised 101", "resurrect 101", "ai 101 3"]);
    assert_eq!(get_npc_object(&mut f, 3, 1, 1), Ok(101), "found the second time");
}

#[test]
fn the_party_experience_with_the_feat_bonus_and_the_scales() {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    add_npc_to_party(&mut f, 7, 20).unwrap();
    f.cm(20).feats.push(FEAT_XP_BONUS);
    f.cm(20).level = 7;
    f.npc_2da.insert(0, 100);
    f.npc_2da.insert(7, 50);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.calls.clear();
    give_party_xp(&mut f, 101, 1).unwrap();
    // 101 + ceil(0.05 * 101 = 5.05) = 107; Mira's half: ceil(53.5) = 54.
    assert_eq!(int(&f, at::XP_POOL), 101);
    assert_eq!((f.c(10).xp, f.c(20).xp, f.c(1).xp), (3107, 3054, 107));
    assert!(f.calls.contains(&"feedback 1 0x8f Some(107)".to_string()));
    assert_eq!(f.globals.get(GLOBAL_PC_LEVEL), Some(&1), "the player-made character's reachable level");
    // A row that isn't there reads 0: no experience.
    f.npc_2da.remove(&0);
    give_party_xp(&mut f, 100, 0).unwrap();
    assert_eq!(f.c(10).xp, 3107);
}

#[test]
fn bao_durs_remote_gets_nothing_and_the_multiclass_penalty() {
    let mut f = party();
    f.cm(10).tag = b"REMOTE".to_vec();
    add_experience(&mut f, 10, 500).unwrap();
    assert_eq!(f.c(10).xp, 3000);
    // Two classes: the favoured one (the higher, the race having none) and the other, which is
    // the highest of the rest itself: no penalty.
    f.cm(20).classes = vec![(1, 5), (2, 3)];
    f.cm(20).favoured = 0xff;
    add_experience_stats(&mut f, 20, 1000).unwrap();
    assert_eq!(f.c(20).xp, 4000);
    // Three: the third is two or more below the second (the highest but the favoured): 20% off.
    f.cm(20).classes = vec![(1, 8), (2, 5), (3, 2)];
    add_experience_stats(&mut f, 20, 1000).unwrap();
    assert_eq!(f.c(20).xp, 4800);
    // The race's favoured class counts instead: class 2 is it, class 1 is the highest of the rest.
    f.cm(20).favoured = 2;
    add_experience_stats(&mut f, 20, 1000).unwrap();
    assert_eq!(f.c(20).xp, 5600);
}

#[test]
fn set_experience_refuses_less_and_tells_a_player_of_a_level_up() {
    let mut f = Fake::new();
    f.cm(1).xp = 500;
    set_experience(&mut f, 1, 400, 1).unwrap();
    assert_eq!(f.c(1).xp, 500, "can't reduce");
    set_experience(&mut f, 1, 1200, 1).unwrap();
    assert_eq!(f.c(1).xp, 1200);
    assert_eq!(f.calls, ["feedback 1 0xb None", "global 000_Level_Dlg_Fired 1", "script k_level_dlg"]);
    assert_eq!(f.globals.get(GLOBAL_LEVEL_DIALOG), Some(&1));
    f.calls.clear();
    set_experience(&mut f, 1, 1300, 1).unwrap();
    assert!(f.calls.is_empty(), "the line was crossed before; the dialog fired once");
}

#[test]
fn spawn_npc_places_the_creature_and_catches_it_up_with_the_pool() {
    let mut f = party();
    set_dword(&mut f, at::XP_POOL, 10_000);
    f.npc_2da.insert(0, 80);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.cm(10).position = [3.0, 4.0, 0.0];
    let id = spawn_npc(&mut f, 0, 0, [0.0; 3], [0.0; 3], 1).unwrap();
    assert_eq!(id, INVALID, "NPC 0's creature isn't in the table: GetNPCObject makes one from the file, which there isn't");
    set_dword(&mut f, element(at::NPC_OBJECTS, 0), 10);
    f.cm(10).joining_xp = 1000;
    let id = spawn_npc(&mut f, 0, 0, [0.0; 3], [0.0; 3], 1).unwrap();
    assert_eq!(id, 10);
    assert_eq!(f.c(10).position, [3.5, 4.0, 0.0], "the safe location from where it stood");
    // have = 3000 - 1000 = 2000 < 10000 * 0.8: it gets 10000 - ftol(2000 / 80 * 100) = 7500,
    // scaled by its 80%: 6000.
    assert_eq!(f.c(10).xp, 9000);
    // A point outside every room falls back to the player's safe position (never (0, 0, 0)).
    f.cm(1).position = [10.0, 20.0, 0.0];
    f.cm(10).position = [-3.0, 4.0, 0.0];
    spawn_npc(&mut f, 0, 0, [0.0; 3], [0.0; 3], 1).unwrap();
    assert_eq!(f.c(10).position, [10.5, 20.0, 0.0]);
}

#[test]
fn add_available_npc_by_template_sets_the_experience_against_the_pool() {
    let mut f = Fake::new();
    set_dword(&mut f, at::XP_POOL, 5000);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    // Level 4: the levels are worth 0 + 1000 + 2000 + 3000 = 6000 > 5000: AddExperience(1000).
    assert_eq!(add_available_npc_by_template(&mut f, 4, b"p_bao"), Ok(1));
    assert_eq!(npc_available(&f, 4), 1);
    assert_eq!(f.npc_files[&4].xp, 1000);
    assert!(!f.creature_exists(101), "the template's creature is deleted after");
    assert_eq!(add_available_npc_by_template(&mut f, 4, b"p_bao"), Ok(0), "available already");
}

#[test]
fn create_party_makes_the_members_once() {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    add_npc_to_party(&mut f, 7, 20).unwrap();
    // A module change: the creatures are gone, their files stay.
    f.npc_files.insert(0, f.c(10).clone());
    f.npc_files.insert(7, f.c(20).clone());
    f.creatures.remove(&10);
    f.creatures.remove(&20);
    clear_npc_objects(&mut f);
    f.calls.clear();
    create_party(&mut f).unwrap();
    assert_eq!((npc_object(&f, 0), npc_object(&f, 7)), (101, 102), "made in table order");
    assert_eq!(dword(&f, at::CREATED), 1);
    let kinds: Vec<&str> = f.calls.iter().map(|c| c.split(' ').next().unwrap()).collect();
    assert_eq!(kinds.iter().filter(|k| **k == "set_in_party").count(), 2);
    assert!(f.calls.iter().position(|c| c == "inventory") < f.calls.iter().position(|c| c == "transfer 1"));
    f.calls.clear();
    create_party(&mut f).unwrap();
    assert!(f.calls.is_empty(), "once per module");
}

#[test]
fn plot_experience_rounds_up_and_notifies() {
    let mut f = Fake::new();
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.plot_2da.insert(b"quest".to_vec(), 33);
    plot_xp(&mut f, Row::Label(b"quest"), 50).unwrap();
    // 33 * 50 / 100 = 16.5 -> 17.
    assert_eq!((int(&f, at::XP_POOL), f.c(1).xp), (17, 17));
    assert!(f.calls.ends_with(&["notice 2 17".to_string()]));
}

#[test]
fn temp_death_game_over_and_getting_up() {
    let mut f = party();
    f.party = vec![Character::Server(1), Character::Server(10)];
    f.follow = vec![[0.0; 3], [50.0, 0.0, 0.0]];
    f.cm(10).party_member = 1;
    f.cm(1).hp = 0;
    f.cm(10).hp = 0;
    f.now = 100;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(out.all_down && out.game_over);
    // One down: the clocks run while no hostile sees the party.
    f.cm(1).hp = 5;
    f.cm(1).area = Some(0x10);
    f.cm(10).position = [100.0, 0.0, 0.0];
    f.calls.clear();
    for t in [1200, 2300, 3400, 4500, 5600, 6700] {
        f.now = t;
        death::temp_death_update(&mut f).unwrap();
    }
    assert_eq!(f.clocks[LAST_TIME], 6700);
    assert!(f.calls.contains(&"resurrect 10".to_string()));
    assert_eq!(f.c(10).position, [50.0, 0.25, 0.0], "raised in place, then too far from the leader: brought to its follow spot");
    assert_eq!(f.calls.iter().filter(|c| *c == "resurrect 10").count(), 1, "once: up after 5.6 s, the clock left as it was");
    assert_eq!(f.clocks[DOWN_TIME], 0, "the next frame has no one down");
    // A hostile that sees a party member stops the clock.
    f.cm(10).hp = 0;
    f.clocks = [6700, 0, 0];
    f.cm(10).area = Some(0x10);
    f.add(50, Creature { reputation: 5, sees_party: true, ..Creature::default() });
    f.area_objects = vec![1, 50];
    for t in [7800, 8900] {
        f.now = t;
        death::temp_death_update(&mut f).unwrap();
    }
    assert_eq!((f.clocks[HOSTILE_CHECK], f.clocks[DOWN_TIME]), (0, 0), "the area of the last creature the loop saw (Atton's) is searched");
}

#[test]
fn dialogue_plot_xp_row_0_at_100_percent_makes_the_games_three_calls_in_order() {
    let mut f = tel_plot_xp();
    plot_xp(&mut f, Row::Index(TEL_PLOT_ROW), TEL_PLOT_PERCENT).unwrap();
    assert_eq!(f.calls, TEL_PLOT_XP_EFFECTS);
    assert_eq!(int(&f, at::XP_POOL), 1000);
    assert_eq!((f.c(10).xp, f.c(20).xp, f.c(1).xp), (4000, 4000, 28_000));
    // The first player not found (a game object that is no creature): the player's G_PC_LEVEL
    // and the feedback are skipped, the notice alone is left (the live session's "rust 1").
    let mut f = tel_plot_xp();
    f.player_object = 0x2000_0000;
    plot_xp(&mut f, Row::Index(TEL_PLOT_ROW), TEL_PLOT_PERCENT).unwrap();
    assert_eq!(f.calls, ["notice 2 1000"]);
}


#[test]
fn plot_experience_writes_and_calls_in_the_games_order() {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    add_npc_to_party(&mut f, 7, 20).unwrap();
    // Mira holds the feat at level 7: 5% (0.05f). Atton's npc.2da row scales by 110%.
    f.cm(20).feats.push(FEAT_XP_BONUS);
    f.cm(20).level = 7;
    f.npc_2da.insert(0, 110);
    f.npc_2da.insert(7, 100);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.plot_rows.insert(5, 100);
    // The player crosses level 2's line (1000); the level-up dialog has fired before.
    f.cm(1).xp = 950;
    f.globals.insert(GLOBAL_LEVEL_DIALOG.to_string(), 1);
    f.steps.clear();
    f.calls.clear();
    plot_xp(&mut f, Row::Index(5), 100).unwrap();
    // 100 + bonus(0.05f, 100) = 105: 0.05f * 100 = 5.0000000745 rounds to the float 5.0 before
    // the ceil (6 without the store). Atton: 105 * 1.1f = 115.5000025 -> 115.5f -> 116.
    assert_eq!(
        f.steps,
        [
            "table = 100",
            "xp 10 = 3116",
            "xp 20 = 3105",
            "xp 1 = 1055",
            "feedback 1 0xb None",
            "global G_PC_LEVEL 2",
            "feedback 1 0x8f Some(105)",
            "notice 2 100",
        ]
    );
    // The dialog not fired yet: its guard set and k_level_dlg run between the experience and
    // G_PC_LEVEL.
    let mut f = party();
    f.cm(1).xp = 950;
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.plot_rows.insert(5, 100);
    f.steps.clear();
    plot_xp(&mut f, Row::Index(5), 100).unwrap();
    assert_eq!(
        f.steps,
        [
            "table = 100",
            "xp 1 = 1050",
            "feedback 1 0xb None",
            "global 000_Level_Dlg_Fired 1",
            "script k_level_dlg",
            "global G_PC_LEVEL 2",
            "feedback 1 0x8f Some(100)",
            "notice 2 100",
        ]
    );
}

/// The automatic level up comes right after the member's AddExperience, before the next
/// member; the runtime declines it (its `auto_level_up` is Left).
#[test]
fn the_automatic_level_up_follows_each_members_experience() {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    add_npc_to_party(&mut f, 7, 20).unwrap();
    f.npc_2da.insert(0, 100);
    f.npc_2da.insert(7, 100);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.auto_level = true;
    f.steps.clear();
    give_party_xp(&mut f, 100, 0).unwrap();
    // Both members cross 3000 (level 3's line): CanLevelUp holds for each.
    assert_eq!(f.steps, ["table = 100", "xp 10 = 3100", "auto_level 10", "xp 20 = 3100", "auto_level 20", "xp 1 = 100", "global G_PC_LEVEL 1"]);
}

/// A level taken from the stats' list is the game's: the standalone flow gives up (Left)
/// so the runtime leaves the whole call to the game.
#[test]
fn a_level_taken_from_the_list_gives_up() {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    f.npc_2da.insert(0, 100);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.plot_rows.insert(5, 100);
    f.cm(10).pending_levels = 1;
    assert_eq!(plot_xp(&mut f, Row::Index(5), 100), Err(Left));
    // Without a level waiting, the line crossed takes nothing: the call completes.
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    f.npc_2da.insert(0, 100);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    f.plot_rows.insert(5, 100);
    assert_eq!(plot_xp(&mut f, Row::Index(5), 100), Ok(()));
}

/// The rounding helpers at the values where the game's float stores decide the answer (the x87
/// itself checks them over sweeps: tests/x87.rs).
#[test]
fn the_float_stores_and_the_ceil_are_the_games() {
    assert_eq!(bonus(bonus_share(13), 100), 7, "0.07f * 100 = 7.0000000298 is the float 7.0: no ceil to 8");
    assert_eq!(bonus(bonus_share(7), 100), 5);
    assert_eq!(bonus(bonus_share(1), 100), 3, "0.03f * 100 = 2.9999999329 is the float 3.0");
    assert_eq!(bonus(bonus_share(1), 101), 4, "3.0299999 rounds up");
    assert_eq!(bonus(0.0, 100), 0);
    assert_eq!(plot_amount(33, 50), 17, "16.5 rounds up");
    assert_eq!(plot_amount(1_677_721_601, 1), 16_777_216, "16777216.01 is the float 16777216.0");
    assert_eq!(plot_amount(-150, 1), -1, "ceil(-1.5)");
    assert_eq!(scaled_xp(1000, scale_by(1.0, 110)), 1100, "1100.0000238 is the float 1100.0");
    assert_eq!(scaled_xp(105, scale_by(1.0, 110)), 116);
    assert_eq!(scale_by(1.0, 110).to_bits(), 1.1f32.to_bits());
    assert_eq!(multiclass_xp(1000, 1.0), 800);
    assert_eq!(multiclass_xp(1000, 2.0), 600);
    assert_eq!(multiclass_xp(7, 1.0), 5, "5.6 truncated");
    assert_eq!(multiclass_xp(10, 3.0), 3, "0.2 * 3 = 0.6000000000000001, so 10 * 0.3999999999999999 truncates to 3");
    assert_eq!(multiclass_xp(10, 5.0), 0);
    // _ftol2's SSE2 path: out of range is 0x80000000.
    assert_eq!(plot_amount(i32::MAX, 1), 21_474_836, "21474836.47 is the float 21474836.0 (floats are 2 apart there)");
    assert_eq!(ftol(3.0e9), i32::MIN);
}

/// Three available NPCs (Atton 10, Mira 20, Bao-Dur 30) and two puppets' creatures, with the
/// game's table reset applied to.
fn three(layout: i32) -> Fake {
    let mut f = party();
    f.layout = layout;
    set_dword(&mut f, element(at::AVAILABLE, 3), 1);
    f.add(30, Creature { tag: b"npc3".to_vec(), hp: 8, puppet: -1, client: true, level: 3, xp: 3000, ..Creature::default() });
    for p in 0..2 {
        set_dword(&mut f, element(at::PUPPET_AVAILABLE, p), 1);
        f.add(40 + p as u32, Creature { tag: format!("pup{p}").into_bytes(), hp: 8, puppet: -1, client: true, ..Creature::default() });
    }
    for i in 0..3 {
        set_dword(&mut f, element(at::PUPPETS, i), u32::MAX);
    }
    f
}

#[test]
fn the_game_layout_refuses_a_third_member_and_keeps_the_puppets_at_0x10() {
    let mut f = three(0);
    assert_eq!((max_members(&f), puppets_at(&f)), (2, 0x10));
    assert_eq!((add_npc_to_party(&mut f, 0, 10), add_npc_to_party(&mut f, 7, 20), add_npc_to_party(&mut f, 3, 30)), (Ok(1), Ok(1), Ok(0)));
    assert_eq!(member_count(&f), 2);
    assert_eq!(add_puppet(&mut f, 0, 40), Ok(1));
    assert_eq!(int(&f, 0x10), 0, "the first puppet is the dword here");
    // The cap argument is ignored in the game's layout: a "cap" of 3 changes nothing.
    f.cap = 3;
    assert_eq!(add_npc_to_party(&mut f, 3, 30), Ok(0));
}

#[test]
fn the_three_member_layout_holds_a_third_member_at_0x10_and_the_puppets_at_0x14() {
    let mut f = three(3);
    assert_eq!((max_members(&f), puppets_at(&f)), (3, 0x14));
    assert_eq!((add_npc_to_party(&mut f, 0, 10), add_npc_to_party(&mut f, 7, 20), add_npc_to_party(&mut f, 3, 30)), (Ok(1), Ok(1), Ok(1)));
    assert_eq!((member_count(&f), member(&f, 0), member(&f, 1), member(&f, 2), int(&f, 0x10)), (3, 0, 7, 3, 3));
    assert_eq!(add_npc_to_party(&mut f, 4, 31), Ok(0), "a fourth is refused (no creature either)");
    set_dword(&mut f, element(at::AVAILABLE, 4), 1);
    f.add(31, Creature { puppet: -1, ..Creature::default() });
    assert_eq!(add_npc_to_party(&mut f, 4, 31), Ok(0), "a fourth is refused");
    assert_eq!(member_count(&f), 3);
    assert_eq!((add_puppet(&mut f, 0, 40), add_puppet(&mut f, 1, 41)), (Ok(1), Ok(1)));
    assert_eq!((int(&f, 0x14), int(&f, 0x18), int(&f, 0x10)), (0, 1, 3));
    assert_eq!(add_puppet(&mut f, 2, 42), Ok(0), "two puppets at most");
    assert!(is_puppet_member(&f, 1) && is_member(&f, 3) && is_member_creature(&f, 30));
    // GetNextPC walks all three, then ends.
    set_dword(&mut f, at::NEXT_PC, 0);
    assert_eq!((next_pc(&mut f), next_pc(&mut f), next_pc(&mut f), next_pc(&mut f)), (10, 20, 30, INVALID));
    // The puppet's owner: assigned to the third member.
    f.cm(30).puppet = 1;
    assert_eq!(puppet_owner(&mut f, 1), Ok(Some(30)));
    assert_eq!(puppet_owner(&mut f, 0), Ok(None));
    // The middle member leaves: the third moves up to slot 1, the puppets stay where they are.
    assert_eq!(remove_npc_from_party(&mut f, 7), Ok(1));
    assert_eq!((member_count(&f), member(&f, 0), member(&f, 1), member(&f, 2)), (2, 0, 3, 3));
    assert_eq!((int(&f, 0x14), int(&f, 0x18), int(&f, at::PUPPET_COUNT)), (0, 1, 2));
    assert_eq!(remove_puppet(&mut f, 0), Ok(1));
    assert_eq!((int(&f, 0x14), int(&f, at::PUPPET_COUNT), int(&f, 0x10)), (1, 1, 3));
}

#[test]
fn a_closed_third_slot_refuses_at_two_and_a_table_that_holds_three() {
    let mut f = three(3);
    f.cap = 2;
    assert_eq!((add_npc_to_party(&mut f, 0, 10), add_npc_to_party(&mut f, 7, 20), add_npc_to_party(&mut f, 3, 30)), (Ok(1), Ok(1), Ok(0)), "shut: two");
    f.cap = 3;
    assert_eq!(add_npc_to_party(&mut f, 3, 30), Ok(1), "opened: three");
    f.cap = 2;
    set_dword(&mut f, element(at::AVAILABLE, 4), 1);
    f.add(31, Creature { puppet: -1, ..Creature::default() });
    assert_eq!(add_npc_to_party(&mut f, 4, 31), Ok(0), "shut again with three inside: a fourth is still refused (>=, not ==)");
    assert_eq!(member_count(&f), 3);
}

/// A guest's character (coop_party_rules): the host's client party lacks it, the server's table
/// keeps it. The game over comes only when it is down too; it gets up like the others.
#[test]
fn temp_death_counts_the_guests_characters() {
    let mut f = party();
    f.party = vec![Character::Server(1), Character::Server(10)];
    f.follow = vec![[0.0; 3], [0.0; 3]];
    f.add(20, Creature { party_member: 1, hp: 30, area: Some(0x10), ..Creature::default() });
    f.cm(10).party_member = 1;
    f.cm(1).hp = 0;
    f.cm(10).hp = 0;
    f.now = 100;
    // Without the rule the host's party alone is down: game over.
    assert!(death::temp_death_update(&mut f).unwrap().game_over);
    // With the guest standing there is none.
    f.guests = vec![20];
    f.calls.clear();
    f.now = 200;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(out.any_down && !out.all_down && !out.game_over);
    assert!(!f.calls.contains(&"game_over".to_string()));
    // The guest down as well: game over.
    f.cm(20).hp = 0;
    f.now = 300;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(out.all_down && out.game_over);
    // The host's party standing and only the guest down: no game over; it gets up after 5 s
    // with nobody hostile in sight, where it lies (not brought to the leader).
    f.cm(1).hp = 5;
    f.cm(10).hp = 5;
    f.cm(1).area = Some(0x10);
    f.cm(20).position = [100.0, 0.0, 0.0];
    f.calls.clear();
    f.clocks = [300, 0, 0];
    for t in [1400, 2500, 3600, 4700, 5800, 6900] {
        f.now = t;
        let out = death::temp_death_update(&mut f).unwrap();
        assert!(!out.game_over);
    }
    assert_eq!(f.calls.iter().filter(|c| *c == "resurrect 20").count(), 1);
    assert_eq!(f.c(20).position, [100.0, 0.25, 0.0]);
    // A guest id the server no longer has counts for nothing.
    f.guests = vec![99];
    f.cm(1).hp = 0;
    f.cm(10).hp = 0;
    f.now = 8000;
    assert!(death::temp_death_update(&mut f).unwrap().game_over);
}

/// A guest's creature that is also in the host's client party is visited once: it is not looked
/// at a second time as a guest (the fake restores hit points on resurrection, so the second
/// visit's effect shows only in the calls).
#[test]
fn a_guest_in_the_client_party_is_counted_once() {
    let mut f = party();
    f.party = vec![Character::Server(1), Character::Server(10)];
    f.follow = vec![[0.0; 3], [0.0; 3]];
    f.cm(1).party_member = 1;
    f.cm(10).party_member = 1;
    f.cm(1).hp = 5;
    f.cm(10).hp = 0;
    f.cm(1).area = Some(0x10);
    f.cm(10).area = Some(0x10);
    f.guests = vec![10];
    f.clocks = [0, 0, 0];
    for t in [100, 1200, 2300, 3400, 4500, 5600, 6700] {
        f.now = t;
        let out = death::temp_death_update(&mut f).unwrap();
        assert!(!out.game_over);
    }
    assert_eq!(f.calls.iter().filter(|c| *c == "resurrect 10").count(), 1);
    assert_eq!(f.calls.iter().filter(|c| *c == "raised 10").count(), 1);
    // All down, the same creature in both lists: still the game over of the two characters.
    f.cm(1).hp = 0;
    f.cm(10).hp = 0;
    f.now = 8000;
    assert!(death::temp_death_update(&mut f).unwrap().game_over);
}


use crate::position::{self, client};

/// The party of `party` as members, the player at (10, 20, 1) facing `facing`, the client party
/// with formation 0's offsets in slots 1 and 2.
fn placed(facing: Vec3) -> Fake {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap();
    add_npc_to_party(&mut f, 7, 20).unwrap();
    f.cm(1).position = [10.0, 20.0, 1.0];
    f.cm(1).orientation = facing;
    for (slot, o) in [(1, [1.5f32, -0.7, 0.0]), (2, [-1.5, 0.8, 0.0])] {
        for (i, c) in o.iter().enumerate() {
            f.client().words.insert(client::slot(slot, client::OFFSET) + 4 * i, c.to_bits());
        }
    }
    f.client().slots = [Some(1), Some(10), Some(20)];
    f.calls.clear();
    f
}

#[test]
fn position_party_places_the_members_round_the_leader_in_the_games_order() {
    let mut f = placed([0.0, 1.0, 0.0]);
    position::position_party(&mut f).unwrap();
    // Facing +y the offsets are the formation's own; the fake's safe location adds 1 to y.
    assert_eq!(f.c(10).position, [11.5, 19.3f32 + 0.25, 1.0]);
    assert_eq!(f.c(20).position, [8.5, 20.8f32 + 0.25, 1.0]);
    assert_eq!(f.c(10).orientation, [0.0, 1.0, 0.0], "the leader's orientation");
    // ResetAllFollowData runs twice (the first before the don't-position flag is read), and each
    // member's follow position takes the place.
    assert_eq!(f.calls.iter().filter(|c| c.starts_with("reset_points")).count(), 2);
    assert_eq!(f.client().words[&(0x80 + 0x88)], (11.5f32).to_bits());
    assert_eq!(f.client().words[&(0x80 + 2 * 0x88)], (8.5f32).to_bits());
    let order: Vec<&str> = f.calls.iter().map(|c| c.split(' ').next().unwrap()).collect();
    let first_safe = order.iter().position(|c| *c == "safe").unwrap();
    let first_set = order.iter().position(|c| *c == "set_position").unwrap();
    assert!(first_safe < first_set, "ComputeSafeLocation, then SetPosition: {order:?}");
    assert!(f.calls.contains(&"safe 10".to_string()), "the radius is 10 m");
}

#[test]
fn position_party_turns_the_offsets_by_the_leaders_yaw() {
    // Facing +x: yaw -90 degrees; the first follower is behind (-x) and to the right (-y).
    let mut f = placed([1.0, 0.0, 0.0]);
    position::position_party(&mut f).unwrap();
    let [x, y, _] = f.c(10).position;
    assert!((x - 9.3).abs() < 1e-4 && (y - 18.75).abs() < 1e-4, "{x} {y}");
}

#[test]
fn a_saved_game_only_resets_the_follow_data_once_and_clears_the_flag() {
    let mut f = placed([0.0, 1.0, 0.0]);
    set_dword(&mut f, at::DONT_POSITION, 1);
    let before = (f.c(10).position, f.c(20).position);
    position::position_party(&mut f).unwrap();
    assert_eq!((f.c(10).position, f.c(20).position), before, "no one moves");
    assert_eq!(f.calls.iter().filter(|c| c.starts_with("reset_points")).count(), 1);
    assert_eq!(dword(&f, at::DONT_POSITION), 0);
    assert!(!f.calls.iter().any(|c| c.starts_with("stealth_off")), "SetSoloMode is not reached");
}

#[test]
fn a_reset_moves_a_slot_character_that_fails_the_safe_test_to_within_5_m() {
    let mut f = placed([0.0, 1.0, 0.0]);
    f.client().unsafe_ids = vec![10];
    position::reset_all_follow_data(&mut f, [1.0, 2.0, 3.0], 0.0).unwrap();
    assert!(f.calls.contains(&"clear_walk 1".to_string()) && f.calls.contains(&"clear_walk 20".to_string()));
    assert!(f.calls.contains(&"safe_lined 10 5".to_string()));
    assert_eq!(f.calls.iter().filter(|c| c.starts_with("set_position")).count(), 1);
    // The slots: state -1, and the origin at the position, the index 0.
    assert_eq!(f.client().words[&client::slot(1, client::STATE)], u32::MAX);
    assert_eq!(f.client().words[&client::slot(2, client::ORIGIN)], 1.0f32.to_bits());
}

#[test]
fn position_party_declines_what_the_game_would_crash_on() {
    let mut f = placed([0.0, 1.0, 0.0]);
    f.creatures.remove(&1);
    f.pc = 1;
    assert_eq!(position::position_party(&mut f), Err(Left), "no player creature");
    let mut f = placed([0.0, 1.0, 0.0]);
    f.client().words.insert(client::slot(1, client::INDEX), 100);
    // The reset writes the index 0 again before it is read, so a stale index is harmless.
    assert!(position::position_party(&mut f).is_ok());
    assert_eq!(position::deg_to_rad(90.0).to_bits(), 0x3fc90fdb);
}

#[test]
fn the_rotation_keeps_the_quaternions_signed_zeros_and_skips_w_of_one() {
    assert_eq!(position::z_quaternion(0.0), [1.0, 0.0, 0.0, 0.0]);
    let q = position::z_quaternion(-1.0);
    assert!(q[1].is_sign_negative() && q[1] == 0.0, "vectorComponentMult: 0 * negative sine");
    assert_eq!(position::rotate([1.0, 0.0, 0.0, 0.0], [1.5, -0.7, 0.0]), [1.5, -0.7, 0.0]);
    assert_eq!(position::rotate([-1.0, 0.0, 0.0, 0.0], [1.5, -0.7, 0.0]), [1.5, -0.7, 0.0]);
}

#[test]
fn temp_death_sets_raised_before_resurrect_resets_clocks_handles_modal_pause_and_stale_slots() {
    let mut f = party();
    f.party = vec![Character::Server(1), Character::Server(10), Character::None];
    f.follow = vec![[0.0; 3], [0.0; 3], [0.0; 3]];
    f.cm(1).party_member = 1;
    f.cm(10).party_member = 1;
    f.cm(1).hp = 10;
    f.cm(10).hp = 0;
    f.cm(1).area = Some(0x10);
    f.cm(10).area = Some(0x10);
    // Modal pause must sync LAST_TIME so 10 seconds in menu does NOT leak into delta.
    f.now = 1000;
    f.clocks = [1000, 0, 0];
    f.modal = 1;
    f.now = 11_000;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(!out.ran && f.clocks[LAST_TIME] == 11_000 && f.clocks[DOWN_TIME] == 0);
    f.modal = 0;
    f.now = 11_500;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(out.ran && !out.got_up && f.clocks[DOWN_TIME] == 500);
    // Advance past 5000ms: must call set_raised BEFORE apply_resurrection, reset DOWN_TIME to 0 immediately,
    // and skip Character::None slot cleanly instead of Err(Left).
    f.calls.clear();
    f.now = 17_000;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(out.got_up);
    assert_eq!(f.clocks[DOWN_TIME], 0);
    assert_eq!(f.clocks[HOSTILE_CHECK], 0);
    let raised_pos = f.calls.iter().position(|c| c == "raised 10").expect("raised called");
    let res_pos = f.calls.iter().position(|c| c == "resurrect 10").expect("resurrect called");
    assert!(raised_pos < res_pos, "set_raised must run before apply_resurrection: {:?}", f.calls);
    // Empty/stale slots only -> never triggers false Game Over.
    f.party = vec![Character::None, Character::None];
    f.now = 18_000;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(!out.all_down && !out.game_over);
    // Real all-down returns immediately after game_over_now without running hostile check / down timer.
    f.party = vec![Character::Server(1)];
    f.cm(1).hp = 0;
    f.clocks = [18_000, 0, 0];
    f.now = 25_000;
    let out = death::temp_death_update(&mut f).unwrap();
    assert!(out.game_over && !out.got_up && f.clocks[DOWN_TIME] == 0);
}

#[test]
fn spawn_npc_zero_percent_xp_does_not_corrupt_to_two_billion() {
    let mut f = party();
    set_dword(&mut f, at::XP_POOL, 10_000);
    f.npc_2da.insert(0, 0); // PercentXP == 0 in custom/modded npc.2da
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    set_dword(&mut f, element(at::NPC_OBJECTS, 0), 10);
    f.cm(10).xp = 3000;
    f.cm(10).joining_xp = 1000;
    f.cm(10).position = [3.0, 4.0, 0.0];
    spawn_npc(&mut f, 0, 0, [0.0; 3], [0.0; 3], 1).unwrap();
    // With PercentXP == 0, add_experience scales by 0, and critically XP never overflows to 2.14B!
    assert!(f.c(10).xp < 100_000, "XP corrupted: {}", f.c(10).xp);
}

#[test]
fn give_party_xp_deduplicates_tab_controlled_companion_and_awards_exile() {
    let mut f = party();
    add_npc_to_party(&mut f, 0, 10).unwrap(); // Atton in MEMBERS
    f.npc_2da.insert(0, 100);
    f.npc_2da.insert(NPC_ROW_ALL, 100);
    // Simulate Tab-controlling Atton: first_player_object() returns Atton (10), while Exile (1) is in client party.
    f.player_object = 10;
    f.party = vec![Character::Server(10), Character::Server(1)];
    let before_atton = f.c(10).xp;
    let before_exile = f.c(1).xp;
    give_party_xp(&mut f, 500, 1).unwrap();
    assert_eq!(f.c(10).xp, before_atton + 500, "Tab-controlled companion gets 100% XP, not 200%");
    assert_eq!(f.c(1).xp, before_exile + 500, "Exile still receives 100% XP while companion leads");
}

#[test]
fn influence_lazy_initializes_minus_one_and_clamps_zero_to_hundred() {
    let mut f = Fake::new();
    set_dword(&mut f, element(at::INFLUENCE, 0), u32::MAX);
    assert_eq!(influence(&f, 0), 50);
    set_influence(&mut f, 0, 250);
    assert_eq!(influence(&f, 0), 100);
    f.calls.clear();
    set_influence(&mut f, 0, -40);
    assert_eq!(influence(&f, 0), 0);
    assert_eq!(f.calls, ["achievement 37"]);
}

#[test]
fn position_party_supports_four_slot_coop_without_declining() {
    let mut f = three(3);
    add_npc_to_party(&mut f, 0, 10).unwrap();
    add_npc_to_party(&mut f, 7, 20).unwrap();
    add_npc_to_party(&mut f, 3, 30).unwrap();
    f.cm(1).position = [10.0, 20.0, 1.0];
    f.cm(1).orientation = [0.0, 1.0, 0.0];
    assert_eq!(position::position_party(&mut f), Ok(()));
    assert_ne!(f.c(30).position, [0.0, 0.0, 0.0]);
}
