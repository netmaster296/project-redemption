//! Every step is the game's: the 64-bit divides are `__aulldiv` / `__aullrem` on the unsigned
//! snapshot (low dword kept), the rate's multiply is `__allmul` with the rate sign-extended, the
//! fixed rate's divides are `idiv`, the comparisons are unsigned, and the float functions are the
//! x87 at the game's control word (0x027f: 53-bit precision, round to nearest) with the compare
//! against the day's seconds loaded exactly (`fild qword` of the zero-extended dword) and the
//! `fistp` under a truncating control word (`or 0xc00`). Where the game's code divides by zero or
//! loops forever, the standalone flow answers `Fault` instead (the runtime declines those inputs; the game would
//! raise STATUS_INTEGER_DIVIDE_BY_ZERO or never return).
//!
//! The order of each function's writes is the game's; where a function writes through pointers
//! the caller passes, the standalone flow answers the values (distinct pointers: a call with two
//! out-pointers aliased is not modelled).

/// The struct's size (CServerExoAppInternal's three timers and the client's are this size).
pub const SIZE: usize = 0x44;

/// Where the game's code stops: a divide by zero (STATUS_INTEGER_DIVIDE_BY_ZERO) or a loop that
/// never ends (the float loops of a day of 0 seconds or a count that stops moving; GetWorldTime
/// paused with a day of 0 ms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    DivideByZero,
    NeverReturns,
}

/// CExoTimers::GetHighResolutionTimer: the microseconds the
/// constructor and SetSnapshotTime read.
pub trait HighResolution {
    fn now(&mut self) -> u64;
}

impl HighResolution for u64 {
    fn now(&mut self) -> u64 {
        *self
    }
}

/// CWorldTimer's fields at their offsets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CWorldTimer {
    /// : SetFixedSnapshotRate's flag (non-zero: a frame per snapshot).
    pub fixed_rate: u32,
    /// : its frames per second (an `idiv` divisor).
    pub fixed_fps: u32,
    /// : the rate in percent (100; the multiply sign-extends it).
    pub scale: u32,
    pub snapshot: u64,
    pub previous_snapshot: u64,
    /// : the high-resolution timer at the last snapshot.
    pub last_timer: u64,
    pub paused: u32,
    pub paused_day: u32,
    pub paused_time: u32,
    pub start_day: u32,
    pub start_time: u32,
    pub minutes_per_hour: u8,
    pub padding: [u8; 3],
    pub day_ms: u32,
    pub day_seconds: u32,
}

/// The parts ConvertFromTimeOfDay splits a time of day into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeOfDay {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

