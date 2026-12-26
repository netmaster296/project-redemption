use std::collections::HashMap;
use std::ffi::CStr;

use super::field::*;
use super::*;

/// A creature with fields, the regeneration.2da the install ships (`tsl 2da regeneration`: no
/// SkillRankBons column, no default) and a log of every query and call in order.
#[derive(Default)]
struct Fake {
    fields: HashMap<Field, u32>,
    max: i16,
    current: i16,
    hold: u32,
    table: HashMap<&'static str, f32>,
    ranks: HashMap<u8, i8>,
    feats: Vec<u16>,
    effects: Vec<(u16, i32)>,
    area: bool,
    max_force: i16,
    rating: i32,
    form_weapon: u32,
    force_fraction: f32,
    log: Vec<String>,
    calls: Vec<Call>,
    client: bool,
    durations: HashMap<u8, u32>,
    target: u32,
    now: Vec<(u32, u32)>,
    rands: Vec<i32>,
    dead: bool,
    pc_level: Option<u8>,
    vp: f32,
}

impl Fake {
    fn regen() -> Fake {
        let mut f = Fake { area: true, client: true, target: INVALID, ..Fake::default() };
        for (k, v) in [
            ("TimePerHP", 6.0),
            ("OutOfCombatHPBase", 1.0),
            ("InCombatHPBase", 0.0),
            ("ConModBonus", 0.3),
            ("FPRegenTime", 90.0),
            ("OutOfCombatFPBase", 1.0),
            ("InCombatFPBase", 0.1),
            ("WisModBonus", 0.0),
        ] {
            f.table.insert(k, v);
        }
        f
    }
    fn with(mut self, field: Field, v: u32) -> Fake {
        self.put(field, v);
        self
    }
    /// A field by where it is, whatever width it was written with, cut to the width asked.
    fn field(&self, field: Field) -> u32 {
        let v = self.fields.iter().find(|(k, _)| k.base == field.base && k.offset == field.offset).map_or(0, |(_, v)| *v);
        field.fit(v)
    }
    fn put(&mut self, field: Field, v: u32) {
        self.fields.retain(|k, _| !(k.base == field.base && k.offset == field.offset));
        self.fields.insert(field, v);
    }
}

impl Regeneration for Fake {
    fn get(&mut self, f: Field) -> u32 {
        self.field(f)
    }
    fn set(&mut self, f: Field, value: u32) {
        self.log.push(format!("set {:x}", f.offset));
        self.put(f, value);
    }
    fn max_hit_points(&mut self) -> i16 {
        self.log.push("max".into());
        self.max
    }
    fn current_hit_points(&mut self) -> i16 {
        self.log.push("current".into());
        self.current
    }
    fn party_table_hold(&mut self) -> u32 {
        self.log.push("party".into());
        self.hold
    }
    fn regeneration(&mut self, column: &'static CStr) -> f32 {
        let name = column.to_str().unwrap();
        self.log.push(format!("2da {name}"));
        // A column the table hasn't: the default (none in regeneration.2da: 0.0).
        self.table.get(name).copied().unwrap_or(0.0)
    }
    fn skill_rank(&mut self, skill: u8) -> i8 {
        self.log.push(format!("rank {skill}"));
        self.ranks.get(&skill).copied().unwrap_or(0)
    }
    fn has_feat(&mut self, feat: u16) -> bool {
        self.log.push(format!("feat {feat:x}"));
        self.feats.contains(&feat)
    }
    fn effect_types(&mut self) -> Vec<u16> {
        self.effects.iter().map(|e| e.0).collect()
    }
    fn effect_integer(&mut self, index: usize) -> i32 {
        self.log.push(format!("integer {index}"));
        self.effects[index].1
    }
    fn has_area(&mut self) -> bool {
        self.log.push("area".into());
        self.area
    }
    fn max_force_points(&mut self) -> i16 {
        self.log.push("max force".into());
        self.max_force
    }
    fn force_rating_here(&mut self) -> i32 {
        self.log.push("rating".into());
        self.rating
    }
    fn form_weapon(&mut self) -> u32 {
        self.log.push("form weapon".into());
        self.form_weapon
    }
    /// steps (srv-cre-stats-rest's): the fraction takes the amount, floor (ceil
    /// below 0) comes back.
    fn add_force_fraction(&mut self, amount: f32) -> i16 {
        self.log.push(format!("fraction {:08x}", amount.to_bits()));
        let acc = (self.force_fraction as f64 + amount as f64) as f32;
        let whole = if acc < 0.0 { (acc as f64).ceil() } else { (acc as f64).floor() } as f32;
        let w = ftol(whole as f64) as i16;
        self.force_fraction = (acc as f64 - w as f64) as f32;
        w
    }
    fn call(&mut self, call: Call) {
        self.calls.push(call);
    }
}

