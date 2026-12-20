//! 1. the client: with the server's message object (GetSWSMessage) and the creature's client object
//! (GetClientObjectByObjectId; its player id at +4), an equip (8), pick-up (7), drop (9) or unequip
//! (0xb) is cancelled on the player's client (SendServerToPlayerInventory_*Cancel)
//! 2. the action type's own case (`clear_action`'s match: a rest broken off, an attack's or a cast's
//! targets forgotten and the creature stood, a move's pathing target and movement state, the
//! timing bar of a mine, a lock or a heal stopped, the conversation's GUI state, a placeable left
//! half open closed again, the client party's slot of a follower reset,...)
//! 3. a move (1), with the message object and `head` set, stands the creature once more (the
//! virtual SetAnimation(10000))
//! 4. a creature locked on an object lets go (the virtual GetLockOrientationToObject, asked twice
//! then SetLockOrientationToObject(OBJECT_INVALID, 0))
//! 5. `head` == 1 clears /, when the head action began.

use crate::field::Field;
use crate::run::INVALID;
pub use tsl_nwscript::commands::actions::kind;

/// The animation a creature stands in (SetAnimation 10000) and the one action 0x44 leaves it in.
pub const ANIMATION_READY: u32 = 10000;
pub const ANIMATION_10001: u32 = 10001;
/// A placeable's animation while a use opens it, and the one ClearAction closes it with.
pub const PLACEABLE_OPENING: u32 = 0x275b;
pub const PLACEABLE_CLOSE: u32 = 0x275c;
/// feedback message for a rest broken off.
pub const REST_INTERRUPTED: u16 = 0x14;

/// The action types ClearAction treats that tsl-nwscript's `kind` doesn't name.
pub mod more_kind {
    pub const SET_MINE: u32 = 0x1d;
    pub const DISARM_MINE: u32 = 0x19;
    pub const RECOVER_MINE: u32 = 0x1a;
    pub const FLAG_MINE: u32 = 0x1b;
    pub const EXAMINE_MINE: u32 = 0x1c;
    /// SetCombatMode(0, 1) when it goes (tsl-combat's ACTION_COMBAT_MODE).
    pub const COMBAT_MODE: u32 = 0x32;
    pub const ACTION_36: u32 = 0x36;
    pub const ACTION_43: u32 = 0x43;
    pub const ACTION_44: u32 = 0x44;
    pub const ACTION_45: u32 = 0x45;
}
use more_kind::*;

/// The fields ClearAction writes.
pub mod field {
    use crate::field::Field;
    /// CSWSObject : what ResumeDialog's action (0x20) clears.
    pub const DIALOG_50: Field = Field::creature(0x50);
    pub const STARTED_DAY: Field = Field::creature(0xc0);
    pub const STARTED_MS: Field = Field::creature(0xc4);
    pub const DOOR_OPENING: Field = Field::creature(0x218);
    /// : the attack target (tsl-combat's ATTACK_TARGET).
    pub const ATTACK_TARGET: Field = Field::creature(0x548);
    pub const SECOND_TARGET: Field = Field::creature(0x568);
    pub const FIELD_56C: Field = Field::creature(0x56c);
    pub const CAST_PAID: Field = Field::creature(0x1068);
    pub const ITEM_CAST_1074: Field = Field::creature(0x1074);
    pub const ACTION_36_1078: Field = Field::creature(0x1078);
    pub const ACTION_36_107C: Field = Field::creature(0x107c);
    pub const HEALING: Field = Field::creature(0x1080);
    pub const MINE: Field = Field::creature(0x1084);
    pub const UNLOCK_ANIMATED: Field = Field::creature(0x1088);
    pub const LOCK_ANIMATED: Field = Field::creature(0x108c);
    pub const DROPPING: Field = Field::creature(0x1090);
    pub const PICKING_UP: Field = Field::creature(0x1094);
    pub const FACED: Field = Field::creature(0x10ac);
    pub const ACTION_43_10B0: Field = Field::creature(0x10b0);
    /// (a byte): actions 0x44 and 0x45 leave 0xff.
    pub const BYTE_110C: Field = Field::creature_byte(0x110c);
    /// : in the player's party.
    pub const PARTY_MEMBER: Field = Field::creature(0x11ac);
    /// : the movement state (1: stopped).
    pub const MOVEMENT_STATE: Field = Field::creature(0x11b0);
    pub const PATHING_TARGET: Field = Field::pathing(0x30);
    pub const PATHING_38: Field = Field::pathing(0x38);
    /// A placeable's (a use is opening it) and (its animation speed, a float).
    pub fn placeable_opening(id: u32) -> Field {
        Field::placeable(id, 0x4a8)
    }
    pub fn placeable_speed(id: u32) -> Field {
        Field::placeable(id, 0xdc)
    }
}

