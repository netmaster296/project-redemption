//! The minigame's input: the standalone input layer in the minigame's class, as the engine reads it.
//!
//! SetInputClass(1) puts the client in the input class of the minigame: GetEvents (0x72c...) then hands out only
//! the events keymap.2da's `icminigame` column and SetEventDescriptions put in class 1, and ProcessInput
//! polls the axes of that class. In class 1 (read from SetEventDescriptions):
//!
//! This file feeds an [`ExoFeed`] the
//! window's cursor, buttons and keys, runs GetEvents for class 1 once a frame and reads what ProcessInput and read.

use std::path::Path;

use winit::keyboard::KeyCode;

use crate::exo_backend::{ExoFeed, dik};
use crate::minigame_host::Axes;

/// The minigame's input class (SetInputClass(1)).
pub const CLASS: i32 = 1;
/// A conversation's input class (SetInputClass(3)): its events are read and dropped while it is up.
pub const TALK_CLASS: i32 = 3;
/// cases that fire the turret's banks (when the event's value is not 0): the left button in class 0 and 1, the right
/// button, and MGshoot.
pub const FIRE_EVENTS: [u32; 4] = [0x16, 0x19, 0x1a, 0xd9];
/// pause cases: 0xe0 (the Pause key) and 0xfd (PauseMinigame).
pub const PAUSE_EVENTS: [u32; 2] = [0xe0, 0xfd];

/// What one frame of the minigame's class gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// The presses that fire.
    pub fires: u32,
    /// The pause event pressed, if one was.
    pub pause: Option<u32>,
    /// What ProcessInput's turret branch polls.
    pub axes: Axes,
}

/// The minigame's own copy of the standalone input layer and the cursor's place.
pub struct Input {
    feed: ExoFeed,
    /// The window's size in pixels.
    window: (i32, i32),
    /// The warp asked for since the window last took it (client x, client y).
    warp: Option<(i32, i32)>,
    /// What the headless OS is ASSUMED to do for a SetCursorPos to where the cursor already is: false (the default) posts no
    /// WM_MOUSEMOVE, following the Windows rule that a message goes only with a cursor that moved - a Windows rule, not an exe fact
    /// true posts one every
    /// time (`warpmsg=always` in a drive), which is the case that makes a hand off the mouse read (0, -1) at every poll. The window's
    /// own events are the OS's own in a real window.
    warp_always_posts: bool,
    /// The clock rule (frame_clock.rs): `Some(ms)` is a headless run's frames' clock, in milliseconds with their fractions, which
    /// GetEvents reads in place of the timer (`ExoFeed::frame_at`); None (before the first [`Input::tick`], and in a window) leaves
    /// the feed on its own wall clock (`ExoFeed::frame`), the game's GetHighResolutionTimer / 1000.
    frames_ms: Option<f64>,
    /// Live gamepad stick deflection forwarded from the window (`(-1..=1, -1..=1)`), merged into `Axes::pad`.
    pad_stick: (f32, f32),
}

impl Input {
    /// The layer made from the install's keymap.2da and ini, as the game's client does at its start.
    pub fn new(game: &Path, window: (u32, u32)) -> Result<Input, String> {
        let window = (window.0.max(1) as i32, window.1.max(1) as i32);
        let feed = ExoFeed::from_install(game, &[], window.1)?;
        let mut input = Input { feed, window, warp: None, warp_always_posts: false, frames_ms: None, pad_stick: (0.0, 0.0) };
        // The cursor starts where SetMousePos will put it, so the first poll is not a jump (the game's minigame starts from a
        // cursor the player left anywhere: its first poll is clamped to one full deflection of the axis).
        input.centre();
        Ok(input)
    }

    /// The window's size changed (the middle SetMousePos takes and the height its y flips by).
    pub fn set_window(&mut self, window: (u32, u32)) {
        self.window = (window.0.max(1) as i32, window.1.max(1) as i32);
        self.feed.devices.display_height = self.window.1;
    }

    /// WM_MOUSEMOVE at the window's client position.
    pub fn cursor(&mut self, x: i32, y: i32) {
        self.feed.mouse_move(x, y);
    }

    /// The cursor moved by this many pixels from where it is (a hand: the headless drive's `aim=`).
    pub fn cursor_by(&mut self, dx: i32, dy: i32) {
        // A hand that does not move the mouse makes no WM_MOUSEMOVE (the Windows rule assumed: a message goes with a cursor that moved).
        if (dx, dy) == (0, 0) {
            return;
        }
        let (x, y) = self.feed.devices.cursor;
        self.feed.mouse_move(x + dx, y + dy);
    }

