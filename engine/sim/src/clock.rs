//! The world clock: CWorldTimer. Game time is a calendar day and a time
//! of day in milliseconds; a day is 24 hours of the module's minutes per hour (Mod_MinPerHour
//! 2 in every KOTOR II module), so 2,880,000 ms. The timer counts real microseconds since it
//! started (the snapshot, scaled by its rate) and keeps the day and time it started at as
//! offsets; GetWorldTime adds them up.
//!
//! Calendar days count 28-day months and 12-month years: day = year * 336 + (month - 1) * 28 +
//! (day - 1). A time of day counts hours of `minutes_per_hour` real minutes: time = hour *
//! mph * 60000 + minute * 60000 + second * 1000 + ms.
//!
//! The server has three timers (the world's, the time stop's and the pause's, all reset from
//! the world's when a module loads); events and heartbeats run on the world's.

use tsl_world::gff::{Reader, Reads};

/// CWorldTimer's fields (offsets in the game's struct).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldTimer {
    /// : a fixed snapshot rate (SetFixedSnapshotRate) instead of real time; its
    /// frames per second.
    pub fixed_rate: u32,
    pub fixed_fps: u32,
    /// : the rate in percent (100).
    pub scale: u32,
    pub snapshot: u64,
    pub previous_snapshot: u64,
    pub paused: u32,
    pub paused_day: u32,
    pub paused_time: u32,
    pub start_day: u32,
    pub start_time: u32,
    pub minutes_per_hour: u8,
    pub day_ms: u32,
    pub day_seconds: u32,
}

impl Default for WorldTimer {
    /// The constructor (CWorldTimer::CWorldTimer, the standalone flow's `construct` on a zeroed
    /// block at a high-resolution reading of 0): 5 minutes per hour, rate 100, set to year 1340
    /// month 6, day 1, 23:59:56.
    fn default() -> WorldTimer {
        let mut t = tsl_events::timer::CWorldTimer::default();
        t.construct(&mut 0u64);
        WorldTimer::from_world_timer(&t)
    }
}

/// Months of a year and days of a month.
pub const MONTHS: u32 = 12;
pub const MONTH_DAYS: u32 = 28;
/// The parts of a time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeOfDay {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

impl WorldTimer {
    /// The standalone CWorldTimer with these fields.
    pub fn world_timer(&self) -> tsl_events::timer::CWorldTimer {
        tsl_events::timer::CWorldTimer {
            fixed_rate: self.fixed_rate,
            fixed_fps: self.fixed_fps,
            scale: self.scale,
            snapshot: self.snapshot,
            previous_snapshot: self.previous_snapshot,
            last_timer: 0,
            paused: self.paused,
            paused_day: self.paused_day,
            paused_time: self.paused_time,
            start_day: self.start_day,
            start_time: self.start_time,
            minutes_per_hour: self.minutes_per_hour,
            padding: [0; 3],
            day_ms: self.day_ms,
            day_seconds: self.day_seconds,
        }
    }

    /// The fields of a standalone CWorldTimer.
    pub fn from_world_timer(t: &tsl_events::timer::CWorldTimer) -> WorldTimer {
        WorldTimer {
            fixed_rate: t.fixed_rate,
            fixed_fps: t.fixed_fps,
            scale: t.scale,
            snapshot: t.snapshot,
            previous_snapshot: t.previous_snapshot,
            paused: t.paused,
            paused_day: t.paused_day,
            paused_time: t.paused_time,
            start_day: t.start_day,
            start_time: t.start_time,
            minutes_per_hour: t.minutes_per_hour,
            day_ms: t.day_ms,
            day_seconds: t.day_seconds,
        }
    }

    /// Runs `f` on the lift and keeps what it wrote.
    fn with_world_timer<R>(&mut self, f: impl FnOnce(&mut tsl_events::timer::CWorldTimer) -> R) -> R {
        let mut t = self.world_timer();
        let r = f(&mut t);
        *self = WorldTimer::from_world_timer(&t);
        r
    }

    /// CWorldTimer::SetMinutesPerHour: 0 means 5.
    pub fn set_minutes_per_hour(&mut self, minutes: u8) {
        self.with_world_timer(|t| t.set_minutes_per_hour(minutes));
    }

    /// : a calendar day from a year (at most 32000, else 32000's), month (1..=12
    /// else 6's offset) and day (1..=28, else none).
    pub fn calendar_day(year: u32, month: u32, day: u32) -> u32 {
        tsl_events::timer::CWorldTimer::calendar_day(year, month, day)
    }

    /// : a calendar day as (year, month, day); a year past 0x7fff reads 1340.
    pub fn calendar(day: u32) -> (u32, u32, u32) {
        tsl_events::timer::CWorldTimer::calendar(day)
    }

