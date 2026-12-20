//! - first call (the stamp is 0, so no wait and no fade out): the panel's alpha 0, the
//! background set to "legal" and, the resref
//! being valid, the fade in: each frame (UpdateScreen, a 20 ms sleep) the alpha's running sum
//! rises by the milliseconds that passed over 250, until it reaches 0.99; the stamp is then
//! the time
//! - second call (the stamp is set): waits until the stamp + 2000 ms (50 ms sleeps), then the fade
//! out: from the alpha it stands at, minus the milliseconds over 250 each frame, while it is
//! above 0.01; the alpha 0, the background cleared (an empty resref is not valid: no fade in).
//!
//! `Timeline` is those loops, advanced by the frames' times; the screen writes its alpha to the
//! panel, which the framework's panel draw uses.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{manager, panel};
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_menu::put_extent;

const F_ADD_PANEL: u32 = 0x0041_0530;
const F_SET_BACKGROUND: u32 = 0x0040_f390;
const F_SET_EXTENT: u32 = 0x0040_e980;

/// The picture BeginIntro passes.
pub const PICTURE: &str = "legal";
/// The constructor's second argument: how long the picture holds, ms.
pub const HOLD_MS: f64 = 2000.0;
/// The fade's rate: the alpha moves by the milliseconds over this.
pub const FADE_MS: f64 = 250.0;
/// The fade in ends when its running sum reaches this.
pub const FADE_IN_END: f32 = 0.99;
/// The fade out ends when its running sum is no longer above this.
pub const FADE_OUT_END: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// 's loop.
    FadeIn,
    /// The wait for stamp + 2000 ms.
    Hold,
    /// The second call's fade out.
    FadeOut,
    Over,
}

/// The two calls' loops, stepped by frame times in milliseconds.
#[derive(Clone, Debug)]
pub struct Timeline {
    stage: Stage,
    /// local_c: the running sum of the fade loops.
    sum: f32,
    held: f64,
    /// The panel's alpha.
    pub alpha: f32,
    /// Whether the first pass of the current fade has run (its time difference is 0).
    started: bool,
}

