//! The function, in its order:
//!
//! - **The gate**: (the ini's Frame Buffer, a dword) and the byte (static 1).
//!
//! The lookups' and the curve's arithmetic is the x87's at the game's 53 bits (the fistp with the rounding control set to
//! chop, `or 0xc00`, a qword whose low dword is stored), written out step for step.

use crate::soft_shadows::{SoftHost, en, soft_shadow_step_03, gl};

pub mod exe {
    /// The probe: the extension mask holds GL_ARB_fragment_program (al tested).
    pub const ARB_FRAGMENT_PROGRAM: u32 = 0x0048_4ca0;
    /// The reference card's set-up: glow.rs and effects.rs.
    pub const ARB_SET_UP: u32 = 0x0044_3730;
    /// The pbuffer branch's probe.
    pub const PBUFFERS: u32 = 0x0048_4910;
    /// The framebuffer-object branch's probe (cache : the mask holds 0x40000, 0x100000 and 0x200000, and
    pub const FRAMEBUFFER_OBJECTS: u32 = 0x0048_4970;
    /// : an empty function, called first in the second branch.
    pub const NOTHING: u32 = 0x0043_2cd0;
    /// CreatePBuffer.
    pub const CREATE_PBUFFER: u32 = 0x0043_72a0;
    pub const PROGRAM_ERROR: u32 = 0x004b_e420;
    /// glTexImage1D's import slot.
    pub const TEX_IMAGE_1D: u32 = 0x0098_638c;
}

/// GL_TEXTURE_1D and GL_VERTEX_PROGRAM_ARB.
pub const TEXTURE_1D: u32 = 0x0de0;
pub const VERTEX_PROGRAM: u32 = 0x8620;

/// The pbuffers' sizes in the order they are made (each square).
pub const PBUFFER_SIZES: [u32; 6] = [0x40, 0x80, 0x100, 0x200, 0x100, 0x100];
/// The store's pbuffer.
pub const STORE_SIZE: u32 = 0x80;

/// The two branches' vertex program (the distortion's: texcoord 1 and 2 into (x, env15.x, z) and (env15.x, y, z), the
/// colour env15.y), as the engine holds it at (the pbuffer branch) and (the other): the same 710 bytes.
pub const VERTEX_PROGRAM_TEXT: &str = "";
pub const VERTEX_PROGRAM_AT_PBUFFERS: u32 = 0x009f_53b8;
pub const VERTEX_PROGRAM_AT_FBOS: u32 = 0x009f_50f0;

/// The red lookup's threshold (0xea) and the green and blue one's (0xd8).
pub const RED_THRESHOLD: i32 = 0xea;
pub const GREEN_BLUE_THRESHOLD: i32 = 0xd8;
const D255: f64 = 255.0;
const D07: f64 = 0.699_999_988_079_071;
const HALF: f64 = 0.5;
const FOUR: f64 = 4.0;
/// : the curve's lower half's factor, a static 0.5 nothing writes.
pub const CURVE_FACTOR: f32 = 0.5;

/// `fistp qword` with the rounding control set to chop, the low dword kept: the integer part of a finite value below
/// 2^63, else the integer indefinite 0x8000000000000000, whose low dword is 0.
pub fn fistp_chop_low(x: f64) -> u32 {
    // 2^63 (the literal rounds to it exactly).
    if x.is_nan() || !(-9.223_372_036_854_776e18..9.223_372_036_854_776e18).contains(&x) { 0 } else { x.trunc() as i64 as u32 }
}

/// A lookup's entry `i` (0 to 255) for `threshold`: 0 below it, else `(i - t) / (float)(255 - t) * 255.0 * 0.7`: the
/// span stored as a float (fild, fstp dword), the difference fild'ed, `fdiv dword`, `fmul qword` twice, each step
/// rounded to the double, the fistp chopping. glow.rs' `lut` is the same values as bytes.
pub fn lookup(i: i32, threshold: i32) -> u32 {
    let span = 0xff_i32.wrapping_sub(threshold) as f32;
    if i < threshold {
        return 0;
    }
    let x = f64::from(i.wrapping_sub(threshold)) / f64::from(span) * D255 * D07;
    fistp_chop_low(x)
}

/// The three lookup tables as the loops fill them: red, green `<< 8`, blue `<< 16`.
pub fn lookups() -> [[u32; 256]; 3] {
    let mut out = [[0u32; 256]; 3];
    for i in 0..256 {
        out[0][i] = lookup(i as i32, RED_THRESHOLD);
        out[1][i] = lookup(i as i32, GREEN_BLUE_THRESHOLD) << 8;
        out[2][i] = lookup(i as i32, GREEN_BLUE_THRESHOLD) << 16;
    }
    out
}

