use super::*;
use crate::area_runtime::list::{Cast, Event, Found};
use std::collections::HashMap;

#[derive(Default)]
struct Area {
    bytes: HashMap<usize, u8>,
    fields: HashMap<usize, u32>,
    now: (u32, u32),
    rolls: Vec<i32>,
    players: Vec<u32>,
    list: Vec<u32>,
    objects: HashMap<u32, Found>,
    clients: Vec<u32>,
    radius: f32,
    calls: Vec<String>,
    safe: Vec<u32>,
    door: Option<[f32; 3]>,
    placeable: Option<[f32; 3]>,
    found_place: Option<[f32; 3]>,
    traps: Vec<u32>,
    triggers: HashMap<u32, (u32, u32)>,
    appearances: HashMap<u32, u16>,
    heads: HashMap<u16, i32>,
}

impl Fields for Area {
    fn byte(&self, at: usize) -> u8 {
        self.bytes.get(&at).copied().unwrap_or(0)
    }
    fn set_byte(&mut self, at: usize, v: u8) {
        self.calls.push(format!("byte {at:#x} = {v:#x}"));
        self.bytes.insert(at, v);
    }
    fn field(&self, at: usize) -> u32 {
        if at == at::OBJECT_COUNT {
            return self.list.len() as u32;
        }
        if at == at::TRAP_COUNT {
            return self.traps.len() as u32;
        }
        self.fields.get(&at).copied().unwrap_or(0)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        self.calls.push(format!("field {at:#x} = {v}"));
        self.fields.insert(at, v);
    }
}

impl Weather for Area {
    fn players_here(&mut self) -> Vec<u32> {
        self.players.clone()
    }
    fn send_weather(&mut self, player: u32, kind: u8, started: u32, chance: u8) {
        self.calls.push(format!("weather to {player}: {kind} {started} {chance}"));
    }
}

impl Update for Area {
    fn world_time(&mut self) -> (u32, u32) {
        self.now
    }
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        // One day of 300000 ms is plenty here.
        let (a, b) = (a.0 as u64 * 1_000_000 + a.1 as u64, b.0 as u64 * 1_000_000 + b.1 as u64);
        (a >= b).then(|| (0, (a - b) as u32))
    }
    fn rand(&mut self) -> i32 {
        self.calls.push("rand".into());
        self.rolls.remove(0)
    }
    fn run_heartbeat(&mut self) {
        self.calls.push("heartbeat".into());
    }
}

impl Objects for Area {
    fn field(&self, at: usize) -> u32 {
        Fields::field(self, at)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        Fields::set_field(self, at, v)
    }
    fn id_at(&self, i: i32) -> u32 {
        self.list[i as usize]
    }
    fn set_id_at(&mut self, i: i32, id: u32) {
        self.list[i as usize] = id;
    }
    fn remove_first(&mut self, _: u32) {}
    fn insert(&mut self, id: u32, at: i32) {
        self.list.insert(at as usize, id);
    }
    fn push(&mut self, id: u32) {
        self.list.push(id);
    }
    fn object(&self, id: u32) -> Option<Found> {
        self.objects.get(&id).copied()
    }
    fn cast(&self, _: u32, _: Cast) -> bool {
        false
    }
    fn get_dead(&self, _: u32) -> bool {
        false
    }
    fn client_object(&self, id: u32) -> bool {
        self.clients.contains(&id)
    }
    fn load_from_save_game(&self) -> u32 {
        0
    }
    fn post_event(&mut self, _: Event) {}
    fn set_ai_level(&mut self, _: u32, _: u32) {}
    fn door_heartbeat_len(&self, _: u32) -> i32 {
        0
    }
    fn door_static(&self, _: u32) -> u32 {
        0
    }
    fn placeable_static(&self, _: u32) -> u32 {
        0
    }
    fn delete_object(&mut self, _: u32) {}
}

impl VisualEffects for Area {
    fn vfx_radius(&self, _: u16) -> f32 {
        self.radius
    }
    fn send_visual_effect(&mut self, id: u32, vfx: u16, _: [f32; 3]) {
        self.calls.push(format!("vfx {vfx} to {id}"));
    }
}

