//! - `queue`: the event records and their order (AddEventAbsoluteTime, AddEventDeltaTime, the
//! due test and the pop UpdateState makes).
//! - `ai`: the five AI lists by level and the round-robin through them.
//! - `update`: UpdateState, a frame of the AI master, over `update::AiMaster`.
//! - `handlers`: each object type's EventHandler over `handlers::Host`: what the handler reads
//! (its object's fields, the event's data, a few questions about the world) and the game
//! functions it calls, in its order (`handlers::Call`).
//! - `master`: CServerAIMaster's constructor and destructor, ClearEventQueue and the data's
//! delete, AddEventDeltaTime, the debugger's event log, the reputation reaction (empty) and
//! RepAdjust.2da's loader.
//! - `event_gff`: the event queue saved and loaded (module.ifo's EventQueue) over CResGFF traits.
//! - `payloads`: CScriptEvent, CSWCCMessageData and CSWSForcedAction whole (copy, save, load).
//! - `object_table`: CObjectTableManager's per-player rings of 16 ids (next to
//! the timer in the engine).
//!
//! legacy-hook implements the traits over the game's memory and hooks the engine (shadow, then
//! replace); tsl-sim implements them over tsl-world's objects. has the map.

pub mod ai;
pub mod handlers;
pub mod queue;
pub mod timer;
pub mod update;
pub use queue::{Event, Queue, WorldClock};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// AI event types (the type CServerAIMaster's records carry; the handlers switch on it).
pub mod kind {
    /// Run a stored script situation (DelayCommand, AssignCommand).
    pub const TIMED_EVENT: u32 = 1;
    pub const ENTERED_TRIGGER: u32 = 2;
    pub const LEFT_TRIGGER: u32 = 3;
    pub const REMOVE_FROM_AREA: u32 = 4;
    pub const APPLY_EFFECT: u32 = 5;
    pub const CLOSE_OBJECT: u32 = 6;
    pub const OPEN_OBJECT: u32 = 7;
    pub const SPELL_IMPACT: u32 = 8;
    pub const PLAY_ANIMATION: u32 = 9;
    /// A CScriptEvent: the object runs the script for its type (SignalEvent, OnEnter, ...).
    pub const SIGNAL_EVENT: u32 = 10;
    pub const DESTROY_OBJECT: u32 = 11;
    pub const UNLOCK_OBJECT: u32 = 12;
    pub const LOCK_OBJECT: u32 = 13;
    pub const REMOVE_EFFECT: u32 = 14;
    pub const ON_MELEE_ATTACKED: u32 = 15;
    /// An item's charge used (its count down, or the item destroyed).
    pub const DECREMENT_STACK_SIZE: u32 = 16;
    pub const SPAWN_BODY_BAG: u32 = 17;
    /// A creature's queued action cancelled (its id and group), a move forced on.
    pub const FORCED_ACTION: u32 = 18;
    /// An item property's on-hit spell landing (like SPELL_IMPACT, with the item).
    pub const ITEM_ON_HIT_SPELL_IMPACT: u32 = 19;
    pub const BROADCAST_AOO: u32 = 20;
    pub const BROADCAST_SAFE_PROJECTILE: u32 = 21;
    pub const FEEDBACK_MESSAGE: u32 = 22;
    pub const ABILITY_EFFECT_APPLIED: u32 = 23;
    pub const SUMMON_CREATURE: u32 = 24;
    /// A placeable acquiring an item (the caller).
    pub const ACQUIRE_ITEM: u32 = 25;
    /// The area's transition to another module, pending.
    pub const AREA_TRANSITION: u32 = 26;
    pub const CONTROLLER_RUMBLE: u32 = 27;
}