    /// A mouse button down or up (0 left, 1 right).
    pub fn button(&mut self, which: u8, down: bool) {
        self.feed.mouse_button(which, down);
    }

    /// A key down or up (the window gives no repeats of a held key, as DirectInput gives none).
    pub fn key(&mut self, code: KeyCode, down: bool) {
        self.feed.key(code, down);
    }

    /// Updates the live gamepad stick vector (`x` right, `y` up, in `-1..=1`) used by [`Axes::pad`].
    pub fn set_pad_stick(&mut self, stick: (f32, f32)) {
        self.pad_stick = (stick.0.clamp(-1.0, 1.0), stick.1.clamp(-1.0, 1.0));
    }

    /// The event of the minigame's class a key is on (keymap.2da's `icminigame` rows and the ini's keys, as SetEventDescriptions
    /// described them), if there is one.
    pub fn key_event(&mut self, code: KeyCode) -> Option<u32> {
        let key = dik(code)?;
        let input = &mut self.feed.input;
        let found = input
            .descs
            .iter()
            .flatten()
            .filter(|d| d.device == 0 && (tsl_input::bindings::code(d.control) == Some(key) || (d.is_two_control() && tsl_input::bindings::code(d.control2) == Some(key))))
            .map(|d| d.event)
            .collect::<Vec<_>>();
        found.into_iter().find(|&event| input.is_event_in_class(event, CLASS))
    }

    /// A frame of the viewer begins (once, before any of its reads): `headless_dt` is the frame's length in seconds when the run is
    /// headless, which adds up on the frames' clock that GetEvents' key repeat and block countdown then
    /// read; None in a window, where they read the wall clock as the engine does. The frames' clock never goes back to the wall's.
    pub fn tick(&mut self, headless_dt: Option<f32>) {
        let was = self.frames_ms;
        self.frames_ms = headless_dt.map(|dt| was.unwrap_or(0.0) + f64::from(dt.max(0.0)) * 1000.0);
        // A clock's first reading is GetEvents' last of the new clock (no gap from the other clock's readings): the frames'
        // first, or the wall's when a drive ends in a window.
        match (was, self.frames_ms) {
            (None, Some(ms)) => self.feed.input.last_tick = ms as u64 as u32,
            (Some(_), None) => self.feed.input.last_tick = self.feed.wall_ms(),
            _ => {}
        }
    }

    /// GetEvents for `class` on the clock the rule gives (see [`Input::frames_ms`]).
    fn read(&mut self, class: i32) -> Vec<tsl_input::EventRecord> {
        match self.frames_ms {
            Some(ms) => self.feed.frame_at(class, ms as u64 as u32),
            None => self.feed.frame(class),
        }
    }

    /// GetEvents for the minigame's class, then what ProcessInput's turret branch and read of it; the cursor goes back to
    /// the middle (SetMousePos) and the warp is kept for [`Input::take_warp`].
    pub fn frame(&mut self) -> Frame {
        let records = self.read(CLASS);
        let mut frame = Frame::default();
        for r in records.iter().filter(|r| !r.synthetic) {
            // : only an event whose value is not 0 (a press) does anything.
            if r.value == 0 {
                continue;
            }
            if FIRE_EVENTS.contains(&r.event) {
                frame.fires += 1;
            } else if PAUSE_EVENTS.contains(&r.event) {
                frame.pause = Some(r.event);
            }
        }
        let input = &mut self.feed.input;
        let exo_pad = input.stick(0);
        let pad = if self.pad_stick != (0.0, 0.0) { self.pad_stick } else { exo_pad };
        let key = |input: &mut tsl_input::ExoInput, a: u32, b: u32| {
            let sum = f64::from(input.poll_input(a, CLASS)) + f64::from(input.poll_input(b, CLASS));
            sum.clamp(-1.0, 1.0) as f32
        };
        let keys = (key(input, 0x11e, 0x11b), key(input, 0x11d, 0x11a));
        let mouse = (input.poll_input(0x17, CLASS), input.poll_input(0x18, CLASS));
        frame.axes = Axes { pad, keys, mouse };
        self.centre();
        frame
    }

    /// GetEvents for the minigame's class while the game is paused by combat:
    /// the fire cases test GetPausedByCombat and do nothing, ProcessInput neither steers nor puts the cursor back (SetMousePos only
    /// when not paused by combat, and ), and the pause cases answer as ever. The pause event pressed, if one was.
    pub fn paused_frame(&mut self) -> Option<u32> {
        let records = self.read(CLASS);
        records.iter().filter(|r| !r.synthetic && r.value != 0).map(|r| r.event).find(|e| PAUSE_EVENTS.contains(e))
    }