impl OutOfTheWay for Area {
    fn creature(&self, id: u32) -> Option<Standing> {
        self.objects.get(&id).filter(|o| o.kind == 5).map(|o| Standing { id, position: o.position.map(f32::from_bits) })
    }
    fn test_safe_location_point(&mut self, c: &Standing, _: [f32; 3]) -> bool {
        self.calls.push(format!("safe? {}", c.id));
        self.safe.contains(&c.id)
    }
    fn door_nearest_point(&mut self, object: u32, _: [f32; 3]) -> Option<[f32; 3]> {
        self.calls.push(format!("door {object}"));
        self.door
    }
    fn placeable_nearest_action_point(&mut self, object: u32, _: [f32; 3]) -> Option<[f32; 3]> {
        self.calls.push(format!("placeable {object}"));
        self.placeable
    }
    fn compute_safe_location(&mut self, c: &Standing, target: [f32; 3]) -> Option<[f32; 3]> {
        self.calls.push(format!("compute {} from {target:?}", c.id));
        self.found_place
    }
    fn set_position(&mut self, c: &Standing, place: [f32; 3]) {
        self.calls.push(format!("move {} to {place:?}", c.id));
    }
}

impl Heads for Area {
    fn creature_appearance(&self, id: u32) -> Option<u16> {
        self.appearances.get(&id).copied()
    }
    fn normal_head(&self, appearance: u16) -> i32 {
        self.heads.get(&appearance).copied().unwrap_or(-1)
    }
    fn mark_head(&mut self, id: u32) {
        self.calls.push(format!("head {id}"));
    }
}

impl Mines for Area {
    fn trap_at(&self, i: i32) -> u32 {
        self.traps[i as usize]
    }
    fn trigger(&self, id: u32) -> Option<(u32, u32)> {
        self.triggers.get(&id).copied()
    }
}

impl Party for Area {
    fn unstealth_party(&mut self) {
        self.calls.push("unstealth".into());
    }
    fn has_party_table(&self) -> bool {
        true
    }
    fn give_party_xp(&mut self, xp: u32) {
        self.calls.push(format!("party xp {xp}"));
    }
    fn stealth_xp_feedback(&mut self, xp: u32) {
        self.calls.push(format!("feedback {xp}"));
    }
    fn is_creature(&self, id: u32) -> bool {
        id == 5
    }
}

impl Input for Area {
    fn set_input_active(&mut self, active: u32, keep: u32) {
        self.calls.push(format!("input {active} {keep}"));
    }
}

impl ClientArea for Area {
    fn client_area_of(&mut self, id: u32) -> u32 {
        self.calls.push(format!("client area of {id:#x}"));
        0x5000
    }
    fn attach(&mut self, client: u32) {
        self.calls.push(format!("attach {client:#x}"));
    }
}

fn outdoor() -> Area {
    let mut a = Area::default();
    a.bytes.insert(at::WEATHER_OVERRIDE, NONE);
    a.fields.insert(at::ID, 0x77);
    a
}

#[test]
fn the_first_update_rolls_the_weather_and_stores_the_heartbeat_time_without_running_it() {
    let mut a = outdoor();
    a.bytes.insert(at::CHANCE_RAIN, 30);
    a.now = (3, 1000);
    a.rolls = vec![1229];
    a.players = vec![41];
    // 1229 % 100 = 29 < 30: rain starts and goes to the area's player; the countdown is set.
    assert_eq!(ai_update(&mut a), Ok(1));
    assert_eq!(
        a.calls,
        [
            "field 0x23c = 3",
            "field 0x240 = 1000",
            "rand",
            "byte 0x230 = 0x1",
            "field 0x234 = 1",
            "weather to 41: 1 1 30",
            "byte 0x245 = 0x1",
            "field 0x238 = 300000",
            "field 0x140 = 3",
            "field 0x144 = 1000",
        ]
    );
    // 2 s on: the countdown runs down; no heartbeat yet.
    a.calls.clear();
    a.now = (3, 3000);
    assert_eq!(ai_update(&mut a), Ok(0));
    assert_eq!(a.calls, ["field 0x23c = 3", "field 0x240 = 3000", "field 0x238 = 298000"]);
    // 6 s after the stored time (whose time of day isn't 0): the script runs.
    a.calls.clear();
    a.now = (3, 7000);
    assert_eq!(ai_update(&mut a), Ok(1));
    assert_eq!(a.calls, ["field 0x23c = 3", "field 0x240 = 7000", "field 0x238 = 294000", "heartbeat", "field 0x140 = 3", "field 0x144 = 7000"]);
}

