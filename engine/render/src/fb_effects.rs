//! -, the frame's stencil clear ((1 << (bits - 1)) - 1, shadows.rs' 127).
//!
//! The capability table GLRender keeps and the blend table are the image's statics.

use crate::effects::colour_matrix_rows;
use crate::fb_setup::AUR_MULTI_TEXTURE;
use crate::soft_shadows::{SoftHost, en, gl};

pub mod exe {
    /// The pbuffer probe (its cache stores 0 on both paths: never answers in the game).
    pub const PBUFFERS: u32 = 0x0048_4910;
    /// The framebuffer-object probe.
    pub const FRAMEBUFFER_OBJECTS: u32 = 0x0048_4970;
    /// FindSmallestPowerOf2WidthHeight, misnamed: the extension mask holds GL_ARB_fragment_program (al tested).
    pub const ARB_FRAGMENT_PROGRAM: u32 = 0x0048_4ca0;
    pub const COMBINERS: u32 = 0x0043_7bd0;
    /// CAurTexture::IsNull.
    pub const IS_NULL: u32 = 0x0042_26c0;
    pub const PB_BLUR: u32 = 0x0043_a0d0;
    pub const PB_STORE: u32 = 0x0043_9a90;
    pub const PB_BIT1: u32 = 0x0043_a410;
    pub const PB_GLOW: u32 = 0x0044_0600;
    pub const PB_DISTORTION: u32 = 0x0043_9380;
    pub const PB_NOISE: u32 = 0x0043_8b40;
    pub const PB_CLAIRVOYANCE: u32 = 0x0044_21f0;
    pub const PB_FURY: u32 = 0x0044_2c90;
    pub const PB_MATRIX: u32 = 0x0043_ad00;
    pub const COMBINER_MATRIX: u32 = 0x0043_a730;
    /// passes.
    pub const BLUR: u32 = 0x0044_4e80;
    pub const STORE: u32 = 0x0044_5870;
    pub const BIT1: u32 = 0x0044_6550;
    pub const GLOW: u32 = 0x0044_66c0;
    pub const DISTORTION: u32 = 0x0044_5aa0;
    pub const NOISE: u32 = 0x0044_6d20;
    pub const VIDEO: u32 = 0x0044_5310;
    pub const POST_FLARE_FBO: u32 = 0x0043_8320;
    pub const MATRIX_ARB: u32 = 0x0044_7a40;
    pub const MATRIX: u32 = 0x0044_5f60;
    /// the program modes (fb_setup.rs).
    pub const PROGRAM_MODE: u32 = 0x0044_4670;
    pub const TEXTURE_SLOT: u32 = 0x0043_7280;
    pub const TEXTURE_RELEASE: u32 = 0x0042_76a0;
    pub const TEXTURE_LOAD: u32 = 0x0042_74e0;
    /// (the stencil's bits, kept) and (glClear of the bits 1 colour, 2 depth and
    /// accumulation, 4 stencil).
    pub const STENCIL_BITS: u32 = 0x0048_4bb0;
    pub const CLEAR: u32 = 0x0040_8740;
}

/// glClearStencil's import slot.
pub const GL_CLEAR_STENCIL: u32 = 0x0098_63a8;

/// GLRender's capability table, as the image holds it.
pub const CAPS: [u32; 14] = [3042, 3008, 2912, 2884, 3553, 2896, 3168, 3169, 3170, 34336, 2960, 2929, 34067, 2977];
/// The blend factors: GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ZERO.
pub const BLEND: [u32; 4] = [0x302, 0x303, 1, 0];
pub const FURY_NAMES: [(u32, &str); 3] = [(0x0098_9f84, "fx_Fury01"), (0x0098_9f78, "fx_Fury02"), (0x0098_9f6c, "fx_Fury03")];

/// GL_FOG's and GL_LIGHTING's table entries etc., by index.
const FOG: usize = 2;
const ALPHA_TEST: usize = 1;
const DEPTH_TEST: usize = 0xb;
const LIGHTING: usize = 5;
const BLENDING: usize = 0;
const TEXTURE_2D: usize = 4;

/// GL_FRAGMENT_PROGRAM_ARB, GL_TEXTURE1_ARB, GL_TEXTURE3_ARB.
const FRAGMENT_PROGRAM: u32 = en::FRAGMENT_PROGRAM;
const TEXTURE1: u32 = en::TEXTURE0 + 1;

