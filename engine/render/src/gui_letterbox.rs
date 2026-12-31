//! - **The top bar**: the picture is the window's width over 2.3333330154418945 high (`ftol`), the bars
//! share the rest: `ftol((height - picture) / 2.0)` each. The panel's target is `(0, 0, width, bar)`, its extent
//! `(0, 0, width, 0)`, mode 1; the global the HUD reads is the extent's height, 0.
//! - **The bottom bar**: the same bar height; the target's top is ftol(min(height - bar, height - 100 x
//! scale)), the extent starts at the window's bottom (0, height, width, bar)
//! mode 2, the extent's top.
//! - **The whole window**: mode 3, SetPanelAlpha (alpha 0 and the fade fields zeroed), the extent the
//! window.
//! - **Frame**: in mode 3 with a time above 0 the fade advances (time +=
//! dt when dt < 5; once time > delay the alpha is t / duration clamped to 0..1, or 1 - t / duration when
//! fade_out, t = time - delay); until it has settled, dt capped at 0.5, the top bar grows by ftol((target
//! height - start) / 0.5 x dt) each frame (the extent's height from its own plus that, until it reaches the target) and
//! the bottom bar's top rises by `ftol((target top - base) / 0.5 x dt)` (negative: the top goes up, the height
//! grows by the same) until it passes the target, at which the CGuiInGame's is told and the extent
//! is the target; then virtual method sets it.
//! - **SetExtent**: the top bar's top is 0, the bottom bar's height is the window's height less the top.
//! - (the layout's setter): the same two corrections, the global set, and, while unsettled, only the
//! target's reach is raised (the top bar's height, the bottom bar's top lowered by the difference); once settled
//! target and extent are both the new rectangle.

// The cores are standalone ahead of the play loop and the screens that will call them; the tests use them all.
#![allow(dead_code)]

/// The cinematic picture's aspect.
pub const ASPECT: f64 = 2.333_333_015_441_894_5;
/// The slide's time in seconds (the divisor 0.5).
pub const SLIDE: f64 = 0.5;
/// The bottom bar keeps this much of the scale at least.
pub const BOTTOM_MIN: f64 = 100.0;
pub const MAX_DT: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    None,
    Top,
    Bottom,
    Whole,
}

impl Mode {
    pub fn word(self) -> i32 {
        match self {
            Mode::None => 0,
            Mode::Top => 1,
            Mode::Bottom => 2,
            Mode::Whole => 3,
        }
    }
}

/// What a frame tells the rest of the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// The bottom bar arrived: `CGuiInGame::` was called.
    pub bottom_arrived: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Letterbox {
    pub window: (i32, i32),
    /// scale.
    pub scale: f32,
    pub extent: [i32; 4],
    pub alpha: f32,
    pub target: [i32; 4],
    pub base: i32,
    pub start: i32,
    pub mode: Mode,
    pub settled: bool,
    pub delay: f32,
    pub duration: f32,
    pub time: f32,
    pub fade_out: bool,
    pub top_height: i32,
    pub bottom_top: i32,
    /// Sub-pixel fractional slide accumulator so high-refresh frames (144–1000+ FPS, where
    /// `difference / 0.5 * dt < 1.0`) never truncate to 0 px and stall letterbox initiation!
    slide_rem: f64,
}

/// `ftol(window.0 / 2.3333330154)`, the picture's height.
fn picture(width: i32) -> i32 {
    (f64::from(width) / ASPECT) as i32
}

/// Each bar's height: `ftol((height - picture) / 2.0)` (raw engine formula; negative on ultrawide).
pub fn bar(window: (i32, i32)) -> i32 {
    (f64::from(window.1 - picture(window.0)) / 2.0) as i32
}

fn slide(difference: i32, dt: f32) -> i32 {
    (f64::from(difference) / SLIDE * f64::from(dt)) as i32
}

impl Letterbox {
    /// The constructor: nothing set, the alpha 1 (SetPanelAlpha with no mode).
    pub fn new(window: (i32, i32), scale: f32) -> Letterbox {
        Letterbox { window, scale, extent: [0; 4], alpha: 1.0, target: [0; 4], base: 0, start: 0, mode: Mode::None, settled: false, delay: 0.0, duration: 0.0, time: 0.0, fade_out: false, top_height: 0, bottom_top: 0, slide_rem: 0.0 }
    }

    /// CSWGuiPanel::SetPanelAlpha: 0 in mode 3 else 1, the fade fields zeroed.
    pub fn set_panel_alpha(&mut self) {
        self.alpha = if self.mode == Mode::Whole { 0.0 } else { 1.0 };
        self.delay = 0.0;
        self.duration = 0.0;
        self.time = 0.0;
        self.fade_out = false;
    }

