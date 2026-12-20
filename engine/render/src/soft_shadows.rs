//! soft_shadows_gpu.rs draws that; this file is what the engine calls, in its order.

/// The OpenGL imports (import-table slots) and the extension pointers (InitExtensions' globals) called.
pub mod gl {
    pub const ENABLE: u32 = 0x0098_6268;
    pub const BLEND_FUNC: u32 = 0x0098_626c;
    pub const CLEAR: u32 = 0x0098_6274;
    pub const COLOR4F: u32 = 0x0098_6278;
    pub const PUSH_ATTRIB: u32 = 0x0098_627c;
    pub const POP_ATTRIB: u32 = 0x0098_6280;
    pub const CLEAR_COLOR: u32 = 0x0098_6298;
    pub const ORTHO: u32 = 0x0098_629c;
    pub const DISABLE: u32 = 0x0098_62a0;
    pub const LOAD_IDENTITY: u32 = 0x0098_62a4;
    pub const MATRIX_MODE: u32 = 0x0098_62a8;
    pub const TEX_PARAMETERI: u32 = 0x0098_62b4;
    pub const BIND_TEXTURE: u32 = 0x0098_62b8;
    pub const GEN_TEXTURES: u32 = 0x0098_62c0;
    pub const GET_INTEGERV: u32 = 0x0098_62cc;
    pub const END: u32 = 0x0098_62d4;
    pub const BEGIN: u32 = 0x0098_62e4;
    pub const POP_MATRIX: u32 = 0x0098_62e8;
    pub const VERTEX3F: u32 = 0x0098_62ec;
    pub const PUSH_MATRIX: u32 = 0x0098_62f8;
    pub const TEX_COORD2F: u32 = 0x0098_62fc;
    pub const TEX_IMAGE_2D: u32 = 0x0098_6334;
    pub const WGL_MAKE_CURRENT: u32 = 0x0098_6344;
    pub const COPY_TEX_SUB_IMAGE_2D: u32 = 0x0098_6354;
    pub const COPY_TEX_IMAGE_2D: u32 = 0x0098_6358;
    pub const FLUSH: u32 = 0x0098_635c;
    pub const DEPTH_MASK: u32 = 0x0098_6360;
    pub const VIEWPORT: u32 = 0x0098_636c;
    pub const DRAW_BUFFER: u32 = 0x0098_6370;
    pub const STENCIL_MASK: u32 = 0x0098_6380;
    pub const WGL_SHARE_LISTS: u32 = 0x0098_6384;
    pub const WGL_CREATE_CONTEXT: u32 = 0x0098_6388;
    pub const READ_BUFFER: u32 = 0x0098_6390;
    pub const GEN_PROGRAMS: u32 = 0x00a3_2a98;
    pub const PROGRAM_STRING: u32 = 0x00a3_2af0;
    pub const BIND_FRAMEBUFFER: u32 = 0x00a3_2bd4;
    pub const GEN_FRAMEBUFFERS: u32 = 0x00a3_2bf0;
    pub const BIND_RENDERBUFFER: u32 = 0x00a3_2bf8;
    pub const FRAMEBUFFER_TEXTURE_2D: u32 = 0x00a3_2c0c;
    pub const WGL_GET_PBUFFER_DC: u32 = 0x00a3_2c40;
    pub const PROGRAM_ENV_4FV: u32 = 0x00a3_2c44;
    pub const MULTI_TEX_COORD2F: u32 = 0x00a3_2c70;
    pub const BIND_PROGRAM: u32 = 0x00a3_2d18;
    pub const WGL_BIND_TEX_IMAGE: u32 = 0x00a3_2d50;
    pub const CHECK_FRAMEBUFFER_STATUS: u32 = 0x00a3_2d88;
    pub const ACTIVE_TEXTURE: u32 = 0x00a3_2da8;
    pub const WGL_MAKE_CONTEXT_CURRENT: u32 = 0x00a3_2db4;
}

pub mod exe {
    pub const SOFT_SHADOWS_AVAILABLE: u32 = 0x0048_4850;
    pub const ATI_SOFT_SHADOWS_AVAILABLE: u32 = 0x0048_48b0;
    /// The misnamed FindSmallestPowerOf2WidthHeight: the extension mask has GL_ARB_fragment_program.
    pub const ARB_FRAGMENT_PROGRAM: u32 = 0x0048_4ca0;
    pub const CREATE_PBUFFER: u32 = 0x0043_72a0;
    /// The glow's blur (its last argument 1 here: program 0x256 and the weights times 0.4).
    pub const BLUR: u32 = 0x0044_8910;
    /// The frame-buffer program modes (fb_setup.rs).
    pub const PROGRAM_MODE: u32 = 0x0044_4670;
    /// The ATI fragment-shader and the NVIDIA versions of the blur and of the program modes (pbuffer paths).
    pub const BLUR_ATI: u32 = 0x0043_ede0;
    pub const PROGRAM_MODE_ATI: u32 = 0x0043_e1c0;
    pub const BLUR_NV: u32 = 0x0043_f6b0;
    /// __iob_func and fwprintf ( "Framebuffer error!\n" on stderr: __iob_func + 0x40).
    pub const IOB_FUNC: u32 = 0x0091_e899;
    pub const FWPRINTF: u32 = 0x0091_c90b;
}

