//! What the install uses (formats/tests/real_textures.rs `procedure_type_census`): cycle (304
//! TXI texts, the flipbooks), water (plc_frcdist01 and plc_water01b, in each texture pack)
//! dirty, dirty2 and dirty3 (the scene's dirtytex textures), random (filmnoisetex) and
//! ringtexdistort (distortiontex). Life, perlin, arturo and wave are in the engine but no shipped
//! TXI asks for them.

pub mod arturo;
pub mod cycle;
pub mod dirty;
pub mod life;
pub mod perlin;
pub mod random;
pub mod ringdistort;
pub mod run;
pub mod water;
pub mod wave;

use crate::particles::x87::{frndint, ftol, w};
use crate::wind::{cos_lut, sin_lut};

/// The texture a controller drives.
pub trait Texture {
    fn width(&mut self) -> i32;
    fn height(&mut self) -> i32;
    /// : bytes per pixel.
    fn bytes_per_pixel(&mut self) -> i32;
    fn pixels(&mut self) -> Option<&mut [u8]>;
    fn frames_x(&mut self) -> i32;
    fn frames_y(&mut self) -> i32;
    /// : shows flipbook frame `frame`.
    fn set_frame(&mut self, frame: i32);
    /// : rebuilds the texture from `pixels` (None: from its own)
    /// `mipmaps` the byte the controllers pass (1, the dirt's 0).
    fn rebuild(&mut self, mipmaps: u8, pixels: Option<&[u8]>);
    fn compressed(&mut self) -> u8;
    /// which LifeTextureController calls after its rebuild.
    fn after_rebuild(&mut self);
    fn set_width(&mut self, width: i32);
    fn set_height(&mut self, height: i32);
    fn set_depth(&mut self, depth: i32);
}

/// The globals the controllers read (and two Arturo writes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globals {
    /// : the frame counter.
    pub frame: i32,
    /// : the frame's seconds.
    pub dt: f32,
    /// (never written: 0): water's three-frame split.
    pub split: i32,
    /// (1): water and wave drop a random disturbance each frame.
    pub drops: i32,
    /// (1): water blurs its height image.
    pub blur: i32,
    pub shift_blur: i32,
    /// (1.0): the ring distortion's turn speed.
    pub ring_speed: f32,
    /// (-1): Arturo's phase, shared by all of them.
    pub arturo_phase: i32,
    /// (0.0): Arturo's clock, shared by all of them.
    pub arturo_clock: f32,
}

impl Default for Globals {
    fn default() -> Globals {
        Globals { frame: 0, dt: 0.1, split: 0, drops: 1, blur: 1, shift_blur: 1, ring_speed: 1.0, arturo_phase: -1, arturo_clock: 0.0 }
    }
}

/// The game's rand (the MSVC generator), drawn in the game's order.
pub trait Rand {
    fn rand(&mut self) -> i32;
}

impl Rand for crate::grass::MsvcRand {
    fn rand(&mut self) -> i32 {
        crate::grass::MsvcRand::rand(self)
    }
}

/// TextureController: what every controller shares.
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    /// : the frame counter it last ran on.
    pub frame: i32,
    /// `distort`: 0 builds the colour from the height (Height2Channel), else Distort.
    pub distort: i32,
    /// `distortangle` (1): Distort reads the height as an angle.
    pub distort_angle: i32,
    /// `distortionamplitude` (5.0).
    pub amplitude: f32,
    /// `speed` (1.0).
    pub speed: f32,
    pub channel_scale: Vec<f32>,
    pub channel_translate: Vec<f32>,
    /// : SetImage's copy of the texture's pixels (Distort's source).
    pub image: Option<Vec<u8>>,
}

impl Default for Base {
    fn default() -> Base {
        Base {
            frame: 0,
            distort: 0,
            distort_angle: 1,
            amplitude: 5.0,
            speed: 1.0,
            channel_scale: Vec::new(),
            channel_translate: Vec::new(),
            image: None,
        }
    }
}