    pub fn top_bar(&mut self) {
        let (w, _) = self.window;
        let b = bar(self.window).max(0);
        self.start = 0;
        self.target = [0, 0, w, b];
        self.extent = [0, 0, w, 0];
        self.mode = Mode::Top;
        self.settled = false;
        self.top_height = self.extent[3];
        self.slide_rem = 0.0;
    }

    pub fn bottom_bar(&mut self) {
        let (w, h) = self.window;
        let b = bar(self.window).max(0);
        self.base = h;
        let top = h - b;
        let floor = f64::from(h) - f64::from(self.scale) * BOTTOM_MIN;
        // `if (H - 100 x scale <= top) value = H - 100 x scale else value = top`.
        let value = if floor <= f64::from(top) { floor } else { f64::from(top) };
        self.target = [0, value as i32, w, b];
        self.extent = [0, h, w, b];
        self.bottom_top = self.extent[1];
        self.mode = Mode::Bottom;
        self.settled = false;
        self.slide_rem = 0.0;
    }

    pub fn whole(&mut self) {
        self.mode = Mode::Whole;
        self.settled = false;
        self.set_panel_alpha();
        self.extent = [0, 0, self.window.0, self.window.1];
        self.slide_rem = 0.0;
    }

    /// virtual method: the extent as the mode corrects it.
    pub fn set_extent(&mut self, mut r: [i32; 4]) {
        match self.mode {
            Mode::Top => r[1] = 0,
            Mode::Bottom => r[3] = self.window.1 - r[1],
            _ => {}
        }
        self.extent = r;
    }

    pub fn layout(&mut self, left: i32, mut top: i32, width: i32, mut height: i32) {
        match self.mode {
            Mode::Top => {
                top = 0;
                self.top_height = height;
            }
            Mode::Bottom => {
                height = self.window.1 - top;
                self.bottom_top = top;
            }
            _ => {}
        }
        if !self.settled {
            match self.mode {
                Mode::Top if self.target[3] < height => self.target[3] = height,
                Mode::Bottom if top < self.target[1] => {
                    let d = self.target[1] - top;
                    self.target[1] -= d;
                    self.target[3] += d;
                }
                _ => {}
            }
        } else {
            self.target = [left, top, width, height];
            self.extent = self.target;
        }
    }

