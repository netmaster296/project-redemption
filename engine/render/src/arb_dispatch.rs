/// GL enumerants the handlers use.
pub mod gl {
    pub const TEXTURE_2D: u32 = 0x0de1;
    pub const TEXTURE_3D: u32 = 0x806f;
    pub const TEXTURE_CUBE_MAP: u32 = 0x8513;
    pub const LIGHTING: u32 = 0x0b50;
    pub const TEXTURE_GEN_S: u32 = 0x0c60;
    pub const TEXTURE_GEN_T: u32 = 0x0c61;
    pub const TEXTURE_GEN_R: u32 = 0x0c62;
    pub const S: u32 = 0x2000;
    pub const T: u32 = 0x2001;
    pub const R: u32 = 0x2002;
    pub const TEXTURE_GEN_MODE: u32 = 0x2500;
    pub const SPHERE_MAP: i32 = 0x2402;
    pub const REFLECTION_MAP: i32 = 0x8512;
    pub const FRAGMENT_PROGRAM_ARB: u32 = 0x8804;
    pub const TEXTURE0: u32 = 0x84c0;
    pub const TEXTURE_WRAP_S: u32 = 0x2802;
    pub const TEXTURE_WRAP_T: u32 = 0x2803;
    pub const TEXTURE_WRAP_R: u32 = 0x8072;
    pub const TEXTURE_MIN_FILTER: u32 = 0x2801;
    pub const TEXTURE_MAG_FILTER: u32 = 0x2800;
    pub const REPEAT: i32 = 0x2901;
    pub const LINEAR: i32 = 0x2601;
}

use gl::*;

/// What the dispatcher calls, in the game's terms.
pub trait ArbGl {
    /// glEnable.
    fn enable(&mut self, cap: u32);
    /// glDisable.
    fn disable(&mut self, cap: u32);
    /// glBindTexture.
    fn bind_texture(&mut self, target: u32, name: u32);
    /// glTexGeni.
    fn tex_gen(&mut self, coord: u32, pname: u32, param: i32);
    /// glTexParameteri.
    fn tex_parameter(&mut self, target: u32, pname: u32, param: i32);
    /// glActiveTextureARB.
    fn active_texture(&mut self, unit: u32);
    /// glBindProgramARB.
    fn bind_program(&mut self, target: u32, program: u32);
    /// glProgramEnvParameter4fvARB: the four dwords at the pointer the engine passes.
    fn program_env(&mut self, target: u32, index: u32, value: [u32; 4]);
    /// AurMultiTextureAvailable.
    fn multi_texture(&mut self) -> bool;
    fn set_bound(&mut self, unit: u32, value: u32);
    fn specular_table(&mut self, power: u32);
    /// AurTextureGetNormalizationCubeMap: the texture object.
    fn normalization_cube(&mut self) -> u32;
    /// A texture object's dispatch table (bind it on the active unit).
    fn bind(&mut self, texture: u32);
    /// A texture object's dispatch table (a cube map).
    fn is_cube(&mut self, texture: u32) -> bool;
}

/// The globals the handlers write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArbState {
    /// : the texture unit GLRender takes as active.
    pub unit: u32,
    /// : an environment map's texture coordinate generation is on (the resets turn it off).
    pub texgen: u32,
    /// `_DAT_00a73684`.
    pub textured: u32,
    /// : the texture GLRender takes as bound on each unit (the handlers clear units 1 to 3).
    pub bound: [u32; 8],
}

pub const PROGRAM_BASE: u32 = 0x00a7_b980;
pub const PROGRAM_SLOTS: usize = 60;

/// The program names, by the global that holds each (glGenProgramsARB's names at run time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Programs(pub [u32; PROGRAM_SLOTS]);

impl Programs {
    pub fn get(&self, global: u32) -> u32 {
        self.0[((global - PROGRAM_BASE) / 4) as usize]
    }
}

impl Default for Programs {
    fn default() -> Programs {
        Programs([0; PROGRAM_SLOTS])
    }
}

/// What the handlers read besides their arguments.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArbInputs {
    pub programs: Programs,
    /// : env[1] of the Force sight programs ( colour: the highlight's, or (0, 0, 0
    /// 1 or 0.75)).
    pub colour: [u32; 4],
    pub tint: [u32; 4],
    /// `_DAT_00a04900`: the grey programs' env[7].w (0.65 in the file, never written), copied through the FPU.
    pub sight_scale: u32,
    pub holo: u32,
}

