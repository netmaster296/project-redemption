use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;
use crate::fake::{Creature, Fake};
use crate::xp::NPC_ROW_ALL as XP_ROW_ALL;

/// The dead creature, a killer, a mine and the player.
const DEAD: u32 = 50;
const KILLER: u32 = 60;
const MINE: u32 = 70;
const PC: u32 = 1;

#[derive(Default)]
struct Reads {
    pc_flag: u32,
    reputation: i32,
    rating: f32,
    set: u8,
    spawn: u8,
    crmod: Option<i32>,
    table: BTreeMap<(i32, i32), f32>,
    asked: Vec<(i32, i32)>,
    percent: f32,
    damager: u32,
    triggers: BTreeMap<u32, u32>,
    objects: Vec<u32>,
}

thread_local! {
    static READS: RefCell<Reads> = RefCell::new(Reads::default());
}

fn with<T>(f: impl FnOnce(&mut Reads) -> T) -> T {
    READS.with(|r| f(&mut r.borrow_mut()))
}

impl KillXp for Fake {
    fn pc_flag(&self, _: u32) -> Answer<u32> {
        Ok(with(|r| r.pc_flag))
    }
    fn stats_faction(&self, _: u32) -> Answer<u32> {
        Ok(1)
    }
    fn npc_faction_reputation(&self, _: u32) -> Answer<i32> {
        Ok(with(|r| r.reputation))
    }
    fn challenge_rating(&self, _: u32) -> Answer<u32> {
        Ok(with(|r| r.rating.to_bits()))
    }
    fn multiplier_set(&self, _: u32) -> Answer<u8> {
        Ok(with(|r| r.set))
    }
    fn pc_level_at_spawn(&self, _: u32) -> Answer<u8> {
        Ok(with(|r| r.spawn))
    }
    fn crmod(&self, _: i32) -> Answer<Option<i32>> {
        Ok(with(|r| r.crmod))
    }
    fn xp_table(&self, row: i32, column: i32) -> Answer<f32> {
        Ok(with(|r| {
            r.asked.push((row, column));
            r.table.get(&(row, column)).copied().unwrap_or(0.0)
        }))
    }
    fn npc_percent_xp(&self, row: i32) -> Answer<f32> {
        assert_eq!(row, NPC_ROW_ALL);
        Ok(with(|r| r.percent))
    }
    fn last_damager(&self, _: u32) -> Answer<u32> {
        Ok(with(|r| r.damager))
    }
    fn game_object_exists(&self, id: u32) -> bool {
        with(|r| r.objects.contains(&id)) || self.creatures.contains_key(&id)
    }
    fn trigger_creator(&self, id: u32) -> Answer<Option<u32>> {
        Ok(with(|r| r.triggers.get(&id).copied()))
    }
    fn kill_xp_message(&mut self, recipient: u32, creature: u32, xp: i32) {
        self.call(format!("message to {recipient}: {creature} {xp}"));
    }
    fn client_xp_note(&mut self, creature: u32, xp: i32) {
        self.call(format!("note {creature} {xp}"));
    }
}

/// The player with `xp`, a hostile dead creature, a 100% PercentXP everywhere but the share's.
fn world(xp: u32) -> Fake {
    with(|r| *r = Reads { reputation: 0, percent: 100.0, ..Reads::default() });
    let mut f = Fake::new();
    f.add(PC, Creature { xp, level: 3, player_created: 1, ..Creature::default() });
    f.add(DEAD, Creature::default());
    f.npc_2da.insert(XP_ROW_ALL, 100);
    f
}

#[test]
fn the_amount_by_the_players_level_and_the_rating() {
    let f = world(2500);
    with(|r| {
        r.rating = 2.7;
        r.table.insert((2, 3), 90.0);
        r.percent = 50.0;
    });
    // 2500 reaches level 2's 2000 (the table is l x 1000): level 3, row 2; 2.7 truncates to 2,
    // column 3; 50% of 90.
    assert_eq!(challenge_xp(&f, DEAD), Ok(45.0));
    assert_eq!(with(|r| r.asked.clone()), vec![(2, 3)]);
    // No player creature: 0, nothing asked.
    let mut f = world(0);
    f.creatures.remove(&PC);
    assert_eq!(challenge_xp(&f, DEAD), Ok(0.0));
    assert!(with(|r| r.asked.is_empty()));
}

#[test]
fn the_rows_and_columns_stop_at_30_and_31() {
    let mut f = world(45_000);
    f.exp_table = (0..51).map(|l| l * 1000).collect();
    with(|r| r.rating = 40.0);
    let _ = challenge_xp(&f, DEAD);
    assert_eq!(with(|r| r.asked.clone()), vec![(30, 31)], "level 46: row 30; rating 40: column 31");
    // A negative rating: column rating + 1.
    with(|r| {
        r.rating = -1.5;
        r.asked.clear();
    });
    let _ = challenge_xp(&f, DEAD);
    assert_eq!(with(|r| r.asked.clone()), vec![(30, 0)]);
    // No level reached (the table's first threshold above the experience): the game's local is
    // uninitialized, Rust leaves it.
    f.exp_table = vec![u32::MAX; 51];
    assert_eq!(challenge_xp(&f, DEAD), Err(Left));
}

