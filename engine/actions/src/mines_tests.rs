use std::collections::{HashMap, HashSet, VecDeque};

use super::*;
use crate::interact::{Creature, InteractWorld, Lock, object_kind};

const ME: u32 = 0x10;
const MINE: u32 = 0x20;
const DOOR: u32 = 0x21;
const CHEST: u32 = 0x22;
const OTHER: u32 = 0x23;
const ITEM: u32 = 0x30;
const PLAYER: u32 = 0x11;
const AREA: u32 = 0x5;
const MODULE: u32 = 0x1;

struct Mock {
    objects: HashMap<u32, Object>,
    creatures: HashMap<u32, Creature>,
    flags: HashMap<Flag, u32>,
    near: bool,
    use_range: ([f32; 3], f32),
    rands: VecDeque<i32>,
    calls: Vec<Call>,
    traps: HashMap<u32, Trap>,
    members: HashSet<u32>,
    area: Option<Vec<u32>>,
    difficulty: u8,
    rank: i32,
    level: u8,
    client: bool,
    item_exists: bool,
    subtype: u16,
    ints: HashMap<&'static str, i32>,
    strings: HashMap<&'static str, (bool, Vec<u8>)>,
    next_id: u32,
    added: (bool, bool),
    stack: i32,
    in_repository: bool,
    /// Every call and every answer a live run would draw from the game, in order (the replace
    /// path's order of writes): see `short`.
    log: Vec<String>,
}

fn object(id: u32, kind: u8, position: [f32; 3]) -> Object {
    Object {
        id,
        kind,
        area: AREA,
        position,
        facing: [1.0, 0.0, 0.0],
        creature: kind == 5,
        door: kind == object_kind::DOOR,
        placeable: kind == object_kind::PLACEABLE,
        item: kind == object_kind::ITEM,
        commandable: true,
    }
}

fn trap(on: TrapOn, disarm_dc: i32, creator: u32) -> Trap {
    Trap { on, flag: 1, trap_type: 4, disarm_dc, creator, set_by_party: 0 }
}

impl Mock {
    fn new() -> Mock {
        let mut objects = HashMap::new();
        objects.insert(ME, object(ME, 5, [10.0, 10.0, 0.0]));
        objects.insert(PLAYER, object(PLAYER, 5, [0.0, 0.0, 0.0]));
        objects.insert(MINE, object(MINE, object_kind::TRIGGER, [12.0, 10.0, 0.0]));
        objects.insert(DOOR, object(DOOR, object_kind::DOOR, [10.0, 13.0, 0.5]));
        objects.insert(CHEST, object(CHEST, object_kind::PLACEABLE, [8.0, 10.0, 0.0]));
        objects.insert(OTHER, object(OTHER, 5, [11.0, 11.0, 0.0]));
        let mut creatures = HashMap::new();
        creatures.insert(ME, Creature { party: true, in_combat: false, faction: 2, pc: false });
        creatures.insert(PLAYER, Creature { party: true, in_combat: false, faction: 2, pc: true });
        creatures.insert(OTHER, Creature { party: false, in_combat: false, faction: 1, pc: false });
        let mut traps = HashMap::new();
        traps.insert(MINE, trap(TrapOn::Trigger, 20, OTHER));
        traps.insert(DOOR, trap(TrapOn::Door, 20, INVALID));
        traps.insert(CHEST, trap(TrapOn::Placeable, 20, INVALID));
        let mut ints = HashMap::new();
        ints.insert("SetDC", 15);
        ints.insert("DetectDCMod", 5);
        ints.insert("DisarmDCMod", -3);
        ints.insert("TrapName", 4242);
        let mut strings = HashMap::new();
        strings.insert("ResRef", (true, b"g_i_trapkit001".to_vec()));
        strings.insert("TrapScript", (true, b"k_trp_generic".to_vec()));
        Mock {
            objects,
            creatures,
            flags: HashMap::new(),
            near: true,
            use_range: ([11.0, 10.0, 0.0], 1.1),
            rands: VecDeque::new(),
            calls: Vec::new(),
            traps,
            members: [ME, PLAYER].into_iter().collect(),
            area: Some(vec![MINE]),
            difficulty: 1,
            rank: 6,
            level: 8,
            client: true,
            item_exists: true,
            subtype: 4,
            ints,
            strings,
            next_id: 0x100,
            added: (true, true),
            stack: 3,
            in_repository: true,
            log: Vec::new(),
        }
    }

    /// The creature is in combat (the rolls are d20s from `rands`).
    fn fighting(mut self, rands: &[i32]) -> Mock {
        self.creatures.get_mut(&ME).unwrap().in_combat = true;
        self.rands = rands.iter().copied().collect();
        self
    }

    /// The working animation has started.
    fn working(mut self) -> Mock {
        self.flags.insert(Flag::Mine, 1);
        self.flags.insert(Flag::Faced, 1);
        self
    }
}

impl InteractWorld for Mock {
    fn actor(&self) -> u32 {
        ME
    }
    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        Ok(self.objects.get(&id).copied())
    }
    fn dead(&mut self, _id: u32) -> Checked<bool> {
        Ok(false)
    }
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        Ok(self.creatures.get(&id).copied())
    }
    fn current_hit_points(&mut self, _id: u32) -> Checked<i16> {
        Ok(10)
    }
    fn flag(&mut self, _id: u32, flag: Flag) -> Checked<u32> {
        Ok(self.flags.get(&flag).copied().unwrap_or(0))
    }
    fn in_use_range(&mut self, _id: u32, _target: u32, _range: f32) -> Checked<bool> {
        Ok(self.near)
    }
    fn use_range(&mut self, _id: u32, _target: u32) -> Checked<([f32; 3], f32)> {
        Ok(self.use_range)
    }
    fn rand(&mut self) -> Checked<i32> {
        self.log.push("rand".to_string());
        self.rands.pop_front().ok_or(Decline)
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Ok(Some(PLAYER))
    }
    fn has_client_object(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.client)
    }
    fn call(&mut self, call: Call) -> Checked<()> {
        if let Call::SetFlag { flag, value, .. } = &call {
            self.flags.insert(*flag, *value);
        }
        self.log.push(short(&call));
        self.calls.push(call);
        Ok(())
    }
}

