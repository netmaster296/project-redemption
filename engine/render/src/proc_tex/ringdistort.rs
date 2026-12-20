//! RingDistortTextureController (`proceduretype ringtexdistort`: distortiontex, the scene's
//! distortion texture): rings out from the centre, each texel's red and green
//! `0.5 + 0.03 cos(60 r + 25 phase)` (r its distance from the centre in texture widths, the
//! cosine from the 32-step table), blue and alpha 255; the phase turns by × the
//! frame's seconds.

use super::{Base, Globals, Texture};
use crate::particles::x87::{ftol, w};
use crate::wind::cos_lut;

const AMPLITUDE: f32 = 0.03;
const RADIUS_SCALE: f32 = 60.0;
const PHASE_SCALE: f32 = 25.0;
/// : 2π as a float, as a double.
pub const TWO_PI: f64 = 6.283_185_482_025_146_5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RingDistort {
    pub base: Base,
    /// : the pixels (width × height × bytes per pixel); None before Init.
    pub pixels: Option<Vec<u8>>,
    /// : the phase.
    pub phase: f32,
}

impl RingDistort {
    /// (the Init slot).
    pub fn init(&mut self, tex: &mut dyn Texture) {
        let (wd, ht, bpp) = (tex.width(), tex.height(), tex.bytes_per_pixel());
        self.phase = 0.0;
        self.pixels = Some(vec![0; (wd * ht * bpp).max(0) as usize]);
    }

    /// (the Control slot). Four bytes a texel whatever the texture's size.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals) {
        if self.base.frame == g.frame || self.pixels.is_none() {
            return;
        }
        self.base.frame = g.frame;
        let (wd, ht) = (tex.width(), tex.height());
        tex.bytes_per_pixel();
        let inv = (1.0 / w(wd as f32)) as f32;
        let mut pixels = self.pixels.take().unwrap_or_default();
        let mut at = 0usize;
        for y in 0..ht {
            for x in 0..wd {
                let u = ((w(x as f32) + 1.0) * w(inv)) as f32;
                let v = ((w(y as f32) + 1.0) * w(inv)) as f32;
                let dy = (w(v) - 0.5) as f32;
                let dx = (w(u) - 0.5) as f32;
                let r2 = (w(dx) * w(dx) + w(dy) * w(dy)) as f32;
                let r = w(r2).sqrt() as f32;
                let angle = (w(r) * w(RADIUS_SCALE) + w(self.phase) * w(PHASE_SCALE)) as f32;
                let a = (w(cos_lut(angle)) * w(AMPLITUDE) + 0.5) as f32;
                let b = (w(cos_lut(angle)) * w(AMPLITUDE) + 0.5) as f32;
                let clamp = |c: f32| -> f32 {
                    let scaled = w(c) * 255.0;
                    let upper = if scaled > 255.0 { 255.0 } else { scaled };
                    let v = if upper < 0.0 { 0.0 } else if scaled > 255.0 { 255.0 } else { scaled };
                    v as f32
                };
                let (a, b) = (clamp(a), clamp(b));
                let (ba, bb) = (ftol(w(a)) as u8, ftol(w(b)) as u8);
                for (k, value) in [(2, 0xff), (1, bb), (0, ba), (3, 0xff)] {
                    if let Some(p) = pixels.get_mut(at + k) {
                        *p = value;
                    }
                }
                at += 4;
            }
        }
        tex.rebuild(1, Some(&pixels));
        self.pixels = Some(pixels);
        self.phase = (w(g.ring_speed) * w(g.dt) + w(self.phase)) as f32;
        while w(self.phase) > TWO_PI {
            self.phase = (w(self.phase) - TWO_PI) as f32;
        }
    }
}
