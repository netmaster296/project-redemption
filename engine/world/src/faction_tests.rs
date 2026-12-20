use std::collections::HashMap;

use super::*;
use crate::factions::{Faction, Manager};

#[derive(Clone, Default)]
struct C {
    level: u8,
    xp: i32,
    good_evil: i16,
    classes: Vec<u8>,
    pc: i32,
    controlled: i32,
    weight: f32,
    dead: bool,
    party: bool,
    max_hp: i16,
    hp: i16,
    area: bool,
    faction: i32,
    client: Option<u32>,
}

#[derive(Default)]
struct W {
    c: HashMap<u32, C>,
    /// (target, source) -> reputation; 50 otherwise.
    rep: HashMap<(u32, u32), i32>,
    /// Pairs whose line is blocked.
    blocked: Vec<(u32, u32)>,
    sent: Vec<String>,
}

impl Members for W {
    fn creature(&self, id: u32) -> Option<bool> {
        Some(self.c.contains_key(&id))
    }
    fn level(&self, id: u32) -> Option<u8> {
        Some(self.c[&id].level)
    }
    fn experience(&self, id: u32) -> Option<i32> {
        Some(self.c[&id].xp)
    }
    fn good_evil(&self, id: u32) -> Option<i16> {
        Some(self.c[&id].good_evil)
    }
    fn classes(&self, id: u32) -> Option<Vec<u8>> {
        Some(self.c[&id].classes.clone())
    }
    fn player_character(&self, id: u32) -> Option<i32> {
        Some(self.c[&id].pc)
    }
    fn controlled(&self, id: u32) -> Option<i32> {
        Some(self.c[&id].controlled)
    }
    fn challenge_rating(&self, id: u32) -> Option<f32> {
        Some(self.c[&id].weight)
    }
    fn dead(&self, id: u32) -> Option<bool> {
        Some(self.c[&id].dead)
    }
    fn party_member(&self, id: u32) -> Option<bool> {
        Some(self.c[&id].party)
    }
    fn max_hit_points(&self, id: u32) -> Option<i16> {
        Some(self.c[&id].max_hp)
    }
    fn current_hit_points(&self, id: u32) -> Option<i16> {
        Some(self.c[&id].hp)
    }
    fn reputation(&self, target: u32, source: u32) -> Option<i32> {
        Some(*self.rep.get(&(target, source)).unwrap_or(&50))
    }
    fn has_area(&self, id: u32) -> Option<bool> {
        Some(self.c[&id].area)
    }
    fn line_of_sight(&self, from: u32, to: u32) -> Option<bool> {
        Some(!self.blocked.contains(&(from, to)))
    }
}

impl Host for W {
    fn faction_index(&self, id: u32) -> Option<i32> {
        Some(self.c[&id].faction)
    }
    fn set_faction_index(&mut self, id: u32, index: i32) {
        self.sent.push(format!("faction {id} = {index}"));
        self.c.get_mut(&id).unwrap().faction = index;
    }
    fn client_player(&self, id: u32) -> Option<Option<u32>> {
        Some(self.c.get(&id).and_then(|c| c.client))
    }
    fn send_party_list(&mut self, player: u32, list: &[u32], kind: i32, id: u32) {
        self.sent.push(format!("list to {player}: {list:?} kind {kind} id {id:#x}"));
    }
    fn send_party_chat(&mut self, player: u32, speaker: u32, text: u32) {
        self.sent.push(format!("chat to {player}: {speaker} {text}"));
    }
}

fn faction(members: &[u32]) -> Faction {
    Faction { members: members.to_vec(), index: 3, ..Faction::default() }
}

fn world(cs: &[(u32, C)]) -> W {
    W { c: cs.iter().cloned().collect(), ..W::default() }
}

fn lv(level: u8) -> C {
    C { level, area: true, ..C::default() }
}

#[test]
fn level_scans_take_strict_extremes_the_first_of_equals() {
    let w = world(&[(1, lv(5)), (2, lv(3)), (3, lv(3)), (4, lv(9)), (5, lv(9))]);
    // 7 is no creature: skipped.
    let f = faction(&[1, 7, 2, 3, 4, 5]);
    assert_eq!(level_extreme(&f, &w, INVALID, 1, false), Some(2));
    assert_eq!(level_extreme(&f, &w, INVALID, 1, true), Some(4));
    // Level 0 never passes "highest" (from 0); levels from 999 always pass "lowest".
    let w0 = world(&[(1, lv(0))]);
    assert_eq!(level_extreme(&faction(&[1]), &w0, INVALID, 0, true), Some(INVALID));
    assert_eq!(level_extreme(&faction(&[]), &w0, INVALID, 0, false), Some(INVALID));
}

