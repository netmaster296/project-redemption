//! The frame-buffer effects other than the glow: the motion blur
//! (Force speed, the swoop race), the colour matrix (security cameras and free-look droids), the
//! scan noise, the video effects of videoeffects.2da (clairvoyance, Force sight, fury) and the
//! distortion over stencilled Gobs. The glow is src/glow.rs; the texture-combiner and pbuffer
//! versions are the code of GPUs without
//! ARB_fragment_program and are not ported.

use bytemuck::{Pod, Zeroable};
use tsl_formats::twoda::TwoDA;

use crate::fb_effects::{self as fb, EffectGlobals};
use crate::soft_shadows::SoftHost;

/// mask bits.
pub mod bits {
    pub const BIT1: u32 = 1;
    /// The glow (src/glow.rs).
    pub const GLOW: u32 = 2;
    /// The scan noise.
    pub const SCAN_NOISE: u32 = 4;
    /// The colour matrix; only (after the flares) tests it.
    pub const COLOUR_MATRIX: u32 = 8;
    /// The motion blur.
    pub const MOTION_BLUR: u32 = 0x10;
    /// The distortion, while > 0.
    pub const DISTORTION: u32 = 0x20;
    /// What virtual method passes without a distortion list.
    pub const SCENE: u32 = 0x1f;
}

/// The motion blur's factor at start: the 128 x 128 store counts
/// for this much of the next frame, the new frame for the rest.
pub const MOTION_BLUR_FACTOR: f32 = 0.98;
/// What Force speed and SWMG_SetSpeedBlurEffect (its default
/// when given no amount) set it to.
pub const FORCE_SPEED_BLUR_FACTOR: f32 = 0.75;
pub const STORE_SIZE: u32 = 128;
/// The scan noise texture's repeats down the screen.
pub const NOISE_TILE: f32 = 7.5;
/// The video effect's offset scale in T1.x and T2.y.
pub const VIDEO_K: f32 = 0.15625;
/// The video effect's quad reaches this far past every edge.
pub const VIDEO_MARGIN: f32 = 25.0;
/// Program 0x1024's env 7 alpha and its "oneHalf" (0.500001).
pub const VIDEO_ALPHA_BIAS: f32 = 0.5;
pub const VIDEO_ALPHA_CUT: f32 = 0.500001;
/// The distortion's offset is the normal's xy times the screen over this ( passes
/// width / 10.0 and height / 10.0 as T1.x and T2.y).
pub const DISTORTION_DIVISOR: f32 = 10.0;
/// The luminance weights of the colour matrix (doubles, : the floats
/// 0.3086, 0.6094 and 0.082 widened).
pub const LUMA: [f32; 3] = [0.3086, 0.6094, 0.082];

/// The overlay texture a fury level shows.
pub fn fury_texture(level: i16) -> &'static str {
    fb::fury_name(fb::fury_level(level)).1
}

/// One pass of the game's effects, in the order runs them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// : the store blended over the frame.
    MotionBlurBlend,
    /// : the frame stretched into the 128 x 128 store.
    Store,
    /// (bit 1): dead, never planned.
    Bit1,
    /// src/glow.rs.
    Glow,
    Distortion,
    /// `held` is its second argument (the noise's s held at 0).
    ScanNoise { held: bool },
    Clairvoyance,
    Fury,
    ColourMatrix,
}

/// The globals of the frame-buffer effects and the functions that set them.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameEffects {
    /// swkotor2.ini [Graphics Options] Frame Buffer (glow::frame_buffer_enabled).
    pub frame_buffer: bool,
    pub blur_on: bool,
    pub blur_script: bool,
    pub blur_option: bool,
    pub blur_factor: f32,
    /// : the last frame stored its image, so this one can blend with it.
    pub previous_stored: bool,
    /// : set when the store is made, cleared at the end of every dispatch.
    pub store_fresh: bool,
    pub scan_noise: bool,
    pub matrix_on: bool,
    /// de80, de84: the red, green and blue modulations.
    pub modulation: [f32; 3],
    pub saturation: f32,
    pub clairvoyance: bool,
    pub clairvoyance_arg: bool,
    pub force_sight: bool,
    /// : the fury level, 0 to 3.
    pub fury: i16,
    /// CClientExoAppInternal : the videoeffects.2da row on, -2 when none (DisableVideoEffect).
    pub current_row: i32,
}

impl Default for FrameEffects {
    fn default() -> Self {
        FrameEffects {
            frame_buffer: true,
            blur_on: false,
            blur_script: false,
            blur_option: false,
            blur_factor: MOTION_BLUR_FACTOR,
            previous_stored: false,
            store_fresh: true,
            scan_noise: false,
            matrix_on: false,
            modulation: [0.0; 3],
            saturation: 0.0,
            clairvoyance: false,
            clairvoyance_arg: false,
            force_sight: false,
            fury: 0,
            current_row: -2,
        }
    }
}

impl FrameEffects {
    /// the game's globals these fields stand for (fb_effects.rs: bytes 0 or 1), the rest the game's start.
    pub fn globals(&self) -> EffectGlobals {
        let b = u8::from;
        EffectGlobals {
            blur_on: b(self.blur_on),
            blur_script: b(self.blur_script),
            blur_option: b(self.blur_option),
            blur_factor: self.blur_factor,
            stored: b(self.previous_stored),
            store_fresh: b(self.store_fresh),
            scan_noise: b(self.scan_noise),
            matrix_on: b(self.matrix_on),
            modulation: self.modulation,
            saturation: self.saturation,
            clairvoyance: b(self.clairvoyance),
            clairvoyance_arg: b(self.clairvoyance_arg),
            force_sight: b(self.force_sight),
            fury: self.fury,
            ..EffectGlobals::image(self.frame_buffer)
        }
    }

    /// The fields back from the globals a lift left.
    pub fn set_globals(&mut self, g: &EffectGlobals) {
        self.frame_buffer = g.frame_buffer != 0;
        self.blur_on = g.blur_on != 0;
        self.blur_script = g.blur_script != 0;
        self.blur_option = g.blur_option != 0;
        self.blur_factor = g.blur_factor;
        self.previous_stored = g.stored != 0;
        self.store_fresh = g.store_fresh != 0;
        self.scan_noise = g.scan_noise != 0;
        self.matrix_on = g.matrix_on != 0;
        self.modulation = g.modulation;
        self.saturation = g.saturation;
        self.clairvoyance = g.clairvoyance != 0;
        self.clairvoyance_arg = g.clairvoyance_arg != 0;
        self.force_sight = g.force_sight != 0;
        self.fury = g.fury;
    }

    fn with(&mut self, f: impl FnOnce(&mut EffectGlobals)) {
        let mut g = self.globals();
        f(&mut g);
        self.set_globals(&g);
    }

    /// : the blur on (the swoop race's SWMG_SetSpeedBlurEffect, the Force speed event).
    pub fn motion_blur_on(&mut self) {
        self.with(fb::fb_fx_step_14);
    }

    pub fn motion_blur_off(&mut self) {
        self.with(fb::fb_fx_step_15);
    }

    pub fn set_blur_factor(&mut self, factor: f32) {
        self.with(|g| fb::fb_fx_step_23(g, factor));
    }

    /// Force speed start: factor 0.75, blur on.
    pub fn force_speed(&mut self) {
        self.set_blur_factor(FORCE_SPEED_BLUR_FACTOR);
        self.motion_blur_on();
    }

    /// : the colour matrix's modulations and saturation.
    pub fn set_modulation(&mut self, r: f32, g: f32, b: f32, saturation: f32) {
        self.with(|e| fb::fb_fx_step_22(e, [r, g, b], saturation));
    }

    pub fn clairvoyance_on(&mut self, arg: bool) {
        self.with(|g| fb::fb_fx_step_05(g, u8::from(arg)));
    }

    /// level: cut to 0..=3. The overlay it loads by name is
    /// [`fury_texture`]'s; the viewer holds the images (EffectImages::fury).
    pub fn set_fury(&mut self, level: i16) {
        self.fury = fb::fury_level(level);
    }

    pub fn disable_video_effect(&mut self) {
        self.current_row = -2;
        self.with(|g| {
            fb::fb_fx_step_17(g);
            fb::fb_fx_step_19(g);
            fb::fb_fx_step_06(g);
            fb::fb_fx_step_21(g);
        });
        self.set_fury(0);
    }

    /// CClientExoAppInternal::EnableVideoEffect for videoeffects.2da row `index` (its
    /// cells already read). It disables the last effect first; `allowed` is the byte at
    /// `*(* + 0x11c)` it needs non-zero (what that is, unconfirmed).
    pub fn enable_video_effect(&mut self, index: i32, row: &VideoEffectRow, allowed: bool) {
        self.disable_video_effect();
        if !allowed || index < 0 {
            return;
        }
        if row.scan_noise {
            self.current_row = index;
            self.with(fb::fb_fx_step_18);
        }
        if let Some(([r, g, b], s)) = row.saturation {
            self.current_row = index;
            self.with(fb::fb_fx_step_16);
            self.set_modulation(r, g, b, s);
        }
        if row.clairvoyance {
            self.current_row = index;
            self.clairvoyance_on(true);
        }
        if row.force_sight {
            self.current_row = index;
            // on the reference card: the framebuffer-object probe answers.
            self.with(|g| fb::fb_fx_step_20(&mut Plan::new(false), g));
        }
        if row.clairvoyance_full {
            self.current_row = index;
            self.clairvoyance_on(false);
        }
        if row.fury != 0 {
            self.current_row = index;
            self.set_fury((row.fury & 0xffff) as i16);
        }
    }

    /// Scene::virtual method's mask: 0x1f, 0x3f while (the distortion list) is above 0.
    pub fn scene_mask(distortion_list: i32) -> u32 {
        if distortion_list > 0 { bits::SCENE | bits::DISTORTION } else { bits::SCENE }
    }

