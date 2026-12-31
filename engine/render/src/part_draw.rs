//! PartTriMesh::Draw and three of its callees, step by step over traits ( section 5
//! "What the AMD chain asks for"):
//!
//! - [`bump_fallback`]: RenderBumpmapFallback: path 6, an opaque `glBlendFunc(ONE, ZERO)` flat draw
//! with the alpha test off, or in Force sight flat modes.
//! - [`tri_mesh_draw`]: PartTriMesh::Draw: the gates, the path answers, the
//! hologram branch, the switch over the 17 paths, and the bumped-out shell pass after it.

use crate::arb_dispatch::gl::{FRAGMENT_PROGRAM_ARB, LIGHTING};

/// GL_ALPHA_TEST: the GL capability table at +4 (RenderBumpmapFallback turns it off around its draw).
pub const ALPHA_TEST: u32 = 0x0bc0;

/// glBlendFunc's factors (Material::SetBlendingMode's table at : SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ZERO
/// SRC_COLOR, DST_COLOR, ONE_MINUS_DST_ALPHA, DST_ALPHA).
pub const SRC_ALPHA: u32 = 0x302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x303;
pub const ONE: u32 = 1;
pub const ZERO: u32 = 0;
pub const BLEND_TABLE: [u32; 8] = [0x302, 0x303, 1, 0, 0x300, 0x306, 0x305, 0x304];
/// The GL capability table at (BLEND, ALPHA_TEST, FOG, CULL_FACE, TEXTURE_2D, LIGHTING, the three texture
/// generations, VERTEX_PROGRAM_ARB): is GL_VERTEX_PROGRAM_ARB.
pub const VERTEX_PROGRAM_ARB: u32 = 0x8620;
const _: () = assert!(FRAGMENT_PROGRAM_ARB == 0x8804 && LIGHTING == 0xb50);

/// The modes the draws pass (highlighted, grey) per draw function.
pub const SIGHT_FLAT: (u32, u32) = (0x32, 0x38);
pub const SIGHT_LIGHTMAP: (u32, u32) = (0x33, 0x39);
pub const SIGHT_ENVIRONMENT: (u32, u32) = (0x34, 0x3a);
pub const SIGHT_ENV_LIGHTMAP: (u32, u32) = (0x35, 0x3b);

pub use crate::arb_dispatch::x87_float;

pub trait PartGl {
    fn blend_func(&mut self, src: u32, dst: u32);
    fn depth_mask(&mut self, flag: u32);
    fn enable(&mut self, cap: u32);
    fn disable(&mut self, cap: u32);
    fn mode(&mut self, mode: u32, textures: [u32; 4]);
    /// RenderFlat(renderable).
    fn render_flat(&mut self, renderable: u32);
}

pub trait SightGob {
    fn highlighted(&mut self) -> bool;
    fn translucent(&mut self) -> bool;
    fn word_20(&mut self) -> u16;
    fn tinted(&mut self) -> bool;
    fn highlight_colour(&mut self) -> [u32; 4];
    fn tint_colour(&mut self) -> [u32; 3];
}

/// The two env[1] colours the draws leave for the dispatcher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SightColours {
    /// (16 bytes).
    pub colour: [u32; 4],
    /// (16 bytes).
    pub tint: [u32; 4],
}

pub fn pulse(time: u32) -> f32 {
    let byte = ((time as f64 / 8.0) as i64 as u32) & 0xff;
    let angle = (byte as f64 * 0.024_639_943_614_602_09) as f32;
    let sine = (angle as f64).sin() as f32;
    (sine as f64 * 0.25 + 0.75) as f32
}

