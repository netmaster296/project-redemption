use crate::soft_shadows::{SoftHost, en, gl};

/// One of programs: the global its name goes to, where its text is, the text.
#[derive(Clone, Copy, Debug)]
pub struct Program {
    pub global: u32,
    pub at: u32,
    pub text: &'static str,
}

/// programs in its order.
pub const PROGRAMS: [Program; 10] = [
    // Program mode 0x512.
    Program { global: 0x00a1de50, at: 0x0098ab08, text: "" },
    // Program mode 100.
    Program { global: 0x00a1de48, at: 0x0098a990, text: "" },
    // Program mode 0x32.
    Program { global: 0x00a1de44, at: 0x0098a8b8, text: "" },
    // Program mode 0x128.
    Program { global: 0x00a1de40, at: 0x0098a7a0, text: "" },
    // Program mode 0x16.
    Program { global: 0x00a1de3c, at: 0x0098a678, text: "" },
    // Program mode 1.
    Program { global: 0x00a1de2c, at: 0x0098a508, text: "" },
    // Program mode 4.
    Program { global: 0x00a1de30, at: 0x0098a478, text: "" },
    // Program mode 0x2048.
    Program { global: 0x00a1de34, at: 0x0098a3e8, text: "" },
    // Program mode 8.
    Program { global: 0x00a1de38, at: 0x0098a1f8, text: "" },
    // Program mode 0x1024.
    Program { global: 0x00a1de54, at: 0x00989fa8, text: "" },
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Programs {
    /// (mode 1), 30 (4), 34 (0x2048), 38 (8), 3c (0x16), 40 (0x128), 44 (0x32), 48 (100), 4c (0x256
    /// soft_shadows.rs), 50 (0x512), 54 (0x1024).
    pub names: [u32; 11],
}

impl Programs {
    /// The name in the global `at`.
    pub fn of(&self, at: u32) -> u32 {
        self.names[((at - 0x00a1_de2c) / 4) as usize]
    }
    pub fn set(&mut self, at: u32, name: u32) {
        self.names[((at - 0x00a1_de2c) / 4) as usize] = name;
    }
}

pub const ENV_FB_PARAM_C: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
pub const ENV_FB_PARAM_B: [f32; 4] = [0.0, 1.0, 0.0, 0.0];
pub const ENV_FB_PARAM_A: [f32; 4] = [0.0, 0.0, 1.0, 0.0];
pub const ENV_FB_PARAM_F: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
pub const ENV_FB_PARAM_E: [f32; 4] = [0.0, 1.0, 0.0, 0.0];
pub const ENV_FB_PARAM_D: [f32; 4] = [0.0, 0.0, 1.0, 0.0];
/// Program 0x1024's env 7: the overlay's alpha bias 0.5.
pub const ENV_FB_PARAM_G: [f32; 4] = [0.0, 0.0, 0.0, 0.5];

/// TEXTURE_1D.
pub const TEXTURE_1D: u32 = 0x0de0;
/// TEXTURE_CUBE_MAP.
pub const TEXTURE_CUBE_MAP: u32 = 0x8513;

/// : the ten programs made and loaded, glGetIntegerv of the error
/// position after each (not read), the fragment programs off again.
pub fn fb_setup_step_02(h: &mut impl SoftHost, p: &mut Programs) {
    h.call(gl::ENABLE, &[en::FRAGMENT_PROGRAM]);
    for program in &PROGRAMS {
        let name = h.generate(gl::GEN_PROGRAMS, program.global);
        p.set(program.global, name);
        h.call(gl::BIND_PROGRAM, &[en::FRAGMENT_PROGRAM, name]);
        h.text(gl::PROGRAM_STRING, &[en::FRAGMENT_PROGRAM, en::PROGRAM_FORMAT_ASCII, program.text.len() as u32, program.at], program.text);
        h.get_integer(en::PROGRAM_ERROR_POSITION);
    }
    h.call(gl::DISABLE, &[en::FRAGMENT_PROGRAM]);
}

fn env(h: &mut impl SoftHost, index: u32, v: [f32; 4]) {
    h.call(gl::PROGRAM_ENV_4FV, &[en::FRAGMENT_PROGRAM, index, v[0].to_bits(), v[1].to_bits(), v[2].to_bits(), v[3].to_bits()]);
}

fn program(h: &mut impl SoftHost, name: u32) {
    h.call(gl::ENABLE, &[en::FRAGMENT_PROGRAM]);
    h.call(gl::BIND_PROGRAM, &[en::FRAGMENT_PROGRAM, name]);
}

/// Modes 1 and 0x512: unit 0 the rectangle texture `t[0]`, units 1-3 the 1D textures `t[1..4]`, each GL_CLAMP and
/// GL_LINEAR (the rectangle's wrap T too; min before mag), unit 0 active again.
fn lookups(h: &mut impl SoftHost, t: [u32; 4]) {
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
    h.call(gl::ENABLE, &[en::TEXTURE_RECTANGLE]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, t[0]]);
    h.call(gl::TEX_PARAMETERI, &[en::TEXTURE_RECTANGLE, en::WRAP_S, en::CLAMP]);
    h.call(gl::TEX_PARAMETERI, &[en::TEXTURE_RECTANGLE, en::WRAP_T, en::CLAMP]);
    h.call(gl::TEX_PARAMETERI, &[en::TEXTURE_RECTANGLE, en::MIN_FILTER, en::LINEAR]);
    h.call(gl::TEX_PARAMETERI, &[en::TEXTURE_RECTANGLE, en::MAG_FILTER, en::LINEAR]);
    for (k, &texture) in t[1..].iter().enumerate() {
        h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + 1 + k as u32]);
        h.call(gl::ENABLE, &[TEXTURE_1D]);
        h.call(gl::BIND_TEXTURE, &[TEXTURE_1D, texture]);
        h.call(gl::TEX_PARAMETERI, &[TEXTURE_1D, en::WRAP_S, en::CLAMP]);
        h.call(gl::TEX_PARAMETERI, &[TEXTURE_1D, en::MIN_FILTER, en::LINEAR]);
        h.call(gl::TEX_PARAMETERI, &[TEXTURE_1D, en::MAG_FILTER, en::LINEAR]);
    }
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
}