#[test]
fn a_roll_at_or_over_the_chance_stops_a_started_weather_and_snow_decides_without_rain() {
    let mut a = outdoor();
    a.bytes.insert(at::CHANCE_SNOW, 50);
    a.bytes.insert(at::CHANCE_LIGHTNING, 90);
    a.fields.insert(at::WEATHER_STARTED, 1);
    a.bytes.insert(at::WEATHER_SENT, SNOW);
    a.now = (0, 10);
    a.rolls = vec![150];
    ai_update(&mut a).unwrap();
    // 50 is not under 50: stopped with snow's type (lightning's chance is never looked at).
    assert_eq!(a.bytes[&at::WEATHER], SNOW);
    assert_eq!(a.fields[&at::WEATHER_STARTED], 0);
    assert_eq!(a.bytes[&at::WEATHER_SENT], 0);
    // Under the chance while started: nothing changes, nothing is sent.
    a.fields.insert(at::WEATHER_TIMER, 0);
    a.fields.insert(at::WEATHER_STARTED, 1);
    a.calls.clear();
    a.rolls = vec![10];
    ai_update(&mut a).unwrap();
    assert!(!a.calls.iter().any(|c| c.starts_with("weather") || c.starts_with("byte")), "{:?}", a.calls);
    // A script's weather, or an interior: no roll at all.
    for (override_, flags) in [(1u8, 0u32), (NONE, 1)] {
        let mut a = outdoor();
        a.bytes.insert(at::WEATHER_OVERRIDE, override_);
        a.fields.insert(at::FLAGS, flags);
        a.bytes.insert(at::CHANCE_RAIN, 100);
        ai_update(&mut a).unwrap();
        assert!(!a.calls.iter().any(|c| c == "rand"));
    }
}

#[test]
fn a_last_update_after_now_leaves_the_countdown_unknown() {
    let mut a = outdoor();
    a.fields.insert(at::UPDATE_DAY, 9);
    a.fields.insert(at::WEATHER_TIMER, 500);
    a.now = (3, 0);
    assert!(ai_update(&mut a).is_err());
    // With the countdown at 0 the roll doesn't need it, and the heartbeat's subtract gives it.
    let mut a = outdoor();
    a.fields.insert(at::UPDATE_DAY, 9);
    a.now = (3, 7000);
    a.rolls = vec![0];
    assert_eq!(ai_update(&mut a), Ok(1));
}

#[test]
fn set_current_weather_asks_what_the_clients_lack() {
    // The clients have what the area has: nothing.
    let mut a = outdoor();
    a.bytes.insert(at::WEATHER, RAIN);
    a.bytes.insert(at::WEATHER_SENT, RAIN);
    set_current_weather(&mut a, NONE, 1);
    assert!(a.calls.is_empty());
    // Sent rain while the area has snow: (2, 1); has none: rain stopped.
    for (current, want) in [(SNOW, "weather to 1: 2 1 0"), (0, "weather to 1: 1 0 0")] {
        let mut a = outdoor();
        a.players = vec![1];
        a.bytes.insert(at::WEATHER, current);
        a.bytes.insert(at::WEATHER_SENT, RAIN);
        set_current_weather(&mut a, NONE, 1);
        assert_eq!(a.calls[0], want);
    }
    // Sent snow: (1, 1) when the area rains, else snow stopped.
    for (current, want) in [(RAIN, "weather to 1: 1 1 0"), (0, "weather to 1: 2 0 0")] {
        let mut a = outdoor();
        a.players = vec![1];
        a.bytes.insert(at::WEATHER, current);
        a.bytes.insert(at::WEATHER_SENT, SNOW);
        set_current_weather(&mut a, NONE, 1);
        assert_eq!(a.calls[0], want);
    }
    // An interior: the area's type becomes 0xff and what was sent stops.
    let mut a = outdoor();
    a.players = vec![1];
    a.fields.insert(at::FLAGS, 1);
    a.bytes.insert(at::WEATHER, RAIN);
    a.bytes.insert(at::WEATHER_SENT, SNOW);
    set_current_weather(&mut a, NONE, 1);
    assert_eq!(a.calls, ["byte 0x230 = 0xff", "weather to 1: 2 0 0", "byte 0x245 = 0x0"]);
    // Nothing sent before (0) and 0xff asked: 0xff goes out as is, with the started given.
    let mut a = outdoor();
    a.players = vec![1, 2];
    a.bytes.insert(at::WEATHER, RAIN);
    set_current_weather(&mut a, NONE, 1);
    assert_eq!(a.calls, ["weather to 1: 255 1 0", "weather to 2: 255 1 0", "byte 0x245 = 0xff"]);
}

