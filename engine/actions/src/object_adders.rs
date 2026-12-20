//! The script functions and the client's inputs reach them (ActionOpenDoor, ActionUnlockObject
//! the player's lock and door clicks: legacy-hook's inputs/calls.rs makes them as game calls).
//! What they do to the game is `Added`, in the game's order; the adder's return value is the
//! function's.

use crate::interact::{Checked, Decline, MoveToPoint, Param, length_squared, sub};

/// Action kinds the adders queue (the AddAction kind word).
pub const OPEN_DOOR: u32 = 0x14;
pub const CLOSE_DOOR: u32 = 0x15;
pub const UNLOCK_OBJECT: u32 = 0x26;
pub const LOCK_OBJECT: u32 = 0x27;
/// action (0x43), one object parameter.
pub const KIND_0X43: u32 = 0x43;
/// The group every adder passes (AddAction's second argument).
pub const GROUP: u16 = 0xffff;
/// The Security skill (skills.2da row 6).
pub const SECURITY: u8 = 6;

/// What the adders read of the object.
pub trait AdderWorld {
    /// : the object takes commands (nonzero).
    fn commandable(&self, object: u32) -> bool;
    /// AsSWSCreature is not null.
    fn is_creature(&self, object: u32) -> bool;
    fn can_use_skill(&self, creature: u32, skill: u8) -> bool;
}

/// What an adder does to the game.
#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    /// CSWSObject::AddAction(kind, group, params...) on the object.
    Action { object: u32, kind: u32, group: u16, params: Vec<Param> },
    /// CSWSCreature::SendFeedbackMessage(message, null) to the creature.
    Feedback { creature: u32, message: u32 },
    /// CSWSObject::AddAction(kind, group, 5, situation) on the object: a script situation as the
    /// one parameter (type 5).
    Situation { object: u32, kind: u32, group: u16, situation: u32 },
    /// CVirtualMachine::DeleteScriptSituation(situation): a situation the object would not take.
    DeleteSituation(u32),
    /// CSWSCreature::AddMoveToPointAction on the creature (the take adder's walk to the object).
    Move { creature: u32, mv: MoveToPoint },
}

fn add(w: &impl AdderWorld, object: u32, kind: u32, params: Vec<Param>, out: &mut Vec<Added>) -> bool {
    if !w.commandable(object) {
        return false;
    }
    out.push(Added::Action { object, kind, group: GROUP, params });
    true
}

pub fn add_open_door(w: &impl AdderWorld, object: u32, door: u32, flag: i32, out: &mut Vec<Added>) -> bool {
    add(w, object, OPEN_DOOR, vec![Param::Object(door), Param::Int(flag)], out)
}

pub fn add_close_door(w: &impl AdderWorld, object: u32, door: u32, flag: i32, out: &mut Vec<Added>) -> bool {
    add(w, object, CLOSE_DOOR, vec![Param::Object(door), Param::Int(flag)], out)
}

pub fn add_unlock_object(w: &impl AdderWorld, object: u32, target: u32, item: u32, flag: i32, out: &mut Vec<Added>) -> bool {
    if w.is_creature(object) && !w.can_use_skill(object, SECURITY) {
        out.push(Added::Feedback { creature: object, message: 0 });
        return false;
    }
    add(w, object, UNLOCK_OBJECT, vec![Param::Object(target), Param::Object(item), Param::Int(flag)], out)
}

pub fn add_lock_object(w: &impl AdderWorld, object: u32, target: u32, out: &mut Vec<Added>) -> bool {
    if w.is_creature(object) && !w.can_use_skill(object, SECURITY) {
        return false;
    }
    add(w, object, LOCK_OBJECT, vec![Param::Object(target)], out)
}

/// The use-object action (CSWSObject::AddUseObjectAction's kind) and ActionDoCommand's.
pub const USE_OBJECT: u32 = 0x28;
pub const DO_COMMAND: u32 = 0x25;

pub fn add_use_object(w: &impl AdderWorld, object: u32, target: u32, out: &mut Vec<Added>) -> bool {
    add(w, object, USE_OBJECT, vec![Param::Object(target)], out)
}

pub fn add_do_command(w: &impl AdderWorld, object: u32, situation: u32, out: &mut Vec<Added>) -> bool {
    if !w.commandable(object) {
        out.push(Added::DeleteSituation(situation));
        return false;
    }
    out.push(Added::Situation { object, kind: DO_COMMAND, group: GROUP, situation });
    true
}

