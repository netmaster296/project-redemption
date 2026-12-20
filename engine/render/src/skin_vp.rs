//! What the draw does, in the game's order:
//!
//! - **Gates.** The node's word (its vertex count) must be set; a hologram part whose mesh is
//! marked `hologram_donotdraw` draws nothing.
//! - **The leaf** ([`Leaf`]): the bumpy-shiny pass (bump map, bumpy-shiny map, tangent bases
//! AurBumpyShinyAvailable); three branches that need getATIFragmentShadersDisabled (false on the reference: the
//! bump with per-light passes, the "linear texture" one, the bump lights); else an environment-mapped skin
//! (the Gob's or Material::HasEnvMap: GetSkinCubeMapVP or GetSkinSphereMapVP, then
//! RenderEnvironmentMapped(renderable, 1, AurATIValidate)) or the plain one ( program, the fog by
//! hand through mode 3 when the scene fogs, Force sight through with 0x32 and 0x38, the hologram's
//! 0x4b / 0x4c).
//! - **End.** glBindProgramARB(0x8620, 0) and GL_VERTEX_PROGRAM_ARB off.

use crate::arb_dispatch::x87_float;
use crate::skin::{M3, Part, Q, V3, axes, inverse_chain, qmul, rotate};

/// GL_VERTEX_PROGRAM_ARB.
pub const VERTEX_PROGRAM: u32 = 0x8620;
/// GL_FRAGMENT_PROGRAM_ARB.
pub const FRAGMENT_PROGRAM: u32 = 0x8804;
pub const CAPS: [u32; 20] =
    [0xbe2, 0xbc0, 0xb60, 0xb44, 0xde1, 0xb50, 0xc60, 0xc61, 0xc62, 0x8620, 0xb90, 0xb71, 0x8513, 0xba1, 0, 0xb63, 0xb64, 0xb62, 0xb66, 0x809d];
/// glBlendFunc's factors: SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ZERO,...
pub const BLEND: [u32; 8] = [0x302, 0x303, 1, 0, 0x300, 0x306, 0x305, 0x304];
/// The client-state table: TEXTURE_COORD_ARRAY, NORMAL_ARRAY, COLOR_ARRAY, VERTEX_ARRAY,... and the NV
/// vertex attribute arrays 0x865c..0x865f.
pub const CLIENT: [u32; 12] = [0x8078, 0x8075, 0x8076, 0x8074, 0x8651, 0x8653, 0x8654, 0x8655, 0x865c, 0x865d, 0x865e, 0x865f];

/// Vertex program slot identifiers for skinned meshes.
pub mod text {
    /// ARB vertex program slot: plain skin.
    pub const PLAIN: u32 = 0x009f_a368;
    /// ARB vertex program slot: hologram skin (texcoord[1] = (sqrt(x^2 + z^2), z) in camera frame).
    pub const HOLO: u32 = 0x00a0_36a8;
    /// ARB vertex program slot: cube-environment-mapped skin.
    pub const CUBE: u32 = 0x009f_b620;
    /// Legacy NV vertex program slot: sphere-mapped skin.
    pub const SPHERE_NV: u32 = 0x00a0_c060;
    /// Legacy NV vertex program slot: cube-mapped skin.
    pub const CUBE_NV: u32 = 0x00a0_c830;
    /// Legacy NV vertex program slot: plain skin.
    pub const PLAIN_NV: u32 = 0x00a0_8cb0;
    /// `!!VP1.0`, the plain skin of (0 in the image: never built).
    pub const PLAIN_NV2: u32 = 0x00a0_9a18;
    /// The bump draws' texts (the ATI-disabled branches): ARB, then NV.
    pub const BUMP_LIGHTS: u32 = 0x009f_dd78;
    pub const BUMP_LIGHTS_NV: u32 = 0x00a0_ae28;
    pub const LINEAR: u32 = 0x009f_f608;
    pub const BUMP_PASS: u32 = 0x009f_cec8;
    pub const BUMP_PASS_NV: u32 = 0x00a0_a560;
    /// The fog pass of the per-light bump branch.
    pub const FOG_PASS: u32 = 0x009f_aed8;
}

/// _ftol2_sse as the game takes it on an SSE2 CPU (cvttsd2si): truncation, 0x80000000 for a NaN or out of range.
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x <= -2_147_483_649.0 { i32::MIN } else { x as i32 }
}

pub(crate) fn f(bits: u32) -> f32 {
    f32::from_bits(bits)
}

pub(crate) fn b(x: f32) -> u32 {
    x.to_bits()
}

/// A call RenderSkinnedVP (or a builder) makes, with what identifies it; the host answers it. The opengl32 imports
/// the extension pointers, the mode pointer and the callees, each as the engine passes them (floats as bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Enable(u32),
    Disable(u32),
    /// glBlendFunc.
    BlendFunc(u32, u32),
    /// glDepthMask.
    DepthMask(u32),
    PushAttrib(u32),
    PopAttrib,
    EnableClientState(u32),
    DisableClientState(u32),
    /// glFogfv with the three floats it is given, glFogf.
    Fogfv(u32, [u32; 3]),
    Fogf(u32, u32),
    /// : glProgramEnvParameter4fARB(target, index, x, y, z, w).
    ProgramEnv(u32, u32, [u32; 4]),
    /// : glProgramEnvParameter4fvARB(target, index, the four floats).
    ProgramEnvFv(u32, u32, [u32; 4]),
    /// : glActiveTextureARB.
    ActiveTexture(u32),
    /// : glDisableVertexAttribArrayARB.
    DisableAttrib(u32),
    /// : glBindProgramARB.
    BindProgram(u32, u32),
    /// : the fragment state (arb_dispatch.rs on the reference).
    Mode(u32, [u32; 4]),
    /// and : the combiner colours (the three floats it points at).
    Colour([u32; 3], u32),
    Colour2([u32; 3], u32),
    /// The renderable's dispatch table.
    RenderableVf18(u32),
    /// The owner's (renderable +8) dispatch table : answers the part.
    OwnerPart(u32),
    /// The part's dispatch table : answers the object whose is the Gob Force sight is given.
    PartVf2c(u32),
    /// The part's dispatch table (the world position and orientation through two pointers).
    PartTransform(u32),
    HasBumpMap(u32),
    HasBumpyShinyMap(u32),
    HasEnvMap(u32),
    BindTexture0(u32),
    IsLinear(u32),
    HasTangentBases(u32),
    BumpyShinyAvailable,
    AtiFragmentShadersDisabled,
    Nv2xShaders,
    AtiValidate,
    MultiTexture,
    ArbFragmentProgram,
    New(u32),
    /// VertexProgram::VertexProgram on a block: (block, text, word).
    VpConstruct(u32, u32, u32),
    /// VertexProgram::Enable: (program, part, lights).
    VpEnable(u32, u32, u32),
    RenderFlat(u32),
    RenderEnvironmentMapped(u32, u32, u32),
    /// : Force sight's state (part_draw.rs `force_sight`).
    ForceSight(u32, u32, u32),
    /// LightManager::GetBumpMapLights on the scene's light manager; CExoArrayList<int>::List
    /// copying the list it answers into a local; CExoArrayList::allocate freeing that local.
    BumpMapLights(u32),
    CopyLights(u32),
    FreeLights,
    /// The bump texture's dispatch table (three floats through a pointer) and (a float).
    BumpSpecular(u32),
    BumpShininess(u32),
    /// The environment texture's dispatch table (a cube map).
    IsCube(u32),
    SceneVf128(u32),
    LightsVf2c(u32),
    LightsVf30(u32),
    // RenderSkinnedVPBlur and DrawBumpedOutShellVP (skin_blur.rs).
    FrontFace(u32),
    /// : glActiveTextureARB (the shell's unit 0).
    ActiveTextureArb(u32),
    ShellTexture(u32),
    SetBlendingMode(u32, u32),
    /// The part's object: its dispatch table +8 answers the renderable (no arguments).
    Holder(u32),
}

/// What the draw asks of the game: the calls and the memory it reads (part, node, material, Gob, lights, scene).
pub trait SkinVpHost {
    fn call(&mut self, c: Call) -> u32;
    /// [`Call::PartTransform`]'s results: the position and orientation (w first) as bits.
    fn transform(&mut self) -> ([u32; 3], [u32; 4]);
    /// [`Call::BumpSpecular`]'s three floats.
    fn specular(&mut self) -> [u32; 3];
    /// [`Call::CopyLights`]'s list: the light pointers.
    fn lights(&mut self) -> Vec<u32>;
    fn dword(&mut self, at: u32) -> u32;
    fn word(&mut self, at: u32) -> u16;
    fn byte(&mut self, at: u32) -> u8;
    fn write_byte(&mut self, at: u32, value: u8);
    /// The leaf the draw took.
    fn leaf(&mut self, _leaf: Leaf) {}
}

/// A static CExoArrayList of the bone walk:
/// the buffer as allocated (leftovers past the count stay; a grow to 16 or twice the size fills the new buffer with
/// zeros, the orientations with (1, 0, 0, 0), and copies the counted entries).
#[derive(Clone, Debug, PartialEq)]
pub struct WalkList<T: Copy> {
    pub buffer: Vec<T>,
    pub count: i32,
}

impl<T: Copy> Default for WalkList<T> {
    fn default() -> Self {
        WalkList { buffer: Vec::new(), count: 0 }
    }
}

impl<T: Copy> WalkList<T> {
    fn add(&mut self, value: T, fill: T) {
        if self.count as usize == self.buffer.len() {
            let alloc = if self.buffer.is_empty() { 0x10 } else { self.buffer.len() * 2 };
            let mut grown = vec![fill; alloc];
            grown[..self.count.max(0) as usize].copy_from_slice(&self.buffer[..self.count.max(0) as usize]);
            self.buffer = grown;
        }
        self.buffer[self.count as usize] = value;
        self.count += 1;
    }

    /// Entry `i` of the buffer: what the slot loop reads (counted or left over). Past the buffer the engine reads the
    /// heap beyond the block: None here.
    pub fn get(&self, i: usize) -> Option<T> {
        self.buffer.get(i).copied()
    }
}

/// The static bone lists RenderSkinnedVP fills and reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneCache {
    pub positions: WalkList<V3>,
    pub orientations: WalkList<Q>,
}