/// The x87's real indefinite, as stores it.
const INDEFINITE: u32 = 0xffc0_0000;

/// A NaN made by an operation on numbers (an infinity times zero, less an infinity) is the x87's real indefinite:
/// written out, as LLVM may fold such an operation on known values to a positive NaN where the hardware's is negative.
fn made(x: f64, inputs_nan: bool) -> f32 {
    if x.is_nan() && !inputs_nan { f32::from_bits(INDEFINITE) } else { x as f32 }
}

fn is_nan_bits(b: u32) -> bool {
    b & 0x7f80_0000 == 0x7f80_0000 && b & 0x007f_ffff != 0
}

/// - `x >= 0.5` (or unordered: `fcomp qword 0.5`, `test ah, 5`, `jp`): `sqrt((float)((x - 0.5) * 0.5)) + 0.5`, the
/// argument stored as a float and widened to the double the CRT's sqrt takes, its
/// answer stored as a float, the sum stored as a float
/// - else `(float)(k * 4.0 * x * x)`, `k` the static (0.5): `2 x^2`.
///
/// The two halves meet at 0.5 and the curve runs from 0 to 1. A NaN `x` takes the first half and the CRT's sqrt hands it
/// to its error path (_x87FloatMathInternal); that domain is the CRT's and is not modelled here (the set-up's arguments
/// are `i / 255.0`).
pub fn fb_init_clamp(x: f32, k: f32) -> f32 {
    // fld dword x: a signalling NaN is loaded quiet.
    let xd = f64::from(x);
    if xd >= HALF || xd.is_nan() {
        let h = ((xd - HALF) * HALF) as f32;
        let s = f64::from(h).sqrt() as f32;
        return (f64::from(s) + HALF) as f32;
    }
    // fld dword k; fmul qword 4.0; fmul dword x; fmul dword x; fstp dword. x is a number here (a NaN took the other
    // half); a NaN k is carried through quiet.
    let k_nan = is_nan_bits(k.to_bits());
    if k_nan {
        return f32::from_bits(k.to_bits() | 0x0040_0000);
    }
    let v = f64::from(k) * FOUR * xd * xd;
    made(v, false)
}

/// The curve's table entry `i`: `(float)(i / 255.0)` (fild, `fdiv qword`, fstp dword), of it, times 255.0
/// (`fmul qword`), chopped.
pub fn curve_value(i: i32, k: f32) -> u32 {
    let x = (f64::from(i) / D255) as f32;
    let y = fb_init_clamp(x, k);
    fistp_chop_low(f64::from(y) * D255)
}

/// The three curve tables: red, green `<< 8`, blue `<< 16`.
pub fn curve(k: f32) -> [[u32; 256]; 3] {
    let mut out = [[0u32; 256]; 3];
    for i in 0..256 {
        out[0][i] = curve_value(i as i32, k);
        out[1][i] = curve_value(i as i32, k) << 8;
        out[2][i] = curve_value(i as i32, k) << 16;
    }
    out
}

/// The globals the set-up reads and writes (each field names its address).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FbInitGlobals {
    pub frame_buffer: u32,
    pub allowed: u8,
    pub width: i32,
    pub height: i32,
    /// : the frame-copy texture.
    pub frame_copy: u32,
    pub main_context: u32,
    pub main_dc: u32,
    pub pow2_width: u32,
    pub pow2_height: u32,
    /// / 3c / 40: the three lookups.
    pub lookups: [u32; 3],
    pub pbuffers: [u32; 6],
    pub dcs: [u32; 6],
    pub contexts: [u32; 6],
    pub textures: [u32; 6],
    pub set_up: u8,
    pub store_pbuffer: u32,
    pub store_dc: u32,
    pub store_context: u32,
    pub store: u32,
    /// The byte (effects.rs' `store_fresh`).
    pub store_fresh: u8,
    /// : the vertex program.
    pub vertex_program: u32,
    /// / 30 / 34: the three curve tables.
    pub curves: [u32; 3],
    pub curve_factor: u32,
}

impl FbInitGlobals {
    /// The image's statics and the ini's Frame Buffer: what the set-up starts from in the game.
    pub fn image(frame_buffer: bool) -> FbInitGlobals {
        FbInitGlobals { frame_buffer: u32::from(frame_buffer), allowed: 1, store_fresh: 1, curve_factor: CURVE_FACTOR.to_bits(), ..FbInitGlobals::default() }
    }
}

