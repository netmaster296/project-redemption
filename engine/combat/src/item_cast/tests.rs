use std::collections::HashMap;

use super::*;
use crate::cast::Impact;

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Field(u16, u32),
    Round(RoundActionData, Option<u32>),
    Manager(u32),
    Action { front: bool, kind: u32, group: u16, params: Vec<ActionParam> },
    Move { front: bool, mv: MoveToFront },
    Party(u32),
    Clear(u32),
    ComputeAi,
    CombatState(u32),
    Skill(Vec<u32>),
    Trap(Vec<u32>),
    Tutorial(u32),
    AreaEvent(u32, u16, i32),
    Visual(u32, u32),
    Impact(u32, Impact),
}

const ME: u32 = 0x10;
const TARGET: u32 = 0x20;
const ITEM: u32 = 0x30;
const AREA: u32 = 0x7;

struct Mock {
    me: CreatureFacts,
    objects: HashMap<u32, ObjectFacts>,
    visible: HashMap<u32, u8>,
    item: Option<ItemFacts>,
    properties: Vec<PropertyFacts>,
    launcher: bool,
    spells: HashMap<u32, u8>,
    spaces: HashMap<u32, f32>,
    due: bool,
    nodes: Vec<u32>,
    usable: bool,
    party_flags: Option<u32>,
    commandable_after_ai: bool,
    calls: Vec<Call>,
}

impl Mock {
    fn new() -> Mock {
        let me = CreatureFacts { id: ME, commandable: true, in_combat: 1, party: false, position: [2.0, 1.0, 0.0], area: Some(AREA) };
        let mut objects = HashMap::new();
        objects.insert(ME, ObjectFacts { creature: true, area: Some(AREA), position: me.position });
        objects.insert(TARGET, ObjectFacts { creature: true, area: Some(AREA), position: [13.25, -4.5, 0.125] });
        let mut spells = HashMap::new();
        spells.insert(0x57, b'S');
        spells.insert(0xf6, b'L');
        let mut spaces = HashMap::new();
        spaces.insert(ME, 0.4);
        spaces.insert(TARGET, 0.6);
        Mock {
            me,
            objects,
            visible: HashMap::from([(TARGET, 1)]),
            item: Some(ItemFacts { base_type: 6, upgrades: 0 }),
            properties: vec![PropertyFacts { kind: 10, subtype: 0x57, cost_value: 1, useable: 1, upgrade_type: 0xff }],
            launcher: false,
            spells,
            spaces,
            due: false,
            nodes: Vec::new(),
            usable: true,
            party_flags: None,
            commandable_after_ai: true,
            calls: Vec::new(),
        }
    }
}