impl BoneCache {
    /// : each node's accumulated frame, pushed
    /// before its children (the node's position turned and added, its orientation times the accumulated one).
    pub fn walk(&mut self, h: &mut impl SkinVpHost, part: u32, position: V3, orientation: Q) {
        let p = read_v3(h, part + 8);
        let q = read_q(h, part + 0x14);
        let turned = rotate(orientation, p);
        let position = [turned[0] + position[0], turned[1] + position[1], turned[2] + position[2]];
        let orientation = qmul(q, orientation);
        self.positions.add(position, [0.0; 3]);
        self.orientations.add(orientation, [1.0, 0.0, 0.0, 0.0]);
        let n = h.dword(part + 0x34) as i32;
        let children = h.dword(part + 0x30);
        for k in 0..n.max(0) as u32 {
            let child = h.dword(children.wrapping_add(4 * k));
            self.walk(h, child, position, orientation);
        }
    }
}

pub(crate) fn read_v3(h: &mut impl SkinVpHost, at: u32) -> V3 {
    [f(h.dword(at)), f(h.dword(at + 4)), f(h.dword(at + 8))]
}

pub(crate) fn read_q(h: &mut impl SkinVpHost, at: u32) -> Q {
    [f(h.dword(at)), f(h.dword(at + 4)), f(h.dword(at + 8)), f(h.dword(at + 12))]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selectors {
    pub bdb4: u32,
    pub bdbc: u32,
    pub bdc4: u32,
    pub bdc8: u32,
    pub bdcc: u32,
    pub bac0: u32,
    pub bd88: u32,
}

/// The globals the draw reads and writes.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinVpGlobals {
    /// : the guards of the lazily built statics (1, 2 the bone lists; 4 to 0x4000 the programs).
    pub built: u32,
    /// The programs of the guards 4 down to 0x4000: index k - 2 for the bit 1 << k.
    pub programs: [u32; 13],
    pub skin_programs: [u32; 4],
    pub bumpy_programs: [u32; 3],
    pub selectors: Selectors,
    /// (1: the ARB vertex programs loaded).
    pub arb: u32,
    /// : Force sight.
    pub force_sight: u8,
    /// (0 in the image).
    pub nv_plain: u32,
    pub bumpy_on: u32,
    pub nv2x_on: u32,
    pub bump_on: u32,
    pub bumpy_pass: u32,
    pub base_pass: u32,
    pub diffuse_on: u32,
    pub specular_on: u32,
    pub diffuse_scale: u32,
    pub specular_scale: u32,
    pub scene: u32,
    pub camera: u32,
    /// : the texture unit the GL helpers think is active.
    pub unit: u32,
    pub cache: BoneCache,
    /// RenderSkinnedVPBlur's and DrawBumpedOutShellVP's statics (skin_blur.rs).
    pub blur: crate::skin_blur::BlurStatics,
    pub shell: crate::skin_blur::ShellStatics,
    /// (0.1 in the image): the step the blur divides the Gob's motion by (twice it).
    pub frame_time: u32,
}

impl Default for SkinVpGlobals {
    /// The image's values.
    fn default() -> Self {
        SkinVpGlobals {
            built: 0,
            programs: [0; 13],
            skin_programs: [0; 4],
            bumpy_programs: [0; 3],
            selectors: Selectors::default(),
            arb: 1,
            force_sight: 0,
            nv_plain: 0,
            bumpy_on: 1,
            nv2x_on: 1,
            bump_on: 1,
            bumpy_pass: 1,
            base_pass: 1,
            diffuse_on: 1,
            specular_on: 1,
            diffuse_scale: 1.0f32.to_bits(),
            specular_scale: 1.0f32.to_bits(),
            scene: 0,
            camera: 0,
            unit: 0,
            cache: BoneCache::default(),
            blur: crate::skin_blur::BlurStatics::default(),
            shell: crate::skin_blur::ShellStatics::default(),
            frame_time: 0.1f32.to_bits(),
        }
    }
}

impl SkinVpGlobals {
    /// The address of the program a guard bit builds.
    pub fn program_address(bit: u32) -> u32 {
        0x00a7_bb74 - 4 * (bit.trailing_zeros() - 2)
    }

    fn program(&self, bit: u32) -> u32 {
        self.programs[(bit.trailing_zeros() - 2) as usize]
    }

    /// The lazy build: once per guard bit, `new(0x201c)` and VertexProgram::VertexProgram(text, word) on it.
    fn build(&mut self, h: &mut impl SkinVpHost, bit: u32, text: u32, word: u32) -> u32 {
        if self.built & bit == 0 {
            self.built |= bit;
            let block = h.call(Call::New(0x201c));
            let p = if block == 0 { 0 } else { h.call(Call::VpConstruct(block, text, word)) };
            self.programs[(bit.trailing_zeros() - 2) as usize] = p;
        }
        self.program(bit)
    }
}

/// : builds the plain skin program and the hologram one
/// while they are 0 (a failed allocation is tried again next time) and answers the one the byte asks for.
pub fn skin_program(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, hologram: u8) -> u32 {
    if g.skin_programs[0] == 0 {
        let block = h.call(Call::New(0x201c));
        g.skin_programs[0] = if block == 0 {
            0
        } else {
            let t = if g.arb != 0 { text::PLAIN } else { text::PLAIN_NV };
            h.call(Call::VpConstruct(block, t, g.selectors.bdb4))
        };
    }
    if g.skin_programs[1] == 0 {
        let block = h.call(Call::New(0x201c));
        g.skin_programs[1] = if block == 0 {
            0
        } else {
            let t = if g.arb != 0 { text::HOLO } else { text::PLAIN_NV };
            h.call(Call::VpConstruct(block, t, g.selectors.bdb4))
        };
    }
    if hologram != 0 { g.skin_programs[1] } else { g.skin_programs[0] }
}

pub fn sphere_map_program(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals) -> u32 {
    if g.skin_programs[2] == 0 {
        let block = h.call(Call::New(0x201c));
        g.skin_programs[2] = if block == 0 { 0 } else { h.call(Call::VpConstruct(block, text::SPHERE_NV, g.selectors.bdc8)) };
    }
    g.skin_programs[2]
}

pub fn cube_map_program(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals) -> u32 {
    if g.skin_programs[3] == 0 {
        let block = h.call(Call::New(0x201c));
        g.skin_programs[3] = if block == 0 {
            0
        } else {
            let t = if g.arb != 0 { text::CUBE } else { text::CUBE_NV };
            h.call(Call::VpConstruct(block, t, g.selectors.bdcc))
        };
    }
    g.skin_programs[3]
}

/// One bone's three env rows: `(m[r], m[r + 3], m[r + 6], p[r])` (skin.rs `vp_bone_rows`) through the FPU.
pub(crate) fn bone_rows(position: V3, m: &M3) -> [[u32; 4]; 3] {
    crate::skin::vp_bone_rows(position, m).map(|row| row.map(|x| x87_float(b(x))))
}

/// The frame of one bone slot from the cached walk: the inverse chain (`inv`) folded into the node's walk frame,
/// its tbone and qbone. Returns the position and the matrix.
pub fn bone_frame(inv: (V3, Q), walk_position: V3, walk_orientation: Q, tbone: V3, qbone: Q) -> (V3, M3) {
    let (inv_p, inv_q) = inv;
    let t = rotate(walk_orientation, tbone);
    let t = rotate(inv_q, t);
    let p = rotate(inv_q, walk_position);
    let p = [p[0] + inv_p[0], p[1] + inv_p[1], p[2] + inv_p[2]];
    // operator*: b + a, component by component.
    let position = [t[0] + p[0], t[1] + p[1], t[2] + p[2]];
    let q = qmul(qbone, qmul(walk_orientation, inv_q));
    (position, axes(q))
}

/// The skin part's chain to the root as the engine reads it: index 0 the
/// part, each next one its parent.
pub(crate) fn chain(h: &mut impl SkinVpHost, part: u32) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut cur = part;
    loop {
        let parent = h.dword(cur + 0x3c);
        let i = parts.len();
        parts.push(Part { position: read_v3(h, cur + 8), orientation: read_q(h, cur + 0x14), parent: (parent != 0).then_some(i + 1), children: vec![] });
        if parent == 0 || parts.len() > 0x10000 {
            break;
        }
        cur = parent;
    }
    parts
}

/// Which leaf of RenderSkinnedVP a part takes (after the gates and the bones).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaf {
    /// Bump map, bumpy-shiny map, tangent bases, AurBumpyShinyAvailable and : the bump pass
    /// and the base pass, under glPushAttrib(0x6040).
    BumpyShiny,
    /// Bump map, getATIFragmentShadersDisabled, tangent bases, NV2x, : a pass per
    /// light then the base and the fog passes.
    BumpPerLight,
    Linear,
    BumpLights,
    /// The Gob's environment map or the material's: GetSkinCubeMapVP / GetSkinSphereMapVP
    /// RenderEnvironmentMapped(renderable, 1, AurATIValidate).
    Environment,
    /// Everything else: program and RenderFlat.
    Plain,
}

/// The answers the leaf's tests ask (the material's, the node's and the card's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeafInputs {
    pub bump_map: bool,
    pub bumpy_shiny_map: bool,
    pub tangent_bases: bool,
    pub linear: bool,
    pub env_map: bool,
    pub bumpy_shiny_available: bool,
    pub ati_disabled: bool,
    pub nv2x: bool,
}

pub fn leaf(i: LeafInputs) -> Leaf {
    if i.bump_map && i.bumpy_shiny_map && i.tangent_bases && i.bumpy_shiny_available {
        Leaf::BumpyShiny
    } else if i.bump_map && i.ati_disabled && i.tangent_bases && i.nv2x {
        Leaf::BumpPerLight
    } else if i.linear && i.ati_disabled && i.nv2x {
        Leaf::Linear
    } else if i.env_map {
        Leaf::Environment
    } else {
        Leaf::Plain
    }
}

pub const REACH: [(Leaf, bool, &str); 6] = [
    (Leaf::BumpyShiny, true, "AurBumpyShinyAvailable 1 on the reference; the skins with a bump map, a bumpy-shiny map and tangent bases (none on a shipped skin: bumpyshinytexture is on c_mk1_drd's trimeshes and a few rooms)"),
    (Leaf::BumpPerLight, false, "needs getATIFragmentShadersDisabled, 0 on the reference"),
    (Leaf::Linear, false, "needs TextureController::IsLinear (a folded return 0 on every card) and getATIFragmentShadersDisabled"),
    (Leaf::BumpLights, false, "needs getATIFragmentShadersDisabled, 0 on the reference"),
    (Leaf::Environment, true, "an environment-mapped skin: the cube program, or the sphere map's!!VP1.0 text, which an ARB driver does not load"),
    (Leaf::Plain, true, "every other skin: with the lights, mode 3 when the scene fogs (AurATIValidate holds)"),
];