fn object(id: u32, kind: u8, p: [f32; 3]) -> Found {
    Found { id, kind, position: p.map(f32::to_bits), ai_level: 0 }
}

#[test]
fn a_visual_effect_reaches_the_players_within_its_radius() {
    let mut a = outdoor();
    a.radius = 2.0;
    // In x order: 1 at -260 (before x - r: the search starts after it), 4 a non-object (type 3:
    // skipped), 2 at 100 (in reach), 3 at 251 (within x + r, too far in y), 6 at 260 (past x + r:
    // the scan ends there, before 5).
    for (id, kind, p) in [(1, 5, [-260.0, 0.0, 0.0]), (2, 5, [100.0, 0.0, 0.0]), (3, 5, [251.0, 300.0, 0.0]), (4, 3, [50.0, 0.0, 0.0]), (5, 5, [300.0, 0.0, 0.0]), (6, 5, [260.0, 0.0, 0.0])] {
        a.objects.insert(id, object(id, kind, p));
    }
    a.list = vec![1, 4, 2, 3, 6, 5];
    a.clients = vec![1, 2, 3, 4, 5, 6];
    play_visual_effect(&mut a, 7, [0.0, 0.0, 0.0]);
    assert_eq!(a.calls, ["vfx 7 to 2"]);
}

#[test]
fn the_way_is_cleared_of_the_creatures_in_the_box_that_cannot_stand() {
    let mut a = outdoor();
    for (id, p) in [(1, [0.0, 0.0, 0.0]), (2, [5.0, 5.0, 0.0]), (3, [6.0, 50.0, 0.0]), (4, [7.0, 6.0, 0.0]), (5, [30.0, 5.0, 0.0])] {
        a.objects.insert(id, object(id, 5, p));
    }
    a.list = vec![1, 2, 3, 4, 5];
    a.safe = vec![4];
    a.found_place = Some([9.0, 9.0, 0.0]);
    a.door = Some([1.0, 2.0, 3.0]);
    // The box from (4, 4) to (8, 8), p at (6, 6): the scan starts at (6 - 4) - 3 = -1 (object
    // 1 at 0 is before... at 0 >= -1: it is the first), y within 1..11: 1 (y 0) out, 2 in, 3
    // (y 50) out, 4 in but safe, 5 at x 30 past 11: the end.
    clear_the_way(&mut a, [6.0, 6.0, 0.0], [4.0, 4.0, 0.0], [8.0, 8.0, 0.0], 99, true);
    assert_eq!(a.calls, ["safe? 2", "door 99", "compute 2 from [1.0, 2.0, 3.0]", "move 2 to [9.0, 9.0, 0.0]", "safe? 4"]);
    // Without `near`: a metre further from p. (5, 5) - (6, 6) normalized: (-1/sqrt2, ..).
    a.calls.clear();
    a.found_place = None;
    clear_the_way(&mut a, [6.0, 6.0, 0.0], [4.0, 4.0, 0.0], [8.0, 8.0, 0.0], 99, false);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let want = format!("compute 2 from {:?}", [5.0 - half, 5.0 - half, 0.0]);
    assert_eq!(a.calls[1], want);
    // `near` with neither a door nor a placeable: the target is the one before (here the
    // first: zeros).
    let mut b = outdoor();
    b.objects.insert(2, object(2, 5, [5.0, 5.0, 0.0]));
    b.list = vec![2];
    clear_the_way(&mut b, [6.0, 6.0, 0.0], [4.0, 4.0, 0.0], [8.0, 8.0, 0.0], 99, true);
    assert_eq!(b.calls, ["safe? 2", "door 99", "placeable 99", "compute 2 from [0.0, 0.0, 0.0]"]);

    // Negative X coordinates: low.x - CLEAR_MARGIN starts before the box instead of skipping it.
    let mut neg = outdoor();
    for (id, p) in [(1, [-60.0, 0.0, 0.0]), (2, [-50.0, 0.0, 0.0]), (3, [-40.0, 0.0, 0.0])] {
        neg.objects.insert(id, object(id, 5, p));
    }
    neg.list = vec![1, 2, 3];
    neg.found_place = Some([-45.0, 0.0, 0.0]);
    neg.door = Some([-49.0, 0.0, 0.0]);
    clear_the_way(&mut neg, [-50.0, 0.0, 0.0], [-52.0, -2.0, 0.0], [-48.0, 2.0, 0.0], 99, true);
    assert_eq!(
        neg.calls,
        ["safe? 2", "door 99", "compute 2 from [-49.0, 0.0, 0.0]", "move 2 to [-45.0, 0.0, 0.0]"]
    );
}