    /// The events of another class read and dropped (a conversation is up: ProcessInput's minigame step is skipped, and
    /// answers the conversation's own events elsewhere).
    pub fn drain(&mut self, class: i32) {
        let _ = self.read(class);
    }

    /// What the headless OS posts for a SetCursorPos that leaves the cursor where it was (see [`Input::warp_always_posts`]).
    pub fn set_warp_always_posts(&mut self, always: bool) {
        self.warp_always_posts = always;
    }

    /// CExoInput::SetMousePos(width / 2, height / 2, keep 1) and the OS's WM_MOUSEMOVE for the warp.
    ///
    /// sets the running totals of the x and y descriptions only of the events the last GetEvents handed out, that is of
    /// a frame in which a mouse message came:
    /// the y it stores counts from the bottom and the message's from the top, so the two frames after a frame with a mouse message
    /// read (0, -1) for a cursor that did not move (an even height): the message the warp posted is read in the first, and the totals
    /// SetMousePos set in that frame are read in the second. Whether it reads that at EVERY poll depends on whether the warp itself
    /// posts a WM_MOUSEMOVE each frame, and the layer's answer rests on a Windows rule, not on anything read from the engine: it is
    /// ASSUMED that with the cursor already at the warp's point Windows' SetCursorPos moves nothing and posts nothing (the message
    /// goes with a cursor that moved), so a hand off the mouse reads (0, 0) after those two frames (tsl-input's
    /// `a_resting_cursor_reads_the_flips_pixel_only_after_a_frame_that_had_a_message`); the layer used to post its own message at every
    /// warp and made the turret creep down 3.75 degrees a second. The owner's hand check in the real game (he rests his hand on the
    /// mouse) is what says whether the assumption holds where it matters.
    fn centre(&mut self) {
        let (w, h) = self.window;
        // Where the OS has the cursor before the warp (the device layer moves it when the layer asks).
        let before = self.feed.devices.cursor;
        self.feed.input.set_mouse_pos(w / 2, h / 2, true, &mut self.feed.devices);
        if let Some(at) = self.feed.devices.warp_request.take() {
            // The OS puts the cursor at the warp's point and, on the Windows rule, posts the message for it only when that moved it
            // (the window gets its own in a real window, the same).
            if at != before || self.warp_always_posts {
                self.feed.mouse_move(at.0, at.1);
            }
            self.warp = Some(at);
        }
    }

    /// The warp the layer asked of the window since the last call (client x, client y).
    pub fn take_warp(&mut self) -> Option<(i32, i32)> {
        self.warp.take()
    }

    /// Where the layer holds the cursor (client x, client y).
    pub fn cursor_at(&self) -> (i32, i32) {
        self.feed.devices.cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Option<std::path::PathBuf> {
        let game = std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from).or_else(crate::steam_install).filter(|g| g.join("chitin.key").is_file());
        if game.is_none() {
            eprintln!("no install (TSL_GAME_DIR or Steam's library); skipped");
        }
        game
    }

    fn input() -> Option<Input> {
        let mut input = Input::new(&game()?, (1280, 720)).map_err(|e| eprintln!("input: {e}")).ok()?;
        // Three frames settle the first poll (the cursor's jump to the middle) and the pixel the warp's flip leaves for two frames, as
        // the minigame's first frames do.
        for _ in 0..3 {
            let _ = input.frame();
        }
        Some(input)
    }

    /// fires on an event whose value is not 0: the press of the left button, of the right button and of Space (MGshoot
    /// not repeatable) each fire once; holding fires nothing more and the release nothing.
    #[test]
    fn a_press_fires_once_and_a_held_button_or_key_fires_no_more() {
        let Some(mut input) = input() else { return };
        for (name, press, release) in [("left button", 0u8, 0u8), ("right button", 1, 1)] {
            input.button(press, true);
            assert_eq!(input.frame().fires, 1, "{name}: the press");
            for _ in 0..5 {
                assert_eq!(input.frame().fires, 0, "{name}: held, the layer gives no event");
            }
            input.button(release, false);
            assert_eq!(input.frame().fires, 0, "{name}: the release");
        }
        input.key(KeyCode::Space, true);
        assert_eq!(input.frame().fires, 1, "Space: MGshoot's press (keymap.2da action217)");
        for _ in 0..5 {
            assert_eq!(input.frame().fires, 0, "Space held: not repeatable");
        }
        input.key(KeyCode::Space, false);
        assert_eq!(input.frame().fires, 0);
        // Two presses in one frame are two calls (the second finds the gun cooling).
        input.button(0, true);
        input.button(0, false);
        input.button(0, true);
        assert_eq!(input.frame().fires, 2);
    }