impl ItemCastWorld for Mock {
    fn creature(&self, c: u32) -> Answer<CreatureFacts> {
        if c == ME { Ok(self.me) } else { Err(Left) }
    }
    fn object(&self, id: u32) -> Answer<Option<ObjectFacts>> {
        Ok(self.objects.get(&id).copied())
    }
    fn visible_flags(&self, _c: u32, id: u32) -> Answer<Option<u8>> {
        Ok(self.visible.get(&id).copied())
    }
    fn item(&self, item: u32) -> Answer<Option<ItemFacts>> {
        Ok(if item == ITEM { self.item } else { None })
    }
    fn active_property(&self, _item: u32, index: u32) -> Answer<Option<PropertyFacts>> {
        Ok(self.properties.get(index as usize).copied())
    }
    fn launcher_equipped(&self, _c: u32) -> Answer<bool> {
        Ok(self.launcher)
    }
    fn spell_range_letter(&self, spell: u32) -> Answer<Option<u8>> {
        Ok(self.spells.get(&spell).copied())
    }
    fn spell_ranges(&self) -> Answer<[f32; 6]> {
        Ok([0.5, 1.5, 10.0, 20.0, 30.0, 40.0])
    }
    fn personal_space(&self, c: u32) -> Answer<f32> {
        self.spaces.get(&c).copied().ok_or(Left)
    }
    fn round_has_due_action(&self, _c: u32) -> Answer<bool> {
        Ok(self.due)
    }
    fn has_node(&self, _c: u32, kind: u32) -> Answer<bool> {
        Ok(self.nodes.contains(&kind))
    }
    fn queue_empty(&self, _c: u32) -> Answer<bool> {
        Ok(self.nodes.is_empty())
    }
    fn can_use_item(&self, _c: u32, _item: u32) -> Answer<bool> {
        Ok(self.usable)
    }
    fn party_table_flags(&self) -> Answer<Option<u32>> {
        Ok(self.party_flags)
    }
    fn round_duration_base(&self) -> Answer<i32> {
        Ok(250)
    }
    fn set_field(&mut self, _c: u32, offset: u16, value: u32) -> Answer<()> {
        self.calls.push(Call::Field(offset, value));
        Ok(())
    }
    fn add_round_action(&mut self, _c: u32, action: RoundActionData, second: Option<u32>) -> Answer<()> {
        self.calls.push(Call::Round(action, second));
        Ok(())
    }
    fn action_manager(&mut self, _c: u32, n: u32) -> Answer<()> {
        self.calls.push(Call::Manager(n));
        Ok(())
    }
    fn add_action(&mut self, _c: u32, front: bool, kind: u32, group: u16, params: &[ActionParam]) -> Answer<()> {
        self.calls.push(Call::Action { front, kind, group, params: params.to_vec() });
        Ok(())
    }
    fn add_move(&mut self, _c: u32, front: bool, mv: &MoveToFront) -> Answer<()> {
        self.calls.push(Call::Move { front, mv: *mv });
        Ok(())
    }
    fn party_combat_message(&mut self, _c: u32, strref: u32) -> Answer<()> {
        self.calls.push(Call::Party(strref));
        Ok(())
    }
    fn clear_all_actions(&mut self, _c: u32, flag: u32) -> Answer<()> {
        self.calls.push(Call::Clear(flag));
        Ok(())
    }
    fn compute_ai_state(&mut self, _c: u32) -> Answer<()> {
        self.calls.push(Call::ComputeAi);
        self.me.commandable = self.commandable_after_ai;
        Ok(())
    }
    fn combat_state(&mut self, _c: u32, id: u32) -> Answer<()> {
        self.calls.push(Call::CombatState(id));
        Ok(())
    }
    fn use_skill(&mut self, _c: u32, skill: u32, sub: u32, target: u32, location: [u32; 3], area: u32, item: u32, property: u32) -> Answer<u32> {
        self.calls.push(Call::Skill(vec![skill, sub, target, location[0], area, item, property]));
        Ok(7)
    }
    fn set_trap(&mut self, _c: u32, item: u32, target: u32, location: [u32; 3], area: u32) -> Answer<u32> {
        self.calls.push(Call::Trap(vec![item, target, location[0], area]));
        Ok(9)
    }
    fn set_party_table_tutorial(&mut self, value: u32) -> Answer<()> {
        self.calls.push(Call::Tutorial(value));
        Ok(())
    }
    fn signal_area_event(&mut self, area: u32, kind: u16, integer: i32) -> Answer<()> {
        self.calls.push(Call::AreaEvent(area, kind, integer));
        Ok(())
    }
}

fn act(front: bool, kind: u32, group: u16, params: &[ActionParam]) -> Call {
    Call::Action { front, kind, group, params: params.to_vec() }
}