    pub fn dispatch(&mut self, mask: u32, film_noise: bool) -> Vec<Pass> {
        let mut g = self.globals();
        fb::fb_fx_step_04(&mut g, u32::from(film_noise));
        let mut plan = Plan::new(film_noise);
        fb::fb_fx_step_01(&mut plan, &mut g, mask);
        if let Some((_, mask)) = plan.next.take() {
            fb::fb_fx_step_11(&mut plan, &mut g, mask);
        }
        self.set_globals(&g);
        plan.passes
    }

    pub fn post_flare(&self, mask: u32) -> Option<Pass> {
        let mut g = self.globals();
        let mut plan = Plan::new(false);
        fb::fb_fx_step_03(&mut plan, &mut g, mask);
        while let Some((f, mask)) = plan.next.take() {
            match f {
                fb::exe::POST_FLARE_FBO => fb::fb_fx_step_02(&mut plan, &mut g, mask),
                fb::exe::MATRIX_ARB => fb::fb_fx_step_12(&mut plan, &mut g, mask),
                _ => {}
            }
        }
        plan.passes.first().copied()
    }

    /// The rows hands the program for the current modulation and saturation.
    pub fn matrix_rows(&self) -> [[f32; 4]; 3] {
        colour_matrix_rows(self.saturation, self.modulation)
    }
}

/// The host the viewer runs fb_effects.rs' dispatchers over: the reference card's answers (no pbuffers, framebuffer
/// objects, ARB_fragment_program, multitexture), filmnoisetex not the null texture when the viewer has one; each pass
/// called is a [`Pass`], and a call to the next function of the chain is
/// kept for the caller to run.
struct Plan {
    film_noise: bool,
    passes: Vec<Pass>,
    next: Option<(u32, u32)>,
}

impl Plan {
    fn new(film_noise: bool) -> Plan {
        Plan { film_noise, passes: Vec::new(), next: None }
    }
}

impl SoftHost for Plan {
    fn call(&mut self, f: u32, args: &[u32]) -> u32 {
        let arg = |k: usize| args.get(k).copied().unwrap_or(0);
        let pass = match f {
            fb::exe::PBUFFERS => return 0,
            fb::exe::FRAMEBUFFER_OBJECTS | fb::exe::ARB_FRAGMENT_PROGRAM | crate::fb_setup::AUR_MULTI_TEXTURE => return 1,
            fb::exe::IS_NULL => return u32::from(!self.film_noise),
            fb::exe::COMBINERS | fb::exe::POST_FLARE_FBO | fb::exe::MATRIX_ARB => {
                self.next = Some((f, arg(0)));
                return 0;
            }
            fb::exe::BLUR => Pass::MotionBlurBlend,
            fb::exe::STORE => Pass::Store,
            fb::exe::BIT1 => Pass::Bit1,
            fb::exe::GLOW => Pass::Glow,
            fb::exe::DISTORTION => Pass::Distortion,
            fb::exe::NOISE => Pass::ScanNoise { held: arg(1) != 0 },
            fb::exe::VIDEO if arg(1) == 0 => Pass::Clairvoyance,
            fb::exe::VIDEO => Pass::Fury,
            fb::exe::MATRIX => Pass::ColourMatrix,
            _ => return 0,
        };
        self.passes.push(pass);
        0
    }
    fn generate(&mut self, _f: u32, _global: u32) -> u32 {
        0
    }
    fn get_integer(&mut self, _pname: u32) -> u32 {
        0
    }
    fn text(&mut self, _f: u32, _args: &[u32], _text: &str) {}
}

/// One videoeffects.2da row as EnableVideoEffect reads it (the _PC columns).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoEffectRow {
    pub scan_noise: bool,
    /// EnableSaturation set: the modulations (red, green, blue) and Saturation_PC.
    pub saturation: Option<([f32; 3], f32)>,
    pub clairvoyance: bool,
    pub force_sight: bool,
    pub clairvoyance_full: bool,
    /// EnableFury, the level (low 16 bits are used).
    pub fury: u32,
}

impl VideoEffectRow {
    /// Reads the row; a column that is missing, empty or not a number reads as 0 (GetINTEntry
    /// and GetFLOATEntry fail and leave the locals at 0).
    pub fn read(table: &TwoDA, row: usize) -> VideoEffectRow {
        let int = |name: &str| table.get(row, name).and_then(|c| c.trim().parse::<i64>().ok()).unwrap_or(0);
        let float = |name: &str| table.get(row, name).and_then(|c| c.trim().parse::<f32>().ok()).unwrap_or(0.0);
        VideoEffectRow {
            scan_noise: int("EnableScanNoise") != 0,
            saturation: (int("EnableSaturation") != 0)
                .then(|| ([float("ModulationRed_PC"), float("ModulationGreen_PC"), float("ModulationBlue_PC")], float("Saturation_PC"))),
            clairvoyance: int("EnableClairvoyance") != 0,
            force_sight: int("EnableForceSight") != 0,
            clairvoyance_full: int("EnableClairvoyanceFull") != 0,
            fury: int("EnableFury") as u32,
        }
    }
}

pub fn colour_matrix_rows(saturation: f32, modulation: [f32; 3]) -> [[f32; 4]; 3] {
    let s = saturation as f64;
    let rest = 1.0 - s;
    let cell = |k: usize, diagonal: bool| -> f32 {
        let v = rest * LUMA[k] as f64;
        (if diagonal { v + s } else { v }) as f32
    };
    let mut rows = [[0.0f32; 4]; 3];
    for (r, row) in rows.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate().take(3) {
            // vectorComponentMult(row, modulation): float times float.
            *v = cell(k, k == r) * modulation[r];
        }
    }
    let cut = |v: f32| if v > 1.0 { 1.0 } else { v };
    for (r, row) in rows.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate().take(3) {
            if (r, k) != (2, 2) {
                *v = cut(*v);
            }
        }
    }
    rows
}

/// A sampled image, rows in the order its texture coordinate t counts them.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA, 4 bytes a pixel, rows in the stored order (a loaded texture's t counts from its first).
    pub rgba: Vec<u8>,
}

/// The images the effects read (see the module comment on the two procedural ones).
#[derive(Clone, Debug, Default)]
pub struct EffectImages {
    /// filmnoisetex.
    pub noise: Option<Image>,
    /// Optional TXI source + dimensions for animating filmnoisetex per frame.
    pub noise_txi: Option<(String, u32, u32)>,
    /// distortiontex.
    pub distortion: Option<Image>,
    /// Optional TXI source + dimensions for animating distortiontex (`RingDistortTextureController`) per frame.
    pub distortion_txi: Option<(String, u32, u32)>,
    /// fx_Clair01 (frame 0 for compatibility / reference tests).
    pub clairvoyance: Option<Image>,
    /// All flipbook frames of fx_Clair01 (`proceduretype cycle`, `numx 4`, `numy 4`) and its TXI `fps`.
    pub clairvoyance_frames: Vec<Image>,
    pub clairvoyance_fps: f32,
    /// fx_Fury01, 02, 03 (frame 0 for compatibility / reference tests).
    pub fury: [Option<Image>; 3],
    /// All flipbook frames of fx_Fury01..03 and their TXI `fps`.
    pub fury_frames: [Vec<Image>; 3],
    pub fury_fps: [f32; 3],
}

/// A stand-in for filmnoisetex (TXI: proceduretype random, 32 x 32, channelscale 0.02 on red,
/// green and blue, channeltranslate 0 0 0 1): RandomTextureController::Control fills a height map
/// with rand bytes, here a fixed LCG; rgb = height * 0.02, alpha 1. Replaced by the real
/// controller when ren-textures-procedural lands.
pub fn stand_in_noise() -> Image {
    let mut seed = 0x1234_5678u32;
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for _ in 0..32 * 32 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let h = ((seed >> 16) & 0xff) as f32 / 255.0;
        let v = (h * 0.02 * 255.0).round() as u8;
        rgba.extend_from_slice(&[v, v, v, 255]);
    }
    Image { width: 32, height: 32, rgba }
}

/// A stand-in for distortiontex (TXI: proceduretype ringtexdistort, 32 x 32): a ring ripple in the
/// normal-map encoding the fragment programs read (rgb = n * 0.5 + 0.5, blue near 1), so a
/// distortion shows as a ring about the centre. Replaced by RingDistortTextureController
/// when ren-textures-procedural lands.
pub fn stand_in_distortion() -> Image {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let fx = (x as f32 + 1.0) / 32.0 - 0.5;
            let fy = (y as f32 + 1.0) / 32.0 - 0.5;
            let r = (fx * fx + fy * fy).sqrt();
            let wave = (r * 24.0).cos() * 0.5;
            let (nx, ny) = if r > 0.0 { (fx / r * wave, fy / r * wave) } else { (0.0, 0.0) };
            let c = |n: f32| ((n * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba.extend_from_slice(&[c(nx), c(ny), 255, 255]);
        }
    }
    Image { width: 32, height: 32, rgba }
}

// ---------------------------------------------------------------------------------------------
// The CPU versions (what the tests pin), in the shader's order of arithmetic.

/// A texture on the CPU: pixels as 0..1 floats, rows in sampling order.
struct Tex {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

fn mix(a: f32, b: f32, f: f32) -> f32 {
    a * (1.0 - f) + b * f
}

impl Tex {
    /// A render target's pixels (top row first) in GL rows: row 0 at the bottom.
    fn from_target(rgba: &[u8], w: usize, h: usize) -> Tex {
        let mut px = Vec::with_capacity(w * h);
        for y in (0..h).rev() {
            px.extend(rgba[y * w * 4..][..w * 4].as_chunks::<4>().0.iter().map(|p| p.map(|v| v as f32 / 255.0)));
        }
        Tex { w, h, px }
    }

    /// A loaded image, rows as stored.
    fn from_image(image: &Image) -> Tex {
        let (w, h) = (image.width as usize, image.height as usize);
        Tex { w, h, px: image.rgba.as_chunks::<4>().0.iter().map(|p| p.map(|v| v as f32 / 255.0)).collect() }
    }

    fn texel(&self, x: i64, y: i64) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 { [0.0; 4] } else { self.px[y as usize * self.w + x as usize] }
    }

