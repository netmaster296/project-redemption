//! The two other vertex-program skin draws, step by step over skin_vp.rs's [`SkinVpHost`] ( section
//! 5, "RenderSkinnedVPBlur and DrawBumpedOutShellVP, standalone"):

use crate::aur_math;
use crate::skin::{Q, V3, axes, inverse_chain, qmul, rotate};
use crate::skin_vp::{BLEND, BoneCache, CAPS, CLIENT, Call, SkinVpGlobals, SkinVpHost, WalkList, b, bone_rows, chain, env, f, ftol, read_q, read_v3};

/// The `!!VP1.0` text RenderSkinnedVPBlur builds its program from.
pub const BLUR_TEXT: u32 = 0x00a0_d558;
pub const SHELL_TEXT: u32 = 0x009f_c358;
/// glFrontFace's table: GL_CW, GL_CCW.
pub const FRONT_FACE: [u32; 2] = [0x900, 0x901];
pub const BLUR_FOG: f32 = 0.15;
pub const BLUR_E_Z: f32 = 0.01;
pub const BLUR_E_W: f32 = 0.85;
pub const NORMALIZE_LEAST: f64 = 1e-9;
/// The share of the view's square the motion's projection must pass to flip the faces.
pub const FLIP_SHARE: f64 = 0.75;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlurStatics {
    pub built: u32,
    pub program: u32,
    pub selector: u32,
    pub cache: BoneCache,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellStatics {
    pub built: u32,
    pub programs: [u32; 2],
    pub cache: BoneCache,
}

/// normalize: the length (vector_magnitude, a float); below 1e-9 the vector (1, 0, 0) (a NaN length
/// goes on), else the reciprocal as a float times each part, each a float.
pub fn normalize(v: V3) -> V3 {
    let m = aur_math::magnitude(v);
    if f64::from(m) < NORMALIZE_LEAST {
        return [1.0, 0.0, 0.0];
    }
    let inv = (1.0 / f64::from(m)) as f32;
    v.map(|x| (f64::from(inv) * f64::from(x)) as f32)
}

/// The list guards both draws start with: bit 1 makes the orientation list, bit 2 the position list
/// each once; then both counts are set to 0 (the buffers and their leftovers stay).
fn lists_ready(built: &mut u32, cache: &mut BoneCache) {
    if *built & 1 == 0 {
        *built |= 1;
        cache.orientations = WalkList::default();
    }
    if *built & 2 == 0 {
        *built |= 2;
        cache.positions = WalkList::default();
    }
    cache.positions.count = 0;
    cache.orientations.count = 0;
}

/// The bone stage both draws share: the skin part's inverse chain, from the root starting at it into
/// `cache`, then for each of the node's map entries ( of them, the slot `_ftol2_sse` of the float
/// -1 skipped) the walk's entry i replaced by `turn(q_i, tbone_i) + p_i` and `qbone_i * q_i` (in the list), its axes
/// the matrix, the rows `(m[r], m[r+3], m[r+6], p[r])` to env[0x12 + 3 slot + r]. An entry past the list's buffer is
/// the heap beyond the block in the engine (read and written): none here.
fn bones(h: &mut impl SkinVpHost, g: &SkinVpGlobals, cache: &mut BoneCache, part: u32, node: u32) {
    let parts = chain(h, part);
    let (inv_p, inv_q) = inverse_chain(&parts, 0);
    let mut root = part;
    loop {
        let parent = h.dword(root.wrapping_add(0x3c));
        if parent == 0 {
            break;
        }
        root = parent;
    }
    cache.walk(h, root, inv_p, inv_q);
    let count = h.dword(node.wrapping_add(0x1bc)) as i32;
    let slots = h.dword(node.wrapping_add(0x1b8));
    let tbones = h.dword(node.wrapping_add(0x1cc));
    let qbones = h.dword(node.wrapping_add(0x1c0));
    for i in 0..count.max(0) as u32 {
        let slot = ftol(f64::from(f(h.dword(slots.wrapping_add(4 * i)))));
        if slot == -1 {
            continue;
        }
        let k = i as usize;
        let (Some(wq), Some(wp)) = (cache.orientations.get(k), cache.positions.get(k)) else { continue };
        let tbone = read_v3(h, tbones.wrapping_add(12 * i));
        let turned = rotate(wq, tbone);
        let position = [turned[0] + wp[0], turned[1] + wp[1], turned[2] + wp[2]];
        cache.positions.buffer[k] = position;
        let qbone = read_q(h, qbones.wrapping_add(16 * i));
        let q = qmul(qbone, wq);
        cache.orientations.buffer[k] = q;
        let rows = bone_rows(position, &axes(q));
        let first = (slot as u32).wrapping_mul(3).wrapping_add(0x12);
        for (r, row) in rows.iter().enumerate() {
            env(h, g, first.wrapping_add(r as u32), *row);
        }
    }
}

/// Quaternion::zdir: the z axis of an orientation (skin.rs `axes`' last row).
fn zdir(q: Q) -> V3 {
    let m = axes(q);
    [m[6], m[7], m[8]]
}

fn turn_back(conjugate: Q, v: V3) -> V3 {
    aur_math::rotate(conjugate, v, crate::skin::UNIT_SHORTCUT)
}

/// What the blur hands the vertex program, in the part's frame (the values of env[0xc], env[0xd], env[0xe], env[0x11]
/// and env[0x45], and whether the faces flip), from the Gob's motion: for the unit tests and the standalone's notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlurArguments {
    /// env[0x11].xyz: the Gob's position in the part's frame.
    pub gob: V3,
    pub direction: V3,
    /// env[0xe].x: the motion's length over twice.
    pub speed: f32,
    /// env[0x45].xyz: the motion crossed with the Gob's z axis, turned into the part's frame.
    pub side: V3,
    /// env[0xd] = (1, 0, 0, 0) and glFrontFace(GL_CW): the view runs along the motion and the eye is behind.
    pub flipped: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn blur_arguments(motion: V3, length: f32, position: V3, orientation: Q, camera: V3, gob_position: V3, gob_orientation: Q, step: f32) -> BlurArguments {
    let conjugate = aur_math::conjugate(orientation);
    let eye = turn_back(conjugate, aur_math::sub(camera, position));
    // Quaternion::zdir of the Gob's orientation, crossed: the world motion × z.
    let side_world = aur_math::cross(motion, zdir(gob_orientation));
    let motion_local = turn_back(conjugate, motion);
    let side = turn_back(conjugate, side_world);
    let step2 = f64::from(step) + f64::from(step);
    let speed = (f64::from(length) / step2) as f32;
    let gob = turn_back(conjugate, aur_math::sub(gob_position, position));
    let direction = normalize(motion_local);
    // The view from the eye to the Gob against the motion.
    let d = aur_math::sub(gob, eye);
    let along = aur_math::dot(d, direction);
    let projected = aur_math::scale(along, direction);
    let projected_sq = aur_math::dot(projected, projected);
    let view_sq = aur_math::dot(d, d);
    let share = (f64::from(view_sq) * FLIP_SHARE * FLIP_SHARE) as f32;
    let mut flipped = false;
    if share < projected_sq {
        let ahead = [0, 1, 2].map(|k| (f64::from(direction[k]) + f64::from(d[k])) as f32);
        let behind = aur_math::sub(d, direction);
        flipped = aur_math::magnitude(behind) < aur_math::magnitude(ahead);
    }
    BlurArguments { gob, direction, speed, side, flipped }
}

pub fn render_skinned_vp_blur(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, renderable: u32) {
    let owner = h.dword(renderable.wrapping_add(8));
    let part = h.call(Call::OwnerPart(owner));
    let node = h.dword(part.wrapping_add(4));
    if h.word(node.wrapping_add(0x182)) == 0 {
        return;
    }
    // The node it would read through dispatch table answer is never used.
    h.call(Call::PartVf2c(part));
    let gob = h.dword(part.wrapping_add(0x40));
    // Without a Gob the engine reads near address 0 and faults: nothing here.
    if gob == 0 {
        return;
    }
    let motion = aur_math::sub(read_v3(h, gob.wrapping_add(0xa4)), read_v3(h, gob.wrapping_add(0xc0)));
    let length = aur_math::magnitude(motion);
    // `fcomp 0.0; test ah, 0x41; jne`: only above 0 (a NaN is not) draws.
    if length > 0.0 {
        h.call(Call::RenderableVf18(renderable));
        let mut cache = std::mem::take(&mut g.blur.cache);
        lists_ready(&mut g.blur.built, &mut cache);
        h.call(Call::DepthMask(0));
        h.call(Call::Enable(CAPS[9]));
        bones(h, g, &mut cache, part, node);
        g.blur.cache = cache;
        if g.blur.built & 4 == 0 {
            g.blur.built |= 4;
            let block = h.call(Call::New(0x201c));
            g.blur.program = if block == 0 { 0 } else { h.call(Call::VpConstruct(block, BLUR_TEXT, g.blur.selector)) };
        }
        h.call(Call::PartTransform(part));
        let (p, q) = h.transform();
        let camera = read_v3(h, g.camera.wrapping_add(0xa8));
        let gob = h.dword(part.wrapping_add(0x40));
        let gob_position = read_v3(h, gob.wrapping_add(0xa4));
        let gob_orientation = read_q(h, gob.wrapping_add(0xb0));
        let a = blur_arguments(motion, length, p.map(f), q.map(f), camera, gob_position, gob_orientation, f(g.frame_time));
        env(h, g, 0x10, [0, b(2.0), b(3.0), b(1.0)]);
        env(h, g, 0x11, [b(a.gob[0]), b(a.gob[1]), b(a.gob[2]), b(BLUR_FOG)]);
        env(h, g, 0xc, [b(a.direction[0]), b(a.direction[1]), b(a.direction[2]), b(1.0)]);
        let gob = h.dword(part.wrapping_add(0x40));
        let reach = h.dword(gob.wrapping_add(0x1ac));
        env(h, g, 0xe, [b(a.speed), reach, b(BLUR_E_Z), b(BLUR_E_W)]);
        env(h, g, 0x45, [b(a.side[0]), b(a.side[1]), b(a.side[2]), b(0.5)]);
        env(h, g, 0xd, [0; 4]);
        if a.flipped {
            env(h, g, 0xd, [b(1.0), 0, 0, 0]);
            h.call(Call::FrontFace(FRONT_FACE[0]));
        }
        let material = h.dword(part.wrapping_add(0x44));
        let tex0 = h.dword(material);
        h.call(Call::Mode(0x22, [tex0, 0, 0, 0]));
        h.call(Call::VpEnable(g.blur.program, part, 1));
        h.call(Call::RenderFlat(renderable));
        h.call(Call::Mode(0, [0; 4]));
    }
    h.call(Call::FrontFace(FRONT_FACE[1]));
    h.call(Call::Disable(CAPS[9]));
}

pub fn draw_bumped_out_shell_vp(h: &mut impl SkinVpHost, g: &mut SkinVpGlobals, this: u32) {
    g.unit = 0;
    if h.call(Call::MultiTexture) != 0 {
        h.call(Call::ActiveTextureArb(0x84c0 + g.unit));
    }
    let shell = h.dword(this.wrapping_add(0x44));
    let texture = h.dword(shell.wrapping_add(0xc));
    h.call(Call::ShellTexture(texture));
    let shell = h.dword(this.wrapping_add(0x44));
    if (h.dword(shell.wrapping_add(0x2c)) as i32) > 1 {
        h.call(Call::SetBlendingMode(shell, 1));
    }
    let holder = h.dword(this.wrapping_add(0x70));
    let renderable = h.call(Call::Holder(holder));
    let owner = h.dword(renderable.wrapping_add(8));
    let part = h.call(Call::OwnerPart(owner));
    let node = h.dword(part.wrapping_add(4));
    if h.word(node.wrapping_add(0x182)) == 0 {
        return;
    }
    let vf2c = h.call(Call::PartVf2c(part));
    let node18 = if vf2c != 0 { h.dword(part.wrapping_add(4)) } else { 0 };
    h.call(Call::RenderableVf18(renderable));
    let mut cache = std::mem::take(&mut g.shell.cache);
    lists_ready(&mut g.shell.built, &mut cache);
    h.call(Call::Enable(CAPS[9]));
    env(h, g, 0x10, [0, b(2.0), b(3.0), b(1.0)]);
    let scene = g.scene;
    let fog_on = if h.dword(scene.wrapping_add(0x60)) != 0 { 1.0f32 } else { 0.0 };
    let (start, end) = (h.dword(scene.wrapping_add(0x64)), h.dword(scene.wrapping_add(0x68)));
    env(h, g, 0x11, [start, end, b(fog_on), b(0.5)]);
    bones(h, g, &mut cache, part, node);
    g.shell.cache = cache;
    let gob = h.dword(this.wrapping_add(0x40));
    // Without a Gob the engine reads address 0x148 and faults; PartSkin::Draw only calls it with one.
    let bump = if gob == 0 { 0 } else { h.dword(gob.wrapping_add(0x148)) };
    env(h, g, 0xc, [bump, 0, 0, b(1.0)]);
    let byte = |v: u32| v & 0xff != 0;
    let material = h.dword(part.wrapping_add(0x44));
    let bumped = byte(h.call(Call::HasBumpMap(material))) && byte(h.call(Call::HasTangentBases(node18))) && byte(h.call(Call::Nv2xShaders));
    let program = g.shell.programs[bumped as usize];
    h.call(Call::VpEnable(program, part, 0));
    if g.force_sight != 0 {
        let gob = h.dword(this.wrapping_add(0x40));
        h.call(Call::ForceSight(gob, 0x32, 0x38));
    }
    h.call(Call::RenderFlat(renderable));
    if g.force_sight != 0 {
        h.call(Call::Mode(0x4a, [0; 4]));
        h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
        h.call(Call::DepthMask(1));
    }
    if g.arb != 0 {
        h.call(Call::DisableAttrib(1));
        h.call(Call::DisableAttrib(4));
    } else {
        h.call(Call::DisableClientState(CLIENT[4]));
        h.call(Call::DisableClientState(CLIENT[6]));
    }
    h.call(Call::BlendFunc(BLEND[0], BLEND[1]));
    h.call(Call::DepthMask(1));
    h.call(Call::Disable(CAPS[9]));
}

/// The shell's fragment state as the standalone draws it (gpu.rs), state by state against DrawBumpedOutShellVP: the
/// shell texture on unit 0, the TXI's blend (SetBlendingMode(1), the shell
/// material's second entries: gpu.rs's pipeline by `Blending`), the program's white (`result.color = env[12].w`, no
/// lights: VertexProgram::Enable(.., 0)), the fog coordinate the eye distance under the GL fog Scene::virtual method
/// put back after RenderSkinnedVP's leaf. Outside Force sight no fragment program: RenderSkinnedVP's plain and
/// environment leaves end with mode 0 on the reference (AurATIValidate), so the fixed-function texture times the
/// white. In Force sight : the flat highlight or the grey state, with its blend, on the
/// shell texture (fragment_view's Flat function: the skin's own modes, whatever leaf drew the body).
pub fn shell_fragment(sight: Option<crate::part_draw::GobSight>, force_sight: bool, time: u32, nv2x: bool) -> crate::fragment_view::Fragment {
    if !force_sight {
        return crate::fragment_view::Fragment { code: 0, c1: [0.0; 4], c7: [0.0; 4], blend: None, hidden: false, hologram: false };
    }
    crate::fragment_view::fragment(&crate::fragment_view::FragmentInputs {
        function: crate::fragment_view::DrawFunction::Flat,
        tint: crate::tweak::TintMode::None,
        tint_colour: [0.0; 3],
        sight,
        force_sight: true,
        time,
        // The shell asks nothing of the part's hologram flag.
        hologram: false,
        nv2x,
        hide_in_holograms: false,
    })
}

/// The blur's draw on a card: whether its RenderFlat puts anything on the screen. The program's text is
/// NV_vertex_program's (`!!VP1.0`); an ARB-only driver (the reference's, AMD's) refuses it in glProgramStringARB
/// and a draw with GL_VERTEX_PROGRAM_ARB on and an
/// invalid program draws nothing. A card without the NV2x-level path never calls the blur (PartSkin::Draw takes
/// RenderSkinned).
pub fn blur_draws(class: crate::render_states::GpuClass) -> bool {
    let _ = class;
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_vp::VERTEX_PROGRAM;
    use std::collections::BTreeMap;

    /// A small address space for the draws: dwords by address, the calls logged, the transform the case's.
    #[derive(Default)]
    struct Mem {
        memory: BTreeMap<u32, u32>,
        calls: Vec<Call>,
        transform: ([u32; 3], [u32; 4]),
        answers: BTreeMap<&'static str, u32>,
        next_block: u32,
    }

    impl Mem {
        fn put(&mut self, at: u32, v: u32) {
            self.memory.insert(at, v);
        }
        fn put3(&mut self, at: u32, v: V3) {
            for (k, x) in v.iter().enumerate() {
                self.put(at + 4 * k as u32, x.to_bits());
            }
        }
        fn put4(&mut self, at: u32, v: Q) {
            for (k, x) in v.iter().enumerate() {
                self.put(at + 4 * k as u32, x.to_bits());
            }
        }
        fn answer(&self, k: &str) -> u32 {
            self.answers.get(k).copied().unwrap_or(0)
        }
    }

    impl SkinVpHost for Mem {
        fn call(&mut self, c: Call) -> u32 {
            self.calls.push(c);
            match c {
                Call::OwnerPart(_) => self.answer("part"),
                Call::PartVf2c(_) => self.answer("vf2c"),
                Call::Holder(_) => RENDERABLE,
                Call::MultiTexture => 1,
                Call::HasBumpMap(_) => self.answer("bump"),
                Call::HasTangentBases(_) => self.answer("tangent"),
                Call::Nv2xShaders => 1,
                Call::New(_) => {
                    self.next_block += 0x2020;
                    0x30_0000 + self.next_block
                }
                Call::VpConstruct(block, _, _) => block,
                _ => 0,
            }
        }
        fn transform(&mut self) -> ([u32; 3], [u32; 4]) {
            self.transform
        }
        fn specular(&mut self) -> [u32; 3] {
            [0; 3]
        }
        fn lights(&mut self) -> Vec<u32> {
            Vec::new()
        }
        fn dword(&mut self, at: u32) -> u32 {
            self.memory.get(&at).copied().unwrap_or(0)
        }
        fn word(&mut self, at: u32) -> u16 {
            self.dword(at) as u16
        }
        fn byte(&mut self, at: u32) -> u8 {
            self.dword(at) as u8
        }
        fn write_byte(&mut self, at: u32, value: u8) {
            self.memory.insert(at, u32::from(value));
        }
    }

    const RENDERABLE: u32 = 0x1000;
    const OWNER: u32 = 0x2000;
    const PART: u32 = 0x3000;
    const NODE: u32 = 0x4000;
    const GOB: u32 = 0x5000;
    const MATERIAL: u32 = 0x6000;
    const CAMERA: u32 = 0x7000;
    const SCENE: u32 = 0x8000;
    const SHELL: u32 = 0x9000;
    const SLOTS: u32 = 0xa000;
    const TBONES: u32 = 0xb000;
    const QBONES: u32 = 0xc000;
    const TEX0: u32 = 0xd000;

    /// One skin part at the root of its tree, at the origin, one node slotted 0 with a rest bone.
    fn skin(moved: V3) -> Mem {
        let mut m = Mem::default();
        m.answers.insert("part", PART);
        m.answers.insert("vf2c", 0x1234);
        m.put(RENDERABLE + 8, OWNER);
        m.put(PART + 4, NODE);
        m.put4(PART + 0x14, [1.0, 0.0, 0.0, 0.0]);
        m.put(PART + 0x40, GOB);
        m.put(PART + 0x44, MATERIAL);
        m.put(MATERIAL, TEX0);
        m.put(NODE + 0x182, 10);
        m.put(NODE + 0x1bc, 1);
        m.put(NODE + 0x1b8, SLOTS);
        m.put(NODE + 0x1cc, TBONES);
        m.put(NODE + 0x1c0, QBONES);
        m.put(SLOTS, 0.0f32.to_bits());
        m.put4(QBONES, [1.0, 0.0, 0.0, 0.0]);
        // The Gob at (5, 0, 0) facing up z (the identity), last drawn `moved` behind.
        m.put3(GOB + 0xa4, [5.0, 0.0, 0.0]);
        m.put3(GOB + 0xc0, [5.0 - moved[0], -moved[1], -moved[2]]);
        m.put4(GOB + 0xb0, [1.0, 0.0, 0.0, 0.0]);
        m.put(GOB + 0x1ac, 1.5f32.to_bits());
        m.put(GOB + 0x148, 0.02f32.to_bits());
        m.transform = ([0; 3], [b(1.0), 0, 0, 0]);
        m
    }

    fn envs(calls: &[Call]) -> BTreeMap<u32, [f32; 4]> {
        calls.iter().filter_map(|c| if let Call::ProgramEnv(VERTEX_PROGRAM, i, v) = *c { Some((i, v.map(f32::from_bits))) } else { None }).collect()
    }

    #[test]
    fn the_blur_arguments() {
        let mut m = skin([1.0, 0.0, 0.0]);
        let mut g = SkinVpGlobals { camera: CAMERA, ..SkinVpGlobals::default() };
        // The camera off to the side (y), looking across the motion: no flip.
        m.put3(CAMERA + 0xa8, [5.0, 10.0, 0.0]);
        render_skinned_vp_blur(&mut m, &mut g, RENDERABLE);
        let e = envs(&m.calls);
        assert_eq!(e[&0xe], [5.0, 1.5, 0.01, 0.85]);
        assert_eq!(e[&0xc], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(e[&0x11], [5.0, 0.0, 0.0, 0.15]);
        assert_eq!(e[&0x45], [0.0, -1.0, 0.0, 0.5]);
        assert_eq!(e[&0x10], [0.0, 2.0, 3.0, 1.0]);
        assert_eq!(e[&0xd], [0.0; 4]);
        assert!(!m.calls.contains(&Call::FrontFace(0x900)));
        let at = |c: Call| m.calls.iter().position(|x| *x == c).unwrap();
        assert!(at(Call::DepthMask(0)) < at(Call::Enable(CAPS[9])));
        assert_eq!(m.calls[m.calls.len() - 4..], [Call::RenderFlat(RENDERABLE), Call::Mode(0, [0; 4]), Call::FrontFace(0x901), Call::Disable(CAPS[9])]);
        assert!(m.calls.contains(&Call::Mode(0x22, [TEX0, 0, 0, 0])));
        assert!(m.calls.contains(&Call::VpConstruct(0x30_2020, BLUR_TEXT, 0)));
        assert_eq!(g.blur.built, 7);
        assert!(m.calls.contains(&Call::VpEnable(g.blur.program, PART, 1)));
        // The node's rows from the walk composed with its rest bone: the identity at the origin.
        assert_eq!(e[&0x12], [1.0, 0.0, 0.0, 0.0]);
        // A second call builds no second program.
        let mut m2 = skin([1.0, 0.0, 0.0]);
        m2.put3(CAMERA + 0xa8, [5.0, 10.0, 0.0]);
        render_skinned_vp_blur(&mut m2, &mut g, RENDERABLE);
        assert!(!m2.calls.iter().any(|c| matches!(c, Call::New(_))));
    }

    /// The camera behind the Gob along its motion: the projection passes 0.75^2 of the view's square and the eye is
    /// behind (|d - n| < |d + n|), so env[0xd] = (1, 0, 0, 0) and glFrontFace(GL_CW); in front of it, no flip.
    #[test]
    fn the_faces_flip_when_the_eye_follows() {
        for (camera, flipped) in [([-5.0, 0.0, 0.0], true), ([15.0, 0.0, 0.0], false), ([5.0, 0.0, 9.0], false)] {
            let mut m = skin([1.0, 0.0, 0.0]);
            m.put3(CAMERA + 0xa8, camera);
            let mut g = SkinVpGlobals { camera: CAMERA, ..SkinVpGlobals::default() };
            render_skinned_vp_blur(&mut m, &mut g, RENDERABLE);
            assert_eq!(m.calls.contains(&Call::FrontFace(0x900)), flipped, "{camera:?}");
            let d: Vec<[f32; 4]> = m.calls.iter().filter_map(|c| if let Call::ProgramEnv(_, 0xd, v) = *c { Some(v.map(f32::from_bits)) } else { None }).collect();
            assert_eq!(d.len(), 1 + flipped as usize);
            assert_eq!(d[0], [0.0; 4]);
            if flipped {
                assert_eq!(d[1], [1.0, 0.0, 0.0, 0.0]);
            }
        }
    }

    /// A Gob that has not moved (or whose motion is NaN) draws nothing: the faces set back and the program off only.
    #[test]
    fn a_still_gob_draws_no_blur() {
        for moved in [[0.0; 3], [f32::NAN, 0.0, 0.0]] {
            let mut m = skin(moved);
            let mut g = SkinVpGlobals { camera: CAMERA, ..SkinVpGlobals::default() };
            render_skinned_vp_blur(&mut m, &mut g, RENDERABLE);
            assert_eq!(m.calls, [Call::OwnerPart(OWNER), Call::PartVf2c(PART), Call::FrontFace(0x901), Call::Disable(CAPS[9])]);
            assert_eq!(g.blur.built, 0);
        }
        // No vertices: nothing at all after the part.
        let mut m = skin([1.0, 0.0, 0.0]);
        m.put(NODE + 0x182, 0);
        render_skinned_vp_blur(&mut m, &mut SkinVpGlobals::default(), RENDERABLE);
        assert_eq!(m.calls, [Call::OwnerPart(OWNER)]);
    }

    /// The speed over twice the step: the frame step's double sum, the division in doubles, a float.
    #[test]
    fn the_speed_is_the_motion_over_two_steps() {
        let a = blur_arguments([0.0, 3.0, 4.0], 5.0, [0.0; 3], [1.0, 0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0, 0.0], 0.05);
        assert_eq!(a.speed, (5.0f64 / (0.05f32 as f64 * 2.0)) as f32);
        assert_eq!(a.direction, [0.0, 0.6, 0.8]);
        // normalize below 1e-9 gives (1, 0, 0).
        assert_eq!(normalize([1e-10, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([0.0, 0.0, 2.0]), [0.0, 0.0, 1.0]);
    }

    /// The blur's lists and the shell's are their own, walked on every call, their counts set to
    /// 0 first: the walk's entry of a slotted node is replaced by its composed frame.
    #[test]
    fn the_lists_are_each_draw_s_own() {
        let mut m = skin([1.0, 0.0, 0.0]);
        m.put3(TBONES, [0.5, 0.0, 0.0]);
        m.put3(CAMERA + 0xa8, [5.0, 10.0, 0.0]);
        let mut g = SkinVpGlobals { camera: CAMERA, ..SkinVpGlobals::default() };
        g.cache.positions.buffer = vec![[9.0; 3]; 16];
        render_skinned_vp_blur(&mut m, &mut g, RENDERABLE);
        assert_eq!((g.blur.cache.positions.count, g.blur.cache.positions.buffer[0]), (1, [0.5, 0.0, 0.0]));
        assert_eq!(g.cache.positions.buffer[0], [9.0; 3], "RenderSkinnedVP's lists are not touched");
        assert_eq!(g.shell.cache, BoneCache::default());
        let rows = envs(&m.calls);
        assert_eq!(rows[&0x12], [1.0, 0.0, 0.0, 0.5]);
    }

    fn shell() -> Mem {
        let mut m = skin([0.0; 3]);
        m.put(PART + 0x70, 0x9900);
        m.put(PART + 0x44, MATERIAL);
        m.put(MATERIAL + 0xc, 0x9a00);
        m.put(MATERIAL + 0x2c, 2);
        let _ = SHELL;
        m
    }

    #[test]
    fn the_shell_draw() {
        let mut m = shell();
        m.put(SCENE + 0x60, 1);
        m.put(SCENE + 0x64, 5.0f32.to_bits());
        m.put(SCENE + 0x68, 40.0f32.to_bits());
        let mut g = SkinVpGlobals { scene: SCENE, unit: 3, ..SkinVpGlobals::default() };
        g.shell.programs = [0xec, 0xf0];
        draw_bumped_out_shell_vp(&mut m, &mut g, PART);
        assert_eq!(g.unit, 0);
        let rows = vp_rows_identity();
        let expected = vec![
            Call::MultiTexture,
            Call::ActiveTextureArb(0x84c0),
            Call::ShellTexture(0x9a00),
            Call::SetBlendingMode(MATERIAL, 1),
            Call::Holder(0x9900),
            Call::OwnerPart(OWNER),
            Call::PartVf2c(PART),
            Call::RenderableVf18(RENDERABLE),
            Call::Enable(CAPS[9]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x10, [0, b(2.0), b(3.0), b(1.0)]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x11, [b(5.0), b(40.0), b(1.0), b(0.5)]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x12, rows[0]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x13, rows[1]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0x14, rows[2]),
            Call::ProgramEnv(VERTEX_PROGRAM, 0xc, [b(0.02), 0, 0, b(1.0)]),
            Call::HasBumpMap(MATERIAL),
            Call::VpEnable(0xec, PART, 0),
            Call::RenderFlat(RENDERABLE),
            Call::DisableAttrib(1),
            Call::DisableAttrib(4),
            Call::BlendFunc(0x302, 0x303),
            Call::DepthMask(1),
            Call::Disable(CAPS[9]),
        ];
        assert_eq!(m.calls, expected);
        assert_eq!(g.shell.built, 3);
    }

    fn vp_rows_identity() -> [[u32; 4]; 3] {
        crate::skin::vp_bone_rows([0.0; 3], &axes([1.0, 0.0, 0.0, 0.0])).map(|r| r.map(f32::to_bits))
    }

    /// The bumped program with a bump map, tangent bases and the NV2x level; one blend entry: no
    /// SetBlendingMode; Force sight: before the draw, mode 0x4a, the blend and depth
    /// writes after; no ARB programs: the NV client states 0x8651 and 0x8654 off instead.
    #[test]
    fn the_shell_s_branches() {
        let mut m = shell();
        m.answers.insert("bump", 1);
        m.answers.insert("tangent", 1);
        m.put(MATERIAL + 0x2c, 1);
        let mut g = SkinVpGlobals { scene: SCENE, force_sight: 1, arb: 0, ..SkinVpGlobals::default() };
        g.shell.programs = [0xec, 0xf0];
        draw_bumped_out_shell_vp(&mut m, &mut g, PART);
        assert!(!m.calls.iter().any(|c| matches!(c, Call::SetBlendingMode(..))));
        assert!(!m.calls.iter().any(|c| matches!(c, Call::ProgramEnv(..))), "no env without ARB programs");
        let flat = m.calls.iter().position(|c| *c == Call::RenderFlat(RENDERABLE)).unwrap();
        assert_eq!(m.calls[flat - 2..flat], [Call::VpEnable(0xf0, PART, 0), Call::ForceSight(GOB, 0x32, 0x38)]);
        assert_eq!(
            m.calls[flat + 1..],
            [
                Call::Mode(0x4a, [0; 4]),
                Call::BlendFunc(0x302, 0x303),
                Call::DepthMask(1),
                Call::DisableClientState(0x8651),
                Call::DisableClientState(0x8654),
                Call::BlendFunc(0x302, 0x303),
                Call::DepthMask(1),
                Call::Disable(CAPS[9]),
            ]
        );
        // No vertices: the texture and blend only.
        let mut m = shell();
        m.put(NODE + 0x182, 0);
        draw_bumped_out_shell_vp(&mut m, &mut SkinVpGlobals::default(), PART);
        assert_eq!(m.calls.last(), Some(&Call::OwnerPart(OWNER)));
    }

    /// The shell's fragment: none outside Force sight (mode 0 left by the skin's leaf); in Force sight
    /// with the flat modes (0x32, 0x38) and its blend, whatever the Gob: the highlighted creature's ONE
    /// ONE_MINUS_SRC_ALPHA, a droid's grey SRC_ALPHA, ONE_MINUS_SRC_ALPHA; SIGHT_FLAT is what the shell passes.
    #[test]
    fn the_shell_s_fragment() {
        use crate::fragment_view::BlendFunc;
        use crate::part_draw::{GobSight, SIGHT_FLAT};
        assert_eq!(SIGHT_FLAT, (0x32, 0x38));
        let plain = shell_fragment(Some(GobSight::creature(100, 6)), false, 0, true);
        assert_eq!((plain.code, plain.blend), (0, None));
        let lit = shell_fragment(Some(GobSight::creature(100, 6)), true, 1000, true);
        assert_ne!(lit.code, 0);
        assert_eq!(lit.blend, Some(BlendFunc::OneOneMinusSrcAlpha));
        let state = crate::part_draw::force_sight_state(Some(GobSight::creature(100, 6)), 0x32, 0x38, [0; 4], false, 1000);
        assert_eq!(state.mode, 0x32);
        let droid = shell_fragment(Some(GobSight::creature(100, 5)), true, 1000, true);
        assert_eq!(droid.blend, Some(BlendFunc::SrcAlphaOneMinusSrcAlpha));
        // A hologram creature's shell is not the hologram's draw.
        assert!(!lit.hologram && !lit.hidden);
    }

    #[test]
    fn the_blur_draws_nothing_on_the_standalone_s_cards() {
        assert!(!blur_draws(crate::render_states::GpuClass::Amd));
        assert!(!blur_draws(crate::render_states::GpuClass::NoNv2x));
    }
}