/// The luminance weights of env[7] (0.3, 0.59, 0.11 as the dwords the handlers store).
pub const GREY: [u32; 3] = [0x3e99_999a, 0x3f17_0a3d, 0x3de1_47ae];
/// env[7].w of the highlight programs (0x32, 0x34, 0x37): 0.8.
pub const HIGHLIGHT_W: u32 = 0x3f4c_cccd;
/// env[7].w of the hologram programs (0x4b, 0x4c): 0.75.
pub const HOLOGRAM_W: u32 = 0x3f40_0000;
/// argument in modes 0x1d and 0x37: 5.0.
pub const SPECULAR_POWER: u32 = 0x40a0_0000;

/// The x87 loads and stores of a float (fld / fstp): a signalling NaN comes back quiet. The grey handlers copy
/// `_DAT_00a04900` that way; every other constant they store as an immediate.
pub fn x87_float(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

/// The modes with a handler (37 values; 0x5c and 0x5d share one).
pub const HANDLED: [u8; 37] = [
    0x00, 0x02, 0x03, 0x06, 0x07, 0x0d, 0x13, 0x14, 0x15, 0x16, 0x18, 0x1a, 0x1d, 0x20, 0x25, 0x26, 0x2c, 0x2d, 0x2f,
    0x30, 0x32, 0x34, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x44, 0x47, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x5c, 0x5d,
];

struct D<'a, G: ArbGl> {
    gl: &'a mut G,
    st: &'a mut ArbState,
    inputs: &'a ArbInputs,
}

impl<G: ArbGl> D<'_, G> {
    fn select(&mut self, unit: u32) {
        self.st.unit = unit;
        if self.gl.multi_texture() {
            self.gl.active_texture(self.st.unit.wrapping_add(TEXTURE0));
        }
    }

    fn clear_bound(&mut self) {
        let unit = self.st.unit as usize;
        if unit < self.st.bound.len() {
            self.st.bound[unit] = 0;
        }
    }

    /// An environment map's texture coordinates: sphere-mapped S and T for a 2D map (with GL_TEXTURE_2D on),
    /// reflection-mapped S, T and R for a cube map.
    fn texgen(&mut self, texture: u32) {
        if !self.gl.is_cube(texture) {
            self.gl.enable(TEXTURE_2D);
            self.gl.tex_gen(S, TEXTURE_GEN_MODE, SPHERE_MAP);
            self.gl.tex_gen(T, TEXTURE_GEN_MODE, SPHERE_MAP);
            self.gl.enable(TEXTURE_GEN_S);
            self.gl.enable(TEXTURE_GEN_T);
        } else {
            self.gl.tex_gen(S, TEXTURE_GEN_MODE, REFLECTION_MAP);
            self.gl.tex_gen(T, TEXTURE_GEN_MODE, REFLECTION_MAP);
            self.gl.tex_gen(R, TEXTURE_GEN_MODE, REFLECTION_MAP);
            self.gl.enable(TEXTURE_GEN_S);
            self.gl.enable(TEXTURE_GEN_T);
            self.gl.enable(TEXTURE_GEN_R);
        }
    }

    /// The 3D (dirt) texture's wrap, and with `filter` its linear filters.
    fn wrap_3d(&mut self, filter: bool) {
        self.gl.tex_parameter(TEXTURE_3D, TEXTURE_WRAP_S, REPEAT);
        self.gl.tex_parameter(TEXTURE_3D, TEXTURE_WRAP_T, REPEAT);
        self.gl.tex_parameter(TEXTURE_3D, TEXTURE_WRAP_R, REPEAT);
        if filter {
            self.gl.tex_parameter(TEXTURE_3D, TEXTURE_MIN_FILTER, LINEAR);
            self.gl.tex_parameter(TEXTURE_3D, TEXTURE_MAG_FILTER, LINEAR);
        }
    }

    fn program(&mut self, global: u32) {
        self.gl.enable(FRAGMENT_PROGRAM_ARB);
        let name = self.inputs.programs.get(global);
        self.gl.bind_program(FRAGMENT_PROGRAM_ARB, name);
    }

    fn env7(&mut self, w: u32) {
        self.gl.program_env(FRAGMENT_PROGRAM_ARB, 7, [GREY[0], GREY[1], GREY[2], w]);
    }

    fn env1_colour(&mut self) {
        self.gl.program_env(FRAGMENT_PROGRAM_ARB, 1, self.inputs.colour);
    }

    fn env1_tint(&mut self) {
        self.gl.program_env(FRAGMENT_PROGRAM_ARB, 1, self.inputs.tint);
    }

    /// Units 1 to 4 the normalization cube map, unit 5 `last` (modes 0x1d and 0x37).
    fn cube_units(&mut self, last: u32) {
        for unit in 1..=4 {
            self.select(unit);
            self.gl.enable(TEXTURE_CUBE_MAP);
            let cube = self.gl.normalization_cube();
            self.gl.bind(cube);
        }
        self.select(5);
        self.gl.enable(TEXTURE_CUBE_MAP);
        self.gl.bind(last);
        self.select(0);
    }

    /// Units 1 to 3's resets of mode 0x4a (`clear_texgen` for units 1 and 2).
    fn reset_unit(&mut self, unit: u32, clear_texgen: bool, last: bool) {
        self.select(unit);
        self.gl.bind_texture(TEXTURE_2D, 0);
        self.gl.disable(TEXTURE_2D);
        self.gl.disable(TEXTURE_3D);
        self.gl.bind_texture(TEXTURE_3D, 0);
        if clear_texgen && self.st.texgen != 0 {
            self.gl.disable(TEXTURE_CUBE_MAP);
            self.gl.disable(TEXTURE_GEN_S);
            self.gl.disable(TEXTURE_GEN_T);
            self.gl.disable(TEXTURE_GEN_R);
            if last {
                self.st.texgen = 0;
            }
        }
    }
}

