//! tests: period and range by GetDetectMode, one RollDice per object before its kind
//! is checked, the three trap kinds in order, trigger feedback, party addition, and stealth penalty.

use std::collections::HashMap;

use super::field::*;
use super::*;

#[derive(Clone, Default)]
struct Obj {
    kind: Option<Trap>,
    detected_by: Vec<u32>,
    trapped: u32,
    position: [f32; 3],
    reputation: i32,
    faction: u32,
    dc: i32,
    detected: u32,
}

#[derive(Default)]
struct Fake {
    fields: HashMap<Field, u32>,
    now: (u32, u32),
    area: bool,
    list: Vec<u32>,
    objects: HashMap<u32, Obj>,
    rolls: Vec<u16>,
    client: Option<(u32, u8)>,
    rank: i8,
    party: Vec<u32>,
    log: Vec<String>,
    calls: Vec<DetectCall>,
}

impl Fake {
    fn field(&self, f: Field) -> u32 {
        self.fields.get(&f).copied().unwrap_or(0)
    }
}

impl Detect for Fake {
    fn get(&mut self, f: Field) -> u32 {
        self.field(f)
    }
    fn set(&mut self, f: Field, value: u32) {
        self.log.push(format!("set {:x}", f.offset));
        self.fields.insert(f, value);
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.now
    }
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        let (a, b) = (a.0 as u64 * 86_400_000 + a.1 as u64, b.0 as u64 * 86_400_000 + b.1 as u64);
        (a >= b).then(|| (((a - b) / 86_400_000) as u32, ((a - b) % 86_400_000) as u32))
    }
    fn has_area(&mut self) -> bool {
        self.area
    }
    fn area_count(&mut self) -> i32 {
        self.list.len() as i32
    }
    fn area_id_at(&mut self, index: i32) -> u32 {
        self.list[index as usize]
    }
    fn object_exists(&mut self, id: u32) -> bool {
        self.objects.contains_key(&id)
    }
    fn is_trap(&mut self, id: u32, kind: Trap) -> bool {
        self.objects[&id].kind == Some(kind)
    }
    fn roll_d10(&mut self) -> u16 {
        self.log.push("roll".into());
        self.rolls.remove(0)
    }
    fn client_creature(&mut self) -> Option<(u32, u8)> {
        self.client
    }
    fn nearest_point(&mut self, trigger: u32, _at: [f32; 3]) -> [f32; 3] {
        self.log.push(format!("nearest {trigger:#x}"));
        self.objects[&trigger].position
    }
    fn detected_count(&mut self, object: u32, _kind: Trap, id: u32) -> i32 {
        self.objects[&object].detected_by.iter().filter(|&&d| d == id).count() as i32
    }
    fn trapped(&mut self, object: u32, _kind: Trap) -> u32 {
        self.objects[&object].trapped
    }
    fn position(&mut self, object: u32) -> [f32; 3] {
        self.objects[&object].position
    }
    fn own_position(&mut self) -> [f32; 3] {
        [10.0, 10.0, 0.0]
    }
    fn reputation(&mut self, object: u32, _toward: u32) -> i32 {
        self.objects[&object].reputation
    }
    fn trap_faction(&mut self, object: u32, _kind: Trap) -> u32 {
        self.objects[&object].faction
    }
    fn skill_rank(&mut self, skill: u8) -> i8 {
        assert_eq!(skill, 3);
        self.log.push("rank".into());
        self.rank
    }
    fn detect_dc(&mut self, object: u32, _kind: Trap) -> i32 {
        self.log.push(format!("dc {object:#x}"));
        self.objects[&object].dc
    }
    fn detected(&mut self, object: u32, _kind: Trap) -> u32 {
        self.objects[&object].detected
    }
    fn client_party_count(&mut self) -> i32 {
        self.party.len() as i32
    }
    fn client_party_id(&mut self, index: i32) -> u32 {
        self.party[index as usize]
    }
    fn call(&mut self, call: DetectCall) {
        self.calls.push(call);
    }
}

const ME: u32 = 0x40;

fn world() -> Fake {
    let mut w = Fake { now: (0, 5000), area: true, ..Fake::default() };
    w.fields.insert(ID, ME);
    w.fields.insert(FACTION, 2);
    let trap = |kind, x: f32, dc| Obj { kind: Some(kind), trapped: 1, position: [x, 10.0, 0.0], reputation: 50, faction: 1, dc, ..Obj::default() };
    w.objects.insert(1, trap(Trap::Trigger, 12.0, 15));
    w.objects.insert(2, Obj::default());
    w.objects.insert(3, trap(Trap::Door, 8.0, 15));
    w.objects.insert(4, trap(Trap::Placeable, 13.0, 15));
    w.list = vec![1, 2, 99, 3, 4];
    w.rank = 4;
    w
}

