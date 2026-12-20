//! The server's event queue (CServerAIMaster, a CExoLinkedList of 0x18-byte records
//! {day, time, caller, object, type, data}) in the order the engine keeps it.
//!
//! - AddEventAbsoluteTime: a new record goes before the first record due strictly
//! later (CompareWorldTimes of that record's time against the new one's answering 1), else at
//! the tail - so records due at the same time keep the order they were added in. While the
//! script debugger's flag is set, the event is also logged first.
//! - AddEventDeltaTime: `days, ms` from GetWorldTime; AddWorldTimes refuses a time
//! of a day or more, and then the data is freed and nothing is queued.
//! - : whether the head record is due by `now` (CompareWorldTimes(head, now) < 1)
//! an empty queue is never due.
//! - : the head record off the queue (its six words copied out, the record freed)
//! unless the queue is empty.
//!
//! `insertion_index` is the decision AddEventAbsoluteTime makes, on any list of due times (the
//! DLL checks it against the game's list; `Queue` uses it for its own).

use std::collections::VecDeque;

/// The world clock as the queue reads it (CWorldTimer).
pub trait WorldClock {
    /// CWorldTimer::CompareWorldTimes: 1, 0 or -1 as `a` is later, the same or
    /// earlier than `b`; -2 when either time is a day or more.
    fn compare(&self, a: (u32, u32), b: (u32, u32)) -> i32;
    /// CWorldTimer::AddWorldTimes: None when it refuses (-2).
    fn add(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)>;
    /// GetWorldTime.
    fn world_time(&self) -> Option<(u32, u32)>;
}

/// AddEventAbsoluteTime's walk: the index of the first record (by due time, in queue order)
/// due strictly later than `when` - where the new record goes - or None for the tail.
pub fn insertion_index<C: WorldClock + ?Sized>(clock: &C, due: impl IntoIterator<Item = (u32, u32)>, when: (u32, u32)) -> Option<usize> {
    due.into_iter().position(|at| clock.compare(at, when) == 1)
}

/// test on the head record's due time.
pub fn is_due<C: WorldClock + ?Sized>(clock: &C, head: Option<(u32, u32)>, now: (u32, u32)) -> bool {
    head.is_some_and(|at| clock.compare(at, now) < 1)
}

/// A record of the queue.
#[derive(Clone, Debug, PartialEq)]
pub struct Event<D> {
    pub day: u32,
    pub time: u32,
    pub caller: u32,
    pub object: u32,
    pub kind: u32,
    pub data: D,
}

/// The event queue, earliest first.
#[derive(Clone, Debug)]
pub struct Queue<D> {
    pub events: VecDeque<Event<D>>,
}

impl<D> Default for Queue<D> {
    fn default() -> Queue<D> {
        Queue { events: VecDeque::new() }
    }
}

impl<D> Queue<D> {
    /// AddEventAbsoluteTime: before the first record due strictly later.
    pub fn add_absolute<C: WorldClock + ?Sized>(&mut self, clock: &C, event: Event<D>) {
        match insertion_index(clock, self.events.iter().map(|e| (e.day, e.time)), (event.day, event.time)) {
            Some(i) => self.events.insert(i, event),
            None => self.events.push_back(event),
        }
    }

    /// AddEventDeltaTime: `days` and `ms` from now. False (and the event dropped
    /// its data freed) where AddWorldTimes refuses the delta.
    #[allow(clippy::too_many_arguments)]
    pub fn add_delta<C: WorldClock + ?Sized>(&mut self, clock: &C, days: u32, ms: u32, caller: u32, object: u32, kind: u32, data: D) -> bool {
        let Some(now) = clock.world_time() else { return false };
        let Some((day, time)) = clock.add(now, (days, ms)) else { return false };
        self.add_absolute(clock, Event { day, time, caller, object, kind, data });
        true
    }

    /// : whether the first record is due by `now`.
    pub fn due<C: WorldClock + ?Sized>(&self, clock: &C, now: (u32, u32)) -> bool {
        is_due(clock, self.events.front().map(|e| (e.day, e.time)), now)
    }

    /// : the first record, off the queue (None: empty).
    pub fn pop(&mut self) -> Option<Event<D>> {
        self.events.pop_front()
    }

    /// then, as UpdateState's inner loop makes them: the first
    /// record when it is due.
    pub fn pop_due<C: WorldClock + ?Sized>(&mut self, clock: &C, now: (u32, u32)) -> Option<Event<D>> {
        if self.due(clock, now) { self.pop() } else { None }
    }

    /// ClearEventQueue.
    pub fn clear(&mut self) {
        self.events.clear();
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A clock with 2-minute hours (a day of 2,880,000 ms) at day 100, 1000 ms.
    pub(crate) struct Clock {
        pub day_ms: u32,
        pub now: (u32, u32),
    }

    impl Default for Clock {
        fn default() -> Clock {
            Clock { day_ms: 2 * 1_440_000, now: (100, 1000) }
        }
    }

    impl WorldClock for Clock {
        fn compare(&self, a: (u32, u32), b: (u32, u32)) -> i32 {
            if a.1 >= self.day_ms || b.1 >= self.day_ms {
                return -2;
            }
            match (a.0, a.1).cmp(&(b.0, b.1)) {
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
            }
        }

        fn add(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
            if a.1 >= self.day_ms || b.1 >= self.day_ms {
                return None;
            }
            let (mut day, mut time) = (a.0 + b.0, a.1 + b.1);
            if time >= self.day_ms {
                day += 1;
                time -= self.day_ms;
            }
            Some((day, time))
        }

        fn world_time(&self) -> Option<(u32, u32)> {
            Some(self.now)
        }
    }

    #[test]
    fn events_at_the_same_time_keep_their_order() {
        let c = Clock::default();
        let mut q = Queue::default();
        assert!(q.add_delta(&c, 0, 500, 1, 1, crate::kind::SIGNAL_EVENT, ()));
        assert!(q.add_delta(&c, 0, 0, 2, 2, crate::kind::SIGNAL_EVENT, ()));
        assert!(q.add_delta(&c, 0, 0, 3, 3, crate::kind::SIGNAL_EVENT, ()));
        assert!(q.add_delta(&c, 0, 500, 4, 4, crate::kind::SIGNAL_EVENT, ()));
        // A day or more is refused.
        assert!(!q.add_delta(&c, 0, c.day_ms, 5, 5, crate::kind::SIGNAL_EVENT, ()));
        let order: Vec<u32> = q.events.iter().map(|e| e.object).collect();
        assert_eq!(order, [2, 3, 1, 4]);
        let now = c.world_time().unwrap();
        assert_eq!(q.pop_due(&c, now).map(|e| e.object), Some(2));
        assert_eq!(q.pop_due(&c, now).map(|e| e.object), Some(3));
        assert_eq!(q.pop_due(&c, now), None);
        assert!(q.due(&c, (100, 1500)));
        // A record past the end of a day (a time of a day or more) compares as -2: never "later".
        assert_eq!(insertion_index(&c, [(100, c.day_ms), (101, 0)], (100, 5)), Some(1));
    }
}