/// : the program and the state each mode needs. Modes 1 (the glow's
/// bright pass), 4, 8, 0x16, 0x32, 100, 0x128, 0x256, 0x512, 0x1024, 0x2048 bind their program; 2 turns the
/// programs and every texture target of units 0-3 off; any other value does nothing.
pub fn fb_setup_step_03(h: &mut impl SoftHost, mode: u32, t: [u32; 4], p: &Programs) {
    match mode {
        1 => {
            lookups(h, t);
            program(h, p.of(0x00a1_de2c));
            env(h, 0, ENV_FB_PARAM_C);
            env(h, 1, ENV_FB_PARAM_B);
            env(h, 2, ENV_FB_PARAM_A);
        }
        2 => {
            h.call(gl::DISABLE, &[en::FRAGMENT_PROGRAM]);
            h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
            h.call(gl::DISABLE, &[en::TEXTURE_2D]);
            h.call(gl::DISABLE, &[en::TEXTURE_RECTANGLE]);
            h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, 0]);
            for unit in 1..4u32 {
                h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + unit]);
                // Unit 1 turns 1D off first, units 2 and 3 the 2D target; units 1 and 2 unbind 1D, 2D, the rectangle,
                // unit 3 2D, 1D, the cube map, the rectangle.
                let disables: [u32; 4] =
                    if unit == 1 { [TEXTURE_1D, en::TEXTURE_2D, en::TEXTURE_RECTANGLE, TEXTURE_CUBE_MAP] } else { [en::TEXTURE_2D, TEXTURE_1D, en::TEXTURE_RECTANGLE, TEXTURE_CUBE_MAP] };
                for cap in disables {
                    h.call(gl::DISABLE, &[cap]);
                }
                let binds: &[u32] =
                    if unit == 3 { &[en::TEXTURE_2D, TEXTURE_1D, TEXTURE_CUBE_MAP, en::TEXTURE_RECTANGLE] } else { &[TEXTURE_1D, en::TEXTURE_2D, en::TEXTURE_RECTANGLE] };
                for &target in binds {
                    h.call(gl::BIND_TEXTURE, &[target, 0]);
                }
            }
            h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
        }
        4 => program(h, p.of(0x00a1_de30)),
        8 => program(h, p.of(0x00a1_de38)),
        0x16 => {
            env(h, 3, ENV_FB_PARAM_F);
            env(h, 4, ENV_FB_PARAM_E);
            env(h, 5, ENV_FB_PARAM_D);
            program(h, p.of(0x00a1_de3c));
        }
        0x32 => program(h, p.of(0x00a1_de44)),
        100 => program(h, p.of(0x00a1_de48)),
        0x128 => program(h, p.of(0x00a1_de40)),
        0x256 => program(h, p.of(0x00a1_de4c)),
        0x512 => {
            lookups(h, t);
            program(h, p.of(0x00a1_de50));
            env(h, 0, [1.0, 0.0, 0.0, 0.0]);
            env(h, 1, [0.0, 1.0, 0.0, 0.0]);
            env(h, 2, [0.0, 0.0, 1.0, 0.0]);
        }
        0x1024 => {
            h.call(gl::ENABLE, &[en::FRAGMENT_PROGRAM]);
            env(h, 7, ENV_FB_PARAM_G);
            h.call(gl::BIND_PROGRAM, &[en::FRAGMENT_PROGRAM, p.of(0x00a1_de54)]);
        }
        0x2048 => program(h, p.of(0x00a1_de34)),
        _ => {}
    }
}