    /// The clock rule (frame_clock.rs): a headless run's GetEvents reads the frames' clock, so a blocked event ( countdown, the
    /// one the key repeat is timed by) is spent by the frames of a drive whatever the machine's speed; with no tick the feed reads the
    /// wall clock and the same frames spend nothing (a window's reading). Escape is the pause event 0xfd, blocked for 100 ms here.
    #[test]
    fn a_headless_frames_clock_spends_a_block_and_the_wall_clock_leaves_it() {
        let Some(mut input) = input() else { return };
        // The wall clock: frames microseconds apart spend nothing of 100 ms.
        input.feed.input.block_event(0xfd, 100);
        for _ in 0..5 {
            let _ = input.frame();
        }
        assert!(input.feed.input.desc(0xfd).is_some_and(|d| d.blocked_ms > 0), "five frames on the wall clock leave the block");
        // The frames' clock: 1/30 s frames, the block is spent on the 4th (4 x 33 = 133 ms, 3 x 33 = 99 ms).
        input.tick(Some(1.0 / 30.0));
        let mut spent_at = None;
        for frame in 1..=6 {
            let _ = input.frame();
            if spent_at.is_none() && input.feed.input.desc(0xfd).is_some_and(|d| d.blocked_ms == 0) {
                spent_at = Some(frame);
            }
            input.tick(Some(1.0 / 30.0));
        }
        assert_eq!(spent_at, Some(4), "the block is spent by the frames' clock");
        // A window's frame (None) goes back to the wall clock, from the wall's own reading (no gap off the frames' clock: a block
        // started now is not spent at once).
        input.tick(None);
        assert_eq!(input.frames_ms, None);
        input.feed.input.block_event(0xfd, 100);
        let _ = input.frame();
        assert!(input.feed.input.desc(0xfd).is_some_and(|d| d.blocked_ms > 0), "the wall clock's first frame spends nothing");
    }

    /// A hand clicking every other frame, press and release inside one frame each time: every click is a press event.
    #[test]
    fn every_click_is_a_shot() {
        let Some(mut input) = input() else { return };
        for i in 0..20 {
            input.button(0, true);
            input.button(0, false);
            let fires = input.frame().fires;
            assert_eq!(fires, 1, "click {i}");
            assert_eq!(input.frame().fires, 0, "the frame between");
        }
    }

    /// Escape is PauseMinigame (0xfd) in the minigame's class; a key with no row of icminigame 1 is on no event.
    #[test]
    fn escape_is_the_pause_event_and_other_keys_are_on_none() {
        let Some(mut input) = input() else { return };
        assert_eq!(input.key_event(KeyCode::Space), Some(0xd9));
        assert_eq!(input.key_event(KeyCode::Escape), Some(0xfd));
        assert_eq!(input.key_event(KeyCode::KeyW), Some(0x11a), "MGActionUp is on the axis 0x11a (action282)");
        assert_eq!(input.key_event(KeyCode::KeyI), None, "the inventory is not an event of the minigame's class");
        input.key(KeyCode::Escape, true);
        assert_eq!(input.frame().pause, Some(0xfd));
    }

    /// Paused by combat (Escape's PauseMinigame in the turret): a click fires nothing, the cursor is not put back, and the next
    /// Escape is the pause event again (it ends the pause).
    #[test]
    fn while_paused_only_the_pause_event_is_read() {
        let Some(mut input) = input() else { return };
        input.key(KeyCode::Escape, true);
        assert_eq!(input.frame().pause, Some(0xfd), "the pause");
        input.key(KeyCode::Escape, false);
        let _ = input.take_warp();
        input.button(0, true);
        input.button(0, false);
        input.cursor_by(5, 5);
        assert_eq!(input.paused_frame(), None, "a click while paused is no pause event (and fires nothing)");
        assert_eq!(input.take_warp(), None, "SetMousePos is not called while paused by combat");
        input.key(KeyCode::Escape, true);
        assert_eq!(input.paused_frame(), Some(0xfd), "Escape again: the pause ends");
    }