impl LockWorld for Mock {
    fn lock(&mut self, _id: u32) -> Checked<Option<Lock>> {
        Ok(None)
    }
    fn reputation(&mut self, _of: u32, _towards: u32) -> Checked<i32> {
        Ok(100)
    }
    fn try_key(&mut self, _id: u32, _target: u32, _want: u32) -> Checked<bool> {
        Ok(false)
    }
    fn skill_rank(&mut self, _id: u32, skill: u8) -> Checked<i32> {
        assert_eq!(skill, DEMOLITIONS);
        Ok(self.rank)
    }
    fn security_item(&mut self, _item: u32, _property: u32) -> Checked<(bool, u32)> {
        Ok((false, 0))
    }
    fn unlock_dc(&mut self, _id: u32, _door: bool) -> Checked<u8> {
        Ok(0)
    }
    fn is_leader(&mut self, _id: u32) -> Checked<bool> {
        Ok(false)
    }
    fn level(&mut self, id: u32) -> Checked<u8> {
        assert_eq!(id, PLAYER, "the XP is the player's level's");
        Ok(self.level)
    }
    fn item_in_repository(&mut self, _id: u32, _item: u32) -> Checked<bool> {
        Ok(self.in_repository)
    }
    fn stack_size(&mut self, _item: u32) -> Checked<i32> {
        Ok(self.stack)
    }
    fn remove_item(&mut self, _id: u32, _item: u32) -> Checked<bool> {
        Ok(true)
    }
}

impl MineWorld for Mock {
    fn difficulty(&mut self) -> Checked<u8> {
        Ok(self.difficulty)
    }
    fn trap(&mut self, id: u32) -> Checked<Option<Trap>> {
        Ok(self.traps.get(&id).copied())
    }
    fn is_party_member(&mut self, id: u32) -> Checked<bool> {
        Ok(self.members.contains(&id))
    }
    fn area_mines(&mut self) -> Checked<Option<Vec<u32>>> {
        Ok(self.area.clone())
    }
    fn item_exists(&mut self, _item: u32) -> Checked<bool> {
        Ok(self.item_exists)
    }
    fn active_property_subtype(&mut self, _item: u32) -> Checked<u16> {
        Ok(self.subtype)
    }
    fn trap_int(&mut self, row: u32, column: &str) -> Checked<i32> {
        assert_eq!(row, self.subtype as u32);
        Ok(self.ints.get(column).copied().unwrap_or(0))
    }
    fn trap_string(&mut self, _row: u32, column: &str) -> Checked<(bool, Vec<u8>)> {
        self.log.push(format!("trap_string {column}"));
        Ok(self.strings.get(column).cloned().unwrap_or((false, Vec::new())))
    }
    fn construct_item(&mut self) -> Checked<u32> {
        self.log.push("construct_item".to_string());
        self.next_id += 1;
        Ok(self.next_id)
    }
    fn add_item(&mut self, _id: u32, _item: u32) -> Checked<(bool, bool)> {
        self.log.push("add_item".to_string());
        Ok(self.added)
    }
    fn construct_trigger(&mut self) -> Checked<u32> {
        self.next_id += 1;
        Ok(self.next_id)
    }
    fn module_id(&mut self) -> Checked<u32> {
        Ok(MODULE)
    }
}

fn node(params: &[Param]) -> Node<'_> {
    Node { group: 3, params }
}

fn front(kind: u32, params: Vec<Param>) -> Call {
    Call::AddActionToFront { object: ME, kind, group: 3, params }
}

fn skill(c: &[Call]) -> &Call {
    c.iter().find(|c| matches!(c, Call::SkillData { .. })).expect("a skill broadcast")
}

fn integers(c: &[Call]) -> Vec<Option<i32>> {
    match skill(c) {
        Call::SkillData { integers, .. } => integers.clone(),
        _ => unreachable!(),
    }
}

fn script(object: u32, event: ScriptEvent) -> Call {
    Call::Event { caller: ME, object, kind: event_kind::SCRIPT, script: Some(event), absolute: false }
}

fn ending() -> [Call; 2] {
    [Call::StopTimingBar { id: ME }, Call::SetFlag { id: ME, flag: Flag::Mine, value: 0 }]
}

// --- the shared helpers ---------------------------------------------------------------------------

#[test]
fn the_disarm_dc_takes_the_difficulty_and_saturates_without_wrapping() {
    let t = trap(TrapOn::Trigger, 20, INVALID);
    assert_eq!((disarm_dc(&t, 0), disarm_dc(&t, 1), disarm_dc(&t, 2)), (15, 20, 25));
    // A trigger's is an int, at least 1.
    assert_eq!(disarm_dc(&trap(TrapOn::Trigger, 3, INVALID), 0), 1);
    assert_eq!(disarm_dc(&trap(TrapOn::Trigger, -40, INVALID), 2), 1);
    // A door/placeable byte saturates to 1..=255 instead of wrapping on Easy/Hard.
    assert_eq!(disarm_dc(&trap(TrapOn::Door, 3, INVALID), 0), 1);
    assert_eq!(disarm_dc(&trap(TrapOn::Placeable, 5, INVALID), 0), 1);
    assert_eq!(disarm_dc(&trap(TrapOn::Placeable, 0, INVALID), 1), 1);
    assert_eq!(disarm_dc(&trap(TrapOn::Door, 253, INVALID), 2), 255);
}

#[test]
fn the_severity_follows_the_jump_table() {
    let table: Vec<i32> = (3..=26).map(severity).collect();
    assert_eq!(table, [0, 3, 9, 0, 3, 9, 0, 0, 0, 0, 0, 0, 3, 9, 0, 0, 9, 0xc, 9, 0xc, 0, 0, 9, 0xc]);
    assert_eq!((severity(0), severity(2), severity(27), severity(0xffff)), (0, 0, 0, 0));
}

// --- AIActionFlagMine and AIActionExamineMine -----------------------------------------------------

#[test]
fn the_flag_fails_without_its_target() {
    let mut m = Mock::new();
    let p = [Param::Object(0x999)];
    assert_eq!(ai_action_flag_mine(&mut m, &node(&p)), Ok(Outcome::Failed));
    assert_eq!(m.calls, [vec![Call::ResetActivity { id: ME, n: 2 }], ending().to_vec()].concat());
}