/// The globals these read and write, at the game's widths (each field names its address).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectGlobals {
    /// (the ini's Frame Buffer), the byte (the set-up ran), the byte (static 1).
    pub frame_buffer: u32,
    pub set_up: u8,
    pub allowed: u8,
    /// The passes' statics: (the blur), 5c (the glow), 68 (the distortion), 60 and 70 (the two scan
    /// noises), 64 (the colour matrix); all 1.
    pub blur_static: u32,
    pub glow_static: u32,
    pub distortion_static: u32,
    pub noise_static: u32,
    pub noise2_static: u32,
    pub matrix_static: u32,
    /// The bytes (the blur on), (the script's blur), (the user's blur option).
    pub blur_on: u8,
    pub blur_script: u8,
    pub blur_option: u8,
    /// : the blur factor (0.98).
    pub blur_factor: f32,
    /// The bytes (the ARB store made last frame), (the pbuffer one), (fresh).
    pub stored: u8,
    pub pbuffer_stored: u8,
    pub store_fresh: u8,
    /// : bit 1's switch (no writer).
    pub bit1: u32,
    pub scan_noise: u8,
    pub noise2: u8,
    pub matrix_on: u8,
    pub clairvoyance: u8,
    pub clairvoyance_arg: u8,
    pub force_sight: u8,
    pub fury: i16,
    pub fury_texture: u32,
    pub modulation: [f32; 3],
    pub saturation: f32,
    /// / : the screen; / 6c: its powers of two (the combiner path).
    pub width: i32,
    pub height: i32,
    pub pow2_width: u32,
    pub pow2_height: u32,
    pub frame_copy: u32,
    pub store: u32,
    pub store_target: u32,
    pub noise_texture: u32,
    pub unit: u32,
}

impl EffectGlobals {
    /// The game's start once the set-up ran: the statics 1, the blur factor 0.98, the store fresh.
    pub fn image(frame_buffer: bool) -> EffectGlobals {
        EffectGlobals {
            frame_buffer: u32::from(frame_buffer),
            set_up: 1,
            allowed: 1,
            blur_static: 1,
            glow_static: 1,
            distortion_static: 1,
            noise_static: 1,
            noise2_static: 1,
            matrix_static: 1,
            blur_factor: crate::effects::MOTION_BLUR_FACTOR,
            store_fresh: 1,
            ..EffectGlobals::default()
        }
    }
}

/// A float through `fld dword` / `fstp dword`: a signalling NaN comes out quiet.
pub fn fld_fstp(v: f32) -> f32 {
    if v.is_nan() { f32::from_bits(v.to_bits() | 0x0040_0000) } else { v }
}

fn double(v: f64) -> [u32; 2] {
    let b = v.to_bits();
    [b as u32, (b >> 32) as u32]
}

fn ortho(h: &mut impl SoftHost, right: f64, top: f64) {
    let mut a = Vec::with_capacity(12);
    for v in [0.0, right, 0.0, top, -1.0, 1.0] {
        a.extend(double(v));
    }
    h.call(gl::ORTHO, &a);
}

fn screen(g: &EffectGlobals) -> (f64, f64) {
    (f64::from(g.width), f64::from(g.height))
}

/// Both matrices pushed, the projection the screen's ortho.
fn push_screen(h: &mut impl SoftHost, g: &EffectGlobals) {
    let (w, hh) = screen(g);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::PUSH_MATRIX, &[]);
    h.call(gl::LOAD_IDENTITY, &[]);
    ortho(h, w, hh);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::PUSH_MATRIX, &[]);
    h.call(gl::LOAD_IDENTITY, &[]);
}

fn cap(h: &mut impl SoftHost, f: u32, k: usize) {
    h.call(f, &[CAPS[k]]);
}

fn blend(h: &mut impl SoftHost, a: usize, b: usize) {
    h.call(gl::BLEND_FUNC, &[BLEND[a], BLEND[b]]);
}

fn enable(h: &mut impl SoftHost, c: u32) {
    h.call(gl::ENABLE, &[c]);
}

fn disable(h: &mut impl SoftHost, c: u32) {
    h.call(gl::DISABLE, &[c]);
}

fn bind(h: &mut impl SoftHost, target: u32, name: u32) {
    h.call(gl::BIND_TEXTURE, &[target, name]);
}

fn active(h: &mut impl SoftHost, unit: u32) {
    h.call(gl::ACTIVE_TEXTURE, &[unit]);
}

/// glCopyTexSubImage2D of the screen into `target`.
fn copy(h: &mut impl SoftHost, target: u32, width: u32, height: u32) {
    h.call(gl::COPY_TEX_SUB_IMAGE_2D, &[target, 0, 0, 0, 0, 0, width, height]);
}

/// The rectangle texture enabled, the frame copy bound and the screen copied into it.
fn copy_frame(h: &mut impl SoftHost, g: &EffectGlobals) {
    enable(h, en::TEXTURE_RECTANGLE);
    bind(h, en::TEXTURE_RECTANGLE, g.frame_copy);
    copy(h, en::TEXTURE_RECTANGLE, g.width as u32, g.height as u32);
}

