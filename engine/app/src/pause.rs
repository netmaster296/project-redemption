/// The internal object's fields.
pub mod at {
    pub const FLAGS: u32 = 0x1_0078;
    pub const WORLD_TIMER: u32 = 0x1_0048;
    pub const TIMESTOP_TIMER: u32 = 0x1_004c;
    pub const PAUSE_TIMER: u32 = 0x1_0050;
    pub const LIST_PLAYER: u32 = 0x1_0070;
    pub const LIST_MODULE: u32 = 0x1_0074;
    /// The shutdown timer: the time left (µs, 64 bits) and when it was last updated.
    pub const SHUTDOWN_LEFT: u32 = 0x1_0028;
    pub const SHUTDOWN_LAST: u32 = 0x1_0030;
    /// The players told of a shutdown.
    pub const SHUTDOWN_PLAYERS: u32 = 0x1_001c;
    pub const SHUTDOWN_PLAYER_COUNT: u32 = 0x1_0020;
    /// ten-second tick: the time left, when it was last updated.
    pub const TICK_LEFT: u32 = 0x1_00dc;
    pub const TICK_LAST: u32 = 0x1_00e4;
    /// fifteen minutes: the milliseconds counted, the last low-resolution time
    /// whether they have run out.
    pub const QUARTER_COUNTED: u32 = 0x1_f33c;
    pub const QUARTER_LAST: u32 = 0x1_f340;
    pub const QUARTER_DONE: u32 = 0x1_f344;
}

/// The pause kinds (the flag bits).
pub const MODULE: u8 = 1;
pub const PLAYER: u8 = 2;

/// One of the internal's three world timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Timer {
    /// : the world's time.
    World,
    /// : what runs during a module (kind 1) pause for the excluded objects.
    Timestop,
    /// : what runs during a player's (kind 2) pause for the excluded objects.
    Pause,
}

impl Timer {
    pub const fn offset(self) -> u32 {
        match self {
            Timer::World => at::WORLD_TIMER,
            Timer::Timestop => at::TIMESTOP_TIMER,
            Timer::Pause => at::PAUSE_TIMER,
        }
    }
}

/// One of the two exclusion lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum List {
    /// kind 2's.
    Player,
    /// kind 1's.
    Module,
}

impl List {
    pub const fn offset(self) -> u32 {
        match self {
            List::Player => at::LIST_PLAYER,
            List::Module => at::LIST_MODULE,
        }
    }
}

pub fn pause_state(flags: u8, kind: u8) -> bool {
    flags & kind != 0
}

/// (CServerExoApp::GetActivePauseState's): 2 when a player's pause is on, else 1
/// for the module's, else 0.
pub fn active_pause_state(flags: u8) -> u8 {
    if pause_state(flags, PLAYER) {
        2
    } else if pause_state(flags, MODULE) {
        1
    } else {
        0
    }
}

/// What the pause functions read and call, in the game's terms.
pub trait Pause {
    /// The flags.
    fn flags(&mut self) -> u8;
    fn set_flags(&mut self, flags: u8);
    /// CWorldTimer::PauseWorldTimer on the timer.
    fn pause_timer(&mut self, t: Timer);
    /// CWorldTimer::UnpauseWorldTimer.
    fn unpause_timer(&mut self, t: Timer);
    /// CWorldTimer::ResetTimer(from) on `t`.
    fn reset_timer(&mut self, t: Timer, from: Timer);
    /// SetSnapshotTime.
    fn set_snapshot_time(&mut self, t: Timer);
    fn snapshot_time(&mut self, t: Timer) -> u64;
    /// The timer's (the last snapshot) written.
    fn set_last_snapshot(&mut self, t: Timer, at: u64);
    fn send_pause_state(&mut self, kind: u8, on: u32);
    /// The list's ids, head first.
    fn list(&mut self, which: List) -> Vec<u32>;
    fn has_list(&mut self, _which: List) -> bool {
        true
    }
    /// CExoLinkedListInternal::AddTail(id).
    fn list_add_tail(&mut self, which: List, id: u32);
    /// CExoLinkedList::Remove of the first node holding the id.
    fn list_remove(&mut self, which: List, id: u32);
    /// GetWorldTime on the timer: (calendar day, time of day).
    fn world_time(&mut self, t: Timer) -> (u32, u32);
    /// CGameObjectArray::GetGameObject(id) on the internal's array; 0 for none.
    fn game_object(&mut self, id: u32) -> u32;
    /// The object's dispatch table +8 (day, time): it takes up its actions held by the pause.
    fn reprocess_actions(&mut self, object: u32, day: u32, time: u32);
}