/// Distort's buffer: 256 × 256 × 4 bytes, shared by every controller.
pub const DISTORT_BUFFER: usize = 0x40000;

/// `sscanf("%f")` into a float: the longest number at the start (strtod), as a double, then
/// rounded to float; None when there is none.
pub fn scan_f32(text: &str) -> Option<f32> {
    let t = text.trim_start();
    let b = t.as_bytes();
    let mut end = 0;
    if end < b.len() && (b[end] == b'+' || b[end] == b'-') {
        end += 1;
    }
    let digits_start = end;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    let mut digits = end - digits_start;
    if end < b.len() && b[end] == b'.' {
        end += 1;
        let f = end;
        while end < b.len() && b[end].is_ascii_digit() {
            end += 1;
        }
        digits += end - f;
    }
    if digits == 0 {
        return None;
    }
    if end < b.len() && (b[end] == b'e' || b[end] == b'E') {
        let mut e = end + 1;
        if e < b.len() && (b[e] == b'+' || b[e] == b'-') {
            e += 1;
        }
        let s = e;
        while e < b.len() && b[e].is_ascii_digit() {
            e += 1;
        }
        if e > s {
            end = e;
        }
    }
    t[..end].parse::<f64>().ok().map(|v| v as f32)
}

/// `sscanf("%d")`, with TRUE and FALSE.
pub fn scan_int(text: &str) -> Option<i32> {
    let t = text.trim_start();
    let b = t.as_bytes();
    let mut end = usize::from(!b.is_empty() && (b[0] == b'+' || b[0] == b'-'));
    let s = end;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    if end > s {
        // %d wraps like strtol's conversion to int does in the CRT (no overflow check here).
        return t[..end].parse::<i64>().ok().map(|v| v as i32);
    }
    let word = t.split_whitespace().next().unwrap_or("");
    if word.eq_ignore_ascii_case("TRUE") {
        Some(1)
    } else if word.eq_ignore_ascii_case("FALSE") {
        Some(0)
    } else {
        None
    }
}

/// The TXI lines a controller's ParseField reads, as `(first word, rest)` with the list keys'
/// rows (formats' Txi keeps `channelscale` and `channeltranslate` as lists).
impl Base {
    /// TextureController::ParseField for one TXI line (`key` the first word, `rest`
    /// the text after it). List keys take their rows from `rows`.
    pub fn parse_field(&mut self, key: &str, rest: &str, rows: Option<&[Vec<f32>]>) {
        let list = |rows: Option<&[Vec<f32>]>| -> Vec<f32> {
            rows.map(|r| r.iter().map(|row| row.first().copied().unwrap_or(0.0)).collect()).unwrap_or_default()
        };
        if key.eq_ignore_ascii_case("channelscale") {
            self.channel_scale = list(rows);
        }
        if key.eq_ignore_ascii_case("channeltranslate") {
            self.channel_translate = list(rows);
        }
        if key.eq_ignore_ascii_case("distort")
            && let Some(v) = scan_int(rest)
        {
            self.distort = v;
        }
        if key.eq_ignore_ascii_case("distortangle")
            && let Some(v) = scan_int(rest)
        {
            self.distort_angle = v;
        }
        if key.eq_ignore_ascii_case("distortionamplitude")
            && let Some(v) = scan_f32(rest)
        {
            self.amplitude = v;
        }
        if key.eq_ignore_ascii_case("speed")
            && let Some(v) = scan_f32(rest)
        {
            self.speed = v;
        }
        for (i, name) in ["channelscale0", "channelscale1", "channelscale2", "channelscale3"].iter().enumerate() {
            let v = if key.eq_ignore_ascii_case(name) { scan_f32(rest).unwrap_or(-1.0) } else { -1.0 };
            if v >= 0.0 {
                if self.channel_scale.is_empty() {
                    self.channel_scale = vec![1.0; 4];
                }
                set_at(&mut self.channel_scale, i, v);
            }
        }
        for (i, name) in ["channeltranslate0", "channeltranslate1", "channeltranslate2", "channeltranslate3"].iter().enumerate() {
            let v = if key.eq_ignore_ascii_case(name) { scan_f32(rest).unwrap_or(-1.0) } else { -1.0 };
            if v >= 0.0 {
                if self.channel_translate.is_empty() {
                    self.channel_translate = vec![1.0; 4];
                }
                set_at(&mut self.channel_translate, i, v);
            }
        }
    }