pub fn add_action_0x43(w: &impl AdderWorld, object: u32, target: u32, out: &mut Vec<Added>) -> bool {
    add(w, object, KIND_0X43, vec![Param::Object(target)], out)
}

/// The give-item and take-item actions.
pub const GIVE_ITEM: u32 = 0x22;
pub const TAKE_ITEM: u32 = 0x23;
/// The give adder's group (the current one) and the take adder's walk: within 5 m (25.0, the
/// double at, against the squared distance) it walks, beyond it runs; to the object's
/// position within 1.0.
pub const GIVE_GROUP: u16 = 0xfffe;
pub const TAKE_RUN_SQUARED: f64 = 25.0;
pub const TAKE_RANGE: f32 = 1.0;

/// An object finds with an AsSWSObject: its position and its area's id
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwsObject {
    pub position: [f32; 3],
    pub area: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldItem {
    pub possessor: u32,
    pub stack: i32,
}

/// What the give and take adders read beyond `AdderWorld`.
pub trait ItemAdderWorld: AdderWorld {
    fn sws_object(&self, id: u32) -> Option<SwsObject>;
    /// CServerExoApp::GetItemByGameObjectID(id); None for no item.
    fn item(&self, id: u32) -> Option<HeldItem>;
    /// CServerExoApp::GetCreatureByGameObjectID(id)'s (a party member); None for no creature.
    fn creature_party(&self, id: u32) -> Option<bool>;
    /// The object's own position.
    fn position(&self, object: u32) -> [f32; 3];
}

pub fn add_give_item(w: &impl ItemAdderWorld, object: u32, item: u32, to: u32, count: i32, flag: i32, out: &mut Vec<Added>) -> bool {
    if w.sws_object(to).is_none() {
        return false;
    }
    let Some(held) = w.item(item) else { return false };
    let mine = w.is_creature(object).then(|| w.creature_party(object)).flatten();
    let party = w.creature_party(held.possessor) == Some(true) && mine == Some(true);
    if !party && held.possessor != object {
        return false;
    }
    if !w.commandable(object) {
        return false;
    }
    let count = if count > held.stack { held.stack } else { count };
    out.push(Added::Action { object, kind: GIVE_ITEM, group: GIVE_GROUP, params: vec![Param::Object(item), Param::Object(to), Param::Int(count), Param::Int(flag)] });
    true
}

pub fn add_take_item(w: &impl ItemAdderWorld, object: u32, item: u32, from: u32, flag: i32, out: &mut Vec<Added>) -> Checked<bool> {
    let Some(source) = w.sws_object(from) else { return Ok(false) };
    let Some(held) = w.item(item) else { return Ok(false) };
    if held.possessor == object || !w.commandable(object) {
        return Ok(false);
    }
    if w.is_creature(object) {
        let d = sub(w.position(object), source.position);
        // fcomp qword [25.0]; test ah, 0x41; jne: below, equal or unordered walks.
        let run = (length_squared(d) as f64 > TAKE_RUN_SQUARED) as u32;
        let area = source.area.ok_or(Decline)?;
        let mut mv = MoveToPoint::run_to(GROUP, source.position, area, from, TAKE_RANGE);
        mv.run = run;
        out.push(Added::Move { creature: object, mv });
    }
    out.push(Added::Action { object, kind: TAKE_ITEM, group: GROUP, params: vec![Param::Object(item), Param::Object(from), Param::Int(flag)] });
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World {
        commandable: bool,
        creature: bool,
        security: bool,
    }

    impl AdderWorld for World {
        fn commandable(&self, _: u32) -> bool {
            self.commandable
        }
        fn is_creature(&self, _: u32) -> bool {
            self.creature
        }
        fn can_use_skill(&self, _: u32, skill: u8) -> bool {
            assert_eq!(skill, SECURITY);
            self.security
        }
    }

    const ME: u32 = 7;

    #[test]
    fn doors_queue_when_commandable() {
        let w = World { commandable: true, creature: true, security: false };
        let mut out = Vec::new();
        assert!(add_open_door(&w, ME, 9, 1, &mut out));
        assert!(add_close_door(&w, ME, 9, 0, &mut out));
        assert_eq!(out, vec![
            Added::Action { object: ME, kind: 0x14, group: 0xffff, params: vec![Param::Object(9), Param::Int(1)] },
            Added::Action { object: ME, kind: 0x15, group: 0xffff, params: vec![Param::Object(9), Param::Int(0)] },
        ]);
        let off = World { commandable: false, ..w };
        let mut out = Vec::new();
        assert!(!add_open_door(&off, ME, 9, 1, &mut out));
        assert!(!add_action_0x43(&off, ME, 9, &mut out));
        assert!(out.is_empty());
    }

    #[test]
    fn a_triggers_creator_and_its_party_flag() {
        use crate::interact::{INVALID, trigger_creator};
        // : OBJECT_INVALID 0 without asking; the player 1 without asking; another the
        // party table's answer.
        assert_eq!(trigger_creator(INVALID, 5, |_| panic!("not asked")), (INVALID, 0));
        assert_eq!(trigger_creator(5, 5, |_| panic!("not asked")), (5, 1));
        assert_eq!(trigger_creator(6, 5, |c| c == 6), (6, 1));
        assert_eq!(trigger_creator(7, 5, |_| false), (7, 0));
    }

    #[test]
    fn use_object_and_do_command() {
        let w = World { commandable: true, creature: true, security: false };
        let mut out = Vec::new();
        assert!(add_use_object(&w, ME, 9, &mut out));
        assert!(add_do_command(&w, ME, 0x5a, &mut out));
        let off = World { commandable: false, ..w };
        assert!(!add_use_object(&off, ME, 9, &mut out));
        // Not taken: the situation is deleted.
        assert!(!add_do_command(&off, ME, 0x5b, &mut out));
        assert_eq!(out, vec![
            Added::Action { object: ME, kind: 0x28, group: 0xffff, params: vec![Param::Object(9)] },
            Added::Situation { object: ME, kind: 0x25, group: 0xffff, situation: 0x5a },
            Added::DeleteSituation(0x5b),
        ]);
    }

    /// The give and take adders' world: objects with a CSWSObject (position, area), items
    /// (possessor, stack) and creatures' party flags.
    struct Items {
        base: World,
        objects: Vec<(u32, SwsObject)>,
        items: Vec<(u32, HeldItem)>,
        party: Vec<(u32, bool)>,
        me_at: [f32; 3],
    }

    impl AdderWorld for Items {
        fn commandable(&self, o: u32) -> bool {
            self.base.commandable(o)
        }
        fn is_creature(&self, o: u32) -> bool {
            self.base.is_creature(o)
        }
        fn can_use_skill(&self, c: u32, skill: u8) -> bool {
            self.base.can_use_skill(c, skill)
        }
    }

    impl ItemAdderWorld for Items {
        fn sws_object(&self, id: u32) -> Option<SwsObject> {
            self.objects.iter().find(|o| o.0 == id).map(|o| o.1)
        }
        fn item(&self, id: u32) -> Option<HeldItem> {
            self.items.iter().find(|o| o.0 == id).map(|o| o.1)
        }
        fn creature_party(&self, id: u32) -> Option<bool> {
            self.party.iter().find(|o| o.0 == id).map(|o| o.1)
        }
        fn position(&self, _: u32) -> [f32; 3] {
            self.me_at
        }
    }

    const ITEM: u32 = 0x30;
    const CHEST: u32 = 0x40;
    const FRIEND: u32 = 0x41;

    fn items() -> Items {
        Items {
            base: World { commandable: true, creature: true, security: false },
            objects: vec![(CHEST, SwsObject { position: [3.0, 4.0, 0.0], area: Some(0x99) }), (FRIEND, SwsObject { position: [0.0; 3], area: Some(0x99) })],
            items: vec![(ITEM, HeldItem { possessor: ME, stack: 5 })],
            party: vec![(ME, true), (FRIEND, true)],
            me_at: [0.0; 3],
        }
    }

    #[test]
    fn give_items_cut_to_the_stack() {
        let w = items();
        let mut out = Vec::new();
        assert!(add_give_item(&w, ME, ITEM, CHEST, 9, 1, &mut out));
        assert!(add_give_item(&w, ME, ITEM, CHEST, -1, 1, &mut out));
        assert_eq!(out, vec![
            Added::Action { object: ME, kind: 0x22, group: 0xfffe, params: vec![Param::Object(ITEM), Param::Object(CHEST), Param::Int(5), Param::Int(1)] },
            Added::Action { object: ME, kind: 0x22, group: 0xfffe, params: vec![Param::Object(ITEM), Param::Object(CHEST), Param::Int(-1), Param::Int(1)] },
        ]);
        // Another's item: only between two party members.
        let mut w = items();
        w.items[0].1.possessor = FRIEND;
        assert!(add_give_item(&w, ME, ITEM, CHEST, 1, 0, &mut Vec::new()));
        w.party[0].1 = false;
        assert!(!add_give_item(&w, ME, ITEM, CHEST, 1, 0, &mut Vec::new()));
        // No target object, no item, not commandable: nothing.
        let w = items();
        assert!(!add_give_item(&w, ME, ITEM, 0x7f00_0000, 1, 0, &mut Vec::new()));
        assert!(!add_give_item(&w, ME, 0x31, CHEST, 1, 0, &mut Vec::new()));
        let w = Items { base: World { commandable: false, creature: true, security: false }, ..items() };
        assert!(!add_give_item(&w, ME, ITEM, CHEST, 1, 0, &mut Vec::new()));
    }

    #[test]
    fn take_items_walk_or_run_to_the_object() {
        let mut w = items();
        w.items[0].1.possessor = CHEST;
        // 5 m away exactly: 25.0 is not above 25.0, a walk.
        let mut out = Vec::new();
        assert_eq!(add_take_item(&w, ME, ITEM, CHEST, 1, &mut out), Ok(true));
        let Added::Move { creature, mv } = out[0] else { panic!("{out:?}") };
        assert_eq!((creature, mv.group, mv.point, mv.area, mv.target, mv.run, mv.range, mv.timeout), (ME, 0xffff, [3.0, 4.0, 0.0], 0x99, CHEST, 0, 1.0, 0.0));
        assert_eq!(out[1], Added::Action { object: ME, kind: 0x23, group: 0xffff, params: vec![Param::Object(ITEM), Param::Object(CHEST), Param::Int(1)] });
        // Further: a run.
        w.me_at = [-0.01, 0.0, 0.0];
        let mut out = Vec::new();
        add_take_item(&w, ME, ITEM, CHEST, 1, &mut out).unwrap();
        assert!(matches!(out[0], Added::Move { mv: MoveToPoint { run: 1, .. }, .. }));
        // Not a creature: no walk. The item already ours: nothing. No area: the engine reads through null.
        let w2 = Items { base: World { commandable: true, creature: false, security: false }, ..items() };
        let mut out = Vec::new();
        let mut w3 = w2;
        w3.items[0].1.possessor = CHEST;
        assert_eq!(add_take_item(&w3, ME, ITEM, CHEST, 0, &mut out), Ok(true));
        assert_eq!(out.len(), 1);
        assert_eq!(add_take_item(&items(), ME, ITEM, CHEST, 0, &mut Vec::new()), Ok(false));
        w.objects[0].1.area = None;
        assert_eq!(add_take_item(&w, ME, ITEM, CHEST, 0, &mut Vec::new()), Err(Decline));
    }

    #[test]
    fn locks_need_security_from_creatures() {
        let unskilled = World { commandable: true, creature: true, security: false };
        let mut out = Vec::new();
        assert!(!add_unlock_object(&unskilled, ME, 9, 0x7f00_0000, 0, &mut out));
        assert!(!add_lock_object(&unskilled, ME, 9, &mut out));
        // Only the unlock tells the creature (feedback 0); neither queues.
        assert_eq!(out, vec![Added::Feedback { creature: ME, message: 0 }]);
        // A placeable or door needs no skill; a creature with it queues.
        for w in [World { creature: false, ..unskilled }, World { security: true, ..unskilled }] {
            let mut out = Vec::new();
            assert!(add_unlock_object(&w, ME, 9, 11, 1, &mut out));
            assert!(add_lock_object(&w, ME, 9, &mut out));
            assert_eq!(out, vec![
                Added::Action { object: ME, kind: 0x26, group: 0xffff, params: vec![Param::Object(9), Param::Object(11), Param::Int(1)] },
                Added::Action { object: ME, kind: 0x27, group: 0xffff, params: vec![Param::Object(9)] },
            ]);
        }
        // Commandable is tested after the skill.
        let off = World { commandable: false, creature: true, security: false };
        let mut out = Vec::new();
        assert!(!add_unlock_object(&off, ME, 9, 11, 1, &mut out));
        assert_eq!(out, vec![Added::Feedback { creature: ME, message: 0 }]);
    }
}