pub fn toggle_pause_state<P: Pause + ?Sized>(p: &mut P, kind: u8) {
    let on = !pause_state(p.flags(), kind);
    set_pause_state(p, kind, on as u32);
}

pub fn set_pause_state<P: Pause + ?Sized>(p: &mut P, kind: u8, on: u32) {
    if pause_state(p.flags(), kind) as u32 == on {
        return;
    }
    if on == 1 {
        let flags = p.flags() | kind;
        p.set_flags(flags);
        p.pause_timer(Timer::World);
        if active_pause_state(p.flags()) == 2 {
            p.pause_timer(Timer::Timestop);
        }
        p.send_pause_state(kind, on);
        return;
    }
    let flags = p.flags() & !kind;
    p.set_flags(flags);
    let current = |p: &mut P, t: Timer| {
        let s = p.snapshot_time(t);
        p.set_last_snapshot(t, s);
    };
    let remaining = active_pause_state(p.flags());
    if kind == PLAYER {
        p.pause_timer(Timer::Pause);
        reprocess_exclusion_list_actions(p, kind);
        p.reset_timer(Timer::Pause, Timer::Timestop);
        p.set_snapshot_time(Timer::Pause);
        p.set_snapshot_time(Timer::Timestop);
        current(p, Timer::Pause);
        current(p, Timer::Timestop);
        if remaining != 1 {
            p.set_snapshot_time(Timer::World);
            current(p, Timer::World);
            p.unpause_timer(Timer::World);
        }
        p.unpause_timer(Timer::Timestop);
        p.unpause_timer(Timer::Pause);
    } else if kind == MODULE {
        p.pause_timer(Timer::Timestop);
        if remaining == 0 {
            p.pause_timer(Timer::Pause);
            reprocess_exclusion_list_actions(p, kind);
            p.reset_timer(Timer::Timestop, Timer::World);
            p.reset_timer(Timer::Pause, Timer::World);
            p.set_snapshot_time(Timer::World);
            p.set_snapshot_time(Timer::Timestop);
            p.set_snapshot_time(Timer::Pause);
            current(p, Timer::Pause);
            current(p, Timer::Timestop);
            current(p, Timer::World);
            p.unpause_timer(Timer::World);
            p.unpause_timer(Timer::Timestop);
            p.unpause_timer(Timer::Pause);
        } else {
            // PLAYER pause is still active: keep World & Timestop paused and leave Pause running.
            reprocess_exclusion_list_actions(p, kind);
            p.reset_timer(Timer::Timestop, Timer::World);
            p.set_snapshot_time(Timer::Timestop);
            current(p, Timer::Timestop);
        }
    } else if kind & (PLAYER | MODULE) == (PLAYER | MODULE) {
        p.pause_timer(Timer::Timestop);
        p.pause_timer(Timer::Pause);
        reprocess_exclusion_list_actions(p, PLAYER);
        reprocess_exclusion_list_actions(p, MODULE);
        p.reset_timer(Timer::Timestop, Timer::World);
        p.reset_timer(Timer::Pause, Timer::World);
        p.set_snapshot_time(Timer::World);
        p.set_snapshot_time(Timer::Timestop);
        p.set_snapshot_time(Timer::Pause);
        current(p, Timer::Pause);
        current(p, Timer::Timestop);
        current(p, Timer::World);
        if remaining == 0 {
            p.unpause_timer(Timer::World);
            p.unpause_timer(Timer::Timestop);
            p.unpause_timer(Timer::Pause);
        }
    }
    p.send_pause_state(kind, on);
}

