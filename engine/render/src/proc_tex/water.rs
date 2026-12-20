//! A waterwidth × waterwidth grid of heights (+127, starting flat at 127) and velocities runs a
//! damped wave step every other frame: each cell's acceleration is the 3 × 3 neighbourhood's
//! height differences weighted by a kernel whose corners swing with two angles turning at
//! forcecyclespeed and anglecyclespeed degrees a second, less 0.025 × its velocity; a random
//! drop (rand % 127) lands each step. The heights are clamped to 40..215 (the velocity zeroed
//! there), sampled bilinearly into a texture-sized byte image, blurred
//! and coloured by Height2Channel or used as Distort's offsets.

use super::{Base, Globals, Rand, Texture, scan_f32, scan_int};
use crate::particles::x87::{frndint, ftol, w};
use crate::wind::cos_lut;

#[derive(Clone, Debug, PartialEq)]
pub struct Water {
    pub base: Base,
    pub grid_width: i32,
    pub grid_height: i32,
    pub heights: Vec<f32>,
    pub next: Vec<f32>,
    pub velocity: Vec<f32>,
    pub force_angle: f32,
    pub angle: f32,
    pub force_cycle_speed: f32,
    pub angle_cycle_speed: f32,
    pub image: Vec<u8>,
    pub image2: Vec<u8>,
    pub frames: i32,
    pub phase: i32,
}

impl Default for Water {
    fn default() -> Water {
        Water {
            base: Base::default(),
            grid_width: 31,
            grid_height: 31,
            heights: Vec::new(),
            next: Vec::new(),
            velocity: Vec::new(),
            force_angle: 0.0,
            angle: 0.0,
            force_cycle_speed: f32::from_bits(0x4265_2ee0),
            angle_cycle_speed: f32::from_bits(0x4037_58b3),
            image: Vec::new(),
            image2: Vec::new(),
            frames: 0,
            phase: 2,
        }
    }
}

const CORNERS: [f64; 4] = [0.785_398_185_253_143_3, 2.356_194_496_154_785, 3.926_990_985_870_361_3, 5.497_787_475_585_937_5];
/// : degrees per radian, as a float.
const DEGREES: f64 = 57.295_776_367_187_5;
const TWO_PI: f64 = 6.283_185_482_025_146_5;
/// (a double) and (a float): the longest step, 0.04 s as a float.
const MAX_STEP: f32 = 0.04;
const MAX_STEP_WIDE: f64 = 0.039_999_999_105_930_33;

impl Water {
    /// WaterTextureController::ParseField: the base's keys, then its own.
    pub fn parse_field(&mut self, key: &str, rest: &str, rows: Option<&[Vec<f32>]>) {
        self.base.parse_field(key, rest, rows);
        if key.eq_ignore_ascii_case("forcecyclespeed")
            && let Some(v) = scan_f32(rest)
        {
            self.force_cycle_speed = v;
        }
        if key.eq_ignore_ascii_case("anglecyclespeed")
            && let Some(v) = scan_f32(rest)
        {
            self.angle_cycle_speed = v;
        }
        if key.eq_ignore_ascii_case("waterwidth")
            && let Some(v) = scan_int(rest)
        {
            self.grid_width = v;
        }
        if key.eq_ignore_ascii_case("waterheight")
            && let Some(v) = scan_int(rest)
        {
            self.grid_height = v;
        }
    }

    /// WaterTextureController::Init.
    pub fn init(&mut self, tex: &mut dyn Texture) {
        self.frames = 0;
        let cells = (self.grid_width.wrapping_mul(self.grid_height)).max(0) as usize;
        if self.base.distort != 0 {
            self.base.set_image(tex);
        }
        self.velocity = vec![0.0; cells];
        self.heights = vec![127.0; cells];
        self.next = vec![0.0; cells];
        let size = (tex.width() * tex.height()).max(0) as usize;
        self.image = vec![0; size];
        self.image2 = vec![0; size];
        self.force_angle = 0.0;
        self.angle = 0.0;
    }

