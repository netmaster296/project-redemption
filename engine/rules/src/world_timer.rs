//! CWorldTimer's arithmetic as ApplyEffect uses it for a temporary effect's expiry: a world
//! time is (calendar day, time of day in milliseconds); a day is `ms_per_day` long and
//! `seconds_per_day` seconds.

/// The two fields of a CWorldTimer the arithmetic reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldTimer {
    /// : milliseconds in a day.
    pub ms_per_day: u32,
    /// : seconds in a day.
    pub seconds_per_day: u32,
}

impl WorldTimer {
    /// GetCalendarDayFromSeconds(seconds): how many whole days, computed in f64 so huge or
    /// non-finite durations never spin forever.
    pub fn calendar_day_from_seconds(&self, seconds: f32) -> u32 {
        if !seconds.is_finite() || seconds <= 0.0 || self.seconds_per_day == 0 {
            return 0;
        }
        let days = (seconds as f64 / self.seconds_per_day as f64).floor();
        if !days.is_finite() || days <= 0.0 {
            0
        } else if days >= u32::MAX as f64 {
            u32::MAX
        } else {
            days as u32
        }
    }

    /// GetTimeOfDayFromSeconds(seconds): what's left of the last day, in
    /// milliseconds (truncated as x87 fistp); 0 for negative or non-finite times.
    pub fn time_of_day_from_seconds(&self, seconds: f32) -> u32 {
        if !seconds.is_finite() || seconds < 0.0 || self.seconds_per_day == 0 {
            return 0;
        }
        let day = self.seconds_per_day as f64;
        let days = (seconds as f64 / day).floor();
        let left = (seconds as f64 - days * day).clamp(0.0, day);
        let ms = fistp(left * 1000.0);
        if ms <= 0 {
            0
        } else if self.ms_per_day > 0 && ms as u64 >= self.ms_per_day as u64 {
            self.ms_per_day - 1
        } else {
            ms as u32
        }
    }

    /// AddWorldTimes(day, time, day, time): the sum, a day carried when the times
    /// pass one; None (the game answers -2 and leaves its outputs) when a time is a day or more.
    pub fn add_world_times(&self, (day1, time1): (u32, u32), (day2, time2): (u32, u32)) -> Option<(u32, u32)> {
        if time1 >= self.ms_per_day || time2 >= self.ms_per_day {
            return None;
        }
        let mut day = day1.wrapping_add(day2);
        let mut time = time1.wrapping_add(time2);
        if self.ms_per_day <= time {
            day = day.wrapping_add(1);
            time = time.wrapping_sub(self.ms_per_day);
        }
        Some((day, time))
    }

    /// CompareWorldTimes(day, time, day, time): 1 when the first is later, -1 when
    /// earlier, 0 the same; -2 when a time is a day or more.
    pub fn compare_world_times(&self, (day1, time1): (u32, u32), (day2, time2): (u32, u32)) -> i32 {
        if time1 >= self.ms_per_day || time2 >= self.ms_per_day {
            return -2;
        }
        if day1 == day2 {
            if time2 < time1 {
                1
            } else if time1 < time2 {
                -1
            } else {
                0
            }
        } else if day2 < day1 {
            1
        } else {
            -1
        }
    }

    /// SubtractWorldTimes(day, time, day, time): the first less the second, a day
    /// borrowed when the times wrap; None (the game answers -2 and leaves its outputs) when the
    /// first is earlier (CompareWorldTimes -1; -2 goes on to subtract).
    pub fn subtract_world_times(&self, (day1, time1): (u32, u32), (day2, time2): (u32, u32)) -> Option<(u32, u32)> {
        if self.compare_world_times((day1, time1), (day2, time2)) == -1 {
            return None;
        }
        let mut day = day1.wrapping_sub(day2);
        let mut time = time1.wrapping_sub(time2);
        if self.ms_per_day <= time {
            day = day.wrapping_sub(1);
            time = time.wrapping_add(self.ms_per_day);
        }
        Some((day, time))
    }

    /// ApplyEffect's expiry: now plus the duration (the f32's bits) through the three functions
    /// above. None where AddWorldTimes refuses (the game then stores what its locals held).
    pub fn expiry_after(&self, now: (u32, u32), duration: u32) -> Option<[u32; 2]> {
        let seconds = f32::from_bits(duration);
        // The game's loops take a day off at a time: a duration of millions of days (or an
        // infinite one) never ends there. Not modelled.
        if !seconds.is_finite() || self.seconds_per_day == 0 || seconds / self.seconds_per_day as f32 > 1.0e6 {
            return None;
        }
        let span = (self.calendar_day_from_seconds(seconds), self.time_of_day_from_seconds(seconds));
        self.add_world_times(now, span).map(|(d, t)| [d, t])
    }
}