pub trait StencilList {
    fn count(&mut self) -> i32;
    fn item(&mut self, i: i32) -> u32;
    fn draw(&mut self, gob: u32);
}

/// glColorMask, glStencilOp, glStencilFunc (the imports).
pub const GL_COLOR_MASK: u32 = 0x0098_63a4;
pub const GL_STENCIL_OP: u32 = 0x0098_6364;
pub const GL_STENCIL_FUNC: u32 = 0x0098_6368;
/// GLRender's capability table entry 0xa: GL_STENCIL_TEST.
pub const CAP_STENCIL_TEST: u32 = 2960;

/// Scene::virtual method: the stencil test on, colour
/// writes off, glStencilOp(KEEP, KEEP, REPLACE), glStencilMask(1), glStencilFunc(GL_ALWAYS, 1, 0xff): each Gob of the
/// list drawn sets the stencil's bit 0 where it passes the depth test (the bit distortion reads
/// glStencilFunc(GL_LESS, 0, 1)); then colour writes on, the stencil mask 0xff, the test off.
pub fn stencil_pass_submit(h: &mut impl SoftHost, list: &mut impl StencilList) {
    h.call(gl::ENABLE, &[CAP_STENCIL_TEST]);
    h.call(GL_COLOR_MASK, &[0, 0, 0, 0]);
    h.call(GL_STENCIL_OP, &[0x1e00, 0x1e00, 0x1e01]);
    h.call(gl::STENCIL_MASK, &[1]);
    h.call(GL_STENCIL_FUNC, &[0x207, 1, 0xff]);
    let mut i = 0;
    while i < list.count() {
        let gob = list.item(i);
        list.draw(gob);
        i += 1;
    }
    h.call(GL_COLOR_MASK, &[1, 1, 1, 1]);
    h.call(gl::STENCIL_MASK, &[0xff]);
    h.call(gl::DISABLE, &[CAP_STENCIL_TEST]);
}

/// (the slot, the texture; Scene::virtual method calls it with 0, 1, 2 for dirtytex, dirtytex2 and
/// dirtytex3): [slot] = texture, unchecked in the engine (the three slots are the ones any caller names).
pub fn fb_setup_step_01(slots: &mut [u32; 3], slot: u32, texture: u32) {
    if let Some(s) = slots.get_mut(slot as usize) {
        *s = texture;
    }
}