fn bits(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// The node point (not the target's position): 5, 6, 0.
const NODE_POINT: [f32; 3] = [5.0, 6.0, 0.0];

fn from_round(target: u32, front: u32) -> ItemCastArgs {
    ItemCastArgs { item: ITEM, property: 0, sub: 3, point: bits(NODE_POINT), target, arg_84: 0x99, area_target: 0, front, from_round: 1 }
}

fn cast_node(target: u32, group: u16, front: bool) -> Call {
    act(front, 0x2e, group, &[ActionParam::Object(ITEM), ActionParam::Int(0), ActionParam::Int(3), ActionParam::Object(target), ActionParam::Float(5.0), ActionParam::Float(6.0), ActionParam::Float(0.0)])
}

const RANGE_BOTH: u32 = 0x412c_cccd;
const RANGE_OWN: u32 = 0x4124_cccd;

#[test]
fn the_launcher_remap_is_the_jump_table() {
    // indexed by the bytes at : 0x57..0x5f -> 0xf6..0xfe
    // 0xba -> 0xff, 0xbb -> 0x100; the 90 other values in 0x57..0xbb fall to (kept).
    let table = [(0x57, 0xf6), (0x58, 0xf7), (0x59, 0xf8), (0x5a, 0xf9), (0x5b, 0xfa), (0x5c, 0xfb), (0x5d, 0xfc), (0x5e, 0xfd), (0x5f, 0xfe), (0xba, 0xff), (0xbb, 0x100)];
    for (row, spell) in table {
        assert_eq!(launcher_spell(row, true), spell, "{row:#x}");
        assert_eq!(launcher_spell(row, false), row);
    }
    for row in (0..0x200).filter(|r| !table.iter().any(|t| t.0 == *r)) {
        assert_eq!(launcher_spell(row, true), row, "{row:#x}");
    }
}

#[test]
fn the_range_keeps_the_difference_unrounded() {
    // ComputeSpellRange : fld space; fsub qword (0.1f widened); fadd dword
    // range; fstp dword - one rounding per sum. Values from that formula in float32/float64
    // (0.27f - 0.1f widened + 1.5f = 1.66999995708..., 0x3fd5c28f); rounding the difference to a
    // float first, or subtracting the double 0.1, gives 0x3fd5c290 here.
    let ranges = [0.5, 1.5, 10.0, 20.0, 30.0, 40.0];
    assert_eq!(range_of(b'T', &ranges, 0.27, None).to_bits(), 0x3fd5_c28f);
    assert_eq!(range_of(b'T', &ranges, 0.27, Some(0.27)).to_bits(), 0x3feb_851e);
    assert_eq!(crate::cast::plus_space(1.5, 0.27).to_bits(), 0x3fd5_c28f);
}

#[test]
fn the_range_rounds_each_step_to_a_float() {
    let ranges = [0.5, 1.5, 10.0, 20.0, 30.0, 40.0];
    assert_eq!(range_of(b'S', &ranges, 0.4, Some(0.6)).to_bits(), RANGE_BOTH);
    assert_eq!(range_of(b'S', &ranges, 0.4, None).to_bits(), RANGE_OWN);
    // "P" is read as "T" (ComputeSpellRange's first compare): 1.5 + 0.3 = 0x3fe66666.
    assert_eq!(range_of(b'P', &ranges, 0.4, None).to_bits(), 0x3fe6_6666);
    // An unknown letter adds to 0 (the spaces only).
    assert_eq!(range_of(b'X', &ranges, 0.4, None), range_of(0, &ranges, 0.4, None));
}

#[test]
fn from_a_script_the_cast_goes_into_the_round() {
    let mut w = Mock::new();
    w.me.in_combat = 0;
    w.due = true;
    let a = ItemCastArgs { from_round: 0, area_target: 1, arg_84: 0x55, ..from_round(TARGET, 0) };
    assert_eq!(add_item_cast_spell_actions(&mut w, ME, &a), Ok(1));
    let Call::Round(action, second) = &w.calls[0] else { panic!("{:?}", w.calls) };
    assert_eq!(*second, Some(TARGET));
    let raw = action.raw.as_ref().unwrap();
    assert_eq!(action.kind, 10);
    assert_eq!(raw[0x10 / 4], 10);
    assert_eq!((raw[0x64 / 4], raw[0x68 / 4], raw[0x6c / 4]), (ITEM, 0, 3));
    assert_eq!([raw[0x38 / 4], raw[0x3c / 4], raw[0x40 / 4]], bits(NODE_POINT));
    assert_eq!((raw[0x44 / 4], raw[0x48 / 4], raw[0x84 / 4]), (TARGET, 1, 0x55));
    // ClearData's values where writes nothing.
    assert_eq!((raw[0], raw[1], raw[2], raw[0x14 / 4], raw[0x18 / 4], raw[0x20 / 4], raw[0x7c / 4]), (0, 0, 0, INVALID, 1, INVALID, 4));
    assert_eq!(&w.calls[1..], &[Call::Manager(4), act(false, 0x3f, GROUP_NEW, &[ActionParam::Int(1)])]);

    // Nothing due: no ActionManager (AddCastSpellActions does the opposite); a combat node queued:
    // none added.
    let mut w = Mock::new();
    w.me.in_combat = 0;
    w.nodes.push(0x3f);
    add_item_cast_spell_actions(&mut w, ME, &a).unwrap();
    assert_eq!(w.calls.len(), 1, "{:?}", w.calls);
}

#[test]
fn from_the_round_a_target_out_of_range_gets_the_nodes_at_the_front() {
    let mut w = Mock::new();
    assert_eq!(add_item_cast_spell_actions(&mut w, ME, &from_round(TARGET, 1)), Ok(1));
    let range = f32::from_bits(RANGE_BOTH);
    let expected = vec![
        Call::Field(0x568, INVALID),
        Call::Field(0x56c, INVALID),
        cast_node(TARGET, GROUP_NEW, true),
        act(true, 0x13, GROUP_CURRENT, &[ActionParam::Object(TARGET)]),
        act(true, 0x11, GROUP_CURRENT, &[ActionParam::Object(TARGET), ActionParam::Int(1), ActionParam::Float(range), ActionParam::Float(range), ActionParam::Int(1), ActionParam::Int(0), ActionParam::Int(1)]),
        Call::Move { front: true, mv: MoveToFront::new(GROUP_CURRENT, [13.25, -4.5, 0.125], AREA, TARGET, 1, range, 0.0, 1) },
        Call::Field(0x568, TARGET),
    ];
    assert_eq!(w.calls, expected);
}

/// The same within range (the target 10.7 m away: d2 0x42e4fae1 against the range's square
/// 0x42e947af): no move.
#[test]
fn from_the_round_a_target_in_range_needs_no_move() {
    let mut w = Mock::new();
    w.objects.get_mut(&TARGET).unwrap().position = [12.7, 1.0, 0.0];
    add_item_cast_spell_actions(&mut w, ME, &from_round(TARGET, 1)).unwrap();
    assert!(!w.calls.iter().any(|c| matches!(c, Call::Move { .. })), "{:?}", w.calls);
    assert_eq!(w.calls.len(), 6);
}

/// No target: 0x31 (the point) then 0x12 (x, y, z, area, OBJECT_INVALID, 1, range, 1); the range
/// without a target term; an area target writes the area's id into.
#[test]
fn from_the_round_a_point_gets_the_point_nodes() {
    let mut w = Mock::new();
    let a = ItemCastArgs { area_target: 1, ..from_round(INVALID, 1) };
    add_item_cast_spell_actions(&mut w, ME, &a).unwrap();
    let range = f32::from_bits(RANGE_OWN);
    let expected = vec![
        Call::Field(0x568, INVALID),
        Call::Field(0x56c, INVALID),
        cast_node(INVALID, GROUP_NEW, true),
        act(true, 0x31, GROUP_CURRENT, &[ActionParam::Float(5.0), ActionParam::Float(6.0), ActionParam::Float(0.0)]),
        act(true, 0x12, GROUP_CURRENT, &[ActionParam::Float(5.0), ActionParam::Float(6.0), ActionParam::Float(0.0), ActionParam::Object(AREA), ActionParam::Object(INVALID), ActionParam::Int(1), ActionParam::Float(range), ActionParam::Int(1)]),
        Call::Field(0x568, AREA),
    ];
    assert_eq!(w.calls, expected);
}

/// At the end: far, the move first with the new group, then
/// 0x11, 0x13 and the cast in the current one; near, 0x11 takes the new group.
#[test]
fn at_the_end_the_order_is_move_check_face_cast() {
    let mut w = Mock::new();
    add_item_cast_spell_actions(&mut w, ME, &from_round(TARGET, 0)).unwrap();
    let kinds: Vec<(bool, u32, u16)> = w
        .calls
        .iter()
        .filter_map(|c| match c {
            Call::Action { front, kind, group, .. } => Some((*front, *kind, *group)),
            Call::Move { front, mv } => Some((*front, 1, mv.group)),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, vec![(false, 1, GROUP_NEW), (false, 0x11, GROUP_CURRENT), (false, 0x13, GROUP_CURRENT), (false, 0x2e, GROUP_CURRENT)]);
    let mut w = Mock::new();
    w.objects.get_mut(&TARGET).unwrap().position = [12.7, 1.0, 0.0];
    add_item_cast_spell_actions(&mut w, ME, &from_round(TARGET, 0)).unwrap();
    let groups: Vec<(u32, u16)> = w.calls.iter().filter_map(|c| if let Call::Action { kind, group, .. } = c { Some((*kind, *group)) } else { None }).collect();
    assert_eq!(groups, vec![(0x11, GROUP_NEW), (0x13, GROUP_CURRENT), (0x2e, GROUP_CURRENT)]);
}

/// The party bar's message: a party member out of range, d2 above 0.25
/// (`fcomp qword [0.25]; test ah, 0x41; jne`).
#[test]
fn a_party_member_moving_into_range_gets_the_message() {
    let mut w = Mock::new();
    w.me.party = true;
    add_item_cast_spell_actions(&mut w, ME, &from_round(TARGET, 1)).unwrap();
    assert!(w.calls.contains(&Call::Party(0xa5ed)));
    // Exactly 0.5 m out of a range of 0 (spell row without a range letter and no personal
    // spaces): d2 0.25 is not above 0.25.
    let mut w = Mock::new();
    w.me.party = true;
    w.spells.insert(0x57, 0);
    w.spaces.insert(ME, 0.1);
    let a = ItemCastArgs { point: bits([2.5, 1.0, 0.0]), ..from_round(INVALID, 1) };
    add_item_cast_spell_actions(&mut w, ME, &a).unwrap();
    assert!(w.calls.iter().any(|c| matches!(c, Call::Move { .. })), "out of a zero range");
    assert!(!w.calls.contains(&Call::Party(0xa5ed)), "{:?}", w.calls);
}

#[test]
fn the_refusals() {
    let refused = |f: &dyn Fn(&mut Mock)| {
        let mut w = Mock::new();
        f(&mut w);
        let r = add_item_cast_spell_actions(&mut w, ME, &from_round(TARGET, 1));
        (r, w.calls)
    };
    let two = vec![Call::Field(0x568, INVALID), Call::Field(0x56c, INVALID)];
    assert_eq!(refused(&|w| w.objects.get_mut(&TARGET).unwrap().area = Some(8)), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| w.objects.remove(&TARGET).map(|_| ()).unwrap()), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| w.visible.clear()), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| { w.visible.insert(TARGET, 0b0100); }), (Ok(0), two.clone()), "listen field 1");
    assert_eq!(refused(&|w| { w.visible.insert(TARGET, 0b1_0000); }), (Ok(0), two.clone()), "invisible, not seen");
    assert_eq!(refused(&|w| { w.visible.insert(TARGET, 0b1_0001); }).0, Ok(1), "invisible but seen");
    assert_eq!(refused(&|w| { w.visible.clear(); w.me.party = true; }).0, Ok(1), "a party member isn't asked");
    assert_eq!(refused(&|w| w.item = None), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| { w.spells.remove(&0x57); }), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| { w.me.area = None; w.objects.get_mut(&TARGET).unwrap().area = None; }), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| w.me.commandable = false), (Ok(0), two.clone()));
    assert_eq!(refused(&|w| w.properties.clear()).0, Err(Left));
    // A launcher: the grenade's row 0x57 becomes spell 0xf6 (an 'L' spell here: 20 m, in range).
    let (r, calls) = refused(&|w| w.launcher = true);
    assert_eq!(r, Ok(1));
    assert!(!calls.iter().any(|c| matches!(c, Call::Move { .. })), "the launcher's L range reaches");
}