/// : the textures are the objects the draw passes
/// (0 where it passes none: only mode 0x26 tests one).
pub fn dispatch(mode: u32, t: [u32; 4], gl: &mut impl ArbGl, st: &mut ArbState, inputs: &ArbInputs) {
    let [p2, p3, p4, p5] = t;
    let mut d = D { gl, st, inputs };
    match mode {
        0x00 => {
            d.gl.bind_program(FRAGMENT_PROGRAM_ARB, 0);
            d.gl.disable(FRAGMENT_PROGRAM_ARB);
            d.gl.enable(LIGHTING);
            for unit in 0..4 {
                d.select(unit);
                d.gl.bind_texture(TEXTURE_2D, 0);
            }
            d.select(0);
            for unit in 0..4 {
                d.gl.set_bound(unit, 0);
            }
        }
        0x02 => d.program(0x00a7_b99c),
        0x03 => {
            d.select(0);
            d.gl.bind(p2);
            d.program(0x00a7_b9a0);
        }
        0x06 | 0x07 => {
            d.st.textured = 1;
            d.gl.disable(LIGHTING);
            let targets = if mode == 0x06 {
                [TEXTURE_2D, TEXTURE_CUBE_MAP, TEXTURE_CUBE_MAP, TEXTURE_2D]
            } else {
                [TEXTURE_2D, TEXTURE_2D, TEXTURE_CUBE_MAP, TEXTURE_CUBE_MAP]
            };
            for (unit, (target, texture)) in targets.into_iter().zip(t).enumerate() {
                d.select(unit as u32);
                d.gl.enable(target);
                d.gl.bind(texture);
            }
            d.program(if mode == 0x06 { 0x00a7_b98c } else { 0x00a7_b990 });
        }
        0x0d => {
            d.gl.disable(FRAGMENT_PROGRAM_ARB);
            d.select(1);
            d.gl.disable(TEXTURE_CUBE_MAP);
            d.gl.disable(TEXTURE_2D);
            d.clear_bound();
            d.select(2);
            d.gl.disable(TEXTURE_CUBE_MAP);
            d.gl.disable(TEXTURE_2D);
            d.clear_bound();
            d.select(3);
            d.gl.disable(TEXTURE_2D);
            d.gl.disable(TEXTURE_CUBE_MAP);
            d.clear_bound();
            d.gl.enable(LIGHTING);
            d.select(0);
        }
        // The environment map on unit 1: 0x13 (environment), 0x14 (the decal environment), 0x15 (no program),
        // 0x34 (the highlight), 0x3a (the grey), 0x4f (the tint).
        0x13 | 0x14 | 0x15 | 0x34 | 0x3a | 0x4f => {
            d.st.texgen = 1;
            d.st.textured = 1;
            d.select(0);
            d.gl.bind(p2);
            d.select(1);
            d.gl.bind(p3);
            d.texgen(p3);
            match mode {
                0x13 | 0x14 => {
                    d.gl.enable(FRAGMENT_PROGRAM_ARB);
                    let cube = d.gl.is_cube(p3);
                    let global = match (mode, cube) {
                        (0x13, false) => 0x00a7_b984,
                        (0x13, true) => 0x00a7_b9a4,
                        (_, false) => 0x00a7_b988,
                        (_, true) => 0x00a7_b9a8,
                    };
                    let name = d.inputs.programs.get(global);
                    d.gl.bind_program(FRAGMENT_PROGRAM_ARB, name);
                }
                0x34 => {
                    d.env7(HIGHLIGHT_W);
                    d.env1_colour();
                    d.program(0x00a7_b9ec);
                }
                0x3a => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_colour();
                    d.program(0x00a7_ba04);
                }
                0x4f => {
                    d.program(0x00a7_ba50);
                    d.env1_tint();
                }
                _ => {}
            }
        }
        // The environment map on unit 2 and the lightmap on unit 1: 0x16, 0x3b, and with the 3D texture on unit
        // 3: 0x2f, 0x30, 0x47.
        0x16 | 0x2f | 0x30 | 0x3b | 0x47 => {
            d.st.texgen = 1;
            d.st.textured = 1;
            d.select(0);
            d.gl.bind(p2);
            d.select(2);
            d.gl.bind(p4);
            d.texgen(p4);
            d.select(1);
            d.gl.enable(TEXTURE_2D);
            d.gl.bind(p3);
            if matches!(mode, 0x2f | 0x30 | 0x47) {
                d.select(3);
                d.gl.enable(TEXTURE_3D);
                d.gl.bind(p5);
                d.wrap_3d(mode != 0x2f);
            }
            match mode {
                0x16 => {
                    d.gl.enable(FRAGMENT_PROGRAM_ARB);
                    // The program follows tex1 (the lightmap), not the environment map on unit 2.
                    let global = if d.gl.is_cube(p3) { 0x00a7_b9ac } else { 0x00a7_b994 };
                    let name = d.inputs.programs.get(global);
                    d.gl.bind_program(FRAGMENT_PROGRAM_ARB, name);
                }
                0x2f => d.program(0x00a7_b9d8),
                0x30 => d.program(0x00a7_b9dc),
                0x3b => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_colour();
                    d.program(0x00a7_ba08);
                }
                _ => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_colour();
                    d.program(0x00a7_ba20);
                }
            }
        }
        0x18 => d.program(0x00a7_b998),
        // Two 2D textures (0x1a the lightmap, 0x39 its grey), and a third, 3D (0x2c, 0x2d, 0x44).
        0x1a | 0x2c | 0x2d | 0x39 | 0x44 => {
            d.select(0);
            d.gl.enable(TEXTURE_2D);
            d.gl.bind(p2);
            d.select(1);
            d.gl.enable(TEXTURE_2D);
            d.gl.bind(p3);
            d.st.textured = 1;
            if matches!(mode, 0x2c | 0x2d | 0x44) {
                d.select(2);
                d.gl.enable(TEXTURE_3D);
                d.gl.bind(p4);
                d.wrap_3d(mode != 0x2c);
            }
            match mode {
                0x1a => d.program(0x00a7_b980),
                0x2c => d.program(0x00a7_b9cc),
                0x2d => d.program(0x00a7_b9d0),
                0x39 => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_colour();
                    d.program(0x00a7_ba00);
                }
                _ => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_colour();
                    d.program(0x00a7_ba1c);
                }
            }
        }
        0x1d | 0x37 => {
            d.gl.specular_table(SPECULAR_POWER);
            d.select(0);
            d.gl.enable(TEXTURE_2D);
            d.gl.bind(p2);
            d.cube_units(p5);
            if mode == 0x37 {
                d.env7(HIGHLIGHT_W);
                d.env1_colour();
                d.program(0x00a7_b9f4);
            }
        }
        0x20 => {
            for unit in [3, 2] {
                d.select(unit);
                d.gl.disable(TEXTURE_3D);
                d.gl.bind_texture(TEXTURE_3D, 0);
                d.clear_bound();
                d.gl.disable(TEXTURE_2D);
            }
            if d.st.texgen != 0 {
                d.gl.disable(TEXTURE_CUBE_MAP);
            }
            d.select(1);
            if d.st.texgen != 0 {
                d.gl.disable(TEXTURE_CUBE_MAP);
                d.gl.disable(TEXTURE_GEN_S);
                d.gl.disable(TEXTURE_GEN_T);
                d.gl.disable(TEXTURE_GEN_R);
                d.st.texgen = 0;
                d.clear_bound();
            }
            d.gl.disable(TEXTURE_2D);
            d.st.textured = 0;
            d.gl.bind_texture(TEXTURE_3D, 0);
            d.gl.disable(TEXTURE_3D);
            d.select(0);
            d.gl.disable(FRAGMENT_PROGRAM_ARB);
        }
        0x25 => {
            for unit in [1, 2] {
                d.select(unit);
                d.gl.disable(TEXTURE_CUBE_MAP);
                d.gl.disable(TEXTURE_2D);
                d.clear_bound();
            }
            d.gl.disable(TEXTURE_GEN_S);
            d.gl.disable(TEXTURE_GEN_T);
            d.gl.disable(TEXTURE_GEN_R);
            d.gl.disable(FRAGMENT_PROGRAM_ARB);
            d.select(0);
        }
        0x26 => {
            if p3 != 0 {
                d.select(0);
                d.gl.enable(TEXTURE_2D);
                d.gl.bind(p2);
                d.select(1);
                d.gl.enable(TEXTURE_3D);
                d.gl.bind(p3);
                d.wrap_3d(true);
                d.program(0x00a7_b9b4);
            }
        }
        // The flat ones: unit 0 made active directly, its texture
        // the one the draw bound.
        0x32 | 0x38 | 0x5c | 0x5d => {
            d.gl.active_texture(TEXTURE0);
            d.gl.enable(TEXTURE_2D);
            match mode {
                0x32 => {
                    d.env7(HIGHLIGHT_W);
                    d.env1_colour();
                    d.program(0x00a7_b9e4);
                }
                0x38 => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_colour();
                    d.program(0x00a7_b9fc);
                }
                _ => {
                    d.env7(x87_float(d.inputs.sight_scale));
                    d.env1_tint();
                    d.program(0x00a7_ba6c);
                }
            }
        }
        0x4a => {
            d.gl.disable(FRAGMENT_PROGRAM_ARB);
            d.gl.enable(LIGHTING);
            d.reset_unit(1, true, false);
            d.reset_unit(2, true, true);
            d.reset_unit(3, false, false);
            d.select(0);
            for unit in 0..4 {
                d.gl.set_bound(unit, 0);
            }
            d.st.textured = 0;
        }
        // The hologram: Holotex on unit 1.
        0x4b | 0x4c => {
            d.select(1);
            d.gl.enable(TEXTURE_2D);
            let holo = d.inputs.holo;
            d.gl.bind(holo);
            d.env7(HOLOGRAM_W);
            d.program(if mode == 0x4b { 0x00a7_ba44 } else { 0x00a7_ba48 });
        }
        0x4d => {
            d.gl.disable(FRAGMENT_PROGRAM_ARB);
            d.select(1);
            d.gl.bind_texture(TEXTURE_2D, 0);
            d.gl.disable(TEXTURE_2D);
            d.select(0);
            d.gl.set_bound(0, 0);
            d.gl.set_bound(1, 0);
        }
        0x4e => {
            d.program(0x00a7_ba4c);
            d.env1_tint();
        }
        _ => {}
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArbCall {
    Enable(u32),
    Disable(u32),
    BindTexture(u32, u32),
    TexGen(u32, u32, i32),
    TexParameter(u32, u32, i32),
    ActiveTexture(u32),
    BindProgram(u32, u32),
    ProgramEnv(u32, u32, [u32; 4]),
    MultiTexture,
    SetBound(u32, u32),
    SpecularTable(u32),
    NormalizationCube,
    Bind(u32),
    IsCube(u32),
}