#[allow(clippy::too_many_arguments)]
pub fn force_sight<G: SightGob>(
    gob: Option<&mut G>,
    highlight_mode: u32,
    grey_mode: u32,
    textures: [u32; 4],
    keep_blend: bool,
    time: u32,
    gl: &mut impl PartGl,
    colours: &mut SightColours,
) {
    let (mut highlighted, mut translucent, mut tinted) = (false, false, false);
    let mut gob = gob;
    if let Some(g) = gob.as_deref_mut() {
        highlighted = g.highlighted();
        translucent = g.translucent();
        let _ = g.word_20();
        tinted = g.tinted();
    }
    if highlighted {
        gl.blend_func(BLEND_TABLE[2], BLEND_TABLE[1]);
        let pulse = pulse(time);
        let [r, g, b, a] = gob.as_deref_mut().map_or([0; 4], |g| g.highlight_colour());
        let alpha = f32::from_bits(x87_float(a)) * pulse;
        colours.colour = [x87_float(r), x87_float(g), x87_float(b), alpha.to_bits()];
        gl.mode(highlight_mode, textures);
        return;
    }
    if translucent && !keep_blend {
        gl.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
    }
    let alpha: f32 = if translucent { 0.75 } else { 1.0 };
    colours.colour = [0, 0, 0, alpha.to_bits()];
    if !tinted {
        gl.mode(grey_mode, textures);
        return;
    }
    let mut mode = grey_mode.wrapping_add(0x24);
    if (mode as i32) >= 0x6e {
        mode = 0x5c;
    }
    let [r, g, b] = gob.map_or([0; 3], |g| g.tint_colour());
    colours.tint = [r, g, b, 1.0f32.to_bits()];
    gl.mode(mode, textures);
}

/// A Gob's Force sight state as plain values (what the virtuals answer).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GobSight {
    pub highlighted: bool,
    pub translucent: bool,
    pub word_20: u16,
    pub tinted: bool,
    pub highlight_colour: [u32; 4],
    pub tint_colour: [u32; 3],
}

impl SightGob for GobSight {
    fn highlighted(&mut self) -> bool {
        self.highlighted
    }
    fn translucent(&mut self) -> bool {
        self.translucent
    }
    fn word_20(&mut self) -> u16 {
        self.word_20
    }
    fn tinted(&mut self) -> bool {
        self.tinted
    }
    fn highlight_colour(&mut self) -> [u32; 4] {
        self.highlight_colour
    }
    fn tint_colour(&mut self) -> [u32; 3] {
        self.tint_colour
    }
}

impl GobSight {
    /// What a creature's Gobs carry (the body and the head: the update's slots 0xff and 0xfe): highlighted unless
    /// the racial type is 5 (a droid), the alignment's colour (tsl-net `alignment_colour`, the 0x1000 bit)
    /// set. A door carries only; every other Gob nothing.
    pub fn creature(alignment: u16, racial_type: u16) -> GobSight {
        Self::creature_with_colour(alignment, racial_type, None)
    }

    /// Like [`GobSight::creature`], with an optional RGBA Force Sight aura override (e.g. the
    /// Exile's progressive Balance Zone purple aura from `tsl_sim::undivided`). Droids
    /// (`racial_type == 5`) stay non-highlighted regardless of override.
    pub fn creature_with_colour(
        alignment: u16,
        racial_type: u16,
        override_colour: Option<[f32; 4]>,
    ) -> GobSight {
        let rgba = override_colour
            .unwrap_or_else(|| tsl_net::client::creature_apply::alignment_colour(alignment));
        GobSight {
            highlighted: racial_type != 5,
            translucent: true,
            word_20: alignment,
            highlight_colour: rgba.map(f32::to_bits),
            ..GobSight::default()
        }
    }

    /// Returns `[r, g, b, pulsed_alpha]` when `self.highlighted` is true (matching [`force_sight`]'s
    /// exact `pulse(time_ms)` modulation), or `None` for non-highlighted Gobs (droids, doors, rooms).
    pub fn pulsed_highlight(self, time_ms: u32) -> Option<[f32; 4]> {
        if !self.highlighted {
            return None;
        }
        let p = pulse(time_ms);
        let [r, g, b, a] = self.highlight_colour;
        let rf = f32::from_bits(x87_float(r));
        let gf = f32::from_bits(x87_float(g));
        let bf = f32::from_bits(x87_float(b));
        let af = f32::from_bits(x87_float(a)) * p;
        Some([rf, gf, bf, af])
    }

    pub fn door() -> GobSight {
        GobSight { translucent: true, ..GobSight::default() }
    }
}

/// What leaves: the blend it set (if any), the two env[1] colours (`None` where it does not write
/// one), the mode and textures it hands the dispatcher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SightState {
    pub blend: Option<(u32, u32)>,
    pub colour: [u32; 4],
    pub tint: Option<[u32; 4]>,
    pub mode: u32,
    pub textures: [u32; 4],
}

