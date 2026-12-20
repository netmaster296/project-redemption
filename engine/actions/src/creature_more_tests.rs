use std::collections::HashMap;

use super::*;


#[derive(Default)]
struct Locks {
    kind: Option<Lockable>,
    state: u32,
    tag: Vec<u8>,
    removes: bool,
    carried: HashMap<Vec<u8>, u32>,
    slots: HashMap<u32, (u32, Vec<u8>)>,
    asked: Vec<String>,
    calls: Vec<KeyCall>,
}

impl KeyWorld for Locks {
    fn id(&mut self) -> u32 {
        0x40
    }
    fn lockable(&mut self, _target: u32) -> Option<Lockable> {
        self.kind
    }
    fn lock_state(&mut self, _target: u32, _kind: Lockable) -> u32 {
        self.state
    }
    fn key_tag(&mut self, _target: u32, _kind: Lockable) -> Vec<u8> {
        self.tag.clone()
    }
    fn removes_key(&mut self, _target: u32, _kind: Lockable) -> bool {
        self.removes
    }
    fn carried_item_with_tag(&mut self, tag: &[u8]) -> Option<u32> {
        self.asked.push(String::from_utf8_lossy(tag).into_owned());
        self.carried.get(tag).copied()
    }
    fn equipped(&mut self, slot: u32) -> Option<(u32, Vec<u8>)> {
        self.slots.get(&slot).cloned()
    }
    fn call(&mut self, call: KeyCall) {
        self.calls.push(call);
    }
}

#[test]
fn a_lock_already_as_wanted_or_no_key_tag() {
    let mut w = Locks { kind: Some(Lockable::Door), state: 1, tag: b"Key".to_vec(), ..Locks::default() };
    // == want: 1 with nothing done.
    assert_eq!(try_key(&mut w, 9, 1), 1);
    assert!(w.calls.is_empty() && w.asked.is_empty());
    // No tag: 0.
    w.tag.clear();
    assert_eq!(try_key(&mut w, 9, 0), 0);
    // Neither a door nor a placeable: 0.
    w.kind = None;
    assert_eq!(try_key(&mut w, 9, 1), 0);
}

#[test]
fn a_door_looks_for_its_key_lowered_a_placeable_as_it_is() {
    let mut w = Locks { kind: Some(Lockable::Door), tag: b"MyKey".to_vec(), removes: true, ..Locks::default() };
    w.carried.insert(b"mykey".to_vec(), 0x77);
    assert_eq!(try_key(&mut w, 9, 1), 1);
    assert_eq!(w.asked, ["mykey"]);
    assert_eq!(
        w.calls,
        [KeyCall::RemoveKey { creature: 0x40, key: 0x77 }, KeyCall::SetLock { target: 9, kind: Lockable::Door, value: 1 }, KeyCall::Feedback(0x10)]
    );
    let mut w = Locks { kind: Some(Lockable::Placeable), tag: b"MyKey".to_vec(), ..Locks::default() };
    w.carried.insert(b"mykey".to_vec(), 0x77);
    // The placeable's search keeps the case: not found among the carried; an equipped item whose
    // tag TypeMatches (case and all) opens it, the first slot that does.
    w.slots.insert(4, (0x51, b"mykey".to_vec()));
    w.slots.insert(8, (0x52, b"MyKey".to_vec()));
    w.slots.insert(16, (0x53, b"MyKey".to_vec()));
    assert_eq!(try_key(&mut w, 9, 1), 1);
    assert_eq!(w.asked, ["MyKey"]);
    assert_eq!(w.calls, [KeyCall::SetLock { target: 9, kind: Lockable::Placeable, value: 1 }, KeyCall::Feedback(0x10)]);
    // None anywhere: 0.
    let mut w = Locks { kind: Some(Lockable::Placeable), tag: b"k".to_vec(), ..Locks::default() };
    assert_eq!(try_key(&mut w, 9, 1), 0);
    assert!(w.calls.is_empty());
}

// --- SetAnimation ---

#[derive(Default)]
struct Anim {
    dead: u32,
    party: bool,
    hp: i16,
    max: i16,
    state: u8,
    combat: bool,
    client: Option<bool>,
    held: u32,
    log: Vec<String>,
}

impl AnimationWorld for Anim {
    fn dead(&mut self) -> u32 {
        self.dead
    }
    fn party_member(&mut self) -> bool {
        self.party
    }
    fn current_hit_points(&mut self) -> i16 {
        self.hp
    }
    fn max_hit_points(&mut self) -> i16 {
        self.max
    }
    fn ambient_state(&mut self) -> u8 {
        self.state
    }
    fn in_combat(&mut self) -> bool {
        self.combat
    }
    fn injured_anim_disabled(&mut self) -> bool {
        false
    }
    fn shows_injured_gait(&mut self) -> bool {
        false
    }
    fn stealthed(&mut self) -> bool {
        false
    }
    fn has_feat(&mut self, _feat: u32) -> bool {
        false
    }
}

impl SetAnimationWorld for Anim {
    fn client_fire_and_forget(&mut self, _animation: u16) -> Option<bool> {
        self.client
    }
    fn animation(&mut self) -> u32 {
        self.held
    }
    fn set_dirty(&mut self) {
        self.log.push("dirty".into());
    }
    fn set_animation_field(&mut self, animation: u32) {
        self.log.push(format!("{animation:#x}"));
        self.held = animation;
    }
}