#[test]
fn six_seconds_bring_back_one_point_and_keep_six_tenths() {
    // CON +2 x 0.3 + 1.0 out of combat = 1.6f; Treat Injury rank 4 x SkillRankBons (never found:
    // 0.0) adds nothing; 6000 ms / 1000 x f32(1 / 6.0) = 1.0000000298 -> 1.0f; x 1.6f = 1.6f.
    // : floor 1 whole point, 0.6f (0x3f19999a) left.
    let mut w = Fake { max: 50, current: 10, ..Fake::regen() }.with(CON_MODIFIER, 2).with(ELAPSED, 6000);
    w.ranks.insert(SKILL_TREAT_INJURY, 4);
    regenerate_hit_points(&mut w);
    assert_eq!(w.calls, vec![Call::SetCurrentHitPoints(11)]);
    assert_eq!(w.field(HIT_POINT_FRACTION), 0x3f19_999a);
    assert_eq!(
        w.log,
        [
            "max", "current", "party", "2da TimePerHP", "2da OutOfCombatHPBase", "2da ConModBonus", "2da SkillRankBons", "rank 7", "feat c4",
            "current", "set 1bc", "max"
        ]
    );
}

#[test]
fn a_droid_repairs_and_combat_takes_the_in_combat_base() {
    let mut w = Fake { max: 50, current: 10, ..Fake::regen() }.with(RACE, DROID_RACE).with(IN_COMBAT, 1).with(ELAPSED, 6000);
    regenerate_hit_points(&mut w);
    // InCombatHPBase 0.0, CON 0: the amount is 0.0 and nothing more is asked.
    assert!(w.log.contains(&"2da InCombatHPBase".to_string()) && w.log.contains(&"rank 5".to_string()));
    assert!(w.calls.is_empty());
    assert_eq!(w.log.iter().filter(|l| *l == "current").count(), 1);
    // Combat kind 2 counts as out of combat.
    let mut w = Fake { max: 50, current: 10, ..Fake::regen() }.with(IN_COMBAT, 1).with(COMBAT_KIND, 2).with(ELAPSED, 6000);
    regenerate_hit_points(&mut w);
    assert_eq!(w.calls, vec![Call::SetCurrentHitPoints(11)]);
}

#[test]
fn every_regeneration_effect_doubles_the_base() {
    // 1.0 doubled twice (the flag is cleared at the top of each turn): 4.0 a second.
    let mut w = Fake { max: 50, current: 10, ..Fake::regen() }.with(ELAPSED, 6000);
    w.effects = vec![(EFFECT_REGENERATE_HIT_POINTS, 7), (3, 0), (EFFECT_REGENERATE_HIT_POINTS, 9)];
    regenerate_hit_points(&mut w);
    assert_eq!(w.calls, vec![Call::SetCurrentHitPoints(14)]);
    assert!(w.log.contains(&"integer 0".to_string()) && w.log.contains(&"integer 2".to_string()) && !w.log.contains(&"integer 1".to_string()));
}