/// [`force_sight`] as a pure function of the Gob's answers (None: no Gob).
pub fn force_sight_state(gob: Option<GobSight>, highlight_mode: u32, grey_mode: u32, textures: [u32; 4], keep_blend: bool, time: u32) -> SightState {
    #[derive(Default)]
    struct Last {
        blend: Option<(u32, u32)>,
        mode: Option<(u32, [u32; 4])>,
    }
    impl PartGl for Last {
        fn blend_func(&mut self, src: u32, dst: u32) {
            self.blend = Some((src, dst));
        }
        fn depth_mask(&mut self, _: u32) {}
        fn enable(&mut self, _: u32) {}
        fn disable(&mut self, _: u32) {}
        fn mode(&mut self, mode: u32, textures: [u32; 4]) {
            self.mode = Some((mode, textures));
        }
        fn render_flat(&mut self, _: u32) {}
    }
    let mut gl = Last::default();
    const UNSET: u32 = 0xdead_beef;
    let mut colours = SightColours { colour: [0; 4], tint: [UNSET; 4] };
    let mut g = gob;
    force_sight(g.as_mut(), highlight_mode, grey_mode, textures, keep_blend, time, &mut gl, &mut colours);
    let (mode, textures) = gl.mode.unwrap_or((grey_mode, textures));
    SightState { blend: gl.blend, colour: colours.colour, tint: (colours.tint != [UNSET; 4]).then_some(colours.tint), mode, textures }
}

/// The primitive a draw path takes, and the questions about it.
pub trait Primitive {
    /// Its dispatch table +4: the renderable the draw functions take.
    fn renderable(&mut self) -> u32;
    /// The Gob of the part the primitive draws: `(primitive +8)`'s dispatch table (the part), then its.
    fn part_gob(&mut self) -> u32;
}

/// RenderBumpmapFallback(primitive) (path 6). `force_sight` is; `gob` answers for the Gob
/// [`Primitive::part_gob`] names (0: none).
pub fn bump_fallback<G: SightGob>(
    primitive: &mut impl Primitive,
    gob: impl FnOnce(u32) -> Option<G>,
    force_sight_on: bool,
    time: u32,
    gl: &mut impl PartGl,
    colours: &mut SightColours,
) {
    if !force_sight_on {
        gl.disable(ALPHA_TEST);
        gl.blend_func(BLEND_TABLE[2], BLEND_TABLE[3]);
        let r = primitive.renderable();
        gl.render_flat(r);
        gl.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
        gl.enable(ALPHA_TEST);
        return;
    }
    let g = primitive.part_gob();
    let mut sight = gob(g);
    force_sight(sight.as_mut(), SIGHT_FLAT.0, SIGHT_FLAT.1, [0; 4], false, time, gl, colours);
    let r = primitive.renderable();
    gl.render_flat(r);
    gl.mode(0x4a, [0; 4]);
    gl.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
    gl.depth_mask(1);
}

/// vertex programs: one per class of path, built on first use and kept ('s bits, the
/// programs at and up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HoloPrograms {
    pub built: u32,
    pub programs: [u32; 6],
}

/// The words the programs are built from (the second argument of VertexProgram::VertexProgram).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HoloSelectors {
    pub words: [u32; 6],
}

/// Hologram vertex program slot constant.
pub const HOLO_PROGRAM_TEXT: u32 = 0x00a0_4380;

/// slot for a path: (the bit, the index into the programs), or none (no program: nothing drawn).
pub fn holo_slot(path: u32) -> Option<(u32, usize)> {
    match path {
        0 | 1 | 10 | 0xb => Some((0x20, 0)),
        5 | 6 => Some((0x10, 1)),
        0xf => Some((8, 2)),
        4 => Some((4, 3)),
        3 => Some((2, 4)),
        2 => Some((1, 5)),
        _ => None,
    }
}

/// What calls besides the GL.
pub trait HoloHost {
    fn renderable_part(&mut self, renderable: u32) -> u32;
    fn allocate(&mut self, size: u32) -> u32;
    fn construct(&mut self, block: u32, text: u32, word: u32) -> u32;
    fn enable_program(&mut self, program: u32, part: u32, flag: u32);
}