#[test]
fn normalize_is_walkmeshs() {
    assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    assert_eq!(normalize([3.0, 0.0, 4.0]), [0.6, 0.0, 0.8]);
}

#[test]
fn heads_mines_and_the_small_fields() {
    let mut a = outdoor();
    a.list = vec![1, 2, 3];
    a.appearances = HashMap::from([(1, 10), (3, 11)]);
    a.heads = HashMap::from([(10, 4), (11, 5)]);
    mark_heads(&mut a, 4);
    assert_eq!(a.calls, ["head 1"]);

    a.traps = vec![7, 8, 9, 10];
    a.triggers = HashMap::from([(7, (1, 1)), (8, (1, 0)), (9, (0, 1)), (10, (2, 3))]);
    assert_eq!(num_mines_set_by_player_party(&a), 2);
    assert!(player_can_set_mines(&a));
    a.traps = vec![7; 15];
    assert!(!player_can_set_mines(&a));

    let mut a = outdoor();
    a.bytes.insert(at::TRANS_NEXT_ID, 0xfe);
    assert_eq!(next_transition_pending_id(&mut a), 0xff);
    assert_eq!(next_transition_pending_id(&mut a), 1);
    a.calls.clear();
    set_transition_pending(&mut a, 1, 4);
    set_transition_pending(&mut a, 0, 0);
    assert_eq!(a.calls, ["field 0x2f8 = 1", "byte 0x2fd = 0x4", "input 0 1", "field 0x2f8 = 0", "byte 0x2fd = 0x0", "input 1 0"]);

    // The fog colour: each part times 255 truncated; 1.0 -> 255, 0.5 -> 127, NaN -> 0.
    set_sun_fog_color(&mut a, [1.0, 0.5, f32::NAN]);
    assert_eq!(a.fields[&at::SUN_FOG_COLOR], 0x00_7f_ff);
    set_sun_fog_color(&mut a, [0.0, 0.0, 0.999]);
    assert_eq!(a.fields[&at::SUN_FOG_COLOR], 0xfe_00_00);

    a.calls.clear();
    set_restrict_mode(&mut a, 2);
    set_restrict_mode(&mut a, 2);
    set_restrict_mode(&mut a, 0);
    assert_eq!(a.calls, ["unstealth", "field 0x2e4 = 2", "field 0x2e4 = 2", "field 0x2e4 = 0"]);

    set_stealth_xp_max(&mut a, 100);
    set_stealth_xp_current(&mut a, 250);
    assert_eq!(a.fields[&at::STEALTH_XP_CURRENT], 100);
    set_stealth_xp_max(&mut a, 40);
    assert_eq!((a.fields[&at::STEALTH_XP_MAX], a.fields[&at::STEALTH_XP_CURRENT]), (40, 40));
    a.fields.insert(at::STEALTH_XP_ENABLED, 1);
    a.calls.clear();
    award_stealth_xp(&mut a, 6);
    assert!(a.calls.is_empty(), "not a creature");
    award_stealth_xp(&mut a, 5);
    assert_eq!(a.calls, ["party xp 40", "feedback 40", "field 0x2ec = 0", "field 0x2f4 = 0"]);

    a.calls.clear();
    set_dirty_formula(&mut a, 1, 0);
    set_dirty_formula(&mut a, 2, 1);
    set_dirty_formula(&mut a, 0, 7);
    set_dirty_argb(&mut a, 2, 9);
    assert_eq!(a.calls, ["field 0x31c = 1", "field 0x320 = 0", "field 0x318 = 7", "field 0x308 = 9"]);

    a.calls.clear();
    assert_eq!(client_area(&mut a), 0x5000);
    assert_eq!(client_area(&mut a), 0x5000);
    assert_eq!(a.calls, ["client area of 0x77", "field 0x334 = 20480", "attach 0x5000"]);
    clear_client_area(&mut a);
    set_client_area(&mut a, 3);
    assert_eq!(a.fields[&at::CLIENT_AREA], 3);
}