#[test]
fn must_see_asks_the_line_from_each_better_member_to_the_target() {
    let mut w = world(&[(1, lv(5)), (2, lv(3)), (9, lv(1))]);
    w.blocked.push((2, 9));
    let f = faction(&[1, 2]);
    // 2 is lower but can't see 9: 1 stays.
    assert_eq!(level_extreme(&f, &w, 9, 1, false), Some(1));
    // Not asked to see: 2.
    assert_eq!(level_extreme(&f, &w, 9, 0, false), Some(2));
    // A target that is no creature is never seen.
    assert_eq!(level_extreme(&f, &w, 8, 1, false), Some(INVALID));
    // A member without an area sees nothing.
    w.c.get_mut(&1).unwrap().area = false;
    assert_eq!(level_extreme(&f, &w, 9, 1, false), Some(INVALID));
}

fn hurt(max_hp: i16, hp: i16) -> C {
    C { max_hp, hp, ..C::default() }
}

#[test]
fn damage_scans_skip_the_dead_and_downed_party_members() {
    let mut w = world(&[(1, hurt(20, 15)), (2, hurt(30, 10)), (3, hurt(40, 0)), (4, hurt(50, 1)), (5, hurt(10, 10))]);
    w.c.get_mut(&3).unwrap().party = true; // a party member at 0: skipped
    w.c.get_mut(&4).unwrap().dead = true;
    let f = faction(&[1, 2, 3, 4, 5]);
    assert_eq!(damage_extreme(&f, &w, INVALID, 0, true), Some(2));
    assert_eq!(damage_extreme(&f, &w, INVALID, 0, false), Some(5));
    // The most damaged skips a member that isn't a creature; the least faults on it.
    let g = faction(&[6, 1]);
    assert_eq!(damage_extreme(&g, &w, INVALID, 0, true), Some(1));
    assert_eq!(damage_extreme(&g, &w, INVALID, 0, false), None);
    // A party member above 0 counts.
    w.c.get_mut(&3).unwrap().hp = 1;
    assert_eq!(damage_extreme(&f, &w, INVALID, 0, true), Some(3));
}

#[test]
fn armor_class_scans_fault_on_any_creature_member() {
    let w = world(&[(1, C::default())]);
    assert_eq!(armor_class_extreme(&faction(&[5, 6]), &w), Some(INVALID));
    assert_eq!(armor_class_extreme(&faction(&[5, 1]), &w), None);
}

#[test]
fn averages_divide_by_every_member_and_gold_is_zero() {
    let w = world(&[
        (1, C { level: 4, xp: 1000, ..C::default() }),
        (2, C { level: 7, xp: 2001, ..C::default() }),
    ]);
    // 8 is no creature but counts in the divisor.
    let f = faction(&[1, 2, 8]);
    assert_eq!(average_level(&f, &w), Some(3));
    assert_eq!(average_experience(&f, &w), Some(1000));
    assert_eq!(average_level(&faction(&[]), &w), Some(0));
    assert_eq!(gold(&f, &w), Some(0));
}

#[test]
fn average_reputation_is_the_targets_view_clamped_and_faults_when_empty() {
    let mut w = world(&[(1, C::default()), (2, C::default()), (9, C::default())]);
    w.rep.insert((9, 1), 100);
    w.rep.insert((9, 2), 11);
    assert_eq!(average_reputation(&faction(&[1, 2]), &w, 9), Some(55));
    // A target that is no creature: 0 summed.
    assert_eq!(average_reputation(&faction(&[1, 2]), &w, 7), Some(0));
    assert_eq!(average_reputation(&faction(&[]), &w, 9), None);
}

fn ge(good_evil: i16) -> C {
    C { good_evil, ..C::default() }
}