#[test]
fn set_animation_dirties_unless_a_fire_and_forget_is_held_already() {
    let mut w = Anim { hp: 10, max: 10, ..Anim::default() };
    assert_eq!(set_animation(&mut w, 10000), Some(10000));
    assert_eq!(w.log, ["dirty", "0x2710"]);
    let mut w = Anim { hp: 10, max: 10, client: Some(true), held: 0x2716, ..Anim::default() };
    assert_eq!(set_animation(&mut w, 0x2716), Some(0x2716));
    assert_eq!(w.log, ["0x2716"]);
    let mut w = Anim { hp: 10, max: 10, client: Some(false), held: 0x2716, ..Anim::default() };
    set_animation(&mut w, 0x2716);
    assert_eq!(w.log, ["dirty", "0x2716"]);
    // In combat, READY is PAUSE; the form of state 3 is 0x2718.
    let mut w = Anim { hp: 10, max: 10, combat: true, ..Anim::default() };
    assert_eq!(set_animation(&mut w, 10000), Some(0x2711));
    let mut w = Anim { hp: 10, max: 10, state: 3, ..Anim::default() };
    assert_eq!(set_animation(&mut w, 0x2711), Some(0x2718));
    // The dead keep theirs (nothing written) but for a death animation.
    let mut w = Anim { dead: 1, ..Anim::default() };
    assert_eq!(set_animation(&mut w, 10000), None);
    assert!(w.log.is_empty());
    assert_eq!(set_animation(&mut w, 0x27ac), Some(0x27ac));
}

// --- the rest ---

#[derive(Default)]
struct Rest {
    dead: bool,
    pc: u32,
    no_rest: Option<u32>,
    target: u32,
    excited: u32,
    calls: Vec<RestCall>,
}

impl RestWorld for Rest {
    fn id(&mut self) -> u32 {
        0x40
    }
    fn dead(&mut self) -> bool {
        self.dead
    }
    fn pc(&mut self) -> u32 {
        self.pc
    }
    fn area_no_rest(&mut self) -> Option<u32> {
        self.no_rest
    }
    fn target_within_30(&mut self) -> u32 {
        self.target
    }
    fn excited(&mut self) -> u32 {
        self.excited
    }
    fn module_id(&mut self) -> u32 {
        0x7e
    }
    fn call(&mut self, call: RestCall) {
        self.calls.push(call);
    }
}

#[test]
fn the_rest_and_its_refusals() {
    use RestCall::*;
    // A PC in an area with : 0x36, nothing else.
    let mut w = Rest { pc: 1, no_rest: Some(1), target: INVALID, ..Rest::default() };
    start_rest(&mut w);
    assert_eq!(w.calls, [Feedback(0x36)]);
    // Anyone else ignores the area; an enemy near: 0xba.
    let mut w = Rest { pc: 0, no_rest: Some(1), target: 5, ..Rest::default() };
    start_rest(&mut w);
    assert_eq!(w.calls, [Feedback(0xba)]);
    // A PC still excited: the actions cleared, then 0x11.
    let mut w = Rest { pc: 1, no_rest: Some(0), target: INVALID, excited: 1, ..Rest::default() };
    start_rest(&mut w);
    assert_eq!(w.calls, [ClearAllActions, Feedback(0x11)]);
    let mut w = Rest { pc: 1, target: INVALID, ..Rest::default() };
    start_rest(&mut w);
    assert_eq!(
        w.calls,
        [
            ClearAllActions,
            ClearRestFields,
            ClearActivities(0xf),
            SetActivity(8, 1),
            ActionManager(8),
            Feedback(0x12),
            RestEvent { creature: 0x40, module: 0x7e },
            AddRestAction { pc: 1 }
        ]
    );
    // An NPC excited still rests, without the feedback and the event.
    let mut w = Rest { pc: 0, target: INVALID, excited: 9, ..Rest::default() };
    start_rest(&mut w);
    assert_eq!(w.calls, [ClearAllActions, ClearRestFields, ClearActivities(0xf), SetActivity(8, 1), ActionManager(8), AddRestAction { pc: 0 }]);
    // The dead: nothing.
    let mut w = Rest { dead: true, ..Rest::default() };
    start_rest(&mut w);
    assert!(w.calls.is_empty());
}


#[derive(Default)]
struct Stack {
    size: u16,
    merges: bool,
    equipped: u32,
    slots: HashMap<u32, u32>,
    calls: Vec<MergeCall>,
}

impl MergeWorld for Stack {
    fn stack_size(&mut self, _target: u32) -> u16 {
        self.size
    }
    fn merge(&mut self, _target: u32, _item: u32) -> bool {
        self.merges
    }
    fn in_inventory(&mut self, _target: u32) -> u32 {
        self.equipped
    }
    fn equipped(&mut self, slot: u32) -> Option<u32> {
        self.slots.get(&slot).copied()
    }
    fn call(&mut self, call: MergeCall) {
        self.calls.push(call);
    }
}

#[test]
fn an_item_onto_a_stack() {
    // Not stackable (`cmp 1; jle`): nothing.
    let mut w = Stack { size: 1, merges: true, ..Stack::default() };
    merge_onto(&mut w, 7, 8);
    assert!(w.calls.is_empty());
    // Merged: removed and deleted.
    let mut w = Stack { size: 10, merges: true, ..Stack::default() };
    merge_onto(&mut w, 7, 8);
    assert_eq!(w.calls, [MergeCall::RemoveAndDelete { item: 8 }]);
    // Not merged, the target equipped in slot 0x10: the item equipped there.
    let mut w = Stack { size: 10, equipped: 1, ..Stack::default() };
    w.slots.insert(0x10, 7);
    merge_onto(&mut w, 7, 8);
    assert_eq!(w.calls, [MergeCall::Equip { item: 8, slot: 0x10 }]);
    // Not equipped: nothing.
    let mut w = Stack { size: 10, equipped: 0, ..Stack::default() };
    w.slots.insert(0x10, 7);
    merge_onto(&mut w, 7, 8);
    assert!(w.calls.is_empty());
}