fn word(b: &[u8; SIZE], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn quad(b: &[u8; SIZE], at: usize) -> u64 {
    word(b, at) as u64 | (word(b, at + 4) as u64) << 32
}

impl CWorldTimer {
    /// The struct from its 0x44 bytes in memory.
    pub fn from_bytes(b: &[u8; SIZE]) -> CWorldTimer {
        CWorldTimer {
            fixed_rate: word(b, 0),
            fixed_fps: word(b, 4),
            scale: word(b, 8),
            snapshot: quad(b, 0xc),
            previous_snapshot: quad(b, 0x14),
            last_timer: quad(b, 0x1c),
            paused: word(b, 0x24),
            paused_day: word(b, 0x28),
            paused_time: word(b, 0x2c),
            start_day: word(b, 0x30),
            start_time: word(b, 0x34),
            minutes_per_hour: b[0x38],
            padding: [b[0x39], b[0x3a], b[0x3b]],
            day_ms: word(b, 0x3c),
            day_seconds: word(b, 0x40),
        }
    }

    /// Its 0x44 bytes as the game lays them out.
    pub fn to_bytes(&self) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(0, &self.fixed_rate.to_le_bytes());
        put(4, &self.fixed_fps.to_le_bytes());
        put(8, &self.scale.to_le_bytes());
        put(0xc, &self.snapshot.to_le_bytes());
        put(0x14, &self.previous_snapshot.to_le_bytes());
        put(0x1c, &self.last_timer.to_le_bytes());
        put(0x24, &self.paused.to_le_bytes());
        put(0x28, &self.paused_day.to_le_bytes());
        put(0x2c, &self.paused_time.to_le_bytes());
        put(0x30, &self.start_day.to_le_bytes());
        put(0x34, &self.start_time.to_le_bytes());
        put(0x38, &[self.minutes_per_hour]);
        put(0x39, &self.padding);
        put(0x3c, &self.day_ms.to_le_bytes());
        put(0x40, &self.day_seconds.to_le_bytes());
        b
    }

    pub fn construct<H: HighResolution + ?Sized>(&mut self, timer: &mut H) {
        self.fixed_rate = 0;
        self.set_minutes_per_hour(5);
        self.scale = 100;
        self.snapshot = timer.now();
        self.last_timer = timer.now();
        self.previous_snapshot = self.snapshot;
        // A day of 7,200,000 ms: neither the snapshot (flag 0) nor the divide can fail.
        let _ = self.set_calendar(0x53c, 6, 1, 0x17, 0x3b, 0x38, 0, 0, timer);
        self.paused = 0;
    }

    pub fn set_minutes_per_hour(&mut self, minutes: u8) {
        self.minutes_per_hour = minutes;
        if minutes == 0 {
            self.minutes_per_hour = 5;
        }
        let m = self.minutes_per_hour as u32;
        self.day_seconds = m.wrapping_mul(0x3c).wrapping_mul(0x18);
        self.day_ms = m.wrapping_mul(0x3c).wrapping_mul(0x3e8).wrapping_mul(0x18);
    }

    /// SetSnapshotTime: the previous snapshot = the snapshot; then, without a
    /// fixed rate, the timer's microseconds since times the rate (`__allmul`, the rate
    /// sign-extended) over 100 (`__aulldiv`) added, and = the timer; with one
    /// `1000000 / fps` (`idiv`) times the rate (`imul`) over 100 (`idiv`), sign-extended, added.
    /// An fps of 0 divides by zero (after the previous snapshot is written).
    pub fn set_snapshot_time<H: HighResolution + ?Sized>(&mut self, timer: &mut H) -> Result<(), Fault> {
        self.previous_snapshot = self.snapshot;
        if self.fixed_rate == 0 {
            let now = timer.now();
            let product = now.wrapping_sub(self.last_timer).wrapping_mul(self.scale as i32 as i64 as u64);
            self.snapshot = self.snapshot.wrapping_add(product / 100);
            self.last_timer = now;
        } else {
            let fps = self.fixed_fps as i32;
            if fps == 0 {
                return Err(Fault::DivideByZero);
            }
            let frame = (1_000_000i32 / fps).wrapping_mul(self.scale as i32) / 100;
            self.snapshot = self.snapshot.wrapping_add(frame as i64 as u64);
        }
        Ok(())
    }

    /// CWorldTimer::GetSnapshotTime.
    pub fn snapshot_time(&self) -> u64 {
        self.snapshot
    }

    /// CWorldTimer::GetSnapshotTimeDifference: 0 while is non-zero, else
    /// the snapshot less the previous one.
    pub fn snapshot_time_difference(&self) -> u64 {
        if self.paused != 0 { 0 } else { self.snapshot.wrapping_sub(self.previous_snapshot) }
    }

    pub fn calendar_day(year: u32, month: u32, day: u32) -> u32 {
        let mut d = if year <= 0x7d00 { year.wrapping_mul(0x150) } else { 0x6_dec0 };
        if (1..=12).contains(&month) {
            d = month.wrapping_sub(1).wrapping_mul(0x1c).wrapping_add(d);
        } else {
            d = d.wrapping_add(0x8c);
        }
        if (1..=0x1c).contains(&day) {
            d = d.wrapping_add(day).wrapping_sub(1);
        }
        d
    }

    pub fn time_of_day(&self, hour: u32, minute: u32, second: u32, ms: u32) -> u32 {
        let m = self.minutes_per_hour as u32;
        let mut t = if hour <= 0x17 { m.wrapping_mul(0x3c).wrapping_mul(0x3e8).wrapping_mul(hour) } else { m.wrapping_mul(0x3c).wrapping_mul(0x3e8).wrapping_mul(0x17) };
        t = if minute <= 0x3b { minute.wrapping_mul(0xea60).wrapping_add(t) } else { t.wrapping_add(0x36_0420) };
        t = if second <= 0x3b { second.wrapping_mul(0x3e8).wrapping_add(t) } else { t.wrapping_add(0xdac0) };
        t.wrapping_add(ms)
    }

    pub fn calendar(day: u32) -> (u32, u32, u32) {
        let dom = day % 0x1c + 1;
        let month = day / 0x1c % 0xc + 1;
        let mut year = day / 0x1c / 0xc;
        if year > 0x7fff {
            year = 0x53c;
        }
        (year, month, dom)
    }

    pub fn convert_from_time_of_day(&self, time: u32) -> Result<TimeOfDay, Fault> {
        let millisecond = time % 1000;
        let seconds = time / 1000;
        let second = seconds % 60;
        let minutes = seconds / 60;
        let m = self.minutes_per_hour as u32;
        if m == 0 {
            return Err(Fault::DivideByZero);
        }
        Ok(TimeOfDay { hour: minutes / m, minute: minutes % m, second, millisecond })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_calendar<H: HighResolution + ?Sized>(&mut self, year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: u32, snapshot_first: u32, timer: &mut H) -> Result<(), Fault> {
        let d = CWorldTimer::calendar_day(year, month, day);
        let t = self.time_of_day(hour, minute, second, ms);
        self.set_world_time(d, t, snapshot_first, timer)
    }

    pub fn set_world_time<H: HighResolution + ?Sized>(&mut self, day: u32, time: u32, snapshot_first: u32, timer: &mut H) -> Result<(), Fault> {
        if snapshot_first == 1 {
            self.set_snapshot_time(timer)?;
        }
        let ms = self.snapshot / 1000;
        let length = self.day_ms as u64;
        if length == 0 {
            return Err(Fault::DivideByZero);
        }
        let rest = (ms % length) as u32;
        let days = (ms / length) as u32;
        self.start_day = day.wrapping_sub(days);
        self.start_time = time.wrapping_sub(rest);
        Ok(())
    }

    pub fn time_difference_from_world_time(&self, day: u32, time: u32) -> Result<u32, Fault> {
        let now = self.world_time()?;
        Ok(self.subtract_world_times(now, (day, time)).map_or(0, |(_, t)| t))
    }

    pub fn world_time(&self) -> Result<(u32, u32), Fault> {
        let length = self.day_ms;
        let (mut day, mut time) = if self.paused == 1 {
            (self.paused_day, self.paused_time)
        } else {
            if length == 0 {
                return Err(Fault::DivideByZero);
            }
            let ms = self.snapshot / 1000;
            (((ms / length as u64) as u32).wrapping_add(self.start_day), ((ms % length as u64) as u32).wrapping_add(self.start_time))
        };
        if length == 0 {
            // `time > !0` never holds; `time >= 0` always does.
            return Err(Fault::NeverReturns);
        }
        // Each pass of the first loop takes 2^32 - length off (the add wraps): it runs while the
        // time is at least that.
        let back = (1u64 << 32) - length as u64;
        let passes = time as u64 / back;
        time = (time as u64 - passes * back) as u32;
        day = day.wrapping_sub(passes as u32);
        day = day.wrapping_add(time / length);
        time %= length;
        Ok((day, time))
    }

    pub fn reset_timer(&mut self, from: &CWorldTimer) {
        self.fixed_rate = from.fixed_rate;
        self.fixed_fps = from.fixed_fps;
        self.snapshot = from.snapshot;
        self.previous_snapshot = from.previous_snapshot;
        self.paused = from.paused;
        self.paused_day = from.paused_day;
        self.paused_time = from.paused_time;
        self.start_day = from.start_day;
        self.start_time = from.start_time;
        self.minutes_per_hour = from.minutes_per_hour;
        self.day_ms = from.day_ms;
        self.day_seconds = from.day_seconds;
        self.scale = 100;
    }

    pub fn add_world_times(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        if a.1 >= self.day_ms || b.1 >= self.day_ms {
            return None;
        }
        let (mut day, mut time) = (a.0.wrapping_add(b.0), a.1.wrapping_add(b.1));
        if time >= self.day_ms {
            day = day.wrapping_add(1);
            time = time.wrapping_sub(self.day_ms);
        }
        Some((day, time))
    }

    pub fn subtract_world_times(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        if self.compare_world_times(a, b) == -1 {
            return None;
        }
        let (mut day, mut time) = (a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1));
        if time >= self.day_ms {
            day = day.wrapping_sub(1);
            time = time.wrapping_add(self.day_ms);
        }
        Some((day, time))
    }

    pub fn compare_world_times(&self, a: (u32, u32), b: (u32, u32)) -> i32 {
        if a.1 >= self.day_ms || b.1 >= self.day_ms {
            return -2;
        }
        if a.0 == b.0 {
            if a.1 > b.1 {
                1
            } else if a.1 < b.1 {
                -1
            } else {
                0
            }
        } else if a.0 > b.0 {
            1
        } else {
            -1
        }
    }

    pub fn pause(&mut self) -> Result<(), Fault> {
        if self.paused == 0 {
            let (day, time) = self.world_time()?;
            self.paused_day = day;
            self.paused_time = time;
            self.paused = 1;
        }
        Ok(())
    }

    pub fn unpause(&mut self) -> Result<(), Fault> {
        if self.paused == 1 {
            self.set_world_time(self.paused_day, self.paused_time, 0, &mut 0u64)?;
            self.paused = 0;
        }
        Ok(())
    }

    /// : GetWorldTime's time of day.
    pub fn world_time_of_day(&self) -> Result<u32, Fault> {
        Ok(self.world_time()?.1)
    }

    pub fn now(&self) -> Result<TimeOfDay, Fault> {
        self.convert_from_time_of_day(self.world_time_of_day()?)
    }

    pub fn set_fixed_snapshot_rate(&mut self, fixed: u32, fps: u32) {
        self.snapshot = 0;
        self.previous_snapshot = 0;
        self.fixed_rate = fixed;
        self.fixed_fps = fps;
    }

    pub fn set_rate(&mut self, rate: f32) {
        self.scale = ftol_sse2(rate as f64 * 100.0);
    }

    /// where the CRT found no SSE2: `float-to-int`, the low
    /// dword of the 64-bit truncation.
    pub fn set_rate_x87(&mut self, rate: f32) {
        self.scale = ftol_x87(rate as f64 * 100.0);
    }

    pub fn calendar_day_from_seconds(&self, seconds: f32) -> Option<u32> {
        let day = self.day_seconds as f64;
        // `jp` past the early 0: the seconds are a day or more, or not a number.
        if !(seconds as f64 >= day || seconds.is_nan()) {
            return Some(0);
        }
        let (count, _) = take_days(seconds, day)?;
        Some(count)
    }

    pub fn time_of_day_from_seconds(&self, seconds: f32) -> Option<u32> {
        if !(seconds as f64 >= 0.0 || seconds.is_nan()) {
            return Some(0);
        }
        let day = self.day_seconds as f64;
        if !(seconds as f64 >= day || seconds.is_nan()) {
            return Some(fistp_chop(seconds as f64 * 1000.0));
        }
        let (_, left) = take_days(seconds, day)?;
        Some(fistp_chop(left as f64 * 1000.0))
    }

    pub fn set_time(&mut self, hour: i32, minute: i32, second: i32, ms: i32) -> Result<(), Fault> {
        if hour < 0 || minute < 0 || second < 0 || ms < 0 {
            return Ok(());
        }
        let (mut hour, mut minute, mut second, mut ms) = (hour as u32, minute as u32, second as u32, ms as u32);
        second = (ms / 1000).wrapping_add(second);
        ms = ((ms as i32) % 1000) as u32;
        minute = (second / 60).wrapping_add(minute);
        second = ((second as i32) % 60) as u32;
        hour = (minute / 60).wrapping_add(hour);
        minute = ((minute as i32) % 60) as u32;
        let mut days = hour / 24;
        hour = ((hour as i32) % 24) as u32;
        let (now_day, now_time) = self.world_time()?;
        let (mut year, mut month, mut dom) = CWorldTimer::calendar(now_day);
        if days == 0 {
            let t = self.time_of_day(hour, minute, second, ms);
            if self.compare_world_times((now_day, now_time), (now_day, t)) == 1 {
                days = 1;
            }
        }
        if days != 0 {
            dom = dom.wrapping_add(days);
            month = (dom / 0x1d).wrapping_add(month);
            dom %= 0x1d;
            year = (month / 0xd).wrapping_add(year);
            month %= 0xd;
            if year > 0x7d00 {
                return Ok(());
            }
        }
        let t = self.time_of_day(hour, minute, second, ms);
        let d = CWorldTimer::calendar_day(year, month, dom);
        self.set_world_time(d, t, 0, &mut 0u64)
    }
}

