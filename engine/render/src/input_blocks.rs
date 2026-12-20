//! CExoInput's blocked events, as the conversation holds them.

use tsl_input::ExoInput;

pub const HELD: [(u32, u32, i32, u32); 2] = [(0x43, 1, 1, 0), (0xb5, 1, 0, 6)];

/// CExoInput's blocked events (the conversation's holds), over tsl-input's own lift.
#[derive(Debug)]
pub struct Blocks {
    input: ExoInput,
    /// The frames' clock, in milliseconds with their fractions: a headless run's frames added up
    /// (`count_down_frame`). A headless drive steps its frames at a fixed length as fast as the machine
    /// runs them, and there the hold has to last 750 ms of the drive's time, not of the wall clock's (a
    /// drive's Enter half a second after a line would be dropped or taken by the machine's speed). Not
    /// the session clock either, which a quicksave restarts (SaveTableInfo's GetTotalPlayedSeconds).
    clock_ms: f64,
    /// The wall clock GetEvents reads (GetHighResolutionTimer -> : QueryPerformanceCounter
    /// else GetTickCount; / 1000 at ), set by a window's first `count_down_wall`. It does not
    /// stop for a pause and does not follow the client's timer rate (the death display's quarter rate)
    /// and a gap between two readings (a long frame, a movie, a wait for a module move) comes off a hold
    /// in one piece. A window's frame time is capped and scaled (window.rs `step`), so the frames' clock
    /// is not this one: once the wall clock is set, `count_down_frame` leaves the holds alone.
    wall: Option<std::time::Instant>,
}

impl Default for Blocks {
    fn default() -> Blocks {
        Blocks::new()
    }
}

impl Blocks {
    /// A CExoInput without devices (the constructor when DirectInput did not start) with the two held
    /// events described as describes them.
    pub fn new() -> Blocks {
        let mut input = ExoInput::without_devices();
        for &(event, kind, device, control) in &HELD {
            input.describe(event, kind, device, control, 0x86);
        }
        Blocks { input, clock_ms: 0.0, wall: None }
    }

    pub fn hold(&mut self, event: u32, ms: u32) {
        self.input.block_event(event, ms);
    }

    /// GetEvents' countdown at the clock's reading `now_ms`: the difference off
    /// each blocked event, the ones that ran out taken off.
    pub fn count_down_at(&mut self, now_ms: u32) {
        let dt = now_ms.wrapping_sub(self.input.last_tick);
        self.input.last_tick = now_ms;
        self.input.count_down_blocks(dt);
    }

    /// A headless frame's step: `dt` seconds on the frames' clock, then its whole-millisecond reading as
    /// GetEvents reads the timer (the fractions stay on the clock, so no frame's are lost). Nothing in a
    /// window, whose holds run on the wall clock (`count_down_wall`).
    pub fn count_down_frame(&mut self, dt: f32) {
        if self.wall.is_some() {
            return;
        }
        self.clock_ms += f64::from(dt.max(0.0)) * 1000.0;
        self.count_down_at(self.clock_ms as u64 as u32);
    }

    /// A window's step (window.rs `step`, every pass of its loop: also while a movie plays or a module
    /// move waits, when no frame of the overlay runs): the wall clock's reading, as GetEvents takes the
    /// timer's. The first call starts the clock and turns the frames' clock off.
    pub fn count_down_wall(&mut self) {
        let now_ms = self.wall.get_or_insert_with(std::time::Instant::now).elapsed().as_millis() as u32;
        self.count_down_at(now_ms);
    }