#[test]
fn the_maximum_caps_and_the_party_table_or_a_full_creature_stop_it() {
    let mut w = Fake { max: 12, current: 10, ..Fake::regen() }.with(ELAPSED, 60_000);
    w.feats.push(FEAT_HIT_POINT_REGENERATION);
    regenerate_hit_points(&mut w);
    // Above the maximum: GetMaxHitPoints is asked a third time for the value.
    assert_eq!(w.calls, vec![Call::SetCurrentHitPoints(12)]);
    assert_eq!(w.log.iter().filter(|l| *l == "max").count(), 3);
    let mut w = Fake { max: 12, current: 12, ..Fake::regen() }.with(ELAPSED, 6000);
    regenerate_hit_points(&mut w);
    assert_eq!(w.log, ["max", "current"]);
    let mut w = Fake { max: 12, current: 3, hold: 1, ..Fake::regen() }.with(ELAPSED, 6000);
    regenerate_hit_points(&mut w);
    assert_eq!(w.log, ["max", "current", "party"]);
    assert!(w.calls.is_empty());
}

#[test]
fn hit_points_never_set_below_one_and_a_tiny_time_is_one_ten_thousandth() {
    // TimePerHP 0 -> 1e-4f; 1 / 1e-4f = 9999.99974... kept (at least 1e-4); a negative base
    // (CON -5 x 0.3) drives the total below 1.
    let mut w = Fake { max: 50, current: 2, ..Fake::regen() }.with(CON_MODIFIER, (-5i8) as u8 as u32).with(ELAPSED, 1000);
    w.table.insert("TimePerHP", 0.0);
    regenerate_hit_points(&mut w);
    assert_eq!(w.calls, vec![Call::SetCurrentHitPoints(1)]);
}

#[test]
fn the_hit_point_fraction_floors_and_keeps_the_rest() {
    assert_eq!(add_hit_point_fraction(0.0, 1.6), (f32::from_bits(0x3f19_999a), 1));
    let (left, whole) = add_hit_point_fraction(0.75, 0.5);
    assert_eq!((left.to_bits(), whole), (0.25f32.to_bits(), 1));
    // Negative: floor -1, the fraction 0.5 (0x3f000000).
    let (left, whole) = add_hit_point_fraction(0.0, -0.5);
    assert_eq!((left.to_bits(), whole), (0x3f00_0000, -1));
}

#[test]
fn force_comes_back_up_to_the_cap() {
    // FPRegenTime 1.0: base 1.0 / 1.0 x the cap 20 = 20.0f; 1000 ms x 0.001f x 20 =
    // 20.00000095 -> 20.0f; 5 + 20 = 25, capped at 20.
    let mut w = Fake { max_force: 20, ..Fake::regen() }.with(FORCE_POINTS, 5).with(ELAPSED, 1000).with(ALIGNMENT, 50);
    w.table.insert("FPRegenTime", 1.0);
    regenerate_force(&mut w);
    assert_eq!(w.field(FORCE_POINTS), 20);
    assert_eq!(
        w.log,
        [
            "area", "max force", "rating", "2da FPRegenTime", "2da OutOfCombatFPBase", "2da WisModBonus", "feat 8f", &format!("fraction {:08x}", 20f32.to_bits()),
            "set 130"
        ]
    );
}

#[test]
fn force_bonus_is_not_folded_into_base_force_points() {
    // FORCE_BONUS = 3 raises the total cap to 23 (affecting regen rate), but regeneration
    // only adds the regenerated delta (+1) onto base FORCE_POINTS (5 -> 6, clamped to max 20)
    // instead of folding FORCE_BONUS back into FORCE_POINTS every tick.
    let mut w = Fake { max_force: 20, ..Fake::regen() }.with(FORCE_POINTS, 5).with(FORCE_BONUS, 3).with(ELAPSED, 1000).with(ALIGNMENT, 50);
    w.table.insert("FPRegenTime", 23.0);
    regenerate_force(&mut w);
    assert_eq!(w.field(FORCE_POINTS), 6);
    assert_eq!(w.field(FORCE_BONUS), 3);
}

