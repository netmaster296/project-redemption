use tsl_combat::combat_info::{CombatInfos, combat_information};
use tsl_combat::creature_field as cf;
use tsl_combat::state::{self, field};
use tsl_combat::{CreatureField, Fields, RoundActionData, RoundValue, Rounds};
use tsl_world::rules_view::{RulesServer, RulesView};
use tsl_world::tables::RuleTables;
use tsl_world::{Creature, ObjectId};

const INVALID: u32 = 0x7f00_0000;

/// The rules' tables from the 2DA texts given (none for the rest).
fn tables(files: &[(&str, &str)]) -> RuleTables {
    RuleTables::load(|name| files.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, text)| text.as_bytes().to_vec()))
}

fn creature(id: u32, faction: u32, at: [f32; 3]) -> Creature {
    let mut c = Creature::new(ObjectId(id));
    c.stats.faction = faction;
    c.object.area = ObjectId(0x3fff_fff0);
    c.object.set_position(at.map(f32::to_bits), true);
    c
}

fn get(v: &RulesView, id: u32, f: CreatureField) -> u32 {
    v.creature_field(ObjectId(id), f)
}

fn server() -> RulesServer {
    RulesServer { rand_seed: 0x1234_5678, player: INVALID, ..RulesServer::default() }
}

/// MSVC's rand from a seed: (next seed, value).
fn rand_from(seed: u32) -> (u32, i32) {
    let next = seed.wrapping_mul(214013).wrapping_add(2531011);
    (next, ((next >> 16) & 0x7fff) as i32)
}