/// What a recording [`ArbGl`] answers.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    pub calls: Vec<ArbCall>,
    pub multi_texture: bool,
    /// The texture objects that are cube maps.
    pub cubes: Vec<u32>,
    pub normalization_cube: u32,
}

impl ArbGl for Recorder {
    fn enable(&mut self, cap: u32) {
        self.calls.push(ArbCall::Enable(cap));
    }
    fn disable(&mut self, cap: u32) {
        self.calls.push(ArbCall::Disable(cap));
    }
    fn bind_texture(&mut self, target: u32, name: u32) {
        self.calls.push(ArbCall::BindTexture(target, name));
    }
    fn tex_gen(&mut self, coord: u32, pname: u32, param: i32) {
        self.calls.push(ArbCall::TexGen(coord, pname, param));
    }
    fn tex_parameter(&mut self, target: u32, pname: u32, param: i32) {
        self.calls.push(ArbCall::TexParameter(target, pname, param));
    }
    fn active_texture(&mut self, unit: u32) {
        self.calls.push(ArbCall::ActiveTexture(unit));
    }
    fn bind_program(&mut self, target: u32, program: u32) {
        self.calls.push(ArbCall::BindProgram(target, program));
    }
    fn program_env(&mut self, target: u32, index: u32, value: [u32; 4]) {
        self.calls.push(ArbCall::ProgramEnv(target, index, value));
    }
    fn multi_texture(&mut self) -> bool {
        self.calls.push(ArbCall::MultiTexture);
        self.multi_texture
    }
    fn set_bound(&mut self, unit: u32, value: u32) {
        self.calls.push(ArbCall::SetBound(unit, value));
    }
    fn specular_table(&mut self, power: u32) {
        self.calls.push(ArbCall::SpecularTable(power));
    }
    fn normalization_cube(&mut self) -> u32 {
        self.calls.push(ArbCall::NormalizationCube);
        self.normalization_cube
    }
    fn bind(&mut self, texture: u32) {
        self.calls.push(ArbCall::Bind(texture));
    }
    fn is_cube(&mut self, texture: u32) -> bool {
        self.calls.push(ArbCall::IsCube(texture));
        self.cubes.contains(&texture)
    }
}