    /// : a time of day from an hour (< 24, else 23:00's... as the game clamps
    /// each part to its last value), minute, second and millisecond.
    pub fn time_of_day(&self, hour: u32, minute: u32, second: u32, ms: u32) -> u32 {
        self.world_timer().time_of_day(hour, minute, second, ms)
    }

    /// CWorldTimer::ConvertFromTimeOfDay; zeros for 0 minutes an hour (where the game
    /// divides by zero).
    pub fn convert_from_time_of_day(&self, time: u32) -> TimeOfDay {
        self.world_timer().convert_from_time_of_day(time).map_or(TimeOfDay { hour: 0, minute: 0, second: 0, millisecond: 0 }, |p| TimeOfDay {
            hour: p.hour,
            minute: p.minute,
            second: p.second,
            millisecond: p.millisecond,
        })
    }

    /// : makes GetWorldTime answer (day, time) now - the offsets are what's left
    /// after the snapshot's days and time (with `snapshot_first`, SetSnapshotTime runs first:
    /// not modelled here, the snapshot stays).
    pub fn set_world_time(&mut self, day: u32, time: u32) {
        // A day of 0 ms divides by zero in the game: nothing is set here.
        let _ = self.with_world_timer(|t| t.set_world_time(day, time, 0, &mut 0u64));
    }

    /// : SetWorldTime from a calendar and a time of day.
    #[allow(clippy::too_many_arguments)]
    pub fn set_calendar(&mut self, year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: u32, _snapshot_first: bool) {
        let d = Self::calendar_day(year, month, day);
        let t = self.time_of_day(hour, minute, second, ms);
        self.set_world_time(d, t);
    }

    /// GetWorldTime: (day, time of day in ms) - the paused ones while paused, else
    /// the snapshot's milliseconds past the start - brought into [0, day length) a day at a
    /// time. None for a day length of 0 (where the game divides by zero).
    pub fn world_time(&self) -> Option<(u32, u32)> {
        self.world_timer().world_time().ok()
    }

    /// CWorldTimer::CompareWorldTimes: 1, 0 or -1 as a is after, at or before b
    /// -2 for a time of a day or more.
    pub fn compare(&self, a: (u32, u32), b: (u32, u32)) -> i32 {
        self.world_timer().compare_world_times(a, b)
    }

    /// CWorldTimer::AddWorldTimes: None (-2) for a time of a day or more.
    pub fn add(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        self.world_timer().add_world_times(a, b)
    }

    /// CWorldTimer::SubtractWorldTimes: None (-2) when b is after a
    /// (CompareWorldTimes' -2, a time of a day or more, goes on to subtract, as the game's does).
    pub fn subtract(&self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        self.world_timer().subtract_world_times(a, b)
    }

    /// Now plus (0 days, `ms`), as AddEventDeltaTime asks it (None where AddWorldTimes
    /// refuses: the event isn't queued).
    pub fn later(&self, ms: u32) -> Option<(u32, u32)> {
        self.add(self.world_time()?, (0, ms))
    }

    /// The milliseconds from `then` to now (CWorldTimer::GetTimeDifferenceFromWorldTime and
    /// the heartbeat checks' SubtractWorldTimes: 0 when `then` is after now). Only the time
    /// part: a day or more apart wraps.
    pub fn since(&self, then: (u32, u32)) -> u32 {
        self.world_time().and_then(|now| self.subtract(now, then)).map_or(0, |d| d.1)
    }

    /// CWorldTimer::PauseWorldTimer.
    pub fn pause(&mut self) {
        // Where GetWorldTime would fault the game ends; nothing is paused here.
        let _ = self.with_world_timer(|t| t.pause());
    }

    /// CWorldTimer::UnpauseWorldTimer: carries on from the paused time.
    pub fn unpause(&mut self) {
        let _ = self.with_world_timer(|t| t.unpause());
    }

    /// SetSnapshotTime with `elapsed_us` of real time since the last one: the
    /// snapshot moves on by it times the rate (a fixed rate: one frame's worth).
    pub fn advance(&mut self, elapsed_us: u64) {
        // the standalone flow's reading is `elapsed_us` past its of 0; a fixed rate of 0 fps divides
        // by zero in the game (the previous snapshot written, the snapshot not).
        let mut reading = elapsed_us;
        let _ = self.with_world_timer(|t| t.set_snapshot_time(&mut reading));
    }

    /// GetTimeHour / GetTimeMinute / GetTimeSecond / GetTimeMillisecond (0x695xxx, as
    /// legacy-hook's queries.rs reads them): the world time's parts.
    pub fn now(&self) -> Option<TimeOfDay> {
        let (_, time) = self.world_time()?;
        Some(self.convert_from_time_of_day(time))
    }

    /// HoursToSeconds(hours): hours * 60.0 * minutes per hour (exact in double for
    /// any int), stored as a float.
    pub fn hours_to_seconds(&self, hours: i32) -> f32 {
        (hours as f64 * 60.0 * self.minutes_per_hour as f64) as f32
    }
}