/// The GL enumerants these functions pass.
pub mod en {
    pub const TEXTURE_2D: u32 = 0x0de1;
    pub const TEXTURE_RECTANGLE: u32 = 0x84f5;
    pub const TEXTURE0: u32 = 0x84c0;
    pub const FRAMEBUFFER: u32 = 0x8d40;
    pub const RENDERBUFFER: u32 = 0x8d41;
    pub const COLOR_ATTACHMENT0: u32 = 0x8ce0;
    pub const FRAMEBUFFER_COMPLETE: u32 = 0x8cd5;
    pub const FRAMEBUFFER_BINDING: u32 = 0x8ca6;
    pub const RENDERBUFFER_BINDING: u32 = 0x8ca7;
    pub const FRAGMENT_PROGRAM: u32 = 0x8804;
    pub const PROGRAM_FORMAT_ASCII: u32 = 0x8875;
    pub const PROGRAM_ERROR_POSITION: u32 = 0x864b;
    pub const RGBA8: u32 = 0x8058;
    pub const RGBA: u32 = 0x1908;
    pub const UNSIGNED_BYTE: u32 = 0x1401;
    pub const WRAP_S: u32 = 0x2802;
    pub const WRAP_T: u32 = 0x2803;
    pub const MAG_FILTER: u32 = 0x2800;
    pub const MIN_FILTER: u32 = 0x2801;
    pub const CLAMP: u32 = 0x2900;
    pub const LINEAR: u32 = 0x2601;
    pub const COLOR_BUFFER_BIT: u32 = 0x4000;
    pub const LIGHTING: u32 = 0x0b50;
    pub const DEPTH_TEST: u32 = 0x0b71;
    pub const STENCIL_TEST: u32 = 0x0b90;
    pub const BLEND: u32 = 0x0be2;
    pub const PROJECTION: u32 = 0x1701;
    pub const MODELVIEW: u32 = 0x1700;
    pub const QUADS: u32 = 7;
    pub const FRONT: u32 = 0x0404;
    pub const BACK: u32 = 0x0405;
    /// glPushAttrib(GL_COLOR_BUFFER_BIT | GL_ENABLE_BIT | GL_LIGHTING_BIT).
    pub const ATTRIBS: u32 = 0x6040;
    /// WGL_FRONT_LEFT_ARB: wglBindTexImageARB's buffer.
    pub const WGL_FRONT_LEFT: u32 = 0x2083;
    pub const SRC_ALPHA: u32 = 0x0302;
    pub const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
    pub const ONE: u32 = 1;
    pub const ZERO: u32 = 0;
}

/// GLRender's capability table entries the code indexes: k = 0 GL_BLEND, k = 0xb GL_DEPTH_TEST.
pub const CAP_BLEND: u32 = 3042;
pub const CAP_DEPTH_TEST: u32 = 2929;

/// The targets' size (CreatePBuffer(0x200, 0x200), the FBOs' glTexImage2D, the viewports).
pub const TARGET_SIZE: u32 = 512;
/// The blur's size arguments.
pub const BLUR_SIZE: f32 = 512.0;

pub const PROGRAM_0X256: &str = "";
/// Where the engine keeps it.
pub const PROGRAM_0X256_AT: u32 = 0x0098_ac98;
pub const FRAMEBUFFER_ERROR: &str = "Framebuffer error!\n";
pub const FRAMEBUFFER_ERROR_AT: u32 = 0x0098_9f94;

/// The globals the soft shadow functions read and write (each field names its address).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoftGlobals {
    pub width: i32,
    pub height: i32,
    pub pow2_width: u32,
    pub pow2_height: u32,
    /// : the frame-copy rectangle texture (the glow's too).
    pub frame_copy: u32,
    /// : the frame saved before the shadows.
    pub saved_frame: u32,
    pub small: u32,
    pub blurred: u32,
    pub fbo_small: u32,
    pub fbo_blurred: u32,
    /// : program 0x256.
    pub program: u32,
    pub pbuffer_a: u32,
    pub dc_a: u32,
    pub context_a: u32,
    pub pbuffer_b: u32,
    pub dc_b: u32,
    pub context_b: u32,
    pub main_context: u32,
    pub main_dc: u32,
    /// : the option (render_options.rs).
    pub soft_shadows: u32,
    /// : static 1, never written.
    pub allowed: u8,
}

/// What the soft shadow code calls out of itself.
pub trait SoftHost {
    fn call(&mut self, f: u32, args: &[u32]) -> u32;
    /// glGenTextures / glGenFramebuffers / glGenProgramsARB (1, &global): the name written there.
    fn generate(&mut self, f: u32, global: u32) -> u32;
    /// glGetIntegerv(pname, &local): the value written.
    fn get_integer(&mut self, pname: u32) -> u32;
    /// A call with a text: glProgramStringARB (target, format, length) and __fwprintf (the stream).
    fn text(&mut self, f: u32, args: &[u32], text: &str);
}

/// The calls, typed.
struct Gl<'a, H: SoftHost + ?Sized>(&'a mut H);

fn double(v: f64) -> [u32; 2] {
    let b = v.to_bits();
    [b as u32, (b >> 32) as u32]
}

