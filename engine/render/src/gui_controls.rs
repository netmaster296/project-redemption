//! - CSWGuiBlackenedLabel::Draw: the text drawn four times in black
//! one pixel off each diagonal, then in its own colour where it was ([`blackened_passes`])
//! feedback_play.rs draws the floaty texts through it over tsl-gui's label code.
//! - CSWGuiSpeedButton (hold to repeat: the pazaak screens' and the level up's arrows): the mouse
//! down sends the step event at once and arms the timer with the first delay; every Draw while
//! it holds the mouse takes the frame's time off the timer and sends
//! the step again each time it goes below zero, the repeat interval added back
//! ([`SpeedButton`]).

/// CSWGuiBlackenedLabel::Draw's text extents (x, y, w, h): the four black passes - (x-1, y+1),
/// (x+1, y+1), (x+1, y-1), (x-1, y-1) - and the extent it draws in its own colour (x, y).
pub fn blackened_passes(e: [i32; 4]) -> ([[i32; 4]; 4], [i32; 4]) {
    let [mut x, mut y, w, h] = e;
    x -= 1;
    y += 1;
    let mut passes = [[0; 4]; 4];
    for (i, (dx, dy)) in [(0, 0), (2, 0), (0, -2), (-2, 0)].into_iter().enumerate() {
        x += dx;
        y += dy;
        passes[i] = [x, y, w, h];
    }
    (passes, [x + 1, y + 1, w, h])
}

/// The black of the passes.
pub const BLACK: [f32; 3] = [0.0; 3];

/// The events a speed button sends its panel (virtual method(event, 1)): up with the left button
/// down with the right.
pub const STEP_UP: u32 = 0x16256;
pub const STEP_DOWN: u32 = 0x16257;

/// CSWGuiSpeedButton's own fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedButton {
    pub interval: f32,
    pub delay: f32,
    pub timer: f32,
    /// bit 0: the last press was the left button.
    pub flags: u32,
}

impl SpeedButton {
    /// HandleLMouseDown: bit 0 set, the control's own mouse down, STEP_UP sent, the
    /// timer armed.
    pub fn l_mouse_down(&mut self) -> u32 {
        self.flags |= 1;
        self.timer = self.delay;
        STEP_UP
    }

    /// HandleRMouseDown: bit 0 cleared, STEP_DOWN.
    pub fn r_mouse_down(&mut self) -> u32 {
        self.flags &= !1;
        self.timer = self.delay;
        STEP_DOWN
    }

    /// Draw after CSWGuiButton::Draw: while it holds the mouse, the timer less `dt`
    /// (stored as a float), then while it is below zero (a NaN ends it) the interval added back
    /// and the step sent again. An interval that can't bring the timer back would spin the game
    /// for ever; here it stops after the first step.
    pub fn draw(&mut self, dt: f32, captured: bool) -> Vec<u32> {
        let mut out = Vec::new();
        if !captured {
            return out;
        }
        self.timer -= dt;
        while self.timer < 0.0 {
            let before = self.timer;
            self.timer += self.interval;
            out.push(if self.flags & 1 != 0 { STEP_UP } else { STEP_DOWN });
            if self.timer.partial_cmp(&before) != Some(std::cmp::Ordering::Greater) {
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blackened_label_0x84c1e0_passes() {
        let (passes, own) = blackened_passes([10, 20, 100, 16]);
        assert_eq!(passes, [[9, 21, 100, 16], [11, 21, 100, 16], [11, 19, 100, 16], [9, 19, 100, 16]]);
        assert_eq!(own, [10, 20, 100, 16]);
    }

    #[test]
    fn speed_button_0x84dc60_0x84dd00_repeats_while_held() {
        let mut b = SpeedButton { interval: 0.1, delay: 0.5, timer: 3.0, flags: 0 };
        assert_eq!(b.l_mouse_down(), STEP_UP);
        assert_eq!((b.flags, b.timer), (1, 0.5));
        // Not the captured control: nothing.
        assert!(b.draw(1.0, false).is_empty());
        assert_eq!(b.timer, 0.5);
        assert!(b.draw(0.25, true).is_empty());
        // 0.25 - 0.3 < 0: once (the timer back to 0.05 - ...).
        assert_eq!(b.draw(0.3, true), vec![STEP_UP]);
        // A long frame: as many steps as intervals it spans (f32 steps, as the game stores them).
        let mut t = b.timer;
        t -= 0.35f32;
        let mut n = 0;
        while t < 0.0 {
            t += 0.1f32;
            n += 1;
        }
        assert_eq!(b.draw(0.35, true).len(), n);
        assert_eq!(b.timer, t);
        // The right button: down steps.
        assert_eq!(b.r_mouse_down(), STEP_DOWN);
        assert_eq!(b.flags, 0);
        assert_eq!(b.draw(0.55, true), vec![STEP_DOWN]);
        // A NaN frame ends the loop at once.
        let mut c = b;
        assert!(c.draw(f32::NAN, true).is_empty());
        // A zero interval: one step, not a hang.
        let mut d = SpeedButton { interval: 0.0, delay: 0.0, timer: 0.0, flags: 1 };
        assert_eq!(d.draw(1.0, true), vec![STEP_UP]);
    }
}