/// What the set-up calls besides soft_shadows.rs' host: glTexImage1D and glTexImage2D with a 256-dword pixel array
/// its arguments before the pointer.
pub trait FbInitHost: SoftHost {
    fn image(&mut self, f: u32, args: &[u32], pixels: &[u32; 256]);
}

fn param(h: &mut impl FbInitHost, target: u32, name: u32, value: u32) {
    h.call(gl::TEX_PARAMETERI, &[target, name, value]);
}

/// The pbuffers' textures' parameters (wrap S, wrap T, mag, min).
fn params_mag_min(h: &mut impl FbInitHost) {
    param(h, en::TEXTURE_2D, en::WRAP_S, en::CLAMP);
    param(h, en::TEXTURE_2D, en::WRAP_T, en::CLAMP);
    param(h, en::TEXTURE_2D, en::MAG_FILTER, en::LINEAR);
    param(h, en::TEXTURE_2D, en::MIN_FILTER, en::LINEAR);
}

/// The lookups' parameters (wrap S, wrap T unless `no_t`, min, mag).
fn params_min_mag(h: &mut impl FbInitHost, target: u32, no_t: bool) {
    param(h, target, en::WRAP_S, en::CLAMP);
    if !no_t {
        param(h, target, en::WRAP_T, en::CLAMP);
    }
    param(h, target, en::MIN_FILTER, en::LINEAR);
    param(h, target, en::MAG_FILTER, en::LINEAR);
}

/// The vertex program: made, bound, its text loaded, unbound; with the text's address.
fn vertex_program(h: &mut impl FbInitHost, g: &mut FbInitGlobals, at: u32) {
    h.call(gl::ENABLE, &[VERTEX_PROGRAM]);
    g.vertex_program = h.generate(gl::GEN_PROGRAMS, 0x00a1_ddac);
    h.call(gl::BIND_PROGRAM, &[VERTEX_PROGRAM, g.vertex_program]);
    // _strlen of the text (the CRT's, run for real), then glProgramStringARB.
    h.text(gl::PROGRAM_STRING, &[VERTEX_PROGRAM, en::PROGRAM_FORMAT_ASCII, VERTEX_PROGRAM_TEXT.len() as u32, at], VERTEX_PROGRAM_TEXT);
    h.call(gl::BIND_PROGRAM, &[VERTEX_PROGRAM, 0]);
    h.call(gl::DISABLE, &[VERTEX_PROGRAM]);
    h.call(exe::PROGRAM_ERROR, &[at]);
}

/// GLRender::InitializeFrameBufferModifications.
pub fn initialize_frame_buffer_modifications(h: &mut impl FbInitHost, g: &mut FbInitGlobals) {
    if g.frame_buffer == 0 || g.allowed == 0 {
        return;
    }
    if h.call(exe::ARB_FRAGMENT_PROGRAM, &[]) & 0xff != 0 {
        h.call(exe::ARB_SET_UP, &[]);
        return;
    }
    if h.call(exe::PBUFFERS, &[]) != 0 {
        pbuffer_branch(h, g);
    }
    if h.call(exe::FRAMEBUFFER_OBJECTS, &[]) != 0 {
        framebuffer_object_branch(h, g);
    }
}

/// The six pbuffers' arrays cleared (each index's four in turn), set.
fn clear_pbuffers(g: &mut FbInitGlobals) {
    for k in 0..6 {
        g.pbuffers[k] = 0;
        g.dcs[k] = 0;
        g.contexts[k] = 0;
        g.textures[k] = 0;
    }
    g.set_up = 1;
}

