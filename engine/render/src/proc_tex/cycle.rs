//! CycleTIDTextureController: the flipbooks (`proceduretype cycle`, numx × numy frames).
//! Its frame steps by one when the time gathered since the last step passes 1 / fps, and the
//! time left over is dropped (not `time × fps`).

use super::{Base, Globals, Texture, scan_f32};
use crate::particles::x87::w;

#[derive(Clone, Debug, PartialEq)]
pub struct Cycle {
    pub base: Base,
    /// `fps` (1.0).
    pub fps: f32,
    /// : the frame shown.
    pub index: i32,
    /// : the seconds gathered since the last step.
    pub elapsed: f32,
}

impl Default for Cycle {
    fn default() -> Cycle {
        Cycle { base: Base::default(), fps: 1.0, index: 0, elapsed: 0.0 }
    }
}

impl Cycle {
    /// CycleTIDTextureController::ParseField: `fps`, then the base's keys.
    pub fn parse_field(&mut self, key: &str, rest: &str, rows: Option<&[Vec<f32>]>) {
        if key.eq_ignore_ascii_case("fps")
            && let Some(v) = scan_f32(rest)
        {
            self.fps = v;
        }
        self.base.parse_field(key, rest, rows);
    }

    /// CycleTIDTextureController::Control.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals) {
        if self.base.frame == g.frame {
            return;
        }
        self.base.frame = g.frame;
        self.elapsed = (w(self.elapsed) + w(g.dt)) as f32;
        if w(self.elapsed) > 1.0 / w(self.fps) {
            self.elapsed = 0.0;
            let frames = tex.frames_x().wrapping_mul(tex.frames_y());
            self.index = if frames == 0 { 0 } else { self.index.wrapping_add(1).wrapping_rem(frames) };
            tex.set_frame(self.index);
        }
    }
}
