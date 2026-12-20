//! ArturoTextureController (`proceduretype arturo`, which no shipped TXI uses; plc_water01b
//! names its arturowidth and arturoheight but is water): a small wave grid (arturowidth ×
//! arturoheight, starting as a ring `127 sin((1 − r) π)`) stepped by BuildArturoImage when its
//! fade crosses 1, faded between the last two grids and sampled into the texture over three
//! frames (two halves of the rows, then the rebuild). Its clock and phase are globals
//! every Arturo texture shares, and it runs only on frames 0.03 s
//! apart.

use super::water::bilinear;
use super::{Base, Globals, Rand, Texture, scan_int};
use crate::particles::x87::{frndint, w};

#[derive(Clone, Debug, PartialEq)]
pub struct Arturo {
    pub base: Base,
    pub grid_width: i32,
    pub grid_height: i32,
    pub next: Vec<f32>,
    pub current: Vec<f32>,
    pub previous: Vec<f32>,
    /// : the fade.
    pub fade: f32,
    /// : the sampled image (texture width × height bytes).
    pub image: Vec<u8>,
}

impl Default for Arturo {
    fn default() -> Arturo {
        let base = Base { frame: -1, ..Base::default() };
        Arturo { base, grid_width: 15, grid_height: 15, next: Vec::new(), current: Vec::new(), previous: Vec::new(), fade: 0.0, image: Vec::new() }
    }
}

/// : π as a float, as a double.
const PI: f64 = 3.141_592_741_012_573_2;
/// : the step, 0.03 s as a float.
const STEP: f32 = 0.03;

impl Arturo {
    /// ArturoTextureController::ParseField: the base's keys, then its own.
    pub fn parse_field(&mut self, key: &str, rest: &str, rows: Option<&[Vec<f32>]>) {
        self.base.parse_field(key, rest, rows);
        if key.eq_ignore_ascii_case("arturowidth")
            && let Some(v) = scan_int(rest)
        {
            self.grid_width = v;
        }
        if key.eq_ignore_ascii_case("arturoheight")
            && let Some(v) = scan_int(rest)
        {
            self.grid_height = v;
        }
    }

    /// ArturoTextureController::Init.
    pub fn init(&mut self, tex: &mut dyn Texture, g: &mut Globals, rand: &mut dyn Rand) {
        let (wd, ht) = (tex.width(), tex.height());
        self.fade = 0.0;
        if self.base.distort != 0 {
            self.base.set_image(tex);
        }
        let cells = (self.grid_width.wrapping_mul(self.grid_height)).max(0) as usize;
        self.current = vec![0.0; cells];
        self.previous = vec![0.0; cells];
        self.next = vec![0.0; cells];
        self.image = vec![0; (wd * ht).max(0) as usize];
        for y in 0..self.grid_height {
            for x in 0..self.grid_width {
                let fx = ((x as f64 / self.grid_width as f64) * 2.0 - 1.0) as f32;
                let fy = ((y as f64 / self.grid_height as f64) * 2.0 - 1.0) as f32;
                let r2 = (w(fx) * w(fx) + w(fy) * w(fy)) as f32;
                let r = w(r2).sqrt() as f32;
                let t = (-w(r) + 1.0) as f32;
                let i = (y * self.grid_width + x) as usize;
                self.previous[i] = 0.0;
                let a = (w(t) * PI) as f32;
                let s = w(a).sin() as f32;
                self.current[i] = (w(s) * 127.0) as f32;
            }
        }
        self.build(rand, g.drops);
        self.build(rand, g.drops);
    }