/// Unbind, then the target off.
fn unbind_off(h: &mut impl SoftHost) {
    bind(h, en::TEXTURE_RECTANGLE, 0);
    disable(h, en::TEXTURE_RECTANGLE);
}

/// The target off, then unbind.
fn off_unbind(h: &mut impl SoftHost) {
    disable(h, en::TEXTURE_RECTANGLE);
    bind(h, en::TEXTURE_RECTANGLE, 0);
}

/// set and, with multitexture, that unit active.
fn choose_unit(h: &mut impl SoftHost, g: &mut EffectGlobals, unit: u32) {
    g.unit = unit;
    if h.call(AUR_MULTI_TEXTURE, &[]) != 0 {
        active(h, en::TEXTURE0.wrapping_add(g.unit));
    }
}

/// GL_CLAMP and GL_LINEAR on `target` (wrap s, wrap t, min, mag).
fn params(h: &mut impl SoftHost, target: u32) {
    h.call(gl::TEX_PARAMETERI, &[target, en::WRAP_S, en::CLAMP]);
    h.call(gl::TEX_PARAMETERI, &[target, en::WRAP_T, en::CLAMP]);
    h.call(gl::TEX_PARAMETERI, &[target, en::MIN_FILTER, en::LINEAR]);
    h.call(gl::TEX_PARAMETERI, &[target, en::MAG_FILTER, en::LINEAR]);
}

fn env(h: &mut impl SoftHost, index: u32, v: [f32; 4]) {
    h.call(gl::PROGRAM_ENV_4FV, &[FRAGMENT_PROGRAM, index, v[0].to_bits(), v[1].to_bits(), v[2].to_bits(), v[3].to_bits()]);
}

fn program_mode(h: &mut impl SoftHost, mode: u32) {
    h.call(exe::PROGRAM_MODE, &[mode, 0, 0, 0, 0]);
}

/// A quad corner's coordinate: `low` at corners `which`, `high` at the others.
fn corner(i: u32, low: f32, high: f32, which: [u32; 2]) -> f32 {
    if i == which[0] || i == which[1] { low } else { high }
}

fn floats(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn gated(g: &EffectGlobals) -> bool {
    g.frame_buffer != 0 && g.set_up != 0 && g.allowed != 0
}

/// A scan noise's gate: its static, its flag, the mask's bit 4, filmnoisetex held and not the null texture.
fn noise_on(h: &mut impl SoftHost, g: &EffectGlobals, static_on: u32, flag: u8, mask: u32) -> bool {
    static_on != 0 && flag != 0 && mask & 4 != 0 && g.noise_texture != 0 && h.call(exe::IS_NULL, &[g.noise_texture]) & 0xff == 0
}

/// The blend, the three tests on, depth writes on: both dispatchers' and the colour matrix's ends. `order` is the
/// enables' table indices.
fn restore(h: &mut impl SoftHost, order: [usize; 3]) {
    blend(h, 0, 1);
    for k in order {
        cap(h, gl::ENABLE, k);
    }
    h.call(gl::DEPTH_MASK, &[1]);
}

pub fn fb_fx_step_01(h: &mut impl SoftHost, g: &mut EffectGlobals, mask: u32) {
    cap(h, gl::DISABLE, FOG);
    if !gated(g) {
        return;
    }
    if h.call(exe::PBUFFERS, &[]) == 0 {
        if h.call(exe::FRAMEBUFFER_OBJECTS, &[]) != 0 {
            h.call(exe::COMBINERS, &[mask]);
        }
        return;
    }
    push_screen(h, g);
    cap(h, gl::DISABLE, ALPHA_TEST);
    cap(h, gl::DISABLE, DEPTH_TEST);
    cap(h, gl::DISABLE, LIGHTING);
    h.call(gl::DEPTH_MASK, &[0]);
    cap(h, gl::DISABLE, BLENDING);
    let frame = g.frame_copy;
    let blur = g.blur_static != 0 && g.blur_on != 0 && mask & 0x10 != 0 && g.force_sight == 0;
    if blur && g.store_fresh == 0 && g.pbuffer_stored == 1 {
        copy_frame(h, g);
        unbind_off(h);
        h.call(gl::FLUSH, &[]);
        h.call(exe::PB_BLUR, &[frame]);
    }
    if blur {
        active(h, en::TEXTURE0);
        copy_frame(h, g);
        unbind_off(h);
        h.call(gl::FLUSH, &[]);
        choose_unit(h, g, 0);
        h.call(exe::PB_STORE, &[frame]);
        g.pbuffer_stored = 1;
    } else {
        g.pbuffer_stored = 0;
    }
    if g.bit1 != 0 && mask & 1 != 0 {
        copy_frame(h, g);
        off_unbind(h);
        h.call(gl::FLUSH, &[]);
        h.call(exe::PB_BIT1, &[frame]);
    }
    if g.glow_static != 0 && mask & 2 != 0 {
        copy_frame(h, g);
        off_unbind(h);
        h.call(gl::FLUSH, &[]);
        h.call(exe::PB_GLOW, &[frame]);
    }
    if g.distortion_static != 0 && mask & 0x20 != 0 {
        active(h, en::TEXTURE0);
        copy_frame(h, g);
        unbind_off(h);
        h.call(exe::PB_DISTORTION, &[frame]);
    }
    for (static_on, flag, held) in [(g.noise_static, g.scan_noise, 1), (g.noise2_static, g.noise2, 0)] {
        if noise_on(h, g, static_on, flag, mask) {
            copy_frame(h, g);
            params(h, en::TEXTURE_RECTANGLE);
            h.call(exe::PB_NOISE, &[frame, held]);
        }
    }
    if g.clairvoyance != 0 {
        active(h, en::TEXTURE0);
        copy_frame(h, g);
        unbind_off(h);
        h.call(gl::FLUSH, &[]);
        choose_unit(h, g, 0);
        h.call(exe::PB_STORE, &[frame]);
        h.call(exe::PB_CLAIRVOYANCE, &[frame]);
    }
    if g.fury != 0 {
        active(h, en::TEXTURE0);
        copy_frame(h, g);
        unbind_off(h);
        h.call(gl::FLUSH, &[]);
        choose_unit(h, g, 0);
        h.call(exe::PB_STORE, &[frame]);
        h.call(exe::PB_FURY, &[frame]);
    }
    restore(h, [ALPHA_TEST, DEPTH_TEST, LIGHTING]);
    g.store_fresh = 0;
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::POP_MATRIX, &[]);
}

