//! The clock the ambient sound's music wait runs on: the client's pause timer, read as the world time ( and
//! ), with the three CWorldTimer functions they call.
//!
//! - ****: the world time again, then `CWorldTimer::SubtractWorldTimes(now, stamp)` with its days
//! out into a local and its **milliseconds** out into the other, which is the answer: [`elapsed_ms`]. The days are dropped, so a wait
//! that lasts more than a day of game time reads as its remainder. A stamp **later** than now (SubtractWorldTimes answers -2 and writes
//! neither out) leaves the answer as the stack had it; here it is 0 (the wait is renewed, the music not started early).

/// The pause timer, as far as the clock reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldTimer {
    pub snapshot_us: u64,
    /// is 1: the time kept / answers, the snapshot does not.
    pub paused: bool,
    pub kept: (u32, u32),
    pub base: (u32, u32),
    /// : the milliseconds in a day of game time.
    pub day_ms: u32,
}

/// A stand-in for the module's day length where nothing else gives one (two real minutes an hour: 24 x 2 x 60 s). The game's value is
/// the module's; every wait the music makes is far shorter, so the answer does not depend on it.
pub const DEFAULT_DAY_MS: u32 = 24 * 2 * 60 * 1000;

impl Default for WorldTimer {
    fn default() -> WorldTimer {
        WorldTimer { snapshot_us: 0, paused: false, kept: (0, 0), base: (0, 0), day_ms: DEFAULT_DAY_MS }
    }
}

impl WorldTimer {
    pub fn world_time(&self) -> (u32, u32) {
        let (mut day, mut time);
        if self.paused {
            (day, time) = self.kept;
        } else {
            let ms = self.snapshot_us / 1000;
            if self.day_ms == 0 {
                return (self.base.0, self.base.1);
            }
            let (rem, days) = ((ms % u64::from(self.day_ms)) as u32, (ms / u64::from(self.day_ms)) as u32);
            day = days.wrapping_add(self.base.0);
            time = rem.wrapping_add(self.base.1);
        }
        if self.day_ms == 0 {
            return (day, time);
        }
        // `-day_ms - 1 < time`, unsigned.
        while 0u32.wrapping_sub(self.day_ms).wrapping_sub(1) < time {
            day = day.wrapping_sub(1);
            time = time.wrapping_add(self.day_ms);
        }
        while self.day_ms <= time {
            day = day.wrapping_add(1);
            time = time.wrapping_sub(self.day_ms);
        }
        (day, time)
    }

    /// CWorldTimer::CompareWorldTimes: 1, 0 or -1 as `a` is later than, the same as or earlier than `b`; -2 when either
    /// millisecond count is a day or more.
    pub fn compare(&self, a: (u32, u32), b: (u32, u32)) -> i32 {
        if a.1 < self.day_ms && b.1 < self.day_ms {
            if a.0 == b.0 {
                if b.1 < a.1 {
                    1
                } else if a.1 < b.1 {
                    -1
                } else {
                    0
                }
            } else if b.0 < a.0 {
                1
            } else {
                -1
            }
        } else {
            -2
        }
    }

    pub fn subtract(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        if self.compare(a, b) == -1 {
            return None;
        }
        let mut days = a.0.wrapping_sub(b.0);
        let mut ms = a.1.wrapping_sub(b.1);
        if self.day_ms <= ms {
            days = days.wrapping_sub(1);
            ms = ms.wrapping_add(self.day_ms);
        }
        Some((days, ms))
    }
}

pub fn stamp(timer: &WorldTimer) -> (u32, u32) {
    timer.world_time()
}

