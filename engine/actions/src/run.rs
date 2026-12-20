//! - 1 (still running): the node goes back to the head and the object's actions stop for this
//! update
//! - 4: the node goes to the back of the queue
//! - anything else (2 done, 3 failed): the node is deleted (its strings freed, its script
//! situations deleted) and cleared; an object locked on another lets go first (the
//! virtual, `void_return` in every server class) unless the action was an attack.
//!
//! An action type without a handler, or one whose handler is for another kind of object (most
//! are a creature's), answers 3. On an empty queue a creature forgets its targets (tsl-combat's
//! `forget_targets_when_idle`), the object it walked to and the creature it walked round. After
//! the loop, a queue of more than 75 actions or an effect list of more than 500 is reported
//! (ReportOverflow), and past 500 / 1000 cut down.

use tsl_nwscript::commands::actions::ends_update;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// What a handler answers RunActions.
pub mod outcome {
    /// Still running: back to the head, and this update's actions end.
    pub const IN_PROGRESS: u32 = 1;
    pub const COMPLETE: u32 = 2;
    /// RunActions' answer for an action no handler took.
    pub const FAILED: u32 = 3;
    /// To the back of the queue.
    pub const REQUEUE: u32 = 4;
}
use outcome::*;

/// CGameObject +8: the object types RunActions' gates test.
pub const TYPE_CREATURE: u8 = 5;
pub const TYPE_PLACEABLE: u8 = 9;

/// The update's time budget: past this many high-resolution timer ticks (microseconds) since
/// the AI update began, RunActions stops after the action it ran.
pub const BUDGET: u64 = 1000;

/// ReportOverflow's codes and limits.
pub const QUEUE_WARN: u32 = 75;
pub const QUEUE_CUT: u32 = 500;
pub const QUEUE_DROP: u32 = 1000;
pub const EFFECTS_WARN: i32 = 500;
pub const EFFECTS_CUT: i32 = 1000;
pub mod overflow {
    pub const QUEUE: u32 = 0xa1;
    pub const QUEUE_CUT: u32 = 0xa4;
    pub const EFFECTS: u32 = 0xa2;
    pub const EFFECTS_CUT: u32 = 0xa5;
}

/// The effect durations CSWSObject::RemoveSomeEffectsOfDurationType drops on an effect list past
/// 1000.
pub const DURATIONS_DROPPED: [u16; 2] = [1, 2];

/// The action types RunActions treats itself (tsl-nwscript's `kind` names the rest).
pub const ATTACK: u32 = 0x0c;
pub const CAST_SPELL: u32 = 0x0f;
pub const ITEM_CAST_SPELL: u32 = 0x2e;
pub const FOLLOW_LEADER: u32 = 0x3d;
pub const CHECK_MOVE_TO_FOLLOW_RADIUS: u32 = 0x40;
pub const FOLLOW_OWNER: u32 = 0x46;
pub const TAKE_ITEM: u32 = 0x23;

/// What a handler is called on: the object as a creature, as
/// a placeable, or the object itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum On {
    Creature,
    Placeable,
    Object,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub kind: u32,
    pub site: u32,
    pub function: u32,
    pub on: On,
    pub node: bool,
    pub name: &'static str,
}

macro_rules! calls {
    ($( $kind:literal $site:literal $function:literal $on:ident $node:literal $name:literal; )*) => {
        /// Every handler call in RunActions' switch ( jump table at, types 1
        /// to 0x47; 0xd, 0x39, 0x3b and 0x42 have none), in action-type order.
        pub const CALLS: &[Call] = &[$( Call { kind: $kind, site: $site, function: $function, on: On::$on, node: $node, name: $name } ),*];
    };
}