#[test]
fn average_alignment_follows_the_categories_and_the_x87_compare() {
    // Categories: <= 40 dark (3), 41..=59 neutral (1), >= 60 light (2).
    let w = world(&[(1, ge(40)), (2, ge(41)), (3, ge(59)), (4, ge(60)), (5, ge(100))]);
    assert_eq!(average_good_evil(&faction(&[]), &w), Some(1));
    assert_eq!(average_good_evil(&faction(&[1]), &w), Some(3));
    assert_eq!(average_good_evil(&faction(&[2]), &w), Some(1));
    assert_eq!(average_good_evil(&faction(&[4]), &w), Some(2));
    // Two neutrals: 2 / 2 = 1, nearer 2.0 than 3.0: 2 (the game never answers 1 for more than one).
    assert_eq!(average_good_evil(&faction(&[2, 3]), &w), Some(2));
    // Dark + light: 5 / 2 = 2: 2. Two darks: 3: 3.
    assert_eq!(average_good_evil(&faction(&[1, 5]), &w), Some(2));
    assert_eq!(average_good_evil(&faction(&[1, 1]), &w), Some(3));
    // A lone member that is no creature: 0.
    assert_eq!(average_good_evil(&faction(&[8]), &w), Some(0));
}

#[test]
fn most_frequent_class_is_the_last_candidate_with_a_match() {
    let w = world(&[
        (1, C { classes: vec![4, 4], ..C::default() }),
        (2, C { classes: vec![2], ..C::default() }),
        (3, C { classes: vec![], ..C::default() }),
    ]);
    // The running total only grows, so the last slot scanned wins: class 2.
    assert_eq!(most_frequent_class(&faction(&[1, 2, 3]), &w), Some(2));
    assert_eq!(most_frequent_class(&faction(&[2, 1]), &w), Some(4));
    assert_eq!(most_frequent_class(&faction(&[3, 8]), &w), Some(0));
}

#[test]
fn leaders_by_controlled_creature_or_weight() {
    let mut m = Manager::new();
    m.count = 4; // factions 1..=4 are NPC factions
    let w = world(&[
        (1, C { weight: 1.5, ..C::default() }),
        (2, C { weight: 2.5, controlled: 1, ..C::default() }),
        (3, C { weight: 2.5, controlled: 1, ..C::default() }),
    ]);
    let npc = faction(&[1, 2, 3]);
    assert_eq!(leader(&npc, Some(&m), &w), Some(2));
    assert_eq!(leader(&npc, None, &w), Some(INVALID));
    let player = Faction { index: 0, ..npc.clone() };
    assert_eq!(leader(&player, Some(&m), &w), Some(2));
    assert_eq!(singleton_party(&player, &w), Some(false));
    assert_eq!(singleton_party(&faction(&[1, 2]), &w), Some(true));
    // TransferLeadership: only by the leader, the new one moved first.
    let mut f = player.clone();
    assert_eq!(transfer_leadership(&mut f, Some(&m), &w, 3, 1), Some(false));
    assert_eq!(transfer_leadership(&mut f, Some(&m), &w, 3, 2), Some(true));
    assert_eq!(f.members, vec![3, 1, 2]);
}

#[test]
fn the_walk_returns_matching_creatures_and_moves_past_them() {
    let w = world(&[(1, C { pc: 1, ..C::default() }), (2, C::default()), (3, C::default())]);
    let mut f = faction(&[1, 9, 2, 3]);
    assert_eq!(next_member(&mut f, &w, 0, 0), Some(2));
    assert_eq!(f.next, 3);
    assert_eq!(next_member(&mut f, &w, 3, 0), Some(3));
    assert_eq!(next_member(&mut f, &w, 4, 0), Some(INVALID));
    assert_eq!(f.next, 4);
    assert_eq!(next_member(&mut f, &w, 0, 1), Some(1));
    assert_eq!(next_member(&mut f, &w, -1, 1), None);
}

fn manager_with(factions: Vec<Faction>) -> Manager {
    let mut m = Manager::new();
    for f in factions {
        m.register(f);
    }
    m
}

#[test]
fn add_member_leaves_the_old_faction_and_sends_in_order() {
    // 0: player faction [1]; 1: NPC [5]; 2: NPC [] (the new one).
    let mut m = manager_with(vec![faction(&[1]), faction(&[5]), faction(&[])]);
    let mut w = world(&[
        (1, C { faction: 0, client: Some(100), ..C::default() }),
        (5, C { faction: 1, client: Some(105), ..C::default() }),
    ]);
    m.add_member(&mut w, 1, 1, false).unwrap();
    let f1 = m.faction(1).unwrap().unwrap();
    assert_eq!(f1.members, vec![5, 1]);
    assert_eq!(w.c[&1].faction, 1);
    assert_eq!(
        w.sent,
        vec![
            // Out of faction 0, now empty: no player character, so it stays.
            "list to 105: [1] kind 3 id 0x5".to_string(),
            "faction 1 = 1".to_string(),
            "list to 100: [5, 1] kind 1 id 0x1".to_string(),
        ]
    );
    // Already a member: nothing.
    w.sent.clear();
    m.add_member(&mut w, 1, 1, false).unwrap();
    assert!(w.sent.is_empty());
}