#[test]
fn a_scaled_creature_takes_its_spawn_level_and_crmod() {
    let f = world(2500);
    with(|r| {
        r.rating = 9.0;
        r.set = 2;
        r.spawn = 0;
        r.crmod = Some(-3);
    });
    // PCLevelAtSpawn 0 counts as 1; 1 - 3 is negative: 0, column 1.
    let _ = challenge_xp(&f, DEAD);
    assert_eq!(with(|r| r.asked.clone()), vec![(2, 1)]);
    // 5 + 2 = 7: column 8.
    with(|r| {
        r.spawn = 5;
        r.crmod = Some(2);
        r.asked.clear();
    });
    let _ = challenge_xp(&f, DEAD);
    assert_eq!(with(|r| r.asked.clone()), vec![(2, 8)]);
    // The byte is sign-extended: 200 is -56.
    with(|r| {
        r.spawn = 200;
        r.crmod = Some(60);
        r.asked.clear();
    });
    let _ = challenge_xp(&f, DEAD);
    assert_eq!(with(|r| r.asked.clone()), vec![(2, 5)]);
    // CRMod not found: an uninitialized local in the game.
    with(|r| r.crmod = None);
    assert_eq!(challenge_xp(&f, DEAD), Err(Left));
    // A party member keeps its rating.
    let mut f = world(2500);
    f.cm(DEAD).party_member = 1;
    with(|r| {
        r.rating = 9.0;
        r.set = 2;
        r.crmod = None;
    });
    let _ = challenge_xp(&f, DEAD);
    assert_eq!(with(|r| r.asked.clone()), vec![(2, 10)]);
}

#[test]
fn the_kill_gives_the_party_the_rounded_amount_and_tells_the_killer() {
    let mut f = world(2500);
    with(|r| {
        r.rating = 2.0;
        r.table.insert((2, 3), 12.5);
        r.damager = KILLER;
    });
    f.add(KILLER, Creature::default());
    kill_experience(&mut f, DEAD).unwrap();
    // 12.5 up to 13 for the party (the pool, the player's AddExperience at 100%); the message
    // carries the float truncated (12); the note the rounded amount.
    assert_eq!(int(&f, at::XP_POOL), 13);
    assert_eq!(f.c(PC).xp, 2513);
    let told: Vec<&String> = f.calls.iter().filter(|c| c.starts_with("message") || c.starts_with("note")).collect();
    assert_eq!(told, ["message to 60: 50 12", "note 50 13"]);
}

#[test]
fn the_share_scales_by_the_members() {
    let mut f = world(2500);
    with(|r| {
        r.rating = 2.0;
        r.table.insert((2, 3), 10.0);
    });
    // Two members and npc.2da row 14's PercentXP 25: 1 + 2 x 0.25 = 1.5, 15 for the party.
    crate::set_dword(&mut f, at::MEMBER_COUNT, 2);
    f.npc_2da.insert(NPC_ROW_SHARE, 25);
    let _ = kill_experience(&mut f, DEAD);
    assert_eq!(int(&f, at::XP_POOL), 15);
    // No killer object: the player is told.
    assert!(f.calls.contains(&"message to 1: 50 15".to_string()));
}

#[test]
fn a_mine_stands_for_its_creator() {
    let mut f = world(2500);
    with(|r| {
        r.rating = 2.0;
        r.table.insert((2, 3), 4.0);
        r.damager = MINE;
        r.objects.push(MINE);
        r.triggers.insert(MINE, KILLER);
    });
    f.add(KILLER, Creature::default());
    kill_experience(&mut f, DEAD).unwrap();
    assert!(f.calls.contains(&"message to 60: 50 4".to_string()));
    // A mine with no creator: not a creature, the player is told.
    let mut f = world(2500);
    with(|r| {
        r.rating = 2.0;
        r.table.insert((2, 3), 4.0);
        r.damager = MINE;
        r.objects.push(MINE);
        r.triggers.insert(MINE, INVALID);
    });
    kill_experience(&mut f, DEAD).unwrap();
    assert!(f.calls.contains(&"message to 1: 50 4".to_string()));
}

#[test]
fn no_experience_for_the_pc_a_member_or_a_friend() {
    for setup in [0, 1, 2] {
        let mut f = world(2500);
        with(|r| {
            r.rating = 2.0;
            r.table.insert((2, 3), 10.0);
        });
        match setup {
            0 => with(|r| r.pc_flag = 1),
            1 => {
                // A member's creature (GetIsMember: an NPC's whose number is a member).
                crate::set_dword(&mut f, at::MEMBER_COUNT, 1);
                crate::set_dword(&mut f, at::MEMBERS, 4);
                crate::set_dword(&mut f, crate::element(at::NPC_OBJECTS, 4), DEAD);
            }
            _ => with(|r| r.reputation = HOSTILE_AT_MOST + 1),
        }
        kill_experience(&mut f, DEAD).unwrap();
        assert_eq!(int(&f, at::XP_POOL), 0, "setup {setup}");
        assert!(f.calls.is_empty(), "setup {setup}: {:?}", f.calls);
    }
    // A reputation of exactly 10 is an enemy's.
    let mut f = world(2500);
    with(|r| {
        r.rating = 2.0;
        r.table.insert((2, 3), 10.0);
        r.reputation = HOSTILE_AT_MOST;
    });
    kill_experience(&mut f, DEAD).unwrap();
    assert_eq!(int(&f, at::XP_POOL), 10);
}
