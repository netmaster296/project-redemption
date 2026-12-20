//! The standalone's side of PartTriMesh::Draw's fragment state (part_draw.rs, arb_dispatch.rs
//! section 5): which ARB program a draw item takes (src/arb_modes.wgsl's code), with which env[1] and env[7], with
//! which blend in place of the material's, and whether it is drawn at all, from the standalone functions:
//!
//! - outside Force sight: the draw function's own mode (RenderFlatVP's tint 0x4e, RenderLightMapped's 0x1a
//! RenderEnvironmentMapped's 0x13 or tint 0x4f, RenderEMLM's 0x16; path 6 and an untinted flat part bind none)
//! - in Force sight: (`force_sight_state`) with the function's pair of modes, then
//! (`mode_state`) for the program it binds and the constants it uploads
//!
//! [`GobFlags`] is what the scene's Gobs carry for it: CSWCCreature::LoadModel sets on each of a creature's Gobs (body
//! and head) the alignment colour, the highlight unless the creature is a droid and the byte (the creature
//! update's 0x1000 bit sets the same: tsl-net `alignment_colour`), and the part flag from the server creature's
//! Hologram; a door's Gob gets.

use std::rc::Rc;

use crate::arb_dispatch::{self, ArbInputs};
use crate::part_draw::{self, GobSight};
use crate::resources::LoadedTexture;
use crate::tweak::TintMode;

/// The draw function PartTriMesh::Draw's path calls on the AMD chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawFunction {
    /// Path 1, RenderFlatVP.
    Flat,
    /// Path 6, RenderBumpmapFallback.
    BumpFallback,
    /// Path 0xd, RenderLightmappedVP (RenderLightMapped).
    Lightmap,
    /// Path 0xb, RenderEnvironmentMappedVP (RenderEnvironmentMapped).
    Environment,
    /// Path 8, RenderEMLMVP (RenderEMLM).
    EnvLightmap,
}

impl DrawFunction {
    /// The path number answers for it.
    pub fn path(self) -> u32 {
        match self {
            DrawFunction::Flat => 1,
            DrawFunction::BumpFallback => 6,
            DrawFunction::EnvLightmap => 8,
            DrawFunction::Environment => 0xb,
            DrawFunction::Lightmap => 0xd,
        }
    }

    /// The (highlighted, grey) modes it hands (RenderFlatVP and RenderBumpmapFallback 0x32 / 0x38
    /// RenderLightMapped 0x33 / 0x39, RenderEnvironmentMapped 0x34 / 0x3a, RenderEMLM 0x35 / 0x3b).
    pub fn sight_modes(self) -> (u32, u32) {
        match self {
            DrawFunction::Flat | DrawFunction::BumpFallback => part_draw::SIGHT_FLAT,
            DrawFunction::Lightmap => part_draw::SIGHT_LIGHTMAP,
            DrawFunction::Environment => part_draw::SIGHT_ENVIRONMENT,
            DrawFunction::EnvLightmap => part_draw::SIGHT_ENV_LIGHTMAP,
        }
    }

    /// The function scene.rs's material choices give (as gpu.rs has drawn them: a tinted part under alpha 1 is
    /// RenderFlatVP's, `TintMode::for_draw`; the Opaque blend marks path 6).
    pub fn for_material(tint: TintMode, lightmap: bool, envmap: bool, bump_fallback: bool) -> DrawFunction {
        if tint == TintMode::Flat {
            return DrawFunction::Flat;
        }
        match (lightmap, envmap) {
            (true, true) => DrawFunction::EnvLightmap,
            (false, true) => DrawFunction::Environment,
            (true, false) => DrawFunction::Lightmap,
            (false, false) if bump_fallback => DrawFunction::BumpFallback,
            (false, false) => DrawFunction::Flat,
        }
    }
}

/// A blend a draw sets in place of the material's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendFunc {
    /// glBlendFunc(ONE, ONE_MINUS_SRC_ALPHA): highlighted Gob.
    OneOneMinusSrcAlpha,
    SrcAlphaOneMinusSrcAlpha,
    /// glBlendFunc(ONE, SRC_ALPHA):.
    OneSrcAlpha,
    /// glBlendFunc(SRC_ALPHA, ONE): in Force sight.
    SrcAlphaOne,
}

impl BlendFunc {
    pub fn from_gl(src: u32, dst: u32) -> Option<BlendFunc> {
        use part_draw::{ONE, ONE_MINUS_SRC_ALPHA, SRC_ALPHA};
        match (src, dst) {
            (ONE, ONE_MINUS_SRC_ALPHA) => Some(BlendFunc::OneOneMinusSrcAlpha),
            (SRC_ALPHA, ONE_MINUS_SRC_ALPHA) => Some(BlendFunc::SrcAlphaOneMinusSrcAlpha),
            (ONE, SRC_ALPHA) => Some(BlendFunc::OneSrcAlpha),
            (SRC_ALPHA, ONE) => Some(BlendFunc::SrcAlphaOne),
            _ => None,
        }
    }
}