#[test]
fn every_object_rolls_and_the_near_traps_are_found() {
    let mut w = world();
    w.rolls = vec![9, 1, 7, 2];
    search_for_traps(&mut w).unwrap();
    assert_eq!(w.log.iter().filter(|l| *l == "roll").count(), 4);
    assert_eq!(w.calls, [DetectCall::AiMasterBusy]);
    assert_eq!(w.log.last().map(String::as_str), Some("set 3b8"));
    assert_eq!((w.field(SEARCH_DAY), w.field(SEARCH_MS)), (0, 5000));
}

#[test]
fn a_found_trigger_tells_the_area_and_adds_the_creature() {
    let mut w = world();
    w.rolls = vec![10, 1, 1, 1];
    w.rank = 5;
    search_for_traps(&mut w).unwrap();
    assert_eq!(
        w.calls,
        [DetectCall::AiMasterBusy, DetectCall::Feedback { trigger: 1, roll: 10, rank: 5, dc: 15 }, DetectCall::AddUnique { object: 1, kind: Trap::Trigger, id: ME }]
    );
    assert_eq!(&w.log[..6], ["roll", "nearest 0x1", "rank", "dc 0x1", "rank", "dc 0x1"]);
}

#[test]
fn searching_adds_ten_and_widens_and_the_party_is_added() {
    let mut w = world();
    w.fields.insert(DETECT_MODE, 1);
    w.fields.insert(PARTY_MEMBER, 1);
    w.party = vec![ME, 0x41];
    w.now = (0, 100);
    w.rolls = vec![1, 1, 1, 1];
    search_for_traps(&mut w).unwrap();
    let added: Vec<(u32, u32)> = w.calls.iter().filter_map(|c| if let DetectCall::AddUnique { object, id, .. } = c { Some((*object, *id)) } else { None }).collect();
    assert_eq!(added, [(1, ME), (1, 0x41), (3, ME), (3, 0x41), (4, ME), (4, 0x41)]);
    assert_eq!(w.calls.iter().filter(|c| matches!(c, DetectCall::Feedback { .. })).count(), 1);
}

#[test]
fn the_period_the_detected_lists_and_the_filters() {
    let mut w = world();
    w.now = (0, 2999);
    search_for_traps(&mut w).unwrap();
    assert!(w.calls.is_empty() && w.log.is_empty());
    let mut w = world();
    w.now = (0, 100);
    w.fields.insert(ANIMATION, 10000);
    w.rolls = vec![5, 5, 5, 5];
    search_for_traps(&mut w).unwrap();
    assert_eq!(w.calls[0], DetectCall::AiMasterBusy);
    let mut w = world();
    w.rolls = vec![1, 1, 1, 1];
    w.objects.get_mut(&1).unwrap().detected = 1;
    w.objects.get_mut(&3).unwrap().detected_by = vec![ME];
    w.objects.get_mut(&4).unwrap().reputation = 90;
    search_for_traps(&mut w).unwrap();
    assert_eq!(w.calls, [DetectCall::AiMasterBusy, DetectCall::AddUnique { object: 1, kind: Trap::Trigger, id: ME }]);
    let mut w = world();
    w.rolls = vec![10, 10, 10, 10];
    w.rank = 10;
    w.objects.get_mut(&1).unwrap().faction = 2;
    w.objects.get_mut(&3).unwrap().trapped = 0;
    w.objects.get_mut(&4).unwrap().faction = 2;
    search_for_traps(&mut w).unwrap();
    assert_eq!(w.calls, [DetectCall::AiMasterBusy]);
    let mut w = world();
    w.area = false;
    search_for_traps(&mut w).unwrap();
    assert_eq!(w.calls, [DetectCall::AiMasterBusy]);
    assert_eq!(w.log, ["set 3b4", "set 3b8"]);
    let mut w = world();
    w.fields.insert(SEARCH_DAY, 5);
    assert!(search_for_traps(&mut w).is_err());
}

#[test]
fn stealth_takes_five_off_the_roll() {
    let mut w = world();
    w.fields.insert(IS_PC, 1);
    w.client = Some((1, 1));
    w.rolls = vec![10, 1, 1, 1];
    w.rank = 10;
    search_for_traps(&mut w).unwrap();
    assert!(matches!(w.calls[1], DetectCall::Feedback { roll: 5, .. }));
    let mut w = world();
    w.fields.insert(IS_PC, 1);
    w.client = Some((1, 0));
    w.fields.insert(SNEAKING, 1);
    w.rolls = vec![10, 1, 1, 1];
    w.rank = 10;
    search_for_traps(&mut w).unwrap();
    assert!(matches!(w.calls[1], DetectCall::Feedback { roll: 10, .. }), "the client's byte decides for a PC");
    let mut w = world();
    w.client = Some((1, 1));
    w.fields.insert(SNEAKING, 1);
    w.rolls = vec![10, 1, 1, 1];
    w.rank = 10;
    search_for_traps(&mut w).unwrap();
    assert!(matches!(w.calls[1], DetectCall::Feedback { roll: 5, .. }));
}