/// the game's AurMultiTextureAvailable.
pub const AUR_MULTI_TEXTURE: u32 = 0x0048_4710;
pub const GL_PROGRAM_ENV_4F: u32 = 0x00a3_2dec;
pub const GL_MULTI_TEX_COORD3F: u32 = 0x00a3_2ad8;
/// A texture object's bind and its (an int the distortion pass reads and drops), as calls.
pub const TEXTURE_BIND: u32 = 0xf000_00b8;
pub const TEXTURE_48: u32 = 0xf000_0048;
/// GL_VERTEX_PROGRAM_ARB and GL_REPEAT.
pub const VERTEX_PROGRAM: u32 = 0x8620;
pub const REPEAT: u32 = 0x2901;
/// GLRender's capability table entry 1: GL_ALPHA_TEST.
pub const CAP_ALPHA_TEST: u32 = 3008;

/// The globals the three effect passes read and write (each field names its address).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PassGlobals {
    pub width: i32,
    pub height: i32,
    /// : the texture unit the passes last chose (0x84c0 + it after AurMultiTextureAvailable).
    pub unit: u32,
    pub distortion: u32,
    pub noise: u32,
    pub clairvoyance: u32,
    pub fury: u32,
    /// : the 128 x 128 store's texture name.
    pub store: u32,
    /// : the distortion's vertex program.
    pub vertex_program: u32,
    pub alternate: u8,
    pub alternate_low: i32,
    pub alternate_high: i32,
    /// : the video quad's colour alpha (0.85).
    pub overlay_alpha: f32,
}

/// set and, with multitexture, that unit active (the passes' idiom).
fn choose_unit(h: &mut impl SoftHost, g: &mut PassGlobals, unit: u32) {
    g.unit = unit;
    if h.call(AUR_MULTI_TEXTURE, &[]) != 0 {
        h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0.wrapping_add(g.unit)]);
    }
}

fn params(h: &mut impl SoftHost, target: u32) {
    h.call(gl::TEX_PARAMETERI, &[target, en::WRAP_S, en::CLAMP]);
    h.call(gl::TEX_PARAMETERI, &[target, en::WRAP_T, en::CLAMP]);
    h.call(gl::TEX_PARAMETERI, &[target, en::MIN_FILTER, en::LINEAR]);
    h.call(gl::TEX_PARAMETERI, &[target, en::MAG_FILTER, en::LINEAR]);
}

fn ortho(h: &mut impl SoftHost, g: &PassGlobals) {
    let mut a = Vec::with_capacity(12);
    for v in [0.0, f64::from(g.width), 0.0, f64::from(g.height), -1.0, 1.0] {
        let b = f64::to_bits(v);
        a.extend([b as u32, (b >> 32) as u32]);
    }
    h.call(gl::ORTHO, &a);
}

fn corner(i: u32, low: f32, high: f32, which: [u32; 2]) -> f32 {
    if i == which[0] || i == which[1] { low } else { high }
}