/// x87 fistp into 64 bits under the truncating control word GetTimeOfDayFromSeconds sets
/// (`or 0xc00` around the store; the game keeps the low dword).
fn fistp(x: f64) -> i64 {
    if x.is_nan() || x.abs() >= 9.2e18 {
        return i64::MIN;
    }
    x.trunc() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const KOTOR: WorldTimer = WorldTimer { ms_per_day: 120_000 * 24, seconds_per_day: 120 * 24 };

    #[test]
    fn durations_split_into_days_and_milliseconds() {
        assert_eq!(KOTOR.calendar_day_from_seconds(6.0), 0);
        assert_eq!(KOTOR.time_of_day_from_seconds(6.0), 6000);
        assert_eq!(KOTOR.calendar_day_from_seconds(2880.0 * 2.0 + 1.5), 2);
        assert_eq!(KOTOR.time_of_day_from_seconds(2880.0 * 2.0 + 1.5), 1500);
        assert_eq!(KOTOR.time_of_day_from_seconds(-1.0), 0);
        // The ms are truncated: 0.0017 s is 1 ms, not 2.
        assert_eq!(KOTOR.time_of_day_from_seconds(0.0017), 1);
        assert_eq!(KOTOR.time_of_day_from_seconds(0.0025), (0.0025f32 as f64 * 1000.0).trunc() as u32);
        assert_eq!(KOTOR.add_world_times((3, 2_879_000), (0, 6000)), Some((4, 5000)));
        assert_eq!(KOTOR.add_world_times((3, 2_880_000), (0, 6000)), None);
        assert_eq!(KOTOR.expiry_after((10, 1000), 12.0f32.to_bits()), Some([10, 13_000]));
    }

    #[test]
    fn times_compare_and_subtract_as_the_game_does() {
        assert_eq!(KOTOR.compare_world_times((3, 100), (3, 100)), 0);
        assert_eq!(KOTOR.compare_world_times((3, 101), (3, 100)), 1);
        assert_eq!(KOTOR.compare_world_times((3, 99), (3, 100)), -1);
        assert_eq!(KOTOR.compare_world_times((4, 0), (3, 2_879_999)), 1);
        assert_eq!(KOTOR.compare_world_times((2, 2_879_999), (3, 0)), -1);
        assert_eq!(KOTOR.compare_world_times((3, 2_880_000), (3, 0)), -2);
        assert_eq!(KOTOR.compare_world_times((3, 0), (0, u32::MAX)), -2);
        // Later minus earlier, with a day borrowed when the times wrap.
        assert_eq!(KOTOR.subtract_world_times((3, 100), (1, 50)), Some((2, 50)));
        assert_eq!(KOTOR.subtract_world_times((3, 50), (1, 100)), Some((1, 2_879_950)));
        assert_eq!(KOTOR.subtract_world_times((3, 50), (3, 50)), Some((0, 0)));
        assert_eq!(KOTOR.subtract_world_times((1, 100), (3, 50)), None);
        // A time of a day or more: the comparison is -2, not -1, so the subtraction goes on
        // (and a wrapped time borrows a day from 0).
        assert_eq!(KOTOR.subtract_world_times((3, 2_880_000), (3, 10)), Some((0, 2_879_990)));
        assert_eq!(KOTOR.subtract_world_times((3, 10), (3, 2_880_000)), Some((u32::MAX, 10)));
    }

    #[test]
    fn non_finite_huge_and_zero_day_lengths_terminate_in_o1() {
        assert_eq!(KOTOR.calendar_day_from_seconds(f32::INFINITY), 0);
        assert_eq!(KOTOR.calendar_day_from_seconds(f32::NEG_INFINITY), 0);
        assert_eq!(KOTOR.calendar_day_from_seconds(f32::NAN), 0);
        assert_eq!(KOTOR.calendar_day_from_seconds(1.0e30), u32::MAX);
        assert_eq!(KOTOR.time_of_day_from_seconds(f32::INFINITY), 0);
        assert_eq!(KOTOR.time_of_day_from_seconds(f32::NEG_INFINITY), 0);
        assert_eq!(KOTOR.time_of_day_from_seconds(f32::NAN), 0);
        assert_eq!(KOTOR.time_of_day_from_seconds(1.0e30), 0);
        let zero = WorldTimer { ms_per_day: 0, seconds_per_day: 0 };
        assert_eq!(zero.calendar_day_from_seconds(10.0), 0);
        assert_eq!(zero.time_of_day_from_seconds(10.0), 0);
    }
}
