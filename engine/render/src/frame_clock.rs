//! THE CLOCK RULE of the viewer's UI (round 6, fix6-headless-clock-and-sound): **a headless run has one clock, the
//! frames'; a window has the game's.**
//!
//! the engine reads the real time in a handful of places (GetEvents' block countdown and key repeat, UpdateDeathSequence
//! UpdateLoadingScreenHint, CSWPartyTable::GetTotalPlayedSeconds, the CRT's `time` for a
//! seed). A window keeps every one of them on the wall clock, as the engine does. A headless drive steps its frames at a
//! fixed length as fast as the machine runs them (play_ui.rs `drive`: 1/30 s), so there the same readings must follow
//! the frames: a result that followed the machine's speed would differ from run to run, and two runs of one drive must
//! give the same `ui:` lines at the same frames.
//!
//! The sites that follow the rule point here:
//! - `PlayUi::played_seconds` (GetTotalPlayedSeconds, play_ui.rs): the saves a drive makes carry the frames' seconds
//! - `PlayUi::death_after_frame` (UpdateDeathSequence, play_ui/death.rs): the death sequence's clock
//! - `PlayUi::set_loading_bar` (UpdateLoadingScreenHint, play_ui.rs): the loading hint's ten seconds
//! - `minigame_input::Input::tick` (GetEvents' repeat and block timing, minigame_input.rs)
//! - `gui_pazaak::seed` (the CRT's `time` seed, gui_pazaak.rs)
//! - the conversation's input holds, which `input_blocks::Blocks` has kept on this rule since aaa07f5a.
//!
//! The window tells the clock it is one by calling `PlayUi::wall_clock` every pass of its loop (window.rs `step`): the
//! first call [`FrameClock::start_wall`]s it, and from then the frames' own seconds are no longer added (a window's
//! frame time is capped and scaled, so it is not the game's timer); the reading goes on from where the frames left it
//! (a drive that ends in a window, `--drive` without `--screenshot`), plus the wall time.
//!
//! What the rule leaves alone: the movie
//! takeover (play_ui.rs `MovieTakeover`, a window; a headless drive ends a movie at once), sound.rs `Sound::frame`
//! and `RoomsOnly::now_ms` (a window's area sound), ui_audio.rs `sound_render` (`--gui` only), window.rs's and
//! gui.rs's frame time, and the saves' timestamps.

use std::time::{Duration, Instant};

/// The viewer's UI clock: the frames' seconds summed, and, once a window has started it, the wall clock too.
#[derive(Debug, Default)]
pub struct FrameClock {
    /// The frames' milliseconds, with their fractions (no frame's fraction is lost).
    frames_ms: f64,
    /// The length of the frame that is running, seconds (what [`FrameClock::headless_dt`] hands the clocks that count
    /// by the frame).
    dt: f32,
    /// Set by a window's first [`FrameClock::start_wall`]: the wall clock's start.
    wall: Option<Instant>,
}

impl FrameClock {
    /// A frame of `dt` seconds begins. Headless the frames' clock gains it; in a window nothing is added (the wall clock
    /// is the reading), and a negative length moves nothing.
    pub fn advance(&mut self, dt: f32) {
        self.dt = dt.max(0.0);
        if self.wall.is_none() {
            self.frames_ms += f64::from(self.dt) * 1000.0;
        }
    }

    /// A window's pass of its loop: the wall clock starts (once).
    pub fn start_wall(&mut self) {
        self.start_wall_at(Instant::now());
    }

    /// The same as [`FrameClock::start_wall`] with the wall clock's start given (a test's, or a window's).
    pub fn start_wall_at(&mut self, start: Instant) {
        self.wall.get_or_insert(start);
    }

    /// Whether a window runs this clock.
    pub fn windowed(&self) -> bool {
        self.wall.is_some()
    }

    /// The running frame's length in seconds while the run is headless; None in a window (whose clocks read the wall).
    pub fn headless_dt(&self) -> Option<f32> {
        self.wall.is_none().then_some(self.dt)
    }

    /// The reading, in milliseconds: the frames', plus the wall time since a window started the wall clock.
    pub fn ms(&self) -> u64 {
        let wall = self.wall.map_or(Duration::ZERO, |w| w.elapsed());
        (self.frames_ms + wall.as_secs_f64() * 1000.0) as u64
    }

    /// The reading in seconds, with its fraction.
    pub fn seconds(&self) -> f64 {
        let wall = self.wall.map_or(Duration::ZERO, |w| w.elapsed());
        self.frames_ms / 1000.0 + wall.as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headless the reading is the frames' sum, however long the machine took: 30 frames of 1/30 s are one second and
    /// no frame's fraction is lost (33 ms a frame, each truncated, would give 990).
    #[test]
    fn headless_the_reading_is_the_frames_sum() {
        let mut c = FrameClock::default();
        assert_eq!((c.ms(), c.headless_dt()), (0, Some(0.0)));
        for _ in 0..30 {
            c.advance(1.0 / 30.0);
        }
        assert_eq!(c.ms(), 1000, "30 frames of 1/30 s");
        assert!((c.seconds() - 1.0).abs() < 1e-5);
        assert_eq!(c.headless_dt().map(|d| (d * 30.0).round()), Some(1.0), "the running frame's length");
        c.advance(-1.0);
        assert_eq!(c.ms(), 1000, "a negative length moves nothing");
    }

    /// A window's clock is the wall: once started, the frames' seconds are no longer added (the window caps and scales
    /// its frame time) and the reading goes on from where the frames left it.
    #[test]
    fn a_window_reads_the_wall_after_the_frames_it_began_on() {
        let mut c = FrameClock::default();
        for _ in 0..30 {
            c.advance(1.0 / 30.0);
        }
        c.start_wall_at(Instant::now() - Duration::from_secs(5));
        assert!(c.windowed() && c.headless_dt().is_none());
        let at = c.ms();
        assert!((6000..6500).contains(&at), "1 s of frames and 5 s of wall: {at}");
        for _ in 0..300 {
            c.advance(1.0 / 30.0);
        }
        assert!(c.ms() - at < 500, "the frames add nothing in a window: {}", c.ms() - at);
        c.start_wall_at(Instant::now() - Duration::from_secs(100));
        assert!(c.ms() < 7000, "the wall clock starts once");
    }
}