/// UseItem: the cast path into AddItemCastSpellActions with (item, property, sub
/// location, target, flag, target == OBJECT_INVALID, in combat with an attack queued, 0)
#[test]
fn use_item_puts_the_cast_in_the_round() {
    let mut w = Mock::new();
    w.nodes.push(0xc);
    assert_eq!(use_item(&mut w, ME, ITEM, 0, 3, TARGET, bits(NODE_POINT), AREA, 0x42), Ok(1));
    let Call::Round(action, _) = &w.calls[0] else { panic!() };
    let raw = action.raw.as_ref().unwrap();
    assert_eq!((raw[0x44 / 4], raw[0x48 / 4], raw[0x84 / 4], raw[0x6c / 4]), (TARGET, 0, 0x42, 3));
    // At a point: the area target 1.
    let mut w = Mock::new();
    use_item(&mut w, ME, ITEM, 0, 0, INVALID, bits(NODE_POINT), AREA, 0).unwrap();
    let Call::Round(action, _) = &w.calls[0] else { panic!() };
    assert_eq!(action.raw.as_ref().unwrap()[0x48 / 4], 1);
}

#[test]
fn use_item_refusals_and_other_paths() {
    let run = |f: &dyn Fn(&mut Mock)| {
        let mut w = Mock::new();
        f(&mut w);
        let r = use_item(&mut w, ME, ITEM, 0, 0, TARGET, bits(NODE_POINT), AREA, 0);
        (r, w.calls)
    };
    assert_eq!(run(&|w| w.item = None), (Ok(0), vec![]));
    assert_eq!(run(&|w| w.usable = false), (Ok(0), vec![]));
    assert_eq!(run(&|w| w.properties.clear()), (Ok(0), vec![]));
    // Not Useable: nothing, 0.
    assert_eq!(run(&|w| w.properties[0].useable = 0), (Ok(0), vec![]));
    // The upgrade slot it needs isn't filled: the cast-spell branch is skipped and
    // neither 0x25 nor 0x2e matches.
    assert_eq!(run(&|w| w.properties[0].upgrade_type = 3), (Ok(0), vec![]));
    assert_eq!(run(&|w| { w.properties[0].upgrade_type = 3; w.item.as_mut().unwrap().upgrades = 8; }).0, Ok(1));
    // A creature target with the listen field 1: 2 at once, no tutorial.
    assert_eq!(run(&|w| { w.visible.insert(TARGET, 0b0100); w.me.party = true; w.party_flags = Some(2); }), (Ok(UNSEEN), vec![]));
    // A skill property: UseSkill(6, 0, target, location, area, item, property).
    let (r, calls) = run(&|w| w.properties[0].kind = 0x25);
    assert_eq!(r, Ok(7));
    assert_eq!(calls, vec![Call::Skill(vec![6, 0, TARGET, 5.0f32.to_bits(), AREA, ITEM, 0])]);
    // A trap kit:.
    let (r, calls) = run(&|w| w.properties[0].kind = 0x2e);
    assert_eq!(r, Ok(9));
    assert_eq!(calls, vec![Call::Trap(vec![ITEM, TARGET, 5.0f32.to_bits(), AREA])]);
}