impl<H: SoftHost + ?Sized> Gl<'_, H> {
    fn c(&mut self, f: u32, args: &[u32]) -> u32 {
        self.0.call(f, args)
    }
    fn enable(&mut self, cap: u32) {
        self.c(gl::ENABLE, &[cap]);
    }
    fn disable(&mut self, cap: u32) {
        self.c(gl::DISABLE, &[cap]);
    }
    fn bind(&mut self, target: u32, name: u32) {
        self.c(gl::BIND_TEXTURE, &[target, name]);
    }
    fn active(&mut self, unit: u32) {
        self.c(gl::ACTIVE_TEXTURE, &[unit]);
    }
    fn copy_sub(&mut self, target: u32, width: u32, height: u32) {
        self.c(gl::COPY_TEX_SUB_IMAGE_2D, &[target, 0, 0, 0, 0, 0, width, height]);
    }
    fn copy_image(&mut self, target: u32, width: u32, height: u32) {
        self.c(gl::COPY_TEX_IMAGE_2D, &[target, 0, en::RGBA8, 0, 0, width, height, 0]);
    }
    fn param(&mut self, target: u32, name: u32, value: u32) {
        self.c(gl::TEX_PARAMETERI, &[target, name, value]);
    }
    /// The four GL_CLAMP / GL_LINEAR parameters in the order of the call site: (wrap S, wrap T, mag, min).
    fn clamp_linear(&mut self, target: u32) {
        self.param(target, en::WRAP_S, en::CLAMP);
        self.param(target, en::WRAP_T, en::CLAMP);
        self.param(target, en::MAG_FILTER, en::LINEAR);
        self.param(target, en::MIN_FILTER, en::LINEAR);
    }
    fn clear_colour_zero(&mut self) {
        self.c(gl::CLEAR_COLOR, &[0; 4]);
    }
    fn clear(&mut self) {
        self.c(gl::CLEAR, &[en::COLOR_BUFFER_BIT]);
    }
    fn flush(&mut self) {
        self.c(gl::FLUSH, &[]);
    }
    fn matrix(&mut self, mode: u32) {
        self.c(gl::MATRIX_MODE, &[mode]);
    }
    fn push_matrix(&mut self) {
        self.c(gl::PUSH_MATRIX, &[]);
    }
    fn pop_matrix(&mut self) {
        self.c(gl::POP_MATRIX, &[]);
    }
    fn identity(&mut self) {
        self.c(gl::LOAD_IDENTITY, &[]);
    }
    /// glOrtho(0, width, 0, height, -1, 1) with the screen's size as doubles (fild).
    fn ortho_screen(&mut self, g: &SoftGlobals) {
        let mut a = Vec::with_capacity(12);
        for v in [0.0, f64::from(g.width), 0.0, f64::from(g.height), -1.0, 1.0] {
            a.extend(double(v));
        }
        self.c(gl::ORTHO, &a);
    }
    /// The projection pushed, cleared and set to the screen's ortho; the model-view pushed and cleared.
    fn push_ortho(&mut self, g: &SoftGlobals) {
        self.matrix(en::PROJECTION);
        self.push_matrix();
        self.identity();
        self.ortho_screen(g);
        self.matrix(en::MODELVIEW);
        self.push_matrix();
        self.identity();
    }
    fn pop_both(&mut self) {
        self.matrix(en::PROJECTION);
        self.pop_matrix();
        self.matrix(en::MODELVIEW);
        self.pop_matrix();
    }
    fn viewport(&mut self, width: u32, height: u32) {
        self.c(gl::VIEWPORT, &[0, 0, width, height]);
    }
    fn depth_mask(&mut self, on: u32) {
        self.c(gl::DEPTH_MASK, &[on]);
    }
    fn blend(&mut self, src: u32, dst: u32) {
        self.c(gl::BLEND_FUNC, &[src, dst]);
    }
    /// glBegin(GL_QUADS), four vertices i = 0..3 at (0, h), (0, 0), (w, 0), (w, h) with the texture coordinates
    /// at the same corners of (s, t), each after glColor4f(1, 1, 1, 1), and glEnd.
    fn quad(&mut self, (s, t): (f32, f32), (w, h): (f32, f32)) {
        self.c(gl::BEGIN, &[en::QUADS]);
        for i in 0..4 {
            self.c(gl::COLOR4F, &[1f32.to_bits(); 4]);
            let tt = if i == 0 || i == 3 { t } else { 0.0 };
            let ss = if i == 0 || i == 1 { 0.0 } else { s };
            self.c(gl::TEX_COORD2F, &[ss.to_bits(), tt.to_bits()]);
            let y = if i == 0 || i == 3 { h } else { 0.0 };
            let x = if i == 0 || i == 1 { 0.0 } else { w };
            self.c(gl::VERTEX3F, &[x.to_bits(), y.to_bits(), 0f32.to_bits()]);
        }
        self.c(gl::END, &[]);
    }
    fn bind_framebuffer(&mut self, name: u32) {
        self.c(gl::BIND_FRAMEBUFFER, &[en::FRAMEBUFFER, name]);
    }
    fn make_current(&mut self, dc: u32, context: u32) {
        self.c(gl::WGL_MAKE_CURRENT, &[dc, context]);
    }
    fn make_context_current(&mut self, dc: u32, context: u32) {
        self.c(gl::WGL_MAKE_CONTEXT_CURRENT, &[dc, dc, context]);
    }
    fn draw_buffer(&mut self, buffer: u32) {
        self.c(gl::DRAW_BUFFER, &[buffer]);
    }
    /// The tail every composite shares: the depth test back on, the stencil test off, depth writes on, the stencil
    /// mask 0xff.
    fn restore(&mut self) {
        self.enable(CAP_DEPTH_TEST);
        self.disable(en::STENCIL_TEST);
        self.depth_mask(1);
        self.c(gl::STENCIL_MASK, &[0xff]);
    }
}

/// The screen's size as the fild / fstp of the vertex code gives it.
fn screen(g: &SoftGlobals) -> (f32, f32) {
    (g.width as f32, g.height as f32)
}

/// : the population count, SWAR, `& 0x3f`.
pub fn soft_shadow_step_01(x: u32) -> u32 {
    let x = x.wrapping_sub((x >> 1) & 0x5555_5555);
    let x = ((x >> 2) & 0x3333_3333).wrapping_add(x & 0x3333_3333);
    let x = (x >> 4).wrapping_add(x) & 0x0f0f_0f0f;
    let x = (x >> 8).wrapping_add(x);
    let x = (x >> 16).wrapping_add(x);
    x & 0x3f
}

/// : the bits below the highest smeared down, shifted right once and counted: floor(log2(x)) for x > 0
/// 0 for 0.
pub fn soft_shadow_step_02(x: u32) -> u32 {
    let mut x = x;
    x |= x >> 1;
    x |= x >> 2;
    x |= x >> 4;
    x |= x >> 8;
    x |= x >> 16;
    soft_shadow_step_01(x >> 1)
}

/// (the width, the height, two out pointers): `1 << ( + 1)` each, the shift count masked
/// to five bits as `shl` does: the power of two above the highest bit (512 gives 1024, 0 gives 2, 2^31 and above give 1).
pub fn soft_shadow_step_03(width: u32, height: u32) -> (u32, u32) {
    let size = |v: u32| 1u32 << (soft_shadow_step_02(v).wrapping_add(1) & 31);
    (size(width), size(height))
}

/// Scene::virtual method's gate: the option, the NV2x-level shaders
/// (AurNV2xLevelShadersAvailable's al), AurSoftShadowsAvailable (always 0, the module's notes) or
/// AurATISoftShadowsAvailable, the byte. The calls short-circuit as the engine makes them.
pub fn drawn(option: u32, nv2x: impl FnOnce() -> bool, soft: impl FnOnce() -> bool, ati: impl FnOnce() -> bool, allowed: u8) -> bool {
    option != 0 && nv2x() && (soft() || ati()) && allowed != 0
}