pub fn fb_fx_step_11(h: &mut impl SoftHost, g: &mut EffectGlobals, mask: u32) {
    cap(h, gl::DISABLE, ALPHA_TEST);
    cap(h, gl::DISABLE, DEPTH_TEST);
    cap(h, gl::DISABLE, LIGHTING);
    h.call(gl::DEPTH_MASK, &[0]);
    cap(h, gl::DISABLE, BLENDING);
    push_screen(h, g);
    let frame = g.frame_copy;
    let blur = g.blur_static != 0 && g.blur_on != 0 && mask & 0x10 != 0;
    if blur && g.store_fresh == 0 && g.stored == 1 {
        copy_frame(h, g);
        unbind_off(h);
        h.call(exe::BLUR, &[frame]);
    }
    if blur {
        copy_frame(h, g);
        unbind_off(h);
        disable(h, en::TEXTURE_2D);
        bind(h, en::TEXTURE_2D, 0);
        choose_unit(h, g, 0);
        h.call(exe::STORE, &[frame]);
        g.stored = 1;
    } else {
        g.stored = 0;
    }
    if g.bit1 != 0 && mask & 1 != 0 {
        copy_frame(h, g);
        unbind_off(h);
        h.call(exe::BIT1, &[frame]);
    }
    if g.glow_static != 0 && mask & 2 != 0 {
        copy_frame(h, g);
        unbind_off(h);
        h.call(exe::GLOW, &[frame]);
    }
    if g.distortion_static != 0 && mask & 0x20 != 0 {
        active(h, en::TEXTURE0);
        copy_frame(h, g);
        unbind_off(h);
        h.call(exe::DISTORTION, &[frame]);
    }
    for (static_on, flag, held) in [(g.noise_static, g.scan_noise, 1), (g.noise2_static, g.noise2, 0)] {
        if noise_on(h, g, static_on, flag, mask) {
            active(h, en::TEXTURE0);
            copy_frame(h, g);
            unbind_off(h);
            h.call(exe::NOISE, &[frame, held]);
        }
    }
    for (on, which) in [(g.clairvoyance != 0, 0), (g.fury != 0, 1)] {
        if on {
            active(h, en::TEXTURE0);
            copy_frame(h, g);
            unbind_off(h);
            choose_unit(h, g, 0);
            h.call(exe::STORE, &[frame]);
            h.call(exe::VIDEO, &[frame, which]);
        }
    }
    restore(h, [ALPHA_TEST, DEPTH_TEST, LIGHTING]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    g.store_fresh = 0;
}

fn matrix_on(g: &EffectGlobals, mask: u32) -> bool {
    g.matrix_static != 0 && g.matrix_on != 0 && mask & 8 != 0
}

/// The colour matrix's set-up and end around `pass` ( pbuffer branch, combiner one and
/// alike): depth test and lighting off, blending on, the screen's ortho pushed.
fn matrix_frame(h: &mut impl SoftHost, g: &EffectGlobals, mask: u32, pass: impl FnOnce(&mut dyn FnMut(u32, &[u32]), &EffectGlobals)) {
    if !matrix_on(g, mask) {
        return;
    }
    cap(h, gl::DISABLE, DEPTH_TEST);
    cap(h, gl::DISABLE, LIGHTING);
    h.call(gl::DEPTH_MASK, &[0]);
    cap(h, gl::ENABLE, BLENDING);
    push_screen(h, g);
    if matrix_on(g, mask) {
        pass(&mut |f, a| {
            h.call(f, a);
        }, g);
    }
    restore(h, [DEPTH_TEST, ALPHA_TEST, LIGHTING]);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::POP_MATRIX, &[]);
}