/// The party table's tutorial flags: bit 2 first; else bit 0x80 unless
/// the item's base type is 0x14; then the script event 0xb (integer 0xfa1) to the area.
#[test]
fn use_item_raises_the_tutorial_flag_for_a_party_member() {
    let tail = |flags: Option<u32>, base: u8, party: bool| {
        let mut w = Mock::new();
        w.me.party = party;
        w.party_flags = flags;
        w.item.as_mut().unwrap().base_type = base;
        w.properties[0].kind = 0x2e;
        use_item(&mut w, ME, ITEM, 0, 0, TARGET, bits(NODE_POINT), AREA, 0).unwrap();
        w.calls.split_off(1)
    };
    assert_eq!(tail(Some(0x82), 6, true), vec![Call::Tutorial(2), Call::AreaEvent(AREA, 0xb, 0xfa1)]);
    assert_eq!(tail(Some(0x80), 6, true), vec![Call::Tutorial(0x80), Call::AreaEvent(AREA, 0xb, 0xfa1)]);
    assert_eq!(tail(Some(0x80), 0x14, true), vec![]);
    assert_eq!(tail(None, 6, true), vec![]);
    assert_eq!(tail(Some(2), 6, false), vec![]);
}

#[test]
fn the_round_retarget_queues_0x44_at_the_front() {
    let mut w = Mock::new();
    assert_eq!(retarget(&mut w, ME, 0, TARGET, 0, 0, 1, 1), Ok(1));
    assert_eq!(w.calls, vec![Call::ComputeAi, act(true, 0x44, GROUP_NEW, &[ActionParam::Object(TARGET)]), Call::CombatState(ME)]);
    // ClearAllActions(1) first with `clear`; at the end without `front`.
    let mut w = Mock::new();
    retarget(&mut w, ME, 0, TARGET, 0, 1, 0, 1).unwrap();
    assert_eq!(w.calls, vec![Call::ComputeAi, Call::Clear(1), act(false, 0x44, GROUP_NEW, &[ActionParam::Object(TARGET)]), Call::CombatState(ME)]);
    let mut w = Mock::new();
    w.commandable_after_ai = false;
    assert_eq!(retarget(&mut w, ME, 0, TARGET, 0, 0, 1, 1), Ok(0));
    assert_eq!(w.calls, vec![Call::ComputeAi]);
    // Mode 1: 0x45 at the end; another mode: nothing; no commands: 0 before anything.
    let mut w = Mock::new();
    assert_eq!(retarget(&mut w, ME, 1, TARGET, 0, 0, 1, 1), Ok(1));
    assert_eq!(w.calls, vec![act(false, 0x45, GROUP_NEW, &[])]);
    let mut w = Mock::new();
    assert_eq!(retarget(&mut w, ME, 2, TARGET, 0, 0, 1, 1), Ok(1));
    assert!(w.calls.is_empty());
    let mut w = Mock::new();
    w.me.commandable = false;
    assert_eq!(retarget(&mut w, ME, 0, TARGET, 0, 0, 1, 1), Ok(0));
    assert!(w.calls.is_empty());
}

