//! CServerAIMaster::UpdateState: one frame of the server's AI.
//!
//! The world time is read once (GetWorldTime); the frame has a budget of 10,000 ticks of the
//! high-resolution timer (microseconds). The levels go from 4 down to 0; a level above 0 gets
//! 60% of what is left (`budget * 60 / 100`, in 64 bits), level 0 all of it. In a level, over
//! and over:
//!
//! The time the level took (or its share, if it took longer) comes off the budget. After the
//! levels, each object controlled from a client with a client object tells it what changed
//! (`update_clients`: the dirty flags 0, 1, 2), and the module's DoUpdate runs.

/// What the frame's event loop pops: a record's six words (the data the host's own).
#[derive(Clone, Debug, PartialEq)]
pub struct Record<D> {
    pub day: u32,
    pub time: u32,
    pub caller: u32,
    pub object: u32,
    pub kind: u32,
    pub data: D,
}

/// What GetGameObject found for a record's object: its type byte and the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found<O> {
    pub kind: u8,
    pub object: O,
}

/// CServerAIMaster as UpdateState uses it.
pub trait AiMaster {
    /// An object as the AI lists hand it out (the game's pointer, a simulation's id).
    type Object: Copy + PartialEq;
    /// An event's data, as the queue holds it.
    type Data;

    /// GetWorldTime: the frame's time.
    fn world_time(&mut self) -> (u32, u32);
    /// CExoTimers::GetHighResolutionTimer.
    fn timer(&mut self) -> u64;
    /// The level's quick walks (see `quick_walks`).
    fn quick_walks(&mut self, level: usize);
    /// : the head record due by `now`.
    fn event_due(&mut self, now: (u32, u32)) -> bool;
    /// : the head record, off the queue (None: the queue is empty).
    fn pop_event(&mut self) -> Option<Record<Self::Data>>;
    /// CGameObjectArray::GetGameObject on the record's object: None when there is none.
    fn game_object(&mut self, id: u32) -> Option<Found<Self::Object>>;
    /// The object's EventHandler: `(kind, caller, data, day, time)`.
    fn object_event(&mut self, object: Self::Object, record: Record<Self::Data>);
    /// The area's handler.
    fn area_event(&mut self, object: Self::Object, record: Record<Self::Data>);
    /// The module's handler.
    fn module_event(&mut self, object: Self::Object, record: Record<Self::Data>);
    /// : a record nobody takes, its data freed.
    fn drop_event(&mut self, record: Record<Self::Data>);
    /// on `level`'s list.
    fn next_object(&mut self, level: usize) -> Option<Self::Object>;
    fn clear_running_script(&mut self);
    /// The object's AIUpdate.
    fn ai_update(&mut self, object: Self::Object);
    /// CSWSObject::ReportOverflow(0xa3, ticks, 75000, 0).
    fn report_overflow(&mut self, object: Self::Object, ticks: u32);
    /// The clients told what changed (see `update_clients`).
    fn update_clients(&mut self);
    /// GetModule and, when there is one (and the app is there), CSWSModule::DoUpdate.
    fn module_update(&mut self);
}

/// The frame's budget in high-resolution timer ticks.
pub const BUDGET: u64 = 10_000;
/// An update this long or longer is reported.
pub const OVERFLOW_TICKS: u32 = 75_000;
/// ReportOverflow's first argument.
pub const OVERFLOW_KIND: u32 = 0xa3;
pub const AREA_TYPE: u8 = 4;
pub const MODULE_TYPE: u8 = 3;

/// CServerAIMaster::UpdateState.
pub fn update_state<M: AiMaster + ?Sized>(m: &mut M) {
    let mut budget = BUDGET;
    let now = m.world_time();
    for level in (0..super::ai::LEVELS).rev() {
        let share = if level > 0 { budget.wrapping_mul(60) / 100 } else { budget };
        let start = m.timer();
        let mut last = start;
        let mut first_turn = true;
        let mut first = None;
        let mut done = false;
        loop {
            m.quick_walks(level);
            while m.event_due(now) {
                let Some(record) = m.pop_event() else { continue };
                deliver(m, record);
            }
            if !done && last.wrapping_sub(start) <= share {
                let object = m.next_object(level);
                if first_turn {
                    first = object;
                }
                last = m.timer();
                m.clear_running_script();
                match object {
                    Some(o) if !(Some(o) == first && !first_turn) => m.ai_update(o),
                    _ => done = true,
                }
                first_turn = false;
                let ticks = m.timer().wrapping_sub(last) as u32;
                if ticks >= OVERFLOW_TICKS
                    && let Some(o) = object
                {
                    m.report_overflow(o, ticks);
                }
                last = m.timer();
            }
            if m.event_due(now) || done || last.wrapping_sub(start) > share {
                break;
            }
        }
        let took = last.wrapping_sub(start);
        budget = budget.wrapping_sub(if took < share { took } else { share });
    }
    m.update_clients();
    m.module_update();
}