pub fn ati_available(allow: u32, mask: u32) -> bool {
    const BITS: u32 = 0x10_0000 | 0x4_0000;
    allow != 0 && mask & BITS == BITS
}

/// GLRender::InitializeImageSpaceSoftShadows.
pub fn initialize(h: &mut impl SoftHost, g: &mut SoftGlobals) {
    if h.call(exe::SOFT_SHADOWS_AVAILABLE, &[]) != 0 && g.allowed != 0 && g.soft_shadows != 0 {
        // The NVIDIA half (dead: AurSoftShadowsAvailable answers 0).
        let mut q = Gl(&mut *h);
        let (w, hh) = (g.width as u32, g.height as u32);
        if g.frame_copy == 0 {
            g.frame_copy = q.0.generate(gl::GEN_TEXTURES, 0x00a1_dd44);
            q.bind(en::TEXTURE_RECTANGLE, g.frame_copy);
            q.copy_image(en::TEXTURE_RECTANGLE, w, hh);
            q.bind(en::TEXTURE_RECTANGLE, 0);
        }
        g.saved_frame = q.0.generate(gl::GEN_TEXTURES, 0x00a1_ddd0);
        q.bind(en::TEXTURE_RECTANGLE, g.saved_frame);
        q.copy_image(en::TEXTURE_RECTANGLE, w, hh);
        q.clamp_linear_rect();
        g.pbuffer_a = q.c(exe::CREATE_PBUFFER, &[TARGET_SIZE, TARGET_SIZE]);
        g.dc_a = q.c(gl::WGL_GET_PBUFFER_DC, &[g.pbuffer_a]);
        g.context_a = q.c(gl::WGL_CREATE_CONTEXT, &[g.dc_a]);
        q.c(gl::WGL_SHARE_LISTS, &[g.main_context, g.context_a]);
        q.make_current(g.dc_a, g.context_a);
        g.small = q.0.generate(gl::GEN_TEXTURES, 0x00a1_ddcc);
        q.bind(en::TEXTURE_2D, g.small);
        q.clamp_linear(en::TEXTURE_2D);
        g.pbuffer_b = q.c(exe::CREATE_PBUFFER, &[TARGET_SIZE, TARGET_SIZE]);
        g.dc_b = q.c(gl::WGL_GET_PBUFFER_DC, &[g.pbuffer_b]);
        g.context_b = q.c(gl::WGL_CREATE_CONTEXT, &[g.dc_b]);
        q.c(gl::WGL_SHARE_LISTS, &[g.main_context, g.context_b]);
        q.make_current(g.dc_b, g.context_b);
        g.blurred = q.0.generate(gl::GEN_TEXTURES, 0x00a1_dde0);
        q.bind(en::TEXTURE_2D, g.blurred);
        q.clamp_linear(en::TEXTURE_2D);
        q.make_current(g.main_dc, g.main_context);
        return;
    }
    if h.call(exe::ATI_SOFT_SHADOWS_AVAILABLE, &[]) == 0 || g.allowed == 0 || g.soft_shadows == 0 {
        return;
    }
    if h.call(exe::ARB_FRAGMENT_PROGRAM, &[]) & 0xff != 0 {
        soft_shadow_step_08(h, g);
        return;
    }
    // The ATI half without ARB_fragment_program: pbuffers sharing the window's context, power-of-two textures.
    (g.pow2_width, g.pow2_height) = soft_shadow_step_03(g.width as u32, g.height as u32);
    let mut q = Gl(&mut *h);
    if g.frame_copy == 0 {
        g.frame_copy = q.0.generate(gl::GEN_TEXTURES, 0x00a1_dd44);
        q.bind(en::TEXTURE_2D, g.frame_copy);
        q.clamp_linear(en::TEXTURE_2D);
        q.copy_image(en::TEXTURE_2D, g.pow2_width, g.pow2_height);
        q.bind(en::TEXTURE_2D, 0);
    }
    g.saved_frame = q.0.generate(gl::GEN_TEXTURES, 0x00a1_ddd0);
    q.bind(en::TEXTURE_2D, g.saved_frame);
    q.copy_image(en::TEXTURE_2D, g.pow2_width, g.pow2_height);
    q.clamp_linear(en::TEXTURE_2D);
    g.pbuffer_a = q.c(exe::CREATE_PBUFFER, &[TARGET_SIZE, TARGET_SIZE]);
    g.dc_a = q.c(gl::WGL_GET_PBUFFER_DC, &[g.pbuffer_a]);
    g.context_a = g.main_context;
    q.make_context_current(g.dc_a, g.context_a);
    g.small = q.0.generate(gl::GEN_TEXTURES, 0x00a1_ddcc);
    q.bind(en::TEXTURE_2D, g.small);
    q.clamp_linear(en::TEXTURE_2D);
    q.make_context_current(g.main_dc, g.main_context);
    g.pbuffer_b = q.c(exe::CREATE_PBUFFER, &[TARGET_SIZE, TARGET_SIZE]);
    g.dc_b = q.c(gl::WGL_GET_PBUFFER_DC, &[g.pbuffer_b]);
    g.context_b = g.main_context;
    q.make_context_current(g.dc_b, g.context_b);
    g.blurred = q.0.generate(gl::GEN_TEXTURES, 0x00a1_dde0);
    q.bind(en::TEXTURE_2D, g.blurred);
    q.clamp_linear(en::TEXTURE_2D);
    q.make_context_current(g.main_dc, g.main_context);
}

impl<H: SoftHost + ?Sized> Gl<'_, H> {
    /// The saved frame's parameters on the rectangle target.
    fn clamp_linear_rect(&mut self) {
        self.clamp_linear(en::TEXTURE_RECTANGLE);
    }
}