#[test]
fn the_client_retarget_goes_into_the_round() {
    let mut w = Mock::new();
    w.me.in_combat = 0;
    assert_eq!(retarget(&mut w, ME, 0, TARGET, 0x77, 0, 0, 0), Ok(1));
    let Call::Round(action, second) = &w.calls[0] else { panic!() };
    assert_eq!(*second, None);
    assert_eq!((action.kind, action.animation, action.duration, action.flag_c, action.target, action.param_84), (0xd, 0x2711, 3250, 0, TARGET, 0x77));
    assert_eq!(&w.calls[1..], &[Call::Manager(4), act(true, 0x3f, GROUP_NEW, &[ActionParam::Int(1)])]);
}

#[test]
fn the_weapon_switch() {
    let mut w = Mock::new();
    assert_eq!(weapon_switch(&mut w, ME, 1), Ok(1));
    assert_eq!(w.calls, vec![Call::Clear(1), act(false, 0x47, GROUP_NEW, &[])]);
    let mut w = Mock::new();
    w.me.in_combat = 0;
    w.nodes.push(0x1e);
    weapon_switch(&mut w, ME, 0).unwrap();
    let Call::Round(action, _) = &w.calls[1] else { panic!("{:?}", w.calls) };
    assert_eq!((action.kind, action.duration), (0xe, 1000));
    assert_eq!(w.calls[0], Call::Manager(4));
    assert_eq!(w.calls[2], act(false, 0x3f, GROUP_NEW, &[ActionParam::Int(1)]));
    let mut w = Mock::new();
    weapon_switch(&mut w, ME, 0).unwrap();
    assert_eq!(w.calls, vec![Call::Clear(1), act(false, 0x47, GROUP_NEW, &[])], "in combat (1), an empty queue");
    let mut w = Mock::new();
    w.me.commandable = false;
    assert_eq!(weapon_switch(&mut w, ME, 1), Ok(0));
    assert!(w.calls.is_empty());
}