    /// GL_LINEAR + GL_CLAMP at texel-space (u, v).
    fn linear_clamp(&self, u: f32, v: f32) -> [f32; 4] {
        let u = u.clamp(-0.5, self.w as f32 - 0.5);
        let v = v.clamp(-0.5, self.h as f32 - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (self.texel(x0, y0), self.texel(x0 + 1, y0), self.texel(x0, y0 + 1), self.texel(x0 + 1, y0 + 1));
        std::array::from_fn(|k| mix(mix(a[k], b[k], fx), mix(c[k], d[k], fx), fy))
    }

    fn sample_2d(&self, s: f32, t: f32) -> [f32; 4] {
        self.linear_clamp(s * self.w as f32 - 0.5, t * self.h as f32 - 0.5)
    }

    fn sample_rect(&self, s: f32, t: f32) -> [f32; 4] {
        self.linear_clamp(s - 0.5, t - 0.5)
    }

    fn sample_repeat(&self, s: f32, t: f32) -> [f32; 4] {
        let (u, v) = (s * self.w as f32 - 0.5, t * self.h as f32 - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let wrap = |i: f32, n: usize| (i as i64).rem_euclid(n as i64) as usize;
        let (xa, ya) = (wrap(x0, self.w), wrap(y0, self.h));
        let (xb, yb) = ((xa + 1) % self.w, (ya + 1) % self.h);
        let at = |x: usize, y: usize| self.px[y * self.w + x];
        let (a, b, c, d) = (at(xa, ya), at(xb, ya), at(xa, yb), at(xb, yb));
        std::array::from_fn(|k| mix(mix(a[k], b[k], fx), mix(c[k], d[k], fx), fy))
    }
}

/// A colour written to an RGBA8 target: clamped and rounded to 8 bits, a tie going down (what the
/// GPU does, as glow.rs found).
fn store8(x: f32) -> u8 {
    let v = x.clamp(0.0, 1.0) * 255.0;
    let below = v.floor();
    (if (v - below - 0.5).abs() < 1e-3 { below } else { v.round() }) as u8
}

fn write_frame(out: &mut [u8], w: usize, row_top: usize, x: usize, rgb: [f32; 3], alpha: Option<u8>) {
    let px = &mut out[(row_top * w + x) * 4..][..4];
    for k in 0..3 {
        px[k] = store8(rgb[k]);
    }
    if let Some(a) = alpha {
        px[3] = a;
    }
}

/// The colour matrix pass over a frame (RGBA, top row first); alpha is kept.
pub fn reference_colour_matrix(rgba: &[u8], w: usize, h: usize, rows: &[[f32; 4]; 3]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for y in 0..h {
        for x in 0..w {
            let p = &rgba[(y * w + x) * 4..][..3];
            let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
            let dot = |r: &[f32; 4]| c[0] * r[0] + c[1] * r[1] + c[2] * r[2];
            write_frame(&mut out, w, y, x, [dot(&rows[0]), dot(&rows[1]), dot(&rows[2])], None);
        }
    }
    out
}

/// : the frame as the 128 x 128 store holds it (top row first, alpha 255).
pub fn reference_store(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let frame = Tex::from_target(rgba, w, h);
    let n = STORE_SIZE as usize;
    let mut out = vec![255u8; n * n * 4];
    for row in 0..n {
        let y_gl = n - 1 - row;
        for x in 0..n {
            let c = frame.sample_rect((x as f32 + 0.5) * w as f32 / n as f32, (y_gl as f32 + 0.5) * h as f32 / n as f32);
            write_frame(&mut out, n, row, x, [c[0], c[1], c[2]], Some(255));
        }
    }
    out
}

/// : `store` (128 x 128, top row first) times `factor` plus the frame times its
/// complement.
pub fn reference_motion_blur(rgba: &[u8], w: usize, h: usize, store: &[u8], factor: f32) -> Vec<u8> {
    let prev = Tex::from_target(store, STORE_SIZE as usize, STORE_SIZE as usize);
    let mut out = rgba.to_vec();
    for y in 0..h {
        let y_gl = h - 1 - y;
        for x in 0..w {
            let p = prev.sample_2d((x as f32 + 0.5) / w as f32, (y_gl as f32 + 0.5) / h as f32);
            let c = &rgba[(y * w + x) * 4..][..3];
            let rgb = std::array::from_fn(|k| p[k] * factor + (c[k] as f32 / 255.0) * (1.0 - factor));
            write_frame(&mut out, w, y, x, rgb, Some(255));
        }
    }
    out
}

/// : the frame plus the noise texture. `held` is the second argument (s held at 0).
pub fn reference_scan_noise(rgba: &[u8], w: usize, h: usize, noise: &Image, held: bool) -> Vec<u8> {
    let tex = Tex::from_image(noise);
    let mut out = rgba.to_vec();
    for y in 0..h {
        let y_gl = (h - 1 - y) as f32 + 0.5;
        for x in 0..w {
            let gx = x as f32 + 0.5;
            let s = if held { 0.0 } else { NOISE_TILE * (1.0 - gx / w as f32) };
            let t = NOISE_TILE * (1.0 - y_gl / h as f32);
            let n = tex.sample_repeat(s, t);
            let c = &rgba[(y * w + x) * 4..][..3];
            write_frame(&mut out, w, y, x, std::array::from_fn(|k| c[k] as f32 / 255.0 + n[k]), Some(255));
        }
    }
    out
}

/// : the store through the distortion texture, laid over the frame by the overlay's alpha.
pub fn reference_video_effect(rgba: &[u8], w: usize, h: usize, store: &[u8], normal: &Image, overlay: &Image) -> Vec<u8> {
    let low = Tex::from_target(store, STORE_SIZE as usize, STORE_SIZE as usize);
    let (normal, overlay) = (Tex::from_image(normal), Tex::from_image(overlay));
    let mut out = rgba.to_vec();
    for y in 0..h {
        let y_gl = (h - 1 - y) as f32 + 0.5;
        for x in 0..w {
            let gx = x as f32 + 0.5;
            let u = (gx + VIDEO_MARGIN) / (w as f32 + 2.0 * VIDEO_MARGIN);
            let v = (y_gl + VIDEO_MARGIN) / (h as f32 + 2.0 * VIDEO_MARGIN);
            let n = normal.sample_2d(u, v);
            let m = [n[0] * 2.0 - 1.0, n[1] * 2.0 - 1.0, n[2] * 2.0 - 1.0];
            let l = low.sample_2d(m[0] * VIDEO_K + m[2] * u, m[1] * VIDEO_K + m[2] * v);
            let o = overlay.sample_2d(u, v);
            let keep = if o[3] + VIDEO_ALPHA_BIAS >= VIDEO_ALPHA_CUT { 1.0 } else { 0.0 };
            let a = o[3];
            let c = &rgba[(y * w + x) * 4..][..3];
            // The fragment colour is clamped to 0..1 for the fixed-point target, then SRC_ALPHA, ONE_MINUS_SRC_ALPHA.
            let rgb = std::array::from_fn(|k| (l[k] * keep + o[k]).clamp(0.0, 1.0) * a + (c[k] as f32 / 255.0) * (1.0 - a));
            write_frame(&mut out, w, y, x, rgb, None);
        }
    }
    out
}

/// where `mask` (RGBA, top row first; red >= 128 is the stencil's bit 0) is set: the frame at the offset
/// the distortion texel gives, its alpha that texel's (render/tests/fb_programs.rs, from program 100's text).
pub fn reference_distortion(rgba: &[u8], w: usize, h: usize, normal: &Image, mask: &[u8]) -> Vec<u8> {
    let frame = Tex::from_target(rgba, w, h);
    let normal = Tex::from_image(normal);
    let mut out = rgba.to_vec();
    for y in 0..h {
        let y_gl = (h - 1 - y) as f32 + 0.5;
        for x in 0..w {
            if mask[(y * w + x) * 4] < 128 {
                continue;
            }
            let gx = x as f32 + 0.5;
            let n = normal.sample_2d(gx / w as f32, 1.0 - y_gl / h as f32);
            let m = [n[0] * 2.0 - 1.0, n[1] * 2.0 - 1.0, n[2] * 2.0 - 1.0];
            let at = (m[0] * (w as f32 / DISTORTION_DIVISOR) + m[2] * gx, m[1] * (h as f32 / DISTORTION_DIVISOR) + m[2] * y_gl);
            let c = frame.sample_rect(at.0, at.1);
            // Program 100 writes r0, whose w is still the distortion texel's alpha (only r0.xyz takes the frame).
            write_frame(&mut out, w, y, x, [c[0], c[1], c[2]], Some(store8(n[3])));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The GPU side.

/// One pass's numbers for src/effects.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    size: [f32; 4],
    row_a: [f32; 4],
    row_b: [f32; 4],
    row_c: [f32; 4],
    misc: [f32; 4],
    video: [f32; 4],
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Passes one frame may record (a param buffer each).
const MAX_PASSES: usize = 16;

/// Where the passes draw: the frame's single-sampled texture (to copy from), and the views of the
/// pass that writes it (a multisampled colour view resolving into it, or the texture itself).
pub struct FrameTarget<'a> {
    pub texture: &'a wgpu::Texture,
    pub colour: &'a wgpu::TextureView,
    pub resolve: Option<&'a wgpu::TextureView>,
    pub depth: Option<&'a wgpu::TextureView>,
    pub size: (u32, u32),
}

/// Inputs the passes read besides the images.
#[derive(Clone, Copy, Debug)]
pub struct PassInputs {
    pub blur_factor: f32,
    pub rows: [[f32; 4]; 3],
    /// The fury level that picks fx_Fury01..03 for [`Pass::Fury`].
    pub fury: i16,
}

/// The effects' pipelines, store and images.
pub struct EffectsGpu {
    layout: wgpu::BindGroupLayout,
    to_frame: std::collections::HashMap<&'static str, wgpu::RenderPipeline>,
    to_store: wgpu::RenderPipeline,
    store: wgpu::Texture,
    store_view: wgpu::TextureView,
    blank: wgpu::TextureView,
    frame_copy: Option<((u32, u32), wgpu::Texture)>,
    normal: Option<wgpu::TextureView>,
    normal_tex: Option<(wgpu::Texture, u32, u32)>,
    normal_runner: Option<crate::proc_tex::run::Runner>,
    noise: Option<wgpu::TextureView>,
    noise_tex: Option<(wgpu::Texture, u32, u32)>,
    noise_runner: Option<crate::proc_tex::run::Runner>,
    /// fx_Clair01, then fx_Fury01..03 (frame 0 fallback).
    overlays: [Option<wgpu::TextureView>; 4],
    /// Flipbook animation frames for fx_Clair01 and fx_Fury01..03 (`proceduretype cycle`).
    overlay_frames: [Vec<wgpu::TextureView>; 4],
    overlay_fps: [f32; 4],
    overlay_frame: [usize; 4],
    clairvoyance_time: f32,
    mask: Option<wgpu::TextureView>,
    params: Vec<wgpu::Buffer>,
    used: usize,
}

impl EffectsGpu {
    /// `samples`, `depth` and `target` are those of the pass the effects draw in (the scene's).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, samples: u32, depth: Option<wgpu::TextureFormat>, target: wgpu::TextureFormat) -> EffectsGpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("effects"),
            source: wgpu::ShaderSource::Wgsl(include_str!("effects.wgsl").into()),
        });
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let mut entries: Vec<_> = (0..6).map(texture_entry).collect();
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 6,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("effects"), entries: &entries });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("effects"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let blend_alpha = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let pipeline_with = |entry: &str,
                             format: wgpu::TextureFormat,
                             samples: u32,
                             depth: Option<wgpu::TextureFormat>,
                             blend: Option<wgpu::BlendState>,
                             stencil: wgpu::StencilState,
                             writes: wgpu::ColorWrites| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_fx"), compilation_options: Default::default(), buffers: &[] },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: writes })],
                }),
                primitive: Default::default(),
                depth_stencil: depth.map(|format| wgpu::DepthStencilState {
                    format,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::Always,
                    stencil: stencil.clone(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
                multiview: None,
                cache: None,
            })
        };
        let pipeline = |entry: &str, format: wgpu::TextureFormat, samples: u32, depth: Option<wgpu::TextureFormat>, blend: Option<wgpu::BlendState>| {
            pipeline_with(entry, format, samples, depth, blend, Default::default(), wgpu::ColorWrites::ALL)
        };
        let face = |compare, pass_op| wgpu::StencilFaceState { compare, fail_op: wgpu::StencilOperation::Keep, depth_fail_op: wgpu::StencilOperation::Keep, pass_op };
        let mut to_frame = std::collections::HashMap::new();
        for entry in ["fs_matrix", "fs_blur", "fs_noise"] {
            to_frame.insert(entry, pipeline(entry, target, samples, depth, None));
        }
        // : glStencilFunc(GL_LESS, 0, 1), glStencilOp(KEEP, KEEP, KEEP): where the stencil's bit 0 is set.
        let less = face(wgpu::CompareFunction::Less, wgpu::StencilOperation::Keep);
        to_frame.insert("fs_distort", pipeline_with("fs_distort", target, samples, depth, None, wgpu::StencilState { front: less, back: less, read_mask: 1, write_mask: 0 }, wgpu::ColorWrites::ALL));
        // Scene::virtual method: colour writes off, glStencilOp(KEEP, KEEP, REPLACE), glStencilMask(1)
        // glStencilFunc(GL_ALWAYS, 1, 0xff).
        let always = face(wgpu::CompareFunction::Always, wgpu::StencilOperation::Replace);
        to_frame.insert("fs_mark", pipeline_with("fs_mark", target, samples, depth, None, wgpu::StencilState { front: always, back: always, read_mask: 0xff, write_mask: 1 }, wgpu::ColorWrites::empty()));
        to_frame.insert("fs_video", pipeline("fs_video", target, samples, depth, Some(blend_alpha)));
        let to_store = pipeline("fs_store", FORMAT, 1, None, None);
        let texture = |label: &str, w: u32, h: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let store = texture("effects store", STORE_SIZE, STORE_SIZE);
        let store_view = store.create_view(&Default::default());
        let blank_texture = texture("effects blank", 1, 1);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &blank_texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[0, 0, 0, 0],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let params = (0..MAX_PASSES)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("effects params"),
                    size: size_of::<Params>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect();
        EffectsGpu {
            layout,
            to_frame,
            to_store,
            store,
            store_view,
            blank: blank_texture.create_view(&Default::default()),
            frame_copy: None,
            normal: None,
            normal_tex: None,
            normal_runner: None,
            noise: None,
            noise_tex: None,
            noise_runner: None,
            overlays: [None, None, None, None],
            overlay_frames: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            overlay_fps: [16.0; 4],
            overlay_frame: [0; 4],
            clairvoyance_time: 0.0,
            mask: None,
            params,
            used: 0,
        }
    }

    fn upload_tex(device: &wgpu::Device, queue: &wgpu::Queue, image: &Image) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("effects image"),
            size: wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &image.rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.width * 4), rows_per_image: Some(image.height) },
            wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&Default::default());
        (texture, view)
    }

    fn upload(device: &wgpu::Device, queue: &wgpu::Queue, image: &Image) -> wgpu::TextureView {
        Self::upload_tex(device, queue, image).1
    }

    /// Hands the images over (Scene::Scene's textures).
    pub fn set_images(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, images: &EffectImages) {
        match &images.distortion {
            Some(i) => {
                let (tex, view) = Self::upload_tex(device, queue, i);
                self.normal = Some(view);
                self.normal_tex = Some((tex, i.width, i.height));
            }
            None => {
                self.normal = None;
                self.normal_tex = None;
            }
        }
        self.normal_runner = images.distortion_txi.as_ref().and_then(|(txi, w, h)| {
            let mut r = crate::proc_tex::run::Runner::default();
            let blank = vec![0u8; (*w * *h * 4) as usize];
            r.add("distortiontex", txi, &blank, *w, *h, (1, 1)).then_some(r)
        });
        match &images.noise {
            Some(i) => {
                let (tex, view) = Self::upload_tex(device, queue, i);
                self.noise = Some(view);
                self.noise_tex = Some((tex, i.width, i.height));
            }
            None => {
                self.noise = None;
                self.noise_tex = None;
            }
        }
        self.noise_runner = images.noise_txi.as_ref().and_then(|(txi, w, h)| {
            let mut r = crate::proc_tex::run::Runner::default();
            let blank = vec![0u8; (*w * *h * 4) as usize];
            r.add("filmnoisetex", txi, &blank, *w, *h, (1, 1)).then_some(r)
        });
        self.overlays[0] = images.clairvoyance.as_ref().map(|i| Self::upload(device, queue, i));
        self.overlay_frames[0] = images
            .clairvoyance_frames
            .iter()
            .map(|i| Self::upload(device, queue, i))
            .collect();
        self.overlay_fps[0] = if images.clairvoyance_fps.is_finite() && images.clairvoyance_fps > 0.0 {
            images.clairvoyance_fps
        } else {
            16.0
        };
        self.overlay_frame[0] = 0;
        for k in 0..3 {
            self.overlays[k + 1] = images.fury[k].as_ref().map(|i| Self::upload(device, queue, i));
            self.overlay_frames[k + 1] = images.fury_frames[k]
                .iter()
                .map(|i| Self::upload(device, queue, i))
                .collect();
            self.overlay_fps[k + 1] = if images.fury_fps[k].is_finite() && images.fury_fps[k] > 0.0 {
                images.fury_fps[k]
            } else {
                16.0
            };
            self.overlay_frame[k + 1] = 0;
        }
    }

    /// Advances the animated flipbook frame indices for `fx_Clair01` and `fx_Fury01..03`
    /// (`proceduretype cycle` TXI `fps`) so Kreia's telepathy border and Force Fury ripple smoothly.
    pub fn step_overlays(&mut self, time: f32) {
        let t = if time.is_finite() && time >= 0.0 { time } else { 0.0 };
        self.clairvoyance_time = t;
        for slot in 0..4 {
            let count = self.overlay_frames[slot].len();
            if count > 1 {
                self.overlay_frame[slot] = ((t * self.overlay_fps[slot]).floor() as usize) % count;
            } else {
                self.overlay_frame[slot] = 0;
            }
        }
    }

    /// Steps the procedural `filmnoisetex` controller for one frame so camera scan-noise flickers.
    pub fn step_noise(&mut self, queue: &wgpu::Queue, time: f32) {
        let (Some(runner), Some((tex, w, h))) = (&mut self.noise_runner, &self.noise_tex) else { return };
        for (_, rgba) in runner.step(time) {
            if rgba.len() >= (*w * *h * 4) as usize {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &rgba,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(*w * 4), rows_per_image: Some(*h) },
                    wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
                );
            }
        }
    }

    /// Steps the procedural `distortiontex` (`RingDistortTextureController`) controller for one
    /// frame so Clairvoyance (Kreia's Force telepathy/telekinesis wavy edges), Force Fury, and
    /// screen-space distortion ripples animate smoothly in real time.
    pub fn step_distortion(&mut self, queue: &wgpu::Queue, time: f32) {
        let (Some(runner), Some((tex, w, h))) = (&mut self.normal_runner, &self.normal_tex) else { return };
        for (_, rgba) in runner.step(time) {
            if rgba.len() >= (*w * *h * 4) as usize {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &rgba,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(*w * 4), rows_per_image: Some(*h) },
                    wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
                );
            }
        }
    }

    /// The distortion's stencil: an RGBA8 image the frame's size (top row first), red >= 128 where
    /// the stencil's bit 0 is set. None leaves it empty (nothing is distorted).
    pub fn set_mask(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mask: Option<&Image>) {
        self.mask = mask.map(|i| Self::upload(device, queue, i));
    }

    /// Whether filmnoisetex is there.
    pub fn has_noise(&self) -> bool {
        self.noise.is_some()
    }

    /// Starts a frame's passes (the param buffers are reused).
    pub fn begin_frame(&mut self) {
        self.used = 0;
    }

    /// The 128 x 128 store (for tests and readback).
    pub fn store_texture(&self) -> &wgpu::Texture {
        &self.store
    }

    fn overlay_for(&self, pass: Pass, fury: i16) -> Option<&wgpu::TextureView> {
        let slot = match pass {
            Pass::Clairvoyance => 0,
            Pass::Fury => fury.clamp(1, 3) as usize,
            _ => return None,
        };
        if !self.overlay_frames[slot].is_empty() {
            let idx = self.overlay_frame[slot] % self.overlay_frames[slot].len();
            Some(&self.overlay_frames[slot][idx])
        } else {
            self.overlays[slot].as_ref()
        }
    }

    /// Records one pass over the frame: copy the frame (glCopyTexSubImage2D), draw. Glow is not
    /// here (src/glow.rs).
    pub fn pass(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &FrameTarget<'_>, pass: Pass, inputs: &PassInputs) {
        let entry = match pass {
            Pass::ColourMatrix => "fs_matrix",
            Pass::MotionBlurBlend => "fs_blur",
            Pass::Store => "fs_store",
            Pass::ScanNoise { .. } => "fs_noise",
            Pass::Clairvoyance | Pass::Fury => "fs_video",
            Pass::Distortion => "fs_distort",
            Pass::Glow | Pass::Bit1 => return,
        };
        if self.used >= MAX_PASSES {
            return;
        }
        let (w, h) = target.size;
        if self.frame_copy.as_ref().is_none_or(|(size, _)| *size != (w, h)) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("effects frame copy"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.frame_copy = Some(((w, h), texture));
        }
        let copy = &self.frame_copy.as_ref().expect("frame copy").1;
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { texture: target.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyTextureInfo { texture: copy, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let held = matches!(pass, Pass::ScanNoise { held: true });
        // The distortion over the scene reads the scene's stencil (bit 0: the frame's clear to 127 leaves it set, the
        // shadow volumes' odd counts clear it, virtual method's Gobs set it); without one (tests, tools) the mask image.
        let stenciled = pass == Pass::Distortion && target.depth.is_some();
        let clair_fx = pass == Pass::Clairvoyance && !self.overlay_frames[0].is_empty();
        let misc_z = if clair_fx {
            1.0 + self.clairvoyance_time
        } else if held || stenciled {
            1.0
        } else {
            0.0
        };
        let params = Params {
            size: [w as f32, h as f32, STORE_SIZE as f32, STORE_SIZE as f32],
            row_a: inputs.rows[0],
            row_b: inputs.rows[1],
            row_c: inputs.rows[2],
            misc: [inputs.blur_factor, NOISE_TILE, misc_z, VIDEO_K],
            video: [VIDEO_MARGIN, VIDEO_ALPHA_BIAS, VIDEO_ALPHA_CUT, DISTORTION_DIVISOR],
        };
        let buffer = &self.params[self.used];
        self.used += 1;
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&params));
        let copy_view = copy.create_view(&Default::default());
        let blank = &self.blank;
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("effects"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&copy_view) },
                // The store pass writes the store, so it can't also read it.
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(if pass == Pass::Store { blank } else { &self.store_view }) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(self.normal.as_ref().unwrap_or(blank)) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(self.overlay_for(pass, inputs.fury).unwrap_or(blank)) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(self.noise.as_ref().unwrap_or(blank)) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(self.mask.as_ref().unwrap_or(blank)) },
                wgpu::BindGroupEntry { binding: 6, resource: buffer.as_entire_binding() },
            ],
        });
        if pass == Pass::Store {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("effects store"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.store_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            rp.set_pipeline(&self.to_store);
            rp.set_bind_group(0, &group, &[]);
            rp.draw(0..3, 0..1);
            return;
        }
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("effects"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.colour,
                resolve_target: target.resolve,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: target.depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        if stenciled {
            if self.mask.is_some() {
                // Scene::virtual method for the stand-in Gob: the mask's pixels into the stencil's bit 0.
                rp.set_pipeline(&self.to_frame["fs_mark"]);
                rp.set_bind_group(0, &group, &[]);
                rp.set_stencil_reference(1);
                rp.draw(0..3, 0..1);
            }
            rp.set_stencil_reference(0);
        }
        rp.set_pipeline(&self.to_frame[entry]);
        rp.set_bind_group(0, &group, &[]);
        rp.draw(0..3, 0..1);
    }
}