pub fn fb_fx_step_03(h: &mut impl SoftHost, g: &mut EffectGlobals, mask: u32) {
    if !gated(g) {
        return;
    }
    if h.call(exe::PBUFFERS, &[]) == 0 {
        if h.call(exe::FRAMEBUFFER_OBJECTS, &[]) != 0 {
            h.call(exe::POST_FLARE_FBO, &[mask]);
        }
        return;
    }
    matrix_frame(h, g, mask, |c, g| {
        let (w, hh) = (g.width as u32, g.height as u32);
        c(gl::ENABLE, &[en::TEXTURE_RECTANGLE]);
        c(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, g.frame_copy]);
        c(gl::COPY_TEX_SUB_IMAGE_2D, &[en::TEXTURE_RECTANGLE, 0, 0, 0, 0, 0, w, hh]);
        c(exe::PB_MATRIX, &[g.frame_copy]);
    });
}

pub fn fb_fx_step_02(h: &mut impl SoftHost, g: &mut EffectGlobals, mask: u32) {
    if h.call(exe::ARB_FRAGMENT_PROGRAM, &[]) & 0xff != 0 {
        h.call(exe::MATRIX_ARB, &[mask]);
        return;
    }
    matrix_frame(h, g, mask, |c, g| {
        c(gl::ENABLE, &[en::TEXTURE_2D]);
        c(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.frame_copy]);
        c(gl::COPY_TEX_SUB_IMAGE_2D, &[en::TEXTURE_2D, 0, 0, 0, 0, 0, g.pow2_width, g.pow2_height]);
        c(gl::DISABLE, &[en::TEXTURE_2D]);
        c(gl::BIND_TEXTURE, &[en::TEXTURE_2D, 0]);
        c(exe::COMBINER_MATRIX, &[g.frame_copy]);
    });
}

pub fn fb_fx_step_12(h: &mut impl SoftHost, g: &mut EffectGlobals, mask: u32) {
    matrix_frame(h, g, mask, |c, g| {
        let (w, hh) = (g.width as u32, g.height as u32);
        c(gl::ENABLE, &[en::TEXTURE_RECTANGLE]);
        c(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, g.frame_copy]);
        c(gl::COPY_TEX_SUB_IMAGE_2D, &[en::TEXTURE_RECTANGLE, 0, 0, 0, 0, 0, w, hh]);
        c(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, 0]);
        c(gl::DISABLE, &[en::TEXTURE_RECTANGLE]);
        c(exe::MATRIX, &[g.frame_copy]);
    });
}

/// The blur's env parameters: the factor `f` in env 0 (w 1), `1 - f` in env 1 (w 0; Vector::operator-=, a
/// float subtraction at the x87's 53 bits, stored), each through Homogenize.
pub fn blur_env(f: f32) -> [[f32; 4]; 2] {
    let f = fld_fstp(f);
    let rest = (1.0 - f64::from(f)) as f32;
    [[f, f, f, 1.0], [rest, rest, rest, 0.0]]
}