/// The fragment state a mode leaves for the draw that follows: the program bound (its global, 0 for none and
/// `None` when the mode binds nothing, so the previous program stays), the textures bound on units 0 to 5, and
/// env[1] and env[7] when the mode sets them. What the standalone draws by (src/shader.wgsl's programs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModeState {
    pub program: Option<u32>,
    pub textures: [Option<u32>; 6],
    pub env1: Option<[u32; 4]>,
    pub env7: Option<[u32; 4]>,
}

/// The code src/arb_modes.wgsl's `fp_program` takes for a bound program (by its global), 0 for none (the
/// fixed-function GL_MODULATE draw). Programs the AMD chain binds only for dead paths (the bump, specular, dirt and
/// the bump skins' programs) have no WGSL here and answer 0; mode 3's (RenderSkinnedVP's fogged plain skin:
/// skin_vp.rs) is 16.
pub fn wgsl_code(program: Option<u32>) -> u32 {
    match program {
        Some(0x00a7_b980) => 1,
        Some(0x00a7_b984 | 0x00a7_b9a4) => 2,
        Some(0x00a7_b994 | 0x00a7_b9ac) => 3,
        Some(0x00a7_ba4c) => 4,
        Some(0x00a7_ba50) => 5,
        Some(0x00a7_b9fc) => 6,
        Some(0x00a7_ba00) => 7,
        Some(0x00a7_ba04) => 8,
        Some(0x00a7_ba08) => 9,
        Some(0x00a7_ba6c) => 10,
        Some(0x00a7_b9e4) => 11,
        Some(0x00a7_b9ec) => 12,
        Some(0x00a7_ba44) => 13,
        Some(0x00a7_ba48) => 14,
        Some(0x00a7_b988 | 0x00a7_b9a8) => 15,
        Some(0x00a7_b9a0) => 16,
        _ => 0,
    }
}