/// What a draw item takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fragment {
    /// arb_dispatch::wgsl_code of the program bound (0: none, fixed-function texture * colour).
    pub code: u32,
    pub c1: [f32; 4],
    pub c7: [f32; 4],
    pub blend: Option<BlendFunc>,
    /// Not drawn: a hologram part has no program for, or one marked `hologram_donotdraw`.
    pub hidden: bool,
    /// Holotex is bound in the lightmap's slot and texcoord[1] is the hologram program's.
    pub hologram: bool,
}

/// What one draw item's choice reads.
#[derive(Clone, Copy, Debug)]
pub struct FragmentInputs {
    pub function: DrawFunction,
    pub tint: TintMode,
    pub tint_colour: [f32; 3],
    /// The Gob's Force sight answers (None: the part has no Gob, or a Gob without them).
    pub sight: Option<GobSight>,
    pub force_sight: bool,
    /// the frame's timeGetTime (ms).
    pub time: u32,
    /// The part flag, AurNV2xLevelShadersAvailable, and the mesh's `hologram_donotdraw`.
    pub hologram: bool,
    pub nv2x: bool,
    pub hide_in_holograms: bool,
}

/// The grey programs' env[7].w: `_DAT_00a04900`, 0.65 in the file.
pub const SIGHT_SCALE: f32 = 0.65;

fn floats(bits: Option<[u32; 4]>) -> [f32; 4] {
    bits.map_or([0.0; 4], |b| b.map(f32::from_bits))
}

/// The mode the draw function sets outside Force sight.
fn plain_mode(function: DrawFunction, tint: TintMode) -> Option<u32> {
    match (function, tint) {
        (DrawFunction::Flat, TintMode::Flat) => Some(0x4e),
        (DrawFunction::Flat | DrawFunction::BumpFallback, _) => None,
        (DrawFunction::Lightmap, _) => Some(0x1a),
        (DrawFunction::Environment, TintMode::Environment) => Some(0x4f),
        (DrawFunction::Environment, _) => Some(0x13),
        (DrawFunction::EnvLightmap, _) => Some(0x16),
    }
}

pub fn fragment(i: &FragmentInputs) -> Fragment {
    let tint_bits = [i.tint_colour[0].to_bits(), i.tint_colour[1].to_bits(), i.tint_colour[2].to_bits(), 1.0f32.to_bits()];
    let mut inputs = ArbInputs { tint: tint_bits, sight_scale: SIGHT_SCALE.to_bits(), ..ArbInputs::default() };
    for (k, p) in inputs.programs.0.iter_mut().enumerate() {
        *p = arb_dispatch::PROGRAM_BASE + 4 * k as u32;
    }
    let state = |mode: u32, inputs: &ArbInputs| {
        let s = arb_dispatch::mode_state(mode, [0; 4], inputs, &[]);
        (arb_dispatch::wgsl_code(s.program.filter(|&p| p != 0)), floats(s.env1), floats(s.env7))
    };
    if i.hologram && i.nv2x {
        // PartTriMesh::Draw's branch to (and nothing for a hologram_donotdraw mesh).
        if i.hide_in_holograms || part_draw::holo_slot(i.function.path()).is_none() {
            return Fragment { code: 0, c1: [0.0; 4], c7: [0.0; 4], blend: None, hidden: true, hologram: true };
        }
        let mode = if i.force_sight { 0x4c } else { 0x4b };
        let (code, _, c7) = state(mode, &inputs);
        let blend = if i.force_sight { BlendFunc::SrcAlphaOne } else { BlendFunc::OneSrcAlpha };
        return Fragment { code, c1: [0.0; 4], c7, blend: Some(blend), hidden: false, hologram: true };
    }
    if !i.force_sight {
        let (code, c1, c7) = plain_mode(i.function, i.tint).map_or((0, [0.0; 4], [0.0; 4]), |m| state(m, &inputs));
        return Fragment { code, c1, c7, blend: None, hidden: false, hologram: false };
    }
    let (highlight, grey) = i.function.sight_modes();
    let s = part_draw::force_sight_state(i.sight, highlight, grey, [0; 4], false, i.time);
    inputs.colour = s.colour;
    if let Some(t) = s.tint {
        inputs.tint = t;
    }
    let (code, c1, c7) = state(s.mode, &inputs);
    Fragment { code, c1, c7, blend: s.blend.and_then(|(src, dst)| BlendFunc::from_gl(src, dst)), hidden: false, hologram: false }
}