/// : the motion blur. The screen's ortho (matrices loaded, not pushed) and
/// viewport, depth test off, blend GL_ONE / GL_ZERO; unit 0 the store (2D), unit 1 the frame copy
/// (rectangle), both clamped and linear; program 0x128 with [`blur_env`]; one quad (colour (1, 0, 1, 1), unit 0's
/// coordinates 0..1 with t 1 at the bottom, unit 1's the pixel), the state put back.
pub fn fb_fx_step_08(h: &mut impl SoftHost, g: &mut EffectGlobals, _frame: u32) {
    let (w, hh) = screen(g);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::LOAD_IDENTITY, &[]);
    ortho(h, w, hh);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::LOAD_IDENTITY, &[]);
    h.call(gl::VIEWPORT, &[0, 0, g.width as u32, g.height as u32]);
    disable(h, en::DEPTH_TEST);
    blend(h, 2, 3);
    active(h, en::TEXTURE0);
    enable(h, en::TEXTURE_2D);
    bind(h, en::TEXTURE_2D, g.store);
    params(h, en::TEXTURE_2D);
    active(h, TEXTURE1);
    enable(h, en::TEXTURE_RECTANGLE);
    bind(h, en::TEXTURE_RECTANGLE, g.frame_copy);
    params(h, en::TEXTURE_RECTANGLE);
    enable(h, FRAGMENT_PROGRAM);
    let [e0, e1] = blur_env(g.blur_factor);
    env(h, 0, e0);
    env(h, 1, e1);
    program_mode(h, 0x128);
    disable(h, en::LIGHTING);
    h.call(gl::BEGIN, &[en::QUADS]);
    let (wf, hf) = (g.width as f32, g.height as f32);
    for i in 0..4 {
        h.call(gl::COLOR4F, &floats(&[1.0, 0.0, 1.0, 1.0]));
        let (s, t) = (corner(i, 0.0, 1.0, [0, 1]), corner(i, 1.0, 0.0, [0, 3]));
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0, s.to_bits(), t.to_bits()]);
        let (x, y) = (corner(i, 0.0, wf, [0, 1]), corner(i, hf, 0.0, [0, 3]));
        h.call(gl::MULTI_TEX_COORD2F, &[TEXTURE1, x.to_bits(), y.to_bits()]);
        h.call(gl::VERTEX3F, &floats(&[x, y, 0.0]));
    }
    h.call(gl::END, &[]);
    active(h, en::TEXTURE0);
    bind(h, en::TEXTURE_2D, 0);
    disable(h, en::TEXTURE_2D);
    choose_unit(h, g, 0);
    active(h, TEXTURE1);
    bind(h, en::TEXTURE_RECTANGLE, 0);
    disable(h, en::TEXTURE_RECTANGLE);
    active(h, en::TEXTURE0);
    disable(h, FRAGMENT_PROGRAM);
}

/// The store's side.
pub const STORE_SIDE: f32 = 128.0;

/// : the frame stretched into the store, 128 x 128 target (program
/// 0x2048, the rectangle texture on unit 0, blend GL_ONE / GL_ZERO, one white quad), the window's framebuffer bound
/// again.
pub fn fb_fx_step_09(h: &mut impl SoftHost, g: &mut EffectGlobals, frame: u32) {
    h.call(gl::BIND_FRAMEBUFFER, &[en::FRAMEBUFFER, g.store_target]);
    h.call(gl::VIEWPORT, &[0, 0, 0x80, 0x80]);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::LOAD_IDENTITY, &[]);
    ortho(h, f64::from(STORE_SIDE), f64::from(STORE_SIDE));
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::LOAD_IDENTITY, &[]);
    program_mode(h, 0x2048);
    disable(h, en::DEPTH_TEST);
    active(h, en::TEXTURE0);
    enable(h, en::TEXTURE_RECTANGLE);
    bind(h, en::TEXTURE_RECTANGLE, frame);
    blend(h, 2, 3);
    h.call(gl::BEGIN, &[en::QUADS]);
    let (wf, hf) = (g.width as f32, g.height as f32);
    for i in 0..4 {
        h.call(gl::COLOR4F, &floats(&[1.0, 1.0, 1.0, 1.0]));
        h.call(gl::TEX_COORD2F, &floats(&[corner(i, 0.0, wf, [0, 1]), corner(i, hf, 0.0, [0, 3])]));
        h.call(gl::VERTEX3F, &floats(&[corner(i, 0.0, STORE_SIDE, [0, 1]), corner(i, STORE_SIDE, 0.0, [0, 3]), 0.0]));
    }
    h.call(gl::END, &[]);
    disable(h, en::TEXTURE_RECTANGLE);
    disable(h, FRAGMENT_PROGRAM);
    program_mode(h, 2);
    h.call(gl::BIND_FRAMEBUFFER, &[en::FRAMEBUFFER, 0]);
}