/// The module's start time from module.ifo: a saved
/// game's (or a module loaded from scratch) Mod_StartYear/Month/Day/Hour with defaults 1340, 6
/// 1, 23 and Mod_StartMinute/Second/MiliSec; Mod_PauseDay / Mod_PauseTime go to the paused
/// fields. Moving between modules keeps the running time instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Start {
    pub minutes_per_hour: u8,
    pub dawn_hour: u8,
    pub dusk_hour: u8,
    pub year: u32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u16,
    pub second: u16,
    pub millisecond: u16,
    pub pause_day: u32,
    pub pause_time: u32,
}

impl Start {
    /// The fields as LoadModuleStart reads them (the defaults it passes when one is missing).
    pub fn from_ifo<R: Reader + ?Sized>(r: &R, s: u32) -> Start {
        Start {
            minutes_per_hour: r.byte(s, "Mod_MinPerHour", 0).1,
            dawn_hour: r.byte(s, "Mod_DawnHour", 0).1,
            dusk_hour: r.byte(s, "Mod_DuskHour", 0).1,
            year: r.dword(s, "Mod_StartYear", 0x53c).1,
            month: r.byte(s, "Mod_StartMonth", 6).1,
            day: r.byte(s, "Mod_StartDay", 1).1,
            hour: r.byte(s, "Mod_StartHour", 0x17).1,
            minute: r.word(s, "Mod_StartMinute", 0).1,
            second: r.word(s, "Mod_StartSecond", 0).1,
            millisecond: r.word(s, "Mod_StartMiliSec", 0).1,
            pause_day: r.dword(s, "Mod_PauseDay", 0).1,
            pause_time: r.dword(s, "Mod_PauseTime", 0).1,
        }
    }

    /// LoadModuleStart's timer setup: the minutes per hour, the start as the world time, the
    /// pause fields.
    pub fn apply(&self, t: &mut WorldTimer) {
        t.set_minutes_per_hour(self.minutes_per_hour);
        t.set_calendar(self.year, self.month as u32, self.day as u32, self.hour as u32, self.minute as u32, self.second as u32, self.millisecond as u32, true);
        t.paused_day = self.pause_day;
        t.paused_time = self.pause_time;
    }

    /// CSWSModule, which GetIsDay / GetIsNight / GetIsDawn / GetIsDusk read: 1 day, 2
    /// night, 3 dawn, 4 dusk, from the start hour (dawn and dusk the same hour: always day).
    pub fn time_of_day_state(&self) -> u8 {
        let (hour, dawn, dusk) = (self.hour, self.dawn_hour, self.dusk_hour);
        if dawn == dusk {
            1
        } else if hour == dawn {
            3
        } else if hour == dusk {
            4
        } else if dawn < dusk {
            if hour < dawn || dusk < hour { 2 } else { 1 }
        } else if hour < dusk || dawn < hour {
            1
        } else {
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_and_time_of_day() {
        let mut t = WorldTimer::default();
        t.set_minutes_per_hour(2);
        assert_eq!(t.day_ms, 2_880_000);
        let day = WorldTimer::calendar_day(1372, 6, 1);
        assert_eq!(WorldTimer::calendar(day), (1372, 6, 1));
        let time = t.time_of_day(13, 1, 30, 250);
        assert_eq!(t.convert_from_time_of_day(time), TimeOfDay { hour: 13, minute: 1, second: 30, millisecond: 250 });
        t.set_world_time(day, time);
        assert_eq!(t.world_time(), Some((day, time)));
        // 1.75 s later; then past midnight.
        t.advance(1_750_000);
        assert_eq!(t.world_time(), Some((day, time + 1750)));
        t.advance(2_880_000_000);
        assert_eq!(t.world_time(), Some((day + 1, time + 1750)));
    }

    #[test]
    fn world_time_counts_milliseconds_past_the_start() {
        // As legacy-hook's test of the game's timer: 7,250,999 us is 7,250 ms, 72 days of 100
        // and 50 more; the start adds 1 day and 70.
        let t = WorldTimer { snapshot: 7_250_999, start_day: 1, start_time: 70, day_ms: 100, ..WorldTimer::default() };
        assert_eq!(t.world_time(), Some((74, 20)));
        assert_eq!(t.later(90), Some((75, 10)));
        assert_eq!(t.later(100), None);
        assert_eq!(t.compare((1, 5), (1, 6)), -1);
        assert_eq!(t.subtract((1, 5), (0, 50)), Some((0, 55)));
        assert_eq!(t.subtract((1, 5), (1, 6)), None);
    }

    #[test]
    fn day_night_state() {
        let start = |hour| Start { hour, dawn_hour: 6, dusk_hour: 18, ..Start::default() };
        assert_eq!([start(13), start(6), start(18), start(2), start(20)].map(|s| s.time_of_day_state()), [1, 3, 4, 2, 2]);
    }
}