/// : the milliseconds since `stamp`: SubtractWorldTimes(now, stamp)'s milliseconds. 0 for a stamp in the future.
pub fn elapsed_ms(timer: &WorldTimer, stamp: (u32, u32)) -> u32 {
    timer.subtract(timer.world_time(), stamp).map_or(0, |(_, ms)| ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> WorldTimer {
        WorldTimer { snapshot_us: ms * 1000, ..WorldTimer::default() }
    }

    /// : the snapshot in milliseconds split by the day length, the base added, the pair normalised; paused: the kept pair.
    #[test]
    fn the_world_time_is_the_snapshot_split_into_days() {
        let t = WorldTimer { day_ms: 1000, ..at(3_250) };
        assert_eq!(t.world_time(), (3, 250));
        // The snapshot's microseconds below a millisecond are dropped.
        assert_eq!(WorldTimer { snapshot_us: 3_250_999, day_ms: 1000, ..WorldTimer::default() }.world_time(), (3, 250));
        // The base: days and milliseconds added; milliseconds past a day carry.
        let t = WorldTimer { base: (10, 900), day_ms: 1000, ..at(3_250) };
        assert_eq!(t.world_time(), (14, 150));
        // A base of milliseconds so large that the sum is above 0 - day_ms - 1 (an overflowed time) is brought back a day: 4,294,967,000
        // is 296 under 2^32, the day loses one and the milliseconds gain 1000 and wrap to 704.
        let t = WorldTimer { base: (5, 4_294_967_000), day_ms: 1000, ..at(0) };
        assert_eq!(t.world_time(), (4, 704));
        // Paused: the pair kept, whatever the snapshot says (and the same normalising).
        let t = WorldTimer { paused: true, kept: (7, 321), day_ms: 1000, ..at(99_999) };
        assert_eq!(t.world_time(), (7, 321));
        let t = WorldTimer { paused: true, kept: (7, 2_321), day_ms: 1000, ..at(0) };
        assert_eq!(t.world_time(), (9, 321));
    }

    /// over every pair of small times: the day first, then the milliseconds; a time of a day or more answers -2.
    #[test]
    fn compare_orders_by_day_then_milliseconds() {
        let t = WorldTimer { day_ms: 10, ..WorldTimer::default() };
        for da in 0..3u32 {
            for ma in 0..12u32 {
                for db in 0..3u32 {
                    for mb in 0..12u32 {
                        let want = if ma >= 10 || mb >= 10 {
                            -2
                        } else {
                            ((da, ma).cmp(&(db, mb))) as i32
                        };
                        assert_eq!(t.compare((da, ma), (db, mb)), want, "({da}, {ma}) against ({db}, {mb})");
                    }
                }
            }
        }
    }

    /// : the difference with a borrowed day; an earlier `a` answers none; a time out of range (-2) subtracts anyway.
    #[test]
    fn subtract_borrows_a_day_and_refuses_an_earlier_time() {
        let t = WorldTimer { day_ms: 1000, ..WorldTimer::default() };
        assert_eq!(t.subtract((2, 600), (1, 100)), Some((1, 500)));
        assert_eq!(t.subtract((2, 100), (1, 600)), Some((0, 500)), "the milliseconds borrow a day");
        assert_eq!(t.subtract((2, 100), (2, 100)), Some((0, 0)));
        assert_eq!(t.subtract((1, 600), (1, 700)), None);
        assert_eq!(t.subtract((1, 600), (2, 0)), None);
        // -2 (1500 is not a time of this day length): the subtraction is done all the same: 1500 - 100 is 1400, a day or more, so a day
        // is taken off and a day's milliseconds ADDED.
        assert_eq!(t.compare((3, 1500), (1, 100)), -2);
        assert_eq!(t.subtract((3, 1500), (1, 100)), Some((1, 2400)));
    }

    /// and : the stamp, then the milliseconds since it (the days dropped), across a day's end and with a stamp in the
    /// future (0 here).
    #[test]
    fn the_clock_counts_milliseconds_since_the_stamp() {
        let mut t = WorldTimer { day_ms: 1000, ..at(2_900) };
        let s = stamp(&t);
        assert_eq!(s, (2, 900));
        assert_eq!(elapsed_ms(&t, s), 0);
        t.snapshot_us = 2_999 * 1000;
        assert_eq!(elapsed_ms(&t, s), 99);
        t.snapshot_us = 3_050 * 1000;
        assert_eq!(elapsed_ms(&t, s), 150, "a day's end between the two");
        // Whole days are dropped: 2 days and 150 ms read as 150.
        t.snapshot_us = 5_050 * 1000;
        assert_eq!(elapsed_ms(&t, s), 150);
        // A stamp after now.
        t.snapshot_us = 1_000 * 1000;
        assert_eq!(elapsed_ms(&t, s), 0);
        // A paused timer does not move.
        let mut p = WorldTimer { paused: true, kept: (4, 40), day_ms: 1000, ..at(0) };
        let s = stamp(&p);
        p.snapshot_us = 77_000_000;
        assert_eq!(elapsed_ms(&p, s), 0);
    }
}