/// : the frame copy a rectangle texture, the lookups as 2D textures, every pbuffer with a context of
/// its own sharing the window's lists, the curves as 2D textures.
fn pbuffer_branch(h: &mut impl FbInitHost, g: &mut FbInitGlobals) {
    if g.frame_copy == 0 {
        g.frame_copy = h.generate(gl::GEN_TEXTURES, 0x00a1_dd44);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, g.frame_copy]);
        h.call(gl::COPY_TEX_IMAGE_2D, &[en::TEXTURE_RECTANGLE, 0, en::RGBA8, 0, 0, g.width as u32, g.height as u32, 0]);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, 0]);
    }
    let tables = lookups();
    // (the global, the internal format, width, height).
    let shapes = [(0x00a1_dd38u32, en::RGBA8, 1u32, 0x100u32), (0x00a1_dd3c, en::RGBA, 0x100, 1), (0x00a1_dd40, en::RGBA, 1, 0x100)];
    for (k, &(global, internal, w, ht)) in shapes.iter().enumerate() {
        g.lookups[k] = h.generate(gl::GEN_TEXTURES, global);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.lookups[k]]);
        h.image(gl::TEX_IMAGE_2D, &[en::TEXTURE_2D, 0, internal, w, ht, 0, en::RGBA, en::UNSIGNED_BYTE], &tables[k]);
        params_min_mag(h, en::TEXTURE_2D, false);
    }
    clear_pbuffers(g);
    for (k, &size) in PBUFFER_SIZES.iter().enumerate() {
        g.pbuffers[k] = h.call(exe::CREATE_PBUFFER, &[size, size]);
        g.dcs[k] = h.call(gl::WGL_GET_PBUFFER_DC, &[g.pbuffers[k]]);
        g.contexts[k] = h.call(gl::WGL_CREATE_CONTEXT, &[g.dcs[k]]);
        h.call(gl::WGL_SHARE_LISTS, &[g.main_context, g.contexts[k]]);
        h.call(gl::WGL_MAKE_CURRENT, &[g.dcs[k], g.contexts[k]]);
        g.textures[k] = h.generate(gl::GEN_TEXTURES, 0x00a1_bc98 + 4 * k as u32);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.textures[k]]);
        params_mag_min(h);
        h.call(gl::WGL_MAKE_CURRENT, &[g.main_dc, g.main_context]);
    }
    (g.store_dc, g.store_context, g.store_pbuffer, g.store, g.store_fresh) = (0, 0, 0, 0, 1);
    g.store_pbuffer = h.call(exe::CREATE_PBUFFER, &[STORE_SIZE, STORE_SIZE]);
    g.store_dc = h.call(gl::WGL_GET_PBUFFER_DC, &[g.store_pbuffer]);
    g.store_context = h.call(gl::WGL_CREATE_CONTEXT, &[g.store_dc]);
    h.call(gl::WGL_SHARE_LISTS, &[g.main_context, g.store_context]);
    h.call(gl::WGL_MAKE_CURRENT, &[g.store_dc, g.store_context]);
    g.store = h.generate(gl::GEN_TEXTURES, 0x00a1_dd98);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.store]);
    params_mag_min(h);
    h.call(gl::WGL_MAKE_CURRENT, &[g.main_dc, g.main_context]);
    vertex_program(h, g, VERTEX_PROGRAM_AT_PBUFFERS);
    let tables = curve(f32::from_bits(g.curve_factor));
    let shapes = [(0x00a1_dd2cu32, 1u32, 0x100u32), (0x00a1_dd30, 0x100, 1), (0x00a1_dd34, 1, 0x100)];
    for (k, &(global, w, ht)) in shapes.iter().enumerate() {
        g.curves[k] = h.generate(gl::GEN_TEXTURES, global);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.curves[k]]);
        h.image(gl::TEX_IMAGE_2D, &[en::TEXTURE_2D, 0, en::RGBA8, w, ht, 0, en::RGBA, en::UNSIGNED_BYTE], &tables[k]);
        params_min_mag(h, en::TEXTURE_2D, false);
    }
}