/// The pixels a procedural texture of the install shows after `frames` frames of its controller (proc_tex's
/// RandomTextureController for filmnoisetex, RingDistortTextureController for distortiontex), at 30 frames a second:
/// what and bind. Scene::Scene makes both from a TXI alone (
/// the install has filmnoisetex.txi and distortiontex.txi in textures.bif and no image): a texture of the TXI's
/// defaultwidth x defaultheight (32 x 32), its controller's pixels. An image of the name is taken when there is one.
/// None when there is neither or the TXI makes no controller.
pub fn procedural_image(resources: &mut crate::resources::Resources, name: &str, frames: u32) -> Option<Image> {
    let (txi, rgba, width, height) = match resources.texture(name) {
        Some(loaded) => {
            let t = &loaded.texture;
            let txi = t.txi.clone().unwrap_or_else(|| crate::gpu::procedural_text(&loaded.txi));
            (txi, t.rgba(0, 0).ok()?, t.width, t.height)
        }
        None => {
            let text = tsl_formats::text::decode(&resources.read(name, "txi").ok()??);
            let parsed = tsl_formats::txi::Txi::parse(&text);
            let width = parsed.number("defaultwidth").unwrap_or(0.0) as u32;
            let height = parsed.number("defaultheight").unwrap_or(0.0) as u32;
            if width == 0 || height == 0 {
                return None;
            }
            (text, vec![0; (width * height * 4) as usize], width, height)
        }
    };
    let mut runner = crate::proc_tex::run::Runner::default();
    if !runner.add(name, &txi, &rgba, width, height, (1, 1)) {
        return None;
    }
    let mut last = None;
    for f in 0..frames.max(1) {
        for (_, px) in runner.step(f as f32 / 30.0) {
            last = Some(px);
        }
    }
    Some(Image { width, height, rgba: last? })
}