/// : the screen's ortho pushed, the
/// vertex program with env 15 = (0, 1, 0, 0), distortiontex on unit 0, nothing on unit 1, the frame on unit 2, program
/// 100, the stencil test GL_LESS 0 & 1, one quad (T0 0..1 with t 0 at the top
/// T1 (W / 10, H / 10), T2 the pixel), the state put back.
pub fn fb_setup_step_05(h: &mut impl SoftHost, g: &mut PassGlobals, p: &Programs, frame: u32) {
    let (w, hh) = (g.width as f32, g.height as f32);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::PUSH_MATRIX, &[]);
    h.call(gl::LOAD_IDENTITY, &[]);
    ortho(h, g);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::PUSH_MATRIX, &[]);
    h.call(gl::LOAD_IDENTITY, &[]);
    h.call(gl::VIEWPORT, &[0, 0, g.width as u32, g.height as u32]);
    h.call(gl::ENABLE, &[VERTEX_PROGRAM]);
    h.call(GL_PROGRAM_ENV_4F, &[VERTEX_PROGRAM, 0xf, 0, 1f32.to_bits(), 0, 0]);
    h.call(gl::BIND_PROGRAM, &[VERTEX_PROGRAM, g.vertex_program]);
    // dispatch table int, converted (fild, fstp) and not used.
    h.call(TEXTURE_48, &[g.distortion]);
    h.call(gl::ENABLE, &[en::BLEND]);
    h.call(gl::BLEND_FUNC, &[en::ONE, en::ZERO]);
    choose_unit(h, g, 0);
    h.call(gl::ENABLE, &[en::TEXTURE_2D]);
    h.call(TEXTURE_BIND, &[g.distortion]);
    params(h, en::TEXTURE_2D);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + 1]);
    h.call(gl::ENABLE, &[en::TEXTURE_2D]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, 0]);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + 2]);
    h.call(gl::ENABLE, &[en::TEXTURE_RECTANGLE]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, frame]);
    params(h, en::TEXTURE_RECTANGLE);
    fb_setup_step_03(h, 100, [0; 4], p);
    h.call(gl::ENABLE, &[CAP_STENCIL_TEST]);
    h.call(GL_STENCIL_FUNC, &[0x201, 0, 1]);
    h.call(GL_STENCIL_OP, &[0x1e00, 0x1e00, 0x1e00]);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
    h.call(gl::BEGIN, &[en::QUADS]);
    // fild, fdiv by the double 10.0, fstp dword.
    let (tw, th) = ((f64::from(g.width) / 10.0) as f32, (f64::from(g.height) / 10.0) as f32);
    for i in 0..4 {
        h.call(gl::COLOR4F, &[1f32.to_bits(); 4]);
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0, corner(i, 0.0, 1.0, [0, 1]).to_bits(), corner(i, 0.0, 1.0, [0, 3]).to_bits()]);
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0 + 1, tw.to_bits(), th.to_bits()]);
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0 + 2, corner(i, 0.0, w, [0, 1]).to_bits(), corner(i, hh, 0.0, [0, 3]).to_bits()]);
        h.call(gl::VERTEX3F, &[corner(i, 0.0, w, [0, 1]).to_bits(), corner(i, hh, 0.0, [0, 3]).to_bits(), 0]);
    }
    h.call(gl::END, &[]);
    h.call(gl::DISABLE, &[CAP_STENCIL_TEST]);
    fb_setup_step_03(h, 2, [0; 4], p);
    h.call(gl::DISABLE, &[VERTEX_PROGRAM]);
    h.call(gl::BIND_PROGRAM, &[VERTEX_PROGRAM, 0]);
    choose_unit(h, g, 0);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::POP_MATRIX, &[]);
}

/// (`frame` the frame-copy rectangle, `held` its second argument): blend ONE, ZERO; the frame on unit 0
/// filmnoisetex on unit 1 with GL_REPEAT, program 0x32; one quad, T1's t 7.5 at the bottom and 0 at the top, its s 7.5 at
/// the left edge (0 when `held`) and 0 at the right.
pub fn fb_setup_step_06(h: &mut impl SoftHost, g: &mut PassGlobals, p: &Programs, frame: u32, held: u8) {
    let (w, hh) = (g.width as f32, g.height as f32);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::PUSH_MATRIX, &[]);
    h.call(gl::LOAD_IDENTITY, &[]);
    ortho(h, g);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::PUSH_MATRIX, &[]);
    h.call(gl::LOAD_IDENTITY, &[]);
    h.call(gl::BLEND_FUNC, &[en::ONE, en::ZERO]);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
    h.call(gl::ENABLE, &[en::TEXTURE_RECTANGLE]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, frame]);
    params(h, en::TEXTURE_RECTANGLE);
    choose_unit(h, g, 1);
    h.call(gl::ENABLE, &[en::TEXTURE_2D]);
    h.call(TEXTURE_BIND, &[g.noise]);
    h.call(gl::TEX_PARAMETERI, &[en::TEXTURE_2D, en::WRAP_S, REPEAT]);
    h.call(gl::TEX_PARAMETERI, &[en::TEXTURE_2D, en::WRAP_T, REPEAT]);
    fb_setup_step_03(h, 0x32, [0; 4], p);
    h.call(gl::BEGIN, &[en::QUADS]);
    const TILE: f32 = 7.5;
    for i in 0..4 {
        h.call(gl::COLOR4F, &[1f32.to_bits(); 4]);
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0, corner(i, 0.0, w, [0, 1]).to_bits(), corner(i, hh, 0.0, [0, 3]).to_bits()]);
        let s = if i == 0 || i == 1 { if held != 0 { 0.0 } else { TILE } } else { 0.0f32 };
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0 + 1, s.to_bits(), corner(i, 0.0, TILE, [0, 3]).to_bits()]);
        h.call(gl::VERTEX3F, &[corner(i, 0.0, w, [0, 1]).to_bits(), corner(i, hh, 0.0, [0, 3]).to_bits(), 0]);
    }
    h.call(gl::END, &[]);
    fb_setup_step_03(h, 2, [0; 4], p);
    choose_unit(h, g, 0);
    h.call(gl::DISABLE, &[en::TEXTURE_RECTANGLE]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_RECTANGLE, 0]);
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::POP_MATRIX, &[]);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::POP_MATRIX, &[]);
}