/// What CSWCCreature::LoadModel reads for a creature's Gob flags (its alignment, racial type and Hologram), by object
/// id, as `Area::add_creature` placed it (the GIT's creatures and the save's party alike).
/// (alignment, racial type, Hologram) by object id.
type Remembered = std::collections::HashMap<u32, (u16, u16, bool)>;
static CREATURES: std::sync::Mutex<Option<Remembered>> = std::sync::Mutex::new(None);

pub fn remember_creature(c: &tsl_world::Creature) {
    if let Ok(mut map) = CREATURES.lock() {
        map.get_or_insert_with(Default::default).insert(c.object.id.0, (c.stats.good_evil, c.stats.race, c.hologram != 0));
    }
}

fn remembered(id: u32) -> Option<(u16, u16, bool)> {
    CREATURES.lock().ok()?.as_ref()?.get(&id).copied()
}

/// What the scene's Gobs carry for the draws, by instance.
#[derive(Clone, Debug, Default)]
pub struct GobFlags {
    pub sight: Vec<Option<GobSight>>,
    pub hologram: Vec<bool>,
    /// AurNV2xLevelShadersAvailable for the GPU class drawn (`--gpu-class`; the reference's answer by default).
    pub nv2x: bool,
    /// "Holotex", when a hologram is in the scene.
    pub holotex: Option<Rc<LoadedTexture>>,
}

impl GobFlags {
    /// From the scene's instances and the area's creatures: a creature's Gobs (its body and head, both placed as
    /// the creature) and the doors'.
    pub fn new(instances: &[crate::scene::Instance], area: &crate::area::Area, res: &mut crate::resources::Resources) -> GobFlags {
        use crate::area::ObjectKind;
        let mut flags = GobFlags { nv2x: crate::render_states::GpuClass::default().nv2x_level_shaders(), ..GobFlags::default() };
        for inst in instances {
            let (sight, hologram) = match inst.placed.kind {
                ObjectKind::Creature => {
                    let sim = inst.placed.object.and_then(|id| area.sim.as_ref()?.creature(id)).map(|c| (c.data.stats.good_evil, c.data.stats.race, c.data.hologram != 0));
                    match sim.or_else(|| remembered(inst.placed.object?.0)) {
                        Some((alignment, race, hologram)) => (Some(GobSight::creature(alignment, race)), hologram),
                        None => (None, false),
                    }
                }
                ObjectKind::Door => (Some(GobSight::door()), false),
                _ => (None, false),
            };
            flags.sight.push(sight);
            flags.hologram.push(hologram);
        }
        // Propagate hologram to attached headgear/weapons.
        for i in 0..instances.len() {
            if flags.hologram[i] || instances[i].placed.kind != ObjectKind::Item {
                continue;
            }
            let mut cur = instances[i].attach.map(|(p, _)| p);
            let mut steps = 0;
            while let Some(parent) = cur {
                if flags.hologram.get(parent).copied().unwrap_or(false) {
                    flags.hologram[i] = true;
                    break;
                }
                steps += 1;
                if steps >= 64 {
                    break;
                }
                cur = instances.get(parent).and_then(|p| p.attach.map(|(pp, _)| pp));
            }
        }
        if flags.hologram.iter().any(|&h| h) {
            flags.holotex = res.texture("holotex");
        }
        if std::env::var_os("TSL_GOB_FLAGS").is_some() {
            for (i, inst) in instances.iter().enumerate() {
                if inst.placed.kind == ObjectKind::Creature || flags.sight[i].is_some() {
                    eprintln!("gob flags: {} {:?} ({}) at {:?}: {:?}, hologram {}", inst.placed.template, inst.placed.object, inst.placed.model, inst.placed.position, flags.sight[i], flags.hologram[i]);
                }
            }
        }
        flags
    }

    pub fn sight(&self, instance: usize) -> Option<GobSight> {
        self.sight.get(instance).copied().flatten()
    }