    /// virtual method (the panel's own Draw follows it).
    pub fn frame(&mut self, mut dt: f32) -> Notes {
        let mut notes = Notes::default();
        if self.mode == Mode::Whole && self.time > 0.0 {
            if dt < 5.0 {
                self.time += dt;
            }
            if self.time > self.delay {
                let t = self.time - self.delay;
                let v = if self.fade_out {
                    // `1 - t / duration`, kept at or above 0.
                    let r = 1.0 - f64::from(t) / f64::from(self.duration);
                    if r > 0.0 { r as f32 } else { 0.0 }
                } else {
                    let r = f64::from(t) / f64::from(self.duration);
                    if r > 1.0 { 1.0 } else { r as f32 }
                };
                let v = if v >= 1.0 { 1.0 } else { v };
                self.alpha = if v <= 0.0 { 0.0 } else { v };
            }
        }
        if !self.settled {
            if dt > MAX_DT {
                dt = MAX_DT;
            }
            match self.mode {
                Mode::Top => {
                    let mut r = self.target;
                    if self.extent[3] < self.target[3] {
                        let step = f64::from(self.target[3] - self.start) / SLIDE * f64::from(dt) + self.slide_rem;
                        let d = step.trunc() as i32;
                        self.slide_rem = step - f64::from(d);
                        r[3] = (self.extent[3] + d).min(self.target[3]);
                    } else {
                        self.settled = true;
                        self.slide_rem = 0.0;
                    }
                    self.set_extent(r);
                    self.top_height = self.extent[3];
                }
                Mode::Bottom => {
                    let mut r = self.target;
                    if self.target[1] < self.extent[1] {
                        let step = f64::from(self.target[1] - self.base) / SLIDE * f64::from(dt) + self.slide_rem;
                        let d = step.trunc() as i32;
                        self.slide_rem = step - f64::from(d);
                        r[1] = (self.extent[1] + d).max(self.target[1]);
                        r[3] = self.extent[3] - (r[1] - self.extent[1]);
                    } else {
                        self.settled = true;
                        self.slide_rem = 0.0;
                        notes.bottom_arrived = true;
                        r = self.target;
                    }
                    self.set_extent(r);
                    self.bottom_top = self.extent[1];
                }
                _ => {}
            }
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hd() -> Letterbox {
        Letterbox::new((1280, 720), 1.0)
    }

    /// 1280 x 720: the picture 1280 / 2.333 = 548.57 is 548 high, the bars share 172: 86 each.
    #[test]
    fn the_bars_share_what_the_cinematic_picture_leaves() {
        assert_eq!(bar((1280, 720)), 86);
        assert_eq!(bar((1920, 1080)), (1080 - (1920.0f64 / 2.3333330154418945) as i32) / 2);
        assert_eq!(bar((1920, 1080)), 129);
        // The picture's height is truncated before the half, and the half truncates too.
        assert_eq!(bar((800, 600)), (600 - 342) / 2);
        // A window shorter than the picture: the bar is negative.
        assert_eq!(bar((1280, 500)), (500 - 548) / 2);
    }

    #[test]
    fn the_top_bar_starts_closed_and_aims_at_the_bar() {
        let mut l = hd();
        l.top_bar();
        assert_eq!((l.mode, l.target, l.extent, l.start, l.top_height), (Mode::Top, [0, 0, 1280, 86], [0, 0, 1280, 0], 0, 0));
    }

    /// The bottom bar's target top is the smaller of `height - bar` and `height - 100 x scale`.
    #[test]
    fn the_bottom_bar_is_at_least_a_hundred_scaled_pixels_tall() {
        let mut l = hd();
        l.bottom_bar();
        // 720 - 86 = 634; 720 - 100 = 620 is above it: 620.
        assert_eq!((l.mode, l.target, l.extent, l.base, l.bottom_top), (Mode::Bottom, [0, 620, 1280, 86], [0, 720, 1280, 86], 720, 720));
        // A tall window with scale 2: 2160 high, 3840 wide: bar (2160 - 1645) / 2 = 257; 2160 - 257 = 1903 against
        // 2160 - 100 x 2 = 1960: the bar's own top wins.
        let mut big = Letterbox::new((3840, 2160), 1.0 + 0.5 * 2.0);
        big.bottom_bar();
        assert_eq!(bar((3840, 2160)), (2160 - (3840.0f64 / ASPECT) as i32) / 2);
        let want = (2160 - bar((3840, 2160))).min((2160.0 - 2.0 * 100.0) as i32);
        assert_eq!(big.target[1], want);
    }

    #[test]
    fn the_whole_window_fade_starts_clear_and_covers_the_window() {
        let mut l = hd();
        l.whole();
        assert_eq!((l.mode, l.alpha, l.extent), (Mode::Whole, 0.0, [0, 0, 1280, 720]));
        l.delay = 1.0;
        l.duration = 2.0;
        l.time = 0.5;
        l.set_panel_alpha();
        assert_eq!((l.delay, l.duration, l.time), (0.0, 0.0, 0.0));
        assert_eq!(hd().alpha, 1.0);
    }

    /// The top bar grows by `ftol((86 - 0) / 0.5 x dt)` of the frame (dt capped at 0.5): 172 x 0.25 = 43, then 43 more,
    /// until the extent reaches the target; the frame that finds it there settles.
    #[test]
    fn the_top_bar_slides_down_in_half_a_second() {
        let mut l = hd();
        l.top_bar();
        l.frame(0.25);
        assert_eq!((l.extent[3], l.settled, l.top_height), (43, false, 43));
        l.frame(0.25);
        assert_eq!(l.extent[3], 86);
        assert!(!l.settled);
        l.frame(0.016);
        assert!(l.settled);
        assert_eq!(l.extent, [0, 0, 1280, 86]);
        // A long frame counts as 0.5 seconds: the whole slide at once.
        let mut l = hd();
        l.top_bar();
        l.frame(30.0);
        assert_eq!(l.extent[3], 86);
    }

    /// The bottom bar's top rises by `ftol((620 - 720) / 0.5 x dt)` = -50 for dt 0.25, the height grows by it; arrival
    /// tells the in-game GUI and puts the extent at the target, whose height virtual method then makes the window's less its top.
    #[test]
    fn the_bottom_bar_slides_up_and_tells_the_gui_when_it_arrives() {
        let mut l = hd();
        l.bottom_bar();
        let n = l.frame(0.25);
        assert!(!n.bottom_arrived);
        // top 720 - 50 = 670; the height 86 + 50 = 136, then virtual method: 720 - 670 = 50.
        assert_eq!((l.extent[1], l.extent[3]), (670, 50));
        l.frame(0.25);
        assert_eq!(l.extent[1], 620);
        let n = l.frame(0.25);
        assert!(n.bottom_arrived && l.settled);
        assert_eq!(l.extent, [0, 620, 1280, 100]);
        assert_eq!(l.bottom_top, 620);
        // Once settled nothing moves and nothing is told again.
        assert_eq!(l.frame(0.25), Notes::default());
    }

    /// Mode 3's fade: it begins when `time` is above 0, waits `delay`, then the alpha is the share of `duration`
    /// (or what is left of it), clamped.
    #[test]
    fn the_fade_follows_its_delay_and_duration() {
        let mut l = hd();
        l.whole();
        l.delay = 1.0;
        l.duration = 2.0;
        l.time = 0.001;
        l.frame(0.5);
        // time 0.501 < delay: still clear.
        assert_eq!(l.alpha, 0.0);
        l.frame(1.0);
        // time 1.501, t 0.501 / 2.
        let t = (0.001f32 + 0.5 + 1.0) - 1.0;
        assert_eq!(l.alpha, (f64::from(t) / 2.0) as f32);
        l.frame(4.0);
        assert_eq!(l.alpha, 1.0);
        // A fade out: 1 - t / duration, down to 0.
        let mut o = hd();
        o.whole();
        o.fade_out = true;
        o.delay = 0.0;
        o.duration = 2.0;
        o.time = 0.001;
        o.frame(1.0);
        assert!((o.alpha - (1.0 - (1.001 / 2.0))).abs() < 1e-6);
        o.frame(4.0);
        assert_eq!(o.alpha, 0.0);
        // A frame of 5 seconds or more does not add to the time.
        let mut s = hd();
        s.whole();
        s.duration = 1.0;
        s.time = 0.5;
        s.frame(5.0);
        assert_eq!(s.time, 0.5);
        // A fade that has not begun (time 0) is left alone.
        let mut z = hd();
        z.whole();
        z.duration = 1.0;
        z.frame(1.0);
        assert_eq!(z.time, 0.0);
    }

    /// virtual method and : the corrections, and the target's reach while it slides.
    #[test]
    fn the_layouts_setter_raises_the_targets_reach_until_it_has_settled() {
        let mut t = hd();
        t.top_bar();
        t.layout(0, 40, 1280, 120);
        // The top bar's top is 0, the global the height; the target grows to 120.
        assert_eq!((t.top_height, t.target), (120, [0, 0, 1280, 120]));
        t.layout(0, 0, 1280, 50);
        assert_eq!(t.target[3], 120);
        let mut b = hd();
        b.bottom_bar();
        b.layout(0, 600, 1280, 50);
        // The height is the window's less the top; the top 600 is above the target's 620: it moves up, the height grows.
        assert_eq!((b.bottom_top, b.target), (600, [0, 600, 1280, 106]));
        // Settled: both become the rectangle.
        let mut s = hd();
        s.bottom_bar();
        s.settled = true;
        s.layout(5, 600, 1000, 7);
        assert_eq!((s.target, s.extent), ([5, 600, 1000, 120], [5, 600, 1000, 120]));
        // virtual method.
        let mut e = hd();
        e.top_bar();
        e.set_extent([1, 9, 2, 3]);
        assert_eq!(e.extent, [1, 0, 2, 3]);
        e.mode = Mode::Bottom;
        e.set_extent([1, 700, 2, 3]);
        assert_eq!(e.extent, [1, 700, 2, 20]);
    }

    /// Regression test for B-4D4 / T1-N1 letterbox freeze at 200-1000+ FPS (`FpsLimit=0`):
    /// small `dt` values where `difference / 0.5 * dt < 1.0` must accumulate sub-pixel progress
    /// and settle both top and bottom bars cleanly in ~0.5 s instead of truncating to 0 forever.
    #[test]
    fn high_fps_600hz_top_and_bottom_bars_slide_and_settle_in_half_a_second() {
        for fps in [240u32, 600, 1000] {
            let dt = 1.0 / fps as f32;
            let mut top = hd();
            top.top_bar();
            let mut bot = hd();
            bot.bottom_bar();
            let mut arrived = false;
            let max_frames = (fps as f32 * 0.65) as usize;
            for _ in 0..max_frames {
                top.frame(dt);
                if bot.frame(dt).bottom_arrived {
                    arrived = true;
                }
            }
            assert!(top.settled, "top bar stalled at {fps} fps: extent={:?} target={:?}", top.extent, top.target);
            assert!(bot.settled && arrived, "bottom bar stalled at {fps} fps: extent={:?} target={:?}", bot.extent, bot.target);
            assert_eq!(top.extent, [0, 0, 1280, 86]);
            assert_eq!(bot.extent, [0, 620, 1280, 100]);
        }
    }
}