// --- the placeable's cast --------------------------------------------------------------------------

struct Placeable {
    dead: bool,
    spell: Option<SpellInfo>,
    target_at: Option<[f32; 3]>,
    calls: Vec<Call>,
}

impl PlaceableCastWorld for Placeable {
    fn dead(&self, _p: u32) -> Answer<bool> {
        Ok(self.dead)
    }
    fn spell_info(&self, _spell: u32) -> Answer<Option<SpellInfo>> {
        Ok(self.spell)
    }
    fn position_and_area(&self, _p: u32) -> Answer<([f32; 3], Option<u32>)> {
        Ok(([0.0; 3], None))
    }
    fn object_position(&self, _id: u32) -> Answer<Option<[f32; 3]>> {
        Ok(self.target_at)
    }
    fn set_cast_field(&mut self, _p: u32, offset: u16, value: u32) -> Answer<()> {
        self.calls.push(Call::Field(offset, value));
        Ok(())
    }
    fn cast_visual(&mut self, _p: u32, spell: u32, target: u32) -> Answer<()> {
        self.calls.push(Call::Visual(spell, target));
        Ok(())
    }
    fn schedule_impact(&mut self, _p: u32, ms: u32, impact: Impact) -> Answer<()> {
        self.calls.push(Call::Impact(ms, impact));
        Ok(())
    }
}