/// Runs `passes` over an RGBA image (rows top first) on the GPU, the store carrying over between
/// calls of the same [`EffectsGpu`]: what a frame gets without a scene (tests, tools). Returns the
/// frame and the store (128 x 128, top row first).
pub fn apply_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    fx: &mut EffectsGpu,
    rgba: &[u8],
    (width, height): (u32, u32),
    passes: &[Pass],
    inputs: &PassInputs,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    use wgpu::util::DeviceExt;
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("effects input"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        rgba,
    );
    let view = texture.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    fx.begin_frame();
    let target = FrameTarget { texture: &texture, colour: &view, resolve: None, depth: None, size: (width, height) };
    for &pass in passes {
        fx.pass(device, queue, &mut encoder, &target, pass, inputs);
    }
    queue.submit([encoder.finish()]);
    Ok((read_back(device, queue, &texture, width, height)?, read_back(device, queue, fx.store_texture(), STORE_SIZE, STORE_SIZE)?))
}

/// Reads a texture of [`FORMAT`] back as RGBA rows, top first.
pub fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("effects readback"),
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) } },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::Wait).map_err(|e| format!("GPU poll: {e}"))?;
    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        out.extend_from_slice(&mapped[y * row as usize..][..(width * 4) as usize]);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// The viewer's `--effect NAME` switch.

impl FrameEffects {
    /// Turns on what `name` names, for screenshots (`redemption --effect NAME`): `motion-blur` (Force
    /// speed: 0.75), `scan-noise`, `distortion` (the viewer supplies a stencil), or a
    /// videoeffects.2da row by its label without VIDEO_EFFECT_ (`security-camera`
    /// `freelook-hk47`, `clairvoyance`, `forcesight`, `fury-2`...) or `row:N`.
    pub fn enable_named(&mut self, name: &str, table: Option<&TwoDA>) -> Result<(), String> {
        let key = name.to_ascii_lowercase().replace('_', "-");
        match key.as_str() {
            "motion-blur" | "force-speed" => {
                self.blur_option = true;
                self.force_speed();
                return Ok(());
            }
            "scan-noise" => {
                self.scan_noise = true;
                return Ok(());
            }
            "distortion" => return Ok(()),
            _ => {}
        }
        let table = table.ok_or("--effect: videoeffects.2da isn't readable")?;
        let row = match key.strip_prefix("row:") {
            Some(n) => n.parse::<usize>().map_err(|_| format!("--effect {name}: not a row number"))?,
            None => (0..table.rows())
                .find(|&r| {
                    let label = table.get(r, "label").unwrap_or("").to_ascii_lowercase().replace('_', "-");
                    label.strip_prefix("video-effect-").unwrap_or(&label) == key || label == key
                })
                .ok_or_else(|| format!("--effect {name}: no such effect (motion-blur, scan-noise, distortion, or a videoeffects.2da label)"))?,
        };
        if row >= table.rows() {
            return Err(format!("--effect {name}: videoeffects.2da has {} rows", table.rows()));
        }
        let read = VideoEffectRow::read(table, row);
        self.enable_video_effect(row as i32, &read, true);
        Ok(())
    }
}

/// `redemption --effect NAME[,NAME]`: turns the named effects on in `gpu`, hands it the images the
/// effects read (the two procedural ones as stand-ins) and, for the distortion, a stencil (a disc
/// in the middle of the frame, where the game would have the Gobs of its list). Returns whether
/// the motion blur is on, which needs frames before it to blend with ([`blur_cameras`]).
pub fn configure(gpu: &mut crate::gpu::Gpu, resources: &mut crate::resources::Resources, names: &[String], size: (u32, u32)) -> Result<bool, String> {
    let table = resources.table("videoeffects");
    let mut mask = None;
    for name in names {
        gpu.frame_effects_mut().enable_named(name, table.as_deref())?;
        if name.eq_ignore_ascii_case("distortion") {
            let (w, h) = size;
            let (cx, cy, r) = (w as f32 / 2.0, h as f32 / 2.0, h as f32 / 4.0);
            let rgba = (0..w * h)
                .flat_map(|i| {
                    let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
                    let inside = (x - cx).powi(2) + (y - cy).powi(2) <= r * r;
                    let v = if inside { 255 } else { 0 };
                    [v, v, v, 255]
                })
                .collect();
            mask = Some(Image { width: w, height: h, rgba });
        }
    }
    gpu.set_effect_images(images(resources));
    gpu.set_distortion_mask(mask);
    Ok(gpu.frame_effects_mut().blur_on)
}