/// UpdateState's hand-over of a popped record (the type switch after GetGameObject).
pub fn deliver<M: AiMaster + ?Sized>(m: &mut M, record: Record<M::Data>) {
    match m.game_object(record.object) {
        None => m.drop_event(record),
        Some(f) if f.kind > AREA_TYPE => m.object_event(f.object, record),
        Some(f) if f.kind == AREA_TYPE => m.area_event(f.object, record),
        Some(f) if f.kind == MODULE_TYPE => m.module_event(f.object, record),
        Some(_) => m.drop_event(record),
    }
}

/// A creature as the quick walks look at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Walker {
    /// : controlled from a client.
    pub client: bool,
    /// AsSWSCreature: a creature.
    pub creature: bool,
    /// The type of its first action, None for none.
    pub first_action: Option<u32>,
    /// : the movement state.
    pub movement_state: i32,
}

/// The quick walks' view of a level's list.
pub trait QuickWalks {
    type Object: Copy;
    /// The list's count (re-read at each step: a walk can change it).
    fn count(&mut self, level: usize) -> usize;
    /// : the object at `index` (None: no object there, or type 4 or below).
    fn object_at(&mut self, level: usize, index: usize) -> Option<Self::Object>;
    fn walker(&mut self, object: Self::Object) -> Walker;
    /// CSWSCreature::WalkUpdateLocation_QuickWalk(0).
    fn quick_walk(&mut self, object: Self::Object) -> u32;
    /// written.
    fn set_movement_state(&mut self, object: Self::Object, state: i32);
}

/// The actions whose walk goes on between updates: move to point (1), follow the leader
/// (0x3d) and 0x46.
pub const QUICK_WALK_ACTIONS: [u32; 3] = [1, 0x3d, 0x46];
/// The movement states whose walk goes on between updates.
pub const QUICK_WALK_STATES: [i32; 3] = [4, 5, 6];
/// QuickWalk's answer that stops the movement.
pub const QUICK_WALK_STOPPED: u32 = 2;

/// Whether a creature takes a quick walk step.
pub fn walks_quickly(w: &Walker) -> bool {
    w.client && w.creature && (w.first_action.is_some_and(|a| QUICK_WALK_ACTIONS.contains(&a)) || QUICK_WALK_STATES.contains(&w.movement_state))
}

/// UpdateState's quick walks for a level.
pub fn quick_walks<Q: QuickWalks + ?Sized>(q: &mut Q, level: usize) {
    let mut i = 0;
    while i < q.count(level) {
        if let Some(o) = q.object_at(level, i)
            && walks_quickly(&q.walker(o))
            && q.quick_walk(o) == QUICK_WALK_STOPPED
        {
            q.set_movement_state(o, 1);
        }
        i += 1;
    }
}

/// What a client is told about an object that changed (the dirty flags).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dirty {
    Animation,
    Position,
    Facing,
}

/// The client side of an object as the dirty flags' pass looks at it.
pub trait ClientUpdates {
    type Object: Copy;
    fn count(&mut self, level: usize) -> usize;
    fn object_at(&mut self, level: usize, index: usize) -> Option<Self::Object>;
    /// : controlled from a client.
    fn client_controlled(&mut self, object: Self::Object) -> bool;
    /// CSWSObject::GetClientObject and its dispatch table : whether there is a client object that
    /// answers.
    fn has_client(&mut self, object: Self::Object) -> bool;
    /// CSWSObject::IsDirtyFlagSet(flag).
    fn dirty(&mut self, object: Self::Object, flag: u32) -> bool;
    /// The client object told (its virtual for the flag).
    fn tell(&mut self, object: Self::Object, what: Dirty);
    /// CSWSObject::ClearDirtyFlag(flag).
    fn clear_dirty(&mut self, object: Self::Object, flag: u32);
}