#[test]
fn the_flag_runs_to_the_use_point_in_its_own_area() {
    let mut m = Mock { near: false, ..Mock::new() };
    let p = [Param::Object(MINE)];
    assert_eq!(ai_action_flag_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
    let mv = MoveToPoint::run_to(3, [11.0, 10.0, 0.0], AREA, INVALID, 1.1);
    assert_eq!(
        m.calls,
        [
            Call::ResetActivity { id: ME, n: 2 },
            front(mine_kind::FLAG, vec![Param::Object(MINE)]),
            front(kind::CHANGE_FACING_OBJECT, vec![Param::Object(MINE)]),
            Call::AddMoveToFront { object: ME, mv },
        ]
    );
}

#[test]
fn the_flag_animates_before_it_rolls() {
    for (target, animation) in [(MINE, 0x274b), (DOOR, 0x274c), (CHEST, 0x274c)] {
        let mut m = Mock::new();
        let p = [Param::Object(target)];
        assert_eq!(ai_action_flag_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
        assert_eq!(
            m.calls[1..],
            [
                Call::SetFlag { id: ME, flag: Flag::Mine, value: 1 },
                front(mine_kind::FLAG, vec![Param::Object(target)]),
                front(kind::PLAY_ANIMATION, vec![Param::Int(animation), Param::Float(1.0), Param::Float(4.5), Param::Int(1)]),
                front(kind::CHANGE_FACING_OBJECT, vec![Param::Object(target)]),
                Call::StartTimingBar { id: ME, ms: 4500, kind: 1 },
            ]
        );
    }
}

#[test]
fn the_flag_marks_a_mine_it_beats_out_of_combat() {
    // DC 20 less 5 = 15 against 20 + 6.
    let mut m = Mock::new().working();
    let p = [Param::Object(MINE)];
    assert_eq!(ai_action_flag_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
    assert_eq!(
        m.calls[1..],
        [
            Call::SetTrapFlagged { target: MINE, on: TrapOn::Trigger },
            Call::SkillData { id: ME, objects: vec![ME], integers: [0, 20, 6, 15, 1, 1, 0x144].map(Some).to_vec() },
            ending()[0].clone(),
            ending()[1].clone(),
        ]
    );
}

#[test]
fn the_flag_misses_with_a_d20_in_combat_and_with_a_taken_20() {
    // A d20 of 3 (rand 2) + 6 against a hard door's (40 + 5) - 5 = 40: 0.
    let mut m = Mock::new().working().fighting(&[2]);
    m.traps.insert(DOOR, trap(TrapOn::Door, 40, INVALID));
    m.difficulty = 2;
    let p = [Param::Object(DOOR)];
    ai_action_flag_mine(&mut m, &node(&p)).unwrap();
    assert!(!m.calls.iter().any(|c| matches!(c, Call::SetTrapFlagged { .. })));
    assert_eq!(integers(&m.calls), [0, 3, 6, 40, 0, 0, 0x144].map(Some));
    // Out of combat the 20 is taken: 3.
    let mut m = Mock::new().working();
    m.traps.insert(CHEST, trap(TrapOn::Placeable, 40, INVALID));
    let p = [Param::Object(CHEST)];
    ai_action_flag_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(integers(&m.calls), [0, 20, 6, 35, 1, 3, 0x144].map(Some));
}

#[test]
fn the_flag_marks_its_own_mine_and_leaves_the_dc_unset() {
    let mut m = Mock::new().working();
    m.traps.insert(MINE, trap(TrapOn::Trigger, 99, ME));
    let p = [Param::Object(MINE)];
    ai_action_flag_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls[1], Call::SetTrapFlagged { target: MINE, on: TrapOn::Trigger });
    assert_eq!(integers(&m.calls), [Some(0), Some(20), Some(6), None, Some(1), Some(4), Some(0x144)]);
}

#[test]
fn the_flag_on_a_creature_has_no_dc() {
    let mut m = Mock::new().working();
    let p = [Param::Object(OTHER)];
    ai_action_flag_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(integers(&m.calls), [Some(0), Some(20), Some(6), None, Some(1), None, Some(0x144)]);
    assert!(!m.calls.iter().any(|c| matches!(c, Call::SetTrapFlagged { .. })));
}

#[test]
fn the_examine_tells_the_player_and_writes_nothing() {
    // DC 20 less 7 = 13: met.
    let mut m = Mock::new().working();
    let p = [Param::Object(MINE)];
    ai_action_examine_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(
        m.calls[1..],
        [
            Call::SkillData { id: ME, objects: vec![ME], integers: [0x5fc, 20, 6, 13, 1, 1, 0x144].map(Some).to_vec() },
            Call::ExamineMineMessage { id: ME, target: MINE, success: 1 },
            ending()[0].clone(),
            ending()[1].clone(),
        ]
    );
    // Missed (a d20 of 1), and no player: no message; the animation's timing bar is kind 4.
    let mut m = Mock { client: false, ..Mock::new().working().fighting(&[0]) };
    ai_action_examine_mine(&mut m, &node(&p)).unwrap();
    assert!(!m.calls.iter().any(|c| matches!(c, Call::ExamineMineMessage { .. })));
    assert_eq!(integers(&m.calls)[5], Some(0));
    let mut m = Mock::new();
    ai_action_examine_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls.last(), Some(&Call::StartTimingBar { id: ME, ms: 4500, kind: 4 }));
}

// --- AIActionDisarmMine -----------------------------------------------------------------------

#[test]
fn the_disarm_reaches_a_quarter_metre_further() {
    let mut m = Mock { near: false, ..Mock::new() };
    let p = [Param::Object(MINE)];
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    let range = (1.1f32 as f64 + 0.25) as f32;
    assert_eq!(m.calls[1], front(mine_kind::DISARM, vec![Param::Object(MINE)]));
    assert_eq!(m.calls[3], Call::AddMoveToFront { object: ME, mv: MoveToPoint::run_to(3, [11.0, 10.0, 0.0], AREA, INVALID, range) });
    for (target, animation) in [(MINE, 0x2794), (DOOR, 0x2796), (CHEST, 0x2797), (OTHER, 0x2794)] {
        let mut m = Mock::new();
        let p = [Param::Object(target)];
        ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
        assert_eq!(m.calls[3], front(kind::PLAY_ANIMATION, vec![Param::Int(animation), Param::Float(1.0), Param::Float(4.5), Param::Int(1)]));
        assert_eq!(m.calls[5], Call::StartTimingBar { id: ME, ms: 4500, kind: 3 });
    }
}

#[test]
fn the_disarm_beats_a_mine_and_earns_the_party_xp() {
    // DC 20 met by 26: OnDisarm, the mine destroyed and faded, off the area's list, the player's
    // level 8 times 10.
    let mut m = Mock::new().working();
    let p = [Param::Object(MINE)];
    assert_eq!(ai_action_disarm_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
    assert_eq!(
        m.calls[1..],
        [
            script(MINE, ScriptEvent::new(script_event::DISARMED)),
            Call::Event { caller: ME, object: MINE, kind: event_kind::DESTROY_OBJECT, script: None, absolute: false },
            Call::SetFadeOutTime { id: MINE, value: 2 },
            Call::AreaMineRemoved { id: MINE },
            Call::GiveXp { xp: 80 },
            Call::SkillData { id: ME, objects: vec![ME, MINE], integers: [0x5f9, 20, 6, 20, 1, 1, 0x144].map(Some).to_vec() },
            ending()[0].clone(),
            ending()[1].clone(),
        ]
    );
    // A DC of the level plus 20 pays 15 a level; a listed-twice mine stays listed.
    let mut m = Mock::new().working();
    m.rank = 30;
    m.traps.insert(MINE, trap(TrapOn::Trigger, 28, OTHER));
    m.area = Some(vec![MINE, MINE]);
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert!(m.calls.contains(&Call::GiveXp { xp: 120 }));
    assert!(!m.calls.iter().any(|c| matches!(c, Call::AreaMineRemoved { .. })));
}

#[test]
fn the_disarm_of_the_partys_own_mine_needs_no_roll() {
    // The player set it; a party member disarms it: the DC is the engine's uninitialized local, so
    // the XP is either amount.
    let mut m = Mock::new().working();
    m.traps.insert(MINE, trap(TrapOn::Trigger, 99, PLAYER));
    let p = [Param::Object(MINE)];
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert!(m.calls.contains(&script(MINE, ScriptEvent::new(script_event::DISARMED))));
    assert!(m.calls.contains(&Call::GiveXpOneOf { xp: [80, 120] }));
    assert_eq!(integers(&m.calls), [Some(0x5f9), Some(20), Some(6), None, Some(1), Some(4), Some(0x144)]);
    // A stranger's mine worked by someone outside the party needs the roll.
    let mut m = Mock::new().working();
    m.members.clear();
    m.creatures.get_mut(&ME).unwrap().party = false;
    m.traps.insert(MINE, trap(TrapOn::Trigger, 99, PLAYER));
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(integers(&m.calls)[3], Some(99));
}

#[test]
fn the_disarm_cant_meet_a_dc_over_65() {
    let mut m = Mock::new().working();
    m.rank = 80;
    m.traps.insert(DOOR, trap(TrapOn::Door, 66, INVALID));
    let p = [Param::Object(DOOR)];
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls[1], Call::PlaySoundSet { id: ME, sound: 0x18, flag: 1 });
    // A failure that met the DC sets no result.
    assert_eq!(integers(&m.calls), [Some(0x5f9), Some(20), Some(80), Some(66), Some(1), None, Some(0x144)]);
}

#[test]
fn the_disarm_sets_off_a_trap_it_misses_by_more_than_ten() {
    // A d20 of 2 + 6 = 8 against 20: the mine gets the entered event with the creature.
    let mut m = Mock::new().working().fighting(&[1]);
    let p = [Param::Object(MINE)];
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(
        m.calls[1..3],
        [Call::PlaySoundSet { id: ME, sound: 0x18, flag: 1 }, script(MINE, ScriptEvent { kind: script_event::ENTERED, objects: vec![ME], ..ScriptEvent::default() })]
    );
    assert_eq!(integers(&m.calls)[5], Some(2));
    // A door's trap: OnTrapTriggered. Short by 10 or less: nothing goes off (result 0).
    let mut m = Mock::new().working().fighting(&[1]);
    let p = [Param::Object(DOOR)];
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls[2], script(DOOR, ScriptEvent::new(script_event::TRAP_TRIGGERED)));
    let mut m = Mock::new().working().fighting(&[5]);
    ai_action_disarm_mine(&mut m, &node(&p)).unwrap();
    assert!(matches!(m.calls[2], Call::SkillData { .. }));
    assert_eq!(integers(&m.calls)[5], Some(0));
}