#[test]
fn alignment_and_the_room_rating_move_the_force_base() {
    // Light (60+): 1.0 + 10 x 1.0 / 100 = 1.1f; dark (40-): 0.9f. FPRegenTime 1, cap 10, 1000 ms:
    // 1.1f x 10 = 11.000000238 -> 11.0f (then x 1.0000000475 -> 11.0f); 0.9f x 10 -> 9.0f.
    for (alignment, expect) in [(60u32, 11u32), (40, 9), (50, 10)] {
        let mut w = Fake { max_force: 100, rating: 10, ..Fake::regen() }.with(ELAPSED, 1000).with(ALIGNMENT, alignment);
        w.table.insert("FPRegenTime", 10.0);
        regenerate_force(&mut w);
        assert_eq!(w.field(FORCE_POINTS), expect, "GoodEvil {alignment}");
    }
}

#[test]
fn the_forms_change_the_force_base_in_combat() {
    let run = |form: u32, weapon: u32| {
        let mut w = Fake { max_force: 100, form_weapon: weapon, ..Fake::regen() }.with(ELAPSED, 1000).with(ALIGNMENT, 50).with(IN_COMBAT, 1).with(CURRENT_FORM, form);
        w.table.insert("FPRegenTime", 10.0);
        regenerate_force(&mut w);
        (w.field(FORCE_POINTS), w.log)
    };
    // 0x107 with the weapon: OutOfCombatFPBase x 0.3 -> 0.3f x 10 = 3.0000001 -> 3.
    let (points, log) = run(FORM_0X107, 1);
    assert_eq!(points, 3);
    assert!(log.contains(&"form weapon".to_string()));
    // 0x107 without it: InCombatFPBase 0.1 x 10 -> 1.
    assert_eq!(run(FORM_0X107, 0).0, 1);
    // 0x10b: x 0.6 -> 6; 0x109: 0.1 + 0.5 -> 6.
    assert_eq!(run(FORM_0X10B, 0).0, 6);
    assert_eq!(run(FORM_0X109, 0).0, 6);
}

#[test]
fn force_needs_an_area_and_a_maximum() {
    let mut w = Fake { area: false, max_force: 10, ..Fake::regen() }.with(ELAPSED, 1000);
    regenerate_force(&mut w);
    assert_eq!(w.log, ["area"]);
    let mut w = Fake { max_force: 0, ..Fake::regen() }.with(ELAPSED, 1000);
    regenerate_force(&mut w);
    assert_eq!(w.log, ["area", "max force"]);
}

#[test]
fn force_effects_add_their_percentage() {
    // InCombatFPBase... out of combat: 1.0 + 50 / 100 = 1.5f, x 10 = 15.
    let mut w = Fake { max_force: 100, ..Fake::regen() }.with(ELAPSED, 1000).with(ALIGNMENT, 50);
    w.table.insert("FPRegenTime", 10.0);
    w.effects = vec![(EFFECT_REGENERATE_FORCE, 50)];
    regenerate_force(&mut w);
    assert_eq!(w.field(FORCE_POINTS), 15);
}

// --- the timers ---

impl Timers for Fake {
    fn get(&mut self, f: Field) -> u32 {
        self.field(f)
    }
    fn set(&mut self, f: Field, value: u32) {
        self.log.push(format!("set {:x}", f.offset));
        self.put(f, value);
    }
    fn client_object(&mut self) -> bool {
        self.log.push("client".into());
        self.client
    }
    fn has_area(&mut self) -> bool {
        self.log.push("area".into());
        self.area
    }
    fn duration(&mut self, row: u8) -> Option<u32> {
        self.log.push(format!("duration {row}"));
        self.durations.get(&row).copied()
    }
    fn target_within_30(&mut self) -> u32 {
        self.log.push("target".into());
        self.target
    }
    fn call(&mut self, call: Call) {
        self.calls.push(call);
    }
}