/// The hologram's draw inside the leaves: the program, mode 0x4b and (ONE, SRC_ALPHA), in Force sight 0x4c and
/// (SRC_ALPHA, ONE), RenderFlat, mode 0x4d and the default blend.
fn holo_draw(h: &mut impl SkinVpHost, g: &SkinVpGlobals, program: u32, part: u32, renderable: u32) {
    h.call(Call::VpEnable(program, part, 0));
    if g.force_sight == 0 {
        h.call(Call::Mode(0x4b, [0; 4]));
        h.call(Call::BlendFunc(BLEND[2], BLEND[0]));
    } else {
        h.call(Call::Mode(0x4c, [0; 4]));
        h.call(Call::BlendFunc(BLEND[0], BLEND[2]));
    }
    h.call(Call::RenderFlat(renderable));
    h.call(Call::Mode(0x4d, [0; 4]));
    h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
}

/// The vertex attribute arrays 0xc to 0xe off (the NV client states without ARB programs).
fn attribs_off(h: &mut impl SkinVpHost, g: &SkinVpGlobals) {
    if g.arb != 0 {
        for i in [0xc, 0xd, 0xe] {
            h.call(Call::DisableAttrib(i));
        }
    } else {
        for i in [8, 9, 10] {
            h.call(Call::DisableClientState(CLIENT[i]));
        }
    }
}

pub(crate) fn env(h: &mut impl SkinVpHost, g: &SkinVpGlobals, index: u32, v: [u32; 4]) {
    if g.arb != 0 {
        h.call(Call::ProgramEnv(VERTEX_PROGRAM, index, v.map(x87_float)));
    }
}

/// The part's frame for the light passes: its world position and orientation, the eye in the part's
/// frame.
struct Frame {
    position: V3,
    conjugate: Q,
    eye: V3,
}

fn frame(h: &mut impl SkinVpHost, g: &SkinVpGlobals, part: u32) -> Frame {
    h.call(Call::PartTransform(part));
    let (p, q) = h.transform();
    let position = p.map(f);
    let cam = read_v3(h, g.camera.wrapping_add(0xa8));
    let eye = [cam[0] - position[0], cam[1] - position[1], cam[2] - position[2]];
    let q = q.map(f);
    // `fmul qword -1.0`, as the engine has it (a NaN keeps its sign, where a negation would flip it).
    #[allow(clippy::neg_multiply)]
    let conjugate = [q[0] * -1.0, q[1], q[2], q[3]];
    Frame { position, conjugate, eye: rotate(conjugate, eye) }
}

/// The light colours' material side: the bump texture's specular and the node's diffuse
/// zeros without the node.
fn light_material(h: &mut impl SkinVpHost, node18: u32, bump: u32) -> ([u32; 3], [u32; 3]) {
    if node18 == 0 {
        return ([0; 3], [0; 3]);
    }
    h.call(Call::BumpSpecular(bump));
    let specular = h.specular();
    let diffuse = [h.dword(node18 + 0x8c), h.dword(node18 + 0x90), h.dword(node18 + 0x94)];
    (diffuse, specular)
}

/// One light's pass of the bump branches: the colours, env[0xc]
/// the light in the part's frame, env[0xd] the eye, env[0xe] its attenuation `(1, 0, 9 / (2 r^2), 1)`.
fn light_pass(h: &mut impl SkinVpHost, g: &SkinVpGlobals, light: u32, fr: &Frame, colours: ([u32; 3], [u32; 3]), bump: u32) {
    let lp = read_v3(h, light + 0x94);
    let col = read_v3(h, light + 0x4c);
    let d = [lp[0] - fr.position[0], lp[1] - fr.position[1], lp[2] - fr.position[2]];
    let to_light = rotate(fr.conjugate, d);
    let ds = f(x87_float(g.diffuse_scale));
    let diffuse: [f32; 3] = [0, 1, 2].map(|k| (ds * f(colours.0[k])) * col[k]);
    if g.diffuse_on != 0 {
        h.call(Call::Colour(diffuse.map(b), b(1.0)));
    } else {
        h.call(Call::Colour([0; 3], b(1.0)));
    }
    let shininess = f(h.call(Call::BumpShininess(bump)));
    let ss = f(x87_float(g.specular_scale));
    let specular: [f32; 3] = [0, 1, 2].map(|k| (shininess * (ss * f(colours.1[k]))) * col[k]);
    if g.specular_on != 0 {
        h.call(Call::Colour2(specular.map(b), b(1.0)));
    } else {
        h.call(Call::Colour2([0; 3], b(1.0)));
    }
    env(h, g, 0xc, [b(to_light[0]), b(to_light[1]), b(to_light[2]), b(1.0)]);
    env(h, g, 0xd, [b(fr.eye[0]), b(fr.eye[1]), b(fr.eye[2]), b(1.0)]);
    let r = f(h.dword(light + 0x58));
    let r2 = r * r;
    let att = (9.0 / (f64::from(r2) * 2.0)) as f32;
    env(h, g, 0xe, [b(1.0), 0, b(att), b(1.0)]);
}

/// The zero light colours of a light branch with no light.
fn no_light_colours(h: &mut impl SkinVpHost) {
    h.call(Call::Colour([0; 3], b(1.0)));
    h.call(Call::Colour2([0; 3], b(1.0)));
}

fn scene_colour(h: &mut impl SkinVpHost, scene: u32) {
    let c = [h.dword(scene + 0x94), h.dword(scene + 0x98), h.dword(scene + 0x9c)];
    h.call(Call::Colour2(c, b(1.0)));
}

/// RenderSkinnedVP(renderable).
pub fn render_skinned_vp(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32) {
    let owner = h.dword(renderable + 8);
    let part = h.call(Call::OwnerPart(owner));
    let node = h.dword(part + 4);
    if h.word(node + 0x182) == 0 {
        return;
    }
    let mut sight_gob = 0;
    let vf2c = h.call(Call::PartVf2c(part));
    let mut node18 = 0;
    if vf2c != 0 {
        node18 = h.dword(part + 4);
        sight_gob = h.dword(vf2c + 0x40);
    }
    let holo = h.byte(part + 0x2d);
    // A hologram part's mesh marked `hologram_donotdraw`. Without the node the engine reads
    // address 0x190 and faults; nothing is drawn here.
    if holo != 0 && (node18 == 0 || h.byte(node18 + 0x190) != 0) {
        return;
    }
    h.call(Call::RenderableVf18(renderable));
    if g.built & 1 == 0 {
        g.built |= 1;
        g.cache.orientations = WalkList::default();
    }
    if g.built & 2 == 0 {
        g.built |= 2;
        g.cache.positions = WalkList::default();
    }
    h.call(Call::Enable(if g.arb != 0 { VERTEX_PROGRAM } else { CAPS[9] }));
    env(h, g, 0x10, [0, b(2.0), b(3.0), b(1.0)]);
    let scene = g.scene;
    let fog_on = if h.dword(scene + 0x60) != 0 { 1.0f32 } else { 0.0 };
    let (start, end) = (h.dword(scene + 0x64), h.dword(scene + 0x68));
    env(h, g, 0x11, [start, end, b(fog_on), b(0.5)]);
    // The bone walk, when the Gob asks for it.
    // Without a Gob the engine reads address 0x13 and faults: no walk here.
    let walk_gob = h.dword(owner + 0x40);
    if walk_gob != 0 && h.byte(walk_gob + 0x13) != 0 {
        let mut root = part;
        loop {
            let parent = h.dword(root + 0x3c);
            if parent == 0 {
                break;
            }
            root = parent;
        }
        g.cache.positions.count = 0;
        g.cache.orientations.count = 0;
        g.cache.walk(h, root, [0.0; 3], [1.0, 0.0, 0.0, 0.0]);
        let walk_gob = h.dword(owner + 0x40);
        h.write_byte(walk_gob + 0x13, 0);
    }
    let parts = chain(h, part);
    let inv = inverse_chain(&parts, 0);
    let count = h.dword(node + 0x1bc) as i32;
    let slots = h.dword(node + 0x1b8);
    let tbones = h.dword(node + 0x1cc);
    let qbones = h.dword(node + 0x1c0);
    for i in 0..count.max(0) as u32 {
        let slot = ftol(f64::from(f(h.dword(slots.wrapping_add(4 * i)))));
        if slot == -1 {
            continue;
        }
        let tbone = read_v3(h, tbones.wrapping_add(12 * i));
        let qbone = read_q(h, qbones.wrapping_add(16 * i));
        let wq = g.cache.orientations.get(i as usize).unwrap_or([0.0; 4]);
        let wp = g.cache.positions.get(i as usize).unwrap_or([0.0; 3]);
        let (position, m) = bone_frame(inv, wp, wq, tbone, qbone);
        let rows = bone_rows(position, &m);
        let first = (slot as u32).wrapping_mul(3).wrapping_add(0x12);
        for (r, row) in rows.iter().enumerate() {
            env(h, g, first.wrapping_add(r as u32), *row);
        }
    }
    let material = h.dword(part + 0x44);
    let byte = |v: u32| v & 0xff != 0;
    // The leaf.
    let bumpy = byte(h.call(Call::HasBumpMap(material)))
        && byte(h.call(Call::HasBumpyShinyMap(material)))
        && byte(h.call(Call::HasTangentBases(node18)))
        && h.call(Call::BumpyShinyAvailable) != 0
        && g.bumpy_on != 0;
    if bumpy {
        h.leaf(Leaf::BumpyShiny);
        bumpy_shiny(h, g, renderable, part, material, holo, sight_gob);
    } else if byte(h.call(Call::HasBumpMap(material)))
        && byte(h.call(Call::AtiFragmentShadersDisabled))
        && byte(h.call(Call::HasTangentBases(node18)))
        && byte(h.call(Call::Nv2xShaders))
        && g.nv2x_on != 0
        && g.bump_on != 0
    {
        h.leaf(Leaf::BumpPerLight);
        bump_per_light(h, g, renderable, part, material, holo, sight_gob, node18);
    } else if byte(h.call(Call::IsLinear(material)))
        && byte(h.call(Call::AtiFragmentShadersDisabled))
        && byte(h.call(Call::Nv2xShaders))
        && g.nv2x_on != 0
        && g.bump_on != 0
    {
        h.leaf(Leaf::Linear);
        linear(h, g, renderable, part, material, holo, node18);
    } else if byte(h.call(Call::HasBumpMap(material)))
        && byte(h.call(Call::AtiFragmentShadersDisabled))
        && byte(h.call(Call::HasTangentBases(node18)))
        && byte(h.call(Call::Nv2xShaders))
        && g.nv2x_on != 0
    {
        h.leaf(Leaf::BumpLights);
        bump_lights(h, g, renderable, part, material, holo, node18);
    } else {
        environment_or_plain(h, g, renderable, part, material, holo, sight_gob, node18);
    }
    if g.arb != 0 {
        h.call(Call::BindProgram(VERTEX_PROGRAM, 0));
        h.call(Call::Disable(VERTEX_PROGRAM));
    } else {
        h.call(Call::Disable(CAPS[9]));
    }
}