#[test]
fn the_disarm_of_something_trapless_declines_at_the_uninitialized_dc() {
    let mut m = Mock::new().working();
    let p = [Param::Object(OTHER)];
    assert_eq!(ai_action_disarm_mine(&mut m, &node(&p)), Err(Decline));
    assert_eq!(m.calls.last(), Some(&Call::PlaySoundSet { id: ME, sound: 0x18, flag: 1 }));
}

// --- AIActionRecoverMine ----------------------------------------------------------------------

#[test]
fn the_recover_takes_the_mine_into_the_repository() {
    // DC 20 + 10 = 30 against 20 + 12.
    let mut m = Mock::new().working();
    m.rank = 12;
    let p = [Param::Object(MINE)];
    assert_eq!(ai_action_recover_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
    assert_eq!(
        m.calls[1..],
        [
            Call::Event { caller: ME, object: MINE, kind: event_kind::DESTROY_OBJECT, script: None, absolute: false },
            Call::SetFadeOutTime { id: MINE, value: 2 },
            Call::LoadItemTemplate { item: 0x101, resref: b"g_i_trapkit001".to_vec() },
            Call::SetPossessor { item: 0x101, possessor: ME },
            Call::AreaMineRemoved { id: MINE },
            Call::GiveXp { xp: 120 },
            Call::SkillData { id: ME, objects: vec![ME, MINE], integers: [0x5fb, 20, 12, 30, 1, 1, 0x144].map(Some).to_vec() },
            ending()[0].clone(),
            ending()[1].clone(),
        ]
    );
}

#[test]
fn the_recover_of_its_own_mine_earns_nothing() {
    let mut m = Mock::new().working();
    m.traps.insert(MINE, trap(TrapOn::Trigger, 99, ME));
    m.added = (true, false);
    let p = [Param::Object(MINE)];
    ai_action_recover_mine(&mut m, &node(&p)).unwrap();
    assert!(!m.calls.iter().any(|c| matches!(c, Call::GiveXp { .. } | Call::SetPossessor { .. })), "{:?}", m.calls);
    // The DC starts at 0 and stays there.
    assert_eq!(integers(&m.calls), [0x5fb, 20, 6, 0, 1, 4, 0x144].map(Some));
}

#[test]
fn the_recover_of_a_door_trap_posts_on_disarm_and_needs_its_resref() {
    let mut m = Mock::new().working();
    m.rank = 20;
    m.strings.insert("ResRef", (false, Vec::new()));
    let p = [Param::Object(DOOR)];
    ai_action_recover_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls[1], script(DOOR, ScriptEvent::new(script_event::DISARMED)));
    // The item is made (its id taken) but nothing loads it.
    assert!(!m.calls.iter().any(|c| matches!(c, Call::LoadItemTemplate { .. } | Call::AreaMineRemoved { .. })));
    assert_eq!(m.next_id, 0x101);
    assert!(m.calls.contains(&Call::GiveXp { xp: 120 }));
}

#[test]
fn the_recover_sets_off_a_trap_it_misses_by_more_than_five() {
    // A d20 of 10 + 6 = 16 against 30: short by 14.
    let mut m = Mock::new().working().fighting(&[9]);
    let p = [Param::Object(CHEST)];
    ai_action_recover_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls[1], script(CHEST, ScriptEvent::new(script_event::TRAP_TRIGGERED)));
    assert_eq!(integers(&m.calls), [0x5fb, 10, 6, 30, 0, 2, 0x144].map(Some));
    // Short by 5 or less, or a taken 20 short: nothing goes off.
    let mut m = Mock::new().working().fighting(&[18]);
    ai_action_recover_mine(&mut m, &node(&p)).unwrap();
    assert!(matches!(m.calls[1], Call::SkillData { .. }));
    assert_eq!(integers(&m.calls)[5], Some(0));
    let mut m = Mock::new().working();
    m.rank = 2;
    ai_action_recover_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(integers(&m.calls)[5], Some(3));
}

// --- AIActionSetMine --------------------------------------------------------------------------