pub fn reprocess_exclusion_list_actions<P: Pause + ?Sized>(p: &mut P, kind: u8) {
    let list = if kind == PLAYER { List::Player } else { List::Module };
    for id in p.list(list) {
        let timer = active_timer(p, id);
        // GetActiveTimer answers 0 only when the flags change between its reads, which one
        // thread never sees; the standalone flow
        // takes the world timer there.
        let (day, time) = p.world_time(timer.unwrap_or(Timer::World));
        let object = p.game_object(id);
        if object != 0 {
            p.reprocess_actions(object, day, time);
        }
    }
}

pub fn active_timer<P: Pause + ?Sized>(p: &mut P, id: u32) -> Option<Timer> {
    if id == crate::INVALID || active_pause_state(p.flags()) == 0 {
        return Some(Timer::World);
    }
    if active_pause_state(p.flags()) == 2 {
        return Some(if excluded(p, id) == 1 { Timer::Pause } else { Timer::World });
    }
    if active_pause_state(p.flags()) == 1 {
        return Some(if excluded(p, id) == 1 { Timer::Timestop } else { Timer::World });
    }
    None
}

pub fn active_list(flags: u8) -> Option<List> {
    match active_pause_state(flags) {
        2 => Some(List::Player),
        1 => Some(List::Module),
        _ => None,
    }
}

pub fn excluded<P: Pause + ?Sized>(p: &mut P, id: u32) -> u32 {
    let Some(list) = active_list(p.flags()) else { return 1 };
    if !p.has_list(list) {
        return 1;
    }
    p.list(list).contains(&id) as u32
}

pub fn exclude<P: Pause + ?Sized>(p: &mut P, id: u32, kinds: u8) {
    if kinds & PLAYER != 0 && !p.list(List::Player).contains(&id) {
        p.list_add_tail(List::Player, id);
    }
    if kinds & MODULE != 0 && !p.list(List::Module).contains(&id) {
        p.list_add_tail(List::Module, id);
    }
}

pub fn include<P: Pause + ?Sized>(p: &mut P, id: u32, kinds: u8) {
    if kinds & PLAYER != 0 && p.list(List::Player).contains(&id) {
        p.list_remove(List::Player, id);
    }
    if kinds & MODULE != 0 && p.list(List::Module).contains(&id) {
        p.list_remove(List::Module, id);
    }
}

/// The shutdown timer's two 64-bit fields ( the microseconds left, the
/// high-resolution time it was last updated).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Countdown {
    pub left: u64,
    pub last: u64,
}

/// The shutdown's two warnings: a minute and half a minute before.
pub const WARN_FIRST: u64 = 60_000_000;
pub const WARN_SECOND: u64 = 30_000_000;

/// What UpdateShutdownTimer tells the players.
pub trait ShutdownNotice {
    fn shutdown_players(&mut self) -> Vec<u32>;
    /// CSWSMessage::SendServerToPlayerShutDownServer(player, seconds).
    fn send_shutdown(&mut self, player: u32, seconds: u32);
}

pub fn update_shutdown_timer<N: ShutdownNotice + ?Sized>(n: &mut N, timer: &mut Countdown, now: u64) -> u32 {
    if timer.left == 0 {
        return 0;
    }
    let elapsed = now.saturating_sub(timer.last);
    if elapsed >= timer.left {
        timer.left = 0;
        timer.last = now;
        return 1;
    }
    let left = timer.left - elapsed;
    let crosses = |mark: u64| timer.left > mark && left <= mark;
    if crosses(WARN_FIRST) || crosses(WARN_SECOND) {
        for player in n.shutdown_players() {
            n.send_shutdown(player, (left / 1_000_000) as u32);
        }
    }
    timer.left = left;
    timer.last = now;
    0
}

pub fn set_shutdown_timer(timer: &mut Countdown, last: u64, left: u64) {
    timer.last = last;
    timer.left = left;
}