fn force_sight(h: &mut impl SkinVpHost, g: &SkinVpGlobals, gob: u32) {
    if g.force_sight != 0 {
        h.call(Call::ForceSight(gob, 0x32, 0x38));
    }
}

/// After a draw in Force sight: mode 0x4a, the default blend, depth writes on.
fn sight_reset(h: &mut impl SkinVpHost, g: &SkinVpGlobals) {
    if g.force_sight != 0 {
        h.call(Call::Mode(0x4a, [0; 4]));
        h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
        h.call(Call::DepthMask(1));
    }
}

fn unit0(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals) {
    if h.call(Call::MultiTexture) != 0 {
        h.call(Call::ActiveTexture(0x84c0));
    }
    g.unit = 0;
}

fn bumpy_shiny(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32, part: u32, material: u32, holo: u8, sight_gob: u32) {
    h.call(Call::PushAttrib(0x6040));
    h.call(Call::Enable(CAPS[0]));
    h.call(Call::Disable(CAPS[1]));
    if holo != 0 {
        let p = g.build(h, 4, text::HOLO, g.selectors.bd88);
        h.call(Call::DisableClientState(CLIENT[1]));
        holo_draw(h, g, p, part, renderable);
        if g.arb != 0 {
            for i in [0xc, 0xd, 0xe] {
                h.call(Call::DisableAttrib(i));
            }
        }
        h.call(Call::EnableClientState(CLIENT[1]));
        h.call(Call::PopAttrib);
        return;
    }
    if g.bumpy_pass != 0 && sight_gob != 0 && f(h.dword(sight_gob + 0x104)) >= 1.0 {
        h.call(Call::BlendFunc(BLEND[2], BLEND[3]));
        h.call(Call::DisableClientState(CLIENT[1]));
        env(h, g, 0xf, [b(1.0), 0, b(1.0), 0]);
        h.call(Call::VpEnable(g.bumpy_programs[0], part, 0));
        if g.force_sight == 0 {
            let (t10, t14) = (h.dword(material + 0x10), h.dword(material + 0x14));
            h.call(Call::Mode(0x1d, [t10, 0, 0, t14]));
            h.call(Call::Mode(0x18, [0; 4]));
            h.call(Call::RenderFlat(renderable));
            h.call(Call::Mode(0, [0; 4]));
            h.call(Call::Mode(0x1c, [0; 4]));
            h.call(Call::Mode(0xd, [0; 4]));
        }
        attribs_off(h, g);
        h.call(Call::EnableClientState(CLIENT[1]));
    }
    h.call(Call::PopAttrib);
    env(h, g, 0xf, [b(1.0); 4]);
    let base = if g.nv_plain != 0 { g.bumpy_programs[2] } else { g.bumpy_programs[1] };
    h.call(Call::VpEnable(base, part, 1));
    if g.base_pass != 0 {
        unit0(h, g);
        h.call(Call::BindTexture0(material));
        h.call(Call::BlendFunc(BLEND[2], BLEND[1]));
        force_sight(h, g, sight_gob);
        h.call(Call::RenderFlat(renderable));
        sight_reset(h, g);
    }
    h.call(Call::Enable(CAPS[1]));
}

/// The light list of the bump branches (GetBumpMapLights copied into a local).
fn light_list(h: &mut impl SkinVpHost, g: &SkinVpGlobals) -> Vec<u32> {
    let manager = h.dword(g.scene + 0x8c);
    let src = h.call(Call::BumpMapLights(manager));
    h.call(Call::CopyLights(src));
    h.lights()
}

#[allow(clippy::too_many_arguments)]
fn bump_per_light(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32, part: u32, material: u32, holo: u8, sight_gob: u32, node18: u32) {
    h.call(Call::Disable(CAPS[1]));
    let t = if g.arb != 0 { text::BUMP_LIGHTS } else { text::BUMP_LIGHTS_NV };
    let program = g.build(h, 8, t, g.selectors.bdc4);
    if holo != 0 {
        let p = g.build(h, 0x10, text::HOLO, g.selectors.bdc4);
        holo_draw(h, g, p, part, renderable);
        return;
    }
    let bump = h.dword(material + 0x10);
    let colours = light_material(h, node18, bump);
    let lights = light_list(h, g);
    let scene = g.scene;
    let manager = h.dword(scene + 0x8c);
    if g.force_sight == 0 {
        let (t10, b0, t0) = (h.dword(material + 0x10), h.dword(scene + 0xb0), h.dword(material));
        h.call(Call::Mode(6, [t10, b0, b0, t0]));
        scene_colour(h, scene);
        let fr = frame(h, g, part);
        h.call(Call::Enable(CAPS[9]));
        h.call(Call::BlendFunc(BLEND[2], BLEND[3]));
        h.call(Call::LightsVf2c(manager));
        h.call(Call::Disable(CAPS[2]));
        for &light in &lights {
            h.call(Call::VpEnable(program, part, 0));
            light_pass(h, g, light, &fr, colours, bump);
            h.call(Call::RenderFlat(renderable));
        }
        if lights.is_empty() {
            h.call(Call::VpEnable(program, part, 0));
            no_light_colours(h);
            h.call(Call::RenderFlat(renderable));
        }
    }
    attribs_off(h, g);
    h.call(Call::BlendFunc(BLEND[2], BLEND[2]));
    h.call(Call::Mode(0xd, [0; 4]));
    h.call(Call::Mode(0, [0; 4]));
    env(h, g, 0xf, [b(1.0); 4]);
    let t = if g.arb != 0 { text::PLAIN } else { text::PLAIN_NV };
    let base = g.build(h, 0x20, t, g.selectors.bdc4);
    h.call(Call::VpEnable(base, part, 1));
    if g.base_pass != 0 {
        unit0(h, g);
        h.call(Call::BindTexture0(material));
        force_sight(h, g, sight_gob);
        h.call(Call::RenderFlat(renderable));
        if g.force_sight != 0 {
            h.call(Call::Mode(0xd, [0; 4]));
            h.call(Call::Mode(0, [0; 4]));
        }
    }
    h.call(Call::Enable(CAPS[1]));
    h.call(Call::LightsVf30(manager));
    h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    h.call(Call::SceneVf128(scene));
    if h.dword(scene + 0x60) != 0 {
        let t = if g.arb != 0 { text::FOG_PASS } else { 0 };
        let fog = g.build(h, 0x40, t, g.selectors.bdc4);
        h.call(Call::VpEnable(fog, part, 0));
        h.call(Call::Mode(2, [0; 4]));
        h.call(Call::RenderFlat(renderable));
        h.call(Call::Mode(0, [0; 4]));
    }
    h.call(Call::FreeLights);
}

fn linear(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32, part: u32, material: u32, holo: u8, node18: u32) {
    h.call(Call::Disable(CAPS[1]));
    let program = g.build(h, 0x80, text::LINEAR, g.selectors.bac0);
    if holo != 0 {
        let p = g.build(h, 0x100, text::HOLO, g.selectors.bac0);
        holo_draw(h, g, p, part, renderable);
        return;
    }
    let bump = h.dword(material + 0x10);
    let colours = light_material(h, node18, bump);
    let lights = light_list(h, g);
    let scene = g.scene;
    let (b0, t10, t0) = (h.dword(scene + 0xb0), h.dword(material + 0x10), h.dword(material));
    h.call(Call::Mode(7, [t0, t10, b0, b0]));
    scene_colour(h, scene);
    if h.call(Call::MultiTexture) != 0 {
        h.call(Call::ActiveTexture(0x84c1));
    }
    g.unit = 1;
    h.call(Call::EnableClientState(CLIENT[0]));
    unit0(h, g);
    let fr = frame(h, g, part);
    h.call(Call::Enable(CAPS[9]));
    h.call(Call::BlendFunc(BLEND[2], BLEND[3]));
    let manager = h.dword(scene + 0x8c);
    h.call(Call::LightsVf2c(manager));
    for &light in &lights {
        h.call(Call::VpEnable(program, part, 0));
        light_pass(h, g, light, &fr, colours, bump);
        h.call(Call::RenderFlat(renderable));
    }
    if lights.is_empty() {
        h.call(Call::VpEnable(program, part, 0));
        no_light_colours(h);
        h.call(Call::RenderFlat(renderable));
    }
    if h.call(Call::MultiTexture) != 0 {
        h.call(Call::ActiveTexture(0x84c1));
    }
    g.unit = 1;
    h.call(Call::DisableClientState(CLIENT[0]));
    unit0(h, g);
    h.call(Call::SceneVf128(scene));
    h.call(Call::BlendFunc(BLEND[2], BLEND[2]));
    h.call(Call::Mode(0xd, [0; 4]));
    h.call(Call::Mode(0, [0; 4]));
    env(h, g, 0xf, [b(1.0); 4]);
    let t = if g.arb != 0 { text::PLAIN } else { text::PLAIN_NV };
    let base = g.build(h, 0x200, t, g.selectors.bac0);
    h.call(Call::VpEnable(base, part, 1));
    if g.base_pass != 0 {
        unit0(h, g);
        h.call(Call::BindTexture0(material));
        h.call(Call::RenderFlat(renderable));
    }
    h.call(Call::Enable(CAPS[1]));
    h.call(Call::LightsVf30(manager));
    h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    h.call(Call::FreeLights);
}

fn bump_lights(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32, part: u32, material: u32, holo: u8, node18: u32) {
    let t = if g.arb != 0 { text::BUMP_PASS } else { text::BUMP_PASS_NV };
    let program = g.build(h, 0x400, t, g.selectors.bdc4);
    if holo != 0 {
        let p = g.build(h, 0x800, text::HOLO, g.selectors.bdc4);
        holo_draw(h, g, p, part, renderable);
        return;
    }
    let bump = h.dword(material + 0x10);
    let colours = light_material(h, node18, bump);
    let lights = light_list(h, g);
    let scene = g.scene;
    let (t0, b0, t10) = (h.dword(material), h.dword(scene + 0xb0), h.dword(material + 0x10));
    h.call(Call::Mode(6, [t10, b0, b0, t0]));
    scene_colour(h, scene);
    let fr = frame(h, g, part);
    h.call(Call::Enable(CAPS[9]));
    h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    for &light in &lights {
        let manager = h.dword(scene + 0x8c);
        h.call(Call::LightsVf2c(manager));
        h.call(Call::VpEnable(program, part, 1));
        light_pass(h, g, light, &fr, colours, bump);
        h.call(Call::RenderFlat(renderable));
        let manager = h.dword(scene + 0x8c);
        h.call(Call::LightsVf30(manager));
    }
    if lights.is_empty() {
        h.call(Call::VpEnable(program, part, 1));
        no_light_colours(h);
        h.call(Call::RenderFlat(renderable));
    }
    attribs_off(h, g);
    h.call(Call::SceneVf128(scene));
    h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    h.call(Call::Mode(0xd, [0; 4]));
    h.call(Call::Mode(0, [0; 4]));
    h.call(Call::FreeLights);
}