    /// The keys' axes as the standalone layer reads them: the arrows and A and D are the first axis (0x11e and 0x11b, A -1 and D +1), the
    /// arrows and W and S the second (0x11d and 0x11a, W -1 and S +1); the sum of each pair is held to one.
    #[test]
    fn the_keys_steer_the_two_axes() {
        let Some(mut input) = input() else { return };
        input.key(KeyCode::KeyW, true);
        let up = input.frame().axes.keys;
        input.key(KeyCode::KeyW, false);
        input.key(KeyCode::KeyS, true);
        let down = input.frame().axes.keys;
        input.key(KeyCode::KeyS, false);
        input.key(KeyCode::KeyA, true);
        let left = input.frame().axes.keys;
        input.key(KeyCode::KeyA, false);
        input.key(KeyCode::KeyD, true);
        let right = input.frame().axes.keys;
        eprintln!("W {up:?}, S {down:?}, A {left:?}, D {right:?}");
        assert_eq!((up.0, down.0, left.1, right.1), (0.0, 0.0, 0.0, 0.0), "each pair is on one axis");
        assert_eq!((up.1, down.1), (-1.0, 1.0), "W and S: the second axis");
        assert_eq!((left.0, right.0), (-1.0, 1.0), "A and D: the first axis");
    }

    /// PollInput(0x17 / 0x18, 1) is the cursor's travel since the last poll, y down; SetMousePos then holds the cursor at the middle
    /// . A cursor the player did not move reads (0, 0) on the
    /// assumed Windows rule that a warp which moves nothing posts no message, so the warp's flip (its y counts from the bottom, the
    /// totals are set from the top) is read once, in the frame after a frame that had a mouse message, and not again.
    #[test]
    fn the_mouse_axes_are_the_travel_since_the_warp() {
        let Some(mut input) = input() else { return };
        let warp = input.take_warp().expect("the layer warped the cursor to the middle");
        assert_eq!(warp, (640, 720 - 1 - 360), ": (x, height - 1 - y)");
        for i in 0..10 {
            assert_eq!(input.frame().axes.mouse, (0.0, 0.0), "a hand off the mouse, frame {i}: nothing moves");
        }
        // The player moves the mouse right 6 and down 4 from where the warp left it.
        input.cursor_by(6, 4);
        assert_eq!(input.frame().axes.mouse, (6.0, 4.0), "the travel: 6 right, 4 down");
        assert_eq!(input.cursor_at(), (640, 359), "put back at the middle after the poll");
        // The warp's own message (the OS posted it, the cursor moved) is read next frame with the flip's pixel; SetMousePos set the
        // totals again in that frame, so the one after reads it too (nothing posted a message then); then rest.
        assert_eq!(input.frame().axes.mouse, (0.0, -1.0), "the frame after: the warp's message and the flip's pixel");
        assert_eq!(input.frame().axes.mouse, (0.0, -1.0), "the totals set again in that frame");
        assert_eq!(input.frame().axes.mouse, (0.0, 0.0), "then at rest again");
        // A hand that keeps moving reads its travel less the pixel (the previous frame's flip), every frame.
        for _ in 0..3 {
            input.cursor_by(5, 0);
            assert_eq!(input.frame().axes.mouse.0, 5.0);
        }
        input.cursor_by(-9, -7);
        let travel = input.frame().axes.mouse;
        assert_eq!(travel.0, -9.0);
        assert!(travel.1 < -7.0 && travel.1 >= -8.0, "up the screen is negative: {travel:?}");
        assert_eq!(input.cursor_at(), (640, 359), "back at the middle after the poll");
    }

    /// A hand that does not move the mouse (`aim=0;0` in a drive) makes no mouse message at all, on the assumption that Windows posts
    /// no WM_MOUSEMOVE for the turret's warp to the cursor's own place.
    #[test]
    fn a_resting_hand_reads_nothing_while_the_warp_posts_no_message() {
        let Some(mut input) = input() else { return };
        for i in 0..20 {
            input.cursor_by(0, 0);
            assert_eq!(input.frame().axes.mouse, (0.0, 0.0), "frame {i}");
        }
    }

    /// The other case, shown on demand (`warpmsg=always` in a drive): if Windows posted a WM_MOUSEMOVE for a SetCursorPos that moved
    /// nothing, every frame of a hand off the mouse would read (0, -1), which is the creep the layer once had.
    #[test]
    fn if_the_warp_always_posted_a_message_a_resting_hand_would_read_the_flips_pixel() {
        let Some(mut input) = input() else { return };
        input.set_warp_always_posts(true);
        // The first frame's warp posts the message; the second frame reads it and SetMousePos sets the totals; from the third frame on.
        let _ = input.frame();
        let _ = input.frame();
        for i in 0..5 {
            assert_eq!(input.frame().axes.mouse, (0.0, -1.0), "frame {i}");
        }
    }

    /// No pad: the stick of reads (0, 0).
    #[test]
    fn with_no_pad_the_stick_is_zero() {
        let Some(mut input) = input() else { return };
        assert_eq!(input.frame().axes.pad, (0.0, 0.0));
    }
}