/// The program globals src/arb_modes.wgsl has a function for, with its name there.
pub const WGSL_PROGRAMS: [(u32, &str); 19] = [
    (0x00a7_b980, "fp_lightmap"),
    (0x00a7_b984, "fp_env"),
    (0x00a7_b9a4, "fp_env"),
    (0x00a7_b988, "fp_env_decal"),
    (0x00a7_b9a8, "fp_env_decal"),
    (0x00a7_b994, "fp_env_lightmap"),
    (0x00a7_b9ac, "fp_env_lightmap"),
    (0x00a7_ba4c, "fp_tint"),
    (0x00a7_ba50, "fp_tint_env"),
    (0x00a7_b9fc, "fp_grey"),
    (0x00a7_ba00, "fp_grey_lightmap"),
    (0x00a7_ba04, "fp_grey_env"),
    (0x00a7_ba08, "fp_grey_env_lightmap"),
    (0x00a7_ba6c, "fp_tint_grey"),
    (0x00a7_b9e4, "fp_highlight"),
    (0x00a7_b9ec, "fp_highlight_env"),
    (0x00a7_ba44, "fp_holo"),
    (0x00a7_ba48, "fp_holo_sight"),
    (0x00a7_b9a0, "fp_skin_fog"),
];

/// Runs [`dispatch`] with a recorder and reads back what it bound.
pub fn mode_state(mode: u32, t: [u32; 4], inputs: &ArbInputs, cubes: &[u32]) -> ModeState {
    let mut gl = Recorder { multi_texture: true, cubes: cubes.to_vec(), ..Recorder::default() };
    let mut st = ArbState::default();
    dispatch(mode, t, &mut gl, &mut st, inputs);
    let names: Vec<(u32, u32)> = (0..PROGRAM_SLOTS as u32).map(|i| (inputs.programs.0[i as usize], PROGRAM_BASE + 4 * i)).collect();
    let mut out = ModeState::default();
    let mut unit = 0usize;
    for call in gl.calls {
        match call {
            ArbCall::ActiveTexture(u) => unit = u.wrapping_sub(TEXTURE0) as usize,
            ArbCall::Bind(t) => {
                if let Some(slot) = out.textures.get_mut(unit) {
                    *slot = Some(t);
                }
            }
            ArbCall::BindProgram(_, 0) => out.program = Some(0),
            ArbCall::BindProgram(_, name) => out.program = names.iter().find(|n| n.0 == name).map(|n| n.1),
            ArbCall::ProgramEnv(_, 1, v) => out.env1 = Some(v),
            ArbCall::ProgramEnv(_, 7, v) => out.env7 = Some(v),
            ArbCall::Disable(FRAGMENT_PROGRAM_ARB) if out.program.is_none() => out.program = Some(0),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> ArbInputs {
        let mut programs = Programs::default();
        for (i, p) in programs.0.iter_mut().enumerate() {
            *p = 100 + i as u32;
        }
        ArbInputs { programs, colour: [1, 2, 3, 4], tint: [5, 6, 7, 8], sight_scale: 0x3f26_6666, holo: 0x77 }
    }

    /// The handled values are the ones render_states.rs's table names as (37), and every other
    /// value makes no call.
    #[test]
    fn the_handled_modes_are_the_tables() {
        let table: Vec<u8> = crate::render_states::STATES.iter().filter(|s| matches!(s.arb, crate::render_states::Handler::Code(_))).map(|s| s.mode).collect();
        assert_eq!(table, HANDLED);
        let i = inputs();
        for mode in 0..0x200u32 {
            let mut gl = Recorder { multi_texture: true, ..Recorder::default() };
            let mut st = ArbState::default();
            dispatch(mode, [0x11, 0x22, 0x33, 0x44], &mut gl, &mut st, &i);
            assert_eq!(gl.calls.is_empty(), !HANDLED.contains(&(mode as u8)) || mode > 0x5d, "mode {mode:#x}");
        }
    }

    /// Mode 0x16 picks its program by tex1 (the lightmap), so a cube environment map on unit 2 gets the 2D
    /// program, which samples unit 2's 2D target.
    #[test]
    fn mode_0x16_tests_the_lightmap_for_a_cube() {
        let i = inputs();
        let s = mode_state(0x16, [0x11, 0x22, 0x33, 0], &i, &[0x33]);
        assert_eq!(s.program, Some(0x00a7_b994));
        assert_eq!(s.textures[2], Some(0x33));
        let s = mode_state(0x13, [0x11, 0x22, 0, 0], &i, &[0x22]);
        assert_eq!(s.program, Some(0x00a7_b9a4));
    }

    /// The Force sight and hologram constants: env[7] = (0.3, 0.59, 0.11, w) with w 0.8 (highlight), the scale
    /// global (grey) or 0.75 (hologram); env[1] the colour (0x32, 0x34, 0x38..0x3b) or the tint (0x4e, 0x4f, 0x5c).
    #[test]
    fn the_sight_constants() {
        let i = inputs();
        let grey = [GREY[0], GREY[1], GREY[2]];
        let s = mode_state(0x32, [0; 4], &i, &[]);
        assert_eq!((s.program, s.env7, s.env1), (Some(0x00a7_b9e4), Some([grey[0], grey[1], grey[2], HIGHLIGHT_W]), Some(i.colour)));
        let s = mode_state(0x38, [0; 4], &i, &[]);
        assert_eq!((s.env7.unwrap()[3], s.env1), (i.sight_scale, Some(i.colour)));
        let s = mode_state(0x5c, [0; 4], &i, &[]);
        assert_eq!((s.program, s.env1), (Some(0x00a7_ba6c), Some(i.tint)));
        let s = mode_state(0x4b, [0; 4], &i, &[]);
        assert_eq!((s.program, s.textures[1], s.env7.unwrap()[3], s.env1), (Some(0x00a7_ba44), Some(0x77), HOLOGRAM_W, None));
        let s = mode_state(0x4c, [0; 4], &i, &[]);
        assert_eq!(s.program, Some(0x00a7_ba48));
        assert_eq!(f32::from_bits(GREY[0]), 0.3);
        assert_eq!(f32::from_bits(GREY[1]), 0.59);
        assert_eq!(f32::from_bits(GREY[2]), 0.11);
        assert_eq!((f32::from_bits(HIGHLIGHT_W), f32::from_bits(HOLOGRAM_W), f32::from_bits(SPECULAR_POWER)), (0.8, 0.75, 5.0));
        // The resets bind no program and turn the fragment program off.
        for mode in [0x00, 0x20, 0x25, 0x4a, 0x4d] {
            assert_eq!(mode_state(mode, [0; 4], &i, &[]).program, Some(0), "mode {mode:#x}");
        }
        // 0x33, 0x35 and 0x5e (no handler) leave the program alone.
        for mode in [0x33, 0x35, 0x5e] {
            assert_eq!(mode_state(mode, [0; 4], &i, &[]), ModeState::default(), "mode {mode:#x}");
        }
    }

    /// The globals: 0x13 turns texture generation on, 0x20 and 0x4a turn it off (with their unit resets), 0x0d
    /// clears the bound cache of units 1 to 3.
    #[test]
    fn the_globals() {
        let i = inputs();
        let mut gl = Recorder { multi_texture: false, ..Recorder::default() };
        let mut st = ArbState { bound: [9; 8], ..ArbState::default() };
        dispatch(0x13, [1, 2, 0, 0], &mut gl, &mut st, &i);
        assert_eq!((st.texgen, st.textured, st.unit), (1, 1, 1));
        assert!(!gl.calls.contains(&ArbCall::ActiveTexture(TEXTURE0 + 1)), "no multitexture: no unit switch");
        dispatch(0x20, [0; 4], &mut gl, &mut st, &i);
        assert_eq!((st.texgen, st.textured, st.unit, st.bound[1], st.bound[2], st.bound[3], st.bound[0]), (0, 0, 0, 0, 0, 0, 9));
        st.bound = [9; 8];
        dispatch(0x0d, [0; 4], &mut gl, &mut st, &i);
        assert_eq!(st.bound, [9, 0, 0, 0, 9, 9, 9, 9]);
        st.texgen = 1;
        dispatch(0x4a, [0; 4], &mut gl, &mut st, &i);
        assert_eq!((st.texgen, st.textured, st.unit), (0, 0, 0));
    }
}