#[test]
fn entering_combat_starts_the_countdown_and_may_cry_out() {
    let t = tables(&[]);
    let mut seed = 1u32;
    let mut cries = 0;
    for _ in 0..40 {
        let mut a = creature(1, 2, [0.0; 3]);
        let mut v = RulesView::new_mut(&t, vec![&mut a], RulesServer { rand_seed: seed, ..server() });
        let (next, value) = rand_from(seed);
        state::set_combat_state(&mut v, ObjectId(1), 1, 1, 7).unwrap();
        assert_eq!(v.server.rand_seed, next, "one rand() drawn");
        let cried = value % 10 < 3;
        assert_eq!(v.combat.battle_cries.len(), cried as usize);
        cries += cried as usize;
        assert_eq!((get(&v, 1, cf::IN_COMBAT), get(&v, 1, field::COMBAT_HOLD), get(&v, 1, field::COMBAT_TIMER), get(&v, 1, field::COMBAT_KIND)), (1, 7, 8000, 1));
        // Kind 1: the client creature's SetCombatState(1).
        assert_eq!(v.combat.state.client_combat_states, [(ObjectId(1), 1)]);
        seed = next;
    }
    assert!(cries > 0 && cries < 40);
    // Already in combat, kind 2, or a party member: no roll, and kind 1 stays in.
    let mut a = creature(1, 2, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    v.set_creature_field(ObjectId(1), field::COMBAT_KIND, 1);
    state::set_combat_state(&mut v, ObjectId(1), 1, 2, 0).unwrap();
    assert_eq!(v.server.rand_seed, 0x1234_5678);
    assert_eq!(get(&v, 1, field::COMBAT_KIND), 1, "keeps 1");
    assert!(v.combat.state.client_combat_states.is_empty(), "kind 2 leaves the client creature");
    let mut a = creature(1, 2, [0.0; 3]);
    a.party_member = 1;
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    state::set_combat_state(&mut v, ObjectId(1), 1, 1, 0).unwrap();
    assert_eq!(v.server.rand_seed, 0x1234_5678);
}

#[test]
fn leaving_combat_forgets_the_fight_and_ends_an_active_round() {
    let t = tables(&[]);
    let mut a = creature(1, 2, [0.0; 3]);
    a.combat_round.actions.push_back(RoundActionData { kind: 1, target: 9, ..RoundActionData::default() });
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    for (f, value) in [(cf::IN_COMBAT, 1), (field::COMBAT_TIMER, 300), (field::COMBAT_KIND, 2), (field::COMBAT_HOLD, 1), (cf::NOT_PARTY, 0), (cf::ROUND_KIND, 3), (cf::LAST_ROUND_KIND, 3), (cf::LAST_ROUND_TARGET, 9), (field::LAST_HOSTILE, 9), (cf::SPELL_ROUND_FIELD, 1), (cf::LAST_SPELL_ROUND_FIELD, 1), (cf::LAST_SPECIAL, 5), (cf::LAST_ROUND_SPECIAL, 5), (cf::LAST_ATTACK_TARGET, 9), (cf::ATTACK_TARGET, 9), (cf::SECOND_TARGET, 9), (cf::FIELD_56C, 9)] {
        v.set_creature_field(ObjectId(1), f, value);
    }
    v.round_set(ObjectId(1), RoundValue::EngagedTarget, 9);
    state::set_combat_state(&mut v, ObjectId(1), 0, 1, 1).unwrap();
    for (f, value) in [(cf::IN_COMBAT, 0), (field::COMBAT_TIMER, 0), (field::COMBAT_KIND, 0), (field::COMBAT_HOLD, 0), (cf::NOT_PARTY, 1), (cf::ROUND_KIND, u32::MAX), (cf::LAST_ROUND_KIND, u32::MAX), (cf::LAST_ROUND_TARGET, INVALID), (field::LAST_HOSTILE, INVALID), (cf::SPELL_ROUND_FIELD, u32::MAX), (cf::LAST_SPELL_ROUND_FIELD, u32::MAX), (cf::LAST_SPECIAL, 0), (cf::LAST_ROUND_SPECIAL, 0), (cf::LAST_ATTACK_TARGET, INVALID), (cf::ATTACK_TARGET, INVALID), (cf::SECOND_TARGET, INVALID), (cf::FIELD_56C, INVALID)] {
        assert_eq!(get(&v, 1, f), value, "{f:?}");
    }
    assert_eq!(v.round_get(ObjectId(1), RoundValue::EngagedTarget), INVALID);
    assert!(v.creature(ObjectId(1)).unwrap().combat_round.actions.is_empty(), "RemoveAllActions");
    drop(v);
    // The neutral faction (5) never fights: 1 becomes 0. A party member leaving clears.
    let mut a = creature(1, 5, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    v.set_creature_field(ObjectId(1), field::FLAG_8, 1);
    state::set_combat_state(&mut v, ObjectId(1), 1, 2, 0).unwrap();
    assert_eq!((get(&v, 1, cf::IN_COMBAT), get(&v, 1, field::COMBAT_TIMER), get(&v, 1, field::FLAG_8)), (0, 0, 1));
    let mut a = creature(1, 2, [0.0; 3]);
    a.party_member = 1;
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    v.set_creature_field(ObjectId(1), field::FLAG_8, 1);
    state::set_combat_state(&mut v, ObjectId(1), 0, 2, 0).unwrap();
    assert_eq!(get(&v, 1, field::FLAG_8), 0, "on");
}

#[test]
fn an_active_round_ends_when_combat_is_left() {
    let t = tables(&[]);
    let mut a = creature(1, 2, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    v.round_set(ObjectId(1), RoundValue::Active, 1);
    v.round_end_lifted = false;
    state::set_combat_state(&mut v, ObjectId(1), 0, 2, 0).unwrap();
    assert_eq!(v.combat.round_ends, [(ObjectId(1), 0)]);
    // An inactive one doesn't.
    let mut b = creature(2, 2, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut b], server());
    v.round_end_lifted = false;
    state::set_combat_state(&mut v, ObjectId(2), 0, 2, 0).unwrap();
    assert!(v.combat.round_ends.is_empty());
}

/// ranges.2da with PrimaryRange 1.0 for every row but 0x12 (GetSpotCheckDistance's in combat).
fn ranges(combat: &str) -> String {
    let mut text = String::from("2DA V2.0\n\nLabel PrimaryRange\n");
    for row in 0..20 {
        text.push_str(&format!("{row} r{row} {}\n", if row == 0x12 { combat } else { "1.0" }));
    }
    text
}

#[test]
fn a_hostile_other_puts_the_creature_and_its_faction_in_combat() {
    let text = ranges("2.0");
    let t = tables(&[("ranges", &text)]);
    let mut me = creature(1, 3, [0.0, 0.0, 0.0]);
    let mut near = creature(2, 3, [3.0, 4.0, 0.0]);
    let mut far = creature(3, 3, [30.0, 0.0, 0.0]);
    let mut friendly = creature(4, 3, [1.0, 0.0, 0.0]);
    let mut other = creature(9, 1, [2.0, 0.0, 0.0]);
    near.primary_range = 5.0f32.to_bits();
    far.primary_range = 20.0f32.to_bits();
    friendly.primary_range = 20.0f32.to_bits();
    let mut v = RulesView::new_mut(&t, vec![&mut me, &mut near, &mut far, &mut friendly, &mut other], server());
    v.area_order = Some(vec![9, 1, 2, 3, 4]);
    v.reputations = vec![(9, 1, 0), (9, 2, 5), (9, 3, 0), (9, 4, 50)];
    v.set_creature_field(ObjectId(9), cf::LAST_ATTACK_TARGET, 2);
    state::combat_state_versus(&mut v, ObjectId(1), 9).unwrap();
    // The creature (kind 2: the other attacks the near one) and the near member (kind 1; 5 m
    // away, exactly its reach: d² 25 <= 25) fight; the far and the friendly one don't.
    assert_eq!([1, 2, 3, 4].map(|id| get(&v, id, cf::IN_COMBAT)), [1, 1, 0, 0]);
    assert_eq!([1, 2].map(|id| get(&v, id, field::COMBAT_KIND)), [2, 1]);
    // The member is excited; the creature itself is a member: excited too.
    assert_eq!(v.combat.state.excitements, [(ObjectId(1), 1), (ObjectId(2), 1)]);
    drop(v);
    // A party member's allies come from 30 m; ForceAlwaysUpdate from anywhere.
    let mut me = creature(1, 3, [0.0; 3]);
    me.party_member = 1;
    let mut far = creature(3, 3, [29.0, 0.0, 0.0]);
    let mut farther = creature(5, 3, [31.0, 0.0, 0.0]);
    let mut other = creature(9, 1, [2.0, 0.0, 0.0]);
    let mut v = RulesView::new_mut(&t, vec![&mut me, &mut far, &mut farther, &mut other], server());
    v.area_order = Some(vec![1, 3, 5, 9]);
    v.reputations = vec![(9, 1, 0), (9, 3, 0), (9, 5, 0)];
    state::combat_state_versus(&mut v, ObjectId(1), 9).unwrap();
    assert_eq!([1, 3, 5].map(|id| get(&v, id, cf::IN_COMBAT)), [1, 1, 0]);
    v.set_creature_field(ObjectId(1), field::ALWAYS_UPDATE, 1);
    state::combat_state_versus(&mut v, ObjectId(1), 9).unwrap();
    assert_eq!(get(&v, 5, cf::IN_COMBAT), 1);
    // Plot: the creature alone.
    let mut me = creature(1, 3, [0.0; 3]);
    me.object.plot = 1;
    let mut near = creature(2, 3, [1.0, 0.0, 0.0]);
    near.primary_range = 20.0f32.to_bits();
    let mut other = creature(9, 1, [2.0, 0.0, 0.0]);
    let mut v = RulesView::new_mut(&t, vec![&mut me, &mut near, &mut other], server());
    v.area_order = Some(vec![1, 2, 9]);
    v.reputations = vec![(9, 1, 0), (9, 2, 0)];
    state::combat_state_versus(&mut v, ObjectId(1), 9).unwrap();
    assert_eq!([1, 2].map(|id| get(&v, id, cf::IN_COMBAT)), [1, 0]);
}

#[test]
fn the_spot_distance_in_combat_is_ranges_row_18() {
    let text = ranges("32.5");
    let t = tables(&[("ranges", &text)]);
    let mut a = creature(1, 3, [0.0; 3]);
    a.primary_range = 20.0f32.to_bits();
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    assert_eq!(state::spot_check_distance(&v, ObjectId(1)), Ok(20.0));
    v.set_creature_field(ObjectId(1), cf::IN_COMBAT, 1);
    assert_eq!(state::spot_check_distance(&v, ObjectId(1)), Ok(32.5));
    v.server.player = 1;
    assert_eq!(state::spot_check_distance(&v, ObjectId(1)), Ok(20.0));
}

#[test]
fn the_listen_distance_in_combat_is_ranges_row_18s_secondary_range() {
    // GetListenCheckDistance:, or in combat (not the player's creature)
    // ranges.2da row 0x12's SecondaryRange; a table without the column gives its default (none:
    // 0.0), stored all the same.
    let mut text = String::from("2DA V2.0\n\nLabel PrimaryRange SecondaryRange\n");
    for row in 0..20 {
        text.push_str(&format!("{row} r{row} 1.0 {}\n", if row == 0x12 { "17.5" } else { "2.0" }));
    }
    let t = tables(&[("ranges", &text)]);
    let mut a = creature(1, 3, [0.0; 3]);
    a.secondary_range = 12.0f32.to_bits();
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    assert_eq!(state::listen_check_distance(&v, ObjectId(1)), Ok(12.0));
    v.set_creature_field(ObjectId(1), cf::IN_COMBAT, 1);
    assert_eq!(state::listen_check_distance(&v, ObjectId(1)), Ok(17.5));
    v.server.player = 1;
    assert_eq!(state::listen_check_distance(&v, ObjectId(1)), Ok(12.0));
    let text = ranges("32.5");
    let t = tables(&[("ranges", &text)]);
    let mut a = creature(1, 3, [0.0; 3]);
    a.secondary_range = 12.0f32.to_bits();
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    v.set_creature_field(ObjectId(1), cf::IN_COMBAT, 1);
    assert_eq!(state::listen_check_distance(&v, ObjectId(1)), Ok(0.0));
}

#[test]
fn combat_modes_need_a_suitable_hand_and_wait_for_the_round() {
    // SetCombatMode: by hand, mode 6 without a ranged weapon sends 0xbc; modes 1-3
    // and 5 with an empty hand are taken; a change sets the activity of the first of the modes
    // 1-6 that is the new or the old one.
    let t = tables(&[]);
    let mut a = creature(1, 3, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    state::set_combat_mode(&mut v, ObjectId(1), 6, 1).unwrap();
    assert_eq!(v.combat.sends.len(), 1);
    assert_eq!(v.combat.sends[0].1, 0xbc);
    assert_eq!(get(&v, 1, field::COMBAT_MODE), 0);
    state::set_combat_mode(&mut v, ObjectId(1), 2, 1).unwrap();
    assert_eq!(get(&v, 1, field::COMBAT_MODE), 2);
    assert_eq!(v.combat.state.activity_flags, [(ObjectId(1), 0x100, 1)]);
    // From 2 to 1: mode 1's activity (0x400) set; the old 2's is never cleared (the first match).
    state::set_combat_mode(&mut v, ObjectId(1), 1, 1).unwrap();
    assert_eq!(v.combat.state.activity_flags[1], (ObjectId(1), 0x400, 1));
    // Not by hand, in an active round: the mode waits in.
    v.round_set(ObjectId(1), RoundValue::Active, 1);
    state::set_combat_mode(&mut v, ObjectId(1), 3, 0).unwrap();
    assert_eq!((get(&v, 1, field::COMBAT_MODE), get(&v, 1, field::NEXT_COMBAT_MODE)), (1, 3));
    // Mode 4 is taken at once; back to 0 clears 4's activity (0x800, the old mode).
    state::set_combat_mode(&mut v, ObjectId(1), 4, 0).unwrap();
    assert_eq!(get(&v, 1, field::COMBAT_MODE), 4);
    assert_eq!(v.combat.state.activity_flags[2], (ObjectId(1), 0x400, 0), "old 1 is found first");
    v.round_set(ObjectId(1), RoundValue::Active, 0);
    state::set_combat_mode(&mut v, ObjectId(1), 0, 0).unwrap();
    assert_eq!(v.combat.state.activity_flags[3], (ObjectId(1), 0x800, 0));
    // The detect and stealth setters: only a change writes and updates.
    // (The detect mode is on as the constructor makes a creature: turning it off is the change.)
    assert_eq!(get(&v, 1, field::DETECT_MODE), 1);
    state::set_detect_mode(&mut v, ObjectId(1), 0).unwrap();
    state::set_detect_mode(&mut v, ObjectId(1), 0).unwrap();
    state::set_stealth_mode(&mut v, ObjectId(1), 1, 0x55).unwrap();
    assert_eq!((get(&v, 1, field::DETECT_MODE), get(&v, 1, field::STEALTH_MODE), get(&v, 1, field::STEALTH_ARGUMENT)), (0, 1, 0x55));
    assert_eq!(v.combat.state.mode_effect_updates, [ObjectId(1), ObjectId(1)]);
}

#[test]
fn creatures_fighting_one_let_go_of_it() {
    let t = tables(&[]);
    let mut me = creature(1, 3, [0.0; 3]);
    let mut a = creature(2, 1, [0.0; 3]);
    let mut b = creature(3, 1, [0.0; 3]);
    let mut c = creature(4, 1, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut me, &mut a, &mut b, &mut c], server());
    v.area_order = Some(vec![1, 2, 3, 4]);
    for id in [2, 3, 4] {
        v.set_creature_field(ObjectId(id), cf::IN_COMBAT, 1);
    }
    v.set_creature_field(ObjectId(2), cf::ATTACK_TARGET, 1);
    v.set_creature_field(ObjectId(3), field::LAST_HOSTILE, 1);
    state::release_attackers(&mut v, ObjectId(1)).unwrap();
    assert_eq!([2, 3, 4].map(|id| get(&v, id, cf::IN_COMBAT)), [0, 0, 1]);
    assert_eq!(get(&v, 3, field::LAST_HOSTILE), INVALID);
    assert_eq!(v.combat.state.hostile_clears, [(ObjectId(2), Some(1)), (ObjectId(3), Some(1))]);
    v.set_creature_field(ObjectId(4), cf::SECOND_TARGET, 1);
    state::release_attacker(&mut v, ObjectId(1), 4).unwrap();
    assert_eq!(get(&v, 4, cf::IN_COMBAT), 0);
}

#[test]
fn cancel_combat_clears_the_queue_the_state_and_the_round() {
    let t = tables(&[]);
    let mut a = creature(1, 3, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    v.round_end_lifted = false;
    v.set_creature_field(ObjectId(1), cf::IN_COMBAT, 1);
    state::cancel_combat(&mut v, ObjectId(1), 1).unwrap();
    assert_eq!(v.combat.cleared_actions, [(ObjectId(1), 1)]);
    assert_eq!(get(&v, 1, cf::IN_COMBAT), 0);
    assert_eq!(v.combat.state.hostile_clears, [(ObjectId(1), None)]);
    assert_eq!(v.combat.round_ends, [(ObjectId(1), 1)]);
    assert_eq!(v.combat.state.client_combat_modes_off, [ObjectId(1)]);
    assert_eq!(v.round_get(ObjectId(1), RoundValue::EngagedTarget), INVALID);
}

#[test]
fn the_rounds_pending_spell_and_equip_actions_are_handed_on() {
    // RemoveSpellActionFromRound: a kind 2 action due goes (all of them)
    // ProcessPendingCombatActions: with the head due, an equip (6) or unequip (7) whose
    // item is found becomes the creature's action and leaves the list.
    let t = tables(&[]);
    let mut a = creature(1, 3, [0.0; 3]);
    let item = tsl_world::Item::new(ObjectId(0x77));
    a.equipment.push((0x10, item));
    let mut raw = Box::new([0u32; tsl_combat::ROUND_ACTION_WORDS]);
    raw[0x14 / 4] = 0x77;
    raw[0x1c / 4] = 0x20;
    raw[0x54 / 4] = 1;
    raw[0x84 / 4] = 9;
    let equip = RoundActionData { due: 0, kind: 6, raw: Some(raw.clone()), ..RoundActionData::default() };
    let mut off = raw.clone();
    off[0x20 / 4] = 0x40;
    let unequip = RoundActionData { due: 10, kind: 7, raw: Some(off), ..RoundActionData::default() };
    a.combat_round.actions.extend([equip, RoundActionData { due: 5, kind: 2, ..RoundActionData::default() }, unequip]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    // The timer at 0: the head is due, the spell (due 5) isn't.
    state::remove_spell_action_from_round(&mut v, ObjectId(1)).unwrap();
    assert_eq!(v.creature(ObjectId(1)).unwrap().combat_round.actions.len(), 3);
    state::process_pending_combat_actions(&mut v, ObjectId(1)).unwrap();
    // (The view holds the equipped items only: an id it doesn't hold is left to the caller.)
    assert_eq!(v.combat.state.equip_actions, [(ObjectId(1), 0x77, 0x20, 1, 9)]);
    assert_eq!(v.combat.state.unequip_actions, [(ObjectId(1), 0x77, 0x40, 1)]);
    assert_eq!(v.creature(ObjectId(1)).unwrap().combat_round.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [2]);
    v.round_set(ObjectId(1), RoundValue::Timer, 5);
    state::remove_spell_action_from_round(&mut v, ObjectId(1)).unwrap();
    assert!(v.creature(ObjectId(1)).unwrap().combat_round.actions.is_empty());
}

#[test]
fn the_timing_bar_is_a_players() {
    let t = tables(&[]);
    let mut a = creature(1, 3, [0.0; 3]);
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    state::start_gui_timing_bar(&mut v, ObjectId(1), 3000, 2).unwrap();
    assert!(v.combat.state.gui_timing.is_empty());
    v.set_creature_field(ObjectId(1), field::PC, 1);
    state::start_gui_timing_bar(&mut v, ObjectId(1), 3000, 2).unwrap();
    state::stop_gui_timing_bar(&mut v, ObjectId(1)).unwrap();
    assert_eq!(v.combat.state.gui_timing, [(ObjectId(1), 1, 2, 3000), (ObjectId(1), 0, 0, 0)]);
}

#[test]
fn a_creature_model_is_an_s_or_l_model_type() {
    // IsCreature: appearance.2da's MODELTYPE of the row starts with S or L.
    let appearance = "2DA V2.0\n\nLabel MODELTYPE RACE\n0 a S T_\n1 b l P_\n2 c F N_\n3 d **** ****\n";
    let t = tables(&[("appearance", appearance)]);
    for (row, expected) in [(0u16, true), (1, true), (2, false), (3, false)] {
        let mut a = creature(1, 3, [0.0; 3]);
        a.appearance.appearance_type = row;
        let v = RulesView::new_mut(&t, vec![&mut a], server());
        assert_eq!(state::is_creature(&v, ObjectId(1)), Ok(expected), "row {row}");
    }
}

#[test]
fn a_droids_discharge_row_gets_its_race_prefix() {
    // GetWeaponDischargeRow: a "Droid" row takes droiddischarge.2da's cell for the
    // race (appearance.2da's RACE) and "_"; appearance 3 a "3_"; anything else stays.
    let appearance = "2DA V2.0\n\nLabel MODELTYPE RACE\n0 a S T_\n1 b S P_\n2 c S N_\n3 d S Q_\n";
    let discharge = "2DA V2.0\n\nShots Droid\nblaster 1 0\nzap 2 1\n";
    let droid = "2DA V2.0\n\nzap\nP_ dz\nT_ ****\n";
    let t = tables(&[("appearance", appearance), ("weapondischarge", discharge), ("droiddischarge", droid)]);
    let row = |appearance: u16, label: &[u8]| {
        let mut a = creature(1, 3, [0.0; 3]);
        a.appearance.appearance_type = appearance;
        let v = RulesView::new_mut(&t, vec![&mut a], server());
        tsl_combat::attack::weapon_discharge_row(&v, ObjectId(1), label).unwrap()
    };
    assert_eq!(row(1, b"zap"), b"dz_zap");
    assert_eq!(row(0, b"zap"), b"_zap", "an empty cell");
    assert_eq!(row(3, b"blaster"), b"3_blaster");
    assert_eq!(row(0, b"blaster"), b"blaster");
}

#[test]
fn the_view_rebuilds_a_creatures_combat_information() {
    // An unarmed creature with no effects: UpdateCombatInformation's block is the constructor's
    // but for what it works out (NumAttacks 1, the STR modifier as both bonuses, the unarmed 1d4,
    // threat 1 -> a range of 1 = 0x15 - 20, multiplier 2).
    let t = tables(&[]);
    let mut a = creature(1, 3, [0.0; 3]);
    a.stats.rules.ability_modifiers[0] = 2;
    let mut v = RulesView::new_mut(&t, vec![&mut a], server());
    let block = combat_information(&mut v, ObjectId(1)).unwrap();
    assert_eq!(block.head, [1, 2, 2, 0, 0, 0, 0, 0, 1, 4, 1, 2]);
    assert_eq!((block.off_hand_weapon, block.off_hand_crit, block.right_equip, block.left_equip), (0, [1, 2], INVALID, INVALID));
    v.replace_combat_info(ObjectId(1), block).unwrap();
    assert_eq!(v.creature(ObjectId(1)).unwrap().stats.combat_info.head[1], 2);
    assert!(!v.creature(ObjectId(1)).unwrap().stats.combat_info.nodes_pending);
}