fn fog_colour(h: &mut impl SkinVpHost, part: u32) -> [u32; 4] {
    let gob = h.dword(part + 0x40);
    let o = if gob != 0 { h.dword(gob + 0x94) } else { 0 };
    let c = if o != 0 { [h.dword(o + 0x74), h.dword(o + 0x78), h.dword(o + 0x7c)] } else { [0; 3] };
    [x87_float(c[0]), x87_float(c[1]), x87_float(c[2]), b(1.0)]
}

#[allow(clippy::too_many_arguments)]
fn environment_or_plain(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32, part: u32, material: u32, holo: u8, sight_gob: u32, node18: u32) {
    let byte = |v: u32| v & 0xff != 0;
    let gob = h.dword(part + 0x40);
    let gob_env = if gob != 0 { h.dword(gob + 0x1d4) } else { 0 };
    let env_mapped = gob_env != 0 || byte(h.call(Call::HasEnvMap(material)));
    h.leaf(if env_mapped { Leaf::Environment } else { Leaf::Plain });
    if env_mapped {
        let gob = h.dword(part + 0x40);
        let texture = if gob != 0 && h.dword(gob + 0x1d4) != 0 { h.dword(gob + 0x1d4) } else { h.dword(material + 0x14) };
        if holo != 0 {
            let cube_program = g.build(h, 0x1000, text::HOLO, g.selectors.bdcc);
            let flat_program = g.build(h, 0x2000, text::HOLO, g.selectors.bdc8);
            let p = if byte(h.call(Call::IsCube(texture))) { cube_program } else { flat_program };
            holo_draw(h, g, p, part, renderable);
            return;
        }
        let program = if byte(h.call(Call::IsCube(texture))) { cube_map_program(h, g) } else { sphere_map_program(h, g) };
        if byte(h.call(Call::AtiValidate)) {
            if h.dword(g.scene + 0x60) == 0 {
                h.call(Call::Fogfv(CAPS[0x12], [0; 3]));
                h.call(Call::Fogf(CAPS[0xf], b(1000.0)));
                h.call(Call::Fogf(CAPS[0x10], b(2000.0)));
            }
            h.call(Call::Disable(CAPS[2]));
            let c = fog_colour(h, part);
            if byte(h.call(Call::ArbFragmentProgram)) {
                h.call(Call::ProgramEnvFv(FRAGMENT_PROGRAM, 1, c));
            }
        }
        h.call(Call::VpEnable(program, part, 1));
        let ati = byte(h.call(Call::AtiValidate));
        h.call(Call::RenderEnvironmentMapped(renderable, 1, ati as u32));
        if byte(h.call(Call::AtiValidate)) {
            let t0 = h.dword(material);
            h.call(Call::Mode(0, [t0, 0, 0, 0]));
            h.call(Call::SceneVf128(g.scene));
        }
        return;
    }
    // The plain skin.
    unit0(h, g);
    h.call(Call::BindTexture0(material));
    if byte(h.call(Call::AtiValidate)) && h.dword(g.scene + 0x60) != 0 {
        h.call(Call::Disable(CAPS[2]));
        let t0 = h.dword(material);
        h.call(Call::Mode(3, [t0, 0, 0, 0]));
        let c = fog_colour(h, part);
        if byte(h.call(Call::ArbFragmentProgram)) {
            h.call(Call::ProgramEnvFv(FRAGMENT_PROGRAM, 1, c));
        }
    }
    if g.nv_plain != 0 {
        let p = g.build(h, 0x4000, text::PLAIN_NV2, g.selectors.bdbc);
        h.call(Call::VpEnable(p, part, 1));
    } else {
        let p = skin_program(h, g, holo);
        h.call(Call::VpEnable(p, part, 1));
    }
    if byte(h.call(Call::HasBumpMap(material))) && byte(h.call(Call::HasTangentBases(node18))) && !byte(h.call(Call::Nv2xShaders)) {
        h.call(Call::BlendFunc(BLEND[2], BLEND[3]));
        h.call(Call::RenderFlat(renderable));
        h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    } else if byte(h.call(Call::HasBumpMap(material)))
        && byte(h.call(Call::HasTangentBases(node18)))
        && !byte(h.call(Call::AtiFragmentShadersDisabled))
    {
        h.call(Call::BlendFunc(BLEND[2], BLEND[3]));
        force_sight(h, g, sight_gob);
        h.call(Call::RenderFlat(renderable));
        sight_reset(h, g);
        h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    } else {
        if holo != 0 {
            if g.force_sight != 0 {
                h.call(Call::Mode(0x4c, [0; 4]));
                h.call(Call::BlendFunc(BLEND[0], BLEND[2]));
            } else {
                h.call(Call::Mode(0x4b, [0; 4]));
                h.call(Call::BlendFunc(BLEND[2], BLEND[0]));
            }
        } else {
            force_sight(h, g, sight_gob);
        }
        h.call(Call::RenderFlat(renderable));
        if holo != 0 {
            h.call(Call::Mode(0x4d, [0; 4]));
            h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
        } else {
            sight_reset(h, g);
        }
    }
    if byte(h.call(Call::AtiValidate)) {
        let t0 = h.dword(material);
        h.call(Call::Mode(0, [t0, 0, 0, 0]));
        h.call(Call::SceneVf128(g.scene));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The plan: the draw over plain inputs, in a small address space of its own.

/// The card's answers (the capability queries) as the plan takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub arb: bool,
    pub bumpy_shiny: bool,
    pub ati_disabled: bool,
    pub nv2x: bool,
    pub ati_validate: bool,
    pub multitexture: bool,
    /// : GL_ARB_fragment_program.
    pub arb_fragment: bool,
}

impl Card {
    pub const AMD: Card = Card { arb: true, bumpy_shiny: true, ati_disabled: false, nv2x: true, ati_validate: true, multitexture: true, arb_fragment: true };
}

/// One skinned part as plain values: what [`plan`] gives the draw.
#[derive(Clone, Debug)]
pub struct PlanInputs {
    /// The model's part tree (positions, orientations w first, parents, children) and the skin's part.
    pub tree: Vec<Part>,
    pub part: usize,
    /// The node's vertex count.
    pub vertex_count: u16,
    pub hologram: bool,
    pub donotdraw: bool,
    /// The part's Gob; its (the bones are stale).
    pub has_gob: bool,
    pub gob_dirty: bool,
    /// The Gob's environment map: None, or whether it is a cube map.
    pub gob_env: Option<bool>,
    pub gob_104: f32,
    pub fog_colour: [f32; 3],
    /// The material's answers; its environment map: None, or a cube map.
    pub bump_map: bool,
    pub bumpy_shiny_map: bool,
    pub linear: bool,
    pub env_map: Option<bool>,
    pub tangent_bases: bool,
    /// The node's slot per node in the walk's order, tbones and qbones.
    pub slots: Vec<f32>,
    pub tbones: Vec<V3>,
    pub qbones: Vec<Q>,
    pub fog_on: bool,
    pub fog_start: f32,
    pub fog_end: f32,
    pub force_sight: bool,
    pub card: Card,
}

impl Default for PlanInputs {
    fn default() -> Self {
        PlanInputs {
            tree: vec![Part { position: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0], parent: None, children: vec![] }],
            part: 0,
            vertex_count: 3,
            hologram: false,
            donotdraw: false,
            has_gob: true,
            gob_dirty: true,
            gob_env: None,
            gob_104: 0.0,
            fog_colour: [0.0; 3],
            bump_map: false,
            bumpy_shiny_map: false,
            linear: false,
            env_map: None,
            tangent_bases: false,
            slots: vec![0.0],
            tbones: vec![[0.0; 3]],
            qbones: vec![[1.0, 0.0, 0.0, 0.0]],
            fog_on: false,
            fog_start: 0.0,
            fog_end: 0.0,
            force_sight: false,
            card: Card::AMD,
        }
    }
}

/// The plan's addresses: objects 0x1000 apart from 0x10000, the arrays after them.
mod at {
    pub const RENDERABLE: u32 = 0x1_0000;
    pub const OWNER: u32 = 0x1_1000;
    pub const NODE: u32 = 0x1_2000;
    pub const GOB: u32 = 0x1_3000;
    pub const VF2C: u32 = 0x1_4000;
    pub const MATERIAL: u32 = 0x1_5000;
    pub const SCENE: u32 = 0x1_6000;
    pub const CAMERA: u32 = 0x1_7000;
    pub const FOG: u32 = 0x1_8000;
    pub const TEX0: u32 = 0x1_9000;
    pub const BUMP_TEX: u32 = 0x1_a000;
    pub const ENV_TEX: u32 = 0x1_b000;
    pub const GOB_ENV_TEX: u32 = 0x1_c000;
    pub const SCENE_TEX: u32 = 0x1_d000;
    pub const LIGHTS: u32 = 0x1_e000;
    pub const SLOTS: u32 = 0x2_0000;
    pub const TBONES: u32 = 0x3_0000;
    pub const QBONES: u32 = 0x4_0000;
    /// Part k of the tree, and its children's array.
    pub const PARTS: u32 = 0x10_0000;
    pub const CHILDREN: u32 = 0x20_0000;
    /// The program blocks operator new hands out.
    pub const BLOCKS: u32 = 0x30_0000;
}

/// The plan's texture objects (what the modes are given): the material's diffuse (+0), bump and
/// environment textures, the Gob's environment map and the scene's.
pub mod plan_objects {
    pub const TEX0: u32 = super::at::TEX0;
    pub const BUMP: u32 = super::at::BUMP_TEX;
    pub const ENV: u32 = super::at::ENV_TEX;
    pub const GOB_ENV: u32 = super::at::GOB_ENV_TEX;
    pub const SCENE: u32 = super::at::SCENE_TEX;
}

struct PlanHost<'a> {
    i: &'a PlanInputs,
    memory: std::collections::BTreeMap<u32, u8>,
    calls: Vec<Call>,
    next_block: u32,
}