/// A node as ClearAction reads it (a CSWSObjectActionNode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClearNode {
    /// +0: the action's type.
    pub kind: u32,
    /// : AddAction's flag (0: the node stays).
    pub clearable: u32,
    pub words: [u32; 2],
}

/// A placeable as ClearAction reads it (CServerExoApp::GetPlaceableByGameObjectID's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placeable {
    /// : a use started opening it.
    pub opening: u32,
    pub animation: u32,
}

/// What ClearAction does to the game, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearCall {
    EquipCancel { player: u32, item: u32, slot: u32 },
    PickupCancel { player: u32, item: u32 },
    DropCancel { player: u32, item: u32 },
    UnequipCancel { player: u32, item: u32 },
    InterruptRest(u16),
    SetLastAttackTarget(u32),
    SetAnimation(u32),
    /// CSWSCreature::ProcessPendingCombatActions.
    ProcessPendingCombatActions,
    RemoveSpellAction,
    SetCombatMode(u32, u32),
    /// CSWSCreature::StopGuiTimingBar.
    StopGuiTimingBar,
    ResetAmbientAnimation,
    /// CClientExoApp::GetSWParty, then on its slot: the
    /// slot's follow state reset.
    ResetPartySlot(i32),
    /// CClientExoApp::GetInGameGui, then CGuiInGame::SetGlobalDialogState(state).
    SetGlobalDialogState(u32),
    PlaceableAnimation { placeable: u32, animation: u32 },
    SetLockOrientation(u32, u32),
    /// A field written.
    Set(Field, u32),
}

/// What ClearAction reads beyond the node, in the game's terms.
pub trait ClearWorld {
    /// CServerExoApp::GetSWSMessage: the server has its message object.
    fn messages(&mut self) -> bool;
    /// CServerExoAppInternal::GetClientObjectByObjectId of the creature's id: its
    /// client object's player id (+4); None without one.
    fn client_object(&mut self) -> Option<u32>;
    /// A field's value.
    fn get(&mut self, f: Field) -> u32;
    /// CClientExoAppInternal::ServerToClientObjectId of the creature's id, then CSWParty::GetIndex
    /// on the client's party (CClientExoApp::GetSWParty): its slot, -1 for none.
    fn client_party_index(&mut self) -> i32;
    /// CServerExoApp::GetPlaceableByGameObjectID; None for no such placeable.
    fn placeable(&mut self, id: u32) -> Option<Placeable>;
    fn lock_orientation(&mut self) -> u32;
    /// One of ClearAction's effects, where it makes it.
    fn call(&mut self, call: ClearCall);
}