    /// WaterTextureController::Control.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &Globals, rand: &mut dyn Rand, shared: &mut [u8]) {
        if self.base.frame == g.frame {
            return;
        }
        self.base.frame = g.frame;
        if g.split == 0 {
            if self.frames % 2 != 0 {
                self.frames = self.frames.wrapping_add(1);
                return;
            }
            self.frames = 0;
        }
        self.phase = (self.phase.wrapping_add(1)).wrapping_rem(3);
        if self.phase == 0 || g.split == 0 {
            self.step(tex, g, rand);
        }
        if g.blur != 0 {
            let (tw, th) = (tex.width(), tex.height());
            if g.split == 0 {
                if g.shift_blur == 0 {
                    smooth(&mut self.image, tw, th, 1);
                } else {
                    shift_blur(&mut self.image, tw, th);
                }
            } else {
                split_blur(&mut self.image, &self.image2, tw, th, self.phase);
            }
        }
        if self.phase == 2 || g.split == 0 {
            if tex.bytes_per_pixel() != 1 {
                let colour = self.base.colour(tex, &self.image, shared);
                tex.rebuild(1, Some(&colour));
            } else {
                tex.rebuild(1, Some(&self.image));
            }
            self.frames = self.frames.wrapping_add(1);
        }
    }

    fn step(&mut self, tex: &mut dyn Texture, g: &Globals, rand: &mut dyn Rand) {
        let dt = if w(g.dt) < MAX_STEP_WIDE { g.dt } else { MAX_STEP };
        let step = (w(dt) * 1.0 * w(self.base.speed)) as f32;
        // Both the grid's sides are its width.
        let (cols, rows) = (self.grid_width, self.grid_width);
        self.force_angle = ((w(step) * w(self.force_cycle_speed)) / DEGREES + w(self.force_angle)) as f32;
        if w(self.force_angle) > TWO_PI {
            self.force_angle = (w(self.force_angle) - TWO_PI) as f32;
        }
        self.angle = ((w(step) * w(self.angle_cycle_speed)) / DEGREES + w(self.angle)) as f32;
        if w(self.angle) > TWO_PI {
            self.angle = (w(self.angle) - TWO_PI) as f32;
        }
        let swing = (w(cos_lut(self.force_angle)) * 0.25 + 0.200_000_002_980_232_24) as f32;
        let turn = (w(cos_lut(self.angle)) + 0.0) as f32;
        let mut k = [0.5f32, 1.0, 0.5, 1.0, 0.0, 1.0, 0.5, 1.0, 0.5];
        for (slot, offset) in [(0usize, CORNERS[0]), (2, CORNERS[1]), (8, CORNERS[2]), (6, CORNERS[3])] {
            let a = (w(turn) - offset) as f32;
            k[slot] = (w(cos_lut(a)) * w(swing) + w(k[slot])) as f32;
        }
        let image_w = tex.width();
        let gh = self.grid_height;
        let th = tex.height();
        let y_scale = (gh as f64 / th as f64) as f32;
        let gw = self.grid_width;
        let tw = tex.width();
        let x_scale = (gw as f64 / tw as f64) as f32;
        let at = |r: i32, c: i32| (r.wrapping_mul(cols).wrapping_add(c)) as usize;
        for y in 0..rows {
            for x in 0..cols {
                let mut accel = 0.0f32;
                let v = self.velocity[at(y, x)];
                let h = (w(self.heights[at(y, x)]) - 127.0) as f32;
                for i in 0..3 {
                    for j in 0..3 {
                        let r = (y + i - 1 + cols) % rows;
                        let c = (x + j - 1 + rows) % cols;
                        let d = if i == 1 && j == 1 { h } else { (-((w(self.heights[at(r, c)]) - 127.0) - w(h))) as f32 };
                        accel = (w(accel) - w(d) * 1.0 * w(k[(i * 3 + j) as usize])) as f32;
                    }
                }
                accel = (w(accel) - w(v) * w(0.025f32)) as f32;
                let height = ((w(v) * w(step) + w(h)) + w(accel) * 0.5 * w(step) * w(step)) as f32;
                self.velocity[at(y, x)] = (w(accel) * w(step) + w(v)) as f32;
                self.next[at(y, x)] = height;
            }
        }
        if g.drops != 0 {
            let r = rand.rand() % rows;
            let c = rand.rand() % cols;
            let add = (rand.rand() % 0x7f) as f32;
            let i = at(r, c);
            self.velocity[i] = (w(self.velocity[i]) + w(add)) as f32;
        }
        for y in 0..rows {
            for x in 0..cols {
                let i = at(y, x);
                let mut h = (w(self.next[i]) + 127.0) as f32;
                if h < 40.0 {
                    h = 40.0;
                    self.velocity[i] = 0.0;
                }
                if w(h) > 255.0 - 40.0 {
                    h = (255.0 - 40.0f64) as f32;
                    self.velocity[i] = 0.0;
                }
                self.heights[i] = h;
            }
        }
        let mut y = 0;
        while y < tex.height() {
            let fy = (w(y as f32) * w(y_scale)) as f32;
            for x in 0..image_w {
                let fx = (w(x as f32) * w(x_scale)) as f32;
                let v = bilinear(&self.heights, fx, fy, self.grid_width, self.grid_height);
                let byte = ftol(w(v)) as u8;
                let o = (y * image_w + x) as usize;
                if g.split == 0 {
                    self.image[o] = byte;
                } else {
                    self.image2[o] = byte;
                }
            }
            y += 1;
        }
        if g.split != 0 {
            let n = (tex.height() * image_w).max(0) as usize;
            self.image[..n].fill(0);
        }
    }
}