#[test]
fn a_player_leaving_gets_its_own_faction_and_an_empty_player_faction_is_deleted() {
    let mut m = manager_with(vec![faction(&[1, 2])]);
    let mut w = world(&[
        (1, C { faction: 0, controlled: 1, pc: 1, client: Some(100), ..C::default() }),
        (2, C { faction: 0, client: Some(102), ..C::default() }),
    ]);
    assert!(m.attempt_remove(&mut w, 0, 1, 2) == Some(false), "2 isn't the leader");
    assert_eq!(m.attempt_remove(&mut w, 0, 1, 1), Some(true));
    assert_eq!(m.faction(0).unwrap().unwrap().members, vec![2]);
    let own = m.faction(1).unwrap().unwrap();
    assert_eq!((own.members.clone(), own.index, own.global), (vec![1], 1, 1));
    assert_eq!(m.count, 0, "the player's own faction is no NPC faction");
    assert_eq!(
        w.sent,
        vec!["faction 1 = 1".to_string(), "list to 100: [1] kind 1 id 0x1".to_string(), "list to 102: [1] kind 4 id 0x7f000000".to_string()]
    );
    // One member left: AttemptRemove refuses.
    assert_eq!(m.attempt_remove(&mut w, 1, 1, 1), Some(false));
    // The last member of a player faction who is a player character but not controlled: deleted.
    w.c.get_mut(&2).unwrap().pc = 1;
    m.remove_member(&mut w, 0, 2).unwrap();
    assert_eq!(m.faction(0).unwrap(), None);
}

#[test]
fn the_constructor_registers_and_initializes() {
    let mut m = Manager::new();
    assert_eq!(m.new_faction(), Some(0));
    assert_eq!(m.new_faction(), Some(1));
    assert_eq!(m.count, 1);
    let f = m.faction(1).unwrap().unwrap();
    assert_eq!((f.index, f.global, f.next, f.name.is_empty()), (1, 1, 0, true));
}

#[test]
fn messages_go_to_members_with_clients() {
    let mut w = world(&[(1, C { client: Some(100), ..C::default() }), (2, C::default())]);
    let f = faction(&[1, 2]);
    send_chat(&f, &mut w, 7, 8).unwrap();
    send_list(&f, &mut w).unwrap();
    assert_eq!(w.sent, vec!["chat to 100: 7 8".to_string(), "list to 100: [1, 2] kind 1 id 0x1".to_string()]);
    assert_eq!(member_list(&f), (&[1u32, 2][..], 2));
    assert!(is_member(&f, 2) && !is_member(&f, 3));
}

/// CSWSFaction::InviteMember: the invited creature's pending flag and inviter, then the
/// inviter's offer; 1 only when the inviter's creature is there.
#[test]
fn an_invitation_marks_the_invited_then_the_inviter_offers() {
    #[derive(Default)]
    struct W {
        creatures: Vec<u32>,
        log: Vec<String>,
    }
    impl Invite for W {
        fn creature(&self, id: u32) -> bool {
            self.creatures.contains(&id)
        }
        fn set_pending(&mut self, c: u32, v: u32) {
            self.log.push(format!("pending {c:#x} {v}"));
        }
        fn set_inviter(&mut self, c: u32, i: u32) {
            self.log.push(format!("inviter {c:#x} {i:#x}"));
        }
        fn add_offered(&mut self, i: u32, c: u32) {
            self.log.push(format!("offered {i:#x} {c:#x}"));
        }
    }
    let mut w = W { creatures: vec![1, 2], ..W::default() };
    assert!(invite_member(&mut w, 1, 2));
    assert_eq!(w.log, ["pending 0x1 1", "inviter 0x1 0x2", "offered 0x2 0x1"]);
    let mut w = W { creatures: vec![2], ..W::default() };
    assert!(invite_member(&mut w, 1, 2));
    assert_eq!(w.log, ["offered 0x2 0x1"]);
    let mut w = W { creatures: vec![1], ..W::default() };
    assert!(!invite_member(&mut w, 1, 2));
    assert_eq!(w.log, ["pending 0x1 1", "inviter 0x1 0x2"]);
}