impl PlanHost<'_> {
    fn put(&mut self, at: u32, v: u32) {
        for (k, byte) in v.to_le_bytes().into_iter().enumerate() {
            self.memory.insert(at + k as u32, byte);
        }
    }
}

impl SkinVpHost for PlanHost<'_> {
    fn call(&mut self, c: Call) -> u32 {
        self.calls.push(c);
        let card = self.i.card;
        match c {
            Call::OwnerPart(_) => at::PARTS + 0x100 * self.i.part as u32,
            Call::PartVf2c(_) => {
                if self.i.has_gob {
                    at::VF2C
                } else {
                    0
                }
            }
            Call::HasBumpMap(_) => self.i.bump_map as u32,
            Call::HasBumpyShinyMap(_) => self.i.bumpy_shiny_map as u32,
            Call::HasEnvMap(_) => self.i.env_map.is_some() as u32,
            Call::IsLinear(_) => self.i.linear as u32,
            Call::HasTangentBases(_) => self.i.tangent_bases as u32,
            Call::BumpyShinyAvailable => card.bumpy_shiny as u32,
            Call::AtiFragmentShadersDisabled => card.ati_disabled as u32,
            Call::Nv2xShaders => card.nv2x as u32,
            Call::AtiValidate => card.ati_validate as u32,
            Call::MultiTexture => card.multitexture as u32,
            Call::ArbFragmentProgram => card.arb_fragment as u32,
            Call::New(_) => {
                self.next_block += 0x2020;
                at::BLOCKS + self.next_block
            }
            Call::VpConstruct(block, _, _) => block,
            Call::IsCube(t) => {
                let cube = if t == at::GOB_ENV_TEX { self.i.gob_env } else { self.i.env_map };
                cube.unwrap_or(false) as u32
            }
            Call::BumpMapLights(_) => at::LIGHTS,
            _ => 0,
        }
    }
    fn transform(&mut self) -> ([u32; 3], [u32; 4]) {
        ([0; 3], [b(1.0), 0, 0, 0])
    }
    fn specular(&mut self) -> [u32; 3] {
        [0; 3]
    }
    fn lights(&mut self) -> Vec<u32> {
        Vec::new()
    }
    fn dword(&mut self, at: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|k| self.memory.get(&(at.wrapping_add(k))).copied().unwrap_or(0)))
    }
    fn word(&mut self, at: u32) -> u16 {
        self.dword(at) as u16
    }
    fn byte(&mut self, at: u32) -> u8 {
        self.memory.get(&at).copied().unwrap_or(0)
    }
    fn write_byte(&mut self, at: u32, value: u8) {
        self.memory.insert(at, value);
    }
}

/// RenderSkinnedVP over plain inputs: the calls it makes, in order, leaving in `g` what the engine leaves in its
/// globals (the programs built, the bone cache). `g`'s scene, camera, card and Force sight are set from the inputs.
pub fn plan(i: &PlanInputs, g: &mut SkinVpGlobals) -> Vec<Call> {
    let mut h = PlanHost { i, memory: Default::default(), calls: Vec::new(), next_block: 0 };
    let part_at = |k: usize| at::PARTS + 0x100 * k as u32;
    h.put(at::RENDERABLE + 8, at::OWNER);
    h.put(at::OWNER + 0x40, if i.has_gob { at::GOB } else { 0 });
    h.memory.insert(at::GOB + 0x13, i.gob_dirty as u8);
    h.put(at::GOB + 0x1d4, if i.gob_env.is_some() { at::GOB_ENV_TEX } else { 0 });
    h.put(at::GOB + 0x104, b(i.gob_104));
    h.put(at::GOB + 0x94, at::FOG);
    for (k, c) in i.fog_colour.iter().enumerate() {
        h.put(at::FOG + 0x74 + 4 * k as u32, b(*c));
    }
    h.put(at::VF2C + 0x40, at::GOB);
    for (k, p) in i.tree.iter().enumerate() {
        let a = part_at(k);
        h.put(a + 4, at::NODE);
        for (j, x) in p.position.iter().enumerate() {
            h.put(a + 8 + 4 * j as u32, b(*x));
        }
        for (j, x) in p.orientation.iter().enumerate() {
            h.put(a + 0x14 + 4 * j as u32, b(*x));
        }
        h.put(a + 0x3c, p.parent.map_or(0, part_at));
        let children = at::CHILDREN + 0x100 * k as u32;
        h.put(a + 0x30, children);
        h.put(a + 0x34, p.children.len() as u32);
        for (j, &c) in p.children.iter().enumerate() {
            h.put(children + 4 * j as u32, part_at(c));
        }
        h.memory.insert(a + 0x2d, i.hologram as u8);
        h.put(a + 0x40, if i.has_gob { at::GOB } else { 0 });
        h.put(a + 0x44, at::MATERIAL);
    }
    h.put(at::NODE + 0x182, u32::from(i.vertex_count));
    h.memory.insert(at::NODE + 0x190, i.donotdraw as u8);
    h.put(at::NODE + 0x1bc, i.slots.len() as u32);
    h.put(at::NODE + 0x1b8, at::SLOTS);
    h.put(at::NODE + 0x1cc, at::TBONES);
    h.put(at::NODE + 0x1c0, at::QBONES);
    for (k, s) in i.slots.iter().enumerate() {
        h.put(at::SLOTS + 4 * k as u32, b(*s));
    }
    for (k, t) in i.tbones.iter().enumerate() {
        for (j, x) in t.iter().enumerate() {
            h.put(at::TBONES + 12 * k as u32 + 4 * j as u32, b(*x));
        }
    }
    for (k, q) in i.qbones.iter().enumerate() {
        for (j, x) in q.iter().enumerate() {
            h.put(at::QBONES + 16 * k as u32 + 4 * j as u32, b(*x));
        }
    }
    h.put(at::MATERIAL, at::TEX0);
    h.put(at::MATERIAL + 0x10, at::BUMP_TEX);
    h.put(at::MATERIAL + 0x14, if i.env_map.is_some() { at::ENV_TEX } else { 0 });
    h.put(at::SCENE + 0x60, i.fog_on as u32);
    h.put(at::SCENE + 0x64, b(i.fog_start));
    h.put(at::SCENE + 0x68, b(i.fog_end));
    h.put(at::SCENE + 0xb0, at::SCENE_TEX);
    g.scene = at::SCENE;
    g.camera = at::CAMERA;
    g.arb = i.card.arb as u32;
    g.force_sight = i.force_sight as u8;
    render_skinned_vp(&mut h, g, at::RENDERABLE);
    h.calls
}

/// The texts a plan's programs were built from, by the block the plan's operator new gave them.
pub fn program_texts(calls: &[Call]) -> Vec<(u32, u32)> {
    calls.iter().filter_map(|c| if let Call::VpConstruct(block, text, _) = c { Some((*block, *text)) } else { None }).collect()
}

/// What the renderer takes from a plan, per RenderFlat or RenderEnvironmentMapped: the vertex program enabled
/// (its text, by the blocks `texts` names, and whether its lights are appended), the fragment mode last set (None
/// after a reset), Force sight's, the blend, RenderEnvironmentMapped's third argument, and the fog
/// colour given to the fragment program (env[1]) when the draw fogs by hand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draw {
    pub program_text: u32,
    pub lights: bool,
    pub mode: Option<u32>,
    pub force_sight: bool,
    pub blend: (u32, u32),
    pub environment: Option<u32>,
    pub fog_colour: Option<[u32; 4]>,
}

/// The draws of a plan's calls, in order. `texts` maps program blocks to their texts (the plan's own, and those of
/// programs built by an earlier plan with the same globals).
pub fn draws(calls: &[Call], texts: &[(u32, u32)]) -> Vec<Draw> {
    let mut known: Vec<(u32, u32)> = texts.to_vec();
    known.extend(program_texts(calls));
    let mut out = Vec::new();
    let mut cur = Draw { blend: (BLEND[0], BLEND[1]), ..Draw::default() };
    for c in calls {
        match *c {
            Call::VpEnable(p, _, lights) => {
                cur.program_text = known.iter().rev().find(|t| t.0 == p).map_or(0, |t| t.1);
                cur.lights = lights != 0;
            }
            Call::Mode(m, _) => {
                cur.mode = if matches!(m, 0 | 0xd | 0x4a | 0x4d) { None } else { Some(m) };
                if m == 0x4a {
                    cur.force_sight = false;
                }
            }
            Call::ForceSight(..) => cur.force_sight = true,
            Call::BlendFunc(s, d) => cur.blend = (s, d),
            Call::ProgramEnvFv(FRAGMENT_PROGRAM, 1, c) => cur.fog_colour = Some(c),
            Call::RenderFlat(_) => out.push(Draw { environment: None, ..cur.clone() }),
            Call::RenderEnvironmentMapped(_, _, decal) => out.push(Draw { environment: Some(decal), ..cur.clone() }),
            _ => {}
        }
    }
    out
}

/// The bone rows a plan set: (env index, the four floats).
pub fn bone_env(calls: &[Call]) -> Vec<(u32, [f32; 4])> {
    calls
        .iter()
        .filter_map(|c| match *c {
            Call::ProgramEnv(VERTEX_PROGRAM, index, v) if (0x12..=0x44).contains(&index) => Some((index, v.map(f32::from_bits))),
            _ => None,
        })
        .collect()
}

/// What the standalone draws a skin with on the reference, outside Force sight and holograms (both of which take
/// part_draw.rs's choices, as RenderSkinnedVP's leaves do): the fragment mode RenderSkinnedVP leaves for its
/// RenderFlat or RenderEnvironmentMapped (None: no program, the fixed-function texture times colour), and when the
/// draw fogs by hand (GL_FOG off, the scene's fog colour as env[1], the program's fog factor) the GL fog start and
/// end the vertex program reads (the scene's, or 1000 and 2000 when an environment-mapped skin finds the scene
/// unfogged: glFogf at).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferenceFragment {
    pub mode: Option<u32>,
    pub fog: Option<(f32, f32)>,
    /// The vertex program's text.
    pub program_text: u32,
}