/// The days loop GetCalendarDayFromSeconds and GetTimeOfDayFromSeconds share: while the float
/// is not below a day's seconds (`fild` exact; a NaN leaves at once), a day off (`fsubr` in 53
/// bits, `fstp dword`), counted. None where a pass leaves the float as it was (the game spins).
fn take_days(seconds: f32, day: f64) -> Option<(u32, f32)> {
    let (mut count, mut left) = (0u32, seconds);
    while left as f64 >= day {
        let next = (left as f64 - day) as f32;
        if next.to_bits() == left.to_bits() {
            return None;
        }
        left = next;
        count = count.wrapping_add(1);
    }
    Some((count, left))
}

/// `fistp qword` under a truncating control word, the low dword kept: the integer indefinite
/// for a NaN or anything out of the 64-bit range.
pub fn fistp_chop(x: f64) -> u32 {
    if x.is_nan() || x >= 9_223_372_036_854_775_808.0 || x < -9_223_372_036_854_775_808.0 {
        return 0;
    }
    x.trunc() as i64 as u32
}

/// `cvttsd2si`: truncated to an int, 0x80000000 for a NaN or anything out of its range.
pub fn ftol_sse2(x: f64) -> u32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x <= -2_147_483_649.0 {
        return 0x8000_0000;
    }
    x.trunc() as i32 as u32
}