/// (the reference card's set-up): the two rectangle textures when they don't exist yet, the two
/// 512 x 512 FBOs with their RGBA8 textures (the bindings asked first and put back), program 0x256.
pub fn soft_shadow_step_08(h: &mut impl SoftHost, g: &mut SoftGlobals) {
    let mut q = Gl(&mut *h);
    let (w, hh) = (g.width as u32, g.height as u32);
    if g.frame_copy == 0 {
        g.frame_copy = q.0.generate(gl::GEN_TEXTURES, 0x00a1_dd44);
        q.bind(en::TEXTURE_RECTANGLE, g.frame_copy);
        q.copy_image(en::TEXTURE_RECTANGLE, w, hh);
        q.bind(en::TEXTURE_RECTANGLE, 0);
    }
    if g.saved_frame == 0 {
        g.saved_frame = q.0.generate(gl::GEN_TEXTURES, 0x00a1_ddd0);
        q.bind(en::TEXTURE_RECTANGLE, g.saved_frame);
        q.copy_image(en::TEXTURE_RECTANGLE, w, hh);
        q.clamp_linear_rect();
        q.bind(en::TEXTURE_RECTANGLE, 0);
    }
    let framebuffer = q.0.get_integer(en::FRAMEBUFFER_BINDING);
    let renderbuffer = q.0.get_integer(en::RENDERBUFFER_BINDING);
    for (fbo_at, texture_at, second) in [(0x00a1_dde4u32, 0x00a1_ddccu32, false), (0x00a1_dde8, 0x00a1_dde0, true)] {
        let fbo = q.0.generate(gl::GEN_FRAMEBUFFERS, fbo_at);
        q.bind_framebuffer(fbo);
        let texture = q.0.generate(gl::GEN_TEXTURES, texture_at);
        if second {
            (g.fbo_blurred, g.blurred) = (fbo, texture);
        } else {
            (g.fbo_small, g.small) = (fbo, texture);
        }
        q.bind(en::TEXTURE_2D, texture);
        q.clamp_linear(en::TEXTURE_2D);
        q.c(gl::TEX_IMAGE_2D, &[en::TEXTURE_2D, 0, en::RGBA8, TARGET_SIZE, TARGET_SIZE, 0, en::RGBA, en::UNSIGNED_BYTE, 0]);
        q.c(gl::FRAMEBUFFER_TEXTURE_2D, &[en::FRAMEBUFFER, en::COLOR_ATTACHMENT0, en::TEXTURE_2D, texture, 0]);
        q.c(gl::READ_BUFFER, &[en::COLOR_ATTACHMENT0]);
        q.draw_buffer(en::COLOR_ATTACHMENT0);
        if q.c(gl::CHECK_FRAMEBUFFER_STATUS, &[en::FRAMEBUFFER]) != en::FRAMEBUFFER_COMPLETE {
            let iob = q.c(exe::IOB_FUNC, &[]);
            q.0.text(exe::FWPRINTF, &[iob.wrapping_add(0x40), FRAMEBUFFER_ERROR_AT], FRAMEBUFFER_ERROR);
        }
        q.bind(en::TEXTURE_2D, 0);
        if !second {
            q.bind_framebuffer(0);
        }
    }
    q.c(gl::BIND_RENDERBUFFER, &[en::RENDERBUFFER, renderbuffer]);
    q.bind_framebuffer(framebuffer);
    q.enable(en::FRAGMENT_PROGRAM);
    g.program = q.0.generate(gl::GEN_PROGRAMS, 0x00a1_de4c);
    q.c(gl::BIND_PROGRAM, &[en::FRAGMENT_PROGRAM, g.program]);
    q.0.text(gl::PROGRAM_STRING, &[en::FRAGMENT_PROGRAM, en::PROGRAM_FORMAT_ASCII, PROGRAM_0X256.len() as u32, PROGRAM_0X256_AT], PROGRAM_0X256);
    q.0.get_integer(en::PROGRAM_ERROR_POSITION);
    q.disable(en::FRAGMENT_PROGRAM);
}

/// (the reference card, before the volumes): the frame into the saved rectangle texture, the colour
/// buffer cleared to (0, 0, 0, 0).
pub fn soft_shadow_step_09(h: &mut impl SoftHost, g: &SoftGlobals) {
    let mut q = Gl(&mut *h);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.saved_frame);
    q.copy_sub(en::TEXTURE_RECTANGLE, g.width as u32, g.height as u32);
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.disable(en::TEXTURE_RECTANGLE);
    q.clear_colour_zero();
    q.clear();
}

/// : with ARB_fragment_program, else the same into the power-of-two 2D texture (and a flush).
pub fn soft_shadow_step_04(h: &mut impl SoftHost, g: &SoftGlobals) {
    if h.call(exe::ARB_FRAGMENT_PROGRAM, &[]) & 0xff != 0 {
        soft_shadow_step_09(h, g);
        return;
    }
    let mut q = Gl(&mut *h);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.saved_frame);
    q.copy_sub(en::TEXTURE_2D, g.pow2_width, g.pow2_height);
    q.disable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, 0);
    q.flush();
    q.clear_colour_zero();
    q.clear();
}

/// : with AurATISoftShadowsAvailable, else the
/// NVIDIA rectangle copy (unreachable: the module's notes).
pub fn soft_shadow_step_05(h: &mut impl SoftHost, g: &SoftGlobals) {
    if h.call(exe::ATI_SOFT_SHADOWS_AVAILABLE, &[]) != 0 {
        soft_shadow_step_04(h, g);
        return;
    }
    let mut q = Gl(&mut *h);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.saved_frame);
    q.copy_sub(en::TEXTURE_RECTANGLE, g.width as u32, g.height as u32);
    q.disable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.flush();
    q.clear_colour_zero();
    q.clear();
}