impl Default for Timeline {
    fn default() -> Self {
        Timeline { stage: Stage::FadeIn, sum: 0.0, held: 0.0, alpha: 0.0, started: false }
    }
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

impl Timeline {
    /// One frame of `dt` milliseconds (the low-resolution timer's difference). Returns whether
    /// the screen is still up.
    pub fn advance(&mut self, dt: f64) -> bool {
        match self.stage {
            Stage::FadeIn => {
                // The first pass of the loop has a difference of 0 (both timer reads are one).
                let d = if self.started { dt } else { 0.0 };
                self.started = true;
                self.sum = (f64::from(self.sum) + d / FADE_MS) as f32;
                self.alpha = clamp01(self.sum);
                if self.sum >= FADE_IN_END {
                    self.stage = Stage::Hold;
                    self.held = 0.0;
                }
            }
            Stage::Hold => {
                self.held += dt;
                if self.held >= HOLD_MS {
                    // local_c starts from the alpha it stands at.
                    self.sum = self.alpha;
                    self.stage = Stage::FadeOut;
                    self.started = false;
                }
            }
            Stage::FadeOut => {
                if self.sum > FADE_OUT_END {
                    let d = if self.started { dt } else { 0.0 };
                    self.started = true;
                    self.sum = (f64::from(self.sum) - d / FADE_MS) as f32;
                    self.alpha = clamp01(self.sum);
                }
                if self.sum <= FADE_OUT_END {
                    self.alpha = 0.0;
                    self.stage = Stage::Over;
                }
            }
            Stage::Over => {}
        }
        self.stage != Stage::Over
    }
}

/// The panel built as the constructor does, with the picture as its background, and added.
pub fn build(w: &mut MemWorld<ResHost>) -> Res<u32> {
    let m = w.manager;
    let p = w.new_panel()?;
    let width = i32::from(w.r16(m + manager::WIDTH)? as i16);
    let height = i32::from(w.r16(m + manager::HEIGHT)? as i16);
    let e = put_extent(w, [0, 0, width, height])?;
    w.tcall(F_SET_EXTENT, p, &[e])?;
    w.reset_scratch();
    // : the alpha 0, the background, the border's fill style 2.
    w.w32(p + panel::ALPHA, 0f32.to_bits())?;
    if w.host.texture_exists(PICTURE) {
        let r = w.scratch(16)?;
        w.write(r, &tsl_gui::funcs::draw::resref_of(PICTURE.as_bytes()))?;
        w.tcall(F_SET_BACKGROUND, p, &[r])?;
        w.reset_scratch();
    }
    let border = w.r32(p + panel::BORDER)?;
    if border != 0 {
        let at = border + 0x34;
        let old = w.r32(at)?;
        w.w32(at, (old & !3) | 2)?;
    }
    w.tcall(F_ADD_PANEL, m, &[p, 1, 1])?;
    w.reset_scratch();
    Ok(p)
}

/// Writes the alpha the timeline has reached to the panel.
pub fn set_alpha(w: &mut MemWorld<ResHost>, p: u32, alpha: f32) -> Res<()> {
    w.w32(p + panel::ALPHA, alpha.to_bits())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the loops at frames of `frame_ms`; (when the fade in ended, when the hold ended, the
    /// end) in ms, and the peak alpha.
    fn run(frame_ms: f64) -> (f64, f64, f64, f32) {
        let mut t = Timeline::default();
        let (mut now, mut peak) = (0.0, 0.0f32);
        let (mut faded_in, mut held) = (None, None);
        while t.advance(frame_ms) {
            now += frame_ms;
            peak = peak.max(t.alpha);
            if faded_in.is_none() && t.stage == Stage::Hold {
                faded_in = Some(now);
            }
            if held.is_none() && t.stage == Stage::FadeOut {
                held = Some(now);
            }
            assert!(now < 10_000.0, "never ends");
        }
        (faded_in.unwrap_or(0.0), held.unwrap_or(0.0), now, peak)
    }

    /// : the picture is "legal", it holds 2000 ms after the fade in, the fades run at
    /// 1/250 per millisecond to 0.99 and from there to 0.01, and the screen ends with the alpha 0.
    #[test]
    fn it_fades_in_holds_two_seconds_and_fades_out() {
        assert_eq!(PICTURE, "legal");
        let (faded_in, held, end, peak) = run(10.0);
        // The first pass adds nothing: 0.99 x 250 = 247.5 ms needs 25 more passes of 10 ms.
        assert!((faded_in - 260.0).abs() < 1e-6, "{faded_in}");
        assert!((held - faded_in - 2000.0).abs() < 1e-6, "{}", held - faded_in);
        // From 0.99 down to 0.01 takes 0.98 x 250 = 245 ms, to the frame.
        assert!(end - held >= 240.0 && end - held <= 265.0, "{}", end - held);
        assert!((0.99..=1.0).contains(&peak), "{peak}");
        let mut t = Timeline::default();
        while t.advance(10.0) {}
        assert_eq!(t.alpha, 0.0);
        assert_eq!(t.stage, Stage::Over);
    }

    /// The alpha follows the sum of the elapsed time over 250 and never leaves 0..1.
    #[test]
    fn the_alpha_is_the_clamped_running_sum() {
        let mut t = Timeline::default();
        t.advance(16.0);
        assert_eq!(t.alpha, 0.0, "the loop's first pass has a difference of 0");
        t.advance(25.0);
        assert!((t.alpha - 0.1).abs() < 1e-6);
        t.advance(1000.0);
        assert_eq!(t.alpha, 1.0, "clamped at 1 by the loop's min");
        assert_eq!(t.stage, Stage::Hold);
    }
}