fn set_node(target: u32, point: [f32; 3]) -> Vec<Param> {
    vec![Param::Object(ITEM), Param::Object(target), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2])]
}

#[test]
fn the_set_needs_its_item_a_place_and_room_in_the_area() {
    let p = set_node(INVALID, [3.0, 4.0, 0.0]);
    let mut m = Mock { item_exists: false, ..Mock::new() };
    assert_eq!(ai_action_set_mine(&mut m, &node(&p)), Ok(Outcome::Failed));
    assert_eq!(m.calls[1..], ending());
    // No target and the point (0, -0, 0): failed, the timing bar left alone.
    let zero = set_node(INVALID, [0.0, -0.0, 0.0]);
    let mut m = Mock::new();
    assert_eq!(ai_action_set_mine(&mut m, &node(&zero)), Ok(Outcome::Failed));
    assert_eq!(m.calls[1..], [Call::SetFlag { id: ME, flag: Flag::Mine, value: 0 }]);
    // Fifteen of the party's mines in the area: refused; fourteen (and other traps) are fine.
    let mut m = Mock::new();
    let party_mine = Trap { set_by_party: 1, ..trap(TrapOn::Trigger, 20, PLAYER) };
    let list: Vec<u32> = (0x200..0x20f).collect();
    for &id in &list {
        m.traps.insert(id, party_mine);
    }
    m.area = Some(list.clone());
    assert_eq!(ai_action_set_mine(&mut m, &node(&p)), Ok(Outcome::Failed));
    assert_eq!(m.calls[1..], ending());
    let mut m = Mock::new();
    for &id in &list {
        m.traps.insert(id, party_mine);
    }
    m.traps.insert(0x200, Trap { flag: 0, ..party_mine });
    m.area = Some(list);
    assert_eq!(ai_action_set_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
}

#[test]
fn the_set_walks_to_a_metre_short_of_its_point() {
    // From (10, 10) to the point (3, 10): stand a metre past it, at (2, 10); range 1.0, no target
    // object.
    let p = set_node(INVALID, [3.0, 10.0, 0.0]);
    let mut m = Mock::new();
    assert_eq!(ai_action_set_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
    let floats = || vec![Param::Float(3.0), Param::Float(10.0), Param::Float(0.0)];
    assert_eq!(
        m.calls[1..],
        [
            front(mine_kind::SET, p.clone()),
            front(kind::CHANGE_FACING_POINT, floats()),
            Call::AddMoveToFront { object: ME, mv: MoveToPoint::run_to(3, [2.0, 10.0, 0.0], AREA, INVALID, 1.0) },
            Call::SetFlag { id: ME, flag: Flag::Faced, value: 1 },
        ]
    );
    // Within 1.5 m of that spot it doesn't walk: for ground targets it faces the target point
    // (not INVALID).
    let near = set_node(INVALID, [10.25, 10.0, 0.0]);
    let mut m = Mock::new();
    ai_action_set_mine(&mut m, &node(&near)).unwrap();
    assert_eq!(m.calls[2], front(kind::CHANGE_FACING_POINT, vec![Param::Float(10.25), Param::Float(10.0), Param::Float(0.0)]));
}

#[test]
fn the_set_walks_to_a_targets_use_point_then_animates() {
    let p = set_node(DOOR, [0.0; 3]);
    let mut m = Mock { near: false, ..Mock::new() };
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(m.calls[2], front(kind::CHANGE_FACING_OBJECT, vec![Param::Object(DOOR)]));
    assert_eq!(m.calls[3], Call::AddMoveToFront { object: ME, mv: MoveToPoint::run_to(3, [11.0, 10.0, 0.0], AREA, DOOR, 1.1) });
    let mut m = Mock::new();
    m.flags.insert(Flag::Faced, 1);
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(
        m.calls[1..],
        [
            Call::SetFlag { id: ME, flag: Flag::Mine, value: 1 },
            front(mine_kind::SET, p.clone()),
            front(kind::PLAY_ANIMATION, vec![Param::Int(0x279c), Param::Float(1.0), Param::Float(2.0), Param::Int(1)]),
            Call::StartTimingBar { id: ME, ms: 2000, kind: 5 },
        ]
    );
}

#[test]
fn the_set_lays_a_mine_where_the_creature_stands() {
    // SetDC 15 against a taken 20 + 6: the trigger's DCs are 26 + 5 and 26 - 3.
    let p = set_node(INVALID, [10.25, 10.0, 0.0]);
    let mut m = Mock::new().working();
    assert_eq!(ai_action_set_mine(&mut m, &node(&p)), Ok(Outcome::Complete));
    let fields = TriggerTrap {
        trap_type: 4,
        script: Some(b"k_trp_generic".to_vec()),
        detect_dc: Some(31),
        disarm_dc: Some(23),
        is_trap: 1,
        detectable: 1,
        disarmable: 1,
        faction: 2,
        owner: Some(6),
        field_244: None,
        name: 4242,
    };
    assert_eq!(
        m.calls[1..],
        [
            Call::TriggerCreator { trigger: 0x101, creator: ME },
            Call::TriggerFields { trigger: 0x101, fields },
            Call::PlaceTrigger { trigger: 0x101, position: [10.0, 10.0, 0.0] },
            Call::TriggerGeometry { trigger: 0x101, size: 2.0 },
            Call::TriggerAddToArea { trigger: 0x101, position: [10.0, 10.0, 0.0] },
            Call::AreaMineAdded { id: 0x101 },
            Call::SetStackSize { item: ITEM, size: 2 },
            script(MODULE, ScriptEvent { kind: script_event::ACTIVATE_ITEM, objects: vec![ITEM], ..ScriptEvent::default() }),
            Call::SkillData { id: ME, objects: vec![ME], integers: [0x5fa, 20, 6, 15, 1, 1, 0x144].map(Some).to_vec() },
            Call::VoiceChat { id: ME, chat: 0x13 },
            Call::ClearActivities { id: ME, flags: 0xe },
            Call::BreakConcealment { id: ME },
            Call::StopTimingBar { id: ME },
            Call::SetFlag { id: ME, flag: Flag::Mine, value: 0 },
            Call::SetFlag { id: ME, flag: Flag::Faced, value: 0 },
        ]
    );
}

#[test]
fn the_set_traps_a_door_with_byte_dcs_and_a_delayed_event() {
    // Hard: SetDC 15 + 5 = 20 against 20 + 6; the door has no trap yet.
    let p = set_node(DOOR, [0.0; 3]);
    let mut m = Mock::new().working();
    m.difficulty = 2;
    m.traps.insert(DOOR, Trap { flag: 0, ..trap(TrapOn::Door, 0, INVALID) });
    m.ints.insert("DisarmDCMod", 250);
    m.stack = 1;
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    let armed = ArmedTrap { trap_type: 4, script: b"k_trp_generic".to_vec(), detect_dc: 31, disarm_dc: (26 + 250) as u8, owner: 6 };
    let fields = TriggerTrap { trap_type: 4, is_trap: 1, faction: 2, field_244: Some(0), name: 4242, ..TriggerTrap::default() };
    let event = ScriptEvent { kind: script_event::TRAP_TRIGGERED, integers: vec![1, 0, 1, 3], ..ScriptEvent::default() };
    assert_eq!(
        m.calls[1..17],
        [
            Call::ArmTrap { target: DOOR, on: TrapOn::Door, trap: armed },
            Call::AreaMineAdded { id: DOOR },
            Call::TriggerCreator { trigger: 0x101, creator: ME },
            Call::TriggerFields { trigger: 0x101, fields },
            Call::PlaceTrigger { trigger: 0x101, position: [10.0, 13.0, 0.5] },
            Call::AreaMineAdded { id: 0x101 },
            Call::TriggerGeometry { trigger: 0x101, size: 2.0 },
            Call::TriggerAddToArea { trigger: 0x101, position: [10.0, 13.0, 0.5] },
            Call::SetTrapTrigger { target: DOOR, on: TrapOn::Door, trigger: 0x101 },
            Call::EventAfter { ms: 3000, caller: ME, object: DOOR, kind: event_kind::SCRIPT, script: Some(event) },
            // The last of the stack: removed, the player told, destroyed.
            Call::DestroyItemMessage { id: ME, item: ITEM },
            Call::Event { caller: ME, object: ITEM, kind: event_kind::DESTROY_OBJECT, script: None, absolute: false },
            script(MODULE, ScriptEvent { kind: script_event::ACTIVATE_ITEM, objects: vec![ITEM], ..ScriptEvent::default() }),
            Call::SkillData { id: ME, objects: vec![ME, DOOR], integers: [0x5fa, 20, 6, 20, 1, 1, 0x144].map(Some).to_vec() },
            Call::VoiceChat { id: ME, chat: 0x13 },
            Call::ClearActivities { id: ME, flags: 0xe },
        ]
    );
}

#[test]
fn the_set_on_a_trapped_placeable_does_not_consume_the_mine() {
    let p = set_node(CHEST, [0.0; 3]);
    let mut m = Mock::new().working();
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    assert!(!m.calls.iter().any(|c| matches!(c, Call::ArmTrap { .. } | Call::TriggerCreator { .. } | Call::SetStackSize { .. })));
    assert_eq!(m.next_id, 0x100, "no trigger made");
}

#[test]
fn the_set_that_fails_by_more_than_ten_sets_its_mine_off() {
    // In combat with no target: a d20 of 1 (rand 0) + 6 = 7 against 18 (SetDC 18).
    let p = set_node(INVALID, [10.25, 10.0, 0.0]);
    let mut m = Mock::new().working().fighting(&[0]);
    m.ints.insert("SetDC", 18);
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    let off = ScriptEvent { kind: script_event::ENTERED, integers: vec![1, 1, 1], objects: vec![ME], ..ScriptEvent::default() };
    let at = m.calls.iter().position(|c| matches!(c, Call::SkillData { .. })).unwrap();
    assert_eq!(m.calls[at - 1], script(0x101, off));
    assert_eq!(integers(&m.calls), [0x5fa, 1, 6, 18, 0, 2, 0x144].map(Some));
    assert_eq!(m.calls[at + 1], Call::VoiceChat { id: ME, chat: 0x18 });
    // Short by 10 or less: nothing laid, the item kept (result 0).
    let mut m = Mock::new().working().fighting(&[5]);
    m.ints.insert("SetDC", 18);
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    assert!(matches!(m.calls[1], Call::SkillData { .. }), "{:?}", m.calls);
    assert_eq!(integers(&m.calls)[5], Some(0));
    // With a target the 20 is taken even in combat: a miss is 3, never critical.
    let p = set_node(CHEST, [0.0; 3]);
    let mut m = Mock::new().working().fighting(&[]);
    m.ints.insert("SetDC", 40);
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    assert_eq!(integers(&m.calls), [0x5fa, 20, 6, 40, 1, 3, 0x144].map(Some));
}

#[test]
fn the_set_with_a_target_is_never_critical() {
    // The roll is a d20 only in combat without a target object, so a door's critical branch (the
    // item used, then OnTrapTriggered with integer 1 at once) can't be reached: even a rank of
    // -20 is a taken 20's miss.
    let p = set_node(DOOR, [0.0; 3]);
    let mut m = Mock::new().working();
    m.rank = -20;
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    // A taken 20 can't be critical.
    assert!(!m.calls.iter().any(|c| matches!(c, Call::Event { object: DOOR, .. })));
    assert_eq!(integers(&m.calls)[5], Some(3));
}

// --- the replace path (legacy-hook `mines = replace`) --------------------------------------------------

/// A call's name for the order logs: its variant, and the event's kind where that tells
/// them apart.
fn short(call: &Call) -> String {
    let debug = format!("{call:?}");
    let name = debug.split([' ', '(', '{']).next().unwrap_or("").to_string();
    match call {
        Call::Event { kind, script, .. } => match (kind, script) {
            (k, None) if *k == event_kind::DESTROY_OBJECT => "Event destroy".to_string(),
            (_, Some(e)) => format!("Event script {:#x}", e.kind),
            _ => name,
        },
        _ => name,
    }
}

/// The calls the runtime replace mode makes (legacy-hook's `game::supported` is true for exactly
/// these among the mine handlers' calls: its test pins the same list).
fn replace_makes(call: &Call) -> bool {
    matches!(
        call,
        Call::ResetActivity { .. }
            | Call::AddActionToFront { .. }
            | Call::AddMoveToFront { .. }
            | Call::SetFlag { .. }
            | Call::StartTimingBar { .. }
            | Call::StopTimingBar { .. }
            | Call::SkillData { .. }
            | Call::SetTrapFlagged { .. }
            | Call::ExamineMineMessage { .. }
            | Call::Event { .. }
            | Call::SetFadeOutTime { .. }
            | Call::AreaMineRemoved { .. }
            | Call::PlaySoundSet { .. }
            | Call::GiveXp { .. }
            | Call::LoadItemTemplate { .. }
            | Call::SetPossessor { .. }
    )
}

fn log_of(m: &Mock) -> Vec<&str> {
    m.log.iter().map(String::as_str).collect()
}

const DISARMED: &str = "Event script 0x18";
const ENTERED: &str = "Event script 0xc";
const TRAP_TRIGGERED: &str = "Event script 0x1a";

#[test]
fn the_flag_writes_its_mark_before_the_broadcast_and_the_examine_tells_the_player_after() {
    for (target, on) in [(MINE, TrapOn::Trigger), (DOOR, TrapOn::Door), (CHEST, TrapOn::Placeable)] {
        let mut m = Mock::new().working();
        ai_action_flag_mine(&mut m, &node(&[Param::Object(target)])).unwrap();
        assert_eq!(log_of(&m), ["ResetActivity", "SetTrapFlagged", "SkillData", "StopTimingBar", "SetFlag"]);
        assert_eq!(m.calls[1], Call::SetTrapFlagged { target, on });
    }
    let mut m = Mock::new().working();
    ai_action_examine_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(log_of(&m), ["ResetActivity", "SkillData", "ExamineMineMessage", "StopTimingBar", "SetFlag"]);
}

#[test]
fn a_roll_in_combat_draws_one_rand_right_after_the_range_and_animation_checks() {
    // The d20 is drawn once before any write of the roll's outcome
    // out of combat nothing is drawn.
    let mut m = Mock::new().working().fighting(&[18]);
    ai_action_flag_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(log_of(&m), ["ResetActivity", "rand", "SetTrapFlagged", "SkillData", "StopTimingBar", "SetFlag"]);
    for run in [ai_action_examine_mine::<Mock>, ai_action_disarm_mine::<Mock>, ai_action_recover_mine::<Mock>] {
        let mut m = Mock::new().working();
        run(&mut m, &node(&[Param::Object(MINE)])).unwrap();
        assert!(!m.log.contains(&"rand".to_string()));
        let mut m = Mock::new().working().fighting(&[10, 11]);
        run(&mut m, &node(&[Param::Object(MINE)])).unwrap();
        assert_eq!(m.log.iter().filter(|l| *l == "rand").count(), 1);
        assert_eq!(m.log[1], "rand");
    }
}

#[test]
fn the_disarm_destroys_the_mine_and_its_events_in_the_games_order() {
    let mut m = Mock::new().working();
    ai_action_disarm_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(
        log_of(&m),
        ["ResetActivity", DISARMED, "Event destroy", "SetFadeOutTime", "AreaMineRemoved", "GiveXp", "SkillData", "StopTimingBar", "SetFlag"]
    );
    // A door's or placeable's trap: OnDisarm only; nothing destroyed, the list kept (it is
    // listed for the door itself, which stays).
    for target in [DOOR, CHEST] {
        let mut m = Mock::new().working();
        m.area = Some(vec![target]);
        ai_action_disarm_mine(&mut m, &node(&[Param::Object(target)])).unwrap();
        assert_eq!(log_of(&m), ["ResetActivity", DISARMED, "AreaMineRemoved", "GiveXp", "SkillData", "StopTimingBar", "SetFlag"]);
    }
    // Not in the party: no XP.
    let mut m = Mock::new().working();
    m.creatures.get_mut(&ME).unwrap().party = false;
    ai_action_disarm_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert!(!m.log.contains(&"GiveXp".to_string()));
}

#[test]
fn the_disarm_of_its_own_mine_destroys_it_after_its_event_too() {
    // OnDisarm, the destroy event, SetFadeOutTime. The XP is the
    // engine's uninitialized local's (GiveXpOneOf): replace mode declines this case, so the
    // call is never made.
    let mut m = Mock::new().working();
    m.traps.insert(MINE, trap(TrapOn::Trigger, 99, ME));
    ai_action_disarm_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(&log_of(&m)[..4], ["ResetActivity", DISARMED, "Event destroy", "SetFadeOutTime"]);
    assert!(m.calls.iter().any(|c| matches!(c, Call::GiveXpOneOf { .. })));
    assert!(!m.calls.iter().all(replace_makes));
}

#[test]
fn a_failed_disarm_plays_its_sound_before_the_trap_goes_off() {
    // PlaySoundSetSound, then the set-off events ( the trigger's entered event
    // a door's or placeable's OnTrapTriggered), then the broadcast.
    let mut m = Mock::new().working().fighting(&[0]);
    ai_action_disarm_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(log_of(&m), ["ResetActivity", "rand", "PlaySoundSet", ENTERED, "SkillData", "StopTimingBar", "SetFlag"]);
    let mut m = Mock::new().working().fighting(&[0]);
    ai_action_disarm_mine(&mut m, &node(&[Param::Object(DOOR)])).unwrap();
    assert_eq!(log_of(&m), ["ResetActivity", "rand", "PlaySoundSet", TRAP_TRIGGERED, "SkillData", "StopTimingBar", "SetFlag"]);
    // Short by 10 or less: only the sound.
    let mut m = Mock::new().working().fighting(&[9]);
    ai_action_disarm_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(log_of(&m), ["ResetActivity", "rand", "PlaySoundSet", "SkillData", "StopTimingBar", "SetFlag"]);
}

#[test]
fn the_recover_builds_loads_adds_and_gives_the_item_in_the_games_order() {
    let mut m = Mock::new().working();
    m.rank = 12;
    ai_action_recover_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(
        log_of(&m),
        [
            "ResetActivity",
            "Event destroy",
            "SetFadeOutTime",
            "construct_item",
            "trap_string ResRef",
            "LoadItemTemplate",
            "add_item",
            "SetPossessor",
            "AreaMineRemoved",
            "GiveXp",
            "SkillData",
            "StopTimingBar",
            "SetFlag"
        ]
    );
    // An item that joined a stack (the pointer gone) is not given; AddItem refusing it neither.
    for added in [(true, false), (false, true)] {
        let mut m = Mock::new().working();
        m.rank = 12;
        m.added = added;
        ai_action_recover_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
        assert!(m.log.contains(&"add_item".to_string()));
        assert!(!m.log.contains(&"SetPossessor".to_string()), "{added:?}");
        assert!(m.log.contains(&"AreaMineRemoved".to_string()));
    }
    // No ResRef: the item was built (and leaks, as in the game); nothing loads, adds or unlists.
    let mut m = Mock::new().working();
    m.rank = 12;
    m.strings.insert("ResRef", (false, Vec::new()));
    ai_action_recover_mine(&mut m, &node(&[Param::Object(MINE)])).unwrap();
    assert_eq!(
        log_of(&m),
        ["ResetActivity", "Event destroy", "SetFadeOutTime", "construct_item", "trap_string ResRef", "GiveXp", "SkillData", "StopTimingBar", "SetFlag"]
    );
}

#[test]
fn a_failed_recover_builds_nothing() {
    let mut m = Mock::new().working().fighting(&[0]);
    ai_action_recover_mine(&mut m, &node(&[Param::Object(CHEST)])).unwrap();
    assert_eq!(log_of(&m), ["ResetActivity", "rand", TRAP_TRIGGERED, "SkillData", "StopTimingBar", "SetFlag"]);
    assert!(!m.log.contains(&"construct_item".to_string()));
}

#[test]
fn every_call_the_four_handlers_emit_is_one_replace_mode_makes_or_a_known_decline() {
    // Every branch of the four handlers (targets of each kind, both ends of the roll, party or
    // not, own or stranger's mine, the examine with and without a player): the calls are all in
    // `replace_makes`, but the XP of the party's own mine (GiveXpOneOf) and a broadcast carrying
    // the engine's uninitialized local (a None) - the two cases the runtime preflight declines.
    type Run = fn(&mut Mock, &Node) -> Checked<Outcome>;
    let runs: [(&str, Run); 4] =
        [("flag", ai_action_flag_mine::<Mock>), ("examine", ai_action_examine_mine::<Mock>), ("disarm", ai_action_disarm_mine::<Mock>), ("recover", ai_action_recover_mine::<Mock>)];
    let mut declined = 0;
    let mut made = 0;
    for (name, run) in runs {
        for target in [MINE, DOOR, CHEST, OTHER] {
            for (rands, rank) in [(&[][..], 6), (&[0][..], 6), (&[19][..], 6), (&[0][..], 40)] {
                for (party, creator, client, added) in
                    [(true, OTHER, true, (true, true)), (false, OTHER, false, (true, false)), (true, PLAYER, true, (false, true)), (true, ME, true, (true, true))]
                {
                    let mut m = Mock::new().working();
                    if !rands.is_empty() {
                        m = m.fighting(rands);
                    }
                    m.rank = rank;
                    m.client = client;
                    m.added = added;
                    m.creatures.get_mut(&ME).unwrap().party = party;
                    m.traps.insert(MINE, trap(TrapOn::Trigger, 20, creator));
                    let outcome = run(&mut m, &node(&[Param::Object(target)]));
                    let uninitialized = m.calls.iter().any(|c| matches!(c, Call::GiveXpOneOf { .. }) || matches!(c, Call::SkillData { integers, .. } if integers.iter().any(Option::is_none)));
                    let unmade: Vec<&Call> = m.calls.iter().filter(|c| !replace_makes(c)).collect();
                    if outcome.is_err() || uninitialized {
                        declined += 1;
                        continue;
                    }
                    made += 1;
                    assert!(unmade.is_empty(), "{name} on {target:#x}: {unmade:?}");
                }
            }
        }
    }
    // Both kinds of run happen in the sweep.
    assert!(made > 100 && declined > 10, "made {made} declined {declined}");
}

#[test]
fn spawn_mine_lays_a_trigger_from_the_handlers_arguments() {
    // SpawnMine(4, point, 10, 20, creator): the bases plus the row's mods; a creature creator's
    // faction and Demolitions rank; no roll, no item, no difficulty.
    let mut m = Mock::new();
    let point = [3.0, 4.0, 0.25];
    assert_eq!(spawn_mine(&mut m, 4, point, 10, 20, ME), Ok(0x101));
    let fields = TriggerTrap {
        trap_type: 4,
        script: Some(b"k_trp_generic".to_vec()),
        detect_dc: Some(15),
        disarm_dc: Some(17),
        is_trap: 1,
        detectable: 1,
        disarmable: 1,
        faction: 2,
        owner: Some(6),
        field_244: None,
        name: 4242,
    };
    assert_eq!(
        m.calls,
        [
            Call::TriggerCreator { trigger: 0x101, creator: ME },
            Call::TriggerFields { trigger: 0x101, fields: fields.clone() },
            Call::PlaceTrigger { trigger: 0x101, position: point },
            Call::TriggerGeometry { trigger: 0x101, size: 2.0 },
            Call::TriggerAddToArea { trigger: 0x101, position: point },
            Call::AreaMineAdded { id: 0x101 },
        ]
    );
    // No creator object (or one that is neither a creature nor a placeable): faction 1, the rank
    // left as the constructor has it; the DCs wrap as ints.
    let mut m = Mock::new();
    assert_eq!(spawn_mine(&mut m, 4, point, i32::MAX, -5, INVALID), Ok(0x101));
    let Call::TriggerFields { fields: f, .. } = &m.calls[1] else { panic!() };
    assert_eq!((f.faction, f.owner, f.detect_dc, f.disarm_dc), (1, None, Some(i32::MIN + 4), Some(-8)));
    // The row is the type's int, its low byte the trap type.
    let mut m = Mock::new();
    m.subtype = 0x104;
    spawn_mine(&mut m, 0x104, point, 0, 0, OTHER).unwrap();
    let Call::TriggerFields { fields: f, .. } = &m.calls[1] else { panic!() };
    assert_eq!((f.trap_type, f.faction), (4, 1));
}

// --- 106per T3-M4 Deadly Sonic Mine on the welded BlastDoor ----------------------------------

/// 106per: T3-M4 must set the Deadly Sonic Mine (traps.2da row 16 TRAP_SONIC_DEADLY, SetDC 25) ON the
/// welded BlastDoor. On Difficult (+5) the DC is 30: a door target always takes 20 (even mid-fight), so
/// T3-M4's effective Demolitions 10 (raw ranks + INT modifier, as the Character Sheet shows it) arms the
/// door; only a short rank (the raw rank without the INT modifier) fails, which was the softlock.
#[test]
fn t3m4_sets_the_deadly_sonic_mine_on_the_106per_blast_door_on_difficult() {
    let p = set_node(DOOR, [0.0; 3]);
    for fighting in [false, true] {
        let mut m = if fighting { Mock::new().working().fighting(&[0]) } else { Mock::new().working() };
        m.difficulty = 2;
        m.subtype = 0x10;
        m.rank = 10;
        m.ints.insert("SetDC", 25);
        m.traps.insert(DOOR, Trap { flag: 0, ..trap(TrapOn::Door, 0, INVALID) });
        ai_action_set_mine(&mut m, &node(&p)).unwrap();
        assert!(
            m.calls.iter().any(|c| matches!(c, Call::ArmTrap { target: DOOR, on: TrapOn::Door, .. })),
            "fighting={fighting}: 20 + 10 meets SetDC 25 + 5 on Difficult and arms the BlastDoor: {:?}",
            m.calls
        );
        assert_eq!(integers(&m.calls), [0x5fa, 20, 10, 30, 1, 1, 0x144].map(Some), "fighting={fighting}: a taken 20, rank 10, DC 30, success");
        assert!(!m.rands.is_empty() || !fighting, "a door target never draws a d20, even in combat");
    }
    // One rank short (the raw rank without the INT modifier): nothing armed, the mine kept for a retry.
    let mut m = Mock::new().working();
    m.difficulty = 2;
    m.subtype = 0x10;
    m.rank = 9;
    m.ints.insert("SetDC", 25);
    m.traps.insert(DOOR, Trap { flag: 0, ..trap(TrapOn::Door, 0, INVALID) });
    ai_action_set_mine(&mut m, &node(&p)).unwrap();
    assert!(!m.calls.iter().any(|c| matches!(c, Call::ArmTrap { .. } | Call::SetStackSize { .. } | Call::DestroyItemMessage { .. })));
    // (A taken-20 miss reports result 3: nothing laid, the item kept.)
    assert_eq!(integers(&m.calls)[5], Some(3));
}