    /// TextureController::SetImage: a copy of the texture's pixels for Distort.
    pub fn set_image(&mut self, tex: &mut dyn Texture) {
        let size = (tex.width() * tex.height() * tex.bytes_per_pixel()).max(0) as usize;
        let mut copy = vec![0u8; size];
        if let Some(p) = tex.pixels() {
            let n = size.min(p.len());
            copy[..n].copy_from_slice(&p[..n]);
        }
        self.image = Some(copy);
    }

    /// TextureController::Distort: each pixel copied from SetImage's image at an
    /// offset the height byte gives, into the shared buffer. With
    /// `distortangle` the byte is an angle (k × 2π/256) and the offset (cos, sin) × amplitude
    /// without, both offsets are ((h − 127) / 128) × amplitude. The image wraps by masking with
    /// width − 1 and height − 1 (powers of two).
    pub fn distort(&self, tex: &mut dyn Texture, heights: &[u8], out: &mut [u8]) {
        let bpp = tex.bytes_per_pixel().max(0) as usize;
        let width = tex.width();
        let height = tex.height();
        let empty = Vec::new();
        let image = self.image.as_ref().unwrap_or(&empty);
        let amplitude = w(self.amplitude);
        for y in 0..height {
            for x in 0..width {
                let h = heights[(y * width + x) as usize];
                let (row, col) = if self.distort_angle != 0 {
                    let angle = (w(h as i32 as f32) * 0.024_543_693_289_160_73) as f32;
                    let dy = frndint(w((w(cos_lut(angle)) * amplitude - 0.5) as f32));
                    let dx = frndint(w((w(sin_lut(angle)) * amplitude - 0.5) as f32));
                    ((y.wrapping_add(height).wrapping_add(dy)) & (height - 1), (x.wrapping_add(width).wrapping_add(dx)) & (width - 1))
                } else {
                    let f = ((h as i32 - 0x7f) as f64 / 128.0) as f32;
                    let dy = frndint(w((w(f) * amplitude - 0.5) as f32));
                    let dx = frndint(w((w(f) * amplitude - 0.5) as f32));
                    (y.wrapping_add(dy) & (height - 1), x.wrapping_add(dx) & (width - 1))
                };
                let from = ((row * width + col) as usize).wrapping_mul(bpp);
                let to = ((y * width + x) as usize) * bpp;
                for k in 0..bpp {
                    let v = image.get(from.wrapping_add(k)).copied().unwrap_or(0);
                    if let Some(o) = out.get_mut(to + k) {
                        *o = v;
                    }
                }
            }
        }
    }

