//! The server's event queue and AI lists: CServerAIMaster, as
//! tsl-events lifts them (`tsl_events::queue`, `tsl_events::ai`, `tsl_events::update`): the
//! simulation's records carry its own `Data`.
//!
//! **AI lists**: objects are kept in five lists by AI level (0..=4; AddObject
//! SetAILevel ). UpdateState walks the levels from 4 down to 0; at each it first runs
//! the events due, then updates the level's objects round-robin (the list's
//! position moves on one each time) until it comes back to the first one it updated or its
//! time share runs out (10 ms a frame, 60% of what's left per level above 0) - and an event
//! falling due between two objects' updates ends the level early so the event runs first.
//! After the levels: the dirty flags go to the clients and the module's DoUpdate runs (the
//! area's AIUpdate one frame, the module's the next).
//!
//! The simulation's frame (script.rs's `frame`) runs tsl-events' UpdateState; its timer gives
//! each level one round of its list (see `SimTimer` there).

use crate::clock::WorldTimer;

pub use tsl_events::ai::{AiLists, LEVELS};
pub use tsl_events::{ScriptEvent, kind, script_event};

/// The clock the queue orders and tests its records by.
impl tsl_events::WorldClock for WorldTimer {
    fn compare(&self, a: (u32, u32), b: (u32, u32)) -> i32 {
        WorldTimer::compare(self, a, b)
    }

    fn add(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        WorldTimer::add(self, a, b)
    }

    fn world_time(&self) -> Option<(u32, u32)> {
        WorldTimer::world_time(self)
    }
}

/// A stored script situation (CVirtualMachineScript: the script's code, where to resume and
/// the stack it saved), as DelayCommand and AssignCommand queue it.
#[derive(Clone, Debug, PartialEq)]
pub struct Situation {
    /// The script it was stored by (its resref, to find the code again).
    pub script: String,
    pub action: tsl_nwscript::vm::StoredAction,
    /// The code itself, when it came with the situation (a saved game's event queue) rather
    /// than from the script's resource.
    pub code: Option<Vec<u8>>,
}

/// What an event record carries.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    None,
    Script(ScriptEvent),
    Situation(Box<Situation>),
    /// A value (the critical hit event's 0x14).
    Int(u32),
    /// An attack's data (ON_MELEE_ATTACKED): the attacker's creature and the attack's index.
    Attack(u32, u8),
    /// A CGameEffect to apply (APPLY_EFFECT, ITEM_ON_HIT_SPELL_IMPACT).
    Effect(Box<tsl_rules::game_effect::GameEffect>),
    /// A CSWCCMessageData for the clients (FEEDBACK_MESSAGE).
    Message(Box<tsl_combat::Message>),
    /// A spell's impact.
    Impact(Box<tsl_combat::cast::Impact>),
    /// SPAWN_BODY_BAG's record (SpawnBodyBag): the bag's id and the position it goes to (float
    /// bits).
    BodyBag(u32, [u32; 3]),
}

/// A record of the queue (tsl-events' record with the simulation's data).
pub type Event = tsl_events::Event<Data>;

/// The event queue, earliest first (tsl-events' queue: AddEventAbsoluteTime's order).
pub type Queue = tsl_events::Queue<Data>;

#[cfg(test)]
mod tests {
    use super::*;

    fn timer() -> WorldTimer {
        let mut t = WorldTimer::default();
        t.set_minutes_per_hour(2);
        t.set_world_time(100, 1000);
        t
    }

    fn signal(object: u32) -> Data {
        let _ = object;
        Data::Script(ScriptEvent::new(script_event::USER_DEFINED))
    }

    #[test]
    fn events_at_the_same_time_keep_their_order() {
        let t = timer();
        let mut q = Queue::default();
        assert!(q.add_delta(&t, 0, 500, 1, 1, kind::SIGNAL_EVENT, signal(1)));
        assert!(q.add_delta(&t, 0, 0, 2, 2, kind::SIGNAL_EVENT, signal(2)));
        assert!(q.add_delta(&t, 0, 0, 3, 3, kind::SIGNAL_EVENT, signal(3)));
        assert!(q.add_delta(&t, 0, 500, 4, 4, kind::SIGNAL_EVENT, signal(4)));
        // A day or more is refused.
        assert!(!q.add_delta(&t, 0, t.day_ms, 5, 5, kind::SIGNAL_EVENT, signal(5)));
        let order: Vec<u32> = q.events.iter().map(|e| e.object).collect();
        assert_eq!(order, [2, 3, 1, 4]);
        let now = t.world_time().unwrap();
        assert_eq!(q.pop_due(&t, now).map(|e| e.object), Some(2));
        assert_eq!(q.pop_due(&t, now).map(|e| e.object), Some(3));
        assert_eq!(q.pop_due(&t, now), None);
        assert!(q.due(&t, (100, 1500)));
    }
}