/// CSWSCreature::ClearAction(node, head): 1 when the node may go (its effects made)
/// 0 when its flag keeps it.
pub fn clear_action<W: ClearWorld + ?Sized>(w: &mut W, node: &ClearNode, head: u32) -> u32 {
    use ClearCall::*;
    use field::*;
    if node.clearable == 0 {
        return 0;
    }
    let messages = w.messages();
    let client = w.client_object();
    let [item, slot] = node.words;
    if let Some(player) = client.filter(|_| messages) {
        match node.kind {
            kind::EQUIP_ITEM => w.call(EquipCancel { player, item, slot }),
            kind::PICK_UP_ITEM => w.call(PickupCancel { player, item }),
            kind::DROP_ITEM => w.call(DropCancel { player, item }),
            kind::UNEQUIP_ITEM => w.call(UnequipCancel { player, item }),
            _ => {}
        }
    }
    let set = |w: &mut W, f: Field, v: u32| w.call(Set(f, v));
    let stand = |w: &mut W| w.call(SetAnimation(ANIMATION_READY));
    match node.kind {
        kind::REST => w.call(InterruptRest(REST_INTERRUPTED)),
        kind::ATTACK => {
            set(w, ATTACK_TARGET, INVALID);
            w.call(SetLastAttackTarget(INVALID));
            stand(w);
            w.call(ProcessPendingCombatActions);
        }
        kind::MOVE_TO_POINT | kind::FOLLOW_OWNER => {
            set(w, PATHING_TARGET, INVALID);
            set(w, PATHING_38, INVALID);
            set(w, MOVEMENT_STATE, 1);
        }
        kind::CAST_SPELL => {
            set(w, SECOND_TARGET, INVALID);
            set(w, FIELD_56C, INVALID);
            w.call(RemoveSpellAction);
            set(w, CAST_PAID, 0);
            stand(w);
            w.call(ProcessPendingCombatActions);
        }
        kind::ITEM_CAST_SPELL => {
            set(w, SECOND_TARGET, INVALID);
            set(w, FIELD_56C, INVALID);
            w.call(RemoveSpellAction);
            stand(w);
            set(w, ITEM_CAST_1074, 0);
            w.call(ProcessPendingCombatActions);
        }
        COMBAT_MODE => w.call(SetCombatMode(0, 1)),
        kind::DROP_ITEM => {
            stand(w);
            set(w, DROPPING, 0);
        }
        kind::PICK_UP_ITEM => {
            stand(w);
            set(w, PICKING_UP, 0);
        }
        SET_MINE | DISARM_MINE | RECOVER_MINE | EXAMINE_MINE | FLAG_MINE => {
            stand(w);
            w.call(StopGuiTimingBar);
            set(w, MINE, 0);
            set(w, FACED, 0);
        }
        ACTION_36 => {
            stand(w);
            set(w, ACTION_36_1078, 0);
            set(w, ACTION_36_107C, 0);
        }
        kind::HEAL => {
            stand(w);
            set(w, HEALING, 0);
        }
        kind::UNLOCK_OBJECT => {
            stand(w);
            set(w, UNLOCK_ANIMATED, 0);
            set(w, FACED, 0);
            w.call(StopGuiTimingBar);
        }
        ACTION_43 => {
            stand(w);
            set(w, ACTION_43_10B0, 0);
            w.call(StopGuiTimingBar);
        }
        kind::SWITCH_WEAPONS => stand(w),
        ACTION_44 => {
            set(w, BYTE_110C, 0xff);
            w.call(SetAnimation(ANIMATION_10001));
            w.call(ProcessPendingCombatActions);
        }
        ACTION_45 => {
            set(w, BYTE_110C, 0xff);
            w.call(ResetAmbientAnimation);
            stand(w);
        }
        kind::LOCK_OBJECT => {
            stand(w);
            set(w, LOCK_ANIMATED, 0);
            w.call(StopGuiTimingBar);
        }
        kind::OPEN_DOOR => {
            stand(w);
            set(w, DOOR_OPENING, 0);
        }
        kind::FOLLOW_LEADER => {
            if w.get(PARTY_MEMBER) != 0 {
                let slot = w.client_party_index();
                if (0..=2).contains(&slot) {
                    w.call(ResetPartySlot(slot));
                }
            }
        }
        kind::DIALOG_OBJECT => w.call(SetGlobalDialogState(0)),
        kind::RESUME_DIALOG => set(w, DIALOG_50, 0),
        kind::USE_OBJECT => {
            if let Some(p) = w.placeable(item).filter(|p| p.opening != 0) {
                set(w, placeable_opening(item), 0);
                if p.animation == PLACEABLE_OPENING {
                    w.call(PlaceableAnimation { placeable: item, animation: PLACEABLE_CLOSE });
                }
                set(w, placeable_speed(item), 1.0f32.to_bits());
            }
        }
        _ => {}
    }
    if messages && node.kind == kind::MOVE_TO_POINT && head != 0 {
        stand(w);
    }
    if w.lock_orientation() != INVALID {
        w.lock_orientation();
        w.call(SetLockOrientation(INVALID, 0));
    }
    if head == 1 {
        set(w, STARTED_DAY, 0);
        set(w, STARTED_MS, 0);
    }
    1
}