/// The images the effects' passes read: the two procedural textures from the install through their controllers
/// (proc_tex), the stand-ins only when the install lacks them, and the clairvoyance and fury overlays.
pub fn images(resources: &mut crate::resources::Resources) -> EffectImages {
    let noise = procedural_image(resources, "filmnoisetex", 30);
    let noise_txi = resources
        .read("filmnoisetex", "txi")
        .ok()
        .flatten()
        .and_then(|bytes| {
            let text = tsl_formats::text::decode(&bytes);
            let parsed = tsl_formats::txi::Txi::parse(&text);
            let w = parsed.number("defaultwidth").unwrap_or(32.0) as u32;
            let h = parsed.number("defaultheight").unwrap_or(32.0) as u32;
            (w > 0 && h > 0).then_some((text, w, h))
        });
    let distortion = procedural_image(resources, "distortiontex", 30);
    let distortion_txi = resources
        .read("distortiontex", "txi")
        .ok()
        .flatten()
        .and_then(|bytes| {
            let text = tsl_formats::text::decode(&bytes);
            let parsed = tsl_formats::txi::Txi::parse(&text);
            let w = parsed.number("defaultwidth").unwrap_or(32.0) as u32;
            let h = parsed.number("defaultheight").unwrap_or(32.0) as u32;
            (w > 0 && h > 0).then_some((text, w, h))
        });
    println!(
        "effects: filmnoisetex {}, distortiontex {}",
        if noise.is_some() { "from its controller (RandomTextureController)" } else { "missing: the stand-in" },
        if distortion.is_some() { "from its controller (RingDistortTextureController)" } else { "missing: the stand-in" }
    );
    let mut load_flipbook = |name: &str| -> (Option<Image>, Vec<Image>, f32) {
        let Some(loaded) = resources.texture(name) else {
            return (None, Vec::new(), 16.0);
        };
        let fps = loaded.txi.number("fps").filter(|f| f.is_finite() && *f > 0.0).unwrap_or(16.0);
        let layer_count = loaded.texture.layers.len().max(1);
        let mut frames = Vec::with_capacity(layer_count);
        for layer in 0..layer_count {
            if let Ok(rgba) = loaded.texture.rgba(layer, 0) {
                frames.push(Image { width: loaded.texture.width, height: loaded.texture.height, rgba });
            }
        }
        let first = frames.first().cloned();
        (first, frames, fps)
    };
    let (clairvoyance, clairvoyance_frames, clairvoyance_fps) = load_flipbook("fx_Clair01");
    let (f0, ff0, fps0) = load_flipbook("fx_Fury01");
    let (f1, ff1, fps1) = load_flipbook("fx_Fury02");
    let (f2, ff2, fps2) = load_flipbook("fx_Fury03");
    EffectImages {
        noise: noise.or_else(|| Some(stand_in_noise())),
        noise_txi,
        distortion: distortion.or_else(|| Some(stand_in_distortion())),
        distortion_txi,
        clairvoyance,
        clairvoyance_frames,
        clairvoyance_fps,
        fury: [f0, f1, f2],
        fury_frames: [ff0, ff1, ff2],
        fury_fps: [fps0, fps1, fps2],
    }
}

/// A video effect a script or a conversation turned on or off, for the frames from now on: what
/// CClientExoApp::EnableVideoEffect and DisableVideoEffect do to the renderer when the scripts'
/// EnableVideoEffect and DisableVideoEffect reach them (the prologue's T3-M4 camera is row 1, VIDEO_EFFECT_FREELOOK_T3M4:
/// the scan noise and the colour matrix).
pub enum ScriptEffect {
    /// videoeffects.2da's row `row` with its cells read; `images` the first time, the textures the passes read.
    On { row: i32, values: VideoEffectRow, images: Option<EffectImages> },
    Off,
}

/// The change made in `gpu`'s frame effects. EnableVideoEffect disables the last effect first, and needs the client's
/// option byte set (`enable_video_effect`'s `allowed`, unidentified: taken as on, as `--effect` takes it).
pub fn apply_script_effect(gpu: &mut crate::gpu::Gpu, change: ScriptEffect) {
    match change {
        ScriptEffect::On { row, values, images } => {
            if let Some(images) = images {
                gpu.set_effect_images(images);
            }
            gpu.frame_effects_mut().enable_video_effect(row, &values, true);
        }
        ScriptEffect::Off => gpu.frame_effects_mut().disable_video_effect(),
    }
}