/// : with AurATISoftShadowsAvailable, else the NVIDIA
/// version (unreachable): the shadow image into the second pbuffer, the frame back, the NVIDIA blur
/// into the first, composited.
pub fn soft_shadow_step_07(h: &mut impl SoftHost, g: &SoftGlobals) {
    if h.call(exe::ATI_SOFT_SHADOWS_AVAILABLE, &[]) != 0 {
        soft_shadow_step_06(h, g);
        return;
    }
    let mut q = Gl(&mut *h);
    let (w, hh) = screen(g);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.frame_copy);
    q.copy_sub(en::TEXTURE_RECTANGLE, g.width as u32, g.height as u32);
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.disable(en::TEXTURE_RECTANGLE);
    q.flush();
    q.make_current(g.dc_b, g.context_b);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.frame_copy);
    q.disable(en::LIGHTING);
    q.disable(en::DEPTH_TEST);
    q.disable(en::STENCIL_TEST);
    q.push_ortho(g);
    q.viewport(TARGET_SIZE, TARGET_SIZE);
    q.clear_colour_zero();
    q.clear();
    q.quad((w, hh), (w, hh));
    q.pop_both();
    q.make_current(g.main_dc, g.main_context);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.saved_frame);
    q.disable(en::LIGHTING);
    q.enable(CAP_BLEND);
    q.blend(en::ONE, en::ZERO);
    q.disable(en::STENCIL_TEST);
    q.push_ortho(g);
    q.viewport(g.width as u32, g.height as u32);
    q.disable(en::DEPTH_TEST);
    q.depth_mask(0);
    q.quad((w, hh), (w, hh));
    q.enable(en::DEPTH_TEST);
    q.depth_mask(1);
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.disable(en::TEXTURE_RECTANGLE);
    q.depth_mask(0);
    q.c(gl::PUSH_ATTRIB, &[en::ATTRIBS]);
    q.make_current(g.dc_a, g.context_a);
    q.matrix(en::PROJECTION);
    q.identity();
    q.ortho_screen(g);
    q.viewport(TARGET_SIZE, TARGET_SIZE);
    q.matrix(en::MODELVIEW);
    q.identity();
    q.enable(en::BLEND);
    q.clear_colour_zero();
    q.clear();
    let s = BLUR_SIZE.to_bits();
    q.c(exe::BLUR_NV, &[g.pbuffer_a, g.context_a, s, s, g.pbuffer_b, g.blurred, s, 1]);
    q.make_current(g.main_dc, g.main_context);
    q.enable(en::BLEND);
    q.blend(en::SRC_ALPHA, en::ONE_MINUS_SRC_ALPHA);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.small);
    q.c(gl::WGL_BIND_TEX_IMAGE, &[g.pbuffer_a, en::WGL_FRONT_LEFT]);
    q.quad((1.0, 1.0), (w, hh));
    q.bind(en::TEXTURE_2D, 0);
    q.disable(en::TEXTURE_2D);
    q.c(gl::POP_ATTRIB, &[]);
    q.pop_both();
    q.restore();
}

/// : with ARB_fragment_program, else the ATI pbuffer version: the shadow image into the
/// power-of-two texture and the first pbuffer, the frame back, the ATI blur into the second, composited.
pub fn soft_shadow_step_06(h: &mut impl SoftHost, g: &SoftGlobals) {
    if h.call(exe::ARB_FRAGMENT_PROGRAM, &[]) & 0xff != 0 {
        soft_shadow_step_10(h, g);
        return;
    }
    let mut q = Gl(&mut *h);
    let (w, hh) = screen(g);
    q.disable(CAP_DEPTH_TEST);
    q.enable(CAP_BLEND);
    q.disable(en::STENCIL_TEST);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.frame_copy);
    q.copy_sub(en::TEXTURE_2D, g.pow2_width, g.pow2_height);
    q.bind(en::TEXTURE_2D, 0);
    q.disable(en::TEXTURE_2D);
    q.flush();
    q.clear();
    q.make_context_current(g.dc_a, g.context_a);
    q.draw_buffer(en::FRONT);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.frame_copy);
    q.disable(en::LIGHTING);
    q.push_ortho(g);
    q.disable(en::DEPTH_TEST);
    q.depth_mask(0);
    q.viewport(TARGET_SIZE, TARGET_SIZE);
    // fild W, fild qword (the power of two as an unsigned 64-bit), fdivp, fstp dword (53-bit x87, then float).
    let fw = (f64::from(g.width) / g.pow2_width as f64) as f32;
    let fh = (f64::from(g.height) / g.pow2_height as f64) as f32;
    q.quad((fw, fh), (w, hh));
    q.pop_both();
    q.make_context_current(g.main_dc, g.main_context);
    q.draw_buffer(en::BACK);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.saved_frame);
    q.disable(en::LIGHTING);
    q.push_ortho(g);
    q.viewport(g.width as u32, g.height as u32);
    q.disable(en::DEPTH_TEST);
    q.depth_mask(0);
    q.quad((fw, fh), (w, hh));
    q.pop_both();
    q.c(gl::PUSH_ATTRIB, &[en::ATTRIBS]);
    q.make_context_current(g.dc_b, g.context_b);
    q.draw_buffer(en::FRONT);
    q.push_ortho(g);
    q.viewport(TARGET_SIZE, TARGET_SIZE);
    q.enable(en::BLEND);
    q.blend(en::ONE, en::ZERO);
    let s = BLUR_SIZE.to_bits();
    q.c(exe::BLUR_ATI, &[g.pbuffer_b, g.context_b, s, s, g.pbuffer_a, g.small, s, 1]);
    q.c(exe::PROGRAM_MODE_ATI, &[2, 0, 0, 0, 0]);
    q.pop_both();
    q.flush();
    q.make_context_current(g.main_dc, g.main_context);
    q.draw_buffer(en::BACK);
    q.enable(en::BLEND);
    q.blend(en::SRC_ALPHA, en::ONE_MINUS_SRC_ALPHA);
    q.push_ortho(g);
    q.viewport(g.width as u32, g.height as u32);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.blurred);
    q.c(gl::WGL_BIND_TEX_IMAGE, &[g.pbuffer_b, en::WGL_FRONT_LEFT]);
    q.quad((1.0, 1.0), (w, hh));
    q.bind(en::TEXTURE_2D, 0);
    q.disable(en::TEXTURE_2D);
    q.c(gl::POP_ATTRIB, &[]);
    q.pop_both();
    q.restore();
}