    pub fn height_to_channel(&self, tex: &mut dyn Texture, heights: &[u8], out: &mut [u8]) {
        let height = tex.height();
        let width = tex.width();
        let bpp = tex.bytes_per_pixel();
        let scale = |i: i32| if i < self.channel_scale.len() as i32 { self.channel_scale[i as usize] } else { 1.0 };
        let translate = |i: i32| if i < self.channel_translate.len() as i32 { self.channel_translate[i as usize] } else { 0.0 };
        let trunc_byte = |x: f64| ftol(x) as u8;
        for y in 0..height {
            for x in 0..width {
                let p = y * width + x;
                if bpp == 4 {
                    let h = heights[p as usize];
                    for k in 0..4 {
                        let o = (p * 4 + k) as usize;
                        let (s, t) = (scale(k), translate(k));
                        out[o] = 0;
                        if s > 0.0 {
                            out[o] = out[o].wrapping_add(trunc_byte(h as f64 * w(s)));
                        }
                        if t > 0.0 {
                            out[o] = out[o].wrapping_add(trunc_byte(w(t) * 255.0));
                        }
                    }
                } else {
                    let h = (heights[p as usize] >> 4) as i32;
                    for k in 0..bpp {
                        let o = (p * bpp + k) as usize;
                        let (s, t) = (scale(k * 2), translate(k * 2));
                        out[o] = 0;
                        if s > 0.0 {
                            out[o] = out[o].wrapping_add(trunc_byte(h as f64 * w(s))) & 0xf;
                        }
                        if t > 0.0 {
                            out[o] = out[o].wrapping_add(trunc_byte(w(t) * 15.0)) & 0xf;
                        }
                        let (s, t) = (scale(k * 2 + 1), translate(k * 2 + 1));
                        if s > 0.0 {
                            out[o] = out[o].wrapping_add(trunc_byte(h as f64 * w(s)) << 4) & 0xf0;
                        }
                        if t > 0.0 {
                            out[o] = out[o].wrapping_add(trunc_byte(w(t) * 15.0) << 4) & 0xf0;
                        }
                    }
                }
            }
        }
    }

    /// The step every generator ends with: the height image turned into the texture's pixels
    /// (Height2Channel into a fresh block, or Distort into the shared buffer) and handed to the
    /// texture. A texture of one byte per pixel takes the heights as they are (water's path).
    fn colour(&self, tex: &mut dyn Texture, heights: &[u8], shared: &mut [u8]) -> Vec<u8> {
        if self.distort == 0 {
            let size = (tex.width() * tex.height() * tex.bytes_per_pixel()).max(0) as usize;
            let mut out = vec![0u8; size];
            self.height_to_channel(tex, heights, &mut out);
            out
        } else {
            self.distort(tex, heights, shared);
            let size = (tex.width() * tex.height() * tex.bytes_per_pixel()).max(0) as usize;
            shared[..size.min(shared.len())].to_vec()
        }
    }
}

fn set_at(list: &mut Vec<f32>, i: usize, v: f32) {
    if list.len() <= i {
        list.resize(i + 1, 1.0);
    }
    list[i] = v;
}

/// A controller of any kind, as CAurTextureBasic::ParseField makes them by `proceduretype`
/// (strcmp: the name's case matters).
#[derive(Clone, Debug, PartialEq)]
pub enum Controller {
    Dirty(dirty::Dirty),
    Water(water::Water),
    Life(life::Life),
    Perlin(perlin::Perlin),
    Arturo(arturo::Arturo),
    Wave(wave::Wave),
    Cycle(cycle::Cycle),
    Random(random::Random),
    RingDistort(ringdistort::RingDistort),
}

impl Controller {
    /// The controller a `proceduretype` value makes, or None.
    pub fn new(kind: &str) -> Option<Controller> {
        Some(match kind {
            "dirty" => Controller::Dirty(dirty::Dirty::new(0)),
            "dirty2" => Controller::Dirty(dirty::Dirty::new(1)),
            "dirty3" => Controller::Dirty(dirty::Dirty::new(2)),
            "water" => Controller::Water(water::Water::default()),
            "life" => Controller::Life(life::Life::default()),
            "perlin" => Controller::Perlin(perlin::Perlin::default()),
            "arturo" => Controller::Arturo(arturo::Arturo::default()),
            "wave" => Controller::Wave(wave::Wave::default()),
            "cycle" => Controller::Cycle(cycle::Cycle::default()),
            "random" => Controller::Random(random::Random::default()),
            "ringtexdistort" => Controller::RingDistort(ringdistort::RingDistort::default()),
            _ => return None,
        })
    }