/// The cameras of the frames before a motion blur screenshot: `count` frames turning toward the
/// last, a degree and a half apart.
pub fn blur_cameras(camera: &crate::camera::Camera, count: usize) -> Vec<crate::camera::Camera> {
    (1..=count).rev().map(|k| crate::camera::Camera { yaw: camera.yaw + 1.5 * k as f32, ..camera.clone() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The install's filmnoisetex and distortiontex (TXI only, 32 x 32) through their controllers (proc_tex): the random
    /// noise is faint grey (channelscale 0.02: at most 5 of 255) and opaque, the rings' red and green within
    /// 0.5 +- 0.03 (127 +- 8) and alike, blue and alpha 255. Skipped without the install.
    #[test]
    fn the_procedural_images_come_from_their_controllers() {
        let Some(game) = crate::discover_install() else {
            eprintln!("no install: skipped");
            return;
        };
        let Ok(mut resources) = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK) else {
            eprintln!("no install: skipped");
            return;
        };
        let noise = procedural_image(&mut resources, "filmnoisetex", 2).expect("filmnoisetex's controller");
        assert_eq!((noise.width, noise.height), (32, 32));
        assert!(noise.rgba.as_chunks::<4>().0.iter().all(|p| p[0] <= 5 && p[0] == p[1] && p[1] == p[2] && p[3] == 255));
        assert!(noise.rgba.as_chunks::<4>().0.iter().any(|p| p[0] > 0));
        let rings = procedural_image(&mut resources, "distortiontex", 2).expect("distortiontex's controller");
        assert_eq!((rings.width, rings.height), (32, 32));
        assert!(rings.rgba.as_chunks::<4>().0.iter().all(|p| (119..=135).contains(&p[0]) && p[0] == p[1] && p[2] == 255 && p[3] == 255));
    }

    fn on(f: impl FnOnce(&mut FrameEffects)) -> FrameEffects {
        let mut fx = FrameEffects::default();
        f(&mut fx);
        fx
    }

    #[test]
    fn the_dispatcher_runs_in_order() {
        let mut fx = FrameEffects::default();
        assert_eq!(fx.dispatch(0x1f, true), vec![Pass::Glow]);
        assert_eq!(fx.dispatch(0x3f, true), vec![Pass::Glow, Pass::Distortion]);
        assert_eq!(fx.dispatch(0, true), vec![]);
        // Everything on, mask 0x3f; the first frame only stores.
        let mut fx = on(|f| {
            f.blur_option = true;
            f.force_speed();
            f.scan_noise = true;
            f.clairvoyance_on(true);
            f.set_fury(2);
        });
        assert_eq!(
            fx.dispatch(0x3f, true),
            vec![Pass::Store, Pass::Glow, Pass::Distortion, Pass::ScanNoise { held: true }, Pass::Store, Pass::Clairvoyance, Pass::Store, Pass::Fury]
        );
        assert_eq!(
            fx.dispatch(0x3f, true),
            vec![Pass::MotionBlurBlend, Pass::Store, Pass::Glow, Pass::Distortion, Pass::ScanNoise { held: true }, Pass::Store, Pass::Clairvoyance, Pass::Store, Pass::Fury]
        );
    }

    /// The gates: the blur needs bit 0x10 and its flag; the noise bit 4, its flag and a texture
    /// the clairvoyance and fury ignore the mask (no `& mask` in 0x4478...); the Frame Buffer
    /// switch stops all of it.
    #[test]
    fn each_effect_has_its_gate() {
        let mut fx = on(|f| {
            f.scan_noise = true;
            f.clairvoyance_on(false);
        });
        assert_eq!(fx.dispatch(0x1f & !bits::SCAN_NOISE, true), vec![Pass::Glow, Pass::Store, Pass::Clairvoyance]);
        assert_eq!(fx.dispatch(0x1f, false), vec![Pass::Glow, Pass::Store, Pass::Clairvoyance]);
        assert_eq!(fx.dispatch(0, true), vec![Pass::Store, Pass::Clairvoyance]);
        let mut fx = on(|f| f.force_speed());
        assert!(!fx.blur_on, "the option byte is clear");
        assert_eq!(fx.dispatch(0x1f, true), vec![Pass::Glow]);
        fx.blur_option = true;
        fx.motion_blur_on();
        assert_eq!(fx.dispatch(0x1f & !bits::MOTION_BLUR, true), vec![Pass::Glow]);
        // Frame Buffer = 0.
        let mut fx = on(|f| {
            f.frame_buffer = false;
            f.clairvoyance_on(true);
            f.set_fury(1);
        });
        assert_eq!(fx.dispatch(0x3f, true), vec![]);
        assert_eq!(fx.post_flare(0x1f), None);
    }

    /// The blur's memory: a frame without the bit forgets the last store, and
    /// the first frame after a store blends; clears at the end of the first dispatch.
    #[test]
    fn the_blur_blends_only_with_a_stored_frame() {
        let mut fx = on(|f| {
            f.blur_option = true;
            f.force_speed();
        });
        assert_eq!(fx.dispatch(0x1f, true), vec![Pass::Store, Pass::Glow]);
        assert_eq!(fx.dispatch(0x1f, true), vec![Pass::MotionBlurBlend, Pass::Store, Pass::Glow]);
        assert_eq!(fx.dispatch(0x0f, true), vec![Pass::Glow]);
        assert!(!fx.previous_stored);
        assert_eq!(fx.dispatch(0x1f, true), vec![Pass::Store, Pass::Glow]);
        fx.motion_blur_off();
        assert_eq!(fx.dispatch(0x1f, true), vec![Pass::Glow]);
    }

    /// : the colour matrix, after the flares, needs the flag and mask bit 8.
    #[test]
    fn the_colour_matrix_runs_after_the_flares() {
        let mut fx = on(|f| f.set_modulation(1.0, 1.4, 2.0, 0.15));
        assert_eq!(fx.post_flare(0x1f), None);
        fx.matrix_on = true;
        assert_eq!(fx.post_flare(0x1f), Some(Pass::ColourMatrix));
        assert_eq!(fx.post_flare(0x17), None);
        // never runs it.
        assert!(!fx.dispatch(0x3f, true).contains(&Pass::ColourMatrix));
    }

    #[test]
    fn the_scene_mask_adds_the_distortion_with_a_list() {
        assert_eq!(FrameEffects::scene_mask(0), 0x1f);
        assert_eq!(FrameEffects::scene_mask(-1), 0x1f);
        assert_eq!(FrameEffects::scene_mask(3), 0x3f);
    }

    #[test]
    fn the_setters_write_expected_values() {
        let mut fx = FrameEffects::default();
        fx.motion_blur_on();
        assert!(fx.blur_script && !fx.blur_on);
        fx.blur_option = true;
        fx.motion_blur_on();
        assert!(fx.blur_on);
        // clears both.
        fx.motion_blur_off();
        assert!(!fx.blur_script && !fx.blur_on);
        // stores the float; the static is 0.98 (0x3f7ae148), Force speed and the script's default 0.75.
        assert_eq!(MOTION_BLUR_FACTOR.to_bits(), 0x3f7ae148);
        assert_eq!(FORCE_SPEED_BLUR_FACTOR.to_bits(), 0x3f400000);
        assert_eq!(FrameEffects::default().blur_factor, 0.98);
        fx.force_speed();
        assert_eq!(fx.blur_factor, 0.75);
        // cuts the level to 0..=3 and picks the file by 2 / 3 / else.
        fx.set_fury(9);
        assert_eq!(fx.fury, 3);
        fx.set_fury(-4);
        assert_eq!(fx.fury, 0);
        assert_eq!((fury_texture(1), fury_texture(2), fury_texture(3)), ("fx_Fury01", "fx_Fury02", "fx_Fury03"));
        // : three floats and the saturation.
        fx.set_modulation(1.0, 1.4, 2.0, 0.15);
        assert_eq!((fx.modulation, fx.saturation), ([1.0, 1.4, 2.0], 0.15));
    }

    /// videoeffects.2da's rows as the install has them (printed with `tsl 2da videoeffects`), through
    /// EnableVideoEffect's reading.
    fn table() -> TwoDA {
        let columns = ["label", "EnableSaturation", "ModulationRed_PC", "ModulationGreen_PC", "ModulationBlue_PC", "Saturation_PC", "EnableScanNoise", "EnableClairvoyance", "EnableForceSight", "EnableClairvoyanceFull", "EnableFury"];
        let mut t = TwoDA::new(columns.iter().map(|c| c.to_string()).collect());
        let rows: [(&str, [&str; 10]); 5] = [
            ("VIDEO_EFFECT_SECURITY_CAMERA", ["1", "1", "1.4", "2", "0.15", "1", "0", "0", "0", "0"]),
            ("VIDEO_EFFECT_CLAIRVOYANCE", ["0", "0", "0", "0", "0", "0", "1", "0", "0", "0"]),
            ("VIDEO_EFFECT_FORCESIGHT", ["0", "0", "0", "0", "0", "0", "0", "1", "1", "0"]),
            ("VIDEO_EFFECT_CLAIRVOYANCEFULL", ["0", "0", "0", "0", "0", "0", "0", "0", "1", "0"]),
            ("VIDEO_EFFECT_FURY_2", ["0", "0", "0", "0", "0", "0", "0", "0", "0", "2"]),
        ];
        for (i, (label, cells)) in rows.iter().enumerate() {
            let mut all = vec![label.to_string()];
            all.extend(cells.iter().map(|c| c.to_string()));
            t.push_row(i.to_string(), all);
        }
        t
    }

    #[test]
    fn enabling_a_video_effect_follows_the_2da_reading() {
        let t = table();
        let mut fx = FrameEffects::default();
        fx.enable_named("security-camera", Some(&t)).unwrap();
        assert!(fx.matrix_on && fx.scan_noise && !fx.clairvoyance);
        assert_eq!((fx.modulation, fx.saturation, fx.current_row), ([1.0, 1.4, 2.0], 0.15, 0));
        // The next one disables the last first (DisableVideoEffect), whatever it was.
        fx.enable_named("clairvoyance", Some(&t)).unwrap();
        assert!(!fx.matrix_on && !fx.scan_noise && fx.clairvoyance && fx.clairvoyance_arg);
        assert_eq!(fx.current_row, 1);
        fx.enable_named("forcesight", Some(&t)).unwrap();
        assert!(fx.force_sight && fx.clairvoyance && !fx.clairvoyance_arg, "EnableClairvoyanceFull is the later write");
        fx.enable_named("clairvoyancefull", Some(&t)).unwrap();
        assert!(!fx.force_sight && fx.clairvoyance && !fx.clairvoyance_arg);
        fx.enable_named("row:1", Some(&t)).unwrap();
        assert!(fx.clairvoyance && fx.clairvoyance_arg);
        fx.enable_named("fury-2", Some(&t)).unwrap();
        assert_eq!((fx.fury, fx.clairvoyance, fx.current_row), (2, false, 4));
        fx.disable_video_effect();
        assert_eq!((fx.fury, fx.current_row, fx.matrix_on), (0, -2, false));
        // Not allowed: it only disables.
        fx.enable_video_effect(0, &VideoEffectRow::read(&t, 0), false);
        assert!(!fx.matrix_on && fx.current_row == -2);
        assert!(fx.enable_named("nonsense", Some(&t)).is_err());
    }

    /// Row 0 of videoeffects.2da (the security camera): saturation 0.15, modulations 1, 1.4, 2.
    /// Worked by hand: (1 - 0.15) x 0.3086 = 0.26231, x 0.6094 = 0.51799, x 0.082 = 0.0697; the
    /// diagonal adds 0.15. Row 0 is those times 1, row 1 times 1.4, row 2 times 2; the green
    /// coefficient of row 2, 0.66798 x 2 = 1.33596, is cut to 1.
    #[test]
    fn the_security_camera_matrix_is_worked_by_hand() {
        let rows = colour_matrix_rows(0.15, [1.0, 1.4, 2.0]);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(near(rows[0][0], 0.41231) && near(rows[0][1], 0.51799) && near(rows[0][2], 0.0697), "{:?}", rows[0]);
        assert!(near(rows[1][0], 0.367234) && near(rows[1][1], 0.935186) && near(rows[1][2], 0.09758), "{:?}", rows[1]);
        assert!(near(rows[2][0], 0.52462) && rows[2][1] == 1.0 && near(rows[2][2], 0.4394), "{:?}", rows[2]);
        assert_eq!(rows[0][3], 0.0);
    }

    /// The blue row's blue coefficient is never cut: the game's last comparison reads
    /// the blue row's red again. A modulation of 10 shows it: red and green cut to 1, blue stays
    /// (0.0697 + 0.15) x 10 = 2.197.
    #[test]
    fn the_last_coefficient_is_never_cut() {
        let rows = colour_matrix_rows(0.15, [1.0, 1.0, 10.0]);
        assert_eq!((rows[2][0], rows[2][1]), (1.0, 1.0));
        assert!((rows[2][2] - 2.197).abs() < 1e-4, "{}", rows[2][2]);
        // The others are cut: a modulation of 10 on red cuts the first two (4.12, 5.18), not 0.697.
        let rows = colour_matrix_rows(0.15, [10.0, 1.0, 1.0]);
        assert_eq!(rows[0][..2], [1.0, 1.0]);
        assert!((rows[0][2] - 0.697).abs() < 1e-4);
    }

    /// Saturation 1 leaves the identity times the modulations; saturation 0 gives the luminance in
    /// every column.
    #[test]
    fn the_saturation_extremes() {
        let id = colour_matrix_rows(1.0, [1.0; 3]);
        assert_eq!(id, [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        let grey = colour_matrix_rows(0.0, [1.0; 3]);
        for row in grey {
            assert_eq!(row[..3], [0.3086, 0.6094, 0.082]);
        }
    }

    /// The x87 steps are a double up to the float store, so (1 - s) x luma + s is rounded once.
    /// For s = 0.15f (0.15000000596...) the red diagonal is rounded from the double sum, which
    /// differs from the float sum in the last place.
    #[test]
    fn the_matrix_is_rounded_once_from_a_double() {
        let s = 0.15f32;
        let want = ((1.0 - s as f64) * 0.3086f32 as f64 + s as f64) as f32;
        assert_eq!(colour_matrix_rows(s, [1.0; 3])[0][0].to_bits(), want.to_bits());
    }

    #[test]
    fn the_constants_match_expected() {
        assert_eq!(STORE_SIZE, 128);
        assert_eq!(NOISE_TILE, 7.5);
        assert_eq!(VIDEO_K, 0.15625);
        assert_eq!(VIDEO_K.to_bits(), 0x3e200000);
        assert_eq!(VIDEO_MARGIN, 25.0);
        assert_eq!((VIDEO_ALPHA_BIAS, VIDEO_ALPHA_CUT), (0.5, 0.500001));
        assert_eq!(DISTORTION_DIVISOR, 10.0);
        assert_eq!(LUMA.map(|v| v as f64), [0.3086000084877014, 0.6093999743461609, 0.0820000022649765]);
    }

    fn frame(w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| [(i * 7 % 256) as u8, (i * 3 % 256) as u8, (i % 200) as u8 + 20, 255]).collect()
    }

    /// The motion blur at the factor 0.98 (the store counts for 98% of the frame): a flat black
    /// store over a flat white frame gives 0.02 x 255 = 5.1, stored as 5; at 0.75, 0.25 x 255 = 63.75
    /// stored as 64.
    #[test]
    fn the_blur_weights_match_expected() {
        let (w, h) = (32usize, 18usize);
        let white = vec![255u8; w * h * 4];
        let black: Vec<u8> = (0..128 * 128).flat_map(|_| [0, 0, 0, 255]).collect();
        let out = reference_motion_blur(&white, w, h, &black, MOTION_BLUR_FACTOR);
        assert_eq!(&out[(5 * w + 5) * 4..][..4], &[5, 5, 5, 255]);
        let out = reference_motion_blur(&white, w, h, &black, FORCE_SPEED_BLUR_FACTOR);
        assert_eq!(&out[(5 * w + 5) * 4..][..4], &[64, 64, 64, 255]);
        // And the other way: a white store under a black frame.
        let white_store: Vec<u8> = (0..128 * 128).flat_map(|_| [255, 255, 255, 255]).collect();
        let out = reference_motion_blur(&vec![0u8; w * h * 4], w, h, &white_store, MOTION_BLUR_FACTOR);
        // 0.98 x 255 = 249.9; the border mix of GL_CLAMP only reaches the edge texels.
        assert_eq!(&out[(9 * w + 16) * 4..][..3], &[250, 250, 250]);
    }

    /// The store is a bilinear sample at each texel's centre: a flat frame stays flat, and a frame
    /// of 1280 x 720 stretched to 128 x 128 reads every 10th column.
    #[test]
    fn the_store_samples_at_texel_centres() {
        let (w, h) = (64usize, 36usize);
        let flat: Vec<u8> = (0..w * h).flat_map(|_| [10, 200, 90, 255]).collect();
        let s = reference_store(&flat, w, h);
        assert_eq!(&s[(64 * 128 + 64) * 4..][..4], &[10, 200, 90, 255]);
        // A column ramp worth 4 a column.
        let ramp: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 4) as u8, 0, 0, 255]).collect();
        let s = reference_store(&ramp, w, h);
        let col = |c: usize| s[(64 * 128 + c) * 4] as f32;
        // Column c reads texel position (c + 0.5) x 64 / 128 - 0.5 = 0.5 c - 0.25: the value 2 c - 1.
        assert!((col(64) - 127.0).abs() <= 1.0, "{}", col(64));
        assert!((col(10) - 19.0).abs() <= 1.0, "{}", col(10));
    }

    /// The noise adds to the frame; with s held at 0 its columns don't vary across the screen
    /// (the t coordinate runs 7.5 -> 0 from bottom to top).
    #[test]
    fn the_held_scan_noise_varies_only_down_the_screen() {
        let (w, h) = (48usize, 27usize);
        let black = vec![0u8; w * h * 4];
        let noise = stand_in_noise();
        let out = reference_scan_noise(&black, w, h, &noise, true);
        for y in 0..h {
            let first = out[(y * w) * 4];
            assert!((0..w).all(|x| out[(y * w + x) * 4] == first), "row {y}");
        }
        let varied = (0..h).any(|y| out[(y * w) * 4] != out[0]);
        assert!(varied);
        // Not held: the s coordinate runs 7.5 -> 0 left to right and the columns differ too.
        let out = reference_scan_noise(&black, w, h, &noise, false);
        assert!((0..w).any(|x| out[x * 4] != out[0]));
        // Alpha comes out 1.
        assert_eq!(out[3], 255);
    }

    /// The overlay's alpha decides: where it is 0 the frame stays; where it is 1 the overlay's
    /// colour is added to the store's distorted sample and replaces the frame.
    #[test]
    fn the_video_effect_follows_the_overlays_alpha() {
        let (w, h) = (32usize, 18usize);
        let frame_px: Vec<u8> = (0..w * h).flat_map(|_| [50, 60, 70, 255]).collect();
        let store: Vec<u8> = (0..128 * 128).flat_map(|_| [200, 100, 20, 255]).collect();
        // A flat normal (0.5, 0.5, 1): the offset is zero and the sample is at (u, v).
        let normal = Image { width: 2, height: 2, rgba: [128, 128, 255, 255].repeat(4) };
        let clear = Image { width: 2, height: 2, rgba: [30, 0, 0, 0].repeat(4) };
        let out = reference_video_effect(&frame_px, w, h, &store, &normal, &clear);
        assert_eq!(&out[(9 * w + 16) * 4..][..3], &[50, 60, 70]);
        let solid = Image { width: 2, height: 2, rgba: [10, 20, 30, 255].repeat(4) };
        let out = reference_video_effect(&frame_px, w, h, &store, &normal, &solid);
        let p = &out[(9 * w + 16) * 4..][..3];
        // store + overlay colour (the sample at (u, v) of a flat store), alpha 1.
        assert!((p[0] as i32 - 210).abs() <= 1 && (p[1] as i32 - 120).abs() <= 1 && (p[2] as i32 - 50).abs() <= 1, "{p:?}");
    }

    /// The distortion moves only where the stencil is set, and a flat normal (0.5, 0.5, 1) moves
    /// nothing: its offset is (2 x 0.5 - 1) = 0 plus (2 x 1 - 1) x the pixel's own position.
    #[test]
    fn the_distortion_follows_the_stencil() {
        let (w, h) = (40usize, 24usize);
        let f = frame(w, h);
        let flat = Image { width: 4, height: 4, rgba: [128, 128, 255, 255].repeat(16) };
        let mut mask = vec![0u8; w * h * 4];
        for y in 6..18 {
            for x in 10..30 {
                mask[(y * w + x) * 4] = 255;
            }
        }
        let out = reference_distortion(&f, w, h, &flat, &mask);
        // 128 / 255 is not exactly 0.5, so the offset is about 0.2 pixel: the frame is nearly unchanged.
        for i in 0..w * h {
            for k in 0..3 {
                let d = (out[i * 4 + k] as i32 - f[i * 4 + k] as i32).abs();
                if mask[i * 4] == 0 {
                    assert_eq!(d, 0);
                } else {
                    assert!(d < 40, "{d}");
                }
            }
        }
        // A normal that pushes x by +1 (255 red): the offset is W / 10 pixels = 4.
        let push = Image { width: 4, height: 4, rgba: [255, 128, 255, 255].repeat(16) };
        let out = reference_distortion(&f, w, h, &push, &mask);
        let (x, y) = (20usize, 12usize);
        let want = &f[(y * w + x + 4) * 4..][..3];
        let got = &out[(y * w + x) * 4..][..3];
        for k in 0..3 {
            assert!((want[k] as i32 - got[k] as i32).abs() <= 30, "{want:?} {got:?}");
        }
    }

    fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    fn close(a: &[u8], b: &[u8], tolerance: i32, what: &str) {
        assert_eq!(a.len(), b.len(), "{what}");
        let worst = a.iter().zip(b).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (x, y))| (*x as i32 - *y as i32).abs()).max().unwrap_or(0);
        assert!(worst <= tolerance, "{what}: worst difference {worst}");
    }

    /// Each pass on the GPU against the CPU version, within 2 levels of the 8-bit stores.
    #[test]
    fn the_gpu_passes_match_the_reference() {
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let (w, h) = (96usize, 54usize);
        let f = frame(w, h);
        let inputs = PassInputs { blur_factor: 0.98, rows: colour_matrix_rows(0.15, [1.0, 1.4, 2.0]), fury: 1 };
        let mut fx = EffectsGpu::new(&device, &queue, 1, None, FORMAT);
        let normal = stand_in_distortion();
        let overlay = Image { width: 8, height: 8, rgba: (0..64).flat_map(|i| [(i * 4) as u8, 20, 40, if i % 8 < 4 { 0 } else { 200 }]).collect() };
        let noise = stand_in_noise();
        let mut mask = vec![0u8; w * h * 4];
        for y in 10..40 {
            for x in 20..70 {
                mask[(y * w + x) * 4] = 255;
            }
        }
        fx.set_images(&device, &queue, &EffectImages { noise: Some(noise.clone()), distortion: Some(normal.clone()), clairvoyance: Some(overlay.clone()), fury: [None, None, None], ..Default::default() });
        fx.set_mask(&device, &queue, Some(&Image { width: w as u32, height: h as u32, rgba: mask.clone() }));
        let size = (w as u32, h as u32);
        let run = |fx: &mut EffectsGpu, passes: &[Pass]| apply_rgba(&device, &queue, fx, &f, size, passes, &inputs).unwrap();

        let (matrix, _) = run(&mut fx, &[Pass::ColourMatrix]);
        close(&matrix, &reference_colour_matrix(&f, w, h, &inputs.rows), 2, "colour matrix");
        let (_, store) = run(&mut fx, &[Pass::Store]);
        let want_store = reference_store(&f, w, h);
        close(&store, &want_store, 2, "store");
        let (blend, _) = run(&mut fx, &[Pass::MotionBlurBlend]);
        close(&blend, &reference_motion_blur(&f, w, h, &want_store, 0.98), 2, "motion blur");
        let (held, _) = run(&mut fx, &[Pass::ScanNoise { held: true }]);
        close(&held, &reference_scan_noise(&f, w, h, &noise, true), 2, "held scan noise");
        let (free, _) = run(&mut fx, &[Pass::ScanNoise { held: false }]);
        close(&free, &reference_scan_noise(&f, w, h, &noise, false), 2, "scan noise");
        let (video, _) = run(&mut fx, &[Pass::Clairvoyance]);
        close(&video, &reference_video_effect(&f, w, h, &want_store, &normal, &overlay), 3, "video effect");
        let (dist, _) = run(&mut fx, &[Pass::Distortion]);
        close(&dist, &reference_distortion(&f, w, h, &normal, &mask), 3, "distortion");
    }
}