pub fn fb_fx_step_10(h: &mut impl SoftHost, g: &mut EffectGlobals, frame: u32) {
    push_screen(h, g);
    enable(h, en::BLEND);
    blend(h, 2, 3);
    active(h, en::TEXTURE0);
    enable(h, en::TEXTURE_RECTANGLE);
    bind(h, en::TEXTURE_RECTANGLE, frame);
    params(h, en::TEXTURE_RECTANGLE);
    program_mode(h, 0x16);
    let rows = colour_matrix_rows(g.saturation, g.modulation);
    for (k, row) in rows.iter().enumerate() {
        env(h, k as u32, [row[0], row[1], row[2], 0.0]);
    }
    h.call(gl::BEGIN, &[en::QUADS]);
    let (wf, hf) = (g.width as f32, g.height as f32);
    for i in 0..4 {
        h.call(gl::COLOR4F, &floats(&[1.0, 1.0, 1.0, 1.0]));
        let (x, y) = (corner(i, 0.0, wf, [0, 1]), corner(i, hf, 0.0, [0, 3]));
        h.call(gl::TEX_COORD2F, &floats(&[x, y]));
        h.call(gl::VERTEX3F, &floats(&[x, y, 0.0]));
    }
    h.call(gl::END, &[]);
    program_mode(h, 2);
    bind(h, en::TEXTURE_RECTANGLE, 0);
    disable(h, en::TEXTURE_RECTANGLE);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::POP_MATRIX, &[]);
}

/// cut of the level (a short): above 3 is 3, below 0 is 0.
pub fn fury_level(level: i16) -> i16 {
    level.clamp(0, 3)
}

/// The name loads for a level already cut: 2 and 3 their own, anything else _01.
pub fn fury_name(level: i16) -> (u32, &'static str) {
    match level {
        2 => FURY_NAMES[1],
        3 => FURY_NAMES[2],
        _ => FURY_NAMES[0],
    }
}

pub fn fb_fx_step_07(h: &mut impl SoftHost, g: &mut EffectGlobals, level: i16) {
    let level = fury_level(level);
    if level != 0 {
        if g.fury != level {
            if g.fury_texture != 0 {
                h.call(exe::TEXTURE_SLOT, &[3, 0]);
                h.call(exe::TEXTURE_RELEASE, &[g.fury_texture]);
            }
            g.fury_texture = h.call(exe::TEXTURE_LOAD, &[fury_name(level).0, 0]);
            g.fury = level;
        }
        return;
    }
    if g.fury_texture != 0 {
        choose_unit(h, g, 3);
        cap(h, gl::DISABLE, TEXTURE_2D);
        choose_unit(h, g, 0);
        h.call(exe::TEXTURE_RELEASE, &[g.fury_texture]);
        g.fury_texture = 0;
    }
    g.fury = 0;
}

pub fn fb_fx_step_05(g: &mut EffectGlobals, arg: u8) {
    g.clairvoyance = 1;
    g.clairvoyance_arg = arg;
}

/// : clairvoyance off.
pub fn fb_fx_step_06(g: &mut EffectGlobals) {
    g.clairvoyance = 0;
}

pub fn fb_fx_step_04(g: &mut EffectGlobals, texture: u32) {
    g.noise_texture = texture;
}

/// : the script's blur on, the blur the user's option.
pub fn fb_fx_step_14(g: &mut EffectGlobals) {
    g.blur_script = 1;
    g.blur_on = g.blur_option;
}

/// : both off.
pub fn fb_fx_step_15(g: &mut EffectGlobals) {
    g.blur_script = 0;
    g.blur_on = 0;
}

pub fn fb_fx_step_16(g: &mut EffectGlobals) {
    g.matrix_on = 1;
}
pub fn fb_fx_step_17(g: &mut EffectGlobals) {
    g.matrix_on = 0;
}

pub fn fb_fx_step_18(g: &mut EffectGlobals) {
    g.scan_noise = 1;
}
pub fn fb_fx_step_19(g: &mut EffectGlobals) {
    g.scan_noise = 0;
}

/// : Force sight on, unless neither the pbuffer nor the framebuffer-object probe answers.
pub fn fb_fx_step_20(h: &mut impl SoftHost, g: &mut EffectGlobals) {
    g.force_sight = 1;
    if h.call(exe::PBUFFERS, &[]) == 0 && h.call(exe::FRAMEBUFFER_OBJECTS, &[]) == 0 {
        g.force_sight = 0;
    }
}

/// : Force sight off.
pub fn fb_fx_step_21(g: &mut EffectGlobals) {
    g.force_sight = 0;
}

/// : the modulations moved as dwords, the saturation through the x87.
pub fn fb_fx_step_22(g: &mut EffectGlobals, rgb: [f32; 3], saturation: f32) {
    g.modulation = rgb;
    g.saturation = fld_fstp(saturation);
}

pub fn fb_fx_step_23(g: &mut EffectGlobals, factor: f32) {
    g.blur_factor = fld_fstp(factor);
}

/// clear value for `bits` of stencil: `(1 << (bits - 1)) - 1`, the shift count taken mod 32 (shl).
pub const fn stencil_clear(bits: u32) -> u32 {
    (1u32 << (bits.wrapping_sub(1) & 0x1f)).wrapping_sub(1)
}