/// The CRT's x87 `float-to-int`: truncated to 64 bits (the low dword answered), the integer
/// indefinite out of range.
pub fn ftol_x87(x: f64) -> u32 {
    fistp_chop(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A timer as the constructor leaves it at a high-resolution reading of 0 (two minutes an
    /// hour set afterwards, as every module's IFO has).
    fn timer() -> CWorldTimer {
        let mut t = CWorldTimer::default();
        t.construct(&mut 0u64);
        t.set_minutes_per_hour(2);
        t
    }

    #[test]
    fn the_layout_round_trips_every_byte() {
        let bytes: [u8; SIZE] = std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11));
        let t = CWorldTimer::from_bytes(&bytes);
        assert_eq!(t.to_bytes(), bytes);
        assert_eq!(t.scale, u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]));
        assert_eq!(t.snapshot.to_le_bytes(), bytes[0xc..0x14]);
        assert_eq!(t.minutes_per_hour, bytes[0x38]);
        assert_eq!(t.day_seconds.to_le_bytes(), bytes[0x40..0x44]);
    }

    /// The constructor's writes on a dirty block: the fps (+4), the paused day and time and the
    /// padding are left; 1340-06-01 23:59:56 at 5 minutes an hour from a reading of 0 makes the
    /// start day 1340 * 336 + 5 * 28 = 450,380 and the time 23 * 300,000 + 59 * 60,000 + 56,000.
    #[test]
    fn the_constructor_writes_expected_values() {
        let mut t = CWorldTimer::from_bytes(&[0xcd; SIZE]);
        t.construct(&mut 0u64);
        assert_eq!((t.fixed_rate, t.fixed_fps, t.scale), (0, 0xcdcd_cdcd, 100));
        assert_eq!((t.snapshot, t.previous_snapshot, t.last_timer), (0, 0, 0));
        assert_eq!((t.paused, t.paused_day, t.paused_time), (0, 0xcdcd_cdcd, 0xcdcd_cdcd));
        assert_eq!((t.minutes_per_hour, t.padding), (5, [0xcd; 3]));
        assert_eq!((t.day_seconds, t.day_ms), (5 * 1440, 5 * 1_440_000));
        assert_eq!((t.start_day, t.start_time), (450_380, 23 * 300_000 + 59 * 60_000 + 56_000));
        // A reading of 7,300,000,123 us: 7,300,000 ms is one day and 100,000 ms of 7,200,000.
        let mut t = CWorldTimer::default();
        t.construct(&mut 7_300_000_123u64);
        assert_eq!(t.start_day, 450_380 - 1);
        assert_eq!(t.start_time, (23 * 300_000 + 59 * 60_000 + 56_000) - 100_000);
        // "23:59:56" of five-minute hours is 10,496,000 ms, past a 7,200,000 ms day: GetWorldTime
        // answers the next day's 3,296,000.
        assert_eq!(t.world_time(), Ok((450_381, 3_296_000)));
    }

    #[test]
    fn minutes_per_hour_zero_means_five() {
        let mut t = CWorldTimer::default();
        t.set_minutes_per_hour(0);
        assert_eq!((t.minutes_per_hour, t.day_seconds, t.day_ms), (5, 7200, 7_200_000));
        t.set_minutes_per_hour(255);
        assert_eq!((t.day_seconds, t.day_ms), (255 * 1440, 255 * 1_440_000));
    }

    /// SetSnapshotTime: 1,000 us at a rate of 150 is 1,500; a negative rate is sign-extended into
    /// the 64-bit multiply and the unsigned divide sees the wrapped product.
    #[test]
    fn the_snapshot_moves_by_the_rate() {
        let mut t = CWorldTimer { scale: 150, snapshot: 10, last_timer: 5_000, ..CWorldTimer::default() };
        t.set_snapshot_time(&mut 6_000u64).unwrap();
        assert_eq!((t.previous_snapshot, t.snapshot, t.last_timer), (10, 1_510, 6_000));
        let mut t = CWorldTimer { scale: (-100i32) as u32, last_timer: 0, ..CWorldTimer::default() };
        t.set_snapshot_time(&mut 1u64).unwrap();
        // 1 * 0xffff_ffff_ffff_ff9c = 0xffff_ffff_ffff_ff9c, / 100 unsigned.
        assert_eq!(t.snapshot, 0xffff_ffff_ffff_ff9c / 100);
        // A fixed rate: 1000000 / 30 = 33,333 (idiv), * 100 / 100; 60 fps at -50%: -8,333 sign-extended.
        let mut t = CWorldTimer { fixed_rate: 1, fixed_fps: 30, scale: 100, snapshot: 7, ..CWorldTimer::default() };
        t.set_snapshot_time(&mut 0u64).unwrap();
        assert_eq!(t.snapshot, 7 + 33_333);
        let mut t = CWorldTimer { fixed_rate: 1, fixed_fps: 60, scale: (-50i32) as u32, snapshot: 10_000, ..CWorldTimer::default() };
        t.set_snapshot_time(&mut 0u64).unwrap();
        assert_eq!(t.snapshot, 10_000 - 8_333);
        // fps -1: 1000000 / -1 = -1000000 (no overflow).
        let mut t = CWorldTimer { fixed_rate: 1, fixed_fps: u32::MAX, scale: 100, snapshot: 2_000_000, ..CWorldTimer::default() };
        t.set_snapshot_time(&mut 0u64).unwrap();
        assert_eq!(t.snapshot, 1_000_000);
        let mut t = CWorldTimer { fixed_rate: 1, fixed_fps: 0, snapshot: 3, ..CWorldTimer::default() };
        assert_eq!(t.set_snapshot_time(&mut 0u64), Err(Fault::DivideByZero));
        assert_eq!(t.previous_snapshot, 3, "written before the divide");
    }

    #[test]
    fn the_snapshot_difference_is_zero_while_paused_at_any_non_zero() {
        let t = CWorldTimer { snapshot: 50, previous_snapshot: 70, ..CWorldTimer::default() };
        assert_eq!(t.snapshot_time_difference(), 50u64.wrapping_sub(70));
        assert_eq!(CWorldTimer { paused: 2, ..t }.snapshot_time_difference(), 0);
    }

    /// clamps: a year past 32000 is 1340's day, month 0 or 13 is June's offset
    /// day 0 or 29 adds nothing.
    #[test]
    fn calendar_days_and_their_clamps() {
        assert_eq!(CWorldTimer::calendar_day(1372, 6, 1), 1372 * 336 + 140);
        assert_eq!(CWorldTimer::calendar_day(32000, 12, 28), 32000 * 336 + 11 * 28 + 27);
        assert_eq!(CWorldTimer::calendar_day(32001, 1, 1), 450_240);
        assert_eq!(CWorldTimer::calendar_day(0, 0, 0), 140);
        assert_eq!(CWorldTimer::calendar_day(1, 13, 29), 336 + 140);
        assert_eq!(CWorldTimer::calendar(1372 * 336 + 140), (1372, 6, 1));
        // A year above 0x7fff reads 1340: 32768 * 336 is day 11,010,048.
        assert_eq!(CWorldTimer::calendar(32768 * 336 + 30), (1340, 2, 3));
        assert_eq!(CWorldTimer::calendar(u32::MAX), (1340, u32::MAX / 28 % 12 + 1, u32::MAX % 28 + 1));
    }

    /// clamps: hour 24 is 23 hours, minute 60 is 59 minutes, second 60 only 56
    /// seconds, the ms added whatever it is.
    #[test]
    fn times_of_day_and_their_clamps() {
        let t = timer();
        assert_eq!(t.time_of_day(13, 1, 30, 250), 13 * 120_000 + 60_000 + 30_000 + 250);
        assert_eq!(t.time_of_day(24, 60, 60, 0), 23 * 120_000 + 3_540_000 + 56_000);
        assert_eq!(t.time_of_day(0, 0, 0, u32::MAX), u32::MAX);
        let parts = t.convert_from_time_of_day(13 * 120_000 + 60_000 + 30_000 + 250).unwrap();
        assert_eq!(parts, TimeOfDay { hour: 13, minute: 1, second: 30, millisecond: 250 });
        assert_eq!(CWorldTimer { minutes_per_hour: 0, ..t }.convert_from_time_of_day(5), Err(Fault::DivideByZero));
    }

    /// GetWorldTime: the snapshot's ms past the start; paused, the paused fields; a "negative"
    /// time (the start's subtraction wrapped) takes a day back; a time of a day or more moves on.
    #[test]
    fn the_world_time_and_its_loops() {
        let t = CWorldTimer { snapshot: 7_250_999, start_day: 1, start_time: 70, day_ms: 100, ..CWorldTimer::default() };
        // 7,250 ms: 72 days and 50; plus the start: day 73, 120 ms -> day 74, 20.
        assert_eq!(t.world_time(), Ok((74, 20)));
        let t = CWorldTimer { snapshot: 0, start_day: 10, start_time: (-30i32) as u32, day_ms: 100, ..CWorldTimer::default() };
        assert_eq!(t.world_time(), Ok((9, 70)));
        let t = CWorldTimer { paused: 1, paused_day: 5, paused_time: 250, day_ms: 100, ..CWorldTimer::default() };
        assert_eq!(t.world_time(), Ok((7, 50)), "the paused time is brought into a day too");
        assert_eq!(CWorldTimer { day_ms: 0, ..t }.world_time(), Err(Fault::NeverReturns));
        assert_eq!(CWorldTimer { paused: 0, day_ms: 0, ..t }.world_time(), Err(Fault::DivideByZero));
        // A day length near 2^32: each pass of the first loop takes 2^32 - length (16) off.
        let t = CWorldTimer { paused: 1, paused_day: 100, paused_time: 40, day_ms: 0xffff_fff0, ..CWorldTimer::default() };
        assert_eq!(t.world_time(), Ok((98, 8)));
    }

    #[test]
    fn compare_add_and_subtract() {
        let t = CWorldTimer { day_ms: 100, ..CWorldTimer::default() };
        assert_eq!(t.compare_world_times((2, 5), (2, 6)), -1);
        assert_eq!(t.compare_world_times((3, 0), (2, 99)), 1);
        assert_eq!(t.compare_world_times((2, 5), (2, 5)), 0);
        assert_eq!(t.compare_world_times((2, 100), (2, 5)), -2);
        assert_eq!(t.add_world_times((1, 60), (0, 50)), Some((2, 10)));
        assert_eq!(t.add_world_times((1, 60), (0, 100)), None);
        assert_eq!(t.subtract_world_times((1, 5), (0, 50)), Some((0, 55)));
        assert_eq!(t.subtract_world_times((1, 5), (1, 6)), None);
        // CompareWorldTimes' -2 isn't a refusal: (1, 150) - (0, 20) is computed, and its 130 ms,
        // a day or more, borrows a day it didn't need: (0, 230).
        assert_eq!(t.subtract_world_times((1, 150), (0, 20)), Some((0, 230)));
        let t = CWorldTimer { snapshot: 200_000, start_day: 3, day_ms: 100, ..CWorldTimer::default() };
        // Now is (5, 0): five days of 100 ms past the start... minus (4, 30) is (0, 70).
        assert_eq!(t.time_difference_from_world_time(4, 30), Ok(70));
        assert_eq!(t.time_difference_from_world_time(6, 0), Ok(0));
    }

    /// Pause keeps the time; unpause carries on from it whatever the snapshot did meanwhile.
    #[test]
    fn pause_and_unpause() {
        let mut t = CWorldTimer { snapshot: 1_000_000, start_day: 4, start_time: 10, day_ms: 100_000, ..CWorldTimer::default() };
        t.pause().unwrap();
        assert_eq!((t.paused, t.paused_day, t.paused_time), (1, 4, 1_010));
        t.snapshot = 9_000_000;
        assert_eq!(t.world_time(), Ok((4, 1_010)));
        t.unpause().unwrap();
        assert_eq!(t.paused, 0);
        assert_eq!(t.world_time(), Ok((4, 1_010)));
        // A non-zero, non-one neither pauses nor unpauses (and GetWorldTime runs on).
        let mut t = CWorldTimer { paused: 2, day_ms: 100, paused_day: 9, ..CWorldTimer::default() };
        t.pause().unwrap();
        t.unpause().unwrap();
        assert_eq!((t.paused, t.paused_day), (2, 9));
    }

    #[test]
    fn reset_copies_all_but_the_reading_and_sets_the_rate() {
        let from = CWorldTimer::from_bytes(&std::array::from_fn(|i| i as u8 + 1));
        let mut t = CWorldTimer::from_bytes(&[0xee; SIZE]);
        t.reset_timer(&from);
        let mut want = from;
        want.scale = 100;
        want.last_timer = u64::from_le_bytes([0xee; 8]);
        want.padding = [0xee; 3];
        assert_eq!(t, want);
    }

    #[test]
    fn the_fixed_rate_resets_the_snapshots() {
        let mut t = CWorldTimer { snapshot: 5, previous_snapshot: 6, last_timer: 7, ..CWorldTimer::default() };
        t.set_fixed_snapshot_rate(1, 30);
        assert_eq!((t.snapshot, t.previous_snapshot, t.last_timer, t.fixed_rate, t.fixed_fps), (0, 0, 7, 1, 30));
    }

    #[test]
    fn the_rate_from_a_float() {
        let mut t = CWorldTimer::default();
        t.set_rate(1.5);
        assert_eq!(t.scale, 150);
        t.set_rate(0.339);
        // 33.9 truncated (to nearest would be 34).
        assert_eq!(t.scale, 33);
        t.set_rate(-0.019);
        assert_eq!(t.scale, (-1i32) as u32);
        t.set_rate(3.0e7);
        assert_eq!(t.scale, 0x8000_0000);
        t.set_rate(f32::NAN);
        assert_eq!(t.scale, 0x8000_0000);
        assert_eq!(ftol_x87(3.0e9), 3_000_000_000);
        assert_eq!(ftol_x87(f64::NAN), 0);
    }

    /// The float loops: 2,880-second days. 10,000.5 s is three days and 1,360.5 s; the ms are
    /// truncated (0.0017 s is 1 ms, not 2); below a day the seconds are used as they are.
    #[test]
    fn days_and_times_from_seconds() {
        let t = timer();
        assert_eq!(t.calendar_day_from_seconds(10_000.5), Some(3));
        assert_eq!(t.time_of_day_from_seconds(10_000.5), Some(1_360_500));
        assert_eq!(t.calendar_day_from_seconds(2_879.9), Some(0));
        assert_eq!(t.calendar_day_from_seconds(2_880.0), Some(1));
        assert_eq!(t.time_of_day_from_seconds(2_880.0), Some(0));
        assert_eq!(t.time_of_day_from_seconds(0.0017), Some(1));
        assert_eq!(t.time_of_day_from_seconds(-1.0), Some(0));
        assert_eq!(t.time_of_day_from_seconds(-0.0), Some(0));
        assert_eq!(t.calendar_day_from_seconds(-5.0), Some(0));
        assert_eq!(t.calendar_day_from_seconds(f32::NAN), Some(0));
        assert_eq!(t.time_of_day_from_seconds(f32::NAN), Some(0));
        assert_eq!(t.calendar_day_from_seconds(f32::INFINITY), None);
        assert_eq!(t.calendar_day_from_seconds(1.0e30), None);
        let zero = CWorldTimer { day_seconds: 0, ..t };
        assert_eq!(zero.calendar_day_from_seconds(0.0), None);
        assert_eq!(zero.calendar_day_from_seconds(-1.0), Some(0));
        // A day's seconds past f32's precision compare exactly: 16,777,217 is above 2^24 as a
        // float (16,777,216.0), so 16,777,216.0 is less than a day.
        let big = CWorldTimer { day_seconds: 16_777_217, ..t };
        assert_eq!(big.calendar_day_from_seconds(16_777_216.0), Some(0));
    }

    /// tsl-rules' copy of the expiry arithmetic (rules/src/world_timer.rs, which ApplyEffect's lift
    /// uses) answers as this lift over durations up to a million days and every module's day:
    /// the two float loops, add, compare and subtract.
    #[test]
    fn tsl_rules_copy_agrees() {
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..200_000 {
            let r = next();
            let m = (r % 255 + 1) as u8;
            let mut t = CWorldTimer::default();
            t.set_minutes_per_hour(m);
            let rules = tsl_rules::world_timer::WorldTimer { ms_per_day: t.day_ms, seconds_per_day: t.day_seconds };
            let seconds = match (r >> 8) % 4 {
                0 => ((r >> 16) % 1_000_000) as f32 / 1000.0,
                1 => ((r >> 16) % 100_000) as f32 + 0.25,
                2 => t.day_seconds as f32 * ((r >> 16) % 1000) as f32,
                _ => -(((r >> 16) % 1000) as f32),
            };
            assert_eq!(Some(rules.calendar_day_from_seconds(seconds)), t.calendar_day_from_seconds(seconds), "{seconds} at {m}");
            assert_eq!(Some(rules.time_of_day_from_seconds(seconds)), t.time_of_day_from_seconds(seconds), "{seconds} at {m}");
            let (a, b) = (((r >> 20) as u32 % 10, (r >> 30) as u32 % (t.day_ms + 2)), ((r >> 40) as u32 % 10, (r >> 44) as u32 % (t.day_ms + 2)));
            assert_eq!(rules.add_world_times(a, b), t.add_world_times(a, b));
            assert_eq!(rules.compare_world_times(a, b), t.compare_world_times(a, b));
            assert_eq!(rules.subtract_world_times(a, b), t.subtract_world_times(a, b));
        }
    }

    /// SetTime: 25 hours is a day and an hour; a time earlier than now's today is tomorrow; the
    /// 28th plus a day is day 0 of the next month (the rollover is at 29), which
    /// treats as no day at all.
    #[test]
    fn set_time_carries_and_rolls_over() {
        let mut t = timer();
        let now_day = CWorldTimer::calendar_day(1372, 6, 10);
        t.set_world_time(now_day, t.time_of_day(12, 0, 0, 0), 0, &mut 0u64).unwrap();
        // 13:00 today is later than now: today.
        t.set_time(13, 0, 0, 0).unwrap();
        assert_eq!(t.world_time(), Ok((now_day, 13 * 120_000)));
        // 11:00 is earlier than now (13:00): tomorrow.
        t.set_time(11, 0, 0, 0).unwrap();
        assert_eq!(t.world_time(), Ok((now_day + 1, 11 * 120_000)));
        // 25:00 is a day on and 01:00 (no comparison with now then).
        t.set_time(25, 0, 0, 0).unwrap();
        assert_eq!(t.world_time(), Ok((now_day + 2, 120_000)));
        // From the 28th: a day on is the 29th, rolled to day 0 of month 7: month 7's day 0
        // (nothing added for day 0).
        let day28 = CWorldTimer::calendar_day(1372, 6, 28);
        t.set_world_time(day28, t.time_of_day(12, 0, 0, 0), 0, &mut 0u64).unwrap();
        t.set_time(11, 0, 0, 0).unwrap();
        assert_eq!(t.world_time(), Ok((CWorldTimer::calendar_day(1372, 7, 0), 11 * 120_000)));
        assert_eq!(CWorldTimer::calendar_day(1372, 7, 0), 1372 * 336 + 6 * 28);
        // Negative parts refuse; a carry of seconds into minutes and hours.
        let before = t;
        t.set_time(-1, 0, 0, 0).unwrap();
        assert_eq!(t, before);
        t.set_time(0, 59, 59, 1_500).unwrap();
        assert_eq!(t.world_time().unwrap().1, t.time_of_day(1, 0, 0, 500));
    }
}