/// (the reference card, after the disc): the shadow image into the frame-copy rectangle texture and drawn
/// into the first 512 x 512 FBO; the saved frame drawn back over the screen; the blur into the
/// second FBO and (every program and texture target off); the blur stretched over the screen with
/// SRC_ALPHA, ONE_MINUS_SRC_ALPHA; the state put back and the fragment programs off.
pub fn soft_shadow_step_10(h: &mut impl SoftHost, g: &SoftGlobals) {
    let mut q = Gl(&mut *h);
    let (w, hh) = screen(g);
    q.disable(CAP_DEPTH_TEST);
    q.enable(CAP_BLEND);
    q.disable(en::STENCIL_TEST);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.frame_copy);
    q.copy_sub(en::TEXTURE_RECTANGLE, g.width as u32, g.height as u32);
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.disable(en::TEXTURE_RECTANGLE);
    q.bind_framebuffer(g.fbo_small);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.frame_copy);
    q.disable(en::LIGHTING);
    q.push_ortho(g);
    q.disable(en::DEPTH_TEST);
    q.depth_mask(0);
    q.viewport(TARGET_SIZE, TARGET_SIZE);
    q.quad((w, hh), (w, hh));
    q.pop_both();
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.disable(en::TEXTURE_RECTANGLE);
    q.bind_framebuffer(0);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_RECTANGLE);
    q.bind(en::TEXTURE_RECTANGLE, g.saved_frame);
    q.disable(en::LIGHTING);
    q.push_ortho(g);
    q.viewport(g.width as u32, g.height as u32);
    q.disable(en::DEPTH_TEST);
    q.depth_mask(0);
    q.quad((w, hh), (w, hh));
    q.pop_both();
    q.bind(en::TEXTURE_RECTANGLE, 0);
    q.disable(en::TEXTURE_RECTANGLE);
    q.c(gl::PUSH_ATTRIB, &[en::ATTRIBS]);
    q.bind_framebuffer(g.fbo_blurred);
    q.push_ortho(g);
    q.viewport(TARGET_SIZE, TARGET_SIZE);
    q.enable(en::BLEND);
    q.blend(en::ONE, en::ZERO);
    let s = BLUR_SIZE.to_bits();
    q.c(exe::BLUR, &[g.dc_b, g.context_b, s, s, g.pbuffer_a, g.small, s, 1]);
    q.c(exe::PROGRAM_MODE, &[2, 0, 0, 0, 0]);
    q.pop_both();
    q.bind_framebuffer(0);
    q.enable(en::BLEND);
    q.blend(en::SRC_ALPHA, en::ONE_MINUS_SRC_ALPHA);
    q.push_ortho(g);
    q.viewport(g.width as u32, g.height as u32);
    q.active(en::TEXTURE0);
    q.enable(en::TEXTURE_2D);
    q.bind(en::TEXTURE_2D, g.blurred);
    q.quad((1.0, 1.0), (w, hh));
    q.bind(en::TEXTURE_2D, 0);
    q.disable(en::TEXTURE_2D);
    q.c(gl::POP_ATTRIB, &[]);
    q.pop_both();
    q.restore();
    q.disable(en::FRAGMENT_PROGRAM);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every call as (function, arguments), the names counting up.
    #[derive(Default)]
    struct Log {
        calls: Vec<(u32, Vec<u32>)>,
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
            7
        }
        fn text(&mut self, f: u32, args: &[u32], _: &str) {
            self.calls.push((f, args.to_vec()));
        }
    }

    #[test]
    fn the_size_choice_is_the_power_of_two_above_the_highest_bit() {
        for (v, want) in [(0u32, 2u32), (1, 2), (2, 4), (3, 4), (511, 512), (512, 1024), (513, 1024), (720, 1024), (1280, 2048), (1920, 2048), (1 << 30, 1 << 31)] {
            assert_eq!(soft_shadow_step_03(v, v), (want, want), "{v}");
        }
        // 2^31 and above: the count is 32, which shl masks to 0.
        assert_eq!(soft_shadow_step_03(1 << 31, u32::MAX), (1, 1));
        assert_eq!(soft_shadow_step_03(800, 600), (1024, 1024));
        for v in [0u32, 1, 0x5555_5555, 0xffff_ffff, 0x8000_0001, 12345] {
            assert_eq!(soft_shadow_step_01(v), v.count_ones() & 0x3f, "{v:#x}");
        }
        assert_eq!(soft_shadow_step_02(0), 0);
        assert_eq!(soft_shadow_step_02(1023), 9);
    }

    /// virtual method's gate in its order: the option first (nothing asked without it), the NV2x answer, then the two
    /// probes (the ATI one only when the NVIDIA one says no), the byte last.
    #[test]
    fn the_gate_asks_in_order() {
        let asked = std::cell::RefCell::new(Vec::new());
        let ask = |name: &'static str, v: bool| {
            let asked = &asked;
            move || {
                asked.borrow_mut().push(name);
                v
            }
        };
        assert!(!drawn(0, ask("nv2x", true), ask("soft", true), ask("ati", true), 1));
        assert!(asked.borrow().is_empty());
        assert!(drawn(1, ask("nv2x", true), ask("soft", false), ask("ati", true), 1));
        assert_eq!(*asked.borrow(), ["nv2x", "soft", "ati"]);
        asked.borrow_mut().clear();
        assert!(!drawn(1, ask("nv2x", true), ask("soft", false), ask("ati", true), 0));
        assert!(!drawn(1, ask("nv2x", false), ask("soft", true), ask("ati", true), 1));
        // The reference card: AllowSoftShadows static 1 and the mask 0x7e7ec177 (livebatch NV1).
        assert!(ati_available(1, 0x7e7e_c177));
        assert!(!ati_available(0, 0x7e7e_c177));
        assert!(!ati_available(1, 0x7e7e_c177 & !0x4_0000));
    }

    /// The reference card's set-up: two 512 x 512 RGBA8 FBO textures, GL_CLAMP and GL_LINEAR, program 0x256's text,
    /// the bindings asked first and put back (the renderbuffer before the framebuffer).
    #[test]
    fn the_reference_set_up_makes_two_512_targets_and_the_program() {
        let mut log = Log { answers: [(gl::CHECK_FRAMEBUFFER_STATUS, en::FRAMEBUFFER_COMPLETE), (exe::ATI_SOFT_SHADOWS_AVAILABLE, 1), (exe::ARB_FRAGMENT_PROGRAM, 0xffff_ff01)].into(), ..Log::default() };
        let mut g = SoftGlobals { width: 1280, height: 720, soft_shadows: 1, allowed: 1, ..SoftGlobals::default() };
        initialize(&mut log, &mut g);
        let images: Vec<_> = log.calls.iter().filter(|c| c.0 == gl::TEX_IMAGE_2D).collect();
        assert_eq!(images.len(), 2);
        assert!(images.iter().all(|c| c.1[2..5] == [en::RGBA8, 512, 512]));
        assert_eq!((g.frame_copy, g.saved_frame, g.fbo_small, g.small, g.fbo_blurred, g.blurred, g.program), (1, 2, 3, 4, 5, 6, 7));
        let tail: Vec<u32> = log.calls.iter().rev().take(6).map(|c| c.0).collect();
        assert_eq!(tail, [gl::DISABLE, gl::GET_INTEGERV, gl::PROGRAM_STRING, gl::BIND_PROGRAM, gl::GEN_PROGRAMS, gl::ENABLE]);
        assert!(log.calls.iter().any(|c| c.0 == gl::BIND_RENDERBUFFER && c.1 == [en::RENDERBUFFER, 7]));
        assert!(!log.calls.iter().any(|c| c.0 == exe::FWPRINTF));
        // Off: nothing but the two probes.
        let mut log = Log::default();
        let mut g = SoftGlobals { width: 1280, height: 720, soft_shadows: 0, allowed: 1, ..SoftGlobals::default() };
        initialize(&mut log, &mut g);
        assert_eq!(log.calls.iter().map(|c| c.0).collect::<Vec<_>>(), [exe::SOFT_SHADOWS_AVAILABLE, exe::ATI_SOFT_SHADOWS_AVAILABLE]);
    }

    #[test]
    fn the_reference_frame_saves_clears_blurs_and_composites() {
        let answers: std::collections::HashMap<u32, u32> = [(exe::ATI_SOFT_SHADOWS_AVAILABLE, 1), (exe::ARB_FRAGMENT_PROGRAM, 1)].into();
        let g = SoftGlobals { width: 1280, height: 720, saved_frame: 0x22, frame_copy: 0x11, small: 0x33, blurred: 0x44, fbo_small: 5, fbo_blurred: 6, ..SoftGlobals::default() };
        let mut log = Log { answers: answers.clone(), ..Log::default() };
        soft_shadow_step_05(&mut log, &g);
        let calls: Vec<u32> = log.calls.iter().map(|c| c.0).collect();
        assert_eq!(calls[..2], [exe::ATI_SOFT_SHADOWS_AVAILABLE, exe::ARB_FRAGMENT_PROGRAM]);
        assert_eq!(log.calls[2..], [
            (gl::ENABLE, vec![en::TEXTURE_RECTANGLE]),
            (gl::BIND_TEXTURE, vec![en::TEXTURE_RECTANGLE, 0x22]),
            (gl::COPY_TEX_SUB_IMAGE_2D, vec![en::TEXTURE_RECTANGLE, 0, 0, 0, 0, 0, 1280, 720]),
            (gl::BIND_TEXTURE, vec![en::TEXTURE_RECTANGLE, 0]),
            (gl::DISABLE, vec![en::TEXTURE_RECTANGLE]),
            (gl::CLEAR_COLOR, vec![0; 4]),
            (gl::CLEAR, vec![en::COLOR_BUFFER_BIT]),
        ]);
        let mut log = Log { answers, ..Log::default() };
        soft_shadow_step_07(&mut log, &g);
        let blur = log.calls.iter().position(|c| c.0 == exe::BLUR).expect("the blur");
        assert_eq!(log.calls[blur].1, [0, 0, 0x4400_0000, 0x4400_0000, 0, 0x33, 0x4400_0000, 1]);
        assert_eq!(log.calls[blur + 1], (exe::PROGRAM_MODE, vec![2, 0, 0, 0, 0]));
        assert_eq!(log.calls[blur - 1], (gl::BLEND_FUNC, vec![en::ONE, en::ZERO]));
        assert!(log.calls[blur..].iter().any(|c| *c == (gl::BLEND_FUNC, vec![en::SRC_ALPHA, en::ONE_MINUS_SRC_ALPHA])));
        assert_eq!(log.calls.last(), Some(&(gl::DISABLE, vec![en::FRAGMENT_PROGRAM])));
        // Three quads: into the 512 FBO, the frame back, the composite.
        assert_eq!(log.calls.iter().filter(|c| c.0 == gl::BEGIN).count(), 3);
        // The pixel-space quads read the rectangle textures over the screen: (1280, 0) at the third corner.
        let tex: Vec<&Vec<u32>> = log.calls.iter().filter(|c| c.0 == gl::TEX_COORD2F).map(|c| &c.1).collect();
        assert_eq!(*tex[2], [1280f32.to_bits(), 0]);
        assert_eq!(*tex[11], [1f32.to_bits(), 1f32.to_bits()]);
    }

    /// The pbuffer path's texture coordinates: W / P and H / P rounded through a double, as the x87 at 53 bits and its
    /// fstp give them.
    #[test]
    fn the_pbuffer_path_scales_by_the_power_of_two() {
        let g = SoftGlobals { width: 800, height: 600, pow2_width: 1024, pow2_height: 1024, ..SoftGlobals::default() };
        let mut log = Log { answers: [(exe::ATI_SOFT_SHADOWS_AVAILABLE, 1)].into(), ..Log::default() };
        soft_shadow_step_07(&mut log, &g);
        let tex: Vec<&Vec<u32>> = log.calls.iter().filter(|c| c.0 == gl::TEX_COORD2F).map(|c| &c.1).collect();
        assert_eq!(*tex[0], [0, 0.5859375f32.to_bits()]);
        assert_eq!(*tex[2], [0.78125f32.to_bits(), 0]);
        assert!(log.calls.iter().any(|c| c.0 == exe::BLUR_ATI));
    }
}