    pub fn hologram(&self, instance: usize) -> bool {
        self.hologram.get(instance).copied().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(function: DrawFunction) -> FragmentInputs {
        FragmentInputs {
            function,
            tint: TintMode::None,
            tint_colour: [0.5; 3],
            sight: None,
            force_sight: false,
            time: 0,
            hologram: false,
            nv2x: true,
            hide_in_holograms: false,
        }
    }

    /// Outside Force sight the codes are the ones the shader drew by before (lightmap 1, environment 2, both 3,
    /// tint 4 and 5, none 0).
    #[test]
    fn the_plain_programs() {
        assert_eq!(fragment(&inputs(DrawFunction::Lightmap)).code, 1);
        assert_eq!(fragment(&inputs(DrawFunction::Environment)).code, 2);
        assert_eq!(fragment(&inputs(DrawFunction::EnvLightmap)).code, 3);
        assert_eq!(fragment(&inputs(DrawFunction::Flat)).code, 0);
        assert_eq!(fragment(&inputs(DrawFunction::BumpFallback)).code, 0);
        let tinted = fragment(&FragmentInputs { tint: TintMode::Flat, ..inputs(DrawFunction::Flat) });
        assert_eq!((tinted.code, tinted.c1), (4, [0.5, 0.5, 0.5, 1.0]));
        assert_eq!(fragment(&FragmentInputs { tint: TintMode::Environment, ..inputs(DrawFunction::Environment) }).code, 5);
        assert_eq!(DrawFunction::for_material(TintMode::Flat, true, true, false), DrawFunction::Flat);
        assert_eq!(DrawFunction::for_material(TintMode::None, true, true, false), DrawFunction::EnvLightmap);
        assert_eq!(DrawFunction::for_material(TintMode::None, false, false, true), DrawFunction::BumpFallback);
    }

    /// Force sight: a creature (highlighted) takes 0x32 / 0x34 with its colour and (ONE, ONE_MINUS_SRC_ALPHA); a
    /// droid the grey with alpha 0.75 and (SRC_ALPHA, ONE_MINUS_SRC_ALPHA); a part with no Gob the grey with alpha
    /// 1; a highlighted lightmapped part asks for 0x33, which binds nothing (fixed function).
    #[test]
    fn force_sight_programs() {
        let sight = |function, gob| fragment(&FragmentInputs { force_sight: true, sight: gob, ..inputs(function) });
        let creature = GobSight::creature(100, 6);
        let f = sight(DrawFunction::Flat, Some(creature));
        assert_eq!((f.code, f.blend), (11, Some(BlendFunc::OneOneMinusSrcAlpha)));
        assert_eq!(&f.c1[..3], &tsl_net::client::creature_apply::alignment_colour(100)[..3]);
        assert_eq!(f.c7, [0.3, 0.59, 0.11, 0.8]);
        assert_eq!(sight(DrawFunction::Environment, Some(creature)).code, 12);
        assert_eq!(sight(DrawFunction::Lightmap, Some(creature)).code, 0, "0x33 has no handler");
        let droid = sight(DrawFunction::Flat, Some(GobSight::creature(50, 5)));
        assert_eq!((droid.code, droid.blend, droid.c1[3], droid.c7[3]), (6, Some(BlendFunc::SrcAlphaOneMinusSrcAlpha), 0.75, 0.65));
        let room = sight(DrawFunction::Lightmap, None);
        assert_eq!((room.code, room.blend, room.c1[3]), (7, None, 1.0));
        assert_eq!(sight(DrawFunction::EnvLightmap, None).code, 9);
        assert_eq!(sight(DrawFunction::Environment, None).code, 8);
        // A tinted door: 0x5c (flat), 0x5e (environment: no handler).
        let tinted = GobSight { tinted: true, tint_colour: [1.0f32.to_bits(), 0, 0], ..GobSight::door() };
        let d = sight(DrawFunction::Flat, Some(tinted));
        assert_eq!((d.code, d.c1), (10, [1.0, 0.0, 0.0, 1.0]));
        assert_eq!(sight(DrawFunction::Environment, Some(tinted)).code, 0);
    }

    /// : Holotex's programs 0x4b / 0x4c with their blends; nothing for the lightmap paths (no program)
    /// and for a hologram_donotdraw mesh; without NV2x-level shaders the part takes its switch.
    #[test]
    fn hologram_programs() {
        let holo = |function, force_sight| fragment(&FragmentInputs { hologram: true, force_sight, ..inputs(function) });
        let f = holo(DrawFunction::Flat, false);
        assert_eq!((f.code, f.blend, f.hidden, f.c7), (13, Some(BlendFunc::OneSrcAlpha), false, [0.3, 0.59, 0.11, 0.75]));
        assert_eq!((holo(DrawFunction::Environment, true).code, holo(DrawFunction::Environment, true).blend), (14, Some(BlendFunc::SrcAlphaOne)));
        assert!(holo(DrawFunction::Lightmap, false).hidden && holo(DrawFunction::EnvLightmap, false).hidden);
        assert!(!holo(DrawFunction::BumpFallback, false).hidden);
        assert!(fragment(&FragmentInputs { hologram: true, hide_in_holograms: true, ..inputs(DrawFunction::Flat) }).hidden);
        let old = fragment(&FragmentInputs { hologram: true, nv2x: false, ..inputs(DrawFunction::Lightmap) });
        assert_eq!((old.code, old.hidden), (1, false));
    }
}