#[allow(clippy::too_many_arguments)]
pub fn hologram(
    path: u32,
    renderable: u32,
    force_sight_on: bool,
    programs: &mut HoloPrograms,
    selectors: &HoloSelectors,
    host: &mut impl HoloHost,
    gl: &mut impl PartGl,
) {
    let part = host.renderable_part(renderable);
    gl.enable(VERTEX_PROGRAM_ARB);
    let mut program = 0;
    if let Some((bit, slot)) = holo_slot(path) {
        if programs.built & bit == 0 {
            programs.built |= bit;
            let block = host.allocate(0x201c);
            programs.programs[slot] = if block == 0 { 0 } else { host.construct(block, HOLO_PROGRAM_TEXT, selectors.words[slot]) };
        }
        program = programs.programs[slot];
    }
    if program != 0 {
        host.enable_program(program, part, 0);
        if !force_sight_on {
            gl.mode(0x4b, [0; 4]);
            gl.blend_func(BLEND_TABLE[2], BLEND_TABLE[0]);
        } else {
            gl.mode(0x4c, [0; 4]);
            gl.blend_func(BLEND_TABLE[0], BLEND_TABLE[2]);
        }
        gl.render_flat(renderable);
        gl.mode(0x4d, [0; 4]);
        gl.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
    }
    gl.disable(VERTEX_PROGRAM_ARB);
}

/// The draw functions PartTriMesh::Draw's switch calls, by address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawFn {
    /// : path 2.
    Fun4a3a00,
    RenderLightMappedBumpSpecular,
    RenderLightMappedBumpDiffuse,
    RenderBumpMapped,
    RenderEmlm,
    RenderNv1xEmlm,
    /// RenderEnvironmentMapped(renderable, 0, 0): path 10.
    RenderEnvironmentMapped,
    RenderLightMapped,
    RenderLightMappedNoShaders,
    RenderNormalMapped,
    Fun49fcc0,
    /// The VP wrappers, (primitive, part): RenderFlatVP (1), RenderEMLMVP (8), RenderEnvironmentMappedVP (0xb),
    /// RenderLightmappedVP (0xd).
    RenderFlatVp,
    RenderEmlmVp,
    RenderEnvironmentMappedVp,
    RenderLightmappedVp,
}

impl DrawFn {
    pub fn address(self) -> u32 {
        match self {
            DrawFn::Fun4a3a00 => 0x004a_3a00,
            DrawFn::RenderLightMappedBumpSpecular => 0x0049_eb30,
            DrawFn::RenderLightMappedBumpDiffuse => 0x0049_dd60,
            DrawFn::RenderBumpMapped => 0x004a_4390,
            DrawFn::RenderEmlm => 0x004a_1870,
            DrawFn::RenderNv1xEmlm => 0x004a_1c00,
            DrawFn::RenderEnvironmentMapped => 0x004a_1070,
            DrawFn::RenderLightMapped => 0x0049_d0f0,
            DrawFn::RenderLightMappedNoShaders => 0x0049_d340,
            DrawFn::RenderNormalMapped => 0x004a_59c0,
            DrawFn::Fun49fcc0 => 0x0049_fcc0,
            DrawFn::RenderFlatVp => 0x004a_7220,
            DrawFn::RenderEmlmVp => 0x004a_7710,
            DrawFn::RenderEnvironmentMappedVp => 0x004a_7590,
            DrawFn::RenderLightmappedVp => 0x004a_7470,
        }
    }

    /// The function a path's case calls, and whether it takes (primitive, part) rather than the renderable.
    pub fn for_path(path: u32) -> Option<DrawFn> {
        Some(match path {
            1 => DrawFn::RenderFlatVp,
            2 => DrawFn::Fun4a3a00,
            3 => DrawFn::RenderLightMappedBumpSpecular,
            4 => DrawFn::RenderLightMappedBumpDiffuse,
            5 => DrawFn::RenderBumpMapped,
            7 => DrawFn::RenderEmlm,
            8 => DrawFn::RenderEmlmVp,
            9 => DrawFn::RenderNv1xEmlm,
            10 => DrawFn::RenderEnvironmentMapped,
            0xb => DrawFn::RenderEnvironmentMappedVp,
            0xc => DrawFn::RenderLightMapped,
            0xd => DrawFn::RenderLightmappedVp,
            0xe => DrawFn::RenderLightMappedNoShaders,
            0xf => DrawFn::RenderNormalMapped,
            0x10 => DrawFn::Fun49fcc0,
            _ => return None,
        })
    }

    pub fn takes_part(self) -> bool {
        matches!(self, DrawFn::RenderFlatVp | DrawFn::RenderEmlmVp | DrawFn::RenderEnvironmentMappedVp | DrawFn::RenderLightmappedVp)
    }
}