pub const TICK: u64 = 10_000_000;

pub fn tick(timer: &mut Countdown, now: u64) -> u32 {
    if timer.last == 0 && timer.left == 0 {
        timer.last = now;
        timer.left = TICK;
        return 0;
    }
    let elapsed = now.saturating_sub(timer.last);
    if elapsed >= timer.left {
        let overshoot = (elapsed - timer.left) % TICK;
        timer.left = TICK - overshoot;
        timer.last = now;
        return 1;
    }
    timer.left -= elapsed;
    timer.last = now;
    0
}

/// fifteen minutes (0xdbba0 ms).
pub const QUARTER_HOUR_MS: u32 = 900_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuarterHour {
    pub counted: u32,
    pub last: u32,
    pub done: u32,
}

/// What calls.
pub trait QuarterClock {
    /// CWorldTimer::GetSnapshotTime on the pause timer (its answer unused).
    fn pause_snapshot(&mut self) -> u64;
    /// CExoTimers::GetLowResolutionTimer (milliseconds).
    fn low_resolution_timer(&mut self) -> u32;
}

/// (MainLoop's first call; it ignores the answer): fifteen minutes of
/// low-resolution time counted. Once they have run out it only notes the time and answers 1
/// before, the milliseconds since the last frame (the first frame counts none) are added, and
/// past fifteen minutes the count starts again, the done flag goes up and 1, else 0.
pub fn quarter_hour<C: QuarterClock + ?Sized>(c: &mut C, q: &mut QuarterHour) -> u32 {
    c.pause_snapshot();
    let now = c.low_resolution_timer();
    if q.done != 0 {
        q.last = now;
        return 1;
    }
    if q.last == 0 {
        q.last = now;
    }
    let delta = now.wrapping_sub(q.last);
    q.last = now;
    q.counted = q.counted.saturating_add(delta);
    if q.counted > QUARTER_HOUR_MS {
        q.counted = 0;
        q.done = 1;
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording host: the flags, the lists, each call as a line.
    #[derive(Default)]
    struct Rec {
        flags: u8,
        lists: [Vec<u32>; 2],
        objects: Vec<u32>,
        calls: Vec<String>,
        sent: Vec<(u32, u32)>,
    }

    impl Rec {
        fn ix(l: List) -> usize {
            (l == List::Module) as usize
        }
    }

    impl Pause for Rec {
        fn flags(&mut self) -> u8 {
            self.flags
        }
        fn set_flags(&mut self, flags: u8) {
            self.flags = flags;
            self.calls.push(format!("flags {flags}"));
        }
        fn pause_timer(&mut self, t: Timer) {
            self.calls.push(format!("pause {t:?}"));
        }
        fn unpause_timer(&mut self, t: Timer) {
            self.calls.push(format!("unpause {t:?}"));
        }
        fn reset_timer(&mut self, t: Timer, from: Timer) {
            self.calls.push(format!("reset {t:?} from {from:?}"));
        }
        fn set_snapshot_time(&mut self, t: Timer) {
            self.calls.push(format!("snapshot {t:?}"));
        }
        fn snapshot_time(&mut self, t: Timer) -> u64 {
            t as u64 + 100
        }
        fn set_last_snapshot(&mut self, t: Timer, at: u64) {
            self.calls.push(format!("last {t:?} {at}"));
        }
        fn send_pause_state(&mut self, kind: u8, on: u32) {
            self.calls.push(format!("send {kind} {on}"));
        }
        fn list(&mut self, which: List) -> Vec<u32> {
            self.lists[Self::ix(which)].clone()
        }
        fn list_add_tail(&mut self, which: List, id: u32) {
            self.lists[Self::ix(which)].push(id);
            self.calls.push(format!("add {which:?} {id}"));
        }
        fn list_remove(&mut self, which: List, id: u32) {
            let l = &mut self.lists[Self::ix(which)];
            let at = l.iter().position(|&x| x == id).unwrap();
            l.remove(at);
            self.calls.push(format!("remove {which:?} {id}"));
        }
        fn world_time(&mut self, t: Timer) -> (u32, u32) {
            self.calls.push(format!("time {t:?}"));
            (t as u32, 7)
        }
        fn game_object(&mut self, id: u32) -> u32 {
            if self.objects.contains(&id) { id + 0x1000 } else { 0 }
        }
        fn reprocess_actions(&mut self, object: u32, day: u32, time: u32) {
            self.calls.push(format!("reprocess {object:#x} {day} {time}"));
        }
    }

    impl ShutdownNotice for Rec {
        fn shutdown_players(&mut self) -> Vec<u32> {
            vec![3, 9]
        }
        fn send_shutdown(&mut self, player: u32, seconds: u32) {
            self.sent.push((player, seconds));
        }
    }

    #[test]
    fn the_flags_answer_as_game_reads_them() {
        assert!(pause_state(3, 1) && pause_state(3, 2) && !pause_state(1, 2));
        assert_eq!(active_pause_state(0), 0);
        assert_eq!(active_pause_state(1), 1);
        assert_eq!(active_pause_state(2), 2);
        assert_eq!(active_pause_state(3), 2);
        assert_eq!(active_list(1), Some(List::Module));
        assert_eq!(active_list(6), Some(List::Player));
        assert_eq!(active_list(4), None);
    }

    #[test]
    fn pausing_stops_the_world_timer_and_with_a_player_pause_the_timestop_timer() {
        let mut r = Rec::default();
        set_pause_state(&mut r, PLAYER, 1);
        assert_eq!(r.calls, ["flags 2", "pause World", "pause Timestop", "send 2 1"]);
        let mut r = Rec::default();
        set_pause_state(&mut r, MODULE, 1);
        assert_eq!(r.calls, ["flags 1", "pause World", "send 1 1"]);
        // Already in that state: nothing, not even the message.
        set_pause_state(&mut r, MODULE, 1);
        assert_eq!(r.calls.len(), 3);
        // Toggling it flips it.
        toggle_pause_state(&mut r, MODULE);
        assert_eq!(r.flags, 0);
    }

    #[test]
    fn lifting_a_player_pause_runs_the_timers_in_order() {
        let mut r = Rec { flags: PLAYER, objects: vec![5], ..Default::default() };
        r.lists[0] = vec![5, 6];
        set_pause_state(&mut r, PLAYER, 0);
        assert_eq!(
            r.calls,
            [
                "flags 0",
                "pause Pause",
                // The excluded objects: each asks GetActiveTimer (now nothing is paused: the world's).
                "time World",
                "reprocess 0x1005 0 7",
                "time World",
                "reset Pause from Timestop",
                "snapshot Pause",
                "snapshot Timestop",
                "last Pause 102",
                "last Timestop 101",
                "snapshot World",
                "last World 100",
                "unpause World",
                "unpause Timestop",
                "unpause Pause",
                "send 2 0",
            ]
        );
        // With the module's pause still on, the world timer stays as it was.
        let mut r = Rec { flags: PLAYER | MODULE, ..Default::default() };
        set_pause_state(&mut r, PLAYER, 0);
        assert!(!r.calls.iter().any(|c| c.ends_with("World")));
    }

    #[test]
    fn lifting_the_module_pause_resets_both_timers_from_the_world_timer() {
        let mut r = Rec { flags: MODULE, ..Default::default() };
        set_pause_state(&mut r, MODULE, 0);
        assert_eq!(
            r.calls,
            [
                "flags 0",
                "pause Timestop",
                "pause Pause",
                "reset Timestop from World",
                "reset Pause from World",
                "snapshot World",
                "snapshot Timestop",
                "snapshot Pause",
                "last Pause 102",
                "last Timestop 101",
                "last World 100",
                "unpause World",
                "unpause Timestop",
                "unpause Pause",
                "send 1 0",
            ]
        );
        // Another kind only clears its bits (and tells the clients).
        let mut r = Rec { flags: 4, ..Default::default() };
        set_pause_state(&mut r, 4, 0);
        assert_eq!(r.calls, ["flags 0", "send 4 0"]);
        // `on` as given: 5 is not 1, so it unpauses, and is sent as 5.
        let mut r = Rec { flags: MODULE, ..Default::default() };
        set_pause_state(&mut r, MODULE, 5);
        assert_eq!(r.calls.last().unwrap(), "send 1 5");
        // Lifting MODULE while PLAYER pause is still active must NOT unpause World/Timestop or reset Pause.
        let mut r = Rec { flags: PLAYER | MODULE, ..Default::default() };
        set_pause_state(&mut r, MODULE, 0);
        assert_eq!(r.flags, PLAYER);
        assert!(!r.calls.iter().any(|c| c == "unpause World" || c == "unpause Timestop" || c == "reset Pause from World"), "{:?}", r.calls);
        // Composite unpause (PLAYER | MODULE) clears both flags and unpauses all timers.
        let mut r = Rec { flags: PLAYER | MODULE, ..Default::default() };
        set_pause_state(&mut r, PLAYER | MODULE, 0);
        assert_eq!(r.flags, 0);
        assert!(r.calls.iter().any(|c| c == "unpause World"), "{:?}", r.calls);
    }

    #[test]
    fn the_active_timer_follows_the_pause_and_the_lists() {
        let mut r = Rec::default();
        r.lists[0] = vec![5];
        r.lists[1] = vec![6];
        assert_eq!(active_timer(&mut r, 5), Some(Timer::World));
        r.flags = PLAYER;
        assert_eq!(active_timer(&mut r, 5), Some(Timer::Pause));
        assert_eq!(active_timer(&mut r, 6), Some(Timer::World));
        assert_eq!(active_timer(&mut r, crate::INVALID), Some(Timer::World));
        r.flags = MODULE;
        assert_eq!(active_timer(&mut r, 6), Some(Timer::Timestop));
        assert_eq!(active_timer(&mut r, 5), Some(Timer::World));
        r.flags = 0;
        assert_eq!(excluded(&mut r, 99), 1);
        // A list field that holds no list answers as if nothing were paused.
        struct NoLists(Rec);
        impl Pause for NoLists {
            fn flags(&mut self) -> u8 {
                PLAYER
            }
            fn set_flags(&mut self, _: u8) {}
            fn pause_timer(&mut self, _: Timer) {}
            fn unpause_timer(&mut self, _: Timer) {}
            fn reset_timer(&mut self, _: Timer, _: Timer) {}
            fn set_snapshot_time(&mut self, _: Timer) {}
            fn snapshot_time(&mut self, _: Timer) -> u64 {
                0
            }
            fn set_last_snapshot(&mut self, _: Timer, _: u64) {}
            fn send_pause_state(&mut self, _: u8, _: u32) {}
            fn list(&mut self, which: List) -> Vec<u32> {
                self.0.list(which)
            }
            fn has_list(&mut self, _: List) -> bool {
                false
            }
            fn list_add_tail(&mut self, _: List, _: u32) {}
            fn list_remove(&mut self, _: List, _: u32) {}
            fn world_time(&mut self, _: Timer) -> (u32, u32) {
                (0, 0)
            }
            fn game_object(&mut self, _: u32) -> u32 {
                0
            }
            fn reprocess_actions(&mut self, _: u32, _: u32, _: u32) {}
        }
        assert_eq!(excluded(&mut NoLists(Rec::default()), 5), 1);
        assert_eq!(active_timer(&mut NoLists(Rec::default()), 5), Some(Timer::Pause));
    }

    #[test]
    fn adding_and_removing_handle_player_and_module_bits_symmetrically() {
        let mut r = Rec::default();
        exclude(&mut r, 5, PLAYER | MODULE);
        assert_eq!(r.lists, [vec![5], vec![5]]);
        exclude(&mut r, 5, PLAYER);
        assert_eq!(r.lists, [vec![5], vec![5]]);
        include(&mut r, 5, MODULE);
        assert_eq!(r.lists, [vec![5], vec![]]);
        exclude(&mut r, 5, MODULE);
        include(&mut r, 5, PLAYER | MODULE);
        assert_eq!(r.lists, [vec![], vec![]]);
        include(&mut r, 5, 0);
        exclude(&mut r, 5, 4);
        assert_eq!(r.lists, [vec![], vec![]]);
    }

    #[test]
    fn the_shutdown_warns_once_at_a_minute_and_at_half_a_minute() {
        let mut r = Rec::default();
        let mut t = Countdown::default();
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 5), 0);
        set_shutdown_timer(&mut t, 1_000, 61_000_000);
        // 0.5 s: still above a minute.
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 501_000), 0);
        assert_eq!(t, Countdown { left: 60_500_000, last: 501_000 });
        assert!(r.sent.is_empty());
        // Crossing the minute: told 59 s.
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 1_501_000), 0);
        assert_eq!(r.sent, [(3, 59), (9, 59)]);
        // Below it, nothing more until half a minute.
        update_shutdown_timer(&mut r, &mut t, 20_000_000);
        assert_eq!(r.sent.len(), 2);
        // 30.001 s left is not below half a minute; 29.901 s is.
        update_shutdown_timer(&mut r, &mut t, 31_000_000);
        assert_eq!(r.sent.len(), 2);
        update_shutdown_timer(&mut r, &mut t, 31_100_000);
        assert_eq!(&r.sent[2..], [(3, 29), (9, 29)]);
        // Past the time left: cleared, 1.
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 100_000_000), 1);
        assert_eq!(t.left, 0);
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 100_000_001), 0);
        // Exact expiry triggers shutdown (1) instead of silently cancelling it forever.
        let mut t = Countdown { left: 10, last: 0 };
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 10), 1);
        assert_eq!(t.left, 0);
        // Backward clock jump does not wrap and trigger premature shutdown.
        let mut t = Countdown { left: 10_000, last: 500 };
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 400), 0);
        assert_eq!(t.left, 10_000);
        // Exact hit on WARN_SECOND fires the warning.
        r.sent.clear();
        let mut t = Countdown { left: WARN_SECOND + 100, last: 0 };
        assert_eq!(update_shutdown_timer(&mut r, &mut t, 100), 0);
        assert_eq!(r.sent, [(3, 30), (9, 30)]);
    }

    #[test]
    fn the_ten_second_tick() {
        let mut t = Countdown::default();
        assert_eq!(tick(&mut t, 50), 0);
        assert_eq!(t, Countdown { left: TICK, last: 50 });
        assert_eq!(tick(&mut t, 4_000_050), 0);
        assert_eq!(t.left, 6_000_000);
        assert_eq!(tick(&mut t, 10_000_050), 1);
        assert_eq!(t, Countdown { left: TICK, last: 10_000_050 });
        // Overshoot carries remainder instead of drifting.
        assert_eq!(tick(&mut t, 20_500_050), 1);
        assert_eq!(t, Countdown { left: TICK - 500_000, last: 20_500_050 });
    }

    struct Clock(Vec<u32>);
    impl QuarterClock for Clock {
        fn pause_snapshot(&mut self) -> u64 {
            0
        }
        fn low_resolution_timer(&mut self) -> u32 {
            self.0.remove(0)
        }
    }

    #[test]
    fn the_quarter_hour() {
        let mut q = QuarterHour::default();
        let mut c = Clock(vec![1000, 1000 + 600_000, 1000 + 900_000, 1000 + 900_001, 5]);
        assert_eq!(quarter_hour(&mut c, &mut q), 0);
        assert_eq!(q.counted, 0);
        assert_eq!(quarter_hour(&mut c, &mut q), 0);
        assert_eq!(quarter_hour(&mut c, &mut q), 0);
        assert_eq!(q.counted, 900_000);
        assert_eq!(quarter_hour(&mut c, &mut q), 1);
        assert_eq!(q, QuarterHour { counted: 0, last: 901_001, done: 1 });
        assert_eq!(quarter_hour(&mut c, &mut q), 1);
        assert_eq!(q.last, 5);
    }

}
