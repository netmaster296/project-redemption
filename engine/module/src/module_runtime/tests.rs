//! The module's update, area cache and limbo over recording hosts.

use super::*;
use std::collections::HashMap;

#[derive(Default)]
struct Module {
    bytes: HashMap<usize, u8>,
    fields: HashMap<usize, u32>,
    now: (u32, u32),
    calendar: Option<Calendar>,
    players: Vec<u32>,
    pause: u8,
    areas: HashMap<u32, u32>,
    calls: Vec<String>,
}

impl Fields for Module {
    fn byte(&self, at: usize) -> u8 {
        self.bytes.get(&at).copied().unwrap_or(0)
    }
    fn set_byte(&mut self, at: usize, v: u8) {
        self.calls.push(format!("byte {at:#x} = {v}"));
        self.bytes.insert(at, v);
    }
    fn field(&self, at: usize) -> u32 {
        self.fields.get(&at).copied().unwrap_or(0)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        self.calls.push(format!("field {at:#x} = {v:#x}"));
        self.fields.insert(at, v);
    }
}

impl Update for Module {
    fn world_time(&mut self) -> (u32, u32) {
        self.now
    }
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        let (a, b) = (a.0 as u64 * 1_000_000 + a.1 as u64, b.0 as u64 * 1_000_000 + b.1 as u64);
        (a >= b).then(|| (0, (a - b) as u32))
    }
    fn calendar(&mut self, _: u32, _: u32) -> Calendar {
        self.calendar.unwrap()
    }
    fn players(&mut self) -> Vec<u32> {
        self.players.clone()
    }
    fn send_time(&mut self, player: u32, bits: u8, c: Calendar, part: u8, ms: u32) {
        self.calls.push(format!("time to {player}: {bits:#x} {}/{}/{} {}h part {part} {ms}", c.year, c.month, c.day, c.hour));
    }
    fn run_heartbeat(&mut self) {
        self.calls.push("heartbeat".into());
    }
    fn active_pause_state(&mut self) -> u8 {
        self.pause
    }
    fn time_stop_sanity_check(&mut self) {
        self.calls.push("time stop check".into());
    }
    fn area_ai_update(&mut self) -> bool {
        self.calls.push("area update".into());
        true
    }
}

impl AreaCache for Module {
    fn area_by_id(&mut self, id: u32) -> u32 {
        self.calls.push(format!("area {id:#x}"));
        self.areas.get(&id).copied().unwrap_or(0)
    }
}

#[test]
fn the_parts_of_the_day() {
    // Dawn 6, dusk 18: night before 6 and after 18, the two hours themselves dawn and dusk.
    let parts: Vec<u8> = [0, 5, 6, 7, 17, 18, 19, 23].iter().map(|&h| part_of_day(h, 6, 18)).collect();
    assert_eq!(parts, [NIGHT, NIGHT, DAWN, DAY, DAY, DUSK, NIGHT, NIGHT]);
    // Dusk before dawn (the day wraps): day between them the other way.
    let parts: Vec<u8> = [2, 4, 10, 20, 22].iter().map(|&h| part_of_day(h, 20, 4)).collect();
    assert_eq!(parts, [DAY, DUSK, NIGHT, DAWN, DAY]);
    assert_eq!(part_of_day(9, 5, 5), DAY);
}

#[test]
fn the_time_of_day_sends_what_changed_and_counts_the_twilight() {
    let mut m = Module { players: vec![3], ..Module::default() };
    m.bytes.insert(at::DAWN_HOUR, 6);
    m.bytes.insert(at::DUSK_HOUR, 18);
    m.calendar = Some(Calendar { year: 3951, month: 2, day: 3, hour: 6 });
    send_time_of_day(&mut m, 0, 0, 400);
    // The part held (0) isn't dawn or dusk: the twilight count 0; then dawn and every field new.
    assert_eq!(
        m.calls,
        [
            "field 0x1d8 = 0x0",
            "byte 0x1dc = 3",
            "field 0x1d4 = 0x6",
            "field 0x1d0 = 0x3",
            "field 0x1cc = 0x2",
            "field 0x1c8 = 0xf6f",
            "time to 3: 0x1f 3951/2/3 6h part 3 0",
        ]
    );
    // Still at dawn: the twilight counts on; nothing changed, nothing sent.
    m.calls.clear();
    send_time_of_day(&mut m, 0, 0, 400);
    assert_eq!(m.calls, ["field 0x1d8 = 0x190"]);
    // Day: the twilight count was dawn's (on by ms once more), the part changes.
    m.calendar = Some(Calendar { year: 3951, month: 2, day: 3, hour: 7 });
    m.calls.clear();
    send_time_of_day(&mut m, 0, 0, 100);
    assert_eq!(m.calls, ["field 0x1d8 = 0x1f4", "byte 0x1dc = 1", "field 0x1d4 = 0x7", "time to 3: 0x3 3951/2/3 7h part 1 500"]);
    assert_eq!(time_fields(&m), (3951, 2, 3, 7, DAY, 500));
}