#[test]
fn the_excited_state_counts_down_and_turns_the_music_off() {
    let mut w = Fake::regen().with(EXCITED, 500).with(ELAPSED, 200).with(AREA_MUSIC, 1);
    update_excited_state_timer(&mut w);
    assert_eq!(w.field(EXCITED), 300);
    assert!(w.calls.is_empty());
    // Equal runs out (`ja` only for more).
    let mut w = Fake::regen().with(EXCITED, 200).with(ELAPSED, 200).with(AREA_MUSIC, 1);
    update_excited_state_timer(&mut w);
    assert_eq!(w.field(EXCITED), 0);
    assert_eq!(w.calls, vec![Call::BattleMusic(0)]);
    assert_eq!(w.log, ["set 3c4", "client", "area"]);
    // Without a client object, nothing more.
    let mut w = Fake { client: false, ..Fake::regen() }.with(EXCITED, 10).with(ELAPSED, 200).with(AREA_MUSIC, 1);
    update_excited_state_timer(&mut w);
    assert!(w.calls.is_empty());
}

#[test]
fn excitement_takes_a_longer_duration_and_the_music_wants_a_target() {
    let mut w = Fake::regen().with(EXCITED, 100).with(AREA_MUSIC, 1);
    w.durations.insert(1, 3000);
    excite(&mut w, 1);
    assert_eq!(w.field(EXCITED), 3000);
    assert!(w.calls.is_empty(), "no target within 30 m");
    w.target = 0x42;
    w.put(EXCITED, 100);
    excite(&mut w, 1);
    assert_eq!(w.calls, vec![Call::BattleMusic(1)]);
    // Not longer (`jbe`), or not found: nothing.
    let mut w = Fake::regen().with(EXCITED, 3000);
    w.durations.insert(1, 3000);
    excite(&mut w, 1);
    excite(&mut w, 2);
    assert_eq!(w.log, ["duration 1", "duration 2"]);
}

#[test]
fn reset_update_times_writes_the_three_pairs_in_order() {
    let mut w = Fake::regen();
    reset_update_times(&mut w, 3, 4);
    assert_eq!(w.log, ["set 390", "set 394", "set 3c8", "set 3cc", "set ac", "set b0"]);
    for (d, m) in [(HEARTBEAT_DAY, HEARTBEAT_MS), (PERCEPTION_DAY, PERCEPTION_MS), (UPDATE_TIME_AC, UPDATE_TIME_B0)] {
        assert_eq!((w.field(d), w.field(m)), (3, 4));
    }
}

// --- SpawnInHeartbeatPerception ---

impl SpawnIn for Fake {
    fn get(&mut self, f: Field) -> u32 {
        self.field(f)
    }
    fn set(&mut self, f: Field, value: u32) {
        self.put(f, value);
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.now.remove(0)
    }
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32), out: &mut (u32, u32)) {
        let (a, b) = (a.0 as u64 * 86_400_000 + a.1 as u64, b.0 as u64 * 86_400_000 + b.1 as u64);
        if a >= b {
            *out = (((a - b) / 86_400_000) as u32, ((a - b) % 86_400_000) as u32);
        }
    }
    fn dead(&mut self) -> bool {
        self.dead
    }
    fn held_script(&mut self, row: u8) -> Vec<u8> {
        format!("held{row}").into_bytes()
    }
    fn rand(&mut self) -> i32 {
        self.rands.remove(0)
    }
    fn has_area(&mut self) -> bool {
        self.area
    }
    fn call(&mut self, call: Call) {
        self.calls.push(call);
    }
}