calls! {
    0x01 0x005d_5c4e 0x005b_fc00 Creature true "CSWSCreature::AIActionMoveToPoint";
    0x02 0x005d_5f6c 0x005b_bf40 Creature true "CSWSCreature check move to object";
    0x03 0x005d_6064 0x005b_b5a0 Creature true "CSWSCreature::AIActionCheckMoveAwayFromObject";
    0x04 0x005d_60bc 0x005b_bb70 Creature true "CSWSCreature::AIActionCheckInterAreaPathfinding";
    0x05 0x005d_5f14 0x005b_e950 Creature true "CSWSCreature::AIActionJumpToPoint";
    0x06 0x005d_6157 0x005d_9da0 Object true "CSWSObject::AIActionPlayAnimation";
    0x07 0x005d_6183 0x005c_f8a0 Creature true "CSWSCreature::AIActionPickUpItem";
    0x08 0x005d_61e9 0x005b_e0a0 Creature true "CSWSCreature::AIActionEquipItem";
    0x09 0x005d_6215 0x005c_ff50 Creature true "CSWSCreature::AIActionDropItem";
    0x0a 0x005d_626d 0x005b_c700 Creature true "CSWSCreature::AIActionCheckMoveToPoint";
    0x0b 0x005d_6241 0x005d_0a80 Creature true "CSWSCreature::AIActionUnequipItem";
    0x0c 0x005d_635e 0x006d_7390 Creature true "CSWSCreature::AIActionPhysicalAttacks";
    0x0e 0x005d_63fb 0x005d_9890 Object true "CSWSObject::AIActionSpeak";
    0x0f 0x005d_5e73 0x005b_96f0 Creature true "CSWSCreature cast spell";
    0x0f 0x005d_5ee8 0x005f_6180 Placeable true "CSWSPlaceable cast spell";
    0x10 0x005d_6427 0x005d_0c00 Creature true "CSWSCreature::AIActionWaitForEndOfRound";
    0x11 0x005d_5f98 0x005b_c1d0 Creature true "CSWSCreature check move to object radius";
    0x12 0x005d_6299 0x005b_ca60 Creature true "CSWSCreature::AIActionCheckMoveToPointRadius";
    0x13 0x005d_6114 0x005b_b2c0 Creature true "CSWSCreature::AIActionChangeFacingObject";
    0x14 0x005d_6455 0x005d_b0a0 Object true "CSWSObject open door";
    0x15 0x005d_643e 0x005d_ad10 Object true "CSWSObject::AIActionCloseDoor";
    0x16 0x005d_6140 0x005c_f7b0 Creature true "CSWSCreature::AIActionOrientCamera";
    0x17 0x005d_5e47 0x005d_9bf0 Object true "CSWSObject play sound";
    0x18 0x005d_646c 0x005d_75b0 Object true "CSWSObject::AIActionDialogObject";
    0x19 0x005d_6509 0x005b_43c0 Creature true "CSWSCreature::AIActionDisarmMine";
    0x1a 0x005d_6535 0x005b_3380 Creature true "CSWSCreature::AIActionRecoverMine";
    0x1b 0x005d_64dd 0x005b_2c10 Creature true "CSWSCreature::AIActionFlagMine";
    0x1c 0x005d_6561 0x005b_5360 Creature true "CSWSCreature::AIActionExamineMine";
    0x1d 0x005d_65a4 0x005b_5ad0 Creature true "CSWSCreature::AIActionSetMine";
    0x1e 0x005d_6578 0x005d_9aa0 Object true "CSWSObject::AIActionWait";
    0x1f 0x005d_6483 0x005d_9570 Object true "CSWSObject::AIActionPauseDialog";
    0x20 0x005d_649a 0x005d_9690 Object true "CSWSObject::AIActionResumeDialog";
    0x21 0x005d_63e4 0x005d_97e0 Object true "CSWSObject::AIActionSpeakStrRef";
    0x22 0x005d_619a 0x005d_a4d0 Object true "CSWSObject::AIActionGiveItem";
    0x23 0x005d_61bd 0x005d_ab80 Object true "CSWSObject::AIActionTakeItem";
    0x24 0x005d_65cc 0x005b_d0b0 Creature false "CSWSCreature::AIActionEncounterCreatureDestroySelf";
    0x25 0x005d_65e3 0x005d_99d0 Object true "CSWSObject::AIActionDoCommand";
    0x26 0x005d_65fa 0x005d_b8f0 Object true "CSWSObject::AIActionUnlockObject";
    0x27 0x005d_6611 0x005d_da60 Object true "CSWSObject::AIActionLockObject";
    0x28 0x005d_6628 0x005d_fbe0 Object true "CSWSObject::AIActionUseObject";
    0x29 0x005d_6654 0x005d_1990 Creature true "inline_return_3 (action 0x29)";
    0x2a 0x005d_6680 0x005d_17d0 Creature true "CSWSCreature::AIActionRest";
    0x2b 0x005d_66ac 0x005d_1990 Creature true "inline_return_3 (action 0x2b)";
    0x2c 0x005d_6090 0x005b_b920 Creature true "CSWSCreature::AIActionCheckMoveAwayFromLocation";
    0x2d 0x005d_5dd8 0x005b_f000 Creature true "CSWSCreature random walk";
    0x2e 0x005d_5fc4 0x005b_8000 Creature true "CSWSCreature::AIActionItemCastSpell";
    0x2f 0x005d_6038 0x005e_0e70 Object true "CSWSObject::AIActionSetCommandable";
    0x30 0x005d_5f40 0x005b_e1f0 Creature true "CSWSCreature::AIActionJumpToObject";
    0x31 0x005d_60e8 0x005b_b470 Creature true "CSWSCreature::AIActionChangeFacingPoint";
    0x32 0x005d_66d8 0x005d_25e0 Creature true "CSWSCreature::AIActionCounterSpell";
    0x33 0x005d_6704 0x005c_cc50 Creature true "CSWSCreature::AIActionDrive";
    0x34 0x005d_6730 0x005d_17f0 Creature true "CSWSCreature::AIActionAppear";
    0x35 0x005d_675c 0x005d_18c0 Creature true "CSWSCreature::AIActionDisappear";
    0x36 0x005d_6788 0x005d_1990 Creature true "inline_return_3 (action 0x36)";
    0x37 0x005d_5e04 0x005c_eed0 Creature true "CSWSCreature action 0x37";
    0x38 0x005d_67b4 0x005d_19b0 Creature true "CSWSCreature::AIActionHeal";
    0x3a 0x005d_5e30 0x005c_f660 Creature true "CSWSCreature action 0x3a";
    0x3c 0x005d_67e0 0x005b_efc0 Creature true "CSWSCreature action 0x3c";
    0x3d 0x005d_5d35 0x005b_f7f0 Creature true "CSWSCreature follow leader";
    0x3e 0x005d_64b1 0x005d_7480 Object true "CSWSObject::AIActionBarkString";
    0x3f 0x005d_63cd 0x006d_9500 Creature true "CSWSCreature::AIActionCombat";
    0x40 0x005d_6310 0x005b_cdc0 Creature true "CSWSCreature::AIActionCheckMoveToFollowRadius";
    0x41 0x005d_680c 0x005d_29b0 Creature true "CSWSCreature surrender";
    0x43 0x005d_6820 0x005d_ec20 Object true "CSWSObject action 0x43";
    0x44 0x005d_685d 0x005d_29f0 Creature true "CSWSCreature action 0x44";
    0x45 0x005d_6886 0x005d_2ea0 Creature true "CSWSCreature action 0x45";
    0x46 0x005d_5dac 0x005b_f940 Creature true "CSWSCreature follow owner";
    0x47 0x005d_6834 0x005d_f920 Object true "CSWSObject switch weapons";
}

