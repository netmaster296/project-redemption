//! WaveTextureController (`proceduretype wave`, which no shipped TXI uses): a two-buffer wave
//! equation on a texture-sized grid (the next height `Σ kernel × current − previous`, the
//! kernel dt² on the edges and 2 − 4 dt² in the centre), a random drop each frame, the heights
//! clamped to 40..215 and truncated to bytes.

use super::{Base, Globals, Rand, Texture};
use crate::particles::x87::{ftol, w};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wave {
    pub base: Base,
    pub current: Vec<f32>,
    pub previous: Vec<f32>,
}

impl Wave {
    /// WaveTextureController::Init: the previous heights flat at 127, the current a
    /// random byte each (the texture's own pixels read first, then overwritten).
    pub fn init(&mut self, tex: &mut dyn Texture, rand: &mut dyn Rand) {
        let (wd, ht) = (tex.width(), tex.height());
        if self.base.distort != 0 {
            self.base.set_image(tex);
        }
        let n = (wd * ht).max(0) as usize;
        self.current = vec![0.0; n];
        self.previous = vec![0.0; n];
        let has_pixels = tex.pixels().is_some();
        for y in 0..ht {
            for x in 0..wd {
                let i = (y * wd + x) as usize;
                self.previous[i] = 127.0;
                if has_pixels {
                    tex.bytes_per_pixel();
                }
                self.current[i] = (rand.rand() & 0xff) as f32;
            }
        }
    }

    /// WaveTextureController::Control.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals, rand: &mut dyn Rand, shared: &mut [u8]) {
        if self.base.frame == g.frame {
            return;
        }
        self.base.frame = g.frame;
        let wd = tex.width();
        let ht = tex.height();
        let dt = if w(g.dt) < 0.039_999_999_105_930_33 { g.dt } else { 0.04 };
        let mut c = ((1.0 * w(dt)) / 1.0) as f32;
        c = (w(c) * w(c)) as f32;
        let centre = (2.0 - w(c) * 4.0) as f32;
        let k = [0.0, c, 0.0, c, centre, c, 0.0, c, 0.0];
        for y in 0..ht {
            for x in 0..wd {
                let mut sum = 0.0f32;
                for i in 0..3 {
                    for j in 0..3 {
                        let r = (y + i - 1 + wd) % ht;
                        let col = (x + j - 1 + ht) % wd;
                        let v = self.current.get((r * wd + col) as usize).copied().unwrap_or(0.0);
                        sum = (w(v) * w(k[(i * 3 + j) as usize]) + w(sum)) as f32;
                    }
                }
                let o = (y * wd + x) as usize;
                self.previous[o] = (w(sum) - w(self.previous[o])) as f32;
            }
        }
        std::mem::swap(&mut self.current, &mut self.previous);
        if g.drops != 0 {
            let r = rand.rand() % ht;
            let col = rand.rand() % wd;
            let add = (rand.rand() & 0x1f) as f32;
            let i = (r * wd + col) as usize;
            self.previous[i] = (w(self.previous[i]) + w(add)) as f32;
        }
        // Two compares, not clamp: a NaN height stays NaN as in the engine.
        #[allow(clippy::manual_clamp)]
        for v in self.current.iter_mut().take((wd * ht).max(0) as usize) {
            let mut h = *v;
            if h < 40.0 {
                h = 40.0;
            }
            if h > 215.0 {
                h = 215.0;
            }
            *v = h;
        }
        let heights: Vec<u8> = (0..(wd * ht).max(0) as usize).map(|i| ftol(w(self.current[i])) as u8).collect();
        tex.compressed();
        let colour = self.base.colour(tex, &heights, shared);
        tex.rebuild(1, Some(&colour));
    }
}