fn framebuffer_object_branch(h: &mut impl FbInitHost, g: &mut FbInitGlobals) {
    h.call(exe::NOTHING, &[]);
    (g.pow2_width, g.pow2_height) = soft_shadow_step_03(g.width as u32, g.height as u32);
    if g.frame_copy == 0 {
        g.frame_copy = h.generate(gl::GEN_TEXTURES, 0x00a1_dd44);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.frame_copy]);
        h.call(gl::COPY_TEX_IMAGE_2D, &[en::TEXTURE_2D, 0, en::RGBA8, 0, 0, g.pow2_width, g.pow2_height, 0]);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, 0]);
    }
    let tables = lookups();
    let shapes = [(0x00a1_dd38u32, en::RGBA8), (0x00a1_dd3c, en::RGBA), (0x00a1_dd40, en::RGBA)];
    for (k, &(global, internal)) in shapes.iter().enumerate() {
        g.lookups[k] = h.generate(gl::GEN_TEXTURES, global);
        h.call(gl::BIND_TEXTURE, &[TEXTURE_1D, g.lookups[k]]);
        h.image(exe::TEX_IMAGE_1D, &[TEXTURE_1D, 0, internal, 0x100, 0, en::RGBA, en::UNSIGNED_BYTE], &tables[k]);
        params_min_mag(h, TEXTURE_1D, false);
    }
    // The window's DC and context kept in locals for the last wglMakeCurrent.
    let (dc, context) = (g.main_dc, g.main_context);
    clear_pbuffers(g);
    for (k, &size) in PBUFFER_SIZES.iter().enumerate() {
        g.pbuffers[k] = h.call(exe::CREATE_PBUFFER, &[size, size]);
        g.dcs[k] = h.call(gl::WGL_GET_PBUFFER_DC, &[g.pbuffers[k]]);
        g.contexts[k] = g.main_context;
        h.call(gl::WGL_MAKE_CURRENT, &[g.dcs[k], g.contexts[k]]);
        g.textures[k] = h.generate(gl::GEN_TEXTURES, 0x00a1_bc98 + 4 * k as u32);
        h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.textures[k]]);
        params_mag_min(h);
        h.call(gl::WGL_MAKE_CURRENT, &[g.main_dc, g.main_context]);
    }
    (g.store_dc, g.store_context, g.store_pbuffer, g.store, g.store_fresh) = (0, 0, 0, 0, 1);
    g.store_pbuffer = h.call(exe::CREATE_PBUFFER, &[STORE_SIZE, STORE_SIZE]);
    g.store_dc = h.call(gl::WGL_GET_PBUFFER_DC, &[g.store_pbuffer]);
    g.store_context = g.main_context;
    h.call(gl::WGL_MAKE_CURRENT, &[g.store_dc, g.store_context]);
    g.store = h.generate(gl::GEN_TEXTURES, 0x00a1_dd98);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.store]);
    params_mag_min(h);
    h.call(gl::WGL_MAKE_CURRENT, &[dc, context]);
    vertex_program(h, g, VERTEX_PROGRAM_AT_FBOS);
    let tables = curve(f32::from_bits(g.curve_factor));
    for (k, &global) in [0x00a1_dd2cu32, 0x00a1_dd30, 0x00a1_dd34].iter().enumerate() {
        g.curves[k] = h.generate(gl::GEN_TEXTURES, global);
        h.call(gl::BIND_TEXTURE, &[TEXTURE_1D, g.curves[k]]);
        h.image(exe::TEX_IMAGE_1D, &[TEXTURE_1D, 0, en::RGBA8, 0x100, 0, en::RGBA, en::UNSIGNED_BYTE], &tables[k]);
        params_min_mag(h, TEXTURE_1D, true);
    }
}

/// redemption frame-buffer set-up: the standalone flow run as the reference card (the capture machine's AMD card, which has
/// GL_ARB_fragment_program) answers it. The probe answers yes, so the only call out is, which
/// `arb_set_up` stands for (the glow's and the frame-buffer effects' resources: `Glow::new` and `EffectsGpu::new`), and
/// which sets. Any other call is a GL call the reference card never makes: counted, answered 0.
pub struct ReferenceCard<F: FnMut()> {
    pub arb_set_up: F,
    /// Calls other than the probe and (none on the reference card).
    pub other_calls: u32,
}

impl<F: FnMut()> SoftHost for ReferenceCard<F> {
    fn call(&mut self, f: u32, _: &[u32]) -> u32 {
        match f {
            exe::ARB_FRAGMENT_PROGRAM => 1,
            exe::ARB_SET_UP => {
                (self.arb_set_up)();
                0
            }
            _ => {
                self.other_calls += 1;
                0
            }
        }
    }
    fn generate(&mut self, _: u32, _: u32) -> u32 {
        self.other_calls += 1;
        0
    }
    fn get_integer(&mut self, _: u32) -> u32 {
        self.other_calls += 1;
        0
    }
    fn text(&mut self, _: u32, _: &[u32], _: &str) {
        self.other_calls += 1;
    }
}

impl<F: FnMut()> FbInitHost for ReferenceCard<F> {
    fn image(&mut self, _: u32, _: &[u32], _: &[u32; 256]) {
        self.other_calls += 1;
    }
}