pub fn object_clear_action<W: ClearWorld + ?Sized>(w: &mut W, node: &ClearNode) -> u32 {
    match node.kind {
        kind::DIALOG_OBJECT => w.call(ClearCall::SetGlobalDialogState(0)),
        kind::RESUME_DIALOG => w.call(ClearCall::Set(field::DIALOG_50, 0)),
        _ => {}
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A creature in a world with a client (or not), its fields, and the calls made.
    #[derive(Default)]
    struct Mock {
        messages: bool,
        client: Option<u32>,
        fields: HashMap<Field, u32>,
        slot: i32,
        placeables: HashMap<u32, Placeable>,
        lock: u32,
        asked: Vec<&'static str>,
        calls: Vec<ClearCall>,
    }

    impl ClearWorld for Mock {
        fn messages(&mut self) -> bool {
            self.asked.push("messages");
            self.messages
        }
        fn client_object(&mut self) -> Option<u32> {
            self.asked.push("client");
            self.client
        }
        fn get(&mut self, f: Field) -> u32 {
            self.fields.get(&f).copied().unwrap_or(0)
        }
        fn client_party_index(&mut self) -> i32 {
            self.asked.push("slot");
            self.slot
        }
        fn placeable(&mut self, id: u32) -> Option<Placeable> {
            self.asked.push("placeable");
            self.placeables.get(&id).copied()
        }
        fn lock_orientation(&mut self) -> u32 {
            self.asked.push("lock");
            self.lock
        }
        fn call(&mut self, call: ClearCall) {
            if let ClearCall::Set(f, v) = call {
                self.fields.insert(f, f.fit(v));
            }
            self.calls.push(call);
        }
    }

    fn mock() -> Mock {
        Mock { lock: INVALID, ..Mock::default() }
    }

    fn node(kind: u32) -> ClearNode {
        ClearNode { kind, clearable: 1, words: [0x44, 3] }
    }

    #[test]
    fn a_node_without_its_flag_stays_and_nothing_is_asked() {
        let mut w = mock();
        assert_eq!(clear_action(&mut w, &ClearNode { clearable: 0, ..node(kind::ATTACK) }, 1), 0);
        assert!(w.asked.is_empty() && w.calls.is_empty());
    }

    #[test]
    fn an_equip_is_cancelled_on_the_client_only_with_messages_and_a_client_object() {
        let mut w = Mock { messages: true, client: Some(7), ..mock() };
        assert_eq!(clear_action(&mut w, &node(kind::EQUIP_ITEM), 0), 1);
        assert_eq!(w.calls, [ClearCall::EquipCancel { player: 7, item: 0x44, slot: 3 }]);
        let mut w = Mock { messages: false, client: Some(7), ..mock() };
        clear_action(&mut w, &node(kind::EQUIP_ITEM), 0);
        assert!(w.calls.is_empty());
        assert_eq!(w.asked, ["messages", "client", "lock"]);
    }

    #[test]
    fn an_attack_forgets_its_target_stands_and_lets_the_lock_go() {
        let mut w = Mock { lock: 0x99, ..mock() };
        clear_action(&mut w, &node(kind::ATTACK), 1);
        use ClearCall::*;
        assert_eq!(
            w.calls,
            [
                Set(field::ATTACK_TARGET, INVALID),
                SetLastAttackTarget(INVALID),
                SetAnimation(ANIMATION_READY),
                ProcessPendingCombatActions,
                SetLockOrientation(INVALID, 0),
                Set(field::STARTED_DAY, 0),
                Set(field::STARTED_MS, 0),
            ]
        );
        // The lock is asked twice when it's held.
        assert_eq!(w.asked.iter().filter(|a| **a == "lock").count(), 2);
    }

    #[test]
    fn a_move_stops_and_stands_again_with_messages_at_the_head() {
        let mut w = Mock { messages: true, ..mock() };
        clear_action(&mut w, &node(kind::MOVE_TO_POINT), 2);
        use ClearCall::*;
        assert_eq!(
            w.calls,
            [Set(field::PATHING_TARGET, INVALID), Set(field::PATHING_38, INVALID), Set(field::MOVEMENT_STATE, 1), SetAnimation(ANIMATION_READY)]
        );
        assert!(!w.fields.contains_key(&field::STARTED_DAY));
    }

    #[test]
    fn a_use_closes_a_placeable_left_opening() {
        let mut w = mock();
        w.placeables.insert(0x44, Placeable { opening: 1, animation: PLACEABLE_OPENING });
        clear_action(&mut w, &node(kind::USE_OBJECT), 0);
        use ClearCall::*;
        assert_eq!(
            w.calls,
            [
                Set(field::placeable_opening(0x44), 0),
                PlaceableAnimation { placeable: 0x44, animation: PLACEABLE_CLOSE },
                Set(field::placeable_speed(0x44), 0x3f80_0000),
            ]
        );
        // One that isn't opening is left alone.
        let mut w = mock();
        w.placeables.insert(0x44, Placeable { opening: 0, animation: PLACEABLE_OPENING });
        clear_action(&mut w, &node(kind::USE_OBJECT), 0);
        assert!(w.calls.is_empty());
    }

    #[test]
    fn a_follower_s_client_slot_is_reset_for_a_party_member_in_the_first_three() {
        let mut w = Mock { slot: 2, ..mock() };
        w.fields.insert(field::PARTY_MEMBER, 1);
        clear_action(&mut w, &node(kind::FOLLOW_LEADER), 0);
        assert_eq!(w.calls, [ClearCall::ResetPartySlot(2)]);
        let mut w = Mock { slot: 3, ..mock() };
        w.fields.insert(field::PARTY_MEMBER, 1);
        clear_action(&mut w, &node(kind::FOLLOW_LEADER), 0);
        assert!(w.calls.is_empty());
        // Not a party member: the slot isn't asked.
        let mut w = mock();
        clear_action(&mut w, &node(kind::FOLLOW_LEADER), 0);
        assert!(!w.asked.contains(&"slot"));
    }

    #[test]
    fn the_byte_field_and_the_other_classes() {
        let mut w = mock();
        clear_action(&mut w, &node(ACTION_45), 0);
        assert_eq!(w.calls, [ClearCall::Set(field::BYTE_110C, 0xff), ClearCall::ResetAmbientAnimation, ClearCall::SetAnimation(ANIMATION_READY)]);
        let mut w = mock();
        assert_eq!(object_clear_action(&mut w, &node(kind::RESUME_DIALOG)), 1);
        assert_eq!(w.calls, [ClearCall::Set(field::DIALOG_50, 0)]);
    }
}