pub fn fb_setup_step_04(h: &mut impl SoftHost, g: &mut PassGlobals, p: &Programs, fury: u8) {
    h.call(gl::MATRIX_MODE, &[en::PROJECTION]);
    h.call(gl::LOAD_IDENTITY, &[]);
    ortho(h, g);
    h.call(gl::MATRIX_MODE, &[en::MODELVIEW]);
    h.call(gl::LOAD_IDENTITY, &[]);
    h.call(gl::VIEWPORT, &[0, 0, g.width as u32, g.height as u32]);
    h.call(gl::DISABLE, &[en::DEPTH_TEST]);
    h.call(gl::ENABLE, &[CAP_ALPHA_TEST]);
    h.call(gl::ENABLE, &[crate::soft_shadows::CAP_BLEND]);
    h.call(gl::BLEND_FUNC, &[en::SRC_ALPHA, en::ONE_MINUS_SRC_ALPHA]);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
    h.call(gl::ENABLE, &[en::TEXTURE_2D]);
    h.call(TEXTURE_BIND, &[g.distortion]);
    params(h, en::TEXTURE_2D);
    choose_unit(h, g, 1);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, 0]);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + 2]);
    h.call(gl::ENABLE, &[en::TEXTURE_RECTANGLE]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, g.store]);
    params(h, en::TEXTURE_2D);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + 3]);
    h.call(gl::ENABLE, &[en::TEXTURE_2D]);
    h.call(TEXTURE_BIND, &[if fury != 0 { g.fury } else { g.clairvoyance }]);
    params(h, en::TEXTURE_2D);
    fb_setup_step_03(h, 0x1024, [0; 4], p);
    h.call(gl::DISABLE, &[en::LIGHTING]);
    h.call(gl::BEGIN, &[en::QUADS]);
    const K: f32 = 0.15625;
    const MARGIN: f64 = 25.0;
    for i in 0..4 {
        h.call(gl::COLOR4F, &[1f32.to_bits(), 1f32.to_bits(), 1f32.to_bits(), g.overlay_alpha.to_bits()]);
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0, corner(i, 0.0, 1.0, [0, 1]).to_bits(), corner(i, 1.0, 0.0, [0, 3]).to_bits()]);
        h.call(GL_MULTI_TEX_COORD3F, &[en::TEXTURE0 + 1, K.to_bits(), 0, corner(i, 0.0, 1.0, [0, 1]).to_bits()]);
        h.call(GL_MULTI_TEX_COORD3F, &[en::TEXTURE0 + 2, 0, K.to_bits(), corner(i, 1.0, 0.0, [0, 3]).to_bits()]);
        h.call(gl::MULTI_TEX_COORD2F, &[en::TEXTURE0 + 3, corner(i, 0.0, 1.0, [0, 1]).to_bits(), corner(i, 1.0, 0.0, [0, 3]).to_bits()]);
        // The corners as doubles (fild, fadd / fsub 25.0, fstp qword), rounded to floats when pushed.
        let x = if i == 0 || i == 1 { -MARGIN } else { f64::from(g.width) + MARGIN };
        let y = if g.alternate != 0 {
            if i == 0 || i == 3 { f64::from(g.alternate_high) + MARGIN } else { f64::from(g.alternate_low) - MARGIN }
        } else if i == 0 || i == 3 {
            f64::from(g.height) + MARGIN
        } else {
            -MARGIN
        };
        h.call(gl::VERTEX3F, &[(x as f32).to_bits(), (y as f32).to_bits(), 0]);
    }
    h.call(gl::END, &[]);
    h.call(gl::FLUSH, &[]);
    fb_setup_step_03(h, 2, [0; 4], p);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0 + 2]);
    h.call(gl::BIND_TEXTURE, &[en::TEXTURE_2D, 0]);
    h.call(gl::DISABLE, &[en::TEXTURE_2D]);
    h.call(gl::ACTIVE_TEXTURE, &[en::TEXTURE0]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<(u32, Vec<u32>)>, u32);

    impl SoftHost for Log {
        fn call(&mut self, f: u32, args: &[u32]) -> u32 {
            self.0.push((f, args.to_vec()));
            0
        }
        fn generate(&mut self, f: u32, global: u32) -> u32 {
            self.0.push((f, vec![1, global]));
            self.1 += 1;
            self.1
        }
        fn get_integer(&mut self, pname: u32) -> u32 {
            self.0.push((gl::GET_INTEGERV, vec![pname]));
            0
        }
        fn text(&mut self, f: u32, args: &[u32], _: &str) {
            self.0.push((f, args.to_vec()));
        }
    }

    /// Mode 2 turns everything off; an unknown mode does nothing; mode 0x1024 sets env 7 between enabling and binding.
    #[test]
    fn the_modes_set_what_expected() {
        let p = Programs { names: std::array::from_fn(|k| 0x100 + k as u32) };
        let mut h = Log::default();
        fb_setup_step_03(&mut h, 3, [0; 4], &p);
        assert!(h.0.is_empty());
        fb_setup_step_03(&mut h, 0x1024, [0; 4], &p);
        assert_eq!(h.0[1], (gl::PROGRAM_ENV_4FV, vec![en::FRAGMENT_PROGRAM, 7, 0, 0, 0, 0.5f32.to_bits()]));
        assert_eq!(h.0[2], (gl::BIND_PROGRAM, vec![en::FRAGMENT_PROGRAM, 0x10a]));
        let mut h = Log::default();
        fb_setup_step_03(&mut h, 2, [0; 4], &p);
        assert_eq!(h.0[0], (gl::DISABLE, vec![en::FRAGMENT_PROGRAM]));
        assert_eq!(h.0.iter().filter(|c| c.0 == gl::ACTIVE_TEXTURE).count(), 5);
        let mut h = Log::default();
        fb_setup_step_03(&mut h, 0x256, [0; 4], &p);
        assert_eq!(h.0[1].1[1], 0x108, "mode 0x256 binds (soft_shadows.rs' program)");
    }

    struct List(Vec<u32>, Vec<u32>);

    impl StencilList for List {
        fn count(&mut self) -> i32 {
            self.0.len() as i32
        }
        fn item(&mut self, i: i32) -> u32 {
            self.0[i as usize]
        }
        fn draw(&mut self, gob: u32) {
            self.1.push(gob);
        }
    }

    /// virtual method's state: bit 0 (mask 1) replaced with 1 where a Gob passes; every Gob of the list drawn in order.
    #[test]
    fn the_stencil_list_writes_bit_zero() {
        let mut h = Log::default();
        let mut list = List(vec![7, 9], Vec::new());
        stencil_pass_submit(&mut h, &mut list);
        assert_eq!(list.1, [7, 9]);
        assert_eq!(h.0[2], (GL_STENCIL_OP, vec![0x1e00, 0x1e00, 0x1e01]));
        assert_eq!(h.0[3], (gl::STENCIL_MASK, vec![1]));
        assert_eq!(h.0[4], (GL_STENCIL_FUNC, vec![0x207, 1, 0xff]));
        let mut slots = [0; 3];
        fb_setup_step_01(&mut slots, 2, 0x55);
        fb_setup_step_01(&mut slots, 3, 0x66);
        assert_eq!(slots, [0, 0, 0x55]);
    }
}