#[test]
fn the_first_update_spawns_beats_and_perceives() {
    let mut w = Fake { now: vec![(1, 5000), (1, 5000)], rands: vec![1300, 450, 77], ..Fake::regen() }.with(HELD, 2);
    spawn_in_heartbeat_perception(&mut w, 1);
    assert_eq!(
        w.calls,
        vec![
            Call::ScaleAtSpawn,
            Call::RunScript(8),
            Call::RunScript(0),
            Call::RunNamedScript(b"held2".to_vec()),
            Call::CleanInvitationLists,
            Call::UpdateVisibleList(1),
            Call::UpdateVisibleList(2),
        ]
    );
    // 3000 + 1300 % 1200; 300 + 450 % 400; 77 % 50.
    assert_eq!((w.field(HEARTBEAT_INTERVAL), w.field(PARTY_PERCEPTION_INTERVAL), w.field(PERCEPTION_COUNT)), (3100, 350, 27));
    assert_eq!((w.field(HEARTBEAT_DAY), w.field(HEARTBEAT_MS), w.field(PERCEPTION_MS), w.field(SPAWNED)), (1, 5000, 5000, 1));
}

#[test]
fn a_spawned_creature_waits_for_its_interval() {
    // Heartbeat at 1:5000 with 3100 to wait: at 1:7000 (2000 ms) nothing beats; the party
    // perception is 4000 ms from (0: a whole day and more) - but the comparison reads the
    // milliseconds only (7000); the full one 2000 ms from 1:5000 is not due.
    let mut w = Fake { now: vec![(1, 7000), (1, 7000)], rands: vec![500], ..Fake::regen() }
        .with(SPAWNED, 1)
        .with(HEARTBEAT_DAY, 1)
        .with(HEARTBEAT_MS, 5000)
        .with(HEARTBEAT_INTERVAL, 3100)
        .with(PERCEPTION_DAY, 1)
        .with(PERCEPTION_MS, 5000);
    spawn_in_heartbeat_perception(&mut w, 1);
    assert_eq!(w.calls, vec![Call::UpdateVisibleList(1)]);
    assert_eq!(w.field(PARTY_PERCEPTION_INTERVAL), 300 + 500 % 400);
    // The heartbeat's count went up but no AI level and 1 < 3100 / 64.
    let mut w = Fake { now: vec![(1, 9000), (1, 9000)], rands: vec![], ..Fake::regen() }
        .with(SPAWNED, 1)
        .with(PARTY_MEMBER, 1)
        .with(HEARTBEAT_DAY, 1)
        .with(HEARTBEAT_MS, 5000)
        .with(HEARTBEAT_INTERVAL, 3100)
        .with(PERCEPTION_DAY, 1)
        .with(PERCEPTION_MS, 9000);
    spawn_in_heartbeat_perception(&mut w, 1);
    assert!(w.calls.is_empty());
    assert_eq!(w.field(HEARTBEAT_COUNT), 1);
}

#[test]
fn an_area_without_players_sends_a_creature_with_an_ai_level_to_zero() {
    let mut w = Fake { now: vec![(1, 9000), (1, 9000)], rands: vec![5, 6], ..Fake::regen() }
        .with(SPAWNED, 1)
        .with(PARTY_MEMBER, 1)
        .with(AI_LEVEL, 1)
        .with(HEARTBEAT_DAY, 1)
        .with(HEARTBEAT_MS, 1000)
        .with(HEARTBEAT_INTERVAL, 3000)
        .with(PERCEPTION_DAY, 1)
        .with(PERCEPTION_MS, 1000);
    w.dead = true;
    spawn_in_heartbeat_perception(&mut w, 1);
    // Dead: no heartbeat script; the party member's full update is mode 0.
    assert_eq!(w.calls, vec![Call::UpdateVisibleList(0), Call::SetAiLevel(0)]);
}

#[test]
fn the_held_rows_follow_the_jump_table() {
    // bytes: 0 1 3 3 3 3 3 3 3 3 2 3 3 3 3 0 into [3, 2, 1, none].
    let rows: Vec<u8> = (1..=16).map(held_row).collect();
    assert_eq!(rows, [3, 2, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 3]);
}