/// The globals PartTriMesh::Draw reads and writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawGlobals {
    /// (1 in the file, never written): every part is asked ShouldRender.
    pub always_ask: u32,
    /// : Force sight.
    pub force_sight: bool,
    /// : the scene being drawn.
    pub drawing: u32,
    /// (1: the ARB vertex programs loaded).
    pub arb_programs: u32,
    /// : the shell's vertex program.
    pub shell_program: u32,
    pub time: u32,
    /// : shells drawn (one more each).
    pub shells: u32,
    /// : triangles drawn by the shells (`count / 3` each list).
    pub triangles: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellNode {
    pub mode: u32,
    pub counts: Vec<i32>,
    pub indices: Vec<u32>,
    pub extra_count: u32,
    pub extra_indices: u32,
    pub extra_19c: u32,
}

/// Everything PartTriMesh::Draw asks of the part, its node, material, mesh, Gob and primitive, and the functions it
/// calls.
pub trait TriMeshHost: Primitive + HoloHost {
    type Gob: SightGob;
    /// The part's dispatch table.
    fn part_vf_4c(&mut self) -> u32;
    /// The part's Gob.
    fn gob(&mut self) -> u32;
    /// The Gob's virtuals, for a Gob address the part gave.
    fn sight_gob(&mut self, gob: u32) -> Option<Self::Gob>;
    fn should_render(&mut self) -> bool;
    /// MdlNode::AsMdlNodeTriMesh on the part's node (+4): the mesh.
    fn as_tri_mesh(&mut self) -> u32;
    fn has_bump_map(&mut self) -> bool;
    fn has_bumpy_shiny_map(&mut self) -> bool;
    /// MdlNodeTriMesh::HasTangentBases on the mesh.
    fn has_tangent_bases(&mut self, mesh: u32) -> bool;
    fn part_vf_90(&mut self);
    fn part_vf_88(&mut self);
    fn part_vf_8c(&mut self);
    fn part_vf_94(&mut self);
    /// The primitive's dispatch table.
    fn primitive_vf_18(&mut self);
    /// (the path: render_states.rs `draw_path`).
    fn draw_path(&mut self) -> u32;
    /// The part's byte (the hologram flag).
    fn hologram_flag(&mut self) -> bool;
    /// AurNV2xLevelShadersAvailable.
    fn nv2x(&mut self) -> bool;
    /// The mesh's byte.
    fn mesh_byte_190(&mut self, mesh: u32) -> bool;
    fn mesh_shorts(&mut self, mesh: u32) -> (i16, i16);
    /// A draw function of the switch: (renderable or primitive, and the other arguments).
    fn draw(&mut self, function: DrawFn, args: &[u32]);
    /// The primitive itself, for the VP wrappers and RenderBumpmapFallback.
    fn primitive(&mut self) -> u32;
    /// The part itself.
    fn part(&mut self) -> u32;
    /// RenderBumpmapFallback(primitive): a call of its own.
    fn bump_fallback(&mut self, primitive: u32);
    /// : a call of its own.
    fn hologram(&mut self, path: u32, renderable: u32);
    /// aurATIFragmentShadersBumpMapAvailable.
    fn ati_bump_map(&mut self) -> bool;
    /// AurBumpyShinyAvailable.
    fn bumpy_shiny(&mut self) -> bool;
    /// The Gob's float (ApplyBumpedOutShell's bump), as bits.
    fn gob_bump(&mut self, gob: u32) -> u32;
    /// The renderable's +4 (the node data).
    fn shell_node(&mut self, renderable: u32) -> ShellNode;
    /// (glProgramEnvParameter4fARB) with four floats.
    fn program_env(&mut self, target: u32, index: u32, value: [u32; 4]);
    fn bind_material_texture(&mut self);
    /// The material's int (its blending's count).
    fn material_2c(&mut self) -> i32;
    fn set_blending_mode(&mut self, mode: u32);
    fn draw_elements(&mut self, mode: u32, count: u32, offset: u32, indices: u32);
}