    /// The controller a texture's TXI makes, with every line after `proceduretype` passed to its
    /// ParseField (the lines before it went to no controller yet).
    pub fn from_txi(text: &str) -> Option<Controller> {
        let mut controller: Option<Controller> = None;
        for line in &tsl_formats::txi::lines(text) {
            let rows = match line {
                tsl_formats::txi::Line::Field(..) => None,
                tsl_formats::txi::Line::List(_, rows) => Some(rows.as_slice()),
            };
            let (key, rest) = match line {
                tsl_formats::txi::Line::Field(k, v) => (k.as_str(), v.as_str()),
                tsl_formats::txi::Line::List(k, _) => (k.as_str(), ""),
            };
            if key.eq_ignore_ascii_case("proceduretype") {
                let kind = rest.split_whitespace().next().unwrap_or("");
                if !kind.is_empty() {
                    controller = Controller::new(kind);
                }
            }
            if let Some(c) = controller.as_mut() {
                c.parse_field(key, rest, rows);
            }
        }
        controller
    }

    pub fn base(&self) -> &Base {
        match self {
            Controller::Dirty(c) => &c.base,
            Controller::Water(c) => &c.base,
            Controller::Life(c) => &c.base,
            Controller::Perlin(c) => &c.base,
            Controller::Arturo(c) => &c.base,
            Controller::Wave(c) => &c.base,
            Controller::Cycle(c) => &c.base,
            Controller::Random(c) => &c.base,
            Controller::RingDistort(c) => &c.base,
        }
    }

    /// The ParseField virtual.
    pub fn parse_field(&mut self, key: &str, rest: &str, rows: Option<&[Vec<f32>]>) {
        match self {
            Controller::Dirty(c) => c.base.parse_field(key, rest, rows),
            Controller::Water(c) => c.parse_field(key, rest, rows),
            Controller::Life(c) => c.base.parse_field(key, rest, rows),
            Controller::Perlin(c) => c.base.parse_field(key, rest, rows),
            Controller::Arturo(c) => c.parse_field(key, rest, rows),
            Controller::Wave(c) => c.base.parse_field(key, rest, rows),
            Controller::Cycle(c) => c.parse_field(key, rest, rows),
            Controller::Random(c) => c.base.parse_field(key, rest, rows),
            Controller::RingDistort(c) => c.base.parse_field(key, rest, rows),
        }
    }

    /// The Init virtual, which the texture's build calls. The dirt's
    /// reads the area's dirt settings: `dirt` (None: no module, the default 16-texel grey).
    pub fn init(&mut self, tex: &mut dyn Texture, g: &mut Globals, rand: &mut dyn Rand, dirt: Option<dirty::DirtSettings>) {
        match self {
            Controller::Dirty(c) => c.init(tex, rand, dirt),
            Controller::Water(c) => c.init(tex),
            Controller::Life(c) => c.init(tex, rand),
            Controller::Perlin(c) => c.init(tex, rand),
            Controller::Arturo(c) => c.init(tex, g, rand),
            Controller::Wave(c) => c.init(tex, rand),
            Controller::Cycle(_) => {}
            Controller::Random(c) => c.init(tex),
            Controller::RingDistort(c) => c.init(tex),
        }
    }

    /// The Control virtual, once per drawn frame.
    pub fn control(&mut self, tex: &mut dyn Texture, g: &mut Globals, rand: &mut dyn Rand, shared: &mut [u8]) {
        match self {
            Controller::Dirty(c) => c.control(g),
            Controller::Water(c) => c.control(tex, g, rand, shared),
            Controller::Life(c) => c.control(tex, g),
            Controller::Perlin(c) => c.control(tex, g, rand, shared),
            Controller::Arturo(c) => c.control(tex, g, rand, shared),
            Controller::Wave(c) => c.control(tex, g, rand, shared),
            Controller::Cycle(c) => c.control(tex, g),
            Controller::Random(c) => c.control(tex, g, rand, shared),
            Controller::RingDistort(c) => c.control(tex, g),
        }
    }
}

/// TextureController::IsLinear: 0 for every controller but the ring distortion's
pub fn is_linear(c: &Controller) -> bool {
    matches!(c, Controller::RingDistort(_))
}

#[cfg(test)]
mod tests;