#[test]
fn the_module_update_alternates_with_the_areas_and_beats_every_six_seconds() {
    let mut m = Module { calendar: Some(Calendar { year: 1, month: 1, day: 1, hour: 0 }), ..Module::default() };
    m.now = (2, 100);
    m.fields.insert(at::HEARTBEAT_DAY, 2);
    m.fields.insert(at::HEARTBEAT_TIME, 50);
    m.pause = 1;
    do_update(&mut m).unwrap();
    assert_eq!(m.calls, ["area update", "field 0x44 = 0x1"]);
    m.calls.clear();
    do_update(&mut m).unwrap();
    // 50 ms since the heartbeat: the time of day, the update's time, the time stop check.
    assert_eq!(m.calls[0], "field 0x44 = 0x0");
    assert!(m.calls.ends_with(&["field 0x1e0 = 0x2".to_string(), "field 0x1e4 = 0x64".to_string(), "time stop check".to_string()]), "{:?}", m.calls);
    // 6000 ms on: the heartbeat (its time of day isn't 0), its time stored, 1.
    m.calls.clear();
    m.now = (2, 6050);
    assert_eq!(ai_update(&mut m), Ok(1));
    assert_eq!(m.calls, ["heartbeat", "field 0x148 = 0x2", "field 0x14c = 0x17a2"]);
    // A first heartbeat (day 0, time of day 0) only stores the time.
    m.fields.insert(at::HEARTBEAT_TIME, 0);
    m.fields.insert(at::HEARTBEAT_DAY, 0);
    m.calls.clear();
    assert_eq!(ai_update(&mut m), Ok(1));
    assert_eq!(m.calls, ["field 0x148 = 0x2", "field 0x14c = 0x17a2"]);
    // An exact-midnight prior heartbeat (day > 0, time == 0) still runs the next heartbeat.
    m.fields.insert(at::HEARTBEAT_DAY, 2);
    m.fields.insert(at::HEARTBEAT_TIME, 0);
    m.now = (2, 6000);
    m.calls.clear();
    assert_eq!(ai_update(&mut m), Ok(1));
    assert_eq!(m.calls, ["heartbeat", "field 0x148 = 0x2", "field 0x14c = 0x1770"]);
    // A heartbeat after now: unknown.
    m.fields.insert(at::HEARTBEAT_DAY, 9);
    assert!(ai_update(&mut m).is_err());
}

#[test]
fn the_area_cache() {
    let mut m = Module::default();
    m.fields.insert(at::AREA_ID, 0x10);
    m.areas.insert(0x10, 0xa000);
    assert_eq!(get_area(&mut m), 0xa000);
    assert_eq!(m.fields[&at::AREA_CACHE_ID], 0x10);
    m.calls.clear();
    assert_eq!(get_area(&mut m), 0xa000);
    assert!(!m.calls.iter().any(|c| c.starts_with("area")), "cached: {:?}", m.calls);
    m.fields.insert(at::AREA_ID, 0x11);
    assert_eq!(get_area(&mut m), 0);
    assert_eq!((m.fields[&at::AREA_CACHE], m.fields[&at::AREA_CACHE_ID]), (0, INVALID));
    forget_area(&mut m);
    assert_eq!(m.fields[&at::AREA_CACHE_ID], INVALID);
}

#[derive(Default)]
struct Paused {
    list: Vec<u32>,
    effects: HashMap<u32, Vec<u16>>,
    asked: Vec<u32>,
    toggled: bool,
}

impl TimeStop for Paused {
    fn paused_list(&mut self) -> Vec<u32> {
        self.list.clone()
    }
    fn effect_types(&mut self, id: u32) -> Option<Vec<u16>> {
        self.asked.push(id);
        self.effects.get(&id).cloned()
    }
    fn toggle_pause_state(&mut self) {
        self.toggled = true;
    }
}