/// (the frame's start): with stencil bits, glClearStencil([`stencil_clear`]); the stencil mask 0xff and
/// the stencil cleared.
pub fn fb_fx_step_13(h: &mut impl SoftHost) {
    let bits = h.call(exe::STENCIL_BITS, &[]);
    if bits != 0 {
        h.call(GL_CLEAR_STENCIL, &[stencil_clear(bits)]);
    }
    h.call(gl::STENCIL_MASK, &[0xff]);
    h.call(exe::CLEAR, &[4]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        calls: Vec<(u32, Vec<u32>)>,
        answers: Vec<(u32, u32)>,
    }

    impl SoftHost for Log {
        fn call(&mut self, f: u32, args: &[u32]) -> u32 {
            self.calls.push((f, args.to_vec()));
            self.answers.iter().find(|a| a.0 == f).map_or(0, |a| a.1)
        }
        fn generate(&mut self, _f: u32, _global: u32) -> u32 {
            0
        }
        fn get_integer(&mut self, _pname: u32) -> u32 {
            0
        }
        fn text(&mut self, _f: u32, _args: &[u32], _text: &str) {}
    }

    fn names(l: &Log) -> Vec<u32> {
        l.calls.iter().map(|c| c.0).collect()
    }

    /// The reference card's path: the fog off, both probes, with the mask; nothing else.
    #[test]
    fn the_framebuffer_object_path_hands_the_mask_on() {
        let mut l = Log { answers: vec![(exe::FRAMEBUFFER_OBJECTS, 1)], ..Log::default() };
        let mut g = EffectGlobals::image(true);
        fb_fx_step_01(&mut l, &mut g, 0x3f);
        assert_eq!(names(&l), [gl::DISABLE, exe::PBUFFERS, exe::FRAMEBUFFER_OBJECTS, exe::COMBINERS]);
        assert_eq!(l.calls[0].1, [2912]);
        assert_eq!(l.calls[3].1, [0x3f]);
        assert_eq!(g, EffectGlobals::image(true));
    }

    /// The blur's first frame stores without blending; the next blends, then stores.
    #[test]
    fn the_blur_blends_from_the_second_frame() {
        let mut g = EffectGlobals { blur_on: 1, ..EffectGlobals::image(true) };
        let passes = |l: &Log| l.calls.iter().filter(|c| c.0 == exe::BLUR || c.0 == exe::STORE).map(|c| c.0).collect::<Vec<_>>();
        let mut l = Log::default();
        fb_fx_step_11(&mut l, &mut g, 0x1f);
        assert_eq!(passes(&l), [exe::STORE]);
        assert_eq!((g.stored, g.store_fresh), (1, 0));
        let mut l = Log::default();
        fb_fx_step_11(&mut l, &mut g, 0x1f);
        assert_eq!(passes(&l), [exe::BLUR, exe::STORE]);
    }

    /// The blur's env: 0.98 and the 0.02 a float subtraction leaves.
    #[test]
    fn the_blur_env_is_the_factor_and_one_less_it() {
        let [a, b] = blur_env(0.98);
        assert_eq!(a, [0.98, 0.98, 0.98, 1.0]);
        assert_eq!(b[0], (1.0f64 - 0.98f32 as f64) as f32);
        assert_eq!(b[3], 0.0);
    }

    /// Fury: a level loads its overlay once; 0 releases it on unit 3.
    #[test]
    fn fury_loads_and_releases_its_overlay() {
        let mut l = Log { answers: vec![(exe::TEXTURE_LOAD, 0x55), (AUR_MULTI_TEXTURE, 1)], ..Log::default() };
        let mut g = EffectGlobals::image(true);
        fb_fx_step_07(&mut l, &mut g, 9);
        assert_eq!((g.fury, g.fury_texture), (3, 0x55));
        assert_eq!(l.calls, [(exe::TEXTURE_LOAD, vec![0x0098_9f6c, 0])]);
        fb_fx_step_07(&mut l, &mut g, 3);
        assert_eq!(l.calls.len(), 1);
        fb_fx_step_07(&mut l, &mut g, -4);
        assert_eq!((g.fury, g.fury_texture, g.unit), (0, 0, 0));
        assert_eq!(
            names(&l)[1..],
            [AUR_MULTI_TEXTURE, gl::ACTIVE_TEXTURE, gl::DISABLE, AUR_MULTI_TEXTURE, gl::ACTIVE_TEXTURE, exe::TEXTURE_RELEASE]
        );
        assert_eq!(l.calls[2].1, [0x84c3]);
    }

    #[test]
    fn the_stencil_clears_to_127_with_eight_bits() {
        assert_eq!(stencil_clear(8), 127);
        assert_eq!(stencil_clear(1), 0);
        assert_eq!(stencil_clear(33), 0);
    }
}