impl SpawnScale for Fake {
    fn get(&mut self, f: Field) -> u32 {
        self.field(f)
    }
    fn set(&mut self, f: Field, value: u32) {
        self.log.push(format!("set {:x}", f.offset));
        self.put(f, value);
    }
    fn pc_level(&mut self) -> Option<u8> {
        self.pc_level
    }
    fn vp_mult(&mut self, row: u8) -> f32 {
        self.log.push(format!("vp {row}"));
        self.vp
    }
    fn max_hit_points(&mut self) -> i16 {
        self.max
    }
    fn call(&mut self, call: Call) {
        self.calls.push(call);
    }
}

#[test]
fn the_spawn_scales_the_base_hit_points_by_vpmult() {
    // Level 10: max(9, 1) - 1 = 8; ftol(8 x 0.5) + 1 = 5; 20 x 5 = 100.
    let mut w = Fake { pc_level: Some(10), vp: 0.5, max: 100, ..Fake::regen() }.with(MULTIPLIER_SET, 3).with(BASE_MAX_HIT_POINTS, 20);
    assert!(scale_at_spawn(&mut w));
    assert_eq!((w.field(BASE_MAX_HIT_POINTS), w.field(PC_LEVEL_AT_SPAWN)), (100, 10));
    assert_eq!(w.log, ["set 251", "vp 3", "set e4"]);
    assert_eq!(w.calls, vec![Call::SetCurrentHitPoints(100)]);
    // No MultiplierSet, or a party member: nothing.
    let mut w = Fake { pc_level: Some(10), ..Fake::regen() }.with(MULTIPLIER_SET, 3).with(PARTY_MEMBER, 1);
    assert!(scale_at_spawn(&mut w));
    assert!(w.log.is_empty());
    // G_PC_LEVEL unread: declined.
    let mut w = Fake::regen().with(MULTIPLIER_SET, 3);
    assert!(!scale_at_spawn(&mut w));
}

#[test]
fn a_flagged_party_member_in_the_list_answers_one() {
    let entries = [(1, 0), (2, 1), (3, 1)];
    assert_eq!(party_member_listed(&entries, 3, |id| Some(id == 3)), 1);
    assert_eq!(party_member_listed(&entries, 2, |id| Some(id == 3)), 0, "past the count");
    assert_eq!(party_member_listed(&entries, 3, |id| Some(id == 1)), 0, "flag bit 0 clear");
}

// --- the errands ---

#[derive(Default)]
struct Errandy {
    fields: HashMap<u16, u32>,
    player: Option<u32>,
    calls: Vec<Errand>,
}

impl Errands for Errandy {
    fn get(&mut self, f: Field) -> u32 {
        f.fit(self.fields.get(&f.offset).copied().unwrap_or(0))
    }
    fn module_id(&mut self) -> u32 {
        0x7f00_0001
    }
    fn client_player(&mut self) -> Option<u32> {
        self.player
    }
    fn call(&mut self, e: Errand) {
        self.calls.push(e);
    }
}

#[test]
fn action_0x35_needs_a_commandable_creature_and_sends_event_11_or_4() {
    let mut w = Errandy::default();
    assert_eq!(queue_0x35(&mut w, 0), 0);
    assert!(w.calls.is_empty());
    w.fields.extend([(0xec, 1), (0x04, 9), (0x16, 0x1_0005)]);
    assert_eq!(queue_0x35(&mut w, 0), 1);
    assert_eq!(
        w.calls,
        vec![
            Errand::AddAction { kind: 0x35, group: 0xffff },
            Errand::Fun53fba0(5, 0),
            Errand::AddEventDeltaTime { ms: 2000, caller: 9, object: 9, event: 11, data: 0 }
        ]
    );
    w.calls.clear();
    queue_0x35(&mut w, 0x44);
    assert_eq!(w.calls[2], Errand::AddEventDeltaTime { ms: 2000, caller: 9, object: 9, event: 4, data: 0x44 });
}