/// PartTriMesh::Draw.
pub fn tri_mesh_draw<H: TriMeshHost + PartGl>(h: &mut H, g: &mut DrawGlobals, colours: &mut SightColours) {
    if g.always_ask == 0 && h.part_vf_4c() == 0 && h.gob() != 0 {
        return;
    }
    if !h.should_render() {
        return;
    }
    let mesh = h.as_tri_mesh();
    let _ = h.has_bump_map();
    let _ = h.has_bumpy_shiny_map();
    let _ = h.has_tangent_bases(mesh);
    h.part_vf_90();
    h.part_vf_88();
    h.primitive_vf_18();
    let path = h.draw_path();
    if h.hologram_flag() && h.nv2x() {
        if !h.mesh_byte_190(mesh) {
            let r = h.renderable();
            h.hologram(path, r);
        }
    } else {
        match path {
            0 => {
                let gob = h.gob();
                if g.force_sight {
                    let mut sight = h.sight_gob(gob);
                    force_sight(sight.as_mut(), SIGHT_FLAT.0, SIGHT_FLAT.1, [0; 4], false, g.time, h, colours);
                    let r = h.renderable();
                    h.render_flat(r);
                    h.mode(0x4a, [0; 4]);
                    h.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
                    h.depth_mask(1);
                } else {
                    if gob != 0 {
                        let tinted = h.sight_gob(gob).is_some_and(|mut s| s.tinted());
                        if tinted && h.ati_bump_map() {
                            let [r, gg, b] = h.sight_gob(gob).map_or([0; 3], |mut s| s.tint_colour());
                            colours.tint = [r, gg, b, 1.0f32.to_bits()];
                            h.mode(0x4e, [0; 4]);
                        }
                    }
                    let r = h.renderable();
                    h.render_flat(r);
                    let gob = h.gob();
                    if gob != 0 && h.sight_gob(gob).is_some_and(|mut s| s.tinted()) {
                        h.mode(0, [0; 4]);
                    }
                }
            }
            6 => {
                let p = h.primitive();
                h.bump_fallback(p);
            }
            0x10 => {
                let (a, b) = h.mesh_shorts(mesh);
                let r = h.renderable();
                h.draw(DrawFn::Fun49fcc0, &[r, (i32::from(a) - 1) as u32, i32::from(b) as u32]);
            }
            _ => match DrawFn::for_path(path) {
                Some(f) if f.takes_part() => {
                    let (p, part) = (h.primitive(), h.part());
                    h.draw(f, &[p, part]);
                }
                Some(DrawFn::RenderEnvironmentMapped) => {
                    let r = h.renderable();
                    h.draw(DrawFn::RenderEnvironmentMapped, &[r, 0, 0]);
                }
                Some(f) => {
                    let r = h.renderable();
                    h.draw(f, &[r]);
                }
                None => {}
            },
        }
    }
    // The bumped-out shell.
    if h.bumpy_shiny() {
        let gob = h.gob();
        if gob != 0 && f32::from_bits(h.gob_bump(gob)) != 0.0 && g.drawing != 0 {
            g.shells = g.shells.wrapping_add(1);
            let r = h.renderable();
            let node = h.shell_node(r);
            h.enable(VERTEX_PROGRAM_ARB);
            let bump = x87_float(h.gob_bump(gob));
            if g.arb_programs != 0 {
                h.program_env(VERTEX_PROGRAM_ARB, 0xc, [bump, 0, 0, 1.0f32.to_bits()]);
            }
            let part = h.part();
            h.enable_program(g.shell_program, part, 0);
            h.bind_material_texture();
            if h.material_2c() > 1 {
                h.set_blending_mode(1);
            }
            if g.force_sight {
                let mut sight = h.sight_gob(gob);
                force_sight(sight.as_mut(), SIGHT_FLAT.0, SIGHT_FLAT.1, [0; 4], false, g.time, h, colours);
            }
            for (i, &count) in node.counts.iter().enumerate() {
                h.draw_elements(node.mode, count as u32, 0, node.indices.get(i).copied().unwrap_or(0));
                g.triangles = g.triangles.wrapping_add(count / 3);
            }
            if node.mode == 4 && node.extra_count != 0 {
                h.draw_elements(3, node.extra_count, node.extra_19c, node.extra_indices);
            }
            if g.force_sight {
                h.mode(0x4a, [0; 4]);
                h.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
                h.depth_mask(1);
            }
            h.blend_func(BLEND_TABLE[0], BLEND_TABLE[1]);
            h.depth_mask(1);
            h.disable(VERTEX_PROGRAM_ARB);
        }
    }
    h.part_vf_8c();
    h.part_vf_94();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);
    impl PartGl for Log {
        fn blend_func(&mut self, s: u32, d: u32) {
            self.0.push(format!("blend {s:#x} {d:#x}"));
        }
        fn depth_mask(&mut self, f: u32) {
            self.0.push(format!("depth {f}"));
        }
        fn enable(&mut self, c: u32) {
            self.0.push(format!("enable {c:#x}"));
        }
        fn disable(&mut self, c: u32) {
            self.0.push(format!("disable {c:#x}"));
        }
        fn mode(&mut self, m: u32, _: [u32; 4]) {
            self.0.push(format!("mode {m:#x}"));
        }
        fn render_flat(&mut self, r: u32) {
            self.0.push(format!("flat {r:#x}"));
        }
    }

    #[test]
    fn force_sight_follows_expected() {
        let colour = [0.2f32, 0.4, 0.6, 1.0].map(f32::to_bits);
        let lit = GobSight { highlighted: true, highlight_colour: colour, ..GobSight::default() };
        let s = force_sight_state(Some(lit), 0x32, 0x38, [1, 2, 3, 4], false, 0);
        assert_eq!((s.blend, s.mode, s.textures, s.tint), (Some((ONE, ONE_MINUS_SRC_ALPHA)), 0x32, [1, 2, 3, 4], None));
        assert_eq!(&s.colour[..3], &colour[..3]);
        assert_eq!(f32::from_bits(s.colour[3]), pulse(0), "time 0: sin(0) * 0.25 + 0.75");
        assert_eq!(pulse(0), 0.75);
        // byte 64 (time 512): sin(1.5769564) is about 1.
        assert!((pulse(512) - 1.0).abs() < 1e-4, "{}", pulse(512));
        // The byte wraps: 256 * 8 ms is the period.
        assert_eq!(pulse(2048 + 100), pulse(100));
        let grey = force_sight_state(Some(GobSight { translucent: true, ..GobSight::default() }), 0x32, 0x38, [0; 4], false, 0);
        assert_eq!((grey.blend, grey.mode, f32::from_bits(grey.colour[3])), (Some((SRC_ALPHA, ONE_MINUS_SRC_ALPHA)), 0x38, 0.75));
        let kept = force_sight_state(Some(GobSight { translucent: true, ..GobSight::default() }), 0x32, 0x38, [0; 4], true, 0);
        assert_eq!(kept.blend, None);
        let none = force_sight_state(None, 0x34, 0x3a, [0; 4], false, 0);
        assert_eq!((none.blend, none.mode, none.colour, none.tint), (None, 0x3a, [0, 0, 0, 1.0f32.to_bits()], None));
        let tint = GobSight { tinted: true, tint_colour: [1, 2, 3], ..GobSight::default() };
        let s = force_sight_state(Some(tint), 0x32, 0x38, [0; 4], false, 0);
        assert_eq!((s.mode, s.tint), (0x5c, Some([1, 2, 3, 1.0f32.to_bits()])));
        assert_eq!(force_sight_state(Some(tint), 0x34, 0x3a, [0; 4], false, 0).mode, 0x5e, "a tinted environment-mapped part");
        assert_eq!(force_sight_state(Some(tint), 0x37, 0x4a, [0; 4], false, 0).mode, 0x5c, "0x6e and up");
        assert_eq!(force_sight_state(Some(tint), 0x37, 0x49, [0; 4], false, 0).mode, 0x6d);
        // A signalling NaN in the colour comes back quiet (fld / fstp).
        assert_eq!(x87_float(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(x87_float(0x7f80_0000), 0x7f80_0000);
        // A creature's Gob: highlighted unless a droid (racial type 5), set; a door only.
        assert!(GobSight::creature(100, 6).highlighted && !GobSight::creature(100, 5).highlighted);
        assert!(GobSight::creature(0, 5).translucent && GobSight::door().translucent && !GobSight::door().highlighted);
    }

    struct Prim(u32, u32);
    impl Primitive for Prim {
        fn renderable(&mut self) -> u32 {
            self.0
        }
        fn part_gob(&mut self) -> u32 {
            self.1
        }
    }

    #[test]
    fn bump_fallback_follows_expected() {
        let mut log = Log::default();
        let mut colours = SightColours::default();
        bump_fallback(&mut Prim(0x55, 0), |_| None::<GobSight>, false, 0, &mut log, &mut colours);
        assert_eq!(log.0, ["disable 0xbc0", "blend 0x1 0x0", "flat 0x55", "blend 0x302 0x303", "enable 0xbc0"]);
        let mut log = Log::default();
        bump_fallback(&mut Prim(0x55, 9), |g| (g == 9).then(GobSight::door), true, 0, &mut log, &mut colours);
        assert_eq!(log.0, ["blend 0x302 0x303", "mode 0x38", "flat 0x55", "mode 0x4a", "blend 0x302 0x303", "depth 1"]);
    }

    struct Holo(Vec<String>);
    impl HoloHost for Holo {
        fn renderable_part(&mut self, r: u32) -> u32 {
            r + 1
        }
        fn allocate(&mut self, size: u32) -> u32 {
            self.0.push(format!("new {size:#x}"));
            0x1000
        }
        fn construct(&mut self, block: u32, _text: u32, word: u32) -> u32 {
            self.0.push(format!("vp {block:#x} {word}"));
            block
        }
        fn enable_program(&mut self, p: u32, part: u32, flag: u32) {
            self.0.push(format!("enable {p:#x} {part:#x} {flag}"));
        }
    }

    /// : the program built once per class, mode 0x4b and (ONE, SRC_ALPHA), or 0x4c and (SRC_ALPHA
    /// ONE) in Force sight; a path with no class draws nothing.
    #[test]
    fn the_hologram_draw() {
        let mut programs = HoloPrograms::default();
        let selectors = HoloSelectors { words: [10, 11, 12, 13, 14, 15] };
        let mut host = Holo(Vec::new());
        let mut log = Log::default();
        hologram(0xd, 0x40, false, &mut programs, &selectors, &mut host, &mut log);
        assert_eq!(log.0, ["enable 0x8620", "disable 0x8620"]);
        assert!(host.0.is_empty());
        hologram(1, 0x40, false, &mut programs, &selectors, &mut host, &mut log);
        hologram(0xb, 0x40, true, &mut programs, &selectors, &mut host, &mut log);
        assert_eq!(host.0, ["new 0x201c", "vp 0x1000 10", "enable 0x1000 0x41 0", "enable 0x1000 0x41 0"]);
        assert_eq!(
            log.0[2..],
            [
                "enable 0x8620", "mode 0x4b", "blend 0x1 0x302", "flat 0x40", "mode 0x4d", "blend 0x302 0x303", "disable 0x8620",
                "enable 0x8620", "mode 0x4c", "blend 0x302 0x1", "flat 0x40", "mode 0x4d", "blend 0x302 0x303", "disable 0x8620",
            ]
        );
        assert_eq!((programs.built, programs.programs[0]), (0x20, 0x1000));
        assert_eq!(holo_slot(5), holo_slot(6));
        assert_eq!(holo_slot(0xf), Some((8, 2)));
    }

    #[test]
    fn gob_sight_creature_with_colour_and_pulsed_highlight_match_force_sight_state() {
        // None override matches vanilla GobSight::creature identically.
        assert_eq!(GobSight::creature_with_colour(50, 6, None), GobSight::creature(50, 6));
        assert_eq!(GobSight::creature_with_colour(100, 6, None), GobSight::creature(100, 6));

        // Custom purple override sets highlight_colour and pulsed_highlight matches force_sight_state bit-for-bit.
        let purple = [0.64f32, 0.10, 1.0, 0.85];
        let gob = GobSight::creature_with_colour(50, 6, Some(purple));
        assert!(gob.highlighted && gob.translucent);
        for time_ms in [0u32, 256, 512, 1024] {
            let s = force_sight_state(Some(gob), SIGHT_FLAT.0, SIGHT_FLAT.1, [0; 4], false, time_ms);
            let pulsed = gob.pulsed_highlight(time_ms).expect("highlighted creature");
            assert_eq!(pulsed.map(f32::to_bits), s.colour, "pulsed_highlight must match force_sight_state at t={time_ms}");
        }

        // Droid (race == 5) remains non-highlighted even if an override colour is passed.
        let droid = GobSight::creature_with_colour(50, 5, Some(purple));
        assert!(!droid.highlighted && droid.translucent);
        assert_eq!(droid.pulsed_highlight(512), None);
        assert_eq!(GobSight::door().pulsed_highlight(512), None);
    }
}