    /// ArturoTextureController::BuildArturoImage: one wave step of the grid (the
    /// four neighbours' half less the previous), a drop of rand % 256 − 128 at a random cell
    /// clamped to −127..128.
    pub fn build(&mut self, rand: &mut dyn Rand, drops: i32) {
        let (gw, gh) = (self.grid_width, self.grid_height);
        let r1 = rand.rand();
        let r2 = rand.rand();
        let at = |y: i32, x: i32| (y * gw + x) as usize;
        for y in 0..gh {
            for x in 0..gw {
                let c = self.current[at(y, x)];
                let mut s = 0.0f32;
                for (ny, nx) in [(y, (x - 1 + gw) % gw), (y, (x + 1) % gw), ((y - 1 + gh) % gh, x), ((y + 1) % gh, x)] {
                    s = (w(s) + w(self.current[at(ny, nx)])) as f32;
                }
                s = (w(s) * 0.5) as f32;
                s = (w(s) - w(self.previous[at(y, x)])) as f32;
                let mut v = (w(c) * 0.0 + (1.0 - 0.0) * w(s)) as f32;
                if drops != 0 && y == r2 % gh && x == r1 % gw {
                    let d = (rand.rand() & 0xff) - 0x80;
                    v = (d as f64 + w(v)) as f32;
                }
                let t = w(v) + 127.0;
                let upper = if t > 255.0 { 255.0 } else { t };
                let clamped = if upper < 0.0 { 0.0 } else if t > 255.0 { 255.0 } else { t };
                self.next[at(y, x)] = (clamped - 127.0) as f32;
            }
        }
        self.previous.copy_from_slice(&self.current);
        self.current.copy_from_slice(&self.next);
    }

    /// ArturoTextureController::Control. The `!(a < b)` keeps the game's compare (a
    /// NaN clock returns).
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn control(&mut self, tex: &mut dyn Texture, g: &mut Globals, rand: &mut dyn Rand, shared: &mut [u8]) {
        g.arturo_clock = (w(g.arturo_clock) + w(g.dt)) as f32;
        if !(w(STEP) < w(g.arturo_clock)) {
            return;
        }
        let steps = w((w(g.arturo_clock) / w(STEP)) as f32).floor() as f32;
        g.arturo_clock = (w(g.arturo_clock) - w(STEP) * w(steps)) as f32;
        if self.base.frame == g.frame {
            return;
        }
        self.base.frame = g.frame;
        g.arturo_phase = (g.arturo_phase.wrapping_add(1)).wrapping_rem(3);
        let wd = tex.width();
        let ht = tex.height();
        if g.arturo_phase == 0 {
            self.fade = (w(g.dt) * w(self.base.speed) * (3.0 / 2.0) + w(self.fade)) as f32;
            if w(self.fade) > 1.0 {
                self.build(rand, g.drops);
                while w(self.fade) > 1.0 {
                    self.fade = (w(self.fade) - 1.0) as f32;
                }
            }
        }
        if self.base.distort != 0 && g.arturo_phase < 2 {
            let xs = (self.grid_width as f64 / wd as f64) as f32;
            let ys = (self.grid_height as f64 / ht as f64) as f32;
            let start = (ht / 2) * g.arturo_phase;
            let end = if g.arturo_phase == 1 { ht } else { (ht / 2) * (g.arturo_phase + 1) };
            let mut fx = 0.0f32;
            let mut fy = (start as f64 * w(ys)) as f32;
            for row in start..end {
                for col in 0..wd {
                    let a = bilinear(&self.previous, fx, fy, self.grid_width, self.grid_height);
                    let b = bilinear(&self.current, fx, fy, self.grid_width, self.grid_height);
                    let v = ((w(b) * w(self.fade) + w(a) * (1.0 - w(self.fade))) + 127.0) as f32;
                    if let Some(p) = self.image.get_mut((row * wd + col) as usize) {
                        *p = frndint(w(v)) as u8;
                    }
                    fx = (w(fx) + w(xs)) as f32;
                }
                fy = (w(fy) + w(ys)) as f32;
                fx = 0.0;
            }
        }
        if g.arturo_phase == 2 {
            if tex.compressed() == 1 {
                let image = self.image.clone();
                tex.rebuild(1, Some(&image));
            } else {
                let image = self.image.clone();
                let colour = self.base.colour(tex, &image, shared);
                tex.rebuild(1, Some(&colour));
            }
        }
    }
}