/// UpdateState's last pass: the levels from 4 down, each object controlled from a
/// client with a client object: flags 0, 1 and 2 each told and cleared when set.
pub fn update_clients<C: ClientUpdates + ?Sized>(c: &mut C) {
    for level in (0..super::ai::LEVELS).rev() {
        let mut i = 0;
        while i < c.count(level) {
            if let Some(o) = c.object_at(level, i)
                && c.client_controlled(o)
                && c.has_client(o)
            {
                for (flag, what) in [(0, Dirty::Animation), (1, Dirty::Position), (2, Dirty::Facing)] {
                    if c.dirty(o, flag) {
                        c.tell(o, what);
                        c.clear_dirty(o, flag);
                    }
                }
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A scripted AI master: lists of ids, a queue of due records, a timer that moves on a
    /// set amount per read; it logs what UpdateState did.
    #[derive(Default)]
    struct Script {
        lists: [Vec<u32>; 5],
        positions: [i32; 5],
        due: VecDeque<Record<u32>>,
        clock: u64,
        tick: u64,
        log: Vec<String>,
        /// An update that queues an event due now (by object).
        posts: Vec<u32>,
    }

    impl AiMaster for Script {
        type Object = u32;
        type Data = u32;
        fn world_time(&mut self) -> (u32, u32) {
            (1, 0)
        }
        fn timer(&mut self) -> u64 {
            self.clock += self.tick;
            self.clock
        }
        fn quick_walks(&mut self, _level: usize) {}
        fn event_due(&mut self, _now: (u32, u32)) -> bool {
            !self.due.is_empty()
        }
        fn pop_event(&mut self) -> Option<Record<u32>> {
            self.due.pop_front()
        }
        fn game_object(&mut self, id: u32) -> Option<Found<u32>> {
            (id != 0).then_some(Found { kind: if id == 1 { MODULE_TYPE } else { 5 }, object: id })
        }
        fn object_event(&mut self, object: u32, r: Record<u32>) {
            self.log.push(format!("event {} -> {object}", r.kind));
        }
        fn area_event(&mut self, object: u32, r: Record<u32>) {
            self.log.push(format!("area event {} -> {object}", r.kind));
        }
        fn module_event(&mut self, object: u32, r: Record<u32>) {
            self.log.push(format!("module event {} -> {object}", r.kind));
        }
        fn drop_event(&mut self, r: Record<u32>) {
            self.log.push(format!("dropped {}", r.kind));
        }
        fn next_object(&mut self, level: usize) -> Option<u32> {
            let p = super::super::ai::next_position(self.lists[level].len(), self.positions[level])?;
            self.positions[level] = p;
            Some(self.lists[level][p as usize])
        }
        fn clear_running_script(&mut self) {}
        fn ai_update(&mut self, object: u32) {
            self.log.push(format!("update {object}"));
            if self.posts.contains(&object) {
                self.due.push_back(Record { day: 1, time: 0, caller: object, object, kind: 10, data: 0 });
            }
        }
        fn report_overflow(&mut self, object: u32, ticks: u32) {
            self.log.push(format!("overflow {object} {ticks}"));
        }
        fn update_clients(&mut self) {}
        fn module_update(&mut self) {
            self.log.push("module".into());
        }
    }

    #[test]
    fn levels_from_four_down_each_a_round_then_the_module() {
        let mut s = Script { lists: [vec![30], vec![20, 21], vec![], vec![], vec![40]], positions: [-1; 5], ..Script::default() };
        s.due.push_back(Record { day: 1, time: 0, caller: 9, object: 1, kind: 10, data: 0 });
        s.due.push_back(Record { day: 1, time: 0, caller: 9, object: 0, kind: 1, data: 0 });
        update_state(&mut s);
        assert_eq!(s.log, ["module event 10 -> 1", "dropped 1", "update 40", "update 20", "update 21", "update 30", "module"]);
        // The next frame starts one further on in each list.
        s.log.clear();
        update_state(&mut s);
        assert_eq!(s.log, ["update 40", "update 21", "update 20", "update 30", "module"]);
    }

    #[test]
    fn an_event_falling_due_ends_the_level_and_runs_at_the_next() {
        let mut s = Script { lists: [vec![], vec![20, 21, 22], vec![], vec![], vec![]], positions: [-1; 5], posts: vec![21], ..Script::default() };
        update_state(&mut s);
        // 21's event ends level 1 after 21; level 0 runs it first.
        assert_eq!(s.log, ["update 20", "update 21", "event 10 -> 21", "module"]);
        s.log.clear();
        s.posts.clear();
        update_state(&mut s);
        assert_eq!(s.log, ["update 22", "update 20", "update 21", "module"]);
    }

    #[test]
    fn the_time_share_ends_a_level_and_long_updates_are_reported() {
        // Each timer read moves 2,000 ticks on: level 4's share is 6,000.
        let mut s = Script { lists: [vec![], vec![], vec![], vec![], vec![1 + 40, 42, 43, 44, 45]], positions: [-1; 5], tick: 2000, ..Script::default() };
        update_state(&mut s);
        // Start at t; each update reads the timer three times (6,000): one update is all the
        // share allows (6,000 <= 6,000 lets a second begin, 12,000 ends it).
        assert_eq!(s.log[..2], ["update 41", "update 42"]);
        // A level's update of 75,000 ticks or more is reported.
        let mut s = Script { lists: [vec![7], vec![], vec![], vec![], vec![]], positions: [-1; 5], tick: 80_000, ..Script::default() };
        update_state(&mut s);
        assert_eq!(s.log, ["update 7", "overflow 7 80000", "module"]);
    }
}