pub fn viewer_set_up(frame_buffer: bool, arb_set_up: impl FnMut()) -> bool {
    let mut set_up = false;
    let mut arb = arb_set_up;
    let mut g = FbInitGlobals::image(frame_buffer);
    {
        let mut card = ReferenceCard {
            arb_set_up: || {
                arb();
                set_up = true;
            },
            other_calls: 0,
        };
        initialize_frame_buffer_modifications(&mut card, &mut g);
        debug_assert_eq!(card.other_calls, 0, "the reference card makes no call but the probe and");
    }
    set_up || g.set_up != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every call as (function, arguments), the names counting up; the pixel arrays kept.
    #[derive(Default)]
    struct Log {
        calls: Vec<(u32, Vec<u32>)>,
        images: Vec<[u32; 256]>,
        answers: std::collections::HashMap<u32, u32>,
        next: u32,
    }

    impl SoftHost for Log {
        fn call(&mut self, f: u32, args: &[u32]) -> u32 {
            self.calls.push((f, args.to_vec()));
            self.answers.get(&f).copied().unwrap_or(0)
        }
        fn generate(&mut self, f: u32, global: u32) -> u32 {
            self.calls.push((f, vec![1, global]));
            self.next += 1;
            self.next
        }
        fn get_integer(&mut self, pname: u32) -> u32 {
            self.calls.push((gl::GET_INTEGERV, vec![pname]));
            0
        }
        fn text(&mut self, f: u32, args: &[u32], _: &str) {
            self.calls.push((f, args.to_vec()));
        }
    }

    impl FbInitHost for Log {
        fn image(&mut self, f: u32, args: &[u32], pixels: &[u32; 256]) {
            self.calls.push((f, args.to_vec()));
            self.images.push(*pixels);
        }
    }

    #[test]
    fn the_lookups_chop_and_shift_into_their_channel() {
        let red: Vec<u32> = (0xea..=0xff).map(|i| lookup(i, RED_THRESHOLD)).collect();
        assert_eq!(red, [0, 8, 16, 25, 33, 42, 50, 59, 67, 76, 84, 93, 101, 110, 118, 127, 135, 144, 152, 161, 169, 178]);
        assert_eq!(lookup(0xe9, RED_THRESHOLD), 0);
        assert_eq!(lookup(0, RED_THRESHOLD), 0);
        // (255 - 216) / 39 * 255 * 0.7 = 178.49...: chopped.
        assert_eq!(lookup(0xff, GREEN_BLUE_THRESHOLD), 178);
        // 1 / 39 * 178.5 = 4.577: 4.
        assert_eq!(lookup(0xd9, GREEN_BLUE_THRESHOLD), 4);
        let t = lookups();
        let (r, gb) = (crate::glow::lut(0xea), crate::glow::lut(0xd8));
        for i in 0..256 {
            assert_eq!(t[0][i], u32::from(r[i]), "{i}");
            assert_eq!(t[1][i], u32::from(gb[i]) << 8, "{i}");
            assert_eq!(t[2][i], u32::from(gb[i]) << 16, "{i}");
        }
    }

    #[test]
    fn the_curve_is_the_s_curve_of_expected() {
        assert_eq!(fb_init_clamp(0.0, 0.5), 0.0);
        assert_eq!(fb_init_clamp(0.25, 0.5), 0.125);
        assert_eq!(fb_init_clamp(0.5, 0.5), 0.5);
        assert_eq!(fb_init_clamp(1.0, 0.5), 1.0);
        // (0.75 - 0.5) * 0.5 = 0.125, sqrt = 0.35355339 as a float, + 0.5.
        assert_eq!(fb_init_clamp(0.75, 0.5), (f64::from(0.125f32.sqrt()) + 0.5) as f32);
        assert_eq!(fb_init_clamp(0.25, 1.0), 0.25);
        assert_eq!(fb_init_clamp(-1.0, 0.5), 2.0);
        assert_eq!(fb_init_clamp(f32::INFINITY, 0.5), f32::INFINITY);
        // An infinite factor times 0 * 0: the x87's real indefinite.
        assert_eq!(fb_init_clamp(0.0, f32::INFINITY).to_bits(), 0xffc0_0000);
        // A signalling factor comes out quiet.
        assert_eq!(fb_init_clamp(0.25, f32::from_bits(0x7f80_0001)).to_bits(), 0x7fc0_0001);
        // The table: 0 at 0, 255 at 255, the curve's half at 128 / 255 just above 0.5.
        assert_eq!(curve_value(0, 0.5), 0);
        assert_eq!(curve_value(255, 0.5), 255);
        assert_eq!(curve_value(64, 0.5), 32);
        assert!(curve_value(128, 0.5) > 127);
        let c = curve(0.5);
        assert_eq!((c[1][255], c[2][255]), (255 << 8, 255 << 16));
        // A NaN factor: the lower half's entries chop the NaN to the integer indefinite's low dword, 0.
        assert_eq!(curve_value(10, f32::NAN), 0);
        assert_eq!(fistp_chop_low(-1.5), u32::MAX);
        assert_eq!(fistp_chop_low(1e300), 0);
    }

    /// The gate and the probe in the game's order: nothing without Frame Buffer or the byte; with
    /// GL_ARB_fragment_program (al tested, the high bytes dirty) alone.
    #[test]
    fn the_gate_takes_the_arb_set_up_alone() {
        let mut log = Log::default();
        let mut g = FbInitGlobals { frame_buffer: 0, allowed: 1, ..FbInitGlobals::default() };
        initialize_frame_buffer_modifications(&mut log, &mut g);
        assert!(log.calls.is_empty());
        g = FbInitGlobals { frame_buffer: 7, allowed: 0, ..FbInitGlobals::default() };
        initialize_frame_buffer_modifications(&mut log, &mut g);
        assert!(log.calls.is_empty());
        let mut log = Log { answers: [(exe::ARB_FRAGMENT_PROGRAM, 0xffff_ff01)].into(), ..Log::default() };
        let mut g = FbInitGlobals { frame_buffer: 2, allowed: 0x80, ..FbInitGlobals::default() };
        let before = g;
        initialize_frame_buffer_modifications(&mut log, &mut g);
        assert_eq!(log.calls, [(exe::ARB_FRAGMENT_PROGRAM, vec![]), (exe::ARB_SET_UP, vec![])]);
        assert_eq!(g, before);
        // al 0 with dirty high bytes: the two branches' probes, neither answering.
        let mut log = Log { answers: [(exe::ARB_FRAGMENT_PROGRAM, 0xffff_ff00)].into(), ..Log::default() };
        initialize_frame_buffer_modifications(&mut log, &mut g);
        assert_eq!(log.calls.iter().map(|c| c.0).collect::<Vec<_>>(), [exe::ARB_FRAGMENT_PROGRAM, exe::PBUFFERS, exe::FRAMEBUFFER_OBJECTS]);
    }

    /// The pbuffer branch: the rectangle frame copy of the screen, the lookups 1 x 256 / 256 x 1 / 1 x 256 2D textures
    /// (RGBA8, RGBA, RGBA), six pbuffers of their own contexts and the store's, the program at, the curves.
    #[test]
    fn the_pbuffer_branch_makes_its_own_contexts() {
        let answers = [(exe::PBUFFERS, 1), (exe::CREATE_PBUFFER, 0x50), (gl::WGL_GET_PBUFFER_DC, 0xdc), (gl::WGL_CREATE_CONTEXT, 0xcc)].into();
        let mut log = Log { answers, ..Log::default() };
        let mut g = FbInitGlobals { frame_buffer: 1, allowed: 1, width: 1280, height: 720, main_context: 0x11, main_dc: 0x22, curve_factor: CURVE_FACTOR.to_bits(), ..FbInitGlobals::default() };
        initialize_frame_buffer_modifications(&mut log, &mut g);
        let copy = log.calls.iter().find(|c| c.0 == gl::COPY_TEX_IMAGE_2D).expect("the frame copy");
        assert_eq!(copy.1, [en::TEXTURE_RECTANGLE, 0, en::RGBA8, 0, 0, 1280, 720, 0]);
        let images: Vec<&Vec<u32>> = log.calls.iter().filter(|c| c.0 == gl::TEX_IMAGE_2D).map(|c| &c.1).collect();
        assert_eq!(images.len(), 6);
        assert_eq!(images[0][2..5], [en::RGBA8, 1, 0x100]);
        assert_eq!(images[1][2..5], [en::RGBA, 0x100, 1]);
        assert_eq!(images[2][2..5], [en::RGBA, 1, 0x100]);
        assert_eq!(images[3][2..5], [en::RGBA8, 1, 0x100]);
        assert_eq!(images[4][2..5], [en::RGBA8, 0x100, 1]);
        assert_eq!(log.images[0], lookups()[0]);
        assert_eq!(log.images[5], curve(0.5)[2]);
        let sizes: Vec<u32> = log.calls.iter().filter(|c| c.0 == exe::CREATE_PBUFFER).map(|c| c.1[0]).collect();
        assert_eq!(sizes, [0x40, 0x80, 0x100, 0x200, 0x100, 0x100, 0x80]);
        assert_eq!(log.calls.iter().filter(|c| c.0 == gl::WGL_SHARE_LISTS).count(), 7);
        assert!(log.calls.iter().filter(|c| c.0 == gl::WGL_SHARE_LISTS).all(|c| c.1 == [0x11, 0xcc]));
        assert_eq!((g.pbuffers, g.contexts, g.set_up, g.store_fresh, g.store_context), ([0x50; 6], [0xcc; 6], 1, 1, 0xcc));
        assert!(log.calls.iter().any(|c| *c == (gl::PROGRAM_STRING, vec![VERTEX_PROGRAM, en::PROGRAM_FORMAT_ASCII, VERTEX_PROGRAM_TEXT.len() as u32, VERTEX_PROGRAM_AT_PBUFFERS])));
        assert_eq!(log.calls.iter().filter(|c| c.0 == exe::TEX_IMAGE_1D).count(), 0);
        // The second branch's probe follows the first branch (it answers 0 here).
        let n = log.calls.len();
        assert_eq!((log.calls[n - 2].0, log.calls[n - 1].0), (gl::TEX_PARAMETERI, exe::FRAMEBUFFER_OBJECTS));
        // The frame copy is made only when is 0.
        let mut log = Log { answers: [(exe::PBUFFERS, 1)].into(), ..Log::default() };
        let mut g = FbInitGlobals { frame_buffer: 1, allowed: 1, frame_copy: 9, ..FbInitGlobals::default() };
        initialize_frame_buffer_modifications(&mut log, &mut g);
        assert!(!log.calls.iter().any(|c| c.0 == gl::COPY_TEX_IMAGE_2D));
        assert_eq!(g.frame_copy, 9);
    }

    /// The framebuffer-object branch: first, powers of two for the 2D frame copy, the
    /// lookups and curves 1D, the pbuffers on the window's context (no wglCreateContext, no wglShareLists), the curves
    /// without wrap T, the program at.
    #[test]
    fn the_framebuffer_object_branch_shares_the_window_context() {
        let answers = [(exe::FRAMEBUFFER_OBJECTS, 1), (exe::CREATE_PBUFFER, 0x50), (gl::WGL_GET_PBUFFER_DC, 0xdc)].into();
        let mut log = Log { answers, ..Log::default() };
        let mut g = FbInitGlobals { frame_buffer: 1, allowed: 1, width: 800, height: 600, main_context: 0x11, main_dc: 0x22, curve_factor: CURVE_FACTOR.to_bits(), ..FbInitGlobals::default() };
        initialize_frame_buffer_modifications(&mut log, &mut g);
        assert_eq!(log.calls[3], (exe::NOTHING, vec![]));
        assert_eq!((g.pow2_width, g.pow2_height), (1024, 1024));
        let copy = log.calls.iter().find(|c| c.0 == gl::COPY_TEX_IMAGE_2D).expect("the frame copy");
        assert_eq!(copy.1, [en::TEXTURE_2D, 0, en::RGBA8, 0, 0, 1024, 1024, 0]);
        assert_eq!(log.calls.iter().filter(|c| c.0 == exe::TEX_IMAGE_1D).count(), 6);
        assert!(!log.calls.iter().any(|c| c.0 == gl::WGL_CREATE_CONTEXT || c.0 == gl::WGL_SHARE_LISTS || c.0 == gl::TEX_IMAGE_2D));
        assert_eq!((g.contexts, g.store_context), ([0x11; 6], 0x11));
        assert!(log.calls.iter().any(|c| *c == (gl::PROGRAM_STRING, vec![VERTEX_PROGRAM, en::PROGRAM_FORMAT_ASCII, VERTEX_PROGRAM_TEXT.len() as u32, VERTEX_PROGRAM_AT_FBOS])));
        // The curves' parameters: wrap S, min, mag (three each).
        let tail: Vec<u32> = log.calls.iter().rev().take(3).map(|c| c.1[1]).collect();
        assert_eq!(tail, [en::MAG_FILTER, en::MIN_FILTER, en::WRAP_S]);
    }

    /// redemption set-up: with Frame Buffer the reference card's runs once and the effects are set up
    /// without it nothing runs.
    #[test]
    fn the_viewer_takes_the_reference_cards_arm() {
        let mut ran = 0;
        assert!(viewer_set_up(true, || ran += 1));
        assert_eq!(ran, 1);
        assert!(!viewer_set_up(false, || ran += 1));
        assert_eq!(ran, 1);
    }
}