#[test]
fn the_placeable_cast() {
    let mut script = [0u8; 16];
    script[..6].copy_from_slice(b"k_trap");
    // A highballistic path (3): a flat 2000 ms whatever the distance.
    let spell = SpellInfo { proj: 1, proj_type: 3, impact_script: script, ..SpellInfo::default() };
    let node = PlaceableCastNode { spell: 0x40, unused: 9, target: TARGET, point: bits([1.0, 2.0, 3.0]), flags: 0 };
    let mut w = Placeable { dead: false, spell: Some(spell), target_at: Some([4.0, 0.0, 0.0]), calls: Vec::new() };
    assert_eq!(placeable_cast_spell(&mut w, 0x50, &node), Ok(2));
    let fields = vec![
        Call::Field(0x1e4, 0x40),
        Call::Field(0x1e0, TARGET),
        Call::Field(0x1d4, 1.0f32.to_bits()),
        Call::Field(0x1d8, 2.0f32.to_bits()),
        Call::Field(0x1dc, 3.0f32.to_bits()),
        Call::Field(0x1f0, 0),
        Call::Field(0x208, 0),
        Call::Field(0x1ec, 2000),
    ];
    assert_eq!(&w.calls[..8], &fields[..]);
    let impact = Impact { spell: 0x40, caster: 0x50, target: TARGET, object: INVALID, position: [1.0, 2.0, 3.0], script: b"k_trap".to_vec(), area: INVALID, cost: 0 };
    assert_eq!(&w.calls[8..], &[Call::Visual(0x40, TARGET), Call::Impact(2000, impact), Call::Field(0x1f0, 1)]);
    // Fake (bit 31): the visual and only. Proj 0: no travel.
    let mut w = Placeable { dead: false, spell: Some(SpellInfo { proj: 0, ..spell }), target_at: None, calls: Vec::new() };
    let fake = PlaceableCastNode { flags: 0x8000_0000, ..node };
    assert_eq!(placeable_cast_spell(&mut w, 0x50, &fake), Ok(2));
    assert_eq!(&w.calls[7..], &[Call::Field(0x1ec, 0), Call::Visual(0x40, TARGET), Call::Field(0x1f0, 1)]);
    let mut w = Placeable { dead: true, spell: Some(spell), target_at: None, calls: Vec::new() };
    assert_eq!(placeable_cast_spell(&mut w, 0x50, &node), Ok(3));
    let mut w = Placeable { dead: false, spell: None, target_at: None, calls: Vec::new() };
    assert_eq!(placeable_cast_spell(&mut w, 0x50, &node), Ok(3));
    assert!(w.calls.is_empty());
}