/// [`ReferenceFragment`] for a skin whose environment map is `env` (None, or whether it is a cube map) in a scene
/// whose fog is `fog_on` from `near` to `far`: RenderSkinnedVP planned once per (environment, fog) and kept.
pub fn reference_fragment(env: Option<bool>, fog_on: bool, near: f32, far: f32) -> ReferenceFragment {
    /// (the environment map, fog) -> (the mode, the fog by hand, the GL fog the program reads, the program's text).
    type Kept = Vec<((Option<bool>, bool), (Option<u32>, bool, Option<(u32, u32)>, u32))>;
    thread_local! {
        static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let key = (env, fog_on);
    let (mode, by_hand, gl_fog, program_text) = KEPT.with_borrow_mut(|kept| {
        if let Some(k) = kept.iter().find(|k| k.0 == key) {
            return k.1;
        }
        let i = PlanInputs { env_map: env, fog_on, ..PlanInputs::default() };
        let calls = plan(&i, &mut SkinVpGlobals::default());
        let d = draws(&calls, &[]);
        let last = d.last().cloned().unwrap_or_default();
        // RenderEnvironmentMapped's third argument picks 0x14 (1) or 0x13 (0).
        let mode = match last.environment {
            Some(1) => Some(0x14),
            Some(_) => Some(0x13),
            None => last.mode,
        };
        let by_hand = calls.contains(&Call::Disable(CAPS[2]));
        let start = calls.iter().find_map(|c| if let Call::Fogf(p, v) = *c { (p == CAPS[0xf]).then_some(v) } else { None });
        let end = calls.iter().find_map(|c| if let Call::Fogf(p, v) = *c { (p == CAPS[0x10]).then_some(v) } else { None });
        let value = (mode, by_hand, start.zip(end), last.program_text);
        kept.push((key, value));
        value
    });
    let fog = by_hand.then(|| gl_fog.map_or((near, far), |(s, e)| (f(s), f(e))));
    ReferenceFragment { mode, fog, program_text }
}

#[cfg(test)]
mod reference_tests {
    use super::*;

    /// The reference's skins: plain without fog binds nothing; plain in fog mode 3 with the fog by hand at the scene's
    /// distances; environment-mapped 0x14 (RenderEnvironmentMapped(r, 1, 1)) with the fog by hand, at 1000 to 2000
    /// when the scene is not fogged; the programs' texts.
    #[test]
    fn the_reference_fragments() {
        assert_eq!(reference_fragment(None, false, 5.0, 50.0), ReferenceFragment { mode: None, fog: None, program_text: text::PLAIN });
        assert_eq!(reference_fragment(None, true, 5.0, 50.0), ReferenceFragment { mode: Some(3), fog: Some((5.0, 50.0)), program_text: text::PLAIN });
        assert_eq!(reference_fragment(Some(true), true, 5.0, 50.0), ReferenceFragment { mode: Some(0x14), fog: Some((5.0, 50.0)), program_text: text::CUBE });
        assert_eq!(reference_fragment(Some(true), false, 5.0, 50.0), ReferenceFragment { mode: Some(0x14), fog: Some((1000.0, 2000.0)), program_text: text::CUBE });
        assert_eq!(reference_fragment(Some(false), true, 5.0, 50.0).program_text, text::SPHERE_NV);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::{Bones, bone_frames, vp_bone_rows};

    fn one(x: f32) -> u32 {
        x.to_bits()
    }

    /// The plan's part and Gob as RenderSkinnedVP's calls name them.
    const PART0: u32 = at::PARTS;

    #[test]
    fn the_reference_plain_skin() {
        let i = PlanInputs { fog_on: true, fog_start: 5.0, fog_end: 40.0, fog_colour: [0.25, 0.5, 0.75], ..PlanInputs::default() };
        let mut g = SkinVpGlobals::default();
        let calls = plan(&i, &mut g);
        let blocks = program_texts(&calls);
        assert_eq!(blocks.iter().map(|b| b.1).collect::<Vec<_>>(), [text::PLAIN, text::HOLO]);
        let plain = blocks[0].0;
        let rows = vp_bone_rows([0.0; 3], &axes([1.0, 0.0, 0.0, 0.0])).map(|r| r.map(one));
        let expected = vec![
            Call::OwnerPart(at::OWNER),
            Call::PartVf2c(PART0),
            Call::RenderableVf18(at::RENDERABLE),
            Call::Enable(VERTEX_PROGRAM),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x10, [0, one(2.0), one(3.0), one(1.0)]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x11, [one(5.0), one(40.0), one(1.0), one(0.5)]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x12, rows[0]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x13, rows[1]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x14, rows[2]),
            Call::HasBumpMap(at::MATERIAL),
            Call::HasBumpMap(at::MATERIAL),
            Call::IsLinear(at::MATERIAL),
            Call::HasBumpMap(at::MATERIAL),
            Call::HasEnvMap(at::MATERIAL),
            Call::MultiTexture,
            Call::ActiveTexture(0x84c0),
            Call::BindTexture0(at::MATERIAL),
            Call::AtiValidate,
            Call::Disable(CAPS[2]),
            Call::Mode(3, [at::TEX0, 0, 0, 0]),
            Call::ArbFragmentProgram,
            Call::ProgramEnvFv(FRAGMENT_PROGRAM, 1, [one(0.25), one(0.5), one(0.75), one(1.0)]),
            Call::New(0x201c),
            Call::VpConstruct(plain, text::PLAIN, 0),
            Call::New(0x201c),
            Call::VpConstruct(blocks[1].0, text::HOLO, 0),
            Call::VpEnable(plain, PART0, 1),
            Call::HasBumpMap(at::MATERIAL),
            Call::HasBumpMap(at::MATERIAL),
            Call::RenderFlat(at::RENDERABLE),
            Call::AtiValidate,
            Call::Mode(0, [at::TEX0, 0, 0, 0]),
            Call::SceneVf128(at::SCENE),
            Call::BindProgram(VERTEX_PROGRAM, 0),
            Call::Disable(VERTEX_PROGRAM),
        ];
        assert_eq!(calls, expected);
        // The guards: the two lists built, no program guard.
        assert_eq!(g.built, 3);
        assert_eq!(g.skin_programs[..2], [plain, blocks[1].0]);
        let d = draws(&calls, &[]);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].program_text, d[0].lights, d[0].mode, d[0].blend), (text::PLAIN, true, Some(3), (BLEND[0], BLEND[1])));
        // Without fog the mode is the default (no fragment program bound by the skin).
        let calls = plan(&PlanInputs::default(), &mut SkinVpGlobals::default());
        assert!(!calls.iter().any(|c| matches!(c, Call::Mode(3, _))));
        assert_eq!(draws(&calls, &[])[0].mode, None);
    }

    /// The environment-mapped skins: a cube map takes GetSkinCubeMapVP's, a 2D one GetSkinSphereMapVP's
    /// `!!VP1.0` text; the fog colour goes to the fragment program; RenderEnvironmentMapped(renderable, 1, 1) on the
    /// reference (AurATIValidate), 0 without it; the Gob's wins over the material's map.
    #[test]
    fn the_environment_skins() {
        for (cube, t) in [(true, text::CUBE), (false, text::SPHERE_NV)] {
            let i = PlanInputs { env_map: Some(cube), ..PlanInputs::default() };
            let mut g = SkinVpGlobals::default();
            let calls = plan(&i, &mut g);
            assert!(calls.contains(&Call::IsCube(at::ENV_TEX)));
            let d = draws(&calls, &[]);
            assert_eq!((d.len(), d[0].program_text, d[0].environment, d[0].lights), (1, t, Some(1), true));
            // No fog: the engine sets GL's own (colour black, 1000 to 2000) before turning it off.
            let fog = calls.iter().position(|c| matches!(c, Call::Fogfv(..))).expect("glFogfv");
            assert_eq!(calls[fog..fog + 4], [Call::Fogfv(CAPS[0x12], [0; 3]), Call::Fogf(CAPS[0xf], one(1000.0)), Call::Fogf(CAPS[0x10], one(2000.0)), Call::Disable(CAPS[2])]);
            assert_eq!(g.skin_programs[if cube { 3 } else { 2 }], program_texts(&calls)[0].0);
        }
        let i = PlanInputs { env_map: Some(true), card: Card { ati_validate: false, ..Card::AMD }, ..PlanInputs::default() };
        let calls = plan(&i, &mut SkinVpGlobals::default());
        assert!(calls.contains(&Call::RenderEnvironmentMapped(at::RENDERABLE, 1, 0)));
        assert!(!calls.iter().any(|c| matches!(c, Call::Fogfv(..) | Call::Disable(0xb60) | Call::SceneVf128(_))));
        let i = PlanInputs { gob_env: Some(false), env_map: Some(true), ..PlanInputs::default() };
        let calls = plan(&i, &mut SkinVpGlobals::default());
        assert!(calls.contains(&Call::IsCube(at::GOB_ENV_TEX)) && !calls.contains(&Call::HasEnvMap(at::MATERIAL)));
        assert_eq!(draws(&calls, &[])[0].program_text, text::SPHERE_NV);
    }

    /// The hologram skin: hologram program, mode 0x4b with (ONE, SRC_ALPHA), 0x4c with
    /// (SRC_ALPHA, ONE) in Force sight, mode 0x4d after; a mesh marked hologram_donotdraw draws nothing; an
    /// environment-mapped hologram takes the 0x1000 / 0x2000 programs.
    #[test]
    fn the_hologram_skins() {
        let mut g = SkinVpGlobals::default();
        let calls = plan(&PlanInputs { hologram: true, ..PlanInputs::default() }, &mut g);
        let d = draws(&calls, &[]);
        assert_eq!((d[0].program_text, d[0].mode, d[0].blend), (text::HOLO, Some(0x4b), (1, 0x302)));
        let flat = calls.iter().position(|c| matches!(c, Call::RenderFlat(_))).unwrap();
        assert_eq!(calls[flat + 1..flat + 3], [Call::Mode(0x4d, [0; 4]), Call::BlendFunc(0x302, 0x303)]);
        let calls = plan(&PlanInputs { hologram: true, force_sight: true, ..PlanInputs::default() }, &mut SkinVpGlobals::default());
        assert_eq!((draws(&calls, &[])[0].mode, draws(&calls, &[])[0].blend), (Some(0x4c), (0x302, 1)));
        let calls = plan(&PlanInputs { hologram: true, donotdraw: true, ..PlanInputs::default() }, &mut SkinVpGlobals::default());
        assert_eq!(calls, [Call::OwnerPart(at::OWNER), Call::PartVf2c(PART0)]);
        let mut g = SkinVpGlobals::default();
        let calls = plan(&PlanInputs { hologram: true, env_map: Some(true), ..PlanInputs::default() }, &mut g);
        assert_eq!(g.built, 3 | 0x1000 | 0x2000);
        assert_eq!(program_texts(&calls).iter().map(|t| t.1).collect::<Vec<_>>(), [text::HOLO, text::HOLO]);
        assert_eq!(draws(&calls, &[])[0].program_text, text::HOLO);
        assert_eq!(SkinVpGlobals::program_address(0x1000), 0x00a7_bb4c);
        assert_eq!(SkinVpGlobals::program_address(4), 0x00a7_bb74);
        assert_eq!(SkinVpGlobals::program_address(0x4000), 0x00a7_bb44);
    }

    /// Force sight on a plain skin: before RenderFlat, then mode 0x4a, the default
    /// blend and depth writes on.
    #[test]
    fn force_sight_on_a_plain_skin() {
        let calls = plan(&PlanInputs { force_sight: true, ..PlanInputs::default() }, &mut SkinVpGlobals::default());
        let flat = calls.iter().position(|c| matches!(c, Call::RenderFlat(_))).unwrap();
        assert_eq!(calls[flat - 1], Call::ForceSight(at::GOB, 0x32, 0x38));
        assert_eq!(calls[flat + 1..flat + 4], [Call::Mode(0x4a, [0; 4]), Call::BlendFunc(0x302, 0x303), Call::DepthMask(1)]);
        assert!(draws(&calls, &[])[0].force_sight);
    }

    /// The bones: the cached walk from the identity composed with the inverse chain gives, for every node, the
    /// frame RenderSkinned builds from the inverse chain down (skin.rs `bone_frames`), to float rounding; the rows
    /// go to env[0x12 + 3 slot + r]; an unused node (-1.0) sends none.
    #[test]
    fn the_bone_rows_are_render_skinned_s_frames() {
        let n = |x: f32, y: f32, z: f32| [x, y, z];
        let q = |a: f32| [(a / 2.0).cos(), 0.0, (a / 2.0).sin(), 0.0];
        let tree = vec![
            Part { position: n(0.1, 0.2, 0.3), orientation: q(0.3), parent: None, children: vec![1, 3] },
            Part { position: n(0.0, 0.5, 0.1), orientation: q(-0.7), parent: Some(0), children: vec![2] },
            Part { position: n(0.2, 0.0, 0.4), orientation: q(1.1), parent: Some(1), children: vec![] },
            Part { position: n(-0.3, 0.1, 0.0), orientation: q(0.2), parent: Some(0), children: vec![] },
        ];
        let tbones = vec![n(0.1, 0.0, 0.0), n(0.0, -0.2, 0.1), n(0.3, 0.1, -0.1), n(0.0, 0.0, 0.2)];
        let qbones = vec![q(0.1), q(-0.4), q(0.25), q(0.9)];
        let i = PlanInputs { tree: tree.clone(), part: 2, slots: vec![1.0, -1.0, 0.0, 2.0], tbones: tbones.clone(), qbones: qbones.clone(), ..PlanInputs::default() };
        let calls = plan(&i, &mut SkinVpGlobals::default());
        let env = bone_env(&calls);
        let frames = bone_frames(&tree, 2, &Bones { tbone: tbones, qbone: qbones });
        // Walk order: 0, 1, 2, 3 (depth first); node 0 -> slot 1, node 2 -> slot 0, node 3 -> slot 2.
        let expect = |node: usize, slot: u32| -> Vec<(u32, [f32; 4])> {
            let rows = vp_bone_rows(frames.positions[node], &frames.matrices[node]);
            (0..3).map(|r| (0x12 + 3 * slot + r as u32, rows[r])).collect()
        };
        let want: Vec<(u32, [f32; 4])> = [expect(0, 1), expect(2, 0), expect(3, 2)].concat();
        assert_eq!(env.iter().map(|e| e.0).collect::<Vec<_>>(), want.iter().map(|e| e.0).collect::<Vec<_>>());
        for (a, w) in env.iter().zip(&want) {
            for k in 0..4 {
                assert!((a.1[k] - w.1[k]).abs() < 2e-6, "env {:#x}: {:?} vs {:?}", a.0, a.1, w.1);
            }
        }
    }

    /// The static lists persist: a Gob whose is clear reads the frames the last walk left (another Gob's
    /// tree even), and the walk clears; the lists grow by 16 and double, zero-filled ((1, 0, 0, 0) for the
    /// orientations), the counted entries copied.
    #[test]
    fn the_bone_cache_is_static() {
        let moved = Part { position: [1.0, 2.0, 3.0], orientation: [1.0, 0.0, 0.0, 0.0], parent: None, children: vec![] };
        let mut g = SkinVpGlobals::default();
        let first = plan(&PlanInputs { tree: vec![moved.clone()], ..PlanInputs::default() }, &mut g);
        assert_eq!((g.cache.positions.count, g.cache.positions.buffer.len()), (1, 16));
        assert_eq!(g.cache.positions.buffer[0], [1.0, 2.0, 3.0]);
        assert_eq!(g.cache.orientations.buffer[5], [1.0, 0.0, 0.0, 0.0]);
        // A second part at the origin, its bones stale: the rows are the first walk's (position + inverse chain = 0).
        let stale = plan(&PlanInputs { gob_dirty: false, ..PlanInputs::default() }, &mut g);
        let fresh = plan(&PlanInputs::default(), &mut SkinVpGlobals::default());
        assert_ne!(bone_env(&stale), bone_env(&fresh));
        assert_eq!(bone_env(&stale)[0].1[3], 1.0, "the stale walk's x");
        assert_eq!(bone_env(&first)[0].1[3], 0.0, "the walk and the chain cancel");
        let mut list = WalkList::default();
        for k in 0..17 {
            list.add([k as f32; 3], [0.0; 3]);
        }
        assert_eq!((list.count, list.buffer.len()), (17, 32));
        assert_eq!(list.get(31), Some([0.0; 3]));
        assert_eq!(list.get(32), None);
    }

    /// The bumpy-shiny leaf (bump map, bumpy-shiny map, tangent bases, AurBumpyShinyAvailable): glPushAttrib(0x6040)
    /// BLEND on, ALPHA_TEST off; the bump pass when the Gob's is at least 1 (opaque, NORMAL_ARRAY off, env[15]
    /// (1, 0, 1, 0), modes 0x1d (bump, env), 0x18, RenderFlat, 0, 0x1c, 0xd, the attribute arrays
    /// off); glPopAttrib; env[15] (1, 1, 1, 1), with lights, (ONE, ONE_MINUS_SRC_ALPHA), RenderFlat.
    #[test]
    fn the_bumpy_shiny_skin() {
        let mut g = SkinVpGlobals { bumpy_programs: [0xe0, 0xe4, 0xe8], ..SkinVpGlobals::default() };
        let i = PlanInputs { bump_map: true, bumpy_shiny_map: true, tangent_bases: true, gob_104: 1.0, ..PlanInputs::default() };
        let calls = plan(&i, &mut g);
        let at_push = calls.iter().position(|c| *c == Call::PushAttrib(0x6040)).unwrap();
        let tail: Vec<Call> = calls[at_push..].to_vec();
        let expected = vec![
            Call::PushAttrib(0x6040),
            Call::Enable(CAPS[0]),
            Call::Disable(CAPS[1]),
            Call::BlendFunc(1, 0),
            Call::DisableClientState(CLIENT[1]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0xf, [one(1.0), 0, one(1.0), 0]),
            Call::VpEnable(0xe0, PART0, 0),
            Call::Mode(0x1d, [at::BUMP_TEX, 0, 0, 0]),
            Call::Mode(0x18, [0; 4]),
            Call::RenderFlat(at::RENDERABLE),
            Call::Mode(0, [0; 4]),
            Call::Mode(0x1c, [0; 4]),
            Call::Mode(0xd, [0; 4]),
            Call::DisableAttrib(0xc),
            Call::DisableAttrib(0xd),
            Call::DisableAttrib(0xe),
            Call::EnableClientState(CLIENT[1]),
            Call::PopAttrib,
            Call::ProgramEnv(VERTEX_PROGRAM, 0xf, [one(1.0); 4]),
            Call::VpEnable(0xe4, PART0, 1),
            Call::MultiTexture,
            Call::ActiveTexture(0x84c0),
            Call::BindTexture0(at::MATERIAL),
            Call::BlendFunc(1, 0x303),
            Call::RenderFlat(at::RENDERABLE),
            Call::Enable(CAPS[1]),
            Call::BindProgram(VERTEX_PROGRAM, 0),
            Call::Disable(VERTEX_PROGRAM),
        ];
        assert_eq!(tail, expected);
        // Below 1 (and NaN): no bump pass.
        for s in [0.5, f32::NAN] {
            let calls = plan(&PlanInputs { gob_104: s, ..i.clone() }, &mut g);
            assert!(!calls.contains(&Call::Mode(0x1d, [at::BUMP_TEX, 0, 0, 0])));
        }
    }

    #[test]
    fn the_leaves_and_the_reference() {
        let amd = |bump_map, bumpy_shiny_map, tangent_bases, linear, env_map| LeafInputs {
            bump_map,
            bumpy_shiny_map,
            tangent_bases,
            linear,
            env_map,
            bumpy_shiny_available: true,
            ati_disabled: false,
            nv2x: true,
        };
        assert_eq!(leaf(amd(false, false, false, false, false)), Leaf::Plain);
        assert_eq!(leaf(amd(false, false, false, false, true)), Leaf::Environment);
        assert_eq!(leaf(amd(true, true, true, false, false)), Leaf::BumpyShiny);
        assert_eq!(leaf(amd(true, false, true, true, false)), Leaf::Plain);
        let nv = LeafInputs { ati_disabled: true, ..amd(true, false, true, false, false) };
        assert_eq!(leaf(nv), Leaf::BumpPerLight);
        for (l, reached, _) in REACH {
            assert_eq!(reached, !matches!(l, Leaf::BumpPerLight | Leaf::Linear | Leaf::BumpLights));
        }
        // The plan agrees: the ATI-disabled card takes the per-light branch.
        let i = PlanInputs { bump_map: true, tangent_bases: true, card: Card { ati_disabled: true, ..Card::AMD }, ..PlanInputs::default() };
        let calls = plan(&i, &mut SkinVpGlobals::default());
        assert!(calls.contains(&Call::Mode(6, [at::BUMP_TEX, at::SCENE_TEX, at::SCENE_TEX, at::TEX0])));
        assert!(calls.contains(&Call::FreeLights));
        assert!(calls.contains(&Call::VpEnable(program_texts(&calls)[0].0, PART0, 0)) && program_texts(&calls)[0].1 == text::BUMP_LIGHTS);
    }

    #[test]
    fn ftol_is_cvttsd2si() {
        assert_eq!((ftol(-1.0), ftol(2.9), ftol(-2.9), ftol(f64::NAN), ftol(3e9), ftol(-2147483648.5)), (-1, 2, -2, i32::MIN, i32::MIN, i32::MIN));
        assert_eq!(ftol(-2147483649.0), i32::MIN);
        assert_eq!(ftol(2147483647.9), i32::MAX);
    }
}