#[test]
fn time_stop_unpauses_when_no_creature_holds_it() {
    let mut p = Paused { list: vec![1, 2, 3], effects: HashMap::from([(1, vec![3]), (2, vec![0x40, 7]), (3, vec![0x40])]), ..Paused::default() };
    time_stop_sanity_check(&mut p);
    assert_eq!((p.asked.clone(), p.toggled), (vec![1, 2], false));
    let mut p = Paused { list: vec![1], effects: HashMap::from([(1, vec![3])]), ..Paused::default() };
    time_stop_sanity_check(&mut p);
    assert!(p.toggled);
}

#[derive(Default)]
struct Limbo2 {
    ids: Vec<u32>,
    elements: Vec<Option<(u32, u32)>>,
    loads: Vec<u32>,
    calls: Vec<String>,
}

impl Limbo for Limbo2 {
    fn count(&self) -> i32 {
        self.ids.len() as i32
    }
    fn id_at(&self, i: i32) -> u32 {
        self.ids[i as usize]
    }
    fn push(&mut self, id: u32) {
        self.ids.push(id);
    }
    fn remove_at(&mut self, i: i32) {
        self.ids.remove(i as usize);
    }
}

impl LimboCreatures for Limbo2 {
    type Element = u32;
    type Creature = u32;
    fn elements(&mut self) -> Option<crate::triggers::Elements<u32>> {
        Some(self.elements.clone())
    }
    fn object_id(&mut self, e: u32) -> u32 {
        e
    }
    fn new_creature(&mut self, id: u32) -> Option<u32> {
        Some(id)
    }
    fn load_creature(&mut self, c: &mut u32, _: u32, from_save: u32) -> bool {
        self.calls.push(format!("load {c:#x} {from_save}"));
        self.loads.contains(c)
    }
    fn delete(&mut self, c: u32) {
        self.calls.push(format!("delete {c:#x}"));
    }
    fn mark_spawned(&mut self, c: &mut u32) {
        self.calls.push(format!("spawned {c:#x}"));
    }
    fn read_float(&mut self, _: u32, label: &str) -> u32 {
        self.calls.push(format!("read {label}"));
        0
    }
    fn set_orientation(&mut self, c: &mut u32, _: [u32; 3]) {
        self.calls.push(format!("orientation {c:#x}"));
    }
    fn id_of(&self, c: &u32) -> u32 {
        *c
    }
    fn keep(&mut self, _: u32) {}
}

#[test]
fn limbo_creatures_are_loaded_turned_and_listed_but_not_placed() {
    let mut l = Limbo2 { elements: vec![Some((0x81, 4)), Some((0x82, 3)), None, Some((0x83, 4))], loads: vec![0x81], ..Limbo2::default() };
    load_limbo_creatures(&mut l, 1);
    assert_eq!(
        l.calls,
        [
            "load 0x81 1",
            "spawned 0x81",
            "read XPosition",
            "read YPosition",
            "read ZPosition",
            "read XOrientation",
            "read YOrientation",
            "read ZOrientation",
            "orientation 0x81",
            "load 0x83 1",
            "delete 0x83",
        ]
    );
    assert_eq!(l.ids, [0x81]);
    assert!(is_object_in_limbo(&l, 0x81));
    add_to_limbo(&mut l, 0x81);
    add_to_limbo(&mut l, 0x90);
    add_to_limbo(&mut l, 0x81);
    assert_eq!(l.ids, [0x81, 0x90]);
    remove_from_limbo(&mut l, 0x81);
    assert_eq!(l.ids, [0x90]);
    assert!(!is_object_in_limbo(&l, 0x81));
}

#[derive(Default)]
struct Entry48(Vec<String>);

impl AreaEntry for Entry48 {
    fn destroy_loc_string(&mut self, _at: usize) {
        self.0.push("~loc".into());
    }
    fn destroy_string(&mut self, _at: usize) {
        self.0.push("~string".into());
    }
    fn free(&mut self) {
        self.0.push("free".into());
    }
}

#[test]
fn a_module_area_entry_dies_last_member_first() {
    let mut e = Entry48::default();
    delete_area_entry(&mut e, 1);
    assert_eq!(e.0, ["~loc", "~loc", "~string", "free"]);
    let mut e = Entry48::default();
    delete_area_entry(&mut e, 0);
    assert_eq!(e.0.len(), 3);
}