    /// The milliseconds `event` is still blocked for; None when it is not blocked (its records are read).
    pub fn left(&self, event: u32) -> Option<u32> {
        self.input.desc(event).map(|d| d.blocked_ms).filter(|&ms| ms != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hold_blocks_enter_and_never_a_click() {
        let mut b = Blocks::default();
        b.hold(0x43, 0x2ee);
        b.hold(0xb5, 0x2ee);
        assert_eq!((b.left(0x43), b.left(0xb5)), (Some(750), Some(750)));
        let enter = b.input.desc(0xb5).expect("0xb5 is described");
        assert_eq!((enter.kind, enter.device, enter.control), (1, 0, 6), "0xb5:, the Enter key");
        let click = b.input.desc(0x43).expect("0x43 is described");
        assert_eq!((click.kind, click.device, click.control), (1, 1, 0), "0x43:, the mouse's");
    }

    /// puts the record on the list even at a time of 0 (the AddTail past the walk)
    /// GetEvents' next call takes it off again (dt >= 0 is never < 0), dropping nothing meanwhile.
    #[test]
    fn a_hold_of_zero_still_puts_the_record_on_the_list() {
        let mut b = Blocks::default();
        b.hold(0xb5, 0);
        assert_eq!(b.input.blocked, vec![0xb5], "the game's AddTail is unconditional");
        assert_eq!(b.left(0xb5), None, "a time of 0 blocks nothing");
        b.count_down_at(100);
        assert!(b.input.blocked.is_empty(), "the next GetEvents takes it off");
    }

    /// GetEvents' countdown is the difference of the timer's whole-millisecond readings (
    /// now = GetHighResolutionTimer / 1000, dt = now - ), not the frames' lengths each
    /// truncated on their own: at 60 fps a 750 ms hold is spent at the reading of 750 ms (the 45th
    /// frame), not at the 47th frame's 16 ms (783 ms of clock, 752 ms counted).
    #[test]
    fn the_block_is_spent_on_the_clocks_readings_not_the_frames_truncations() {
        let mut b = Blocks::default();
        b.hold(0xb5, 750);
        // The timer's readings at 60 fps frames: the fractions of each frame never accumulated.
        let mut reading = 0;
        for frame in 1..=44 {
            reading = (frame * 1000 + 30) / 60;
            b.count_down_at(reading);
        }
        assert_eq!(reading, 733);
        assert_eq!(b.left(0xb5), Some(17), "the clock, not 44 x 16 = 704, is what is spent");
        b.count_down_at(750);
        assert_eq!(b.left(0xb5), None, "spent at the reading of 750 ms");
    }

    /// The frames' clock: a drive's fixed frames (1/30 s) spend a 750 ms hold on the frame whose reading
    /// reaches 750 ms, the 23rd (766 ms on the clock; 22 frames are 733 ms), however long the machine
    /// took over them, and no frame's fraction is lost (after 22 frames 17 ms are left; 33 ms a frame,
    /// each truncated on its own, would leave 24).
    #[test]
    fn the_frames_clock_spends_the_hold_by_the_frames_not_by_the_wall_clock() {
        let mut b = Blocks::default();
        b.hold(0xb5, 750);
        for frame in 1..=22 {
            b.count_down_frame(1.0 / 30.0);
            assert!(b.left(0xb5).is_some(), "frame {frame}: still held");
        }
        assert_eq!(b.left(0xb5), Some(750 - 733), "22 frames are 733 whole milliseconds of clock");
        b.count_down_frame(1.0 / 30.0);
        assert_eq!(b.left(0xb5), None, "spent on the 23rd frame");
        // A negative frame length (none is ever passed) moves nothing.
        b.hold(0xb5, 10);
        b.count_down_frame(-1.0);
        assert_eq!(b.left(0xb5), Some(10));
    }

    /// A window's holds run on the wall clock:
    /// once `count_down_wall` has started it, a frame's own length takes nothing off a hold, whatever the
    /// window capped or scaled it to (a frame over 100 ms, the death display's quarter rate), and the time
    /// between two readings comes off in one piece (a movie, a wait for a module move).
    #[test]
    fn a_windows_hold_runs_on_the_wall_clock_and_not_on_the_frames() {
        let mut b = Blocks::default();
        b.hold(0xb5, 750);
        b.count_down_wall();
        let after_start = b.left(0xb5).expect("the clock has only just started");
        assert!(after_start > 700, "the first reading is the clock's start: {after_start}");
        // A second of frames (capped, scaled or not) spends nothing: the window's clock is not theirs.
        for _ in 0..30 {
            b.count_down_frame(1.0 / 30.0);
        }
        assert_eq!(b.left(0xb5), Some(after_start), "the frames' clock is off in a window");
        // The countdown itself is GetEvents', at whatever the wall clock reads: a gap comes off in one piece.
        let read = b.input.last_tick;
        b.count_down_at(read + 100);
        assert_eq!(b.left(0xb5), Some(after_start - 100));
        b.count_down_at(read + 4000);
        assert_eq!(b.left(0xb5), None, "a movie's four seconds spend the hold at the next reading");
    }

    /// A time equal to the milliseconds that passed is spent too.
    #[test]
    fn a_time_that_equals_the_elapsed_milliseconds_is_spent() {
        let mut b = Blocks::default();
        b.hold(0xb5, 33);
        b.count_down_at(32);
        assert_eq!(b.left(0xb5), Some(1));
        b.count_down_at(33);
        assert_eq!(b.left(0xb5), None);
    }

    /// A second hold of an event already on the list sets its time (the next line's 750 ms again); 0
    /// lifts it.
    #[test]
    fn a_second_hold_sets_the_time_and_zero_lifts_it() {
        let mut b = Blocks::default();
        b.hold(0xb5, 750);
        b.count_down_at(700);
        b.hold(0xb5, 750);
        assert_eq!(b.left(0xb5), Some(750));
        b.hold(0xb5, 0);
        assert_eq!(b.left(0xb5), None);
        assert!(b.input.blocked.is_empty(), "the record is off the list");
        // A time of 0 for an event that is not on the list blocks nothing.
        b.hold(0x43, 0);
        assert_eq!(b.left(0x43), None);
    }
}