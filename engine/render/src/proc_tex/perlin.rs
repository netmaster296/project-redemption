//! The noise is a sum of octaves: random byte images 4, 8, 16,... texels square, each sampled
//! bilinearly over the whole image and added around 127. The controller fades from one noise
//! image to the next four times a second and builds a new one at each crossing.

use super::{Base, Globals, Rand, Texture};
use crate::particles::x87::{frndint, ftol, w};

/// ImageInterpolate: a byte image sampled bilinearly at (x, y) (floor, the far
/// neighbour wrapping by `stride` and `rows`), rounded half to even.
pub fn interpolate(image: &[u8], x: f32, y: f32, stride: i32, rows: i32) -> u8 {
    let x0 = ftol(w(w(x).floor() as f32));
    let y0 = ftol(w(w(y).floor() as f32));
    let x1 = (x0.wrapping_add(1)) % stride;
    let y1 = (y0.wrapping_add(1)) % rows;
    let fx = (w(x) - x0 as f64) as f32;
    let fy = (w(y) - y0 as f64) as f32;
    let p = |r: i32, c: i32| image.get(r.wrapping_mul(stride).wrapping_add(c) as usize).copied().unwrap_or(0) as f64;
    let top = ((1.0 - w(fx)) * p(y0, x0) + p(y0, x1) * w(fx)) as f32;
    let bottom = ((1.0 - w(fx)) * p(y1, x0) + p(y1, x1) * w(fx)) as f32;
    let v = ((1.0 - w(fy)) * w(top) + w(fy) * w(bottom)) as f32;
    frndint(w(v)) as u8
}

/// ImageBuildPerlin: an n × n image of `127 + (rand % 128 − 64) × amplitude`
/// truncated.
pub fn build_octave(n: i32, amplitude: f32, rand: &mut dyn Rand) -> Vec<u8> {
    let count = n.wrapping_mul(n).max(0) as usize;
    (0..count).map(|_| ftol(((rand.rand() % 128) - 0x40) as f64 * w(amplitude) + 127.0) as u8).collect()
}

/// : an n × n image of `(rand % modulus) × amplitude + add`, truncated (0 and no
/// draw when `modulus` is 0): the dirt's octaves.
pub fn build_octave_mod(n: i32, amplitude: f32, modulus: i32, add: i32, rand: &mut dyn Rand) -> Vec<u8> {
    let count = n.wrapping_mul(n).max(0) as usize;
    (0..count)
        .map(|_| if modulus == 0 { 0 } else { ftol((rand.rand() % modulus) as f64 * w(amplitude) + add as f64) as u8 })
        .collect()
}

/// ImageGetPerlinPixel: the octaves (`first` texels square, doubling) sampled at
/// (row, column) of an n-texel image and summed around 127.
pub fn pixel(octaves: &[Vec<u8>], row: i32, col: i32, first: i32, n: i32) -> u8 {
    let mut size = first;
    let mut sum: i32 = 0;
    let u = (row as f64 / n as f64) as f32;
    let v = (col as f64 / n as f64) as f32;
    for octave in octaves {
        let y = (w(size as f32) * w(v)) as f32;
        let x = (w(size as f32) * w(u)) as f32;
        let s = interpolate(octave, x, y, size, size);
        sum = sum.wrapping_sub(0x7f).wrapping_add(s as i32);
        size = size.wrapping_shl(1);
    }
    ((sum & 0xff) + 0x7f) as u8
}

/// The octave count both builders use: one more for each doubling of 4 that fits in `n`.
pub fn octave_count(n: i32) -> i32 {
    let mut count = 1;
    while 4i32.wrapping_shl(count as u32) <= n {
        count += 1;
    }
    count
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Perlin {
    pub base: Base,
    pub from: Vec<u8>,
    pub to: Vec<u8>,
    /// : the fade (0..1).
    pub fade: f32,
}

impl Perlin {
    /// PerlinTextureController::BuildPerlinImage: an n × n noise image.
    pub fn build(image: &mut [u8], n: i32, rand: &mut dyn Rand) {
        let count = octave_count(n);
        let mut octaves = Vec::with_capacity(count as usize);
        let mut size = 4;
        let mut amplitude = 1.0f32;
        for _ in 0..count {
            octaves.push(build_octave(size, amplitude, rand));
            size <<= 1;
            amplitude = (w(amplitude) * 0.5) as f32;
        }
        for r in 0..n {
            for c in 0..n {
                if let Some(p) = image.get_mut((r * n + c) as usize) {
                    *p = pixel(&octaves, r, c, 4, n);
                }
            }
        }
    }

    /// PerlinTextureController::Init.
    pub fn init(&mut self, tex: &mut dyn Texture, rand: &mut dyn Rand) {
        if self.base.distort != 0 {
            self.base.set_image(tex);
        }
        self.fade = 0.0;
        let size = (tex.width() * tex.height()).max(0) as usize;
        self.from = vec![0; size];
        self.to = vec![0; size];
        let n = tex.width();
        Perlin::build(&mut self.from, n, rand);
        let n = tex.width();
        Perlin::build(&mut self.to, n, rand);
    }

    /// PerlinTextureController::Control.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals, rand: &mut dyn Rand, shared: &mut [u8]) {
        if self.base.frame == g.frame {
            return;
        }
        self.base.frame = g.frame;
        let size = (tex.width().wrapping_mul(tex.width())).max(0) as usize;
        self.fade = (w(g.dt) * 4.0 + w(self.fade)) as f32;
        if w(self.fade) > 1.0 {
            let n = size.min(self.from.len()).min(self.to.len());
            self.from[..n].copy_from_slice(&self.to[..n]);
            let width = tex.width();
            Perlin::build(&mut self.to, width, rand);
            while w(self.fade) >= 1.0 {
                self.fade = (w(self.fade) - 1.0) as f32;
            }
        }
        let t = w(self.fade);
        let heights: Vec<u8> = (0..size)
            .map(|i| {
                let a = self.from.get(i).copied().unwrap_or(0) as f64;
                let b = self.to.get(i).copied().unwrap_or(0) as f64;
                ftol((1.0 - t) * a + t * b) as u8
            })
            .collect();
        tex.pixels();
        let colour = self.base.colour(tex, &heights, shared);
        tex.rebuild(1, Some(&colour));
    }
}