/// CScriptEvent types (its first short), which pick the script a signal runs.
pub mod script_event {
    pub const HEARTBEAT: u16 = 0;
    pub const PERCEPTION: u16 = 1;
    pub const SPELL_CAST_AT: u16 = 2;
    /// A door's or placeable's OnDamaged (the damager the caller).
    pub const DAMAGED: u16 = 4;
    pub const DIALOGUE: u16 = 7;
    /// A door's or placeable's OnDeath (the killer the caller).
    pub const DEATH: u16 = 10;
    pub const PLAYER_DEATH: u16 = DEATH;
    /// OpenStore's event for the store (CSWSStore::EventHandler notes the caller and runs the
    /// store's OnOpenStore).
    pub const OPEN_STORE: u16 = 22;
    pub const USER_DEFINED: u16 = 11;
    /// An area's OnEnter / OnExit (AddObjectToArea queues ENTERED for a creature).
    pub const ENTERED: u16 = 12;
    pub const EXITED: u16 = 13;
    /// A module's OnClientEnter / OnClientLeave.
    pub const CLIENT_ENTER: u16 = 14;
    pub const CLIENT_LEAVE: u16 = 15;
    pub const MODULE_START: u16 = 16;
    /// A module's OnModuleLoad (LoadModuleFinish queues it).
    pub const MODULE_LOAD: u16 = 17;
    pub const ACTIVATE_ITEM: u16 = 18;
    pub const ACQUIRE_ITEM: u16 = 19;
    pub const LOSE_ITEM: u16 = 20;
    /// An encounter exhausted (its OnExhausted).
    pub const ENCOUNTER_EXHAUSTED: u16 = 21;
    /// A trap disarmed (a trigger's, door's or placeable's OnDisarm).
    pub const DISARMED: u16 = 24;
    /// A placeable used by a creature (AIActionUseObject): its OnUsed, with GetLastUsedBy.
    pub const USED: u16 = 25;
    /// A trapped door or placeable going off on whoever works its lock (the lock handlers).
    pub const TRAP_TRIGGERED: u16 = 26;
    pub const DISTURBED: u16 = 27;
    /// A door's or placeable's OnLock / OnUnlock (AIActionLockObject, AIActionUnlockObject).
    pub const LOCK: u16 = 28;
    pub const UNLOCK: u16 = 29;
    /// A door or transition trigger the party's leader walked into.
    pub const CLICKED: u16 = 30;
    pub const BLOCKED: u16 = 31;
    pub const PLAYER_DYING: u16 = 32;
    pub const SPAWN_BUTTON_DOWN: u16 = 33;
    /// A door that wouldn't open (OnFailToOpen).
    pub const FAIL_TO_OPEN: u16 = 34;
    pub const PLAYER_REST: u16 = 35;
    /// A creature the module destroys at once.
    pub const DESTROY_PLAYER_CREATURE: u16 = 36;
    pub const PLAYER_LEVEL_UP: u16 = 37;
    pub const EQUIP_ITEM: u16 = 38;
}

/// A CScriptEvent (0x34 bytes): its type and the integers, floats, strings and objects it
/// carries (CSWCCMessageData's lists).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptEvent {
    pub kind: u16,
    pub integers: Vec<i32>,
    pub floats: Vec<f32>,
    pub strings: Vec<Vec<u8>>,
    pub objects: Vec<u32>,
}

impl ScriptEvent {
    pub fn new(kind: u16) -> ScriptEvent {
        ScriptEvent { kind, ..ScriptEvent::default() }
    }

    /// CSWCCMessageData::GetInteger(i): 0 past the end.
    pub fn integer(&self, i: usize) -> i32 {
        self.integers.get(i).copied().unwrap_or(0)
    }

    /// CSWCCMessageData::GetObjectID(i): OBJECT_INVALID past the end.
    pub fn object(&self, i: usize) -> u32 {
        self.objects.get(i).copied().unwrap_or(INVALID)
    }

    /// CSWCCMessageData::GetFloat(i): 0 past the end.
    pub fn float(&self, i: usize) -> f32 {
        self.floats.get(i).copied().unwrap_or(0.0)
    }

    /// CSWCCMessageData::GetString(i): empty past the end.
    pub fn string(&self, i: usize) -> &[u8] {
        self.strings.get(i).map_or(&[][..], |s| &s[..])
    }
}