/// : a float grid sampled bilinearly at (x, y), the cell rounded from x − 0.5
/// (frndint) and the far neighbour wrapping; `stride` the grid's width, `rows` its height.
pub fn bilinear(grid: &[f32], x: f32, y: f32, stride: i32, rows: i32) -> f32 {
    let x0 = frndint(w((w(x) - 0.5) as f32));
    let y0 = frndint(w((w(y) - 0.5) as f32));
    let x1 = (x0.wrapping_add(1)) % stride;
    let y1 = (y0.wrapping_add(1)) % rows;
    let fx = (w(x) - x0 as f64) as f32;
    let fy = (w(y) - y0 as f64) as f32;
    let g = |r: i32, c: i32| w(grid.get(r.wrapping_mul(stride).wrapping_add(c) as usize).copied().unwrap_or(0.0));
    let top = ((1.0 - w(fx)) * g(y0, x0) + w(fx) * g(y0, x1)) as f32;
    let bottom = ((1.0 - w(fx)) * g(y1, x0) + w(fx) * g(y1, x1)) as f32;
    ((1.0 - w(fy)) * w(top) + w(fy) * w(bottom)) as f32
}

/// : each byte becomes its half plus an eighth of each edge neighbour (wrapping)
/// as shifts of the bytes, summed in a byte.
pub fn shift_blur(image: &mut [u8], width: i32, height: i32) {
    const SHIFT: [u8; 9] = [0, 3, 0, 3, 1, 3, 0, 3, 0];
    let size = (width * height).max(0) as usize;
    let mut out = vec![0u8; size];
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0u8;
            for i in 0..3 {
                for j in 0..3 {
                    if (j != 0 && j != 2) || (i != 0 && i != 2) {
                        let r = (y + height - 1 + i) % height;
                        let c = (x + width - 1 + j) % width;
                        sum = sum.wrapping_add(image[(r * width + c) as usize] >> SHIFT[(j + i * 3) as usize]);
                    }
                }
            }
            out[(y * width + x) as usize] = sum;
        }
    }
    image[..size].copy_from_slice(&out);
}

/// : a 3 × 3 weighted blur (0.025 corners, 0.1 edges, 0.5 centre), each term
/// truncated to a byte and summed in a byte, per channel.
pub fn smooth(image: &mut [u8], width: i32, height: i32, channels: i32) {
    const K: [f32; 9] = [0.025, 0.1, 0.025, 0.1, 0.5, 0.1, 0.025, 0.1, 0.025];
    let size = (width * height * channels).max(0) as usize;
    let mut out = vec![0u8; size];
    for y in 0..height {
        for x in 0..width {
            for i in 0..3 {
                for j in 0..3 {
                    for c in 0..channels {
                        let from = (((y + height - 1 + i) % height) * width + (x + width - 1 + j) % width) * channels + c;
                        let term = ftol(image[from as usize] as f64 * w(K[(i * 3 + j) as usize])) as u8;
                        let o = ((y * width + x) * channels + c) as usize;
                        out[o] = out[o].wrapping_add(term);
                    }
                }
            }
        }
    }
    image[..size].copy_from_slice(&out);
}

/// : the split mode's blur of a third of the rows (`phase`), adding to `image`
/// the 3 × 3 weights of table (0.1 edges, 0.5 centre) of `from`, each term truncated.
pub fn split_blur(image: &mut [u8], from: &[u8], width: i32, height: i32, phase: i32) {
    const K: [f32; 9] = [0.0, 0.1, 0.0, 0.1, 0.5, 0.1, 0.0, 0.1, 0.0];
    let mut y = (phase * height) / 3;
    while y < ((phase + 1) * height) / 3 {
        for x in 0..width {
            for i in 0..3 {
                for j in 0..3 {
                    if (j != 0 && j != 2) || (i != 0 && i != 2) {
                        let r = (y + height - 1 + i) % height;
                        let c = (x + width - 1 + j) % width;
                        let term = ftol(from[(r * width + c) as usize] as f64 * w(K[(j + i * 3) as usize])) as u8;
                        let o = (y * width + x) as usize;
                        image[o] = image[o].wrapping_add(term);
                    }
                }
            }
        }
        y += 1;
    }
}