/// The call of `kind` on `on` (a type's call on a creature, or on a placeable for 0xf).
pub fn call(kind: u32, on: On) -> Option<&'static Call> {
    CALLS.iter().find(|c| c.kind == kind && c.on == on)
}

/// The call at `site` in RunActions.
pub fn call_at(site: u32) -> Option<&'static Call> {
    CALLS.iter().find(|c| c.site == site)
}

/// What RunActions' switch does with a node: call a handler, answer without one, or nothing
/// (the answer stays 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    Call(&'static Call),
    Answer(u32),
    Nothing,
}

/// What RunActions asks of the object it runs, its queue and the game around it, in the game's
/// terms. `Node` is a CSWSObjectActionNode as the world holds it (legacy-hook: its address).
pub trait RunWorld {
    type Node;

    // --- the object ---------------------------------------------------------------------------

    /// CGameObject +8: the object's type (5 a creature, 9 a placeable).
    fn object_type(&self) -> u8;
    /// The virtual AsSWSCreature answers the object (only a creature's does).
    fn is_creature(&self) -> bool;
    fn started(&self) -> (u32, u32);
    fn set_started(&mut self, at: (u32, u32));
    /// CSWSObject : the node whose handler runs (None: 0).
    fn set_current_node(&mut self, node: Option<&Self::Node>);
    /// CSWSObject : the type of the action running (u16; 0xffff between actions).
    fn running_kind(&self) -> u16;
    fn set_running_kind(&mut self, kind: u16);
    fn set_last_run(&mut self, at: (u32, u32));
    /// CServerAIMaster (CServerExoApp::GetServerAIMaster): the type of the last action any
    /// object ran.
    fn set_master_last_kind(&mut self, kind: u32);
    /// CSWSObject : the object the creature faces; RunActions points it at an attack's
    /// target (the node's first parameter) while AIActionPhysicalAttacks runs.
    fn set_facing_object(&mut self, id: u32);
    fn lock_orientation(&mut self) -> u32;
    fn release_lock(&mut self) {}
    /// CSWSObject : the effect list's length.
    fn effect_count(&self) -> i32;
    /// The object was destroyed by its own action (only tsl-sim's objects can be: the game's
    /// RunActions goes on with `this`).
    fn gone(&self) -> bool {
        false
    }