#[test]
fn a_broken_rest_tells_the_module_for_a_pc() {
    let mut w = Errandy::default();
    w.fields.insert(0x04, 9);
    rest_broken_off(&mut w, 0x11);
    assert_eq!(w.calls, vec![Errand::SetAnimation(10000), Errand::SendFeedbackMessage(0x11), Errand::SetActivity(8, 0)]);
    w.calls.clear();
    w.fields.insert(0x10e8, 1);
    rest_broken_off(&mut w, 0x11);
    assert_eq!(w.calls[3], Errand::ScriptEventAbsolute { script_event: 0x23, integer: 3, caller: 9, object: 0x7f00_0001, event: 10 });
    assert_eq!(w.calls[4], Errand::StopGuiTimingBar);
}

#[test]
fn the_floaty_data_goes_to_the_client_of_the_creature() {
    let mut w = Errandy::default();
    w.fields.insert(0x04, 9);
    display_floaty_data_to_self(&mut w, 7);
    assert!(w.calls.is_empty(), "no client object");
    w.player = Some(3);
    display_floaty_data_to_self(&mut w, 7);
    assert_eq!(w.calls, vec![Errand::FloatyData { player: 3, object: 9, value: 7 }]);
}

#[test]
fn the_follow_slot_reset_writes_in_order() {
    let mut seen = Vec::new();
    reset_follow_slot(|o, v| seen.push((o, v)));
    let offsets: Vec<u16> = seen.iter().map(|w| w.0).collect();
    assert_eq!(offsets, [4, 0x34, 0x44, 0x48, 0x68, 0xc, 0x10, 0x14, 0x18, 0x1c, 0x20, 0x28, 0x2c, 0x30, 0x4c, 0x50, 0x54, 0x58, 0x80, 0x84]);
    assert_eq!(seen[15], (0x50, 1.0f32.to_bits()));
    assert_eq!(seen[19], (0x84, 0x1b2c7));
}

#[test]
fn restart_heartbeat_keeps_the_world_time_now() {
    let mut w = Fake { now: vec![(7, 1234)], ..Fake::default() };
    restart_heartbeat(&mut w);
    assert_eq!((w.field(HEARTBEAT_DAY), w.field(HEARTBEAT_MS)), (7, 1234));
    assert!(w.now.is_empty());
}

#[test]
fn spawn_in_heartbeat_perception_persists_timestamp_so_it_throttles() {
    let mut w = Fake {
        now: vec![(1, 5000), (1, 5000), (1, 5100), (1, 5100)],
        rands: vec![10, 20, 30],
        ..Fake::regen()
    }
    .with(SPAWNED, 1)
    .with(PARTY_MEMBER, 0)
    .with(HEARTBEAT_DAY, 1)
    .with(HEARTBEAT_MS, 5000)
    .with(HEARTBEAT_INTERVAL, 6000)
    .with(PERCEPTION_DAY, 1)
    .with(PERCEPTION_MS, 5000)
    .with(PARTY_PERCEPTION_DAY, 1)
    .with(PARTY_PERCEPTION_MS, 1000)
    .with(PARTY_PERCEPTION_INTERVAL, 500);
    // 4000ms elapsed >= 500ms: runs UpdateVisibleList(1) and MUST persist (1, 5000).
    spawn_in_heartbeat_perception(&mut w, 1);
    assert_eq!((w.field(PARTY_PERCEPTION_DAY), w.field(PARTY_PERCEPTION_MS)), (1, 5000));
    let count_after_first = w.calls.iter().filter(|c| matches!(c, Call::UpdateVisibleList(1))).count();
    assert_eq!(count_after_first, 1);
    // 100ms later (< new interval >= 300ms): must NOT run UpdateVisibleList(1) again!
    spawn_in_heartbeat_perception(&mut w, 1);
    let count_after_second = w.calls.iter().filter(|c| matches!(c, Call::UpdateVisibleList(1))).count();
    assert_eq!(count_after_second, 1);
}