    // --- the queue ---------------------------------------

    /// : the queue has no node.
    fn queue_empty(&self) -> bool;
    /// : the queue's length (the internal list's +8).
    fn queue_count(&self) -> u32;
    /// (CExoLinkedListInternal::RemoveHead): the head node, taken off.
    fn remove_head(&mut self) -> Option<Self::Node>;
    fn add_head(&mut self, node: Self::Node);
    fn add_tail(&mut self, node: Self::Node);
    /// ~CSWSObjectActionNode and
    /// allocator.
    fn delete_node(&mut self, node: Self::Node);
    /// The node's type (+0, the whole dword) and parameter value `i`.
    fn node_kind(&self, node: &Self::Node) -> u32;
    fn node_word(&self, node: &Self::Node, i: usize) -> u32;
    /// The virtual ClearAction on a node, `head` its second argument: 1 when the node
    /// may go.
    fn clear_action(&mut self, node: &mut Self::Node, head: bool) -> u32;

    // --- the handlers ---------------------------------------------------------------------------

    /// The handler of `call` on the object (as `call.on` says) with the node: its answer.
    fn handle(&mut self, call: &'static Call, node: &mut Self::Node) -> u32;
    /// CClientExoApp::GetPlayerCreatureId: the client's player creature (OBJECT_INVALID before
    /// it has one; the follow-leader action waits for it).
    fn client_player_creature(&mut self) -> u32;
    /// CSWSCreature : in the player's party.
    fn party_member(&mut self) -> bool;
    /// CSWSCreature : the creature has an owner it follows.
    fn has_owner(&mut self) -> bool;
    /// After a creature's cast answered 2 or 3: CSWSCombatRound::GetSpellActionPending on its
    /// round (a query whose answer RunActions drops).
    fn spell_action_pending(&mut self) {}
    /// After an item cast that isn't still running: CSWSCreature and (the cast's
    /// targets) OBJECT_INVALID.
    fn clear_item_cast_targets(&mut self);

    // --- a creature with an empty queue -------------------------------------------------------

    fn forget_targets_when_idle(&mut self);
    /// (the object it walked to) OBJECT_INVALID, and the pathing record's avoidance: the
    /// creature last walked round OBJECT_INVALID and where it stood zeros.
    fn forget_walk_target(&mut self);

    // --- the rest of the game ---------------------------------------------------------------

    /// CExoTimers::GetHighResolutionTimer (microseconds).
    fn high_resolution_timer(&mut self) -> u64;
    /// The object is the client's party leader: CClientExoAppInternal::ServerToClientObjectId of
    /// its id is the client party's character 0.
    fn is_client_leader(&mut self) -> bool;
    /// CClientExoApp::GetClientOptions (5: the camera RunActions puts back).
    fn client_camera_mode(&mut self) -> u8;
    /// = 1, CSWCModule::RestoreCamera on the client's module, then
    /// CClientExoApp::SetInputClass(0, 1).
    fn restore_camera(&mut self);
    /// CSWSObject::ReportOverflow(code, value, limit, flag).
    fn report_overflow(&mut self, code: u32, value: u32, limit: u32, flag: u32);
    /// CSWSObject::RemoveSomeEffectsOfDurationType(duration).
    fn remove_effects_of_duration(&mut self, duration: u16);
}

/// RunActions' switch: what `kind` does on an object of type `ty`.
pub fn dispatch<W: RunWorld + ?Sized>(w: &mut W, kind: u32, ty: u8) -> Dispatch {
    let creature = |kind| match call(kind, On::Creature) {
        Some(c) if ty == TYPE_CREATURE => Dispatch::Call(c),
        _ => Dispatch::Nothing,
    };
    match kind {
        // CClientExoApp::GetPlayerCreatureId first: without a player the action stays.
        FOLLOW_LEADER => {
            if w.client_player_creature() == INVALID {
                return Dispatch::Answer(IN_PROGRESS);
            }
            if ty == TYPE_CREATURE && w.is_creature() && w.party_member() { creature(kind) } else { Dispatch::Nothing }
        }
        CHECK_MOVE_TO_FOLLOW_RADIUS => {
            if ty == TYPE_CREATURE && w.is_creature() && w.party_member() {
                creature(kind)
            } else {
                Dispatch::Nothing
            }
        }
        FOLLOW_OWNER => {
            if ty == TYPE_CREATURE && w.is_creature() && w.has_owner() {
                creature(kind)
            } else {
                Dispatch::Nothing
            }
        }
        CAST_SPELL => match ty {
            TYPE_CREATURE => creature(kind),
            TYPE_PLACEABLE => call(kind, On::Placeable).map_or(Dispatch::Nothing, Dispatch::Call),
            _ => Dispatch::Nothing,
        },
        TAKE_ITEM => match call(kind, On::Object) {
            Some(c) if ty == TYPE_CREATURE || ty == TYPE_PLACEABLE => Dispatch::Call(c),
            _ => Dispatch::Nothing,
        },
        _ => {
            if let Some(c) = call(kind, On::Object) {
                Dispatch::Call(c)
            } else {
                creature(kind)
            }
        }
    }
}

/// CSWSObject::RunActions(now, the AI update's start on the high-resolution timer).
pub fn run_actions<W: RunWorld + ?Sized>(w: &mut W, now: (u32, u32), start: u64) {
    let ty = w.object_type();
    // : an object with actions that is the client's party leader, with the client's
    // camera option at 5, has its camera put back.
    if !w.queue_empty() && w.is_client_leader() && w.client_camera_mode() == 5 {
        w.restore_camera();
    }
    // the type of the action that ran (0 until one has), its answer.
    let mut kind = 0u32;
    let mut answer = FAILED;
    loop {
        if !w.queue_empty() {
            let Some(mut node) = w.remove_head() else { break };
            if w.started() == (0, 0) {
                w.set_started(now);
            }
            w.set_current_node(Some(&node));
            kind = w.node_kind(&node);
            w.set_running_kind(kind as u16);
            answer = FAILED;
            match dispatch(w, kind, ty) {
                Dispatch::Call(call) => {
                    if kind == ATTACK {
                        let target = w.node_word(&node, 0);
                        w.set_facing_object(target);
                    }
                    answer = w.handle(call, &mut node);
                    match kind {
                        // The world time read after an attack that isn't still running goes
                        // nowhere (GetWorldTimer, GetWorldTime into locals).
                        ATTACK => w.set_facing_object(INVALID),
                        CAST_SPELL if call.on == On::Creature && (answer == FAILED || answer == COMPLETE) => w.spell_action_pending(),
                        ITEM_CAST_SPELL if answer != IN_PROGRESS => w.clear_item_cast_targets(),
                        _ => {}
                    }
                }
                Dispatch::Answer(a) => answer = a,
                Dispatch::Nothing => {}
            }
            if w.gone() {
                return;
            }
            w.set_current_node(None);
            let running = w.running_kind();
            w.set_master_last_kind(u32::from(running));
            w.set_running_kind(0xffff);
            w.set_last_run(now);
            if answer == REQUEUE {
                w.add_tail(node);
            } else if answer == IN_PROGRESS {
                w.add_head(node);
            } else {
                if w.lock_orientation() != INVALID && kind != ATTACK {
                    w.lock_orientation();
                    w.release_lock();
                }
                w.delete_node(node);
                w.set_started((0, 0));
            }
        } else if w.is_creature() {
            w.forget_targets_when_idle();
            w.forget_walk_target();
        }
        let mut stop = answer == IN_PROGRESS;
        if !stop {
            // `sub; sbb` then an unsigned 64-bit compare with 1000.
            let elapsed = w.high_resolution_timer().wrapping_sub(start);
            stop = elapsed > BUDGET || ends_update(kind);
        }
        if w.queue_empty() {
            stop = true;
        }
        if stop {
            break;
        }
    }
    overflow(w);
}

/// RunActions' end: a queue of more than 75 nodes is reported; past 500 the head
/// nodes ClearAction lets go are deleted until one it keeps (put back at the head), and past
/// 1000 every node is. An effect list of more than 500 is reported, and past 1000 its effects of
/// durations 1 and 2 are removed.
fn overflow<W: RunWorld + ?Sized>(w: &mut W) {
    if w.queue_count() > QUEUE_WARN {
        let n = w.queue_count();
        w.report_overflow(overflow::QUEUE, n, QUEUE_WARN, 0);
        if w.queue_count() > QUEUE_CUT {
            let n = w.queue_count();
            w.report_overflow(overflow::QUEUE_CUT, n, QUEUE_CUT, 1);
            let mut going = true;
            while !w.queue_empty() && going {
                let Some(mut node) = w.remove_head() else { break };
                if w.clear_action(&mut node, true) == 1 {
                    w.delete_node(node);
                } else {
                    going = false;
                    w.add_head(node);
                }
            }
            if w.queue_count() > QUEUE_DROP {
                while !w.queue_empty() {
                    let Some(node) = w.remove_head() else { break };
                    w.delete_node(node);
                }
            }
        }
    }
    let effects = w.effect_count();
    if effects > EFFECTS_WARN {
        w.report_overflow(overflow::EFFECTS, effects as u32, EFFECTS_WARN as u32, 0);
        let effects = w.effect_count();
        if effects > EFFECTS_CUT {
            w.report_overflow(overflow::EFFECTS_CUT, effects as u32, EFFECTS_CUT as u32, 1);
            for d in DURATIONS_DROPPED {
                w.remove_effects_of_duration(d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A queue of (id, type) nodes with handlers that answer from a script.
    #[derive(Default)]
    struct Toy {
        ty: u8,
        queue: VecDeque<(u32, u32)>,
        started: (u32, u32),
        running: u16,
        last_run: (u32, u32),
        master: u32,
        facing: Vec<u32>,
        lock: u32,
        released: u32,
        deleted: Vec<u32>,
        calls: Vec<(u32, u32)>,
        answers: VecDeque<u32>,
        timer: u64,
        tick: u64,
        player: u32,
        party: bool,
        forgot: u32,
        camera: u32,
        leader: bool,
        reports: Vec<(u32, u32, u32, u32)>,
        effects: i32,
        removed_durations: Vec<u16>,
        /// A node a handler pushes to the front (id, type).
        push_front_on: Option<(u32, (u32, u32))>,
    }

    impl RunWorld for Toy {
        type Node = (u32, u32);
        fn object_type(&self) -> u8 {
            self.ty
        }
        fn is_creature(&self) -> bool {
            self.ty == TYPE_CREATURE
        }
        fn started(&self) -> (u32, u32) {
            self.started
        }
        fn set_started(&mut self, at: (u32, u32)) {
            self.started = at;
        }
        fn set_current_node(&mut self, _: Option<&(u32, u32)>) {}
        fn running_kind(&self) -> u16 {
            self.running
        }
        fn set_running_kind(&mut self, kind: u16) {
            self.running = kind;
        }
        fn set_last_run(&mut self, at: (u32, u32)) {
            self.last_run = at;
        }
        fn set_master_last_kind(&mut self, kind: u32) {
            self.master = kind;
        }
        fn set_facing_object(&mut self, id: u32) {
            self.facing.push(id);
        }
        fn lock_orientation(&mut self) -> u32 {
            self.lock
        }
        fn release_lock(&mut self) {
            self.released += 1;
        }
        fn effect_count(&self) -> i32 {
            self.effects
        }
        fn queue_empty(&self) -> bool {
            self.queue.is_empty()
        }
        fn queue_count(&self) -> u32 {
            self.queue.len() as u32
        }
        fn remove_head(&mut self) -> Option<(u32, u32)> {
            self.queue.pop_front()
        }
        fn add_head(&mut self, node: (u32, u32)) {
            self.queue.push_front(node);
        }
        fn add_tail(&mut self, node: (u32, u32)) {
            self.queue.push_back(node);
        }
        fn delete_node(&mut self, node: (u32, u32)) {
            self.deleted.push(node.0);
        }
        fn node_kind(&self, node: &(u32, u32)) -> u32 {
            node.1
        }
        fn node_word(&self, node: &(u32, u32), _: usize) -> u32 {
            node.0 + 100
        }
        fn clear_action(&mut self, node: &mut (u32, u32), _: bool) -> u32 {
            u32::from(node.1 != 0x3f)
        }
        fn handle(&mut self, call: &'static Call, node: &mut (u32, u32)) -> u32 {
            self.calls.push((node.0, call.function));
            if let Some((id, push)) = self.push_front_on
                && id == node.0
            {
                self.queue.push_front(push);
            }
            self.answers.pop_front().unwrap_or(COMPLETE)
        }
        fn client_player_creature(&mut self) -> u32 {
            self.player
        }
        fn party_member(&mut self) -> bool {
            self.party
        }
        fn has_owner(&mut self) -> bool {
            false
        }
        fn clear_item_cast_targets(&mut self) {}
        fn forget_targets_when_idle(&mut self) {
            self.forgot += 1;
        }
        fn forget_walk_target(&mut self) {
            self.forgot += 10;
        }
        fn high_resolution_timer(&mut self) -> u64 {
            self.timer += self.tick;
            self.timer
        }
        fn is_client_leader(&mut self) -> bool {
            self.leader
        }
        fn client_camera_mode(&mut self) -> u8 {
            5
        }
        fn restore_camera(&mut self) {
            self.camera += 1;
        }
        fn report_overflow(&mut self, code: u32, value: u32, limit: u32, flag: u32) {
            self.reports.push((code, value, limit, flag));
        }
        fn remove_effects_of_duration(&mut self, duration: u16) {
            self.removed_durations.push(duration);
        }
    }

    fn toy(ty: u8, nodes: &[(u32, u32)]) -> Toy {
        Toy { ty, queue: nodes.iter().copied().collect(), running: 0xffff, lock: INVALID, ..Toy::default() }
    }

    #[test]
    fn the_table_covers_the_switch_and_its_sites_are_distinct() {
        let mut sites: Vec<u32> = CALLS.iter().map(|c| c.site).collect();
        sites.sort_unstable();
        sites.dedup();
        assert_eq!(sites.len(), CALLS.len());
        assert_eq!(CALLS.len(), 68);
        for kind in 1..=0x47u32 {
            let has = CALLS.iter().any(|c| c.kind == kind);
            assert_eq!(has, !matches!(kind, 0xd | 0x39 | 0x3b | 0x42), "{kind:#x}");
        }
        assert!(CALLS.iter().all(|c| c.node || c.kind == 0x24));
    }

    #[test]
    fn done_actions_run_on_until_one_is_still_running() {
        // Wait (object-level) done, then speak done, then a wait still running.
        let mut w = toy(TYPE_PLACEABLE, &[(1, 0x1e), (2, 0x0e), (3, 0x1e), (4, 0x0e)]);
        w.answers = [COMPLETE, FAILED, IN_PROGRESS].into();
        run_actions(&mut w, (5, 77), 0);
        assert_eq!(w.calls.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(w.deleted, [1, 2]);
        assert_eq!(w.queue.iter().map(|n| n.0).collect::<Vec<_>>(), [3, 4]);
        // The running wait began now (the head's start was cleared by the deletes).
        assert_eq!(w.started, (5, 77));
        assert_eq!((w.running, w.master, w.last_run), (0xffff, 0x1e, (5, 77)));
    }

    #[test]
    fn a_creature_handler_on_another_object_answers_three_and_a_move_ends_the_update() {
        // A move to a point on a placeable: no handler, deleted, and stops.
        let mut w = toy(TYPE_PLACEABLE, &[(1, 0x01), (2, 0x1e)]);
        run_actions(&mut w, (0, 1), 0);
        assert!(w.calls.is_empty());
        assert_eq!(w.deleted, [1]);
        assert_eq!(w.queue.len(), 1);
        // On a creature the handler runs; done, the update still ends there.
        let mut w = toy(TYPE_CREATURE, &[(1, 0x01), (2, 0x1e)]);
        run_actions(&mut w, (0, 1), 0);
        assert_eq!(w.calls, [(1, 0x005b_fc00)]);
        assert_eq!(w.queue.len(), 1);
    }

    #[test]
    fn requeued_actions_go_to_the_back_and_the_budget_ends_the_loop() {
        let mut w = toy(TYPE_CREATURE, &[(1, 0x1e), (2, 0x1e)]);
        w.answers = [REQUEUE; 8].into();
        w.tick = 400;
        run_actions(&mut w, (0, 1), 0);
        // 400, 800, 1200 (> 1000): three runs.
        assert_eq!(w.calls.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 2, 1]);
        assert_eq!(w.queue.iter().map(|n| n.0).collect::<Vec<_>>(), [2, 1]);
    }

    #[test]
    fn a_handler_s_own_additions_run_next_and_the_lock_lets_go_but_for_attacks() {
        let mut w = toy(TYPE_CREATURE, &[(1, 0x0c), (2, 0x1e)]);
        w.push_front_on = Some((1, (9, 0x1e)));
        w.lock = 0x55;
        w.answers = [COMPLETE, COMPLETE, IN_PROGRESS].into();
        run_actions(&mut w, (0, 1), 0);
        assert_eq!(w.calls.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 9, 2]);
        // The attack's target faced while it ran.
        assert_eq!(w.facing, [101, INVALID]);
        // The attack kept the lock; the wait let it go.
        assert_eq!(w.released, 1);
    }

    #[test]
    fn the_follow_actions_wait_for_the_player_and_need_a_party_member() {
        let mut w = toy(TYPE_CREATURE, &[(1, 0x3d)]);
        w.player = INVALID;
        run_actions(&mut w, (0, 1), 0);
        assert!(w.calls.is_empty());
        assert_eq!(w.queue.len(), 1);
        let mut w = toy(TYPE_CREATURE, &[(1, 0x3d)]);
        w.player = 7;
        run_actions(&mut w, (0, 1), 0);
        assert!(w.calls.is_empty());
        assert_eq!(w.deleted, [1]);
        let mut w = toy(TYPE_CREATURE, &[(1, 0x3d)]);
        w.player = 7;
        w.party = true;
        w.answers = [IN_PROGRESS].into();
        run_actions(&mut w, (0, 1), 0);
        assert_eq!(w.calls, [(1, 0x005b_f7f0)]);
    }

    #[test]
    fn an_idle_creature_forgets_and_others_do_nothing() {
        let mut w = toy(TYPE_CREATURE, &[]);
        w.leader = true;
        run_actions(&mut w, (0, 1), 0);
        assert_eq!((w.forgot, w.camera), (11, 0));
        let mut w = toy(TYPE_PLACEABLE, &[]);
        run_actions(&mut w, (0, 1), 0);
        assert_eq!(w.forgot, 0);
        let mut w = toy(TYPE_CREATURE, &[(1, 0x1e)]);
        w.leader = true;
        w.answers = [IN_PROGRESS].into();
        run_actions(&mut w, (0, 1), 0);
        assert_eq!(w.camera, 1);
    }

    #[test]
    fn long_queues_are_reported_and_cut() {
        let nodes: Vec<(u32, u32)> = (0..520).map(|i| (i, if i == 10 { 0x3f } else { 0x1e })).collect();
        let mut w = toy(TYPE_CREATURE, &nodes);
        w.answers = [IN_PROGRESS].into();
        w.effects = 1200;
        run_actions(&mut w, (0, 1), 0);
        // Node 0 still running at the head: ClearAction lets it and 1..9 go, keeps 10.
        assert_eq!(w.reports, [(0xa1, 520, 75, 0), (0xa4, 520, 500, 1), (0xa2, 1200, 500, 0), (0xa5, 1200, 1000, 1)]);
        assert_eq!(w.queue.front().map(|n| n.0), Some(10));
        assert_eq!(w.queue.len(), 510);
        assert_eq!(w.removed_durations, [1, 2]);
    }
}
