//! The scene: model instances placed in the world, their meshes as draw items with the
//! material choices the engine makes for them, and the lights that shade them.
//!
//! How each mesh is drawn follows PartTriMesh::Draw and the path selector
//! on a GPU with vertex and fragment programs:
//! - lightmapped (the mesh's lightmap flag and a second texture that loads): RenderLightmappedVP
//! colour = diffuse texture * (lightmap + vertex colour), alpha = texture alpha * vertex alpha
//! - environment mapped (an envmaptexture, else a bumpyshinytexture, in the diffuse texture's TXI
//! that loads: Material::HasEnvMap): RenderEnvironmentMappedVP
//! (or RenderEMLMVP with a lightmap), colour = diffuse * vertex colour (+ diffuse * lightmap)
//! + environment * (1 - diffuse alpha), alpha = the part's alpha
//! - otherwise RenderFlatVP: texture * vertex colour.
//!
//! The vertex colour is the vertex program's lighting (LightManager::SetupVertexProgramLights):
//! self-illumination, plus for objects the material ambient times the area's dynamic
//! ambient, plus per light attenuation * (ambient-only colour * material ambient +
//! max(N.L, 0) * colour * material diffuse), attenuation = 1 / (1 + 4.5 d^2 / r^2).

use std::rc::Rc;

use glam::{Mat4, Quat, Vec2, Vec3, Vec4Swizzles};
use tsl_formats::mdl::{MeshKind, Model, NODE_LIGHT, Part};
use tsl_formats::txi::Blending;

use crate::anim::{self, Pose};
use crate::area::{ActiveLighting, Area, ObjectKind, Placed};
use crate::client_anim::{AnimBase, ClientCreature};
use crate::grass::MsvcRand;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, ParticleVertex, Placement, Values, View};
use crate::resources::{LoadedTexture, Resources};

/// Lights a vertex program takes at most (the engine sizes its program by
/// eight is what the fixed-function path allows).
pub const MAX_LIGHTS: usize = 8;

/// Where the sun model's lights hang (CSWCArea::LoadArea places gidy_sun at this point).
pub const SUN_POSITION: Vec3 = Vec3::new(4000.0, 4500.0, 7000.0);

/// How a mesh blends: the TXI's modes (Material::SetBlendingMode) plus the opaque
/// glBlendFunc(ONE, ZERO) RenderBumpmapFallback uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Normal,
    Additive,
    PunchThrough,
    Opaque,
}

impl From<Blending> for Blend {
    fn from(b: Blending) -> Blend {
        match b {
            Blending::Normal => Blend::Normal,
            Blending::Additive => Blend::Additive,
            Blending::PunchThrough => Blend::PunchThrough,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Light {
    pub position: Vec3,
    /// Colour times the multiplier controller: the fixed-function path's
    /// (LightManager::EnableHighestPriorityLights).
    pub colour: Vec3,
    /// The colour the vertex programs take: times 1 for static parts and times
    /// the fade for Gob parts; the multiplier
    /// isn't applied on this path.
    pub plain: Vec3,
    pub radius: f32,
    pub ambient_only: bool,
    /// Whether LightManager lets it light objects: a radius, dynamic type or affect dynamic
    /// set, and a colour.
    pub lights_objects: bool,
    pub affect_dynamic: bool,
    pub dynamic_type: bool,
    /// The node's shadow flag: the player's highest-priority light with it casts the
    /// creature shadows (src/shadows.rs).
    pub shadow: bool,
    /// The node's dynamic type, lightpriority and
    /// fading flag, which order and fade a Gob's lights (src/gob_lights.rs).
    pub dyn_type: u32,
    pub priority: u32,
    pub fading: bool,
    pub shadow_radius: f32,
    pub vertical: f32,
    /// Which instance it belongs to.
    pub owner: usize,
    /// The model node it hangs on, followed through the instance's pose (none for the sun).
    pub node: Option<usize>,
    /// The node's own colour, radius and multiplier (animations key them over these).
    pub base: (Vec3, f32, f32),
    /// Lens flares (src/flares.rs): the flare radius and the elements.
    pub flare_radius: f32,
    pub flares: Vec<crate::flares::Flare>,
}

impl Light {
    /// Colour, radius and multiplier as they are now.
    fn set(&mut self, colour: Vec3, radius: f32, multiplier: f32) {
        self.colour = colour * multiplier;
        self.plain = colour;
        self.radius = radius;
        self.lights_objects = radius > 0.0 && (self.dynamic_type || self.affect_dynamic) && colour != Vec3::ZERO;
    }
}

/// Per-vertex data for one mesh, in the node's space (or model space once skinned).
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uv0: Vec<[f32; 2]>,
    pub uv1: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// A skinned mesh's bone data: per vertex up to four (model node, weight) pairs.
#[derive(Clone, Debug)]
pub struct SkinBinding {
    pub bones: Vec<[u32; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// Model space positions and normals at rest.
    pub rest_positions: Vec<Vec3>,
    pub rest_normals: Vec<Vec3>,
    /// The mesh as the engine skins it (src/skin.rs: RenderSkinned and over the part
    /// tree), when the model's tree allows it.
    pub exe: Option<crate::skin::ExeSkin>,
}

/// The material decisions for one mesh.
#[derive(Clone)]
pub struct Material {
    pub diffuse_texture: Option<Rc<LoadedTexture>>,
    pub lightmap: Option<Rc<LoadedTexture>>,
    pub envmap: Option<Rc<LoadedTexture>>,
    pub blending: Blend,
    pub diffuse: Vec3,
    pub ambient: Vec3,
    pub self_illum: Vec3,
    pub alpha: f32,
    /// TXI `wateralpha` (1.0 when unset); distinguishes translucent water from solid opaque geometry.
    pub water_alpha: f32,
    pub transparency_hint: u32,
    pub background: bool,
    /// animateuv (src/uv_anim.rs); None for a static part, which never scrolls.
    pub uv_scroll: Option<crate::uv_anim::UvScroll>,
    /// Flipbook: frames per second and frame count.
    pub flipbook: Option<(f32, usize)>,
    /// Drawn with culling off (lightsaber blades).
    pub two_sided: bool,
    /// Neon/emissive pulse frequency in Hz (`0.0` = steady).
    pub uv_pulse_hz: f32,
    /// Emissive/neon brightness multiplier (`1.0` = vanilla).
    pub neon_emissive_boost: f32,
    /// Linear time-based UV scroll velocity `[u/s, v/s]` (for animated marquees/sky lanes).
    pub linear_uv_scroll: Option<[f32; 2]>,
    /// Whether directional sunlight & shadow map apply (`false` for skyboxes/custom domes).
    pub receive_sun_shadow: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            diffuse_texture: None,
            lightmap: None,
            envmap: None,
            blending: Blend::Normal,
            diffuse: Vec3::ONE,
            ambient: Vec3::ONE,
            self_illum: Vec3::ZERO,
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            uv_pulse_hz: 0.0,
            neon_emissive_boost: 1.0,
            linear_uv_scroll: None,
            receive_sun_shadow: true,
        }
    }
}

impl Material {
    /// Whether the mesh blends with what is behind it. (Not what orders the frame: the engine
    /// has no blended pass, src/room_gob.rs.)
    pub fn translucent(&self) -> bool {
        self.blending == Blend::Additive
            || self.alpha < 0.999
            || self.transparency_hint != 0
            || (self.envmap.is_none() && self.diffuse_texture.as_ref().is_some_and(|t| t.has_alpha) && !matches!(self.blending, Blend::PunchThrough | Blend::Opaque))
    }
}

/// Skinned positions and normals, in model space.
pub type Skinned = (Vec<[f32; 3]>, Vec<[f32; 3]>);

pub struct DrawItem {
    pub instance: usize,
    pub node: usize,
    pub name: String,
    pub geometry: Rc<Geometry>,
    pub skin: Option<Rc<SkinBinding>>,
    pub material: Material,
    /// Rooms are static parts (no Gob: no dynamic ambient); everything else is an object.
    pub is_object: bool,
    /// The Gob's tint, when UseTweakColor set one (src/tweak.rs).
    pub tweak: Option<Vec3>,
    /// The model header's fog flag: sky models are drawn without fog.
    pub affected_by_fog: bool,
    /// Grass cells: their bounds for the distance fade (geometry is in world space).
    pub grass: Option<(Vec3, f32)>,
    /// A dangly mesh: its state in `Scene::dangly`.
    pub dangly: Option<usize>,
    /// True for vanilla skyboxes and injected planetary sky domes (never cast/receive sun shadows).
    pub is_skybox_bg: bool,
}

/// A particle emitter of an instance's model node, running (src/particles.rs).
pub struct SceneEmitter {
    pub instance: usize,
    pub node: usize,
    pub emitter: Emitter,
    pub texture: Option<Rc<LoadedTexture>>,
    /// Whether area fog applies: the model's fog flag, and not Lighten (drawn with GL_FOG off).
    pub fogged: bool,
    /// The animation time it was last updated at, for detonate keys.
    pub anim_time: Option<f32>,
    /// A p2p emitter's target: its child reference node.
    pub target: Option<usize>,
}

/// One emitter's quads for a frame, in the engine's draw order.
pub struct ParticleBatch {
    pub emitter: usize,
    pub first: u32,
    pub count: u32,
    pub additive: bool,
}

/// Seconds of particle simulation run before the first frame, so emitters show their steady
/// state as in a game that has been running (at least the longest particle life, at most
/// this).
pub const PARTICLE_WARM_UP: f32 = 12.0;
/// The warm-up's step (the game steps once per frame, at most 0.1 s).
pub const PARTICLE_STEP: f32 = 1.0 / 30.0;

/// Per-instance 3D model-bound battle trauma (facial bruises, arterial blood buildup, saber burns).
/// Rendered directly on the 3D character mesh & attached head in `shader.wgsl` / `redeemed_pbr.wgsl`
/// with zero flat 2D stickers or floor puddles.
#[derive(Clone, Copy, Debug, Default)]
pub struct CreatureTrauma {
    /// Progressive arterial blood buildup (`0.0..=1.0`, face streaks & cloth/skin soak).
    pub blood: f32,
    /// Progressive blunt facial/cheek/brow bruising (`0.0..=1.0`, deep purple-crimson hematoma).
    pub bruise: f32,
    /// Progressive lightsaber / Force Lightning charring (`0.0..=1.0`).
    pub burn: f32,
    /// `1.0` for attached head instances (activates anatomical facial bruising & blood streaks).
    pub is_head: f32,
    /// Up to 4 localized model-space wounds `[x, y, z, signed_radius]`:
    /// `+r` = wet arterial blood soak / blunt contusion, `-r` = cauterized saber burn with glowing rim.
    pub wounds: [[f32; 4]; 4],
}

impl CreatureTrauma {
    pub fn add_wound(&mut self, local_pos: Vec3, signed_radius: f32) {
        // Shift ring buffer so the 4 most recent 3D wounds stay crisp on the character model.
        self.wounds[3] = self.wounds[2];
        self.wounds[2] = self.wounds[1];
        self.wounds[1] = self.wounds[0];
        self.wounds[0] = [local_pos.x, local_pos.y, local_pos.z, signed_radius];
    }

    pub fn is_zero(&self) -> bool {
        self.blood <= 0.001 && self.bruise <= 0.001 && self.burn <= 0.001
            && self.wounds.iter().all(|w| w[3].abs() <= 0.001)
    }

    /// Smoothly heals 3D blood, bruising, saber burns, and all 4 localized model-space wounds
    /// proportionally as Vitality recovers from `prev_hp` to `new_hp` (out of `max_hp`),
    /// clearing completely once Vitality refills to full (`new_hp >= max_hp - 0.5`).
    pub fn scale_for_hp_heal(&mut self, prev_hp: f32, new_hp: f32, max_hp: f32) -> bool {
        if self.is_zero() || max_hp <= 0.0 {
            return false;
        }
        if new_hp >= max_hp - 0.5 {
            *self = Self::default();
            return true;
        }
        if new_hp <= prev_hp + 1e-4 {
            return false;
        }
        let prev_missing = (max_hp - prev_hp).max(1e-3);
        let new_missing = (max_hp - new_hp).max(0.0);
        let keep = (new_missing / prev_missing).clamp(0.0, 1.0);
        let missing_frac = (new_missing / max_hp).clamp(0.0, 1.0);
        let cap = (missing_frac * 1.15).clamp(0.0, 1.0);
        self.blood = (self.blood * keep).min(cap);
        self.bruise = (self.bruise * keep).min(cap);
        self.burn = (self.burn * keep).min(cap);
        for w in &mut self.wounds {
            let r = w[3];
            if r.abs() > 0.001 {
                let scaled = r.abs() * keep;
                w[3] = if scaled < 0.014 { 0.0 } else { scaled.copysign(r) };
            }
        }
        if self.is_zero() {
            *self = Self::default();
        }
        true
    }
}

/// Active dismemberment mask collapsing distal limb vertices cleanly onto a closed cauterized stump.
#[derive(Clone, Debug)]
pub struct SeveredLimb {
    pub stump_bone: usize,
    pub distal_bones: Vec<usize>,
}

pub struct Instance {
    pub placed: Placed,
    pub model: Rc<Model>,
    pub chain: Vec<Rc<Model>>,
    /// Cumulative `animation_scale` per model in `chain`: index 0 is 1.0
    /// index `k` is the product of `chain[0..k]`'s `animation_scale`.
    pub chain_scales: Vec<f32>,
    /// Per-dialogue stunt animation model chain (`Gob->offset_0x88`, set by ->
    /// `Gob::virtual method` from `.dlg` `StuntList`, cleared on `CloseDialog` via `Gob::virtual method`).
    /// Searched ahead of `chain` for cutscene animations (e.g. `cut001wl`, `cut002w`).
    pub stunt_chain: Vec<Rc<Model>>,
    pub stunt_scales: Vec<f32>,
    /// Short-distance visual slide state for server position nudges (`0.45..6.0 m` in one frame,
    /// e.g. `PlotPathPointPath` melee crowd unsticking): `(visual_pos, last_server_pos)`.
    pub visual_slide: Option<(Vec3, Vec3)>,
    /// Model space to world, for instances not attached to another.
    pub base: Mat4,
    /// Attached to (instance, node) instead (a head on its body's headhook).
    pub attach: Option<(usize, usize)>,
    /// Animations playing (applied in order).
    pub animations: Vec<String>,
    /// When the animations started (scene time).
    pub started: f32,
    /// The animations' own time (seconds into them), which runs at `rate` (the game's
    /// animation speed: a walk or run plays faster the faster the creature moves).
    pub clock: f32,
    pub rate: f32,
    /// The Gob's blend: a new animation's weight rises from 0 by
    /// the frame time over its "transition", and each frame its controllers move the nodes
    /// that much of the way from where they stand to its pose (AnimateHierarchy blends with
    /// the node's own value); `transition` is that length.
    pub weight: f32,
    pub transition: f32,
    /// Played once (Gob::PlayAnimation flag 1): its time stops at the end, the pose holds.
    pub once: bool,
    /// The nodes as the last frame left them (the Gob keeps them from frame to frame).
    pub pose: Option<Pose>,
    /// The overlay layer (flag 8: a talking or listening loop over the pause).
    pub overlay: Option<Overlay>,
    /// A one-shot animation's successor: once it has played through, this one loops.
    pub then: Option<String>,
    pub rest: Pose,
    /// Node transforms into world space, for the current time.
    pub world: Vec<Mat4>,
    /// Node transforms into model space at rest (for skinning).
    pub rest_model: Vec<Mat4>,
    /// Node transforms into model space now.
    pub model_space: Vec<Mat4>,
    /// The nodes' positions and orientations that gave `model_space` (what the game's skins read
    /// from the parts, src/skin.rs); empty until the first frame, when the rest pose stands in.
    pub skin_local: Vec<(Vec3, Quat)>,
    /// A chunk model of an emitter's particles (ChunkyParticle): not drawn where it is, but
    /// once at each of the emitter's particles.
    pub chunk_of: Option<usize>,
    /// The scale an attached instance is drawn at (a wielded item's WEAPONSCALE).
    pub scale: f32,
    /// Gob at scale 1: the model's sphere at rest times 1.35 (Gob::virtual method
    /// src/gob_lights.rs); the Gob's radius is this times `scale`.
    pub gob_sphere: f32,
    /// A creature's body: what the client animates it by (client_anim.rs).
    pub client: Option<crate::client_anim::ClientCreature>,
    /// Which of its nodes are Gob parts, its Gob sphere and draw ranks (src/room_gob.rs).
    pub gob: crate::room_gob::GobInfo,
    /// The model has the node named like it plus "a" ("101per2aa"): SpawnPartsForTile (
    /// strcmp over the tree) makes the room a Gob, and LoadArea plays animloop1..3
    /// on Gobs only. Rooms without it are static parts: nothing animates them.
    pub gob_node: bool,
    /// Out of the scene (a visual effect's model detached or waiting for reuse, src/vfx.rs): not
    /// drawn, its emitters not run, its lights dark.
    pub hidden: bool,
    pub unrendered: bool,
    /// Keeps active dialogue speakers and party companions visible during cutscenes/conversations
    /// (bypassing `.vis` room culling and `step_sight` occlusion so companions like Kreia never
    /// disappear while speaking in `203moza`, `000react`, or other companion scenes).
    pub force_visible: bool,
    /// How an attached instance follows its node: 0 the node's
    /// whole transform (CAurBehaviorAttach), 3 its position only (CAurBehaviorAttachNoOrientation).
    pub attach_mode: u8,
    /// Nodes of this instance that stand where another instance's node stands (node, instance
    /// its node): a beam's reference nodes on its source.
    pub pins: Vec<(usize, usize, usize)>,
    /// Nodes of this instance that stand at a point (node, point): a beam's reference nodes on
    /// an effect at a location (the dummy creature's root, src/vfx.rs).
    pub pin_points: Vec<(usize, Vec3)>,
    /// The Gob is off its place (CSWCObject::SetAnimation's out-of-place animations, the
    /// cutscene numbers 0x4b0..0x52f and 0x640..0x6bf): its position at the origin, its
    /// orientation the identity, the animation carrying the creature where it goes.
    pub out_of_place: bool,
    /// The anim base's own fields (CSWCAnimBase : the highlights, the alpha, the lean
    /// the environment map; src/animbase.rs) and what its calls leave on the Gob that the renderer
    /// does not draw yet (animation flags, motion blur, distortion, a leaned orientation).
    pub anim_base: crate::animbase::AnimBase,
    pub gob_state: crate::animbase::GobState,
    /// Gob and : timer and visible byte (scene_rooms.rs
    /// `occlusion_step`; `Scene::step_sight` runs it each frame, `draw_transforms` skips a Gob it
    /// left hidden).
    pub sight: crate::scene_rooms::Occlusion,
    /// Ground-tilt up vector from `CSWCCreature::AIUpdate` (`GROUNDTILT`, R2-36); `Vec3::Z` upright.
    pub tilt_up: Vec3,
    /// Lazily populated hit-test geometry (`Face` and `AabbNode` slices) per model node so
    /// `scene_hits::InstanceTree::geometry` never heap-copies mesh triangles/AABB trees per ray.
    pub hit_cache: std::cell::OnceCell<Vec<std::cell::OnceCell<HitMeshCache>>>,
    /// When `true`, an external combat controller (such as `RedeemedPlaytest`) owns this creature's
    /// transform and animation for the current frame, so `Scene::client_frame` skips `CSWCCreature::AIUpdate`.
    pub external_control: bool,
    /// 3D model-bound facial bruises, arterial blood buildup, and cauterized saber burns.
    pub trauma: CreatureTrauma,
    /// Optional severed-limb bone mask collapsing distal arm vertices cleanly into a cauterized stump.
    pub severed_limb: Option<SeveredLimb>,
    /// Procedural directional head/neck/upper-torso hit-snap recoil `(remaining_s, total_s, yaw_rad, pitch_rad)`
    /// so even kneeling/guard-broken victims visibly snap back from face/heavy impacts without standing up.
    pub hit_recoil: Option<(f32, f32, f32, f32)>,
}

/// Cached hit-check geometry for a single mesh node of an [`Instance`].
pub struct HitMeshCache {
    pub faces: Vec<crate::hit_check::Face>,
    pub aabb: Vec<crate::hit_check::AabbNode>,
}

/// Frame-wide light candidates and per-instance Gob light cache so `gpu::render` computes
/// `light_candidates` and `static_part_lights` once per frame instead of once per draw item.
pub struct FrameLights<'a> {
    candidates: Vec<crate::gob_lights::Candidate>,
    static_lights: Vec<(&'a Light, Vec3)>,
    /// Flat per-instance cache of `(lights, count)` avoiding `HashMap` + per-Gob `Vec` allocations.
    gob_cache: std::cell::RefCell<Vec<Option<([Option<(&'a Light, Vec3)>; MAX_LIGHTS], u8)>>>,
    /// Reusable scratch buffer for `gob_lights::illumination_into`.
    illum_scratch: std::cell::RefCell<Vec<(crate::gob_lights::Key, usize, f32)>>,
}

impl Instance {
    /// Looks up `name` in the per-dialogue stunt model chain (`Gob->offset_0x88`) first
    /// falling back to the normal model/supermodel chain (`Gob->offset_0x7c`), returning
    /// `(animation, cumulative_animation_scale)` per.
    pub fn find_anim_scaled(&self, name: &str) -> Option<(&tsl_formats::mdl::Animation, f32)> {
        if let Some((k, a)) = anim::find_animation_indexed(&self.stunt_chain, name) {
            return Some((a, self.stunt_scales.get(k).copied().unwrap_or(1.0)));
        }
        anim::find_animation_indexed(&self.chain, name).map(|(k, a)| (a, self.chain_scales.get(k).copied().unwrap_or(1.0)))
    }
}

/// Vanilla `CSWCCreature::MoveCreatureToPosition` sub-6 m slide smoothing:
/// - Normal walking/running/Force Speed steps (`<= 0.45 m` per frame) track `target` 1:1 with zero lag.
/// - Sudden mid-range server nudges (`0.45..6.0 m` in one frame, e.g. `PlotPathPointPath` melee
/// crowd unsticking) glide smoothly toward `target` instead of popping in 1 frame.
/// - Real long teleports (`>= 6.0 m`), first placement, or `dt <= 0.0` snap immediately.
pub(crate) fn slide_creature_position(state: &mut Option<(Vec3, Vec3)>, target: Vec3, dt: f32) -> Vec3 {
    if dt <= 0.0 {
        *state = Some((target, target));
        return target;
    }
    let Some((mut visual, last_server)) = *state else {
        *state = Some((target, target));
        return target;
    };
    let server_jump = (target - last_server).length();
    let visual_gap = (target - visual).length();
    if visual_gap >= 6.0 || (server_jump < 0.45 && visual_gap < 0.45) {
        *state = Some((target, target));
        return target;
    }
    // Glide smoothly (~0.18–0.32 s for a 1–2 m nudge) without lagging normal running speed.
    let step = (6.0 + visual_gap * 6.0) * dt;
    if visual_gap <= step || visual_gap <= 0.02 {
        visual = target;
    } else {
        visual += (target - visual) * (step / visual_gap);
    }
    *state = Some((visual, target));
    visual
}

impl Scene {
    fn smooth_creature_pos(&mut self, instance: usize, target: Vec3, dt: f32) -> Vec3 {
        let Some(inst) = self.instances.get_mut(instance) else { return target };
        if inst.out_of_place {
            inst.visual_slide = Some((target, target));
            return target;
        }
        slide_creature_position(&mut inst.visual_slide, target, dt)
    }
}

/// An animation on the overlay layer (Gob::PlayAnimation with flag 8): it blends over the
/// base animation by its own weight, which rises over its transition and, once it has played
/// (flag 1) or is told to end (0x400), falls again until it is gone.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub name: String,
    pub clock: f32,
    pub rate: f32,
    pub flags: u32,
    pub weight: f32,
    pub transition: f32,
    pub length: f32,
}

/// the game's frame-wide static set (Scene::lights_for), unless TSL_STATIC_EXE=0.
fn use_static_lights() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("TSL_STATIC_EXE").is_ok_and(|v| v == "0"))
}

/// TSL_ANIM_DEBUG=1: each change of what a creature shows is printed (Scene::with_client).
pub(crate) fn anim_debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("TSL_ANIM_DEBUG").is_ok_and(|v| v == "1"))
}

/// A channel's time for its pose: wrapped for a loop (either way), held within the animation
/// for one played once.
pub(crate) fn channel_time(clock: f32, length: f32, once: bool) -> f32 {
    if length <= 0.0 {
        0.0
    } else if once {
        clock.clamp(0.0, length)
    } else {
        clock.rem_euclid(length)
    }
}

/// Gob::Animate's weight step: up by the frame time over the transition (at once without one).
fn weight_up(weight: f32, dt: f32, transition: f32) -> f32 {
    if transition > 0.0 { (weight + dt / transition).min(1.0) } else { 1.0 }
}

/// Directional system-star & planetary-bounce illumination for exterior space-battle meshes
/// (`154har` orbital battle outside bridge windows), keeping interior module rooms & crew untouched.
#[derive(Clone, Copy, Debug)]
pub struct SpaceSun {
    /// Unit vector pointing TOWARD the system's star (warm golden-white key light).
    pub sun_dir: Vec3,
    /// Key starlight intensity multiplier.
    pub sun_intensity: f32,
    /// Unit vector pointing TOWARD the sunlit planet below for cool atmospheric bounce fill.
    pub planet_dir: Vec3,
}

/// Classifies exterior `154har` space-battle meshes for dedicated per-fragment system-star
/// orbital shading (`1` = warship/fighter/debris hull, `2` = Prime Malachor V planet globe,
/// `3` = additive ILM hot-core ion thruster glow, `4` = translucent Fresnel deflector-shield ripple,
/// `5` = radial soft-edge plasma explosion billboard, `6` = solid opaque tactical holoprojector,
/// `0` = vanilla).
pub(crate) fn space_lit_mode(name: &str, blending: Blend) -> u8 {
    if blending == Blend::Additive {
        if name.starts_with("pr_battle_ship_eng_") || name.starts_with("pr_battle_fighter_eng_") {
            return 3;
        }
        if name.starts_with("pr_battle_shield_flare_") {
            return 4;
        }
        if name.starts_with("pr_battle_fireball_") || name.eq_ignore_ascii_case("pr_arrival_hull_flash") {
            return 5;
        }
        return 0;
    }
    if blending != Blend::Opaque {
        return 0;
    }
    if name.eq_ignore_ascii_case("pr_malachor_prime_globe") {
        2
    } else if name.eq_ignore_ascii_case("pr_mal_holo_projection") {
        6
    } else if name.starts_with("pr_battle_ship_")
        || name.starts_with("pr_battle_fighter_")
        || name.starts_with("pr_battle_debris_")
    {
        1
    } else {
        0
    }
}

pub struct Scene {
    pub instances: Vec<Instance>,
    pub items: Vec<DrawItem>,
    pub lights: Vec<Light>,
    pub lighting: ActiveLighting,
    pub alpha_test: f32,
    /// `.are` DefaultEnvMap (used when a texture TXI specifies `envmaptexture default` or `bumpyshinytexture default`).
    pub default_env_map: Option<String>,
    pub time: f32,
    pub emitters: Vec<SceneEmitter>,
    /// The C runtime's rand stream the emitters draw from (srand(1) is the CRT's start).
    pub rand: MsvcRand,
    /// When the particles were last stepped.
    pub particle_time: f32,
    /// The creature whose shadow light casts the shadows (the player), if any.
    pub shadow_focus: Option<usize>,
    /// The player's shadow switch (internal field) as the game holds it: on unless `--state` read it
    /// off (src/shadows.rs, Scene::shadow_on).
    pub player_shadow_on: bool,
    /// The shadow pass's strength: faded in (1) unless `--state`
    /// read the game's (src/shadows.rs, sidecar_shadow_strength).
    pub shadow_strength: f32,
    /// The renderer's shadows switch; the pass draws nothing when off.
    pub shadows_enabled: bool,
    /// The renderer's grass switch; grass is not drawn when off.
    pub grass_enabled: bool,
    /// The Gobs' light records' fades (record, written to each light's by
    /// EnableHighestPriorityLightsFade ) as `--state` read them from the sidecar's
    /// `"lights"` key: per instance, (light index, fade). A light of a Gob's set that is not
    /// here draws at 1 (faded in); src/gob_lights.rs `step_record` is the rule over time (not
    /// stepped by redemption yet: only the captured frame's fades are reproduced).
    pub light_fades: std::collections::HashMap<usize, Vec<(usize, f32)>>,
    /// The meshes that cast shadows.
    pub shadow_casters: Vec<crate::shadows::ShadowCaster>,
    /// The rooms' walkmesh triangles, for the lens flares' view test.
    pub occluders: Vec<crate::flares::Occluder>,
    /// 2D spatial grid indexing `occluders` triangles for O(1) particle bounce queries.
    occluder_grid: OccluderGrid,
    /// The dangly meshes' moving vertices.
    pub dangly: Vec<crate::dangly::DanglyState>,
    /// When the dangly meshes were last moved.
    pub dangly_time: f32,
    /// The scene's wind (src/wind.rs) and when it last moved on.
    pub wind: crate::wind::Wind,
    pub wind_time: f32,
    /// The camera's position as the viewer last gave it (`set_view`): the emitter sort's and
    /// the spread's dead-space turn's, the grass's distances.
    pub camera_at: Option<Vec3>,
    /// The grass cells' blades as sways them (src/grass.rs), and whether a still's
    /// warm-up has run them.
    pub grass_sway: Vec<crate::grass::Swaying>,
    pub grass_warmed: bool,
    /// animations.2da, for the creatures' animation names (client_anim.rs).
    pub animations: Option<Rc<tsl_formats::twoda::TwoDA>>,
    /// Its flags as the client's Animation* tests read them.
    pub anim_table: Rc<crate::client_anim::AnimTable>,
    pub dialog_anim: Rc<crate::ingame_dialog_anim::DialogAnimTables>,
    /// The client's frame time not yet given to the creatures (they count whole milliseconds).
    pub client_carry: f32,
    /// The client's clock in whole milliseconds (the world time AIUpdate reads, ai_scene.rs).
    pub client_ms: u64,
    /// the engine globals AIUpdate writes (the CSWCCombatAttackData static's guard and zeroed byte, the static).
    pub ai_globals: Vec<(u32, u32)>,
    /// The idle fidgets wait.
    pub fidgets_held: bool,
    /// The conversation's animation the driven creature's own pick last left alone (
    /// returns at AnimationDialog), so that the log says it once per animation.
    pub drive_left: Option<(usize, u16)>,
    pub drive_held: bool,
    /// The instance the hold last applied to.
    drive_was_held: Option<usize>,
    /// The in-game GUI's (CSWCObject::SetAnimation holds a creature a cutscene animation
    /// took off its place while it is set): the conversation up is an animated cut (the DLG's
    /// AnimatedCut byte).
    pub dialog_gui: bool,
    /// CClientExoApp::GetPausedByCombat: the game stopped by combat (the weapon draw waits).
    pub paused_by_combat: bool,
    /// : the client's movement input is moving the player (a draw plays on the
    /// upper body instead of as an animation of its own).
    pub input_moving: bool,
    /// Lip sync: a talking head instance's pose blend of its
    /// "talk" animation `(v_prev, v_next, factor)` directly blending between the two surrounding
    /// viseme keyframes instead of scrubbing across
    /// unrelated intermediate mouth shapes. The face nodes it moves are posed for the frame only.
    pub visemes: std::collections::HashMap<usize, (f32, f32, f32)>,
    /// The area's rain, snow and lightning (src/weather.rs), when it has any.
    pub weather: Option<crate::weather::Weather>,
    /// The room pass's texture groups (src/room_gob.rs), in the order the rooms loaded them.
    pub texture_order: crate::room_gob::TextureOrder,
    /// The rooms whose lights the Gobs can take (src/gob_lights.rs: the current room and what
    /// it sees).
    pub light_rooms: crate::gob_lights::RoomLights,
    /// The meshes whose self-illumination and alpha animate (src/material_anim.rs).
    pub material_anims: crate::material_anim::MaterialAnims,
    /// The creatures' head turns (src/head_turn.rs: CSWCCreature::LookAt).
    pub head_turns: crate::head_turn::HeadTurns,
    /// The visual effects on the objects (src/vfx.rs).
    pub vfx: crate::vfx::Vfx,
    /// The lightsaber blades and their trails (src/saber.rs).
    pub sabers: crate::saber::Sabers,
    /// The bolts, swings and hit sparks (src/combat_fx.rs).
    pub combat_fx: crate::combat_fx::CombatFx,
    /// The creatures' sound-set rows, appearances and equipped base items (--sound).
    pub creature_audio: std::collections::HashMap<u32, crate::sound_calls::CreatureAudio>,
    /// What the Gobs carry for the draws' fragment state (src/fragment_view.rs: Force sight's highlight, the
    /// hologram flag, the GPU class).
    pub gob_flags: crate::fragment_view::GobFlags,
    /// Optional per-room particle emitter RGB tint override (used e.g. for Visas's Undivided purple
    /// meditation smoke in Ravager room `851nih46`).
    pub room_emitter_tint: Option<(String, [f32; 3])>,
    /// Optional live animated 3D space battle outside the `154har` Command Ship Bridge windows.
    pub malachor_battle: Option<crate::malachor_bridge::WindowBattle>,
    /// Optional directional system-star lighting for exterior space-battle ships & planet (`154har`).
    pub space_sun: Option<SpaceSun>,
    /// Dynamic per-frame RGBA8 textures updated on CPU and uploaded to GPU via `queue.write_texture`
    /// (keyed by lowercase texture name -> `(width, height, rgba_bytes, generation)`).
    pub dynamic_textures: std::collections::HashMap<String, (u32, u32, Vec<u8>, u64)>,
    /// Area module tag (e.g. `"301nar"`, `"601dan"`, `"154har"`).
    pub area_module: String,
    /// Optional Nar Shaddaa M4 sky-traffic & neon light animation state.
    pub nar_shaddaa: Option<crate::nar_shaddaa::NarShaddaaState>,
    /// Optional Telos Surface (`231tel`/`233tel`) Restoration Shield & 4K sky animation state.
    pub restoration_shields: Option<crate::restoration_shields::RestorationShieldState>,
    /// Last animation name requested per instance via `play_channel`/`set_animation` (even if the
    /// vanilla carrier `.mdl` lacks that clip, e.g. `plc_bag02` receiving `"open"`/`"close"`),
    /// kept on `Scene` so `Instance` struct layout remains untouched across all files.
    requested_anims: std::collections::HashMap<usize, (String, f32)>,
    /// Retained end-keyframe transforms `(model_ptr, Vec<(node_idx, pos, rot, scale)>)` for
    /// model-local hood toggle clips (`offhood` / `onhood` on `P_HandmaidenBB`), so `*hood*` bones
    /// stay at their toggled end pose when supermodel clips (`pause1`/`walk`/`run`) lack hood keys.
    /// Kept on `Scene` so `Instance` struct layout remains untouched across external modules.
    retained_hoods: std::collections::HashMap<usize, (usize, Vec<(usize, Vec3, Quat, f32)>)>,
    /// Per-instance cached base transform for static unanimated rooms/props so `Scene::update`
    /// skips cloning `rest`/`skin_local` and recomputing `pose.world()` every frame.
    static_base_cache: Vec<Option<(usize, Mat4)>>,
    /// Set `true` after `Scene::build` runs its parallel `upgrade_armor_and_gear_textures` batch
    /// so subsequent live creature spawns & equipment/weapon swaps (`Scene::add`) immediately
    /// receive galaxy-wide armor/robe/gear enhancement in ~1ms via RAM/disk cache.
    armor_post_build: bool,
    /// Generation counter bumped whenever an existing instance's `placed.template` is updated
    /// in-place at runtime (e.g. `pr_tsf_korr` -> `pr_npc_meilin_korr` or `pr_261_shadow`),
    /// prompting `Gpu::sync_dynamic_redeemed_models` to rescan overrides even when `instances.len()`
    /// did not change.
    pub redeemed_override_gen: u64,
    /// Per-`DrawItem` live GPU visibility flags (`hidden_items[item_idx] == true` skips drawing
    /// `scene.items[item_idx]` in main, sun-shadow, and PBR passes without mutating `Geometry`
    /// or re-uploading vertex buffers). Kept on `Scene` so `DrawItem` struct layout stays untouched.
    pub hidden_items: Vec<bool>,
    /// Live count of `true` entries in `hidden_items`, enabling O(1) short-circuiting even after
    /// items are hidden and subsequently restored.
    hidden_item_count: usize,
    /// Per-`Instance` Stage 0 PBR skybox background flags (populated by `add_synthetic_item`
    /// whenever `is_skybox_bg == true`, even for zero-geometry PBR anchors, or via
    /// `set_instance_skybox_bg`). Kept on `Scene` so `Instance` struct layout stays untouched.
    pub skybox_instances: Vec<bool>,
    /// Runtime-managed translucent shimmering blue door forcefield film instances keyed by
    /// door instance index (e.g. `101per` Atton's holding cell `PrisonRoomDr`).
    door_energy_shields: std::collections::HashMap<usize, usize>,
    /// Cached per-creature runtime hologram `DrawItem` clone sets keyed by body instance index
    /// so `Scene::set_creature_hologram` can toggle vanilla MDL and PBR GLB actors into/out of
    /// the native `holotex` cyan hologram path with zero buffer leaks.
    creature_holo_clones: std::collections::HashMap<usize, HoloCloneSet>,
    /// True when `plc_plstccrt` is actively overridden by `pr_env_plasteel_cyl.glb` (Entry #93 /
    /// #112) so damaged plasteel cylinder spark emitters remap onto the GLB front `-Y` door seam.
    pub plc_plstccrt_glb_active: bool,
}

#[derive(Default)]
struct HoloCloneSet {
    orig_items: Vec<usize>,
    holo_items: Vec<usize>,
    parts: Vec<usize>,
}

fn mesh_geometry(mesh: &tsl_formats::mdl::Mesh) -> Option<Geometry> {
    let positions: Vec<[f32; 3]> =
        if mesh.vertex_data.positions.len() == mesh.vertices.len() { mesh.vertex_data.positions.clone() } else { mesh.vertices.clone() };
    if positions.is_empty() {
        return None;
    }
    let n = positions.len();
    let indices: Vec<u32> = if mesh.index_lists.iter().any(|list| !list.is_empty()) {
        mesh.index_lists.iter().flat_map(|list| list.iter().copied()).map(|i| i as u32).collect()
    } else {
        mesh.faces.iter().flat_map(|f| f.vertices).map(|i| i as u32).collect()
    };
    if indices.is_empty() || indices.iter().any(|&i| i as usize >= n) {
        return None;
    }
    let normals = if mesh.vertex_data.normals.len() == n { mesh.vertex_data.normals.clone() } else { vec![[0.0, 0.0, 1.0]; n] };
    let uv0 = if mesh.vertex_data.uvs[0].len() == n { mesh.vertex_data.uvs[0].clone() } else { vec![[0.0; 2]; n] };
    let uv1 = if mesh.vertex_data.uvs[1].len() == n { mesh.vertex_data.uvs[1].clone() } else { uv0.clone() };
    Some(Geometry { positions, normals, uv0, uv1, indices })
}

/// Returns `true` when `anim_name` is an explicit hood toggle (`offhood` / `onhood`) or a
/// model-local (`inst.model`) animation that drives `*hood*` bones (e.g. `P_HandmaidenBB`'s
/// `mhood_g`, `mfhood_g`, `rhood_g`, `lhood_g`).
fn is_hood_toggle_anim(inst: &Instance, anim_name: &str) -> bool {
    if anim_name.eq_ignore_ascii_case("offhood") || anim_name.eq_ignore_ascii_case("onhood") {
        return true;
    }
    inst.model.animations.iter().any(|a| {
        a.name.eq_ignore_ascii_case(anim_name)
            && a.nodes.iter().any(|n| n.name.to_ascii_lowercase().contains("hood"))
    })
}

/// Samples a hood-toggle animation at its end keyframe (`animation.length`) and returns ONLY the
/// `(node_idx, local_pos, local_rot, local_scale)` transforms for `*hood*` nodes touched by that
/// animation (never body/face bones like `torso_g` or `f_rbrw_g`).
fn capture_retained_hood_from_anim(
    inst: &Instance,
    anim_name: &str,
) -> Option<Vec<(usize, Vec3, Quat, f32)>> {
    let is_named = anim_name.eq_ignore_ascii_case("offhood") || anim_name.eq_ignore_ascii_case("onhood");
    let (animation, scale) = if is_named {
        inst.find_anim_scaled(anim_name)?
    } else {
        let a = inst
            .model
            .animations
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(anim_name))?;
        if !a.nodes.iter().any(|n| n.name.to_ascii_lowercase().contains("hood")) {
            return None;
        }
        (a, inst.chain_scales.first().copied().unwrap_or(1.0))
    };

    let mut end_pose = inst.rest.clone();
    end_pose.animate_at(&inst.rest, &inst.model, animation, animation.length, scale);

    let mut retained: Vec<(usize, Vec3, Quat, f32)> = Vec::new();
    for anim_node in &animation.nodes {
        if !anim_node.name.to_ascii_lowercase().contains("hood") {
            continue;
        }
        let Some(index) = inst.model.find(&anim_node.name) else {
            continue;
        };
        if !anim::animated(&inst.model, index) {
            continue;
        }
        let (pos, rot) = end_pose.local[index];
        let scl = end_pose.scale.get(index).copied().unwrap_or(1.0);
        if let Some(existing) = retained.iter_mut().find(|(idx, _, _, _)| *idx == index) {
            *existing = (index, pos, rot, scl);
        } else {
            retained.push((index, pos, rot, scl));
        }
    }
    (!retained.is_empty()).then_some(retained)
}

/// Applies retained `*hood*` end-keyframe transforms onto `target` before the active animation
/// evaluates, verifying that `inst.model` matches the pointer the hood pose was captured from.
fn apply_retained_hood(
    inst: &Instance,
    retained_hoods: &std::collections::HashMap<usize, (usize, Vec<(usize, Vec3, Quat, f32)>)>,
    instance: usize,
    target: &mut Pose,
) {
    let Some((model_ptr, entries)) = retained_hoods.get(&instance) else {
        return;
    };
    if *model_ptr != Rc::as_ptr(&inst.model) as usize {
        return;
    }
    for &(idx, pos, rot, scl) in entries {
        if let Some(slot) = target.local.get_mut(idx) {
            *slot = (pos, rot);
        }
        if let Some(s) = target.scale.get_mut(idx) {
            *s = scl;
        }
    }
}

/// The non-empty texture name, or None for "NULL" and blanks.
fn texture_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("null")).then_some(name)
}

impl Scene {
    /// An empty scene for offline unit tests.
    pub fn blank() -> Scene {
        Scene {
            instances: Vec::new(),
            items: Vec::new(),
            lights: Vec::new(),
            lighting: crate::area::Lighting::default().active(),
            alpha_test: 0.35,
            default_env_map: None,
            time: 0.0,
            emitters: Vec::new(),
            rand: MsvcRand::seed(1),
            particle_time: 0.0,
            shadow_focus: None,
            player_shadow_on: true,
            shadow_strength: 1.0,
            shadows_enabled: true,
            grass_enabled: true,
            light_fades: std::collections::HashMap::new(),
            shadow_casters: Vec::new(),
            occluders: Vec::new(),
            occluder_grid: OccluderGrid::default(),
            dangly: Vec::new(),
            dangly_time: 0.0,
            wind: crate::wind::Wind::new(&mut MsvcRand::seed(1)),
            wind_time: 0.0,
            camera_at: None,
            grass_sway: Vec::new(),
            grass_warmed: false,
            animations: None,
            anim_table: Rc::new(Default::default()),
            dialog_anim: Rc::new(Default::default()),
            client_carry: 0.0,
            client_ms: 0,
            ai_globals: Vec::new(),
            fidgets_held: false,
            drive_left: None,
            drive_held: false,
            drive_was_held: None,
            dialog_gui: false,
            paused_by_combat: false,
            input_moving: false,
            visemes: std::collections::HashMap::new(),
            weather: None,
            texture_order: Default::default(),
            light_rooms: crate::gob_lights::RoomLights::default(),
            material_anims: Default::default(),
            head_turns: Default::default(),
            vfx: Default::default(),
            sabers: Default::default(),
            combat_fx: Default::default(),
            creature_audio: Default::default(),
            gob_flags: Default::default(),
            room_emitter_tint: None,
            malachor_battle: None,
            space_sun: None,
            dynamic_textures: std::collections::HashMap::new(),
            area_module: String::new(),
            nar_shaddaa: None,
            restoration_shields: None,
            requested_anims: std::collections::HashMap::new(),
            retained_hoods: std::collections::HashMap::new(),
            static_base_cache: Vec::new(),
            armor_post_build: false,
            redeemed_override_gen: 0,
            hidden_items: Vec::new(),
            hidden_item_count: 0,
            skybox_instances: Vec::new(),
            door_energy_shields: std::collections::HashMap::new(),
            creature_holo_clones: std::collections::HashMap::new(),
            plc_plstccrt_glb_active: false,
        }
    }

    /// Toggles live per-frame GPU visibility for a single `scene.items[item_idx]` without
    /// mutating its `Geometry` or requiring GPU buffer re-upload (e.g. hiding/restoring retail
    /// `003eboq` `skybox_*` submeshes while preserving cockpit glass `Plane06` on the same room).
    #[inline]
    pub fn set_item_hidden(&mut self, item_idx: usize, hidden: bool) {
        if item_idx >= self.items.len() {
            return;
        }
        if hidden {
            if self.hidden_items.len() <= item_idx {
                self.hidden_items.resize(item_idx + 1, false);
            }
            if !self.hidden_items[item_idx] {
                self.hidden_items[item_idx] = true;
                self.hidden_item_count += 1;
            }
        } else if let Some(slot) = self.hidden_items.get_mut(item_idx)
            && *slot
        {
            *slot = false;
            self.hidden_item_count = self.hidden_item_count.saturating_sub(1);
        }
    }

    /// Returns the number of `scene.items` entries currently hidden via [`Scene::set_item_hidden`].
    #[inline]
    pub fn hidden_item_count(&self) -> usize {
        self.hidden_item_count
    }

    /// Returns `true` if `scene.items[item_idx]` is currently hidden via [`Scene::set_item_hidden`].
    #[inline]
    pub fn item_hidden(&self, item_idx: usize) -> bool {
        self.hidden_items.get(item_idx).copied().unwrap_or(false)
    }

    /// Returns `true` if `inst_idx` owns at least one `DrawItem` in `self.items` and ALL of its
    /// items are currently hidden via [`Scene::set_item_hidden`]. Short-circuits in O(1) whenever
    /// `hidden_item_count == 0` (even after hiding and restoring items).
    #[inline]
    pub fn instance_all_items_hidden(&self, inst_idx: usize) -> bool {
        if self.hidden_item_count == 0 {
            return false;
        }
        let mut saw_any = false;
        for (idx, item) in self.items.iter().enumerate() {
            if item.instance == inst_idx {
                saw_any = true;
                if !self.item_hidden(idx) {
                    return false;
                }
            }
        }
        saw_any
    }

    /// Marks or clears `inst_idx` as a Stage 0 PBR skybox background dome (works for both
    /// `DrawItem`-backed instances and zero-geometry `[[room_replacements]]` PBR anchors).
    #[inline]
    pub fn set_instance_skybox_bg(&mut self, inst_idx: usize, is_skybox: bool) {
        if inst_idx >= self.instances.len() {
            return;
        }
        if is_skybox {
            if self.skybox_instances.len() <= inst_idx {
                self.skybox_instances.resize(inst_idx + 1, false);
            }
            self.skybox_instances[inst_idx] = true;
        } else if let Some(slot) = self.skybox_instances.get_mut(inst_idx) {
            *slot = false;
        }
    }

    /// Returns `true` when `inst_idx` is flagged as a skybox background via either
    /// [`Scene::set_instance_skybox_bg`] or any owned `DrawItem` with `is_skybox_bg == true`.
    #[inline]
    pub fn instance_is_skybox_bg(&self, inst_idx: usize) -> bool {
        if self.skybox_instances.get(inst_idx).copied().unwrap_or(false) {
            return true;
        }
        self.items
            .iter()
            .any(|item| item.instance == inst_idx && item.is_skybox_bg)
    }

    /// Returns `false` if `inst_idx` is a skybox, owns `DrawItem`s that all disable fog
    /// (`affected_by_fog == false`), or is a zero-geometry synthetic anchor whose
    /// `model.affected_by_fog == false`.
    #[inline]
    pub fn instance_affected_by_fog(&self, inst_idx: usize) -> bool {
        if self.instance_is_skybox_bg(inst_idx) {
            return false;
        }
        let mut saw_any = false;
        for item in &self.items {
            if item.instance == inst_idx {
                saw_any = true;
                if item.affected_by_fog {
                    return true;
                }
            }
        }
        if saw_any {
            false
        } else {
            self.instances.get(inst_idx).map_or(true, |i| i.model.affected_by_fog)
        }
    }

    /// Builds the scene for an area: rooms, the sun, and (if loaded) the objects.
    pub fn build(res: &mut Resources, area: &Area, time: f32) -> Scene {
        let mut scene = Scene {
            instances: Vec::new(),
            items: Vec::new(),
            lights: Vec::new(),
            lighting: area.lighting.active(),
            alpha_test: area.lighting.alpha_test,
            default_env_map: area.lighting.default_env_map.clone(),
            time,
            emitters: Vec::new(),
            rand: MsvcRand::seed(1),
            particle_time: time,
            shadow_focus: None,
            player_shadow_on: true,
            shadow_strength: 1.0,
            shadows_enabled: true,
            grass_enabled: true,
            light_fades: std::collections::HashMap::new(),
            shadow_casters: Vec::new(),
            occluders: Vec::new(),
            occluder_grid: OccluderGrid::default(),
            dangly: Vec::new(),
            dangly_time: time,
            wind: crate::wind::Wind::new(&mut MsvcRand::seed(1)),
            wind_time: time,
            camera_at: None,
            grass_sway: Vec::new(),
            grass_warmed: false,
            animations: res.table("animations"),
            anim_table: Rc::new(res.table("animations").map(|t| crate::client_anim::AnimTable::new(&t)).unwrap_or_default()),
            dialog_anim: Rc::new(res.table("animations").map(|t| crate::ingame_dialog_anim::DialogAnimTables::new(&t, res.table("dialoganimations").as_deref())).unwrap_or_default()),
            client_carry: 0.0,
            client_ms: 0,
            ai_globals: Vec::new(),
            fidgets_held: false,
            drive_left: None,
            drive_held: false,
            drive_was_held: None,
            dialog_gui: false,
            paused_by_combat: false,
            input_moving: false,
            visemes: std::collections::HashMap::new(),
            weather: None,
            texture_order: Default::default(),
            light_rooms: crate::gob_lights::RoomLights::default(),
            material_anims: Default::default(),
            head_turns: Default::default(),
            vfx: Default::default(),
            sabers: Default::default(),
            combat_fx: Default::default(),
            creature_audio: Default::default(),
            gob_flags: Default::default(),
            room_emitter_tint: None,
            malachor_battle: None,
            space_sun: None,
            dynamic_textures: std::collections::HashMap::new(),
            area_module: area.module.clone(),
            nar_shaddaa: None,
            restoration_shields: None,
            requested_anims: std::collections::HashMap::new(),
            retained_hoods: std::collections::HashMap::new(),
            static_base_cache: Vec::new(),
            armor_post_build: false,
            redeemed_override_gen: 0,
            hidden_items: Vec::new(),
            hidden_item_count: 0,
            skybox_instances: Vec::new(),
            door_energy_shields: std::collections::HashMap::new(),
            creature_holo_clones: std::collections::HashMap::new(),
            plc_plstccrt_glb_active: false,
        };
        scene.wind.set_power(area.lighting.wind_power);
        // The visual effects load through resources of their own, made at the first effect.
        scene.set_vfx_source(res.root().to_path_buf(), res.module.clone(), crate::resources::DEFAULT_TEXTURE_PACK.to_string());
        scene.set_vfx_anim_packs(res.anim_packs_cloned());

        let timing_on = crate::planetary_lighting::log_load_timing();
        let t_build_start = std::time::Instant::now();

        let mut model_names: Vec<String> = Vec::with_capacity(area.rooms.len() + area.objects.len() * 2 + 2);
        for room in &area.rooms {
            model_names.push(room.model.clone());
        }
        for obj in &area.objects {
            model_names.push(obj.model.clone());
            if let Some(head) = &obj.head {
                model_names.push(head.clone());
            }
            for w in &obj.weapons {
                model_names.push(w.model.clone());
            }
        }
        model_names.push("gidy_sun".to_string());
        res.preload_models(&model_names);

        // Preload multi-hop supermodels, chunk models, and all mesh/emitter/flare/grass/TXI-envmap
        // textures in parallel batches before `scene.add` so `scene.add` rarely touches disk.
        let mut discovered_models: std::collections::HashSet<String> =
            model_names.iter().map(|s| s.to_ascii_lowercase()).collect();
        let mut frontier: Vec<String> = model_names.clone();
        let mut all_loaded_models: Vec<String> = model_names.clone();
        for _hop in 0..4 {
            let mut next_models: Vec<String> = Vec::new();
            for name in &frontier {
                if let Some(mdl) = res.cached_model(name) {
                    if let Some(sm) = &mdl.supermodel {
                        let key = sm.trim().to_ascii_lowercase();
                        if !key.is_empty() && discovered_models.insert(key.clone()) {
                            next_models.push(key);
                        }
                    }
                    for node in &mdl.nodes {
                        if let Part::Emitter(e) = &node.part {
                            let chunk = e.chunk_name.trim().to_ascii_lowercase();
                            if !chunk.is_empty() && chunk != "null" && discovered_models.insert(chunk.clone()) {
                                next_models.push(chunk);
                            }
                        }
                    }
                }
            }
            if next_models.is_empty() {
                break;
            }
            res.preload_models(&next_models);
            all_loaded_models.extend(next_models.iter().cloned());
            frontier = next_models;
        }

        let t_after_models = std::time::Instant::now();

        let mut tex_names: Vec<String> = Vec::with_capacity(all_loaded_models.len() * 4);
        for name in &all_loaded_models {
            if let Some(mdl) = res.cached_model(name) {
                for node in &mdl.nodes {
                    match &node.part {
                        Part::Mesh(mesh) => {
                            if let Some(t0) = texture_name(&mesh.textures[0]) {
                                tex_names.push(t0.to_string());
                            }
                            if mesh.lightmapped
                                && let Some(t1) = texture_name(&mesh.textures[1])
                            {
                                tex_names.push(t1.to_string());
                            }
                        }
                        Part::Emitter(emitter) => {
                            if let Some(t) = texture_name(&emitter.texture) {
                                tex_names.push(t.to_string());
                            }
                        }
                        Part::Light(light) => {
                            for ft in &light.flare_textures {
                                if let Some(t) = texture_name(ft) {
                                    tex_names.push(t.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        for obj in &area.objects {
            if let Some(t) = &obj.texture {
                tex_names.push(t.clone());
            }
            if let Some(ht) = &obj.head_texture {
                tex_names.push(ht.clone());
            }
        }
        if let Some(dem) = &area.lighting.default_env_map {
            tex_names.push(dem.clone());
        }
        if area.lighting.grass.active()
            && let Some(gt) = texture_name(&area.lighting.grass.texture)
        {
            tex_names.push(gt.to_string());
        }
        tex_names.push("cm_baremetal".to_string());
        res.preload_textures(&tex_names);

        // Preload TXI-referenced envmaps (`envmaptexture` / `bumpyshinytexture`) in parallel too.
        let mut env_tex_names: Vec<String> = Vec::new();
        for name in &tex_names {
            if let Some(loaded) = res.cached_texture(name) {
                for key in ["envmaptexture", "bumpyshinytexture"] {
                    if let Some(spec) = loaded.txi.texture(key)
                        && !spec.eq_ignore_ascii_case("default")
                        && let Some(clean) = texture_name(spec)
                    {
                        env_tex_names.push(clean.to_string());
                    }
                }
            }
        }
        if !env_tex_names.is_empty() {
            res.preload_textures(&env_tex_names);
        }

        let t_after_textures = std::time::Instant::now();

        for room in &area.rooms {
            scene.add(res, room.clone(), None);
        }
        for object in &area.objects {
            scene.add_object(res, object);
        }
        let t_after_add = std::time::Instant::now();

        crate::texture_upgrade::upgrade_scene_textures(&mut scene, res, &area.module);
        crate::texture_upgrade::upgrade_armor_and_gear_textures(&mut scene, res);
        scene.armor_post_build = true;
        let t_after_upgrade = std::time::Instant::now();

        crate::env_overhaul::apply_sky_dome(&mut scene, res, area);
        let _ = crate::polar_snow::apply_polar_plateau_ground_patch(&mut scene, area);
        let shield_state = crate::restoration_shields::apply_telos_surface_sky_and_shields(&mut scene, res, area);
        if shield_state.sky_swapped
            || shield_state.canopy_beams_added > 0
            || shield_state.sun_shafts_added > 0
            || !shield_state.beacons.is_empty()
        {
            scene.restoration_shields = Some(shield_state);
        }
        if crate::gpu::telos_surface::is_telos_surface_module(&area.module) {
            crate::gpu::telos_surface::clear_water_ripples();
            crate::gpu::telos_surface::set_water_level_z(
                crate::gpu::telos_surface::DEFAULT_TELOS_SURFACE_WATER_Z,
            );
            scene.set_water_level_z(crate::gpu::telos_surface::DEFAULT_TELOS_SURFACE_WATER_Z);
        }
        crate::nar_shaddaa::apply_nar_shaddaa(&mut scene, res, area);
        let env_keys = crate::env_overhaul::active_env_override_keys();
        crate::env_overhaul::guard_tweak_and_non_placeable_overrides(&mut scene, &env_keys);
        scene.plc_plstccrt_glb_active = env_keys.contains("plc_plstccrt")
            && !crate::texture_upgrade::is_r4_excluded_module(&scene.area_module);
        let t_after_overhaul = std::time::Instant::now();

        scene.add_grass(res, area);
        scene.add_sun(res, area);
        scene.light_rooms = crate::gob_lights::RoomLights::new(res, area, &scene);
        scene.add_occluders();
        scene.weather = crate::weather::Weather::attach(&mut scene, res, area);
        scene.take_head_tracks(area);
        scene.creature_audio = area.creature_audio.clone();
        scene.gob_flags = crate::fragment_view::GobFlags::new(&scene.instances, area, res);
        scene.warm_up(time);
        if timing_on {
            eprintln!(
                "load timing [{} Scene::build]: preload_models={:.1}ms preload_tex={:.1}ms add={:.1}ms tex_upgrade={:.1}ms sky_nar={:.1}ms rest={:.1}ms total={:.1}ms",
                area.module,
                (t_after_models - t_build_start).as_secs_f64() * 1000.0,
                (t_after_textures - t_after_models).as_secs_f64() * 1000.0,
                (t_after_add - t_after_textures).as_secs_f64() * 1000.0,
                (t_after_upgrade - t_after_add).as_secs_f64() * 1000.0,
                (t_after_overhaul - t_after_upgrade).as_secs_f64() * 1000.0,
                t_after_overhaul.elapsed().as_secs_f64() * 1000.0,
                t_build_start.elapsed().as_secs_f64() * 1000.0,
            );
        }
        scene
    }

    /// Prefetches all creature, door, and placeable models and textures for `sim_area` into
    /// `self.vfx.res` in parallel across CPU cores before `load_hold` pumps `'A'`/`'P'` records.
    pub fn prefetch_sim_area(&mut self, sim_area: &crate::area::SimArea, _module: &str) {
        let Ok(mut res) = self.own_resources() else {
            return;
        };
        let mut model_names: Vec<String> = Vec::with_capacity(sim_area.objects.len() * 2);
        let mut tex_names: Vec<String> = Vec::with_capacity(sim_area.objects.len() * 2);
        for thing in sim_area.objects.values() {
            match thing {
                tsl_sim::Thing::Creature(c) => {
                    if let Ok(p) = crate::area::creature_placed(&mut res, &c.data) {
                        model_names.push(p.model);
                        if let Some(h) = p.head {
                            model_names.push(h);
                        }
                        for w in p.weapons {
                            model_names.push(w.model);
                        }
                        if let Some(t) = p.texture {
                            tex_names.push(t);
                        }
                        if let Some(ht) = p.head_texture {
                            tex_names.push(ht);
                        }
                    }
                }
                tsl_sim::Thing::Placeable(p) => {
                    if let Ok(pl) = crate::area::placeable_placed(&mut res, p) {
                        model_names.push(pl.model);
                        if let Some(t) = pl.texture {
                            tex_names.push(t);
                        }
                    }
                }
                tsl_sim::Thing::Door(d) => {
                    if let Ok(Some(model)) = crate::area::door_model(&mut res, d.appearance, d.generic_type) {
                        model_names.push(model);
                    }
                }
                _ => {}
            }
        }
        res.preload_models(&model_names);
        let mut discovered: std::collections::HashSet<String> =
            model_names.iter().map(|s| s.to_ascii_lowercase()).collect();
        let mut frontier = model_names.clone();
        let mut all_models = model_names;
        for _ in 0..4 {
            let mut next = Vec::new();
            for name in &frontier {
                if let Some(mdl) = res.cached_model(name) {
                    if let Some(sm) = &mdl.supermodel {
                        let key = sm.trim().to_ascii_lowercase();
                        if !key.is_empty() && discovered.insert(key.clone()) {
                            next.push(key);
                        }
                    }
                    for node in &mdl.nodes {
                        if let Part::Emitter(e) = &node.part {
                            let chunk = e.chunk_name.trim().to_ascii_lowercase();
                            if !chunk.is_empty() && chunk != "null" && discovered.insert(chunk.clone()) {
                                next.push(chunk);
                            }
                        }
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            res.preload_models(&next);
            all_models.extend(next.iter().cloned());
            frontier = next;
        }
        for name in &all_models {
            if let Some(mdl) = res.cached_model(name) {
                for node in &mdl.nodes {
                    match &node.part {
                        Part::Mesh(mesh) => {
                            if let Some(t0) = texture_name(&mesh.textures[0]) {
                                tex_names.push(t0.to_string());
                            }
                            if mesh.lightmapped
                                && let Some(t1) = texture_name(&mesh.textures[1])
                            {
                                tex_names.push(t1.to_string());
                            }
                        }
                        Part::Emitter(emitter) => {
                            if let Some(t) = texture_name(&emitter.texture) {
                                tex_names.push(t.to_string());
                            }
                        }
                        Part::Light(light) => {
                            for ft in &light.flare_textures {
                                if let Some(t) = texture_name(ft) {
                                    tex_names.push(t.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        res.preload_textures(&tex_names);
        self.vfx.res = Some(res);
    }

    /// Appends a runtime-constructed procedural `Instance` and optional `DrawItem` cleanly
    /// (used for planetary sky domes, Nar Shaddaa chasm skylines/traffic rings/banners, and
    /// Tier-3 `.glb` anchor instances).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_synthetic_item(
        &mut self,
        name: &str,
        placed: Placed,
        geometry: Geometry,
        material: Material,
        is_skybox_bg: bool,
        force_visible: bool,
        affected_by_fog: bool,
    ) -> usize {
        let index = self.instances.len();
        let base = Mat4::from_rotation_translation(Quat::from_rotation_z(placed.facing), Vec3::from(placed.position));
        let model = Rc::new(Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: name.to_string(),
            classification: if placed.kind == ObjectKind::Room { 0 } else { 0x20 },
            subclassification: 0,
            unknown: 0,
            affected_by_fog,
            node_count: 1,
            child_model_count: 0,
            bounding_box: [[-1.0; 3], [1.0; 3]],
            radius: 12.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec![name.to_string()],
            nodes: vec![tsl_formats::mdl::Node {
                flags: tsl_formats::mdl::NODE_HEADER,
                supernode: 0,
                name_index: 0,
                name: name.to_string(),
                parent: None,
                children: Vec::new(),
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: Part::None,
            }],
            animations: Vec::new(),
        });
        let rest = Pose::rest(&model);
        let rest_model = rest.world(&model);
        let gob = crate::room_gob::GobInfo::new(&model, &rest.local, false);
        let gob_sphere = crate::gob_lights::gob_radius(&model, 1.0);
        let is_object = placed.kind != ObjectKind::Room;

        if !geometry.indices.is_empty() {
            self.items.push(DrawItem {
                instance: index,
                node: 0,
                name: name.to_string(),
                geometry: Rc::new(geometry),
                skin: None,
                material,
                is_object,
                tweak: None,
                affected_by_fog,
                grass: None,
                dangly: None,
                is_skybox_bg,
            });
        }

        let mut sight = crate::scene_rooms::Occlusion::default();
        sight.visible = true;

        self.instances.push(Instance {
            placed,
            model: model.clone(),
            chain: vec![model],
            chain_scales: vec![1.0],
            stunt_chain: Vec::new(),
            stunt_scales: Vec::new(),
            visual_slide: None,
            base,
            attach: None,
            animations: Vec::new(),
            started: 0.0,
            clock: self.time,
            rate: 1.0,
            weight: 1.0,
            transition: 0.0,
            once: false,
            pose: None,
            overlay: None,
            then: None,
            world: vec![base],
            model_space: rest_model.clone(),
            skin_local: Vec::new(),
            rest_model,
            rest,
            chunk_of: None,
            scale: 1.0,
            gob_sphere,
            client: None,
            gob,
            gob_node: false,
            hidden: false,
            force_visible,
            unrendered: false,
            attach_mode: 0,
            pins: Vec::new(),
            pin_points: Vec::new(),
            out_of_place: false,
            anim_base: crate::animbase::AnimBase::default(),
            gob_state: crate::animbase::GobState::default(),
            sight,
            tilt_up: Vec3::Z,
            hit_cache: std::cell::OnceCell::new(),
            external_control: false,
            trauma: CreatureTrauma::default(),
            severed_limb: None,
            hit_recoil: None,
        });
        if is_skybox_bg {
            self.set_instance_skybox_bg(index, true);
        }
        index
    }

    /// Creates or updates a translucent shimmering cyan-blue energy forcefield film spanning
    /// both faces of a doorway (`door_instance`, e.g. `101per` Atton's holding cell `PrisonRoomDr`)
    /// driven strictly by live server state (`active`). When `active` flips `false`, the film
    /// hides immediately and any lingering bumped-out shell on the door is cleared.
    pub fn sync_door_energy_shield(&mut self, door_instance: usize, active: bool) -> Option<usize> {
        if door_instance >= self.instances.len() {
            return None;
        }
        if !active {
            if let Some(&shield_inst) = self.door_energy_shields.get(&door_instance)
                && let Some(inst) = self.instances.get_mut(shield_inst)
            {
                inst.hidden = true;
                inst.force_visible = false;
            }
            self.vfx.clear_shell(door_instance);
            return self.door_energy_shields.get(&door_instance).copied();
        }
        let door_base = self.instances[door_instance].base;
        let door_pos = self.instances[door_instance].placed.position;
        let door_facing = self.instances[door_instance].placed.facing;
        if let Some(&shield_inst) = self.door_energy_shields.get(&door_instance) {
            if let Some(inst) = self.instances.get_mut(shield_inst) {
                inst.base = door_base;
                if let Some(w0) = inst.world.first_mut() {
                    *w0 = door_base;
                }
                inst.placed.position = door_pos;
                inst.placed.facing = door_facing;
                inst.hidden = false;
                inst.force_visible = true;
                inst.sight.visible = true;
            }
            return Some(shield_inst);
        }

        let (min_x, max_x, half_y, min_z, max_z) = self.door_shield_aperture(door_instance);
        let rim_tex = Rc::new(build_door_shield_rim_texture());
        let wave_tex = Rc::new(build_door_shield_wave_texture());

        let rim_geom = door_shield_double_face_quads(min_x, max_x, half_y + 0.032, min_z, max_z);
        let rim_mat = Material {
            diffuse_texture: Some(rim_tex),
            blending: Blend::Normal,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(0.18, 0.54, 0.80),
            alpha: 0.72,
            two_sided: true,
            uv_pulse_hz: 1.4,
            receive_sun_shadow: false,
            ..Material::default()
        };
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "__pr_door_energy_shield".to_string(),
            position: door_pos,
            facing: door_facing,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "__pr_door_energy_shield".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let shield_inst = self.add_synthetic_item(
            "__pr_door_energy_shield",
            placed,
            rim_geom,
            rim_mat,
            false,
            true,
            true,
        );
        if let Some(inst) = self.instances.get_mut(shield_inst) {
            inst.base = door_base;
            if let Some(w0) = inst.world.first_mut() {
                *w0 = door_base;
            }
            inst.force_visible = true;
            inst.sight.visible = true;
        }

        // Layer 2: upward-scrolling additive shimmering plasma scanlines.
        let wave1_geom = door_shield_double_face_quads(min_x, max_x, half_y + 0.046, min_z, max_z);
        let wave1_mat = Material {
            diffuse_texture: Some(wave_tex.clone()),
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(0.12, 0.40, 0.68),
            alpha: 0.55,
            two_sided: true,
            linear_uv_scroll: Some([0.05, 0.30]),
            receive_sun_shadow: false,
            ..Material::default()
        };
        self.items.push(DrawItem {
            instance: shield_inst,
            node: 0,
            name: "__pr_door_energy_shield_wave1".to_string(),
            geometry: Rc::new(wave1_geom),
            skin: None,
            material: wave1_mat,
            is_object: true,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        // Layer 3: counter-scrolling additive interference shimmer.
        let wave2_geom = door_shield_double_face_quads(min_x, max_x, half_y + 0.056, min_z, max_z);
        let wave2_mat = Material {
            diffuse_texture: Some(wave_tex),
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(0.08, 0.28, 0.52),
            alpha: 0.38,
            two_sided: true,
            linear_uv_scroll: Some([-0.07, -0.22]),
            receive_sun_shadow: false,
            ..Material::default()
        };
        self.items.push(DrawItem {
            instance: shield_inst,
            node: 0,
            name: "__pr_door_energy_shield_wave2".to_string(),
            geometry: Rc::new(wave2_geom),
            skin: None,
            material: wave2_mat,
            is_object: true,
            tweak: None,
            affected_by_fog: true,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });

        self.door_energy_shields.insert(door_instance, shield_inst);
        Some(shield_inst)
    }

    /// Computes model-space doorway extents `(min_x, max_x, half_y, min_z, max_z)` for a door
    /// energy shield film, defaulting to `DOR_PER01`'s exact aperture (`[-2.28, 2.28] x 0.312 x [0.02, 2.96]`).
    fn door_shield_aperture(&self, door_instance: usize) -> (f32, f32, f32, f32, f32) {
        let Some(inst) = self.instances.get(door_instance) else {
            return (-2.28, 2.28, 0.312, 0.02, 2.96);
        };
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        let mut found = false;
        for item in &self.items {
            if item.instance != door_instance {
                continue;
            }
            let xform = if item.skin.is_some() {
                Mat4::IDENTITY
            } else {
                inst.rest_model.get(item.node).copied().unwrap_or(Mat4::IDENTITY)
            };
            for &p in &item.geometry.positions {
                let mp = xform.transform_point3(Vec3::from(p));
                lo = lo.min(mp);
                hi = hi.max(mp);
                found = true;
            }
        }
        if !found || (hi.x - lo.x) < 0.4 || (hi.z - lo.z) < 0.8 {
            return (-2.28, 2.28, 0.312, 0.02, 2.96);
        }
        let min_x = (lo.x + 0.02).min(-0.3);
        let max_x = (hi.x - 0.02).max(0.3);
        let half_y = lo.y.abs().max(hi.y.abs()).clamp(0.08, 0.48);
        let min_z = lo.z.max(0.02);
        let max_z = hi.z.max(min_z + 1.5);
        (min_x, max_x, half_y, min_z, max_z)
    }

    /// Returns whether `door_instance` currently has a visible runtime door energy shield film.
    pub fn door_energy_shield_active(&self, door_instance: usize) -> bool {
        self.door_energy_shields
            .get(&door_instance)
            .and_then(|&idx| self.instances.get(idx))
            .is_some_and(|inst| !inst.hidden)
    }

    /// Toggles a creature (`body_instance` plus its attached head/headgear/weapons) into or out of
    /// the native cyan hologram renderer (`gob_flags.hologram` + `holotex`) at runtime without
    /// rebuilding instances or disrupting camera/dialogue/viseme bindings.
    ///
    /// Works seamlessly for BOTH PBR GLB overrides (which inspect `gob_flags.hologram` every frame)
    /// and vanilla MDL draw items (by appending a cached `holotex`-bound clone set toggled via
    /// `Scene::set_item_hidden`, so `Gpu::load_new_items` builds genuine `holotex` bind groups).
    pub fn set_creature_hologram(&mut self, body_instance: usize, on: bool) -> bool {
        if body_instance >= self.instances.len() {
            return false;
        }
        let mut parts: Vec<usize> = (0..self.instances.len())
            .filter(|&i| i == body_instance || self.top_instance(i) == body_instance)
            .collect();
        if let Some(existing) = self.creature_holo_clones.get(&body_instance) {
            for &p in &existing.parts {
                if p < self.instances.len() && !parts.contains(&p) {
                    parts.push(p);
                }
            }
        }
        if self.gob_flags.hologram.len() < self.instances.len() {
            self.gob_flags.hologram.resize(self.instances.len(), false);
        }
        if !on {
            for &p in &parts {
                self.gob_flags.hologram[p] = false;
            }
            if let Some(set) = self.creature_holo_clones.get(&body_instance) {
                let orig = set.orig_items.clone();
                let holo = set.holo_items.clone();
                for idx in holo {
                    self.set_item_hidden(idx, true);
                }
                for idx in orig {
                    self.set_item_hidden(idx, false);
                }
            }
            return true;
        }

        if self.gob_flags.holotex.is_none() {
            self.gob_flags.holotex = self
                .vfx
                .load_texture("holotex")
                .or_else(|| Some(Rc::new(build_holotex_fallback_texture())));
        }
        for &p in &parts {
            self.gob_flags.hologram[p] = true;
        }

        let mut set = self
            .creature_holo_clones
            .remove(&body_instance)
            .unwrap_or_default();
        for &p in &parts {
            if !set.parts.contains(&p) {
                set.parts.push(p);
            }
        }
        let scan_end = self.items.len();
        let mut to_clone: Vec<usize> = Vec::new();
        for idx in 0..scan_end {
            let inst_idx = self.items[idx].instance;
            if !parts.contains(&inst_idx)
                || !self.items[idx].is_object
                || self.is_saber(idx)
                || set.orig_items.contains(&idx)
                || set.holo_items.contains(&idx)
            {
                continue;
            }
            to_clone.push(idx);
        }
        for orig_idx in to_clone {
            let src = &self.items[orig_idx];
            let cloned = DrawItem {
                instance: src.instance,
                node: src.node,
                name: src.name.clone(),
                geometry: src.geometry.clone(),
                skin: src.skin.clone(),
                material: src.material.clone(),
                is_object: src.is_object,
                tweak: src.tweak,
                affected_by_fog: src.affected_by_fog,
                grass: src.grass,
                dangly: None,
                is_skybox_bg: src.is_skybox_bg,
            };
            let holo_idx = self.items.len();
            self.items.push(cloned);
            set.orig_items.push(orig_idx);
            set.holo_items.push(holo_idx);
        }
        let orig = set.orig_items.clone();
        let holo = set.holo_items.clone();
        self.creature_holo_clones.insert(body_instance, set);
        for idx in orig {
            self.set_item_hidden(idx, true);
        }
        for idx in holo {
            self.set_item_hidden(idx, false);
        }
        true
    }

    /// Returns whether `body_instance` currently has hologram rendering active.
    pub fn creature_hologram_active(&self, body_instance: usize) -> bool {
        self.gob_flags.hologram(body_instance)
    }

    /// An object's instances as the area's load makes them (Scene::build; src/control_follow.rs for a creature
    /// of the simulation): its body, a creature's head on the body's headhook, the head slot's item on the
    /// head's GoggleHook, the wielded items on their hand nodes. The body's instance.
    pub fn add_object(&mut self, res: &mut Resources, object: &Placed) -> Option<usize> {
        let body = self.add(res, object.clone(), None);
        let mut head_instance = None;
        if let (Some(body), Some(head)) = (body, &object.head) {
            let hook = self.instances[body].model.find("headhook");
            if let Some(hook) = hook {
                // The head's own texture (heads.2da ALTTEXTURE) replaces its model's.
                let placed =
                    Placed { model: head.clone(), head: None, head_texture: None, texture: object.head_texture.clone(), weapons: Vec::new(), client: None, ..object.clone() };
                head_instance = self.add(res, placed, Some((body, hook)));
            }
        }
        // The head slot's item on the head's GoggleHook, after the head so
        // its node matrices are posed first; it plays "default" (no "off": it isn't a weapon).
        for gear in head_instance.map(|_| &object.weapons).into_iter().flatten().filter(|w| w.hook == crate::dress::GOGGLE_HOOK) {
            let head = head_instance.expect("a head");
            let Some(hook) = self.instances[head].model.find(&gear.hook) else { continue };
            let placed = Placed {
                kind: ObjectKind::Item,
                model: gear.model.clone(),
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: Some("default".to_string()),
                weapons: Vec::new(),
                client: None,
                ..object.clone()
            };
            if let Some(item) = self.add(res, placed, Some((head, hook))) {
                self.instances[item].scale = gear.scale;
            }
        }
        // The wielded items on their hand nodes, at the appearance's weapon scale.
        for weapon in body.map(|_| &object.weapons).into_iter().flatten().filter(|w| w.hook != crate::dress::GOGGLE_HOOK) {
            let body = body.expect("a body");
            let Some(hook) = self.instances[body].model.find(&weapon.hook) else { continue };
            let placed = Placed {
                kind: ObjectKind::Item,
                model: weapon.model.clone(),
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                ..object.clone()
            };
            if let Some(item) = self.add(res, placed, Some((body, hook))) {
                self.instances[item].scale = weapon.scale;
            }
        }
        body
    }

    /// Sets the animloop clock of every room that plays animloops (LoadArea's PlayAnimation on the
    /// room Gobs counts from the area's load): their self-illumination, alpha and light keys.
    pub fn set_room_clock(&mut self, time: f32) {
        for inst in self.instances.iter_mut().filter(|i| i.placed.kind == ObjectKind::Room) {
            inst.clock = time;
        }
        self.update(self.time);
    }

    /// Runs the scene from before `time` up to it, so particles are under way: as long as the
    /// game's first draw (scene_rooms::WARM_UP_STEPS updates of WARM_UP_STEP).
    pub fn warm_up(&mut self, time: f32) {
        // : every emitter takes 100 updates of 0.1 s.
        let (steps, step) = if self.emitters.is_empty() { (0, 0.0) } else { (crate::scene_rooms::WARM_UP_STEPS, crate::scene_rooms::WARM_UP_STEP) };
        self.particle_time = time - steps as f32 * step;
        // The dangly meshes and the wind run the warm-up too.
        self.dangly_time = self.particle_time;
        self.wind_time = self.particle_time;
        if steps > 0 {
            // Fast path when no dynamic camera/sight/vfx/battle is active yet (the standard
            // `Scene::build` path): only step instances that actually own emitters, dangly meshes,
            // or non-steady-state animation transitions during the 100 intermediate warm-up ticks,
            // then run one full `self.update(time)` at the end to pose every instance & light.
            let can_subset = self.camera_at.is_none()
                && self.malachor_battle.is_none()
                && self.vfx.running().is_empty();
            if can_subset {
                let count = self.instances.len();
                let mut active = vec![false; count];
                for e in &self.emitters {
                    if e.instance < count {
                        active[e.instance] = true;
                    }
                }
                for d in &self.dangly {
                    if let Some(item) = self.items.get(d.item)
                        && item.instance < count
                    {
                        active[item.instance] = true;
                    }
                }
                for (i, inst) in self.instances.iter().enumerate() {
                    if inst.once
                        || inst.then.is_some()
                        || inst.overlay.is_some()
                        || inst.weight < 1.0
                        || inst.hit_recoil.is_some()
                    {
                        active[i] = true;
                    }
                }
                // Include attachment ancestors and pin targets of active instances.
                for _ in 0..5 {
                    let mut changed = false;
                    for i in 0..count {
                        if !active[i] {
                            continue;
                        }
                        if let Some((parent, _)) = self.instances[i].attach
                            && parent < count
                            && !active[parent]
                        {
                            active[parent] = true;
                            changed = true;
                        }
                        for &(_, other, _) in &self.instances[i].pins {
                            if other < count && !active[other] {
                                active[other] = true;
                                changed = true;
                            }
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                let active_order = self.topological_subset(&active);
                for i in 1..=steps {
                    self.warm_up_step(time - (steps - i) as f32 * step, &active_order);
                }
            } else {
                for i in 1..=steps {
                    self.update(time - (steps - i) as f32 * step);
                }
            }
        }
        self.update(time);
    }

    fn topological_subset(&self, include: &[bool]) -> Vec<usize> {
        let count = self.instances.len();
        let mut order = Vec::new();
        let mut placed = vec![false; count];
        for _ in 0..5 {
            let mut progressed = false;
            for i in 0..count {
                if !include[i] || placed[i] {
                    continue;
                }
                let ready = match self.instances[i].attach {
                    None => true,
                    Some((parent, _)) => parent >= count || parent == i || !include[parent] || placed[parent],
                };
                if ready {
                    placed[i] = true;
                    order.push(i);
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        for i in 0..count {
            if include[i] && !placed[i] {
                order.push(i);
            }
        }
        order
    }

    fn warm_up_step(&mut self, time: f32, active_order: &[usize]) {
        let dt = time - self.time;
        self.time = time;
        self.weather_frame(dt);
        for &i in active_order {
            let base = match self.instances[i].attach {
                Some((parent, node)) if self.instances[i].attach_mode == 3 => {
                    let (_, own, _) = self.instances[i].base.to_scale_rotation_translation();
                    let parent_pos = self
                        .instances
                        .get(parent)
                        .and_then(|p| p.world.get(node))
                        .map(|m| m.w_axis.xyz())
                        .unwrap_or_else(|| self.instances[i].base.w_axis.xyz());
                    Mat4::from_rotation_translation(if own.is_finite() { own } else { Quat::IDENTITY }, parent_pos)
                }
                Some((parent, node)) if self.instances[i].scale != 1.0 => self
                    .instances
                    .get(parent)
                    .and_then(|p| p.world.get(node))
                    .map(|m| *m * Mat4::from_scale(Vec3::splat(self.instances[i].scale)))
                    .unwrap_or(self.instances[i].base),
                Some((parent, node)) => self
                    .instances
                    .get(parent)
                    .and_then(|p| p.world.get(node))
                    .copied()
                    .unwrap_or(self.instances[i].base),
                None if self.instances[i].out_of_place => Mat4::IDENTITY,
                None => self.instances[i].base,
            };
            if self.instances[i].attach.is_some() {
                self.instances[i].base = base;
            }
            let inst = &mut self.instances[i];
            inst.clock += dt * inst.rate;
            if inst.then.is_some()
                && let Some((current, _)) = inst.animations.first().and_then(|n| inst.find_anim_scaled(n))
                && inst.clock >= current.length
            {
                let next = inst.then.take();
                inst.transition = next.as_deref().and_then(|n| inst.find_anim_scaled(n)).map_or(0.0, |(a, _)| a.transition);
                inst.weight = 0.0;
                inst.animations = next.into_iter().collect();
                inst.started = time;
                inst.clock = 0.0;
                inst.rate = 1.0;
                inst.once = false;
            }
            let had_pose = inst.pose.is_some();
            if dt >= 0.0 && inst.weight < 1.0 {
                inst.weight = if had_pose { weight_up(inst.weight, dt, inst.transition) } else { 1.0 };
            }
            let mut pose = inst.pose.take().unwrap_or_else(|| inst.rest.clone());
            for name in &inst.animations {
                if let Some(entries) = capture_retained_hood_from_anim(inst, name) {
                    self.retained_hoods.insert(i, (Rc::as_ptr(&inst.model) as usize, entries));
                }
            }
            let mut target = inst.rest.clone();
            apply_retained_hood(inst, &self.retained_hoods, i, &mut target);
            for name in &inst.animations {
                if let Some((animation, scale)) = inst.find_anim_scaled(name) {
                    target.animate_at(&inst.rest, &inst.model, animation, channel_time(inst.clock, animation.length, inst.once), scale);
                }
            }
            if inst.weight >= 1.0 {
                pose = target;
            } else {
                pose.blend_to(&target, inst.weight);
            }
            inst.model_space = pose.world(&inst.model);
            inst.pose = Some(pose);
            inst.world = inst.model_space.iter().map(|m| base * *m).collect();
            for k in 0..self.instances[i].pins.len() {
                let (node, other, at) = self.instances[i].pins[k];
                if let Some(m) = self.instances.get(other).and_then(|o| o.world.get(at)).copied()
                    && let Some(w) = self.instances[i].world.get_mut(node)
                {
                    *w = m;
                }
            }
            for k in 0..self.instances[i].pin_points.len() {
                let (node, at) = self.instances[i].pin_points[k];
                if let Some(w) = self.instances[i].world.get_mut(node) {
                    *w = Mat4::from_translation(at);
                }
            }
        }
        let wdt = time - self.wind_time;
        if wdt > 0.0 {
            self.wind.step(wdt.min(0.1), &mut self.rand);
        }
        self.wind_time = time;
        self.step_particles(time);
        self.step_dangly(time);
    }

    /// Grass on every room's walkmesh faces whose surfacemat.2da row has "grass" set
    /// (CSWCArea::LoadArea adds the area's grass to each such material), one item per cell.
    fn add_grass(&mut self, res: &mut Resources, area: &Area) {
        let settings = &area.lighting.grass;
        if !settings.active() {
            return;
        }
        let Some(texture) = res.texture(&settings.texture) else { return };
        let Some(surfaces) = res.table("surfacemat") else { return };
        let grass_material = |m: u32| surfaces.get(m as usize, "grass").is_some_and(|g| g.trim() == "1");
        let rooms: Vec<usize> = (0..self.instances.len()).filter(|&i| self.instances[i].placed.kind == ObjectKind::Room).collect();
        for index in rooms {
            let inst = &self.instances[index];
            let room_model = inst.placed.model.clone();
            let grass_name = format!("grass {room_model}");
            let meshes: Vec<(&tsl_formats::mdl::Mesh, Mat4)> = inst
                .model
                .nodes
                .iter()
                .enumerate()
                .filter_map(|(i, n)| n.mesh().filter(|m| matches!(m.kind, MeshKind::Aabb(_))).map(|m| (m, inst.base * inst.rest_model[i])))
                .collect();
            let cells = crate::grass::room_cells(&meshes, grass_material, settings);
            if cells.is_empty() {
                continue;
            }
            let cell_texture = crate::texture_upgrade::upgrade_room_diffuse(
                res,
                texture.clone(),
                &room_model,
                &grass_name,
                &area.module,
            );
            for cell in cells {
                self.grass_sway.push(crate::grass::Swaying::new(self.items.len(), &cell, settings.quad_size));
                let mut g = Geometry::default();
                for blade in &cell.blades {
                    let base = g.positions.len() as u32;
                    for k in 0..4 {
                        g.positions.push(blade.corners[k].to_array());
                        g.normals.push(blade.normal.to_array());
                        g.uv0.push(blade.uvs[k]);
                        g.uv1.push(blade.uvs[k]);
                    }
                    g.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                }
                self.items.push(DrawItem {
                    instance: index,
                    node: 0,
                    name: grass_name.clone(),
                    geometry: Rc::new(g),
                    skin: None,
                    material: Material {
                        diffuse_texture: Some(cell_texture.clone()),
                        lightmap: None,
                        envmap: None,
                        blending: Blend::Normal,
                        diffuse: Vec3::ZERO,
                        ambient: Vec3::ZERO,
                        self_illum: Vec3::from(settings.emissive),
                        alpha: 1.0,
                        water_alpha: 1.0,
                        transparency_hint: 0,
                        background: false,
                        uv_scroll: None,
                        flipbook: None,
                        two_sided: false,
                        ..Default::default()
                    },
                    is_object: false,
                    tweak: None,
                    affected_by_fog: true,
                    grass: Some((cell.centre(), cell.radius())),
                    dangly: None,
                    is_skybox_bg: false,
                });
            }
        }
    }

    /// Each room's walkmesh (AABB) triangles in world space with their bounds.
    fn add_occluders(&mut self) {
        for inst in self.instances.iter().filter(|i| i.placed.kind == ObjectKind::Room) {
            let mut o = crate::flares::Occluder { min: Vec3::splat(f32::MAX), max: Vec3::splat(f32::MIN), triangles: Vec::new() };
            for (i, node) in inst.model.nodes.iter().enumerate() {
                let Some(mesh) = node.mesh().filter(|m| matches!(m.kind, MeshKind::Aabb(_))) else { continue };
                let to_world = inst.base * inst.rest_model[i];
                for face in &mesh.faces {
                    let Some(corners) = face.vertices.iter().map(|&v| mesh.vertices.get(v as usize)).collect::<Option<Vec<_>>>() else { continue };
                    let t = [0, 1, 2].map(|k| to_world.transform_point3(Vec3::from(*corners[k])));
                    for p in t {
                        o.min = o.min.min(p);
                        o.max = o.max.max(p);
                    }
                    o.triangles.push(t);
                }
            }
            if !o.triangles.is_empty() {
                self.occluders.push(o);
            }
        }
        self.occluder_grid = OccluderGrid::build(&self.occluders);
    }

    /// The sun: gidy_sun's two lights at SUN_POSITION, coloured with the area's sun (or
    /// moon) ambient and diffuse (CSWCArea virtual methods send "sun gidy_sun_diff color"
    /// and "sun gidy_sun_amb color").
    fn add_sun(&mut self, res: &mut Resources, _area: &Area) {
        let Some(model) = res.model("gidy_sun") else { return };
        let pose = Pose::rest(&model);
        let world = pose.world(&model);
        for (i, node) in model.nodes.iter().enumerate() {
            let Part::Light(light) = &node.part else { continue };
            let radius = anim::static_value(node, 88, 1).map_or(0.0, |v| v[0]);
            let colour = if node.name.eq_ignore_ascii_case("gidy_sun_amb") { self.lighting.ambient } else { self.lighting.diffuse };
            let colour = Vec3::from(colour);
            self.lights.push(Light {
                position: SUN_POSITION + world[i].w_axis.xyz(),
                colour,
                plain: colour,
                radius,
                ambient_only: light.ambient_only != 0,
                lights_objects: radius > 0.0 && colour != Vec3::ZERO,
                affect_dynamic: light.affect_dynamic != 0,
                dynamic_type: light.dynamic_type != 0,
                // gidy_sun_diff has its shadow word set (gidy_sun_amb not): with a colour it is
                // the Gobs' first shadow light (priority 1; src/shadows.rs).
                shadow: light.shadow != 0,
                dyn_type: light.dynamic_type,
                priority: light.priority,
                fading: light.fading != 0,
                shadow_radius: 0.0,
                vertical: 0.0,
                owner: usize::MAX,
                node: None,
                base: (colour, radius, 1.0),
                ..Default::default()
            });
        }
    }

    /// Adds a model instance and its draw items; returns its index.
    pub fn add(&mut self, res: &mut Resources, placed: Placed, attach: Option<(usize, usize)>) -> Option<usize> {
        let model = res.model(&placed.model)?;
        let chain = res.model_chain(&placed.model);
        let chain_scales = res.model_chain_scales(&chain);
        let index = self.instances.len();
        let first_added_item = self.items.len();
        let base = Mat4::from_rotation_translation(Quat::from_rotation_z(placed.facing), Vec3::from(placed.position));
        // The animations the client starts: creatures their idle (pause1, or cpause1 for
        // creature-type models), placeables "default" (CSWCAnimBasePlaceable), rooms every
        // one of animloop1..3 they have (CSWCArea::LoadArea).
        let wanted: &[&str] = match placed.kind {
            ObjectKind::Creature => &["pause1", "cpause1"],
            ObjectKind::Placeable => &["default"],
            ObjectKind::Room => &["animloop1", "animloop2", "animloop3"],
            // Vanilla CSWCDoor starts every closed door looping `"closed"` (0x2726 -> 0x14d),
            // which drives damaged/animated doors like 101per's MedBayDoor (`DOR_PER05`: shuddering
            // half-shut leaves + smoke/spark emitters). Doors placed with `placed.animation = Some(...)`
            // (e.g. `"opened1"` / `"opened2"`) use `&held` first and only fall back here when closed.
            ObjectKind::Door => &["closed"],
            // CSWCItem::PowerItem leaves a lightsaber "off" out of combat (its blade nodes at
            // scale 0); set_weapons_powered switches to "powered".
            ObjectKind::Item => &["off"],
        };
        let mut animations: Vec<String> = Vec::new();
        let mut chunks: Vec<(usize, String)> = Vec::new();
        // A creature's body stands in the pause its set names (CSWCAnimBase::GetAnimationName).
        let client = match (placed.kind, attach, placed.client) {
            (ObjectKind::Creature, None, Some(look)) => Some(crate::client_anim::ClientCreature::new(look, &mut self.rand)),
            _ => None,
        };
        let pause = client.as_ref().and_then(|c| self.animations.as_deref().and_then(|t| crate::client_anim::animation_name(t, crate::client_anim::ids::PAUSE, &c.anim.set)));
        let mut preferred: Vec<&str> = pause.as_deref().into_iter().collect();
        preferred.extend_from_slice(wanted);
        let held: Vec<&str> = placed.animation.as_deref().into_iter().collect();
        let wanted: &[&str] = if !held.is_empty() { &held } else { &preferred };
        for name in wanted {
            if let Some(a) = anim::find_animation(&chain, name) {
                animations.push(a.name.clone());
                if placed.kind == ObjectKind::Creature {
                    break;
                }
            } else if placed.kind == ObjectKind::Door && name.eq_ignore_ascii_case("opened2") {
                if let Some(a) = anim::find_animation(&chain, "opened1") {
                    animations.push(a.name.clone());
                }
            }
        }
        if animations.is_empty() && !held.is_empty() {
            for name in &preferred {
                if let Some(a) = anim::find_animation(&chain, name) {
                    animations.push(a.name.clone());
                    if placed.kind == ObjectKind::Creature {
                        break;
                    }
                }
            }
        }
        let rest = Pose::rest(&model);
        let rest_model = rest.world(&model);
        // A room with a "<model>a" node is a Gob, but only that node's
        // subtree stays a Gob part; flattens the rest into static parts, which
        // shade without the dynamic ambient (001EBO6's floor is dark blue). src/room_gob.rs.
        let gob = crate::room_gob::GobInfo::new(&model, &rest.local, placed.kind == ObjectKind::Room);
        if placed.kind == ObjectKind::Room {
            self.texture_order.add_model(&model, &mut |name| res.texture(name).map(|t| t.alpha_mean));
        }
        // The model has the node named like it plus "a": a room Gob.
        let gob_node = gob.node.is_some();
        let tweak = placed.tweak_colour.map(Vec3::from);

        for (node_index, node) in model.nodes.iter().enumerate() {
            match &node.part {
                Part::Mesh(mesh) => {
                    // Which meshes cast: crate::shadows::casts_volume (drawn or not; no skins).
                    if crate::shadows::casts_volume(mesh)
                        && let Some(g) = mesh_geometry(mesh)
                    {
                        let skin = match &mesh.kind {
                            MeshKind::Skin(skin) => skin_binding(&model, node_index, &rest_model, &g, mesh, skin).map(Rc::new),
                            _ => None,
                        };
                        self.shadow_casters.push(crate::shadows::ShadowCaster::new(
                            index,
                            node_index,
                            g.positions.iter().map(|p| Vec3::from(*p)).collect(),
                            g.indices.clone(),
                            skin,
                        ));
                    }
                    if !mesh.render || matches!(mesh.kind, MeshKind::Aabb(_)) {
                        continue;
                    }
                    let saber = match &mesh.kind {
                        MeshKind::Lightsaber(saber) => Some(saber),
                        _ => None,
                    };
                    // A blade's vertices are PartLightsaber::Draw's, remade each frame
                    // (src/saber.rs); at first the blade at rest.
                    let mut scene_saber = saber.and_then(|saber| crate::saber::SceneSaber::new(self.items.len(), saber));
                    let geometry = match &scene_saber {
                        Some(s) => {
                            let (positions, uvs, indices) = s.geometry();
                            let normals = vec![[0.0, 0.0, 1.0]; positions.len()];
                            Some(Geometry { positions, normals, uv0: uvs.clone(), uv1: uvs, indices })
                        }
                        None if saber.is_some() => None,
                        None => mesh_geometry(mesh),
                    };
                    let Some(mut geometry) = geometry else { continue };
                    if placed.kind == ObjectKind::Room
                        && placed.model.eq_ignore_ascii_case("207tel_1")
                        && !tsl_sim::server::is_classic_vanilla_only()
                        && (node.name.eq_ignore_ascii_case("piece112")
                            || node.name.eq_ignore_ascii_case("piece124"))
                    {
                        clip_207tel_ring_doorway(&mut geometry, base * rest_model[node_index]);
                    }
                    let skin = match &mesh.kind {
                        MeshKind::Skin(skin) => skin_binding(&model, node_index, &rest_model, &geometry, mesh, skin),
                        _ => None,
                    };
                    // Skinned items are transformed by `inst.base` (model space -> world space)
                    // rather than `inst.world[node]` (`Scene::item_transform`). Store rest
                    // model-space positions/normals in `geometry` (while `SkinBinding::exe`
                    // retains node-local vertices for `ExeSkin`) so GPU frustum/shadow/light
                    // bounds match model space even on high-offset full-body skinned nodes
                    // (e.g. `DP_MineSctyOff.mdl` and `N_AdmOnasiF.mdl` `Head` at local z=+3.25
                    // with raw vertices at z=-1.70..-1.45).
                    if let Some(ref binding) = skin {
                        geometry.positions = binding.rest_positions.iter().map(|p| p.to_array()).collect();
                        geometry.normals = binding.rest_normals.iter().map(|n| n.to_array()).collect();
                    }
                    let material = material(res, &self.area_module, &placed, node, mesh, self.default_env_map.as_deref());
                    let Some(mut material) = material else { continue };
                    // PartLightsaber::Draw turns culling and lighting off and draws white:
                    // the blade is its texture, blended as its TXI says.
                    if saber.is_some() {
                        material.two_sided = true;
                        material.diffuse = Vec3::ZERO;
                        material.ambient = Vec3::ZERO;
                        material.self_illum = Vec3::ONE;
                    }
                    // A dangly mesh moves by PartDanglyMesh::Animate (src/dangly.rs).
                    let dangly = match &mesh.kind {
                        MeshKind::Dangly(d) if d.constraints.len() == geometry.positions.len() => {
                            let binding = crate::dangly::DanglyBinding {
                                constraints: d.constraints.clone(),
                                rest: geometry.positions.iter().map(|p| Vec3::from(*p)).collect(),
                                displacement: d.displacement,
                                tightness: d.tightness,
                                period: d.period,
                            };
                            self.dangly.push(crate::dangly::DanglyState::new(self.items.len(), Rc::new(binding)));
                            Some(self.dangly.len() - 1)
                        }
                        _ => None,
                    };
                    let is_object = gob.is_gob_part(node_index);
                    // A static part is drawn with PartTriMesh::Mat's plain material when
                    // StaticPartNeedsMat says it needs none (src/static_mat.rs), and only a Gob's
                    // parts scroll (ProceduralAnimateHierarchy runs from Gob::Animate; src/uv_anim.rs).
                    if !is_object {
                        crate::static_mat::apply(&mut material);
                        material.uv_scroll = None;
                    }
                    if let Some(mut s) = scene_saber.take() {
                        s.item = self.items.len();
                        self.sabers.blades.push(s);
                    }
                    let first_item = self.items.len();
                    self.items.push(DrawItem {
                        instance: index,
                        node: node_index,
                        name: node.name.clone(),
                        geometry: Rc::new(geometry),
                        skin: skin.map(Rc::new),
                        material,
                        is_object,
                        tweak,
                        affected_by_fog: model.affected_by_fog,
                        grass: None,
                        dangly,
                        is_skybox_bg: false,
                    });
                    let _ = first_item;
                }
                Part::Emitter(emitter) => {
                    if let Some(def) = EmitterDef::new(emitter) {
                        let texture = texture_name(&def.texture).and_then(|t| res.texture(t));
                        let fogged = model.affected_by_fog && def.blend != ParticleBlend::Lighten;
                        if let Some(chunk) = &def.chunk {
                            chunks.push((self.emitters.len(), chunk.clone()));
                        }
                        self.emitters.push(SceneEmitter {
                            instance: index,
                            node: node_index,
                            emitter: Emitter::new(def, Values::from_node(node)),
                            texture,
                            fogged,
                            anim_time: None,
                            target: node.children.iter().copied().find(|&c| matches!(model.nodes[c].part, Part::Reference(_))),
                        });
                    }
                }
                Part::Light(light) if node.flags & NODE_LIGHT != 0 => {
                    let colour = anim::static_value(node, 76, 3).map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2]));
                    let radius = anim::static_value(node, 88, 1).map_or(0.0, |v| v[0]);
                    let multiplier = anim::static_value(node, 140, 1).map_or(1.0, |v| v[0]);
                    let position = base * rest_model[node_index];
                    let mut l = Light {
                        position: position.w_axis.xyz(),
                        colour: Vec3::ZERO,
                        plain: Vec3::ZERO,
                        radius,
                        ambient_only: light.ambient_only != 0,
                        lights_objects: false,
                        affect_dynamic: light.affect_dynamic != 0,
                        dynamic_type: light.dynamic_type != 0,
                        shadow: light.shadow != 0,
                        dyn_type: light.dynamic_type,
                        priority: light.priority,
                        fading: light.fading != 0,
                        shadow_radius: anim::static_value(node, 96, 1).map_or(0.0, |v| v[0]),
                        vertical: anim::static_value(node, 100, 1).map_or(0.0, |v| v[0]),
                        owner: index,
                        node: Some(node_index),
                        base: (colour, radius, multiplier),
                        // CollectLightsForGivenRoom keeps a light for the flares when its node
                        // has flare colour shifts.
                        flare_radius: light.flare_radius,
                        flares: (0..light.flare_color_shifts.len())
                            .map(|k| crate::flares::Flare {
                                texture: light.flare_textures.get(k).and_then(|t| texture_name(t)).and_then(|t| res.texture(t)),
                                size: light.flare_sizes.get(k).copied().unwrap_or(0.0),
                                position: light.flare_positions.get(k).copied().unwrap_or(0.0),
                                shift: Vec3::from(light.flare_color_shifts[k]),
                            })
                            .collect(),
                    };
                    l.set(colour, radius, multiplier);
                    self.lights.push(l);
                }
                _ => {}
            }
        }
        let gob_sphere = crate::gob_lights::gob_radius(&model, 1.0);
        self.instances.push(Instance {
            placed,
            model,
            chain,
            chain_scales,
            stunt_chain: Vec::new(),
            stunt_scales: Vec::new(),
            visual_slide: None,
            base,
            attach,
            animations,
            started: 0.0,
            // As if they had played since the scene's time 0.
            clock: self.time,
            rate: 1.0,
            weight: 1.0,
            transition: 0.0,
            once: false,
            pose: None,
            overlay: None,
            then: None,
            world: rest_model.iter().map(|m| base * *m).collect(),
            model_space: rest_model.clone(),
            skin_local: Vec::new(),
            rest_model,
            rest,
            chunk_of: None,
            scale: 1.0,
            gob_sphere,
            client,
            gob,
            gob_node,
            hidden: false,
            unrendered: false,
            force_visible: false,
            attach_mode: 0,
            pins: Vec::new(),
            pin_points: Vec::new(),
            out_of_place: false,
            anim_base: crate::animbase::AnimBase::default(),
            gob_state: crate::animbase::GobState::default(),
            // Stagger initial occlusion timers across 16 buckets so all 200+ area instances never
            // fire `step_sight` raycasts on the exact same frame (eliminates periodic hitch spikes!).
            sight: crate::scene_rooms::Occlusion {
                timer: ((index % 16) as f32) * (crate::scene_rooms::OCCLUSION_PERIOD / 16.0),
                visible: true,
            },
            tilt_up: Vec3::Z,
            hit_cache: std::cell::OnceCell::new(),
            external_control: false,
            trauma: CreatureTrauma::default(),
            severed_limb: None,
            hit_recoil: None,
        });
        // Mark true unlightmapped skybox meshes so Pass 0 shadow casters & sun shading skip them.
        let inst_ref = &self.instances[index];
        for item in &mut self.items {
            if item.instance == index && !item.is_object && item.material.background && crate::room_gob::is_skybox_background_mesh(item, inst_ref) {
                item.is_skybox_bg = true;
                item.material.receive_sun_shadow = false;
            }
        }
        // ChunkyParticle::ChunkyParticle makes a Gob of the chunk model (NewCAurObject) for
        // each particle; one instance stands for all of them.
        for (emitter, chunk) in chunks {
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: chunk.clone(),
                position: [0.0; 3],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: chunk,
                weapons: Vec::new(),
                client: None,
            };
            if let Some(i) = self.add(res, placed, None) {
                self.instances[i].chunk_of = Some(emitter);
            }
        }
        if self.armor_post_build
            && first_added_item < self.items.len()
            && matches!(self.instances[index].placed.kind, ObjectKind::Creature | ObjectKind::Item)
        {
            crate::texture_upgrade::upgrade_armor_and_gear_range(
                &mut self.items,
                &self.instances,
                first_added_item,
                &self.area_module,
                res,
            );
        }
        Some(index)
    }

    /// Where an item is drawn: once at its instance, or for a chunk model once at each of
    /// its emitter's particles ( moves each particle's Gob to it and, when
    /// particleRot is set, turns it by the particle's rot about its direction).
    pub fn draw_transforms(&self, item: &DrawItem) -> Vec<Mat4> {
        let Some(inst) = self.instances.get(item.instance) else {
            return Vec::new();
        };
        let top = self.top_instance(item.instance);
        let top_inst = self.instances.get(top);
        let force_vis = inst.force_visible || top_inst.is_some_and(|t| t.force_visible);
        let top_visible = force_vis || top_inst.is_some_and(|t| t.sight.visible);
        let hidden = self.instance_effectively_hidden(item.instance);
        let culled = !force_vis && self.part_culled(item.instance, item.is_object);
        let mut out = Vec::new();
        self.draw_transforms_with_vis_into(item, culled, force_vis, top_visible, hidden, &mut out);
        out
    }

    /// Zero-allocation variant of [`Self::draw_transforms`] accepting caller-cached per-instance
    /// visibility flags and writing directly into `out`.
    pub(crate) fn draw_transforms_with_vis_into(
        &self,
        item: &DrawItem,
        culled: bool,
        force_vis: bool,
        top_visible: bool,
        hidden: bool,
        out: &mut Vec<Mat4>,
    ) {
        if item.geometry.indices.is_empty() || item.geometry.positions.is_empty() {
            return;
        }
        let Some(inst) = self.instances.get(item.instance) else {
            return;
        };
        if hidden || (!force_vis && culled) || !top_visible {
            return;
        }
        // Hide rigid forearm/hand/gauntlet sub-meshes on severed corpses cleanly!
        if item.skin.is_none()
            && let Some(sev) = inst.severed_limb.as_ref()
            && sev.distal_bones.contains(&item.node)
        {
            return;
        }
        let transform = self.item_transform(item);
        let Some(e) = inst.chunk_of else {
            out.push(transform);
            return;
        };
        let Some(emitter_slot) = self.emitters.get(e) else { return };
        if self.instances.get(emitter_slot.instance).is_none_or(|parent| parent.hidden) {
            return;
        }
        let emitter = &emitter_slot.emitter;
        let turns = emitter.values.get(particles::key::PARTICLE_ROT) != 0.0;
        out.extend(emitter.particles.iter().map(|p| {
            let rotation = if turns && !p.stuck { particles::axis_angle(p.dir, p.rot) } else { Quat::IDENTITY };
            Mat4::from_rotation_translation(rotation, p.pos) * transform
        }));
    }

    /// Clears all live particles & detonation state on every emitter owned by `instance` so
    /// released VFX/trap models (such as `v_mnfrag` / `v_grnfrag_fnf` `Parts_07` explosion debris
    /// chunks) disappear immediately instead of freezing in place once the parent is hidden.
    pub(crate) fn clear_instance_emitters(&mut self, instance: usize) {
        for slot in &mut self.emitters {
            if slot.instance == instance {
                slot.emitter.particles.clear();
                slot.emitter.blasts.clear();
                slot.emitter.detonate = false;
                slot.anim_time = None;
            }
        }
    }

    /// Lightsabers ignited ("powered", as CSWCItem::PowerItem plays it in combat) or not
    /// ("off", out of combat), on every wielded item whose model has the animation.
    pub fn set_weapons_powered(&mut self, powered: bool) {
        let name = if powered { "powered" } else { "off" };
        for i in 0..self.instances.len() {
            if self.instances[i].placed.kind == ObjectKind::Item {
                self.set_animation(i, &[name]);
            }
            // ResolveCreaturePoweredAnimations: the walks and runs of a powered sword stance.
            if let Some(c) = self.instances[i].client.as_mut() {
                c.power(powered);
            }
        }
        let time = self.time;
        self.update(time);
    }

    /// Moves a rigid dynamic prop instance (such as a severed limb or dropped lightsaber hilt) to `(pos, rot)`.
    pub fn set_instance_world_rigid(&mut self, instance: usize, pos: Vec3, rot: Quat) {
        let Some(inst) = self.instances.get_mut(instance) else {
            return;
        };
        let m = Mat4::from_rotation_translation(rot.normalize(), pos);
        inst.base = m;
        for (w, ms) in inst.world.iter_mut().zip(&inst.model_space) {
            *w = m * *ms;
        }
        if let Some(w0) = inst.world.first_mut() && inst.model_space.is_empty() {
            *w0 = m;
        }
    }

    /// Triggers a procedural directional head/neck/upper-torso hit-snap recoil on `instance`
    /// (works cleanly on BOTH standing and kneeling/guard-broken enemies without overriding base stance).
    pub fn trigger_hit_recoil(&mut self, instance: usize, yaw_rad: f32, pitch_rad: f32, duration_s: f32) {
        if let Some(inst) = self.instances.get_mut(instance) {
            let dur = duration_s.max(0.08);
            inst.hit_recoil = Some((dur, dur, yaw_rad, pitch_rad));
        }
    }

    /// Extracts the straight full-length rest-pose arm triangles belonging to `distal_bones` from
    /// `source_inst`, caps the severed cross-section cleanly, and spawns a real textured, lit,
    /// depth-tested 3D rigid-body prop instance centered at the stump bone's world position.
    pub fn spawn_severed_limb_prop(
        &mut self,
        source_inst: usize,
        stump_bone: usize,
        distal_bones: &[usize],
    ) -> Option<(usize, Vec3, Vec3)> {
        const ARM_READABILITY_SCALE: f32 = 1.16;
        let src = self.instances.get(source_inst)?;
        let rest_stump_pos = src.rest_model.get(stump_bone)?.w_axis.truncate();
        let stump_world_pos = src.world.get(stump_bone)?.w_axis.truncate();
        let src_base = src.base;
        let src_rot_only = Mat4::from_quat(src_base.to_scale_rotation_translation().1);

        // Extract every skinned OR rigid full-arm item belonging to `source_inst` on `distal_bones`
        // in its straight outstretched rest pose (never curled into a compact bent-elbow guard pose!).
        let mut extracted: Vec<(Geometry, Material, String)> = Vec::new();
        for item in &self.items {
            if item.instance != source_inst {
                continue;
            }
            if let Some(skin) = item.skin.as_ref() {
                let skinned_pos = &skin.rest_positions;
                let skinned_nrm = &skin.rest_normals;
                let mut v_is_distal = vec![false; skinned_pos.len()];
                for v in 0..skinned_pos.len() {
                    let mut w_dist = 0.0f32;
                    for k in 0..4 {
                        let b = skin.bones[v][k] as usize;
                        if distal_bones.contains(&b) {
                            w_dist += skin.weights[v][k];
                        }
                    }
                    if w_dist >= 0.30 {
                        v_is_distal[v] = true;
                    }
                }
                let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
                let mut positions: Vec<[f32; 3]> = Vec::new();
                let mut normals: Vec<[f32; 3]> = Vec::new();
                let mut uv0: Vec<[f32; 2]> = Vec::new();
                let mut uv1: Vec<[f32; 2]> = Vec::new();
                let mut indices: Vec<u32> = Vec::new();
                let mut cut_verts: Vec<u32> = Vec::new();

                for tri in item.geometry.indices.chunks_exact(3) {
                    let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                    if i0 >= v_is_distal.len() || i1 >= v_is_distal.len() || i2 >= v_is_distal.len() {
                        continue;
                    }
                    let dcount = usize::from(v_is_distal[i0]) + usize::from(v_is_distal[i1]) + usize::from(v_is_distal[i2]);
                    if dcount < 2 {
                        continue;
                    }
                    let mut tri_out = [0u32; 3];
                    for (ti, &orig) in tri.iter().enumerate() {
                        let new_i = *remap.entry(orig).or_insert_with(|| {
                            let oi = orig as usize;
                            let rel_model = (Vec3::from(skinned_pos[oi]) - rest_stump_pos) * ARM_READABILITY_SCALE;
                            let local_p = if v_is_distal[oi] {
                                src_rot_only.transform_vector3(rel_model)
                            } else {
                                src_rot_only.transform_vector3(rel_model * 0.25)
                            };
                            let local_n = src_rot_only
                                .transform_vector3(Vec3::from(skinned_nrm[oi]))
                                .normalize_or_zero();
                            let idx = positions.len() as u32;
                            positions.push(local_p.to_array());
                            normals.push(local_n.to_array());
                            uv0.push(item.geometry.uv0.get(oi).copied().unwrap_or([0.5, 0.5]));
                            uv1.push(item.geometry.uv1.get(oi).copied().unwrap_or([0.0, 0.0]));
                            if !v_is_distal[oi] || rel_model.length() < 0.09 {
                                cut_verts.push(idx);
                            }
                            idx
                        });
                        tri_out[ti] = new_i;
                    }
                    indices.extend_from_slice(&tri_out);
                }

                if indices.is_empty() {
                    continue;
                }
                if cut_verts.len() >= 3 {
                    // Sort perimeter vertices angularly around the stump cut plane and close the fan!
                    let mut centroid = Vec3::ZERO;
                    for &vi in &cut_verts {
                        centroid += Vec3::from(positions[vi as usize]);
                    }
                    centroid /= cut_verts.len() as f32;
                    let arm_axis = positions
                        .iter()
                        .fold(Vec3::ZERO, |acc, p| acc + (Vec3::from(*p) - centroid))
                        .normalize_or_zero();
                    let n_axis = if arm_axis.length_squared() > 0.01 { arm_axis } else { Vec3::Z };
                    let ref_up = if n_axis.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
                    let t_u = n_axis.cross(ref_up).normalize_or_zero();
                    let t_v = n_axis.cross(t_u).normalize_or_zero();
                    cut_verts.sort_by(|&a, &b| {
                        let pa = Vec3::from(positions[a as usize]) - centroid;
                        let pb = Vec3::from(positions[b as usize]) - centroid;
                        let aa = pa.dot(t_v).atan2(pa.dot(t_u));
                        let ab = pb.dot(t_v).atan2(pb.dot(t_u));
                        aa.total_cmp(&ab)
                    });
                    let center_idx = positions.len() as u32;
                    positions.push(centroid.to_array());
                    normals.push((-n_axis).to_array());
                    uv0.push(uv0[cut_verts[0] as usize]);
                    uv1.push([0.0, 0.0]);
                    for k in 0..cut_verts.len() {
                        indices.push(center_idx);
                        indices.push(cut_verts[k]);
                        indices.push(cut_verts[(k + 1) % cut_verts.len()]);
                    }
                }
                let mut mat = item.material.clone();
                mat.two_sided = true;
                extracted.push((
                    Geometry { positions, normals, uv0, uv1, indices },
                    mat,
                    format!("{}_severed_arm", item.name),
                ));
            } else if distal_bones.contains(&item.node) {
                // Rigid forearm/hand/gauntlet TriMesh node (common on armored/clothing KOTOR II bodies!)
                let node_ms = src.rest_model.get(item.node).copied().unwrap_or(Mat4::IDENTITY);
                let mut positions = Vec::with_capacity(item.geometry.positions.len());
                let mut normals = Vec::with_capacity(item.geometry.normals.len());
                for (p, n) in item.geometry.positions.iter().zip(&item.geometry.normals) {
                    let pm = (node_ms.transform_point3(Vec3::from(*p)) - rest_stump_pos) * ARM_READABILITY_SCALE;
                    let nm = node_ms.transform_vector3(Vec3::from(*n)).normalize_or_zero();
                    positions.push(src_rot_only.transform_vector3(pm).to_array());
                    normals.push(src_rot_only.transform_vector3(nm).normalize_or_zero().to_array());
                }
                if !item.geometry.indices.is_empty() {
                    let mut mat = item.material.clone();
                    mat.two_sided = true;
                    extracted.push((
                        Geometry {
                            positions,
                            normals,
                            uv0: item.geometry.uv0.clone(),
                            uv1: item.geometry.uv1.clone(),
                            indices: item.geometry.indices.clone(),
                        },
                        mat,
                        format!("{}_severed_arm", item.name),
                    ));
                }
            }
        }

        if extracted.is_empty() {
            return None;
        }
        // Measure principal arm axis from proximal cut `[0,0,0]` toward the hand so the tumbling
        // rigid body lays the severed arm cleanly FLAT ON ITS SIDE on the walkmesh (never upright!).
        let mut mean_pos = Vec3::ZERO;
        let mut total_v = 0usize;
        for (geom, _, _) in &extracted {
            for p in &geom.positions {
                mean_pos += Vec3::from(*p);
                total_v += 1;
            }
        }
        let arm_local_axis = if total_v > 0 && mean_pos.length_squared() > 1e-5 {
            (mean_pos / total_v as f32).normalize()
        } else {
            Vec3::NEG_Z
        };
        let prop_inst = self.instances.len();
        let src = &self.instances[source_inst];
        let prop_base = Mat4::from_translation(stump_world_pos);
        let mut prop_trauma = src.trauma;
        prop_trauma.is_head = 0.0;
        prop_trauma.blood = (prop_trauma.blood + 0.40).clamp(0.0, 1.0);
        prop_trauma.burn = (prop_trauma.burn + 0.45).clamp(0.0, 1.0);
        prop_trauma.add_wound(Vec3::ZERO, -0.16);

        let mut world = vec![Mat4::IDENTITY; src.model.nodes.len().max(1)];
        world[0] = prop_base;
        let model_space = vec![Mat4::IDENTITY; src.model.nodes.len().max(1)];
        let rest_model = model_space.clone();
        self.instances.push(Instance {
            placed: Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: "severed_arm".to_string(),
                position: stump_world_pos.to_array(),
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: "severed_arm".to_string(),
                weapons: Vec::new(),
                client: None,
            },
            model: src.model.clone(),
            chain: Vec::new(),
            chain_scales: vec![1.0],
            stunt_chain: Vec::new(),
            stunt_scales: Vec::new(),
            visual_slide: None,
            base: prop_base,
            attach: None,
            animations: Vec::new(),
            started: 0.0,
            clock: 0.0,
            rate: 1.0,
            weight: 1.0,
            transition: 0.0,
            once: true,
            pose: None,
            overlay: None,
            then: None,
            world,
            model_space,
            skin_local: Vec::new(),
            rest_model,
            rest: src.rest.clone(),
            chunk_of: None,
            scale: 1.0,
            gob_sphere: 0.65,
            client: None,
            gob: src.gob.clone(),
            gob_node: false,
            hidden: false,
            unrendered: false,
            force_visible: false,
            attach_mode: 0,
            pins: Vec::new(),
            pin_points: Vec::new(),
            out_of_place: false,
            anim_base: crate::animbase::AnimBase::default(),
            gob_state: crate::animbase::GobState::default(),
            // Stagger initial occlusion timers across 16 buckets so all 200+ area instances never
            // fire `step_sight` raycasts on the exact same frame (eliminates periodic hitch spikes!).
            sight: crate::scene_rooms::Occlusion {
                timer: ((prop_inst % 16) as f32) * (crate::scene_rooms::OCCLUSION_PERIOD / 16.0),
                visible: true,
            },
            tilt_up: Vec3::Z,
            hit_cache: std::cell::OnceCell::new(),
            external_control: true,
            trauma: prop_trauma,
            severed_limb: None,
            hit_recoil: None,
        });
        for (geometry, material, name) in extracted {
            self.items.push(DrawItem {
                instance: prop_inst,
                node: 0,
                name,
                geometry: Rc::new(geometry),
                skin: None,
                material,
                is_object: true,
                tweak: None,
                affected_by_fog: true,
                grass: None,
                dangly: None,
                is_skybox_bg: false,
            });
        }
        Some((prop_inst, stump_world_pos, arm_local_axis))
    }

    /// Moves an instance (one not attached to another; what is attached to it follows) to
    /// `position`, turned `facing` radians about +Z (models face +Y).
    pub fn set_transform(&mut self, instance: usize, position: Vec3, facing: f32) {
        let Some(inst) = self.instances.get_mut(instance) else { return };
        let up = inst.tilt_up.normalize_or(Vec3::Z);
        let rot = Quat::from_rotation_arc(Vec3::Z, up) * Quat::from_rotation_z(facing);
        inst.base = Mat4::from_rotation_translation(rot, position);
        inst.placed.position = position.to_array();
        inst.placed.facing = facing;
    }

    /// Returns the last animation name requested on `instance` via `play_channel`/`set_animation`,
    /// even when the vanilla carrier `.mdl` lacks that clip (e.g. `plc_bag02` opening/closing).
    #[inline]
    pub fn requested_anim(&self, instance: usize) -> Option<&str> {
        self.requested_anims.get(&instance).map(|(n, _)| n.as_str())
    }

    /// Plays the first of `names` the instance's model or its supermodels have, instead of what
    /// it plays; false (and unchanged) if it has none of them.
    pub fn set_animation(&mut self, instance: usize, names: &[&str]) -> bool {
        let time = self.time;
        if self.instances.get(instance).is_none() {
            return false;
        }
        if let Some(&first) = names.first().filter(|n| !n.is_empty()) {
            let changed = self
                .requested_anims
                .get(&instance)
                .is_none_or(|(prev, _)| !prev.eq_ignore_ascii_case(first));
            if changed {
                self.requested_anims.insert(instance, (first.to_string(), time));
            }
        }
        let Some(inst) = self.instances.get_mut(instance) else { return false };
        let Some(animation) = names.iter().find_map(|n| anim::find_animation(&inst.chain, n)) else { return false };
        let (name, transition) = (animation.name.clone(), animation.transition);
        if let Some(entries) = capture_retained_hood_from_anim(inst, &name) {
            self.retained_hoods.insert(instance, (Rc::as_ptr(&inst.model) as usize, entries));
        }
        if inst.animations.len() != 1 || inst.animations[0] != name {
            // The new animation starts from its beginning and blends in over its transition
            // from the pose the nodes stand in (Gob::PlayAnimation drops the old channel).
            inst.weight = if inst.animations.is_empty() { 1.0 } else { 0.0 };
            inst.transition = transition;
            inst.animations = vec![name];
            inst.started = time;
            inst.clock = 0.0;
        }
        inst.rate = 1.0;
        inst.once = false;
        inst.then = None;
        self.sync_heads(instance);
        true
    }

    /// The heads on a body play its animation (CSWCAnimBaseTW::SetAnimationInternal: each
    /// sub-model plays the name, else "default"; one with neither keeps what it plays), on the
    /// body's clock.
    fn sync_heads(&mut self, body: usize) {
        let heads: Vec<usize> =
            (0..self.instances.len()).filter(|&i| self.instances[i].placed.kind == ObjectKind::Creature && self.instances[i].attach.is_some_and(|(b, _)| b == body)).collect();
        if heads.is_empty() {
            return;
        }
        let b = &self.instances[body];
        let (names, started, clock, rate, then) = (b.animations.clone(), b.started, b.clock, b.rate, b.then.clone());
        let (weight, transition, once, overlay) = (b.weight, b.transition, b.once, b.overlay.clone());
        for h in heads {
            let head = &mut self.instances[h];
            let (first, next_then, next_overlay) = {
                let own = |name: &str| head.find_anim_scaled(name).or_else(|| head.find_anim_scaled("default")).map(|(a, _)| a.name.clone());
                let Some(first) = names.first().and_then(|n| own(n)) else { continue };
                let next_then = then.as_deref().and_then(own);
                let next_overlay = overlay.as_ref().and_then(|o| Some(Overlay { name: own(&o.name)?, ..o.clone() }));
                (first, next_then, next_overlay)
            };
            head.animations = vec![first];
            head.then = next_then;
            head.started = started;
            head.clock = clock;
            head.rate = rate;
            head.weight = weight;
            head.transition = transition;
            head.once = once;
            head.overlay = next_overlay;
        }
    }

    /// The names a creature without a client set plays for a server animation (a model view).
    fn plain_names(id: u16) -> &'static [&'static str] {
        use crate::client_anim::ids;
        match id {
            ids::WALK | ids::WALK_BACK => &["walk", "cwalk"],
            ids::RUN => &["run", "crun"],
            _ => &["pause1", "cpause1"],
        }
    }

    /// Gob::PlayAnimation of `name` on the instance's base channel: one
    /// already playing it keeps its time (its speed and flags change); a new one starts at
    /// `start` seconds (wrapped into its length), else at its end playing backwards or its
    /// start playing forwards, and blends in over its transition from the pose the nodes stand
    /// in, unless out of place (flag 2); flag 1 plays it once.
    pub fn play_channel(&mut self, instance: usize, name: &str, speed: f32, flags: u32, start: f32) {
        let time = self.time;
        if self.instances.get(instance).is_none() {
            return;
        }
        if !name.is_empty() {
            let changed = self
                .requested_anims
                .get(&instance)
                .is_none_or(|(prev, _)| !prev.eq_ignore_ascii_case(name));
            if changed {
                self.requested_anims.insert(instance, (name.to_string(), time));
            }
        }
        let Some(inst) = self.instances.get_mut(instance) else { return };
        let Some((animation, _)) = inst.find_anim_scaled(name) else { return };
        let (anim_name, length, transition) = (animation.name.clone(), animation.length, animation.transition);
        if let Some(entries) = capture_retained_hood_from_anim(inst, &anim_name) {
            self.retained_hoods.insert(instance, (Rc::as_ptr(&inst.model) as usize, entries));
        }
        if !(inst.animations.len() == 1 && inst.animations[0].eq_ignore_ascii_case(&anim_name)) {
            let mut at = start.max(0.0);
            if length > 0.0 {
                while at > length {
                    at -= length;
                }
            }
            inst.clock = if at != 0.0 {
                at
            } else if speed < 0.0 {
                length
            } else {
                0.0
            };
            inst.weight = if flags & 2 == 0 && inst.pose.is_some() { 0.0 } else { 1.0 };
            inst.transition = transition;
            inst.animations = vec![anim_name];
            inst.started = time;
        }
        inst.rate = speed;
        inst.once = flags & 1 != 0;
        inst.then = None;
        self.sync_heads(instance);
    }

    /// The overlay layer (CSWCAnimBase::SetOverlayAnimation's PlayAnimation, flag 8): plays
    /// `name` (once with flag 1; one already there keeps its time), lets it end (0x400: it
    /// fades out) or drops it (0x80).
    pub fn play_overlay(&mut self, instance: usize, name: &str, speed: f32, flags: u32) {
        let Some(inst) = self.instances.get_mut(instance) else { return };
        let Some((animation, _)) = inst.find_anim_scaled(name) else { return };
        let (anim_name, length, transition) = (animation.name.clone(), animation.length, animation.transition);
        if flags & 0x80 == 0
            && let Some(entries) = capture_retained_hood_from_anim(inst, &anim_name)
        {
            self.retained_hoods.insert(instance, (Rc::as_ptr(&inst.model) as usize, entries));
        }
        let same = inst.overlay.as_ref().is_some_and(|o| o.name.eq_ignore_ascii_case(&anim_name));
        if flags & 0x80 != 0 {
            if same {
                inst.overlay = None;
            }
        } else if flags & 0x400 != 0 {
            if same && let Some(o) = inst.overlay.as_mut() {
                o.flags |= 0x401;
            }
        } else if same && let Some(o) = inst.overlay.as_mut() {
            o.rate = speed;
            o.flags = flags;
        } else {
            let clock = if speed < 0.0 { length } else { 0.0 };
            inst.overlay = Some(Overlay { name: anim_name, clock, rate: speed, flags, weight: 0.0, transition, length });
        }
        self.sync_heads(instance);
    }

    /// Attach or detach a per-dialogue stunt animation model (`Gob->offset_0x88`, mirroring
    /// -> `Gob::virtual method` and -> `Gob::virtual method`) on `instance`
    /// and any attached head instances (`0xfe`). Returns true if loaded/cleared successfully.
    pub fn set_stunt_model(&mut self, instance: usize, name: Option<&str>) -> bool {
        let (chain, scales) = match name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(model_name) => {
                let Some(res) = self.fx_res() else { return false };
                let chain = res.model_chain(model_name);
                if chain.is_empty() {
                    return false;
                }
                let scales = res.model_chain_scales(&chain);
                (chain, scales)
            }
            None => (Vec::new(), Vec::new()),
        };
        let attached: Vec<usize> = (0..self.instances.len())
            .filter(|&i| self.instances[i].attach.is_some_and(|(p, _)| p == instance))
            .collect();
        let clearing = chain.is_empty();
        if let Some(inst) = self.instances.get_mut(instance) {
            inst.stunt_chain = chain.clone();
            inst.stunt_scales = scales.clone();
            if clearing {
                inst.out_of_place = false;
            }
        } else {
            return false;
        }
        for h in attached {
            if let Some(head) = self.instances.get_mut(h) {
                head.stunt_chain = chain.clone();
                head.stunt_scales = scales.clone();
                if clearing {
                    head.out_of_place = false;
                }
            }
        }
        true
    }

    /// Runs `f` on the instance's client creature and its anim base (the creature is out of
    /// the instance meanwhile).
    pub(crate) fn with_client<R>(&mut self, instance: usize, f: impl FnOnce(&mut ClientCreature, &mut SceneBase, &crate::client_anim::AnimTable) -> R) -> Option<R> {
        let mut client = self.instances.get_mut(instance)?.client.take()?;
        client.anim.dialog_state = self.fidgets_held;
        client.anim.dialog_gui = self.dialog_gui;
        client.anim.paused_by_combat = self.paused_by_combat;
        client.anim.input_moving = self.input_moving;
        let table = self.anim_table.clone();
        let set = client.anim.set;
        let before = client.anim.current;
        let r = f(&mut client, &mut SceneBase { scene: self, instance, set }, &table);
        if client.anim.current != before && anim_debug() {
            let name = |id: u16| self.animations.as_deref().and_then(|t| crate::client_anim::animation_name(t, id, &set)).unwrap_or_default();
            let a = &client.anim;
            println!(
                "anim: {} {:#x} -> {:#x} {} (looping {:#x}, {} ms left, {} queued) at {:.2} s, object {:#x}",
                self.instances[instance].placed.template,
                before,
                a.current,
                name(a.current),
                a.looping,
                a.remaining,
                a.queue.len(),
                self.time,
                self.instances[instance].placed.object.map_or(0x7f00_0000, |o| o.0)
            );
        }
        self.instances[instance].client = Some(client);
        Some(r)
    }

    /// Marks a creature instance as externally animated/positioned (e.g., by `RedeemedPlaytest`
    /// during active combat) so `Scene::client_frame` does not clobber its combat animations.
    pub fn set_external_control(&mut self, instance: usize, external: bool) {
        if let Some(inst) = self.instances.get_mut(instance) {
            inst.external_control = external;
        }
    }

    pub fn client_frame(&mut self, dt: f32) {
        self.client_carry += dt.max(0.0) * 1000.0;
        let dt_ms = self.client_carry as u32;
        self.client_carry -= dt_ms as f32;
        self.client_ms += u64::from(dt_ms);
        self.fx_res();
        let ground_faces = self.ground_faces();
        let held = self.fidgets_held;
        let (now, player) = (self.client_ms, self.combat_fx.player);
        let mut rand = std::mem::replace(&mut self.rand, MsvcRand::seed(1));
        let mut globals = std::mem::take(&mut self.ai_globals);
        let tilts = self.combat_fx.appearance.clone();
        let footsteps = self.combat_fx.footstepsounds.clone();
        for i in 0..self.instances.len() {
            if self.instances[i].hidden {
                if let Some(c) = self.instances[i].client.as_mut()
                    && c.ai.walk_loop_playing
                {
                    c.ai.walk_loop_playing = false;
                    let id = self.instances[i].placed.object.map_or(0x7f00_0000, |o| o.0);
                    crate::sound_calls::push(crate::sound_calls::Call::WalkLoop {
                        object: id,
                        sound: None,
                        group: 0x12,
                        at: [0.0; 3],
                        pitch_scale: 1.0,
                    });
                }
                continue;
            }
            if self.instances[i].external_control {
                continue;
            }
            let inst = &self.instances[i];
            let id = inst.placed.object.map_or(0x7f00_0000, |o| o.0);
            let position = inst.base.w_axis.truncate().to_array();
            let facing = inst.client.as_ref().and_then(|c| c.facing).unwrap_or_else(|| inst.base.y_axis.truncate().normalize_or_zero().to_array());
            let template = inst.placed.template.clone();
            let app_row = inst.client.as_ref().and_then(|c| c.anim.appearance);
            let ground_tilt = app_row
                .zip(tilts.as_deref())
                .and_then(|(row, t)| t.get(row, "groundtilt"))
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let walk_loop = app_row
                .zip(tilts.as_deref())
                .zip(footsteps.as_deref())
                .and_then(|((row, app), fstep)| {
                    let step_row = app.get(row, "footsteptype")?.trim().parse::<usize>().ok()?;
                    let rolling = fstep.get(step_row, "rolling")?.trim();
                    if rolling.is_empty() || rolling == "****" {
                        return None;
                    }
                    let pitch_offset = fstep.get(step_row, "pitchoffset").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
                    let size = app.get(row, "sizecategory").and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
                    let group = crate::footstep_fx::footstep_group(id == player, size);
                    Some((rolling.to_string(), group, pitch_offset))
                });
            let driven = self.with_client(i, |c, base, t| {
                if !c.ai.started {
                    c.ai.started = true;
                    c.ai.world = (0, now.wrapping_sub(u64::from(dt_ms)) as u32);
                }
                let drive = c.drive.take();
                let mut host = crate::ai_scene::SceneAi {
                    c,
                    base,
                    table: t,
                    rand: &mut rand,
                    globals: &mut globals,
                    now,
                    player,
                    id,
                    held,
                    position,
                    facing,
                    ground_tilt,
                    drive,
                    fidget: None,
                    drove: false,
                    left: None,
                    ground_faces: ground_faces.clone(),
                    walk_loop,
                    tilt_up: None,
                };
                let (_, gate) = crate::creature_ai::ai_update(&mut host);
                let fidget = host.fidget;
                let driven = (host.drove, host.left, host.tilt_up);
                if anim_debug() {
                    if let Some((f, elapsed, due)) = fidget {
                        println!(
                            "anim: fidget: {template} {f:#x} after {elapsed} ms of the pause (due {due}), the next due in {} ms, at {:.2} s, object {id:#x}",
                            c.anim.fidget.due,
                            now as f64 / 1000.0
                        );
                    }
                    if let Some(g) = gate.filter(|g| c.ai.dead.map_or(g.dead, |was| was != g.dead)) {
                        let tilt = if g.to_ground { "the ground's normal" } else { "the Z axis" };
                        let state = if g.dead { "dead" } else { "alive" };
                        println!("anim: death gate: {template} {state} (pitch {:?}), the anim base tilted to {tilt}, at {:.2} s, object {id:#x}", g.pitch, now as f64 / 1000.0);
                    }
                }
                if let Some(g) = gate {
                    c.ai.dead = Some(g.dead);
                }
                c.anim.now += u64::from(dt_ms);
                driven
            });
            if let Some((_, _, Some(target_up))) = driven {
                let inst = &mut self.instances[i];
                let alpha = if dt > 0.0 { (dt * 10.0).clamp(0.0, 1.0) } else { 1.0 };
                let up = inst.tilt_up.lerp(target_up, alpha).normalize_or(Vec3::Z);
                if (up - inst.tilt_up).length_squared() > 1e-8 || (up - Vec3::Z).length_squared() > 1e-8 {
                    inst.tilt_up = up;
                    let pos = inst.base.w_axis.truncate();
                    let rot = Quat::from_rotation_arc(Vec3::Z, up) * Quat::from_rotation_z(inst.placed.facing);
                    inst.base = Mat4::from_rotation_translation(rot, pos);
                }
            }
            // first test: the keys' walk, run and
            // pause wait while a conversation's animation shows. Said once per animation.
            if let Some((true, left, _)) = driven {
                let held = left.map(|a| (i, a));
                if let Some((_, a)) = held.filter(|h| Some(*h) != self.drive_left) {
                    println!("ui: the driven creature's walk, run and pause wait: it shows the conversation's animation {a}");
                }
                self.drive_left = held;
            }
        }
        self.rand = rand;
        self.ai_globals = globals;
    }

    /// The server's animation and speed for a creature (ClientServerSyncHandler_Animation).
    pub fn client_sync(&mut self, instance: usize, id: u16, speed: f32) {
        self.with_client(instance, |c, base, t| {
            c.server = Some(id);
            if matches!(id, 0x2716 | 0x2718 | 0x27ac) {
                c.anim.speed = speed;
                c.anim.update_animation(id, base, t)
            } else {
                c.anim.sync(id, speed, base, t)
            }
        });
    }

    /// The server's animation a client creature was made with (the 'A' it came in): taken as the last
    /// synced, not played.
    pub fn client_server_seen(&mut self, instance: usize, id: u16) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.server = Some(id);
        }
    }

    /// The server's animation a client creature last synced (None: none yet, or no client creature).
    pub fn client_last_server(&self, instance: usize) -> Option<u16> {
        self.instances.get(instance).and_then(|i| i.client.as_ref()).and_then(|c| c.server)
    }

    /// What the client creature knows of its server creature (`None`: no server creature
    /// modelled, the creature takes every animation).
    pub fn client_server(&mut self, instance: usize, view: Option<crate::client_anim::ServerView>) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.anim.server = view;
        }
    }

    /// The creature update's state byte
    /// and whether AIUpdate takes for the creature (`server_moved`: the server moves
    /// it; not the creature the client drives nor a follower), whose end sets ready and the pause
    /// by the byte (`Animator::server_moved_stance`).
    pub fn client_ai_state(&mut self, instance: usize, state: u8, server_moved: bool) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.anim.ai_state = state;
            c.anim.server_moved = server_moved;
        }
    }

    /// The server creature's (tsl-sim's `motion.movement_state`) for `drive_creature`'s test; None
    /// when the creature has no server creature.
    pub fn client_movement_state(&mut self, instance: usize, state: Option<i32>) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.movement_state = state;
        }
    }

    /// The creature's appearance.2da row (for the death's visual effect).
    pub fn client_appearance(&mut self, instance: usize, row: usize) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.anim.appearance = Some(row);
        }
    }

    /// What the client shows for a walk, run or pause it drives itself (a party member's:
    /// FollowAnimationUpdate): the injured variants for an injured creature (`Animator::injured_variant`).
    pub fn client_injured_variant(&self, instance: usize, id: u16) -> u16 {
        self.instances.get(instance).and_then(|i| i.client.as_ref()).map_or(id, |c| c.anim.injured_variant(id))
    }

    pub fn client_script_overlay(&mut self, instance: usize, id: u16) -> Option<()> {
        self.with_client(instance, |_, base, _| crate::client_anim::Animator::base_overlay(base, id, true))
    }

    /// The weapon draw for a weapon changed in a hand.
    pub fn client_draw(&mut self, instance: usize) {
        self.with_client(instance, |c, base, _| c.anim.weapon_changed(false, true, base));
    }

    /// Weapon flourish: powers hand items and plays `0x27ad`
    /// overlay while moving or `0x27ae` fire-and-forget for 1500 ms while standing (R2-44).
    pub fn client_flourish(&mut self, instance: usize) -> bool {
        let info = self.with_client(instance, |c, base, _| {
            if c.anim.paused_by_combat {
                return None;
            }
            let anim = crate::creature_model::DRAW_KEY_ANIMATION as u16;
            let row = crate::client_anim::server_to_client(anim, &c.anim.set);
            // Unmapped stances (1 = baton/torch, 8 = unarmed) leave `row == anim` (0x27ae).
            if matches!(c.anim.set.stance, 1 | 8) || row == 0 || row == anim {
                return None;
            }
            let stance = c.anim.set.stance;
            let moving = c.anim.input_moving;
            let play_id = if moving { crate::client_anim::DRAW_MOVING } else { anim };
            let set = c.anim.set;
            c.power(true);
            c.anim.play_draw(anim, base);
            Some((stance, play_id, set))
        }).flatten();
        let Some((stance, play_id, set)) = info else { return false };
        // Power attached hand weapons (ignites lightsaber blades if currently off).
        let items: Vec<usize> = (0..self.instances.len())
            .filter(|&i| self.instances[i].placed.kind == ObjectKind::Item && self.instances[i].attach.is_some_and(|(b, _)| b == instance))
            .collect();
        for i in items {
            self.set_animation(i, &["powered"]);
        }
        // If the flourish clip itself lacks a SwingShort/SwingLong/SwingTwirl event (common for
        // standing `g2w1`/`g3w1`/`g4w1` or non-saber melee), emit a SwingTwirl directly so pressing
        // X while standing is always audible.
        let has_swing_event = self
            .animations
            .as_deref()
            .and_then(|t| crate::client_anim::animation_name(t, play_id, &set))
            .and_then(|name| self.instances.get(instance).and_then(|inst| anim::find_animation(&inst.chain, &name)))
            .is_some_and(|a| a.events.iter().any(|e| tsl_audio::combat::swing_count(&e.name).is_some()));
        if !has_swing_event && matches!(stance, 2 | 3 | 4) {
            if let Some(object) = self.instances.get(instance).and_then(|inst| inst.placed.object).map(|o| o.0) {
                let count = tsl_audio::combat::swing_count("SwingTwirl").unwrap_or(3);
                let digit = self.rand.rand() as u32 % count;
                crate::sound_calls::push(crate::sound_calls::Call::Swing { object, event: "SwingTwirl", digit });
            }
        }
        true
    }

    /// The death's visual effect:
    /// appearance.2da's DeathVFX (an integer; none, no effect) at the creature's DeathVFXNode
    /// ("impact" where the cell is missing), else one metre over where it stands, as a
    /// fire-and-forget visual effect.
    pub fn death_visual(&mut self, instance: usize, appearance: Option<usize>) {
        // (The client creature is out of its instance while it animates: the row comes with the call.)
        let Some(row) = appearance else { return };
        self.fx_res();
        let Some(table) = self.combat_fx.appearance.clone() else { return };
        if row >= table.rows() {
            return;
        }
        let Some(visual) = table.get(row, "deathvfx").and_then(|v| v.trim().parse::<i32>().ok()) else { return };
        let node = table.get(row, "deathvfxnode").map(|v| v.trim().to_string()).unwrap_or_else(|| "impact".to_string());
        let at = match self.node_position(instance, &node) {
            Some(p) => p,
            None => {
                let p = self.instances[instance].base.w_axis.truncate();
                [p.x, p.y, p.z + 1.0]
            }
        };
        self.fire_and_forget(visual as u16, at);
    }

    /// An attack the server resolved (the attack data, kind 1): the row the attacker's client
    /// creature picked plays once over the swing's `ms` (AddFireForgetAnimation, the speed its
    /// length over that time), cutting short what plays.
    pub fn client_attack(&mut self, instance: usize, row: u16, ms: u32) {
        self.with_client(instance, |c, base, t| {
            let duration_ms = ms.min(u16::MAX as u32) as u16;
            c.anim.add_fire_forget(row, crate::client_anim::FireForget::Attack { duration_ms, next: None }, base, t)
        });
    }

    pub fn client_combat(&mut self, instance: usize, on: bool) {
        let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) else { return };
        if c.anim.combat == on {
            return;
        }
        c.anim.combat = on;
        let down = c.anim.server.is_some_and(|s| s.down());
        if on {
            c.look_blocked = false;
            self.look_at(instance, None, 0.0);
        }
        let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) else { return };
        c.look_blocked = on;
        if down {
            return;
        }
        c.power(on);
        let name = if on { "powered" } else { "off" };
        let items: Vec<usize> = (0..self.instances.len()).filter(|&i| self.instances[i].placed.kind == ObjectKind::Item && self.instances[i].attach.is_some_and(|(b, _)| b == instance)).collect();
        for i in items {
            self.set_animation(i, &[name]);
        }
    }

    /// Powers or unpowers a creature's attached hand item (`slot`: `0x10` right hand, `0x20` left
    /// hand, or any other value for both hands), matching `CSWCItem::PowerItem` from
    /// `CreatureFlourishWeapon` so neutral cutscene actors ignite lightsabers cleanly.
    pub fn power_creature_hand(&mut self, instance: usize, slot: u32, on: bool) {
        let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) else { return };
        if c.anim.server.is_some_and(|s| s.down()) {
            return;
        }
        c.power(on);
        let hook_node = match slot {
            0x10 => self.instances.get(instance).and_then(|b| b.model.find("rhand")),
            0x20 => self.instances.get(instance).and_then(|b| b.model.find("lhand")),
            _ => None,
        };
        let name = if on { "powered" } else { "off" };
        let items: Vec<usize> = (0..self.instances.len())
            .filter(|&i| {
                self.instances[i].placed.kind == ObjectKind::Item
                    && self.instances[i].attach.is_some_and(|(b, n)| b == instance && hook_node.is_none_or(|h| h == n))
            })
            .collect();
        for i in items {
            self.set_animation(i, &[name]);
        }
    }

    pub fn client_showing(&self, instance: usize) -> Option<(u16, u16)> {
        self.instances.get(instance)?.client.as_ref().map(|c| (c.anim.current, c.anim.looping))
    }

    /// Synchronizes Stealth Mode and Stealth Run feat (`0xc5`) onto a creature's `ClientCreature`
    /// so `creature_motion::drive_animation` plays the crouched sneak-walk (`0x2795`) when sneaking.
    pub fn client_stealth(&mut self, instance: usize, stealth: bool, stealth_run: bool) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.stealth = stealth;
            c.stealth_run = stealth_run;
        }
    }

    /// The client's mover of a creature (motion.rs), as it stands.
    pub fn set_mover(&mut self, instance: usize, mover: crate::motion::Mover) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.mover = Some(mover);
            c.facing = None;
        }
    }

    /// A creature the server moves, for this frame: at `pos`, the server facing it `wanted`
    /// (radians); `server` its animation when it changed, else (None) the walk, run or
    /// pause its movement shows; `running` the move's run flag, if known (else guessed by
    /// `speeds`). The animation is synced, a walk or run plays on at the rate for its speed
    /// (ClientServerSyncHandler_Position), and the facing turns toward the way it goes (moving)
    /// or the server's facing (standing) by the standalone RotateCreatureToOrientation
    /// (creature_motion.rs: the turn in place, the hostile facing, the facing's step). Returns
    /// the facing it shows (radians).
    #[allow(clippy::too_many_arguments)]
    pub fn drive_creature(&mut self, instance: usize, gait: &crate::motion::Gait, pos: Vec3, wanted: f32, server: Option<u16>, running: Option<bool>, speeds: (f32, f32), dt: f32) -> f32 {
        let Some(inst) = self.instances.get_mut(instance) else { return wanted };
        let Some(client) = inst.client.as_mut() else {
            self.set_transform(instance, pos, wanted - std::f32::consts::FRAC_PI_2);
            return wanted;
        };
        let placed = (Vec3::from(inst.placed.position), inst.placed.facing + std::f32::consts::FRAC_PI_2);
        let initial_facing = client
            .facing
            .map(|f| glam::Vec2::new(f[0], f[1]))
            .filter(|v| v.length_squared() > 1e-8)
            .unwrap_or_else(|| Vec2::from_angle(placed.1));
        let mut mover = client.mover.take().unwrap_or(crate::motion::Mover { last: Some(placed.0), facing: initial_facing });
        let seen = mover.look(gait, pos, wanted, running, speeds, dt);
        client.mover = Some(mover);
        let (ms, gait) = ((dt.max(0.0) * 1000.0) as u32, *gait);
        self.with_client(instance, |c, base, t| {
            // Clear any queued drive pick so a server-driven frame does not collide with client_frame's drive override.
            c.drive = None;
            // The client's own pick is the injured walk, run or pause for an injured creature
            // the server's animation is shown as sent.
            let id = server.unwrap_or_else(|| c.anim.injured_variant(seen.animation.id));
            // Never clobber an active dialogue/cutscene or fire-and-forget animation (e.g. `cut001wl`,
            // `10499` `cuthands`, `10500` `lhandchop`) with a stationary/walk server locomotion sync.
            // When `server` is None (distance-guessed client locomotion without a cutscene lock),
            // allow normal walk/run to take over.
            let in_cutscene_or_ff = c.anim.cutscene_lock
                || (server.is_some() && matches!(c.anim.current, 1000..=0x6bf))
                || t.fire_and_forget(c.anim.current, &c.anim.set);
            let in_cutscene_anim = in_cutscene_or_ff || !c.anim.queue.is_empty();
            // When a creature is actively translating across the floor with a walk/run target
            // (outside out-of-place cutscene stunts and `dialog_gui && cutscene_lock`), do not let
            // a leftover stationary turn/talk fire-and-forget clip freeze locomotion into skating.
            let moving_interrupts_ff = seen.moving
                && !t.stationary(id, &c.anim.set)
                && !c.anim.out_of_place
                && !(c.anim.dialog_gui && c.anim.cutscene_lock)
                && !matches!(c.anim.current, 1000..=0x6bf);
            let block_locomotion = in_cutscene_anim && !moving_interrupts_ff;
            let stalled_in_pause = !block_locomotion && t.stationary(c.anim.current, &c.anim.set) && !t.stationary(id, &c.anim.set);
            let stalled_in_move = !block_locomotion && !t.stationary(c.anim.current, &c.anim.set) && t.stationary(id, &c.anim.set);
            if (!block_locomotion || matches!(id, 0x2716 | 0x2718 | 0x27ac)) && (c.server != Some(id) || stalled_in_pause || stalled_in_move) {
                if moving_interrupts_ff && in_cutscene_anim {
                    c.anim.remaining = 0;
                    c.anim.queue.retain(|q| !t.stationary(q.id, &c.anim.set));
                }
                c.server = Some(id);
                if matches!(id, 0x2716 | 0x2718 | 0x27ac) {
                    // The deaths come with the creature update, not the animation sync.
                    c.anim.update_animation(id, base, t);
                } else {
                    c.anim.sync(id, 1.0, base, t);
                }
            }
            // ClientServerSyncHandler_Position sets a rate only for an animation of the update that
            // is not stationary: a jump's (the server's animation
            // unchanged, a pause, a fire-and-forget, or a conversation's like `compuse` 10125) plays on at 1.0x.
            let update_moving = server.is_none() || !t.stationary(id, &c.anim.set);
            let showing_locomotion = !block_locomotion && !t.stationary(c.anim.current, &c.anim.set);
            if seen.moving && update_moving && showing_locomotion {
                let length = base.length_ms(c.anim.current) / 1000.0;
                c.anim.play_current(seen.animation.rate_for(length), base);
            } else if !seen.moving && !in_cutscene_or_ff && !t.stationary(c.anim.current, &c.anim.set) && c.movement_state.is_some_and(|s| s != 0) {
                if !c.anim.queue.is_empty() {
                    // A fire-and-forget action animation (e.g. `disablemine` 0x279d, medpac, shield)
                    // is queued while walk/run just finished: return to `c.anim.looping` (preserving
                    // `c.anim.queue` since `id == self.looping`) so `animate_fire_and_forget` pops it.
                    let looping = c.anim.looping;
                    c.server = Some(looping);
                    c.anim.speed = 1.0;
                    c.anim.set_animation(looping, false, base, t);
                } else {
                    // Vanilla : once server movement stops, snap any
                    // leftover walk/run animation back to pause and update c.server so next frame
                    // does not ping-pong back to WALK/RUN.
                    let pause = c.anim.injured_variant(crate::client_anim::ids::PAUSE);
                    c.server = Some(pause);
                    c.anim.sync(pause, 1.0, base, t);
                }
            }
            let Some(state) = c.movement_state else {
                // No server creature's state given (the driven player's own drive, window.rs): the one turn toward the
                // way it goes or the facing it was given, as before.
                let mut m = crate::motion_scene::SceneMotion::new(c, base, t, ms, gait);
                crate::creature_motion::rotate_to_orientation(&mut m, [seen.target.x, seen.target.y, 0.0]);
                return;
            };
            // the engine turns such a creature in two places, both toward the server's orientation ( and
            // which ClientServerSyncHandler_Orientation sets alike):
            if seen.moving && update_moving {
                let mut m = crate::motion_scene::SceneMotion::new(c, base, t, ms, gait);
                crate::creature_motion::rotate_to_orientation(&mut m, [seen.target.x, seen.target.y, 0.0]);
            }
            if t.stationary(c.anim.current, &c.anim.set) || state != 0 {
                let mut m = crate::motion_scene::SceneMotion::new(c, base, t, ms, gait);
                crate::creature_motion::rotate_to_orientation(&mut m, [wanted.cos(), wanted.sin(), 0.0]);
            }
        });
        let facing = self.instances[instance].client.as_ref().and_then(|c| c.mover).map_or(wanted, |m| m.angle());
        let shown = self.smooth_creature_pos(instance, pos, dt);
        self.set_transform(instance, shown, facing - std::f32::consts::FRAC_PI_2);
        facing
    }

    /// The driven player's walk, run or pause for the drive's forward speed (m/s
    /// creature_motion.rs: the run past 0.6 x DRIVEMAXSPEED at `speed / (stride / length)`, the
    /// injured ones, the pause or ready standing). False when the instance has no client creature
    /// (`set_motion` plays the plain names then).
    pub fn drive_pick(&mut self, instance: usize, forward: f32, gait: &crate::motion::Gait, _dt: f32) -> bool {
        if self.drive_held {
            let held = self
                .with_client(instance, |c, base, t| {
                    c.anim.server_moved = true;
                    c.drive = None;
                    if !t.stationary(c.anim.current, &c.anim.set) {
                        let pause = c.anim.pause_ready();
                        c.anim.speed = 1.0;
                        c.anim.set_animation(pause, false, base, t);
                    }
                })
                .is_some();
            if held && self.drive_was_held != Some(instance) {
                println!("ui: the driven creature's walk, run and pause wait: the conversation holds it");
            }
            self.drive_was_held = held.then_some(instance);
            return held;
        }
        if let Some(was) = self.drive_was_held.take() {
            self.with_client(was, |c, _, _| c.anim.server_moved = false);
        }
        let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) else { return false };
        c.drive = Some((forward, *gait));
        true
    }

    /// Immediately snaps a creature's client orientation, mover facing, and world transform to
    /// direction vector `v` (used by `CSWCCreature::SetOrientation` / during
    /// dialogue camera cuts so NPCs and party followers immediately face their conversation partner).
    pub fn snap_creature_facing(&mut self, instance: usize, v: [f32; 3]) -> Option<f32> {
        let len2 = (v[0] * v[0] + v[1] * v[1]).sqrt();
        if len2 < 1e-6 {
            return None;
        }
        let dir = Vec2::new(v[0] / len2, v[1] / len2);
        let n = tsl_world::object::normalize(v);
        let pos = self.instances.get(instance)?.base.w_axis.truncate();
        if let Some(client) = self.instances[instance].client.as_mut() {
            client.facing = Some(n);
            match client.mover.as_mut() {
                Some(m) => m.facing = dir,
                None => client.mover = Some(crate::motion::Mover { last: Some(pos), facing: dir }),
            }
        }
        let facing = dir.y.atan2(dir.x);
        if let Some(inst) = self.instances.get_mut(instance) {
            inst.visual_slide = None;
        }
        self.set_transform(instance, pos, facing - std::f32::consts::FRAC_PI_2);
        Some(facing)
    }

    /// A party member that follows the leader (CSWCCreature::FollowAnimationUpdate
    /// creature_motion.rs): now at `pos`, its place in the party `index` (1 or 2), its run speed
    /// `run_speed`. Its follow record is what the server's moves give: the speed
    /// (mm/s) from where it stood last frame and the way it went (standing, the way it faces).
    /// The walk, run or pause and its rate, then the facing's turn toward the way. Returns the
    /// facing it shows (radians), or None without a client creature.
    pub fn follow_creature(&mut self, instance: usize, gait: &crate::motion::Gait, pos: Vec3, index: i32, run_speed: f32, dt: f32) -> Option<f32> {
        let inst = self.instances.get_mut(instance)?;
        let placed = (Vec3::from(inst.placed.position), inst.placed.facing + std::f32::consts::FRAC_PI_2);
        let client = inst.client.as_mut()?;
        let mut mover = client.mover.take().unwrap_or(crate::motion::Mover { last: Some(placed.0), facing: Vec2::from_angle(placed.1) });
        let moved = mover.last.map_or(Vec2::ZERO, |l| (pos - l).truncate());
        mover.last = Some(pos);
        let dist = moved.length();
        let jump_limit = (run_speed / 1000.0).max(5.4) * dt.max(0.05) * 2.5;
        let raw_speed = if dt > 0.0 && dist <= jump_limit { (dist / dt * 1000.0).min(run_speed.max(1000.0) * 1.5) } else { 0.0 };
        // Vanilla (`walkmesh/src/follow.rs:372`) deadbands follow pace below 10 mm/s
        // so exponential settling next to doors picks PAUSE rather than a frozen-rate WALK loop.
        let speed = if raw_speed < 10.0 { 0.0 } else { raw_speed };
        let way = if speed > 0.0 { moved } else { mover.facing };
        client.mover = Some(mover);
        let (ms, gait) = ((dt.max(0.0) * 1000.0) as u32, *gait);
        self.with_client(instance, |c, base, t| {
            if index != 1 && index != 2 {
                if !t.stationary(c.anim.current, &c.anim.set) {
                    let pause = c.anim.injured_variant(crate::client_anim::ids::PAUSE);
                    c.anim.sync(pause, 1.0, base, t);
                }
                return;
            }
            let mut m = crate::motion_scene::SceneMotion::new(c, base, t, ms, gait);
            m.follow = (speed, [way.x, way.y, 0.0]);
            m.party_index = index;
            m.run_speed = run_speed;
            crate::creature_motion::follow_animation_update(&mut m);
        });
        let facing = self.instances[instance].client.as_ref().and_then(|c| c.mover).map_or(0.0, |m| m.angle());
        let shown = self.smooth_creature_pos(instance, pos, dt);
        self.set_transform(instance, shown, facing - std::f32::consts::FRAC_PI_2);
        Some(facing)
    }

    /// The server creature's part in a client creature's facing (RotateCreatureToOrientation's
    /// hostile facing; playsim.rs fills it from tsl-sim).
    pub fn client_facing_view(&mut self, instance: usize, view: crate::client_anim::FacingView) {
        if let Some(c) = self.instances.get_mut(instance).and_then(|i| i.client.as_mut()) {
            c.facing_view = view;
        }
    }

    /// Plays a driven creature's animation: the speed for the
    /// animation's length, then SetAnimation. A creature without a client set plays
    /// the plain names.
    pub fn set_motion(&mut self, instance: usize, motion: &crate::motion::Animation) {
        let driven = self.with_client(instance, |c, base, t| {
            let id = c.anim.injured_variant(motion.id);
            let length = base.length_ms(id) / 1000.0;
            c.anim.speed = motion.rate_for(length);
            c.anim.set_animation(id, false, base, t);
        });
        if driven.is_some() || !self.set_animation(instance, Self::plain_names(motion.id)) {
            return;
        }
        let Some(inst) = self.instances.get_mut(instance) else { return };
        let length = inst.animations.first().and_then(|n| anim::find_animation(&inst.chain, n)).map_or(1.0, |a| a.length);
        inst.rate = motion.rate_for(length);
        self.sync_heads(instance);
    }

    /// The speed the instance's animations play at (1 is as authored).
    pub fn set_animation_rate(&mut self, instance: usize, rate: f32) {
        if let Some(inst) = self.instances.get_mut(instance) {
            inst.rate = rate;
        }
    }

    /// Plays the first of `names` the instance's model has once, from now, then loops the
    /// first of `then` it has. Returns the one-shot animation's length and the time of its
    /// first event named one of `events` (None without the animation).
    pub fn play_once(&mut self, instance: usize, names: &[&str], then: &[&str], events: &[&str]) -> Option<(f32, Option<f32>)> {
        let time = self.time;
        let inst = self.instances.get_mut(instance)?;
        let animation = names.iter().find_map(|n| anim::find_animation(&inst.chain, n))?;
        let event = animation.events.iter().find(|e| events.iter().any(|n| e.name.eq_ignore_ascii_case(n))).map(|e| e.time);
        let found = (animation.length, event);
        let anim_name = animation.name.clone();
        if let Some(entries) = capture_retained_hood_from_anim(inst, &anim_name) {
            self.retained_hoods.insert(instance, (Rc::as_ptr(&inst.model) as usize, entries));
        }
        inst.animations = vec![anim_name];
        inst.then = then.iter().find_map(|n| anim::find_animation(&inst.chain, n)).map(|a| a.name.clone());
        inst.started = time;
        inst.clock = 0.0;
        inst.rate = 1.0;
        inst.weight = 0.0;
        inst.transition = animation.transition;
        inst.once = true;
        self.sync_heads(instance);
        Some(found)
    }

    /// Silently snaps a door instance directly to its steady-state animation (`"closed"`, `"opened1"`,
    /// or `"opened2"`) with full blend weight and no opening/closing swing transition — used when
    /// re-entering a previously visited module whose restored simulation doors are already open.
    pub fn snap_door_animation(&mut self, instance: usize, open_state: u8) {
        if open_state == 3 {
            let _ = self.hide_object(instance);
            return;
        }
        let candidates: &[&str] = match open_state {
            1 => &["opened1"],
            2 => &["opened2", "opened1"],
            _ => &["closed"],
        };
        let time = self.time;
        let Some(inst) = self.instances.get_mut(instance) else { return };
        if let Some(animation) = candidates.iter().find_map(|n| anim::find_animation(&inst.chain, n)) {
            inst.animations = vec![animation.name.clone()];
        } else {
            inst.animations.clear();
        }
        inst.then = None;
        inst.started = time;
        inst.clock = 0.0;
        inst.rate = 1.0;
        inst.weight = 1.0;
        inst.transition = 0.0;
        inst.once = false;
    }

    /// The head instance on `body`'s headhook, if it has one.
    pub fn head_of(&self, body: usize) -> Option<usize> {
        let model = &self.instances.get(body)?.model;
        self.instances.iter().position(|i| i.attach.is_some_and(|(b, n)| b == body && model.nodes.get(n).is_some_and(|nd| nd.name.eq_ignore_ascii_case("headhook"))))
    }

    /// Triggers the foreground Mandalorian turbolaser hull impact & klaxon lighting pulse on
    /// `154har` Command Ship Bridge arrival (no-op on all other modules).
    pub fn trigger_malachor_arrival_blast(&mut self) {
        if let Some(battle) = self.malachor_battle.as_mut() {
            battle.trigger_arrival_blast(self.time);
        }
    }

    /// Triggers a live mid-battle shield-impact bow blast & bridge lighting flash on `154har`.
    pub fn trigger_malachor_shield_hit(&mut self) {
        if let Some(battle) = self.malachor_battle.as_mut() {
            battle.trigger_shield_hit_flash(self.time);
        }
    }

    /// Toggles visibility of Revan's projected red-dashed flanking arrow and purple off-map
    /// actual vector on the `154har` Malachor V holotable (and freezes holo spin while shown).
    pub fn set_malachor_revan_vectors_visible(&mut self, visible: bool) {
        if let Some(battle) = self.malachor_battle.as_mut() {
            battle.set_revan_vectors_visible(visible);
            for &idx in battle.revan_vector_instances() {
                if let Some(inst) = self.instances.get_mut(idx) {
                    inst.sight.visible = true;
                    inst.hidden = !visible;
                }
            }
        }
    }

    /// Switches `154har` into the silent lights-off Dark-Deck Exile Force-Severance scene.
    pub fn enter_malachor_severance_dark_deck(&mut self) {
        crate::malachor_bridge::enter_malachor_severance_dark_deck(self);
    }

    /// Hides any wielded hand weapons (`ObjectKind::Item`) attached to `body` (leaving head and
    /// headgear intact) so bare-handed poses like head-clutching horror never clip a weapon.
    pub fn hide_creature_weapons(&mut self, body: usize) {
        for inst in self
            .instances
            .iter_mut()
            .filter(|i| i.placed.kind == ObjectKind::Item && i.attach.is_some_and(|(b, _)| b == body))
        {
            inst.hidden = true;
        }
    }

    /// Poses every instance at `time` (seconds).
    pub fn update(&mut self, time: f32) {
        // A step back in time (a warm-up from before the scene's time) moves the clocks as
        // the scene's time does.
        let dt = time - self.time;
        self.time = time;
        self.weather_frame(dt);
        self.vfx_frame(dt);
        self.combat_fx_frame(dt);
        if let Some(battle) = self.malachor_battle.as_mut() {
            battle.update(
                &mut self.instances,
                &mut self.emitters,
                &mut self.lights,
                &mut self.lighting.dyn_ambient,
                &mut self.dynamic_textures,
                time,
            );
        }
        // Each Gob's frame this update (its position and orientation), for the sight test and
        // attached emitters. Pose roots before attached children (even when a pooled FX instance
        // has a lower index than its parent weapon/creature) and keep `inst.base` synced with
        // Frame N so `emitter_gob` never lags a frame behind `inst.world`.
        let count = self.instances.len();
        let mut order: Vec<usize> = Vec::with_capacity(count);
        let mut placed_order = vec![false; count];
        for _ in 0..5 {
            let mut progressed = false;
            for i in 0..count {
                if placed_order[i] {
                    continue;
                }
                let ready = match self.instances[i].attach {
                    None => true,
                    Some((parent, _)) => parent >= count || parent == i || placed_order[parent],
                };
                if ready {
                    placed_order[i] = true;
                    order.push(i);
                    progressed = true;
                }
            }
            if order.len() == count || !progressed {
                break;
            }
        }
        for (i, done) in placed_order.into_iter().enumerate() {
            if !done {
                order.push(i);
            }
        }
        let mut gob_frames = vec![Mat4::IDENTITY; count];
        if self.static_base_cache.len() != count {
            self.static_base_cache.resize(count, None);
        }
        for i in order {
            let base = match self.instances[i].attach {
                // CAurBehaviorAttachNoOrientation: the node's position only; the Gob keeps its
                // own orientation (the base's rotation: SpawnHitVisuals turns its sparks).
                Some((parent, node)) if self.instances[i].attach_mode == 3 => {
                    let (_, own, _) = self.instances[i].base.to_scale_rotation_translation();
                    let parent_pos = self
                        .instances
                        .get(parent)
                        .and_then(|p| p.world.get(node))
                        .map(|m| m.w_axis.xyz())
                        .unwrap_or_else(|| self.instances[i].base.w_axis.xyz());
                    Mat4::from_rotation_translation(if own.is_finite() { own } else { Quat::IDENTITY }, parent_pos)
                }
                Some((parent, node)) if self.instances[i].scale != 1.0 => self
                    .instances
                    .get(parent)
                    .and_then(|p| p.world.get(node))
                    .map(|m| *m * Mat4::from_scale(Vec3::splat(self.instances[i].scale)))
                    .unwrap_or(self.instances[i].base),
                Some((parent, node)) => self
                    .instances
                    .get(parent)
                    .and_then(|p| p.world.get(node))
                    .copied()
                    .unwrap_or(self.instances[i].base),
                None if self.instances[i].out_of_place => Mat4::IDENTITY,
                None => self.instances[i].base,
            };
            gob_frames[i] = base;
            if self.instances[i].attach.is_some() {
                self.instances[i].base = base;
            }
            let viseme = self.visemes.get(&i).copied();
            let sights = self.head_turn_sights(i);
            let inst = &mut self.instances[i];
            inst.clock += dt * inst.rate;
            // Fast path for static unanimated rooms/props: skip cloning `rest`/`skin_local` and
            // recomputing `pose.world()` every frame when no animation, overlay, head turn,
            // recoil, viseme, hood, or pin is active. Keyed by `(model_ptr, base)` so replacing
            // an instance's model in place automatically invalidates the cache.
            let model_ptr = Rc::as_ptr(&inst.model) as usize;
            let is_pure_static = inst.pose.is_some()
                && inst.animations.is_empty()
                && inst.overlay.is_none()
                && inst.then.is_none()
                && inst.weight >= 1.0
                && inst.pins.is_empty()
                && inst.hit_recoil.is_none()
                && sights.is_empty()
                && viseme.is_none()
                && !self.retained_hoods.contains_key(&i)
                && inst.model_space.len() == inst.model.nodes.len()
                && inst.world.len() == inst.model.nodes.len();
            if is_pure_static {
                if self.static_base_cache[i] == Some((model_ptr, base)) {
                    continue;
                }
                if self.static_base_cache[i].is_some_and(|(ptr, _)| ptr == model_ptr) {
                    for (w, m) in inst.world.iter_mut().zip(&inst.model_space) {
                        *w = base * *m;
                    }
                    self.static_base_cache[i] = Some((model_ptr, base));
                    continue;
                }
            }
            self.static_base_cache[i] = None;
            // A one-shot animation that has played through hands over to its successor.
            if inst.then.is_some()
                && let Some((current, _)) = inst.animations.first().and_then(|n| inst.find_anim_scaled(n))
                && inst.clock >= current.length
            {
                let next = inst.then.take();
                inst.transition = next.as_deref().and_then(|n| inst.find_anim_scaled(n)).map_or(0.0, |(a, _)| a.transition);
                inst.weight = 0.0;
                inst.animations = next.into_iter().collect();
                inst.started = time;
                inst.clock = 0.0;
                inst.rate = 1.0;
                inst.once = false;
            }
            // Gob::Animate: the weight rises before the channel is applied, and the channel
            // moves the nodes from where the last frame left them.
            let had_pose = inst.pose.is_some();
            if dt >= 0.0 && inst.weight < 1.0 {
                inst.weight = if had_pose { weight_up(inst.weight, dt, inst.transition) } else { 1.0 };
            }
            let mut pose = inst.pose.take().unwrap_or_else(|| inst.rest.clone());
            for name in &inst.animations {
                if let Some(entries) = capture_retained_hood_from_anim(inst, name) {
                    self.retained_hoods.insert(i, (Rc::as_ptr(&inst.model) as usize, entries));
                }
            }
            if let Some(ov) = inst.overlay.as_ref()
                && let Some(entries) = capture_retained_hood_from_anim(inst, &ov.name)
            {
                self.retained_hoods.insert(i, (Rc::as_ptr(&inst.model) as usize, entries));
            }
            let overlay_is_active_hood = inst.overlay.as_ref().is_some_and(|ov| {
                let ended = ov.flags & 0x400 != 0 || (ov.flags & 1 != 0 && (ov.clock >= ov.length || ov.clock < 0.0));
                !ended && is_hood_toggle_anim(inst, &ov.name)
            });
            let mut target = inst.rest.clone();
            if !overlay_is_active_hood {
                apply_retained_hood(inst, &self.retained_hoods, i, &mut target);
            }
            for name in &inst.animations {
                if let Some((animation, scale)) = inst.find_anim_scaled(name) {
                    target.animate_at(&inst.rest, &inst.model, animation, channel_time(inst.clock, animation.length, inst.once), scale);
                }
            }
            if inst.weight >= 1.0 {
                pose = target;
            } else {
                pose.blend_to(&target, inst.weight);
            }
            // The overlay layer over it: its weight up over its transition, and down (twice as
            // fast, less the rise) once it has played or is told to end, then gone.
            let ov_step = if let Some(ov) = inst.overlay.as_mut() {
                ov.clock += dt * ov.rate;
                let ended = ov.flags & 0x400 != 0 || (ov.flags & 1 != 0 && (ov.clock >= ov.length || ov.clock < 0.0));
                let mut gone = false;
                if dt >= 0.0 {
                    if ended {
                        ov.weight -= if ov.transition > 0.0 { dt * 2.0 / ov.transition } else { 2.0 };
                        if ov.weight <= 0.0 {
                            ov.weight = 0.0;
                            gone = true;
                        }
                    }
                    if !gone && ov.weight < 1.0 {
                        ov.weight = weight_up(ov.weight, dt, ov.transition);
                    }
                }
                Some((gone, ov.clock, ov.flags, ov.weight))
            } else {
                None
            };
            if let Some((gone, ov_clock, ov_flags, ov_weight)) = ov_step {
                if !gone
                    && let Some(ov_name) = inst.overlay.as_ref().map(|o| o.name.as_str())
                    && let Some((animation, scale)) = inst.find_anim_scaled(ov_name)
                {
                    let mut over = pose.clone();
                    over.animate_at(&inst.rest, &inst.model, animation, channel_time(ov_clock, animation.length, ov_flags & 1 != 0), scale);
                    pose.blend_to(&over, ov_weight);
                }
                if gone {
                    inst.overlay = None;
                }
            }
            // The head turn (LookAtAnimation's channel, applied after the Gob's others).
            if !sights.is_empty() {
                self.head_turns.pose(i, &sights, &mut pose, &inst.model, base, dt);
            }
            if let Some((rem, total, yaw_r, pitch_r)) = inst.hit_recoil {
                let next_rem = rem - dt;
                if next_rem > 0.0 {
                    inst.hit_recoil = Some((next_rem, total, yaw_r, pitch_r));
                    let frac = (next_rem / total.max(0.05)).clamp(0.0, 1.0);
                    let w = frac.powf(0.65);
                    for (ni, node) in inst.model.nodes.iter().enumerate() {
                        let lc = node.name.to_ascii_lowercase();
                        let scale = if lc == "headhook" || lc == "head_g" || lc == "head" {
                            0.65
                        } else if lc == "neck_g" || lc == "necklwr_g" || lc == "neck" {
                            0.55
                        } else if lc == "torsoupr_g" {
                            0.35
                        } else {
                            0.0
                        };
                        if scale > 0.0 && ni < pose.local.len() {
                            let dq = Quat::from_rotation_z(yaw_r * w * scale)
                                * Quat::from_rotation_x(pitch_r * w * scale);
                            pose.local[ni].1 = (pose.local[ni].1 * dq).normalize();
                        }
                    }
                } else {
                    inst.hit_recoil = None;
                }
            }
            // The head's lip sync: its "talk" animation (a pose per mouth shape, 16 keys 1/32 s
            // apart) evaluated at the two surrounding viseme keyframes and blended directly so
            // transitions never scrub through unrelated intermediate shapes.
            inst.model_space = match (viseme, inst.find_anim_scaled("talk")) {
                (Some((v0, v1, f)), Some((talk, scale))) if talk.length > 0.0 => {
                    let mut shown = pose.clone();
                    shown.animate_at(&inst.rest, &inst.model, talk, (v0 * talk.length).clamp(0.0, talk.length), scale);
                    if f > 0.001 && (v1 - v0).abs() > 1e-5 {
                        let mut next = pose.clone();
                        next.animate_at(&inst.rest, &inst.model, talk, (v1 * talk.length).clamp(0.0, talk.length), scale);
                        shown.blend_to(&next, f);
                    }
                    inst.skin_local.clone_from(&shown.local);
                    shown.world(&inst.model)
                }
                _ => {
                    inst.skin_local.clone_from(&pose.local);
                    pose.world(&inst.model)
                }
            };
            inst.pose = Some(pose);
            inst.world.resize(inst.model_space.len(), Mat4::IDENTITY);
            for (w, m) in inst.world.iter_mut().zip(&inst.model_space) {
                *w = base * *m;
            }
            if inst.animations.is_empty()
                && inst.overlay.is_none()
                && inst.then.is_none()
                && inst.weight >= 1.0
                && inst.pins.is_empty()
                && inst.hit_recoil.is_none()
                && sights.is_empty()
                && viseme.is_none()
                && !self.retained_hoods.contains_key(&i)
            {
                self.static_base_cache[i] = Some((model_ptr, base));
            }
            // Pinned nodes (a beam's reference nodes) stand on the other instance's node.
            for k in 0..self.instances[i].pins.len() {
                let (node, other, at) = self.instances[i].pins[k];
                if let Some(m) = self.instances.get(other).and_then(|o| o.world.get(at)).copied()
                    && let Some(w) = self.instances[i].world.get_mut(node)
                {
                    *w = m;
                }
            }
            for k in 0..self.instances[i].pin_points.len() {
                let (node, at) = self.instances[i].pin_points[k];
                if let Some(w) = self.instances[i].world.get_mut(node) {
                    *w = Mat4::from_translation(at);
                }
            }
        }
        self.step_sight(dt, &gob_frames);
        self.update_lights(time);
        crate::nar_shaddaa::update_nar_shaddaa(self, time);
        if let Some(shields) = self.restoration_shields.take() {
            crate::restoration_shields::update_restoration_shields(&shields, self, time);
            self.restoration_shields = Some(shields);
        }
        self.refresh_materials();
        let dt = time - self.wind_time;
        if dt > 0.0 {
            self.wind.step(dt.min(0.1), &mut self.rand);
        }
        self.wind_time = time;
        // sways the near cells before it draws them (in the frame's draw).
        if dt > 0.0
            && let Some(camera) = self.camera_at
        {
            for g in &mut self.grass_sway {
                g.frame(camera, &self.wind, dt);
            }
        }
        self.step_particles(time);
        self.step_dangly(time);
        self.step_sabers(time);
    }

    fn step_sight(&mut self, dt: f32, frames: &[Mat4]) {
        let Some(camera) = self.camera_at else { return };
        if dt < 0.0 || !self.instances.iter().any(|i| i.placed.kind == ObjectKind::Room) {
            return;
        }
        let mut hidden: u32 = 0;
        for (i, frame) in frames.iter().enumerate() {
            let inst = &self.instances[i];
            if inst.force_visible {
                self.instances[i].sight.visible = true;
                continue;
            }
            if inst.hidden || inst.attach.is_some() || inst.chunk_of.is_some() || (inst.placed.kind == ObjectKind::Room && inst.gob.node.is_none()) {
                continue;
            }
            let position = frame.w_axis.truncate();
            let radius = inst.gob.sphere.1 * inst.scale;
            let next_timer = (f64::from(inst.sight.timer) + f64::from(dt)) as f32;
            // Fast path on the 14/15 frames where the occlusion timer does not fire: avoids
            // expensive `Mat4::to_scale_rotation_translation` SVD decomposition on every instance!
            if next_timer <= crate::scene_rooms::OCCLUSION_PERIOD {
                let class = crate::gobhits::class_word(&inst.model);
                if class & crate::scene_rooms::CLASS_FLYER != 0 {
                    continue;
                }
                let distance = (camera - position).length();
                let ratio = (f64::from(radius) + f64::from(radius)) / f64::from(distance);
                if f64::from(crate::scene_rooms::OCCLUSION_RATIO) < ratio {
                    self.instances[i].sight.timer = 0.0;
                    self.instances[i].sight.visible = true;
                } else {
                    self.instances[i].sight.timer = next_timer;
                    if !self.instances[i].sight.visible {
                        hidden = hidden.wrapping_add(1);
                    }
                }
                continue;
            }
            let (_, rotation, position) = frame.to_scale_rotation_translation();
            let gob = crate::scene_rooms::SightGob {
                class: Some(crate::gobhits::class_word(&inst.model)),
                position: position.to_array(),
                orientation: [rotation.w, rotation.x, rotation.y, rotation.z],
                centre: (inst.gob.sphere.0 * inst.scale).to_array(),
                radius,
            };
            let mut sight = inst.sight;
            crate::scene_rooms::occlusion_step(true, &mut sight, &gob, camera.to_array(), dt, true, &mut hidden, || false, |s| {
                self.blocked(Vec3::from(s.from), Vec3::from(s.to))
            });
            static SIGHT_DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if sight.visible != inst.sight.visible
                && *SIGHT_DEBUG.get_or_init(|| std::env::var_os("TSL_SIGHT_DEBUG").is_some())
            {
                let distance = (camera - position).length();
                eprintln!(
                    "sight: {} ({}) {} at {:.1} m, radius {:.2}, time {:.2}",
                    inst.model.name,
                    i,
                    if sight.visible { "seen again" } else { "hidden" },
                    distance,
                    gob.radius,
                    self.time
                );
            }
            self.instances[i].sight = sight;
        }
    }

    /// The dangly meshes, one step by the time since the last.
    fn step_dangly(&mut self, time: f32) {
        let dt = time - self.dangly_time;
        self.dangly_time = time;
        if dt <= 0.0 {
            return;
        }
        for d in &mut self.dangly {
            let item = &self.items[d.item];
            let world = self.instances[item.instance].world[item.node];
            d.step(world, dt, Some(&self.wind));
        }
    }

    /// A grass item's blades as they sway and how many times they have moved.
    pub fn grass_positions(&self, index: usize) -> Option<(u32, &[Vec3])> {
        self.grass_sway.iter().find(|g| g.item == index).map(|g| (g.version, g.positions.as_slice()))
    }

    /// A dangly item's vertices (in its node's space) and how many times they have moved.
    pub fn dangly_positions(&self, item: &DrawItem) -> Option<(u32, &[Vec3])> {
        item.dangly.map(|d| (self.dangly[d].version, self.dangly[d].positions.as_slice()))
    }

    /// Lights follow their nodes, and the playing animations' colour (76), radius (88) and
    /// multiplier (140) keys go over the node's own (flickering room lights' animloop keys,
    /// placeables' on and off).
    fn update_lights(&mut self, _time: f32) {
        self.refresh_lights();
        self.locate_light_room();
    }

    /// The lights' positions, colours, radii and multipliers from their nodes and the playing
    /// animations.
    pub(crate) fn refresh_lights(&mut self) {
        for light in &mut self.lights {
            let Some(node) = light.node else { continue };
            let inst = &self.instances[light.owner];
            // A model out of the scene lights nothing.
            if inst.hidden {
                light.set(Vec3::ZERO, 0.0, 0.0);
                continue;
            }
            let world_pos = inst.world[node].w_axis.xyz();
            if inst.animations.is_empty() && light.position == world_pos && light.plain == light.base.0 && light.radius == light.base.1 && light.colour == light.base.0 * light.base.2 {
                continue;
            }
            light.position = world_pos;
            let (mut colour, mut radius, mut multiplier) = light.base;
            let name = &inst.model.nodes[node].name;
            for anim_name in &inst.animations {
                let Some(animation) = anim::find_animation(&inst.chain, anim_name) else { continue };
                let Some(anim_node) = animation.nodes.iter().find(|n| n.name.eq_ignore_ascii_case(name)) else { continue };
                let t = channel_time(inst.clock, animation.length, inst.once);
                for c in &anim_node.controllers {
                    match c.kind {
                        76 => {
                            if let Some(v) = anim::sample(c, t, 3).filter(|v| v.len() == 3) {
                                colour = Vec3::new(v[0], v[1], v[2]);
                            }
                        }
                        88 => radius = anim::sample(c, t, 1).map_or(radius, |v| v[0]),
                        140 => multiplier = anim::sample(c, t, 1).map_or(multiplier, |v| v[0]),
                        _ => {}
                    }
                }
            }
            light.set(colour, radius, multiplier);
        }
    }

    /// The emitters' settings for this frame (the node's values with the playing animations'
    /// keys over them; a detonate key passed fires Explosion emitters), then one update of
    /// each, by the time since the last.
    fn step_particles(&mut self, time: f32) {
        let dt = time - self.particle_time;
        if dt <= 0.0 {
            self.particle_time = time;
            return;
        }
        let dt = dt.min(0.1);
        self.particle_time = time;
        // Scene::virtual method updates (and draws) the emitters in its qsort's order.
        let eye = self.camera_at.unwrap_or(Vec3::ZERO);
        let mut order: Vec<(usize, particles::SortKey)> = self
            .emitters
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let inst = &self.instances[e.instance];
                let gob = emitter_gob(inst).map(|_| (e.instance, inst.base.w_axis.xyz()));
                (i, particles::SortKey::of(&e.emitter, gob, i))
            })
            .collect();
        particles::msvc_qsort(&mut order, |a, b| particles::sort_compare(&a.1, &b.1, eye.to_array()));
        let step_parity = ((time * 60.0).round() as u64) & 1;
        let has_eye = self.camera_at.is_some();
        for (k, _) in order {
            let e = &mut self.emitters[k];
            let inst = &self.instances[e.instance];
            if inst.hidden {
                continue;
            }
            let name = &inst.model.nodes[e.node].name;
            let raw_local = inst
                .skin_local
                .get(e.node)
                .or_else(|| inst.rest.local.get(e.node))
                .map_or(Quat::IDENTITY, |&(_, q)| q);
            // Entry #93 / #112: when `plc_plstccrt` has its `pr_env_plasteel_cyl.glb` override
            // active, remap vanilla buried top-cap `spark44` (-0.006, +0.004, +0.815) -> upper -Y
            // door header (0.00, -0.345, 0.66) and off-center `spark43` (+0.195, -0.278, +0.609)
            // -> front -Y sliding door latch seam (0.00, -0.345, 0.42) oriented outward along -Y.
            let (emitter_world, local) = if self.plc_plstccrt_glb_active
                && inst.placed.kind == ObjectKind::Placeable
                && inst.model.name.eq_ignore_ascii_case("plc_plstccrt")
            {
                if name.eq_ignore_ascii_case("spark44") {
                    let mut w = inst.world[e.node];
                    let p = inst.base.transform_point3(Vec3::new(0.00, -0.345, 0.66));
                    w.w_axis = glam::Vec4::new(p.x, p.y, p.z, 1.0);
                    (w, raw_local)
                } else if name.eq_ignore_ascii_case("spark43") {
                    let outward_neg_y = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
                    let w = inst.base * Mat4::from_rotation_translation(outward_neg_y, Vec3::new(0.00, -0.345, 0.42));
                    (w, outward_neg_y)
                } else {
                    (inst.world[e.node], raw_local)
                }
            } else {
                (inst.world[e.node], raw_local)
            };
            let e_pos = emitter_world.w_axis.xyz();
            // For distant off-camera emitters (> 30 m from camera) during real-time stepping
            // (dt < 0.04 s), step at 30 Hz staggered across even/odd frames with 2*dt so simulation
            // rate stays identical while halving CPU cost on far/unseen room emitters.
            let step_dt = if has_eye && dt < 0.04 && e_pos.distance_squared(eye) > 30.0 * 30.0 {
                if ((k as u64) & 1) != step_parity {
                    continue;
                }
                (dt * 2.0).min(0.1)
            } else {
                dt
            };
            e.emitter.values = e.emitter.base.clone();
            for anim_name in &inst.animations {
                let Some((animation, _)) = inst.find_anim_scaled(anim_name) else { continue };
                let Some(anim_node) = animation.nodes.iter().find(|n| n.name.eq_ignore_ascii_case(name)) else { continue };
                // A channel played once holds its end (Gob::PlayAnimation flag 1), its keys too.
                let t = channel_time(inst.clock, animation.length, inst.once);
                for c in &anim_node.controllers {
                    if c.kind == particles::key::DETONATE {
                        let crossed = |from: f32, to: f32| c.times.iter().any(|&k| k > from && k <= to);
                        e.emitter.detonate |= match e.anim_time {
                            Some(last) if last <= t => crossed(last, t),
                            Some(last) => crossed(last, f32::MAX) || crossed(f32::MIN, t),
                            None => c.times.iter().any(|&k| k <= t),
                        };
                    } else if !matches!(c.kind, 8 | 20 | 36)
                        && let Some(v) = anim::sample(c, t, c.width())
                    {
                        e.emitter.values.set(c.kind, &v);
                    }
                }
                e.anim_time = Some(t);
            }
            if let Some((room_name, tint)) = self.room_emitter_tint.as_ref()
                && inst.model.name.eq_ignore_ascii_case(room_name)
            {
                e.emitter.values.set(particles::key::COLOR_START, tint);
                e.emitter.values.set(particles::key::COLOR_MID, &[tint[0] * 0.85, tint[1] * 0.72, tint[2] * 0.96]);
                e.emitter.values.set(particles::key::COLOR_END, &[tint[0] * 0.55, tint[1] * 0.35, tint[2] * 0.75]);
            }
            let target = e.target.map(|t| {
                let (_, q, p) = inst.world[t].to_scale_rotation_translation();
                (p, q.normalize())
            });
            // PartEmitter::CalculateRadius as the controllers' dispatch runs it (the visibility
            // pass's bounds; redemption doesn't cull emitters by them yet).
            let huge = emitter_gob(inst).is_some() && crate::gobhits::class_word(&inst.model) & 1 != 0;
            let gust = e.emitter.def.flags & particles::flag::AFFECTED_BY_WIND != 0;
            let chunk_radius = e.emitter.def.chunk.as_ref().and_then(|_| self.instances.iter().find(|i| i.chunk_of == Some(k)).map(|i| i.model.radius));
            let chunks: Vec<Option<([f32; 3], f32)>> = chunk_radius.map_or(Vec::new(), |r| e.emitter.particles.iter().map(|p| Some((p.pos.to_array(), r))).collect());
            e.emitter.calculate_radius(huge, e_pos.to_array(), target.map(|t| t.0.to_array()), gust.then(|| self.wind.global.to_array()), &chunks);
            let use_grid = self.occluder_grid.matches(&self.occluders);
            let fast_surroundings = FastSurroundings { wind: &self.wind, grid: &self.occluder_grid, camera: eye.to_array() };
            let fallback_surroundings = particles::Surroundings { wind: &self.wind, rooms: &self.occluders, camera: eye.to_array() };
            let wind_scene: &dyn particles::MoveScene = if use_grid { &fast_surroundings } else { &fallback_surroundings };
            let at = Placement { world: emitter_world, gob: emitter_gob(inst), scale: inst.scale, target, local: local.normalize(), wind: Some(wind_scene), fade: None };
            e.emitter.step(&at, step_dt, &mut self.rand);
            // A detonation's blast_radius: AddPointSourceWind on the scene's WindManager.
            for b in std::mem::take(&mut e.emitter.blasts) {
                self.wind.add_point_source(b.pos, b.radius, b.life, b.strength);
            }
        }
    }

    /// The particles' quads for a frame in the engine's draw order (per object
    /// by render order, Lighten emitters after the rest, back to front), into `vertices`.
    pub fn particle_batches(&self, camera: Vec3, forward: Vec3, vertices: &mut Vec<ParticleVertex>) -> Vec<ParticleBatch> {
        let view = View::new(camera, forward);
        let mut keyed: Vec<(usize, particles::SortKey)> = self
            .emitters
            .iter()
            .enumerate()
            .filter(|(_, e)| !self.instances[e.instance].hidden && !self.node_culled(e.instance, Some(e.node)))
            .map(|(i, e)| {
                let inst = &self.instances[e.instance];
                let gob = emitter_gob(inst).map(|_| (e.instance, inst.base.w_axis.xyz()));
                (i, particles::SortKey::of(&e.emitter, gob, i))
            })
            .collect();
        // Scene::virtual method's qsort with (not a total order: the CRT's algorithm
        // decides).
        let eye = camera.to_array();
        particles::msvc_qsort(&mut keyed, |a, b| particles::sort_compare(&a.1, &b.1, eye));
        let mut batches = Vec::new();
        for (i, _) in keyed {
            let p_scale = self.instances[self.emitters[i].instance].scale;
            for pass in self.emitters[i].emitter.particle_passes(&view, p_scale) {
                let first = vertices.len();
                vertices.extend(pass.vertices);
                let count = vertices.len() - first;
                if count > 0 {
                    batches.push(ParticleBatch { emitter: i, first: first as u32, count: count as u32, additive: pass.additive });
                }
            }
        }
        batches
    }

    /// The transform for an item's vertices: node to world, or model to world for skins
    /// (whose vertices `skinned` puts in model space).
    pub fn item_transform(&self, item: &DrawItem) -> Mat4 {
        if item.grass.is_some() {
            return Mat4::IDENTITY;
        }
        let inst = &self.instances[item.instance];
        // A room's static parts were flattened into the world once: only Gob
        // parts animate.
        if !item.is_object && inst.placed.kind == ObjectKind::Room && item.skin.is_none() {
            return inst.base * inst.rest_model[item.node];
        }
        if item.skin.is_some() {
            match inst.attach {
                Some((parent, node)) => self.instances[parent].world[node],
                // Off its place: the
                // Gob at the origin, as `update` poses the nodes; the skin's model-space pose already carries it.
                None if inst.out_of_place => Mat4::IDENTITY,
                None => inst.base,
            }
        } else {
            inst.world[item.node]
        }
    }

    /// A skinned item's vertices in model space for the current pose.
    pub fn skinned(&self, item: &DrawItem) -> Option<Skinned> {
        let skin = item.skin.as_ref()?;
        Some(self.skin_vertices(item.instance, skin))
    }

    /// A draw item's bumped-out shell for the current pose:
    /// - Skinned parts: each vertex skinned as the
    /// body's, then moved by `bump` (`env[12].x`) along the weighted sum of its bones' normals
    /// (not normalized, matching the original vertex program).
    /// - Rigid-body Gob parts (`PartTriMesh` with shell material, e.g., all droids such as
    /// `c_mk2_drd`, `p_t3m4`, `p_hk47`, `g_assassindrd01`): each mesh vertex moved by `bump` along
    /// its mesh normal so shields (`VFX 2045`/`2040`), flames (`VFX 2062`), and stealth shells
    /// (`8002`) render on droids too.
    pub fn shell_positions(&self, item: &DrawItem, bump: f32) -> Option<Vec<[f32; 3]>> {
        if let Some(skin) = item.skin.as_ref() {
            let (positions, _) = self.skin_vertices(item.instance, skin);
            return self.shell_positions_from_skinned(item, &positions, bump);
        }
        if !item.is_object || item.grass.is_some() {
            return None;
        }
        let geom = &item.geometry;
        let out = geom
            .positions
            .iter()
            .zip(&geom.normals)
            .map(|(p, n)| (Vec3::from(*p) + Vec3::from(*n) * bump).to_array())
            .collect();
        Some(out)
    }

    /// Skinned bumped-out shell reusing already-computed skinned vertex positions for this frame
    /// (avoids running `skin_vertices` twice per shelled creature).
    pub fn shell_positions_from_skinned(&self, item: &DrawItem, positions: &[[f32; 3]], bump: f32) -> Option<Vec<[f32; 3]>> {
        let skin = item.skin.as_ref()?;
        let inst = &self.instances[item.instance];
        let inverse = |m: &Mat4| if m.determinant().abs() > 1e-12 { m.inverse() } else { Mat4::IDENTITY };
        let mut bone_matrix: Vec<Option<Mat4>> = vec![None; inst.model_space.len()];
        for &b in skin.bones.iter().flatten() {
            if let Some(slot @ None) = bone_matrix.get_mut(b as usize) {
                *slot = Some(inst.model_space[b as usize] * inverse(&inst.rest_model[b as usize]));
            }
        }
        let mut out = Vec::with_capacity(positions.len());
        for (v, &p) in positions.iter().enumerate() {
            let mut n = Vec3::ZERO;
            let mut total = 0.0;
            for k in 0..4 {
                let w = skin.weights[v][k];
                if w <= 0.0 {
                    continue;
                }
                let m = bone_matrix.get(skin.bones[v][k] as usize).copied().flatten().unwrap_or(Mat4::IDENTITY);
                n += m.transform_vector3(skin.rest_normals[v]) * w;
                total += w;
            }
            if total <= 0.0 {
                n = skin.rest_normals[v];
            }
            out.push((Vec3::from(p) + n * bump).to_array());
        }
        Some(out)
    }

    /// A skin's positions in model space for the current pose.
    pub fn skin_positions(&self, instance: usize, skin: &SkinBinding) -> Vec<Vec3> {
        self.skin_vertices(instance, skin).0.into_iter().map(Vec3::from).collect()
    }

    /// A skin's positions and normals in model space for the current pose.
    fn skin_vertices(&self, instance: usize, skin: &SkinBinding) -> Skinned {
        self.skin_vertices_with(instance, skin, use_game_skinning())
    }

    /// `skinned` by the game's skinning (`exe`) or by the matrix blend it replaced.
    pub fn skinned_with(&self, item: &DrawItem, exe: bool) -> Option<Skinned> {
        let skin = item.skin.as_ref()?;
        Some(self.skin_vertices_with(item.instance, skin, exe))
    }

    fn skin_vertices_with(&self, instance: usize, skin: &SkinBinding, use_exe: bool) -> Skinned {
        let inst = &self.instances[instance];
        skin_vertices_raw(
            &inst.model,
            &inst.skin_local,
            &inst.rest.local,
            &inst.model_space,
            &inst.rest_model,
            inst.severed_limb.as_ref(),
            skin,
            use_exe,
        )
    }

    /// Precomputes the frame's light candidates and static-part light set once per rendered frame.
    pub fn frame_lights(&self) -> FrameLights<'_> {
        let candidates = self.light_candidates();
        let static_lights = if use_static_lights() && self.shadow_focus.is_some() {
            self.static_part_lights_from(&candidates, crate::gob_lights::STATIC_FAR).into_iter().map(|l| (l, l.plain)).collect()
        } else {
            Vec::new()
        };
        FrameLights {
            candidates,
            static_lights,
            gob_cache: std::cell::RefCell::new(vec![None; self.instances.len()]),
            illum_scratch: std::cell::RefCell::new(Vec::with_capacity(32)),
        }
    }

    /// Zero-allocation version of [`Self::lights_for_cached`] writing directly into a stack array
    /// for `Gpu::render`'s hot `draw_uniform` loop.
    pub fn fill_lights_for_cached<'a>(
        &'a self,
        frame: &FrameLights<'a>,
        item: &DrawItem,
        centre: Vec3,
        radius: f32,
        out: &mut [Option<(&'a Light, Vec3)>; MAX_LIGHTS],
    ) -> usize {
        if item.grass.is_some() {
            return 0;
        }
        let inst = &self.instances[item.instance];
        if item.is_object {
            if inst.chunk_of.is_none() {
                if let Some((cached_arr, cached_n)) =
                    frame.gob_cache.borrow().get(item.instance).copied().flatten()
                {
                    let n = (cached_n as usize).min(MAX_LIGHTS);
                    out[..n].copy_from_slice(&cached_arr[..n]);
                    return n;
                }
                let (at, rad) = self.gob_place(item.instance);
                let fades = self.light_fades.get(&item.instance);
                let mut scratch = frame.illum_scratch.borrow_mut();
                crate::gob_lights::illumination_into(&frame.candidates, at, rad, &mut scratch);
                let mut arr: [Option<(&'a Light, Vec3)>; MAX_LIGHTS] = [None; MAX_LIGHTS];
                let limit = crate::gob_lights::VP_LIGHTS.min(MAX_LIGHTS);
                let mut n = 0usize;
                for &(_, idx, _) in scratch.iter().take(limit) {
                    let l = &self.lights[idx];
                    let fade = fades
                        .and_then(|f| f.iter().find(|&&(i, _)| i == idx))
                        .map_or(1.0, |&(_, f)| f);
                    arr[n] = Some((l, l.plain * fade));
                    n += 1;
                }
                drop(scratch);
                out[..n].copy_from_slice(&arr[..n]);
                let mut cache = frame.gob_cache.borrow_mut();
                if item.instance < cache.len() {
                    cache[item.instance] = Some((arr, n as u8));
                }
                return n;
            }
            let fades = self.light_fades.get(&item.instance);
            let mut scratch = frame.illum_scratch.borrow_mut();
            crate::gob_lights::illumination_into(&frame.candidates, centre, radius, &mut scratch);
            let limit = crate::gob_lights::VP_LIGHTS.min(MAX_LIGHTS);
            let mut n = 0usize;
            for &(_, idx, _) in scratch.iter().take(limit) {
                let l = &self.lights[idx];
                let fade = fades
                    .and_then(|f| f.iter().find(|&&(i, _)| i == idx))
                    .map_or(1.0, |&(_, f)| f);
                out[n] = Some((l, l.plain * fade));
                n += 1;
            }
            return n;
        }
        if use_static_lights() && self.shadow_focus.is_some() {
            let n = frame.static_lights.len().min(MAX_LIGHTS);
            for (dst, &src) in out.iter_mut().zip(frame.static_lights.iter().take(n)) {
                *dst = Some(src);
            }
            return n;
        }
        let mut best: [(f32, Option<&'a Light>); MAX_LIGHTS] = [(f32::INFINITY, None); MAX_LIGHTS];
        let mut n = 0usize;
        for l in &self.lights {
            if l.dyn_type != crate::gob_lights::STATIC_DYNAMIC_TYPE || !l.lights_objects {
                continue;
            }
            if (l.position.x - centre.x).abs() - l.radius >= radius * 2.0
                || (l.position.y - centre.y).abs() - l.radius >= radius * 2.0
            {
                continue;
            }
            let score = (l.position - centre).length() / l.radius.max(1e-3);
            if n < MAX_LIGHTS {
                best[n] = (score, Some(l));
                n += 1;
            } else {
                let mut worst_i = 0usize;
                for j in 1..MAX_LIGHTS {
                    if best[j].0 > best[worst_i].0 {
                        worst_i = j;
                    }
                }
                if score < best[worst_i].0 {
                    best[worst_i] = (score, Some(l));
                }
            }
        }
        best[..n].sort_by(|a, b| a.0.total_cmp(&b.0));
        for (k, &(_, l)) in best[..n].iter().enumerate() {
            if let Some(l) = l {
                out[k] = Some((l, l.plain));
            }
        }
        n
    }

    /// [`lights_for`] reusing a frame's precomputed [`FrameLights`] (candidates + static set +
    /// per-instance Gob illumination cache).
    pub fn lights_for_cached<'a>(&'a self, frame: &FrameLights<'a>, item: &DrawItem, centre: Vec3, radius: f32) -> Vec<(&'a Light, Vec3)> {
        let mut out: [Option<(&'a Light, Vec3)>; MAX_LIGHTS] = [None; MAX_LIGHTS];
        let n = self.fill_lights_for_cached(frame, item, centre, radius, &mut out);
        out[..n].iter().filter_map(|&e| e).collect()
    }

    /// The lights for an item at `centre`.
    pub fn lights_for(&self, item: &DrawItem, centre: Vec3, radius: f32) -> Vec<(&Light, Vec3)> {
        if item.grass.is_some() {
            return Vec::new();
        }
        let inst = &self.instances[item.instance];
        // Gob parts: the three lights Scene::virtual method sets up for the Gob at its position
        // with its
        // radius
        // (src/gob_lights.rs).
        if item.is_object {
            let (at, radius) = if inst.chunk_of.is_none() { self.gob_place(item.instance) } else { (centre, radius) };
            let fades = self.light_fades.get(&item.instance);
            return self
                .gob_lights(at, radius)
                .into_iter()
                .take(crate::gob_lights::VP_LIGHTS)
                .map(|(l, _)| {
                    let index = self.lights.iter().position(|x| std::ptr::eq(x, l));
                    let fade = fades.and_then(|f| f.iter().find(|(i, _)| Some(*i) == index)).map_or(1.0, |&(_, f)| f);
                    (l, l.plain * fade)
                })
                .collect();
        }
        // Every static part takes the game's one static set for the frame (src/gob_lights.rs
        // static_part_lights: the dynamic-type-1 lights at the scene's point, the player's
        // section 5). Without a player (no save) the stand-in below. TSL_STATIC_EXE=0
        // forces the stand-in.
        if use_static_lights() && self.shadow_focus.is_some() {
            return self.static_part_lights(crate::gob_lights::STATIC_FAR).into_iter().map(|l| (l, l.plain)).collect();
        }
        let static_part = true;
        let mut lights: Vec<(f32, &Light)> = self
            .lights
            .iter()
            .filter(|l| if static_part { l.dyn_type == crate::gob_lights::STATIC_DYNAMIC_TYPE && l.lights_objects } else { l.lights_objects })
            .filter(|l| {
                // SetupLightsForThisPositionAndRadius: overlap in x and y.
                (l.position.x - centre.x).abs() - l.radius < radius * 2.0 && (l.position.y - centre.y).abs() - l.radius < radius * 2.0
            })
            .map(|l| ((l.position - centre).length() / l.radius.max(1e-3), l))
            .collect();
        lights.sort_by(|a, b| a.0.total_cmp(&b.0));
        lights.into_iter().take(MAX_LIGHTS).map(|(_, l)| (l, l.plain)).collect()
    }
}

/// The object an emitter belongs to (the Gob whose position orders and carries it): none
/// for a room without animations (static parts), else the instance at its placement.
fn emitter_gob(inst: &Instance) -> Option<(Vec3, Quat)> {
    if inst.placed.kind == ObjectKind::Room && inst.animations.is_empty() {
        return None;
    }
    let (_, rotation, translation) = inst.base.to_scale_rotation_translation();
    Some((translation, rotation))
}

#[derive(Clone, Copy)]
struct OccluderTri {
    v: [Vec3; 3],
    normal: Vec3,
    dist: f32,
    min: Vec3,
    max: Vec3,
}

/// 2D XY spatial hash grid accelerating `particles::MoveScene::trace` over room walkmeshes
/// from O(N_triangles) per particle step down to O(local cell triangles).
#[derive(Default)]
struct OccluderGrid {
    source_rooms: usize,
    source_tris: usize,
    min: Vec3,
    max: Vec3,
    inv_cell: f32,
    nx: usize,
    ny: usize,
    tris: Vec<OccluderTri>,
    cell_starts: Vec<u32>,
    cell_tris: Vec<u32>,
}

impl OccluderGrid {
    fn build(rooms: &[crate::flares::Occluder]) -> Self {
        let source_rooms = rooms.len();
        let source_tris: usize = rooms.iter().map(|r| r.triangles.len()).sum();
        if source_tris == 0 {
            return Self { source_rooms, source_tris: 0, ..Default::default() };
        }
        let mut tris = Vec::with_capacity(source_tris);
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for room in rooms {
            for &t in &room.triangles {
                let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                if normal == Vec3::ZERO {
                    continue;
                }
                let tmin = t[0].min(t[1]).min(t[2]);
                let tmax = t[0].max(t[1]).max(t[2]);
                min = min.min(tmin);
                max = max.max(tmax);
                tris.push(OccluderTri { v: t, normal, dist: -normal.dot(t[0]), min: tmin, max: tmax });
            }
        }
        if tris.is_empty() {
            return Self { source_rooms, source_tris, ..Default::default() };
        }
        let span_x = (max.x - min.x).max(0.01);
        let span_y = (max.y - min.y).max(0.01);
        let cell_size = (span_x.max(span_y) / 128.0).max(4.0);
        let inv_cell = 1.0 / cell_size;
        let nx = ((span_x * inv_cell).floor() as usize + 1).clamp(1, 129);
        let ny = ((span_y * inv_cell).floor() as usize + 1).clamp(1, 129);
        let num_cells = nx * ny;
        let mut counts = vec![0u32; num_cells];
        let clamp_cx = |x: f32| (((x - min.x) * inv_cell).floor() as isize).clamp(0, (nx - 1) as isize) as usize;
        let clamp_cy = |y: f32| (((y - min.y) * inv_cell).floor() as isize).clamp(0, (ny - 1) as isize) as usize;
        for tri in &tris {
            let (cx0, cx1) = (clamp_cx(tri.min.x), clamp_cx(tri.max.x));
            let (cy0, cy1) = (clamp_cy(tri.min.y), clamp_cy(tri.max.y));
            for cy in cy0..=cy1 {
                let row = cy * nx;
                for cx in cx0..=cx1 {
                    counts[row + cx] += 1;
                }
            }
        }
        let mut cell_starts = Vec::with_capacity(num_cells + 1);
        let mut total = 0u32;
        for &c in &counts {
            cell_starts.push(total);
            total += c;
        }
        cell_starts.push(total);
        let mut cell_tris = vec![0u32; total as usize];
        let mut cursors = cell_starts[..num_cells].to_vec();
        for (ti, tri) in tris.iter().enumerate() {
            let (cx0, cx1) = (clamp_cx(tri.min.x), clamp_cx(tri.max.x));
            let (cy0, cy1) = (clamp_cy(tri.min.y), clamp_cy(tri.max.y));
            for cy in cy0..=cy1 {
                let row = cy * nx;
                for cx in cx0..=cx1 {
                    let cell = row + cx;
                    let slot = cursors[cell] as usize;
                    cell_tris[slot] = ti as u32;
                    cursors[cell] += 1;
                }
            }
        }
        Self { source_rooms, source_tris, min, max, inv_cell, nx, ny, tris, cell_starts, cell_tris }
    }

    #[inline]
    fn matches(&self, rooms: &[crate::flares::Occluder]) -> bool {
        self.source_rooms == rooms.len()
            && self.source_tris == rooms.iter().map(|r| r.triangles.len()).sum::<usize>()
    }

    fn trace(&self, from: [f32; 3], to: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
        if self.tris.is_empty() {
            return None;
        }
        let (a, b) = (Vec3::from(from), Vec3::from(to));
        let (lo, hi) = (a.min(b), a.max(b));
        if self.max.cmplt(lo).any() || self.min.cmpgt(hi).any() {
            return None;
        }
        let cx0 = (((lo.x - self.min.x) * self.inv_cell).floor() as isize).clamp(0, (self.nx - 1) as isize) as usize;
        let cx1 = (((hi.x - self.min.x) * self.inv_cell).floor() as isize).clamp(0, (self.nx - 1) as isize) as usize;
        let cy0 = (((lo.y - self.min.y) * self.inv_cell).floor() as isize).clamp(0, (self.ny - 1) as isize) as usize;
        let cy1 = (((hi.y - self.min.y) * self.inv_cell).floor() as isize).clamp(0, (self.ny - 1) as isize) as usize;
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        for cy in cy0..=cy1 {
            let row = cy * self.nx;
            for cx in cx0..=cx1 {
                let cell = row + cx;
                let start = self.cell_starts[cell] as usize;
                let end = self.cell_starts[cell + 1] as usize;
                for &ti in &self.cell_tris[start..end] {
                    let tri = &self.tris[ti as usize];
                    if tri.max.cmplt(lo).any() || tri.min.cmpgt(hi).any() {
                        continue;
                    }
                    if let Some(p) = crate::gobhits::cross_face(tri.v, tri.normal, tri.dist, a, b) {
                        let d = p.distance_squared(a);
                        if best.is_none_or(|(bd, _, _)| d < bd) {
                            best = Some((d, p, tri.normal));
                        }
                    }
                }
            }
        }
        best.map(|(_, p, n)| (p.to_array(), n.to_array()))
    }
}

struct FastSurroundings<'a> {
    wind: &'a crate::wind::Wind,
    grid: &'a OccluderGrid,
    camera: [f32; 3],
}

impl particles::MoveScene for FastSurroundings<'_> {
    fn wind(&self, at: [f32; 3], dt: f32) -> [f32; 3] {
        self.wind.at_point(at, dt)
    }

    fn trace(&self, from: [f32; 3], to: [f32; 3], _chunk: Option<usize>) -> Option<([f32; 3], [f32; 3])> {
        self.grid.trace(from, to)
    }

    fn camera(&self) -> [f32; 3] {
        self.camera
    }
}

/// The skin's per-vertex bones as model node indices, and its rest pose in model space.
fn skin_binding(
    model: &Model,
    node_index: usize,
    rest_model: &[Mat4],
    geometry: &Geometry,
    mesh: &tsl_formats::mdl::Mesh,
    skin: &tsl_formats::mdl::Skin,
) -> Option<SkinBinding> {
    let n = geometry.positions.len();
    if mesh.vertex_data.bone_weights.len() != n || mesh.vertex_data.bone_indices.len() != n {
        return None;
    }
    // Bone slot -> model node: the bone map gives the slot of each node by its place in the walk from the model's
    // root (src/skin.rs `slot_nodes`), not by its name index.
    let slot_node = crate::skin::slot_nodes(model, node_index, skin);
    let skin_to_model = rest_model[node_index];
    let mut bones = Vec::with_capacity(n);
    let mut weights = Vec::with_capacity(n);
    for v in 0..n {
        let mut b = [node_index as u32; 4];
        let mut w = [0.0; 4];
        for k in 0..4 {
            let slot = mesh.vertex_data.bone_indices[v][k];
            if slot < 0.0 {
                continue;
            }
            if let Some(&node) = slot_node.get(&(slot as i32)) {
                b[k] = node;
                w[k] = mesh.vertex_data.bone_weights[v][k];
            }
        }
        bones.push(b);
        weights.push(w);
    }
    let rest_positions = geometry.positions.iter().map(|p| skin_to_model.transform_point3(Vec3::from(*p))).collect();
    let rest_normals = geometry.normals.iter().map(|p| skin_to_model.transform_vector3(Vec3::from(*p)).normalize_or_zero()).collect();
    let exe = crate::skin::ExeSkin::new(model, node_index, skin, &geometry.positions, &geometry.normals, &bones, &weights);
    Some(SkinBinding { bones, weights, rest_positions, rest_normals, exe })
}

/// Whether skins take the game's own skinning (src/skin.rs); `TSL_SKIN_EXE=0` turns it off.
pub(crate) fn use_game_skinning() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("TSL_SKIN_EXE").map(|v| v != "0").unwrap_or(true))
}

/// Pure `Sync`-safe CPU skinning kernel shared by `Scene::skinned` and `Gpu::render`'s parallel
/// multi-core skinning pass (zero `Rc<Model>` dependency so `std::thread::scope` can skin all
/// visible creatures in parallel across CPU cores).
#[allow(clippy::too_many_arguments)]
pub(crate) fn skin_vertices_raw(
    model: &Model,
    skin_local: &[(Vec3, Quat)],
    rest_local: &[(Vec3, Quat)],
    model_space: &[Mat4],
    rest_model: &[Mat4],
    sev: Option<&SeveredLimb>,
    skin: &SkinBinding,
    use_exe: bool,
) -> Skinned {
    // The game's own skinning, in the skin node's space, then moved to model space by the node's
    // transform. Skip fast skinning when a limb is dismembered so distal arm vertices collapse
    // cleanly into a closed stump. `TSL_SKIN_EXE=0` keeps the matrix blend below for comparing.
    if sev.is_none() && let Some(exe) = skin.exe.as_ref().filter(|_| use_exe) {
        let locals = if skin_local.len() == model.nodes.len() {
            skin_local
        } else {
            rest_local
        };
        if locals.len() == model.nodes.len() {
            let out = exe.skin(model, locals);
            let to_model = model_space[exe.node];
            let positions = out.positions.iter().map(|p| to_model.transform_point3(Vec3::from(*p)).to_array()).collect();
            let normals = out.normals.iter().map(|n| to_model.transform_vector3(Vec3::from(*n)).normalize_or_zero().to_array()).collect();
            return (positions, normals);
        }
    }
    // A bone at rest scale 0 has no inverse; it stays where it is.
    let inverse = |m: &Mat4| if m.determinant().abs() > 1e-12 { m.inverse() } else { Mat4::IDENTITY };
    // Each bone's matrix once, by node index.
    let mut bone_matrix: Vec<Option<Mat4>> = vec![None; model_space.len()];
    for &b in skin.bones.iter().flatten() {
        if let Some(slot @ None) = bone_matrix.get_mut(b as usize) {
            *slot = Some(model_space[b as usize] * inverse(&rest_model[b as usize]));
        }
    }
    let stump_pos = sev.and_then(|s| model_space.get(s.stump_bone)).map(|m| m.w_axis.truncate());
    let mut positions = Vec::with_capacity(skin.rest_positions.len());
    let mut normals = Vec::with_capacity(skin.rest_positions.len());
    for v in 0..skin.rest_positions.len() {
        let (mut p, mut n) = (Vec3::ZERO, Vec3::ZERO);
        let mut total = 0.0;
        let mut distal_w = 0.0f32;
        for k in 0..4 {
            let w = skin.weights[v][k];
            if w <= 0.0 {
                continue;
            }
            let bi = skin.bones[v][k] as usize;
            if let Some(s) = sev && s.distal_bones.contains(&bi) {
                distal_w += w;
            }
            let m = bone_matrix.get(bi).copied().flatten().unwrap_or(Mat4::IDENTITY);
            p += m.transform_point3(skin.rest_positions[v]) * w;
            n += m.transform_vector3(skin.rest_normals[v]) * w;
            total += w;
        }
        if total <= 0.0 {
            p = skin.rest_positions[v];
            n = skin.rest_normals[v];
        } else if (total - 1.0).abs() > 1e-3 {
            p /= total;
        }
        // Collapse severed distal forearm/hand vertices cleanly into a solid closed stump cap!
        if let Some(sp) = stump_pos && distal_w >= 0.30 {
            let collapse_t = ((distal_w - 0.30) / 0.35).clamp(0.0, 1.0);
            let cap_off = (p - sp).clamp_length_max(0.018);
            p = p.lerp(sp + cap_off, collapse_t);
        }
        positions.push(p.to_array());
        normals.push(n.normalize_or_zero().to_array());
    }
    (positions, normals)
}

/// The engine's material choices for a mesh.
/// Clean-room in-memory shader texture filter for Telos Swoop Champion Syla'na (`pr_swp_sp2`):
/// reads her local `twilek_f02` golden-tan/yellow texture in RAM and projects a smooth cobalt/
/// cerulean-blue gradient onto the lower 45% of her `hair` (*lekku*) mesh using its exact 3D
/// rest-pose vertex heights and UVs (preserving dark grey straps and shading; zero retail files
/// redistributed).
fn build_sylana_blue_tipped_lekku_texture(
    base: &LoadedTexture,
    mesh: &tsl_formats::mdl::Mesh,
) -> Option<LoadedTexture> {
    let w = base.texture.width as usize;
    let h = base.texture.height as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let mut rgba = base.texture.rgba(0, 0).ok()?;
    if rgba.len() < w * h * 4 {
        return None;
    }
    let positions = &mesh.vertex_data.positions;
    let uvs = &mesh.vertex_data.uvs[0];
    if positions.is_empty() || uvs.len() < positions.len() {
        return None;
    }

    let mut z_min = f32::INFINITY;
    let mut z_max = f32::NEG_INFINITY;
    for p in positions {
        z_min = z_min.min(p[2]);
        z_max = z_max.max(p[2]);
    }
    let z_span = (z_max - z_min).max(1e-4);
    // Smoothly transition the lower 58% of both lekku (starting right below the grey wrap bands
    // as the head-tails curve over her shoulders) into vibrant cerulean/cobalt-blue tips!
    let z_cutoff = z_min + z_span * 0.58;
    let tip_denom = (z_cutoff - z_min).max(1e-4);
    let v_tip: Vec<f32> = positions
        .iter()
        .map(|p| ((z_cutoff - p[2]) / tip_denom).clamp(0.0, 1.0))
        .collect();

    // Rasterize each lekku triangle's tip weight into a `w x h` UV mask.
    let mut mask = vec![0.0f32; w * h];
    for face in &mesh.faces {
        let [i0, i1, i2] = face.vertices.map(|v| v as usize);
        if i0 >= uvs.len() || i1 >= uvs.len() || i2 >= uvs.len() {
            continue;
        }
        let (t0, t1, t2) = (v_tip[i0], v_tip[i1], v_tip[i2]);
        if t0 <= 0.001 && t1 <= 0.001 && t2 <= 0.001 {
            continue;
        }
        let p0 = [uvs[i0][0].rem_euclid(1.0) * (w as f32), uvs[i0][1].rem_euclid(1.0) * (h as f32)];
        let p1 = [uvs[i1][0].rem_euclid(1.0) * (w as f32), uvs[i1][1].rem_euclid(1.0) * (h as f32)];
        let p2 = [uvs[i2][0].rem_euclid(1.0) * (w as f32), uvs[i2][1].rem_euclid(1.0) * (h as f32)];
        let min_x = p0[0].min(p1[0]).min(p2[0]).floor().clamp(0.0, (w - 1) as f32) as usize;
        let max_x = p0[0].max(p1[0]).max(p2[0]).ceil().clamp(0.0, (w - 1) as f32) as usize;
        let min_y = p0[1].min(p1[1]).min(p2[1]).floor().clamp(0.0, (h - 1) as f32) as usize;
        let max_y = p0[1].max(p1[1]).max(p2[1]).ceil().clamp(0.0, (h - 1) as f32) as usize;
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
        if area.abs() < 1e-5 {
            continue;
        }
        let inv_area = 1.0 / area;
        for py in min_y..=max_y {
            let cy = py as f32 + 0.5;
            for px in min_x..=max_x {
                let cx = px as f32 + 0.5;
                let w0 = ((p1[0] - cx) * (p2[1] - cy) - (p2[0] - cx) * (p1[1] - cy)) * inv_area;
                let w1 = ((p2[0] - cx) * (p0[1] - cy) - (p0[0] - cx) * (p2[1] - cy)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -0.05 && w1 >= -0.05 && w2 >= -0.05 {
                    let tip = (w0.max(0.0) * t0 + w1.max(0.0) * t1 + w2.max(0.0) * t2).clamp(0.0, 1.0);
                    let idx = py * w + px;
                    if tip > mask[idx] {
                        mask[idx] = tip;
                    }
                }
            }
        }
    }

    // Dilate mask by 2 texels so bilinear filtering never bleeds tan pixels across UV seam edges.
    let mut dilated = mask.clone();
    for y in 0..h {
        for x in 0..w {
            let mut best = mask[y * w + x];
            for dy in -2i32..=2 {
                let ny = (y as i32 + dy).clamp(0, (h - 1) as i32) as usize;
                for dx in -2i32..=2 {
                    let nx = (x as i32 + dx).clamp(0, (w - 1) as i32) as usize;
                    let v = mask[ny * w + nx];
                    if v > best {
                        best = v;
                    }
                }
            }
            dilated[y * w + x] = best;
        }
    }

    // Recolor the golden-tan/yellow lekku tips to vivid cobalt/cerulean-blue while leaving dark
    // neutral decorative lekku straps and shading intact!
    for i in 0..(w * h) {
        let m = dilated[i];
        if m <= 0.005 {
            continue;
        }
        let off = i * 4;
        let r = rgba[off] as f32 / 255.0;
        let g = rgba[off + 1] as f32 / 255.0;
        let b = rgba[off + 2] as f32 / 255.0;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        // Preserve charcoal/grey metallic lekku straps (low chroma, darker value).
        if chroma < 0.10 && luma < 0.45 {
            continue;
        }
        let t = (m * m * (3.0 - 2.0 * m)).clamp(0.0, 1.0);
        // Lift luminance over dark vanilla markings so the blue tips read bright & clean, and
        // drop red ahead of blue so golden-tan transitions through crisp teal/cerulean (zero purple)!
        let bl = (luma * 0.65 + 0.28).clamp(0.22, 0.96);
        let br = (bl * 0.08).clamp(0.0, 1.0);
        let bg = (bl * 0.72 + 0.06).clamp(0.0, 1.0);
        let bb = (bl * 1.38 + 0.16).clamp(0.0, 1.0);
        let r_base = if m > 0.05 { r.min(g * 1.32 + 0.08) } else { r };
        let tr = t.powf(0.55);
        let tg = t.powf(0.85);
        let tb = t.powf(0.70);
        rgba[off] = ((r_base * (1.0 - tr) + br * tr) * 255.0).round().clamp(0.0, 255.0) as u8;
        rgba[off + 1] = ((g * (1.0 - tg) + bg * tg) * 255.0).round().clamp(0.0, 255.0) as u8;
        rgba[off + 2] = ((b * (1.0 - tb) + bb * tb) * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    Some(LoadedTexture {
        name: "__pr_sylana_blue_lekku".to_string(),
        has_alpha: base.has_alpha,
        alpha_mean: base.alpha_mean,
        texture: tsl_formats::texture::Texture {
            width: base.texture.width,
            height: base.texture.height,
            format: tsl_formats::texture::PixelFormat::Rgba,
            layers: vec![vec![rgba]],
            cube: false,
            txi: base.texture.txi.clone(),
            alpha_test: base.texture.alpha_test,
        },
        txi: base.txi.clone(),
    })
}

fn material(
    res: &mut Resources,
    _module: &str,
    placed: &Placed,
    node: &tsl_formats::mdl::Node,
    mesh: &tsl_formats::mdl::Mesh,
    default_env_map: Option<&str>,
) -> Option<Material> {
    let mut diffuse_name = texture_name(&mesh.textures[0]).map(str::to_string);
    // A creature's body texture (or a workbench 3D armor preview's texture) replaces the model's
    // own diffuse texture on meshes that have one, and also binds onto creature/placeable meshes
    // authored with the Odyssey `"NULL"` placeholder + UVs (e.g. `n_rodian.mdl`'s body/head/arms,
    // which rely on `appearance.2da`'s `RaceTex` such as `N_Rodian04`).
    let null_with_uvs = mesh.textures[0].trim().eq_ignore_ascii_case("null") && !mesh.vertex_data.uvs[0].is_empty();
    if let Some(texture) = &placed.texture
        && matches!(placed.kind, ObjectKind::Creature | ObjectKind::Placeable)
        && (diffuse_name.is_some() || null_with_uvs)
    {
        diffuse_name = Some(texture.clone());
    }
    let mut diffuse_texture = diffuse_name.as_deref().and_then(|n| res.texture(n));
    // Custom clean-room in-memory styling for Telos Swoop Champion Syla'na (`pr_swp_sp2`, golden-tan/
    // yellow Twi'lek `twilek_f02` with vibrant sapphire/cyan-blue gradient tips on her `hair` lekku!).
    if placed.template.to_ascii_lowercase().contains("pr_swp_sp2")
        && node.name.eq_ignore_ascii_case("hair")
        && diffuse_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("twilek_f02"))
        && let Some(base_tex) = diffuse_texture.clone()
    {
        if let Some(styled) = res.custom_texture("__pr_sylana_blue_lekku", |_| {
            build_sylana_blue_tipped_lekku_texture(&base_tex, mesh)
        }) {
            diffuse_texture = Some(styled);
        }
    }
    let lightmap =
        if mesh.lightmapped { texture_name(&mesh.textures[1]).and_then(|n| res.texture(n)) } else { None };
    let txi = diffuse_texture.as_ref().map(|t| t.txi.clone()).unwrap_or_default();
    // internal field, the texture Material::HasEnvMap tests: InitializeTextures
    // loads "bumpyshinytexture" into it, then "envmaptexture" over it. Without the
    // bumpy-shiny pass (an AMD card) a bumpy-shiny material is drawn environment mapped
    // alpha the part's (501OND's OND_tr04 pillars are solid).
    let envmap_spec = txi.texture("envmaptexture").or(txi.texture("bumpyshinytexture")).map(str::to_string);
    let env_flagged = txi.flag("isenvironmentmapped") == Some(true);
    let envmap = envmap_spec.as_deref().and_then(|n| {
        if n.eq_ignore_ascii_case("default") {
            let fallback = default_env_map.filter(|s| !s.is_empty()).unwrap_or("cm_baremetal");
            res.texture(fallback).or_else(|| res.texture("cm_baremetal"))
        } else {
            res.texture(n)
        }
    }).or_else(|| {
        if env_flagged {
            let fallback = default_env_map.filter(|s| !s.is_empty()).unwrap_or("cm_baremetal");
            res.texture(fallback).or_else(|| res.texture("cm_baremetal"))
        } else {
            None
        }
    });
    // PartTriMesh::Mat takes env[93]'s self-illumination from, (1, 1, 1), for a
    // "decal" material when no selfillumcolor is keyed: decals are drawn full bright, while
    // explicitly coloured additive/decal meshes (e.g., mine `fx_static` bubbles keying c100)
    // keep their authored colour.
    let node_self_illum = anim::static_value(node, 100, 3).map(|v| Vec3::new(v[0], v[1], v[2]));
    let is_mine_bubble = placed.model.to_ascii_lowercase().starts_with("v_mn")
        && diffuse_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("fx_static"));
    let self_illum = if txi.flag("decal") == Some(true) {
        let base = node_self_illum.filter(|c| *c != Vec3::ZERO).unwrap_or(Vec3::ONE);
        if is_mine_bubble && base.x > 0.35 && base.z < 0.35 {
            Vec3::new(1.0, 0.32, 0.72)
        } else {
            base
        }
    } else {
        let base = node_self_illum.unwrap_or(Vec3::ZERO);
        if is_mine_bubble && base.x > 0.35 && base.z < 0.35 {
            Vec3::new(1.0, 0.32, 0.72)
        } else {
            base
        }
    };
    let alpha = anim::static_value(node, 132, 1).map_or(1.0, |v| v[0]);
    let water_alpha = txi.number("wateralpha").unwrap_or(1.0);
    // A mesh whose texture is missing still draws (the engine binds nothing); one with no
    // texture at all draws untextured.
    let uv_scroll = crate::uv_anim::UvScroll::new(mesh.animate_uv, mesh.uv_direction, mesh.uv_jitter);
    let flipbook = diffuse_texture.as_ref().and_then(|t| {
        let frames = t.texture.layers.len();
        (!t.texture.cube && frames > 1).then(|| (t.txi.number("fps").unwrap_or(1.0), frames))
    });
    let env_declared = envmap_spec.is_some() || txi.flag("isenvironmentmapped") == Some(true);
    Some(Material {
        // RenderBumpmapFallback (path 6: a bump map, no lightmap or environment map) draws opaque.
        // Also force Opaque when a TXI declares envmaptexture/bumpyshinytexture/isenvironmentmapped
        // (diffuse alpha is a reflectivity mask, never surface transparency) and no cubemap loaded.
        blending: if (txi.texture("bumpmaptexture").is_some()
            && lightmap.is_none()
            && envmap.is_none()
            && matches!(txi.blending(), tsl_formats::txi::Blending::Normal))
            || (env_declared && envmap.is_none() && matches!(txi.blending(), tsl_formats::txi::Blending::Normal))
        {
            Blend::Opaque
        } else {
            txi.blending().into()
        },
        diffuse_texture,
        lightmap,
        envmap,
        diffuse: Vec3::from(mesh.diffuse),
        ambient: Vec3::from(mesh.ambient),
        self_illum,
        alpha,
        water_alpha,
        transparency_hint: mesh.transparency_hint,
        background: mesh.background_geometry,
        uv_scroll,
        flipbook,
        two_sided: false,
        ..Default::default()
    })
}

/// A creature's anim base over the scene (client_anim's AnimBase): the server numbers named by
/// its set (CSWCAnimBase::GetAnimationName), played on its body's channels, its heads after it
/// (CSWCAnimBaseTW::SetAnimationInternal).
pub struct SceneBase<'a> {
    pub scene: &'a mut Scene,
    pub instance: usize,
    pub set: crate::client_anim::AnimSet,
}

impl SceneBase<'_> {
    fn name(&self, id: u16) -> Option<String> {
        crate::client_anim::animation_name(self.scene.animations.as_deref()?, id, &self.set)
    }

    fn find(&self, id: u16) -> Option<&tsl_formats::mdl::Animation> {
        let name = self.name(id)?;
        self.scene.instances.get(self.instance)?.find_anim_scaled(&name).map(|(a, _)| a)
    }
}

impl crate::client_anim::AnimBase for SceneBase<'_> {
    fn has(&self, id: u16) -> bool {
        self.find(id).is_some()
    }

    fn length_ms(&self, id: u16) -> f32 {
        self.find(id).map_or(0.0, |a| if a.length > 0.0 { a.length * 1000.0 } else { 0.0 })
    }

    fn time_ms(&self, id: u16) -> f32 {
        let (Some(a), Some(inst)) = (self.find(id), self.scene.instances.get(self.instance)) else { return 0.0 };
        let t = if inst.animations.first().is_some_and(|n| n.eq_ignore_ascii_case(&a.name)) {
            channel_time(inst.clock, a.length, inst.once)
        } else if let Some(o) = inst.overlay.as_ref().filter(|o| o.name.eq_ignore_ascii_case(&a.name)) {
            channel_time(o.clock, a.length, o.flags & 1 != 0)
        } else {
            0.0
        };
        if t <= 0.0 { 0.0 } else { t * 1000.0 }
    }

    fn play(&mut self, id: u16, speed: f32, flags: u32, start: f32) {
        if let Some(name) = self.name(id) {
            self.scene.play_channel(self.instance, &name, speed, flags, start);
        }
    }

    fn overlay(&mut self, id: u16, speed: f32, flags: u32) {
        // SetOverlayAnimation leaves the pause alone (both humanoid "pause1" and creature "cpause1").
        if let Some(name) = self.name(id).filter(|n| !n.eq_ignore_ascii_case("pause1") && !n.eq_ignore_ascii_case("cpause1")) {
            self.scene.play_overlay(self.instance, &name, speed, flags);
        }
    }

    fn out_of_place(&mut self, on: bool) {
        if let Some(inst) = self.scene.instances.get_mut(self.instance) {
            inst.out_of_place = on;
        }
    }

    /// The anim base's items hidden or shown (client_anim.rs: a weapon put away for an animation). A body that is
    /// itself out of the scene (`Scene::hide_instances`: the render client faded it out or let it go, `hide_object`)
    /// keeps its items hidden: showing them would draw a weapon in the air where no creature is; they come back with
    /// the body (`show_instances`).
    fn hide_items(&mut self, hidden: bool) {
        let body = self.instance;
        let body_hidden = self.scene.instances.get(body).is_some_and(|b| b.hidden);
        if !hidden && body_hidden {
            return;
        }
        for inst in self.scene.instances.iter_mut().filter(|i| i.placed.kind == ObjectKind::Item && i.attach.is_some_and(|(b, _)| b == body)) {
            inst.hidden = hidden;
        }
    }

    fn death_effect(&mut self, appearance: Option<usize>) {
        self.scene.death_visual(self.instance, appearance);
    }
}

impl Scene {
    #[doc(hidden)]
    pub fn add_instance_for_test(
        &mut self,
        model: Rc<Model>,
        placed: Placed,
        attach: Option<(usize, usize)>,
        hidden: bool,
    ) -> usize {
        let rest = crate::anim::Pose::rest(&model);
        let rest_model = rest.world(&model);
        let gob = crate::room_gob::GobInfo::new(&model, &rest.local, false);
        let gob_sphere = crate::gob_lights::gob_radius(&model, 1.0);
        let idx = self.instances.len();
        self.instances.push(Instance {
            placed,
            model: model.clone(),
            chain: vec![model],
            chain_scales: vec![1.0],
            stunt_chain: Vec::new(),
            stunt_scales: Vec::new(),
            visual_slide: None,
            base: Mat4::IDENTITY,
            attach,
            animations: Vec::new(),
            started: 0.0,
            clock: 0.0,
            rate: 1.0,
            weight: 1.0,
            transition: 0.25,
            once: false,
            pose: None,
            overlay: None,
            then: None,
            world: rest_model.clone(),
            model_space: rest_model.clone(),
            skin_local: Vec::new(),
            rest_model,
            rest,
            chunk_of: None,
            scale: 1.0,
            gob_sphere,
            client: None,
            gob,
            gob_node: false,
            hidden,
            force_visible: false,
            unrendered: false,
            attach_mode: 0,
            pins: Vec::new(),
            pin_points: Vec::new(),
            out_of_place: false,
            anim_base: crate::animbase::AnimBase::default(),
            gob_state: crate::animbase::GobState::default(),
            // Stagger initial occlusion timers across 16 buckets so all 200+ area instances never
            // fire `step_sight` raycasts on the exact same frame (eliminates periodic hitch spikes!).
            sight: crate::scene_rooms::Occlusion {
                timer: ((idx % 16) as f32) * (crate::scene_rooms::OCCLUSION_PERIOD / 16.0),
                visible: true,
            },
            tilt_up: Vec3::Z,
            hit_cache: std::cell::OnceCell::new(),
            external_control: false,
            trauma: CreatureTrauma::default(),
            severed_limb: None,
            hit_recoil: None,
        });
        idx
    }
}

/// Clips the Swoop Lounge north-wall doorway aperture (`X in [27.18, 30.42]`, `Y in [-20.45, -19.45]`,
/// `Z <= 12.90`) cleanly out of retail `207tel_1.mdl`'s `piece112` (ochre wainscoting) and
/// `piece124` (upper vertical wall) in-memory using exact attribute-interpolating polygon clipping,
/// preserving retail UVs, lightmap UVs, normals, and the overhead sloped bulkhead (`Z > 12.853`)
/// without touching retail game files on disk.
fn clip_207tel_ring_doorway(geom: &mut Geometry, to_world: Mat4) {
    const CUT_X_MIN: f32 = 27.18;
    const CUT_X_MAX: f32 = 30.42;
    const CUT_Y_MIN: f32 = -20.45;
    const CUT_Y_MAX: f32 = -19.45;
    const CUT_Z_MAX: f32 = 12.90;

    #[derive(Clone, Copy)]
    struct Vert {
        pos: [f32; 3],
        nrm: [f32; 3],
        uv0: [f32; 2],
        uv1: [f32; 2],
        wx: f32,
    }

    let lerp_v = |a: Vert, b: Vert, t: f32| -> Vert {
        let mut n = Vec3::new(
            a.nrm[0] + t * (b.nrm[0] - a.nrm[0]),
            a.nrm[1] + t * (b.nrm[1] - a.nrm[1]),
            a.nrm[2] + t * (b.nrm[2] - a.nrm[2]),
        );
        if n.length_squared() > 1e-8 {
            n = n.normalize();
        }
        Vert {
            pos: [
                a.pos[0] + t * (b.pos[0] - a.pos[0]),
                a.pos[1] + t * (b.pos[1] - a.pos[1]),
                a.pos[2] + t * (b.pos[2] - a.pos[2]),
            ],
            nrm: n.to_array(),
            uv0: [a.uv0[0] + t * (b.uv0[0] - a.uv0[0]), a.uv0[1] + t * (b.uv0[1] - a.uv0[1])],
            uv1: [a.uv1[0] + t * (b.uv1[0] - a.uv1[0]), a.uv1[1] + t * (b.uv1[1] - a.uv1[1])],
            wx: a.wx + t * (b.wx - a.wx),
        }
    };

    let clip_halfspace = |poly: &[Vert], plane_x: f32, keep_le: bool| -> Vec<Vert> {
        if poly.is_empty() {
            return Vec::new();
        }
        let inside = |v: Vert| if keep_le { v.wx <= plane_x + 1e-4 } else { v.wx >= plane_x - 1e-4 };
        let mut out = Vec::with_capacity(poly.len() + 1);
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            let ia = inside(a);
            let ib = inside(b);
            if ia {
                out.push(a);
            }
            if ia != ib {
                let denom = b.wx - a.wx;
                if denom.abs() > 1e-6 {
                    let t = ((plane_x - a.wx) / denom).clamp(0.0, 1.0);
                    out.push(lerp_v(a, b, t));
                }
            }
        }
        out
    };

    let mut new_indices = Vec::with_capacity(geom.indices.len() + 48);
    let mut clipped_any = false;
    for tri in geom.indices.chunks_exact(3) {
        let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let w = [i0, i1, i2].map(|i| to_world.transform_point3(Vec3::from(geom.positions[i])));
        let in_wall_strip = w.iter().all(|p| p.y >= CUT_Y_MIN && p.y <= CUT_Y_MAX && p.z <= CUT_Z_MAX)
            && w.iter().map(|p| p.x).fold(f32::INFINITY, f32::min) < CUT_X_MAX - 1e-3
            && w.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max) > CUT_X_MIN + 1e-3;
        if !in_wall_strip {
            new_indices.extend_from_slice(tri);
            continue;
        }
        clipped_any = true;
        let poly: [Vert; 3] = [0, 1, 2].map(|k| {
            let i = [i0, i1, i2][k];
            Vert {
                pos: geom.positions[i],
                nrm: geom.normals[i],
                uv0: geom.uv0[i],
                uv1: geom.uv1[i],
                wx: w[k].x,
            }
        });
        for (plane_x, keep_le) in [(CUT_X_MIN, true), (CUT_X_MAX, false)] {
            let clipped = clip_halfspace(&poly, plane_x, keep_le);
            if clipped.len() >= 3 {
                let base_v = geom.positions.len() as u32;
                for v in &clipped {
                    geom.positions.push(v.pos);
                    geom.normals.push(v.nrm);
                    geom.uv0.push(v.uv0);
                    geom.uv1.push(v.uv1);
                }
                for k in 1..(clipped.len() - 1) {
                    new_indices.extend_from_slice(&[base_v, base_v + k as u32, base_v + (k + 1) as u32]);
                }
            }
        }
    }
    if clipped_any {
        geom.indices = new_indices;
    }
}

/// Builds a double-faced doorway quad pair at `y = -abs_y` and `y = +abs_y` spanning
/// `[min_x, max_x] x [min_z, max_z]` with clean outward normals and unit `[0..1]` UVs.
fn door_shield_double_face_quads(min_x: f32, max_x: f32, abs_y: f32, min_z: f32, max_z: f32) -> Geometry {
    let positions = vec![
        // Outer (-Y) face
        [min_x, -abs_y, min_z],
        [max_x, -abs_y, min_z],
        [max_x, -abs_y, max_z],
        [min_x, -abs_y, max_z],
        // Inner (+Y) face
        [max_x, abs_y, min_z],
        [min_x, abs_y, min_z],
        [min_x, abs_y, max_z],
        [max_x, abs_y, max_z],
    ];
    let normals = vec![
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let uv0 = vec![
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
        [0.0, 0.0],
        [1.0, 0.0],
        [1.0, 1.0],
        [0.0, 1.0],
    ];
    let uv1 = uv0.clone();
    let indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
    Geometry { positions, normals, uv0, uv1, indices }
}

/// Procedural translucent cyan-blue containment veil with static emitter perimeter glow for
/// doorway forcefield barriers (e.g. `101per` Atton's holding cell door).
fn build_door_shield_rim_texture() -> LoadedTexture {
    const W: u32 = 256;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let v = (y as f32 + 0.5) / H as f32;
        let dv = v.min(1.0 - v);
        let scan = 0.90 + 0.10 * (v * std::f32::consts::TAU * 48.0).sin();
        for x in 0..W {
            let u = (x as f32 + 0.5) / W as f32;
            let du = u.min(1.0 - u);
            let edge = du.min(dv);
            let rim = (-edge * 22.0).exp();
            let corner = (-(du + dv) * 10.0).exp() * 0.35;
            let body = 0.32 + 0.08 * ((u * std::f32::consts::TAU * 3.0).cos() * (v * std::f32::consts::TAU * 2.0).sin());
            let alpha_f = (body * scan + rim * 0.54 + corner).clamp(0.24, 0.90);
            let r = (76.0 + rim * 124.0).clamp(0.0, 255.0) as u8;
            let g = (196.0 + rim * 54.0).clamp(0.0, 255.0) as u8;
            let b = 255u8;
            let a = (alpha_f * 255.0).round() as u8;
            let off = ((y * W + x) * 4) as usize;
            rgba[off] = r;
            rgba[off + 1] = g;
            rgba[off + 2] = b;
            rgba[off + 3] = a;
        }
    }
    crate::env_overhaul::make_rgba_loaded_texture("__pr_peragus_door_shield_rim", W, H, rgba)
}

/// Seamlessly tileable (`2*pi` periodic in U and V) shimmering cyan plasma wave & scanline
/// overlay texture for animated scrolling doorway energy shields.
fn build_door_shield_wave_texture() -> LoadedTexture {
    const W: u32 = 256;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let v = y as f32 / H as f32;
        for x in 0..W {
            let u = x as f32 / W as f32;
            let warp = 0.16 * (std::f32::consts::TAU * u * 2.0).sin();
            let band = 0.5 + 0.5 * (std::f32::consts::TAU * (v * 5.0 + warp)).sin();
            let fine = 0.5 + 0.5 * (std::f32::consts::TAU * v * 32.0).sin();
            let lattice = 0.5
                + 0.5
                    * (std::f32::consts::TAU * (u * 6.0 + v * 3.0)).sin()
                    * (std::f32::consts::TAU * (u * 6.0 - v * 3.0)).sin();
            let intensity = (band.powf(2.0) * 0.55 + fine * 0.25 + lattice * 0.20).clamp(0.0, 1.0);
            let r = (88.0 + intensity * 128.0).clamp(0.0, 255.0) as u8;
            let g = (205.0 + intensity * 50.0).clamp(0.0, 255.0) as u8;
            let b = 255u8;
            let a = ((0.08 + intensity * 0.64) * 255.0).round().clamp(0.0, 255.0) as u8;
            let off = ((y * W + x) * 4) as usize;
            rgba[off] = r;
            rgba[off + 1] = g;
            rgba[off + 2] = b;
            rgba[off + 3] = a;
        }
    }
    crate::env_overhaul::make_rgba_loaded_texture("__pr_peragus_door_shield_wave", W, H, rgba)
}

/// Offline fallback cyan scanline texture used only when retail `holotex` is absent (unit tests).
fn build_holotex_fallback_texture() -> LoadedTexture {
    const W: u32 = 64;
    const H: u32 = 64;
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let scan = if y % 4 == 0 { 235u8 } else { 145u8 };
        for x in 0..W {
            let off = ((y * W + x) * 4) as usize;
            rgba[off] = (scan / 3).max(40);
            rgba[off + 1] = scan;
            rgba[off + 2] = 255;
            rgba[off + 3] = 220;
        }
    }
    crate::env_overhaul::make_rgba_loaded_texture("__pr_holotex_fallback", W, H, rgba)
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    #[test]
    fn clip_207tel_ring_doorway_cuts_opening_and_preserves_overhead_bulkhead() {
        let mut geom = Geometry {
            positions: vec![
                // Vertical north wall quad spanning X = 24.09..30.84, Y = -19.524, Z = 11.006..12.853
                [24.094, -19.524, 11.006],
                [30.844, -19.524, 11.006],
                [30.844, -19.524, 12.853],
                [24.094, -19.524, 12.853],
                // Overhead sloped bulkhead above Z = 12.853 (MUST remain completely untouched!)
                [24.094, -19.638, 12.853],
                [30.844, -19.638, 12.853],
                [30.841, -20.398, 14.462],
                [24.094, -20.402, 14.462],
            ],
            normals: vec![[0.0, -1.0, 0.0]; 8],
            uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            uv1: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
        };
        clip_207tel_ring_doorway(&mut geom, Mat4::IDENTITY);
        // Every remaining wall triangle with Z <= 12.90 must lie strictly left (<= 27.18) or right (>= 30.42)!
        let mut wall_left = 0usize;
        let mut wall_right = 0usize;
        let mut bulkhead = 0usize;
        for tri in geom.indices.chunks_exact(3) {
            let pts = [tri[0], tri[1], tri[2]].map(|i| geom.positions[i as usize]);
            let max_z = pts.iter().map(|p| p[2]).fold(f32::NEG_INFINITY, f32::max);
            if max_z > 13.0 {
                bulkhead += 1;
                continue;
            }
            let min_x = pts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
            let max_x = pts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
            assert!(
                max_x <= 27.181 || min_x >= 30.419,
                "doorway aperture (27.18..30.42) must be completely clear, got tri X=[{min_x:.3}..{max_x:.3}]"
            );
            if max_x <= 27.181 {
                wall_left += 1;
            } else {
                wall_right += 1;
            }
        }
        assert_eq!(bulkhead, 2, "sloped overhead bulkhead triangles must remain intact");
        assert!(wall_left >= 2 && wall_right >= 2, "both left and right wall segments must remain");
    }

    fn ascii_model(name: &str, anims: &[(&str, f32)]) -> Rc<Model> {
        let mut src = format!(
            "newmodel {name}\nbeginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\nendmodelgeom {name}\n"
        );
        for (aname, len) in anims {
            src.push_str(&format!(
                "newanim {aname} {name}\n  length {len}\n  transtime 0.25\n  animroot {name}\n  node dummy {name}\n    parent NULL\n  endnode\ndoneanim {aname} {name}\n"
            ));
        }
        src.push_str(&format!("donemodel {name}\n"));
        let opts = tsl_formats::mdl::AsciiOptions::default();
        Rc::new(tsl_formats::mdl::parse_ascii(src.as_bytes(), opts).expect("valid test ascii mdl"))
    }

    #[test]
    fn slide_creature_position_tracks_walk_glides_nudge_and_snaps_teleport() {
        // Normal walking / Force Speed step (<= 0.45 m): zero lag, tracks 1:1.
        let mut s = Some((Vec3::ZERO, Vec3::ZERO));
        let step = slide_creature_position(&mut s, Vec3::new(0.30, 0.0, 0.0), 1.0 / 30.0);
        assert_eq!(step, Vec3::new(0.30, 0.0, 0.0));

        // Combat melee unsticking nudge (1.5 m): glides smoothly instead of teleporting in 1 frame.
        let mut s = Some((Vec3::ZERO, Vec3::ZERO));
        let mid = slide_creature_position(&mut s, Vec3::new(1.5, 0.0, 0.0), 1.0 / 30.0);
        assert!(mid.x > 0.1 && mid.x < 1.0, "expected smooth glide, got {mid:?}");

        // True JumpToObject / cutscene teleport (>= 6.0 m): snaps immediately.
        let mut s = Some((Vec3::ZERO, Vec3::ZERO));
        let warp = slide_creature_position(&mut s, Vec3::new(12.0, 0.0, 0.0), 1.0 / 30.0);
        assert_eq!(warp, Vec3::new(12.0, 0.0, 0.0));
    }

    #[test]
    fn stunt_chain_overrides_base_chain_and_detaches_cleanly() {
        let base = ascii_model("n_darthsion", &[("pause1", 1.0)]);
        let stunt = ascii_model("n_darthsion02", &[("cut001wl", 8.0), ("cut002w", 11.5)]);
        let mut scene = Scene::blank();
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "n_darthsion".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: String::new(),
            weapons: Vec::new(),
            client: None,
        };
        let i = scene.add_instance_for_test(base, placed, None, false);

        // Before stunt attach: stunt clips are absent.
        assert!(scene.instances[i].find_anim_scaled("cut001wl").is_none());
        assert!(scene.instances[i].find_anim_scaled("pause1").is_some());

        // Attach stunt chain: cut001wl & cut002w resolve with stunt priority, base pause1 remains fallback.
        scene.instances[i].stunt_chain = vec![stunt];
        scene.instances[i].stunt_scales = vec![1.0];
        let (a1, _) = scene.instances[i].find_anim_scaled("cut001wl").expect("cut001wl from stunt");
        assert!((a1.length - 8.0).abs() < 1e-5);
        let (a2, _) = scene.instances[i].find_anim_scaled("cut002w").expect("cut002w from stunt");
        assert!((a2.length - 11.5).abs() < 1e-5);
        assert!(scene.instances[i].find_anim_scaled("pause1").is_some());

        // Detach stunt: stunt clips vanish cleanly.
        scene.set_stunt_model(i, None);
        assert!(scene.instances[i].find_anim_scaled("cut001wl").is_none());
    }

    #[test]
    fn rigid_body_droid_mesh_produces_bumped_out_shell_positions() {
        let scene = Scene::blank();
        let item = DrawItem {
            instance: 0,
            node: 0,
            name: "droid_body".into(),
            geometry: Rc::new(Geometry {
                positions: vec![[1.0, 2.0, 3.0], [0.0, 0.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
                uv0: vec![[0.0, 0.0]; 2],
                uv1: vec![[0.0, 0.0]; 2],
                indices: vec![],
            }),
            skin: None,
            material: Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::ZERO,
                alpha: 1.0,
                diffuse_texture: None,
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            is_object: true,
            affected_by_fog: true,
            dangly: None,
            grass: None,
            tweak: None,
            is_skybox_bg: false,
        };
        let bumped = scene.shell_positions(&item, 0.05).expect("rigid-body Gob item must produce shell positions");
        assert_eq!(bumped.len(), 2);
        assert!((bumped[0][2] - 3.05).abs() < 1e-5);
        assert!((bumped[1][0] - 0.05).abs() < 1e-5);

        // Room static geometry (is_object == false) does not get bumped-out shells.
        let mut static_item = item;
        static_item.is_object = false;
        assert!(scene.shell_positions(&static_item, 0.05).is_none());
    }

    #[test]
    fn pink_mine_bubble_hides_immediately_on_disarm_and_clear_instance_emitters_drops_debris() {
        let mut scene = Scene::blank();
        let mine_model = Model::parse_ascii(
            b"newmodel v_mnfrag\n\
              beginmodelgeom v_mnfrag\n\
              node dummy v_mnfrag\n\
                parent NULL\n\
              endnode\n\
              node trimesh Sphere02\n\
                parent v_mnfrag\n\
                bitmap fx_static\n\
                render 1\n\
              endnode\n\
              endmodelgeom v_mnfrag\n\
              donemodel v_mnfrag\n",
        )
        .expect("mine model");
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "v_mnfrag".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: String::new(),
            weapons: Vec::new(),
            client: None,
        };
        let inst = scene.add_instance_for_test(mine_model.into(), placed, None, false);
        scene.items.push(DrawItem {
            instance: inst,
            node: 1,
            name: "Sphere02".into(),
            geometry: Rc::new(Geometry::default()),
            skin: None,
            material: Material {
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::new(0.95, 0.15, 0.05), // vanilla warm red/orange before pink tint
                alpha: 0.9,
                diffuse_texture: None,
                lightmap: None,
                envmap: None,
                blending: Blend::Normal,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            is_object: true,
            affected_by_fog: true,
            dangly: None,
            grass: None,
            tweak: None,
            is_skybox_bg: false,
        });
        scene.material_anims.entries.push((0, Vec3::new(0.95, 0.15, 0.05), 0.9));
        scene.combat_fx.trap_models.push(crate::trap_fx::TrapModel {
            trigger: 0x77,
            trap_type: 3,
            client: crate::trigger_client::TriggerClient::new(vec![[0.0; 3]]),
            instance: Some(inst),
            exploded: false,
            disarmed: false,
            said: None,
        });

        // 1. Live detected mine bubble tints to KOTOR II translucent pink!
        scene.refresh_materials();
        let pink = scene.items[0].material.self_illum;
        assert!(pink.x > 0.9 && pink.z > 0.65 && pink.y < 0.45, "Expected pink mine bubble tint, got {pink:?}");
        assert!(scene.items[0].material.alpha > 0.5, "Live mine bubble must stay visible");

        // 2. Disarmed/recovered mine immediately drops its bubble alpha to 0.0 while playing deactivate!
        scene.combat_fx.trap_models[0].disarmed = true;
        scene.refresh_materials();
        assert_eq!(scene.items[0].material.alpha, 0.0, "Disarmed/recovered mine bubble must vanish immediately");

        // 3. Clearing emitters on a released VFX instance clears all stuck explosion debris particles!
        let mut emitter = crate::particles::Emitter::new(
            crate::particles::EmitterDef {
                update: crate::particles::Update::Explosion,
                render: crate::particles::Render::Normal,
                blend: crate::particles::ParticleBlend::Normal,
                spawn_type: 0,
                flags: 0,
                grid: (1, 1),
                texture: String::new(),
                chunk: Some("Parts_07".into()),
                two_sided: false,
                looping: false,
                render_order: 0,
                branch_count: 0,
                smoothing: false,
                frame_blending: false,
            },
            crate::particles::Values::default(),
        );
        emitter.detonate = true;
        emitter.particles.push(crate::particles::Particle {
            pos: Vec3::new(1.0, 2.0, 3.0),
            stuck: true,
            ..Default::default()
        });
        scene.emitters.push(SceneEmitter {
            instance: inst,
            node: 0,
            emitter,
            texture: None,
            fogged: true,
            anim_time: Some(0.5),
            target: None,
        });
        scene.clear_instance_emitters(inst);
        assert!(scene.emitters[0].emitter.particles.is_empty(), "Stuck debris particles must be cleared");
        assert!(!scene.emitters[0].emitter.detonate);
        assert!(scene.emitters[0].anim_time.is_none());
    }

    #[test]
    fn handmaiden_offhood_retains_hood_down_across_pause_and_reverts_on_onhood() {
        // Synthetic P_HandmaidenBB body model (rest pose = HOOD UP, model-local offhood/onhood)
        // backed by a supermodel (S_Female03) whose `pause1` drives `torso_g` only (zero *hood* keys).
        let body_src = "\
newmodel p_handmaidenbb
beginmodelgeom p_handmaidenbb
node dummy p_handmaidenbb
  parent NULL
endnode
node dummy torso_g
  parent p_handmaidenbb
  position 0.0 0.0 1.0
endnode
node dummy mhood_g
  parent torso_g
  position 0.0 0.0 0.40
endnode
node dummy mfhood_g
  parent torso_g
  position 0.0 0.05 0.42
endnode
node dummy rhood_g
  parent torso_g
  position 0.08 0.0 0.40
endnode
node dummy lhood_g
  parent torso_g
  position -0.08 0.0 0.40
endnode
endmodelgeom p_handmaidenbb
newanim offhood p_handmaidenbb
  length 1.533
  transtime 0.25
  animroot p_handmaidenbb
  node dummy p_handmaidenbb
    parent NULL
  endnode
  node dummy torso_g
    parent p_handmaidenbb
    positionkey
      0.0 0.0 0.0 0.0
      1.533 0.0 0.0 0.50
    endlist
  endnode
  node dummy mhood_g
    parent torso_g
    positionkey
      0.0 0.0 0.0 0.0
      1.533 0.0 -0.22 -0.18
    endlist
    orientationkey
      0.0 0.0 0.0 1.0 0.0
      1.533 1.0 0.0 0.0 1.2
    endlist
  endnode
  node dummy mfhood_g
    parent torso_g
    positionkey
      0.0 0.0 0.0 0.0
      1.533 0.0 -0.24 -0.20
    endlist
  endnode
  node dummy rhood_g
    parent torso_g
    positionkey
      0.0 0.0 0.0 0.0
      1.533 0.02 -0.18 -0.16
    endlist
  endnode
  node dummy lhood_g
    parent torso_g
    positionkey
      0.0 0.0 0.0 0.0
      1.533 -0.02 -0.18 -0.16
    endlist
  endnode
doneanim offhood p_handmaidenbb
newanim onhood p_handmaidenbb
  length 1.533
  transtime 0.25
  animroot p_handmaidenbb
  node dummy p_handmaidenbb
    parent NULL
  endnode
  node dummy torso_g
    parent p_handmaidenbb
  endnode
  node dummy mhood_g
    parent torso_g
    positionkey
      0.0 0.0 -0.22 -0.18
      1.533 0.0 0.0 0.0
    endlist
    orientationkey
      0.0 1.0 0.0 0.0 1.2
      1.533 0.0 0.0 1.0 0.0
    endlist
  endnode
  node dummy mfhood_g
    parent torso_g
    positionkey
      0.0 0.0 -0.24 -0.20
      1.533 0.0 0.0 0.0
    endlist
  endnode
  node dummy rhood_g
    parent torso_g
    positionkey
      0.0 0.02 -0.18 -0.16
      1.533 0.0 0.0 0.0
    endlist
  endnode
  node dummy lhood_g
    parent torso_g
    positionkey
      0.0 -0.02 -0.18 -0.16
      1.533 0.0 0.0 0.0
    endlist
  endnode
doneanim onhood p_handmaidenbb
donemodel p_handmaidenbb
";
        let super_src = "\
newmodel s_female03
beginmodelgeom s_female03
node dummy s_female03
  parent NULL
endnode
node dummy torso_g
  parent s_female03
  position 0.0 0.0 1.0
endnode
endmodelgeom s_female03
newanim pause1 s_female03
  length 1.0
  transtime 0.25
  animroot s_female03
  node dummy s_female03
    parent NULL
  endnode
  node dummy torso_g
    parent s_female03
    positionkey
      0.0 0.0 0.0 0.02
      1.0 0.0 0.0 0.02
    endlist
  endnode
doneanim pause1 s_female03
donemodel s_female03
";
        let opts = tsl_formats::mdl::AsciiOptions::default();
        let body = Rc::new(tsl_formats::mdl::parse_ascii(body_src.as_bytes(), opts).expect("body mdl"));
        let super_mdl = Rc::new(tsl_formats::mdl::parse_ascii(super_src.as_bytes(), opts).expect("super mdl"));

        let mut scene = Scene::blank();
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "p_handmaidenbb".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "handmaiden".into(),
            weapons: Vec::new(),
            client: None,
        };
        let i = scene.add_instance_for_test(body.clone(), placed, None, false);
        scene.instances[i].chain = vec![body.clone(), super_mdl];
        scene.instances[i].chain_scales = vec![1.0, 1.0];

        let idx_torso = body.find("torso_g").unwrap();
        let idx_mhood = body.find("mhood_g").unwrap();
        let idx_mfhood = body.find("mfhood_g").unwrap();
        let idx_rhood = body.find("rhood_g").unwrap();
        let idx_lhood = body.find("lhood_g").unwrap();

        // 1. Play `offhood`, interrupt mid-clip (simulating player clicking through dialog line!),
        //    then transition to supermodel `pause1` -> ALL 4 *hood* bones must stay at HOOD DOWN,
        //    while `torso_g` follows `pause1` (+0.02, NOT offhood's +0.50)!
        scene.play_channel(i, "offhood", 1.0, 1, 0.0);
        scene.update(0.40);
        scene.play_channel(i, "pause1", 1.0, 0, 0.0);
        scene.update(1.0); // fully blended into pause1

        let pose = scene.instances[i].pose.as_ref().expect("posed");
        assert!(
            pose.local[idx_mhood].0.distance(Vec3::new(0.0, -0.22, 0.22)) < 1e-3,
            "mhood_g must stay at offhood end pose (HOOD DOWN), got {:?}",
            pose.local[idx_mhood].0
        );
        assert!(
            pose.local[idx_mfhood].0.distance(Vec3::new(0.0, -0.19, 0.22)) < 1e-3,
            "mfhood_g must stay HOOD DOWN, got {:?}",
            pose.local[idx_mfhood].0
        );
        assert!(
            pose.local[idx_rhood].0.distance(Vec3::new(0.10, -0.18, 0.24)) < 1e-3,
            "rhood_g must stay HOOD DOWN, got {:?}",
            pose.local[idx_rhood].0
        );
        assert!(
            pose.local[idx_lhood].0.distance(Vec3::new(-0.10, -0.18, 0.24)) < 1e-3,
            "lhood_g must stay HOOD DOWN, got {:?}",
            pose.local[idx_lhood].0
        );
        assert!(
            (pose.local[idx_torso].0.z - 1.02).abs() < 1e-3,
            "torso_g must follow pause1 (1.02), NOT retain offhood body offset (1.50), got {:?}",
            pose.local[idx_torso].0
        );

        // 2. Play `onhood` then `pause1` -> all 4 *hood* bones cleanly revert to HOOD UP (rest)!
        scene.play_channel(i, "onhood", 1.0, 1, 0.0);
        scene.update(2.6);
        scene.play_channel(i, "pause1", 1.0, 0, 0.0);
        scene.update(3.2);

        let pose_up = scene.instances[i].pose.as_ref().expect("posed");
        assert!(
            pose_up.local[idx_mhood].0.distance(Vec3::new(0.0, 0.0, 0.40)) < 1e-3,
            "mhood_g must revert cleanly to HOOD UP on onhood, got {:?}",
            pose_up.local[idx_mhood].0
        );
        assert!(
            pose_up.local[idx_mfhood].0.distance(Vec3::new(0.0, 0.05, 0.42)) < 1e-3,
            "mfhood_g must revert cleanly to HOOD UP, got {:?}",
            pose_up.local[idx_mfhood].0
        );
        assert!(
            pose_up.local[idx_rhood].0.distance(Vec3::new(0.08, 0.0, 0.40)) < 1e-3,
            "rhood_g must revert cleanly to HOOD UP, got {:?}",
            pose_up.local[idx_rhood].0
        );
        assert!(
            pose_up.local[idx_lhood].0.distance(Vec3::new(-0.08, 0.0, 0.40)) < 1e-3,
            "lhood_g must revert cleanly to HOOD UP, got {:?}",
            pose_up.local[idx_lhood].0
        );
    }

    #[test]
    fn round9_parallel_skin_vertices_raw_matches_matrix_and_exe_paths() {
        let model = Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "test_skin".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: false,
            node_count: 2,
            child_model_count: 0,
            bounding_box: [[-1.0; 3], [1.0; 3]],
            radius: 2.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["root".into(), "bone1".into()],
            nodes: vec![
                tsl_formats::mdl::Node {
                    flags: tsl_formats::mdl::NODE_HEADER,
                    supernode: 0,
                    name_index: 0,
                    name: "root".into(),
                    parent: None,
                    children: vec![1],
                    position: [0.0, 0.0, 0.0],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: Part::None,
                },
                tsl_formats::mdl::Node {
                    flags: tsl_formats::mdl::NODE_HEADER,
                    supernode: 0,
                    name_index: 1,
                    name: "bone1".into(),
                    parent: Some(0),
                    children: Vec::new(),
                    position: [0.0, 0.0, 1.0],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: Part::None,
                },
            ],
            animations: Vec::new(),
        };
        let rest_local = vec![(Vec3::ZERO, Quat::IDENTITY), (Vec3::Z, Quat::IDENTITY)];
        let rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let skin_local = vec![(Vec3::ZERO, Quat::IDENTITY), (Vec3::new(0.0, 0.0, 1.2), rot)];
        let rest_model = vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::Z)];
        let model_space = vec![Mat4::IDENTITY, Mat4::from_rotation_translation(rot, Vec3::new(0.0, 0.0, 1.2))];
        let skin = SkinBinding {
            bones: vec![[1, 0, 0, 0], [0, 1, 0, 0]],
            weights: vec![[1.0, 0.0, 0.0, 0.0], [0.5, 0.5, 0.0, 0.0]],
            rest_positions: vec![Vec3::new(1.0, 0.0, 1.0), Vec3::new(0.0, 1.0, 1.0)],
            rest_normals: vec![Vec3::X, Vec3::Y],
            exe: None,
        };
        let (pos_a, norm_a) = skin_vertices_raw(&model, &skin_local, &rest_local, &model_space, &rest_model, None, &skin, false);
        let (pos_b, norm_b) = std::thread::scope(|s| {
            s.spawn(|| skin_vertices_raw(&model, &skin_local, &rest_local, &model_space, &rest_model, None, &skin, false))
                .join()
                .unwrap()
        });
        assert_eq!(pos_a, pos_b);
        assert_eq!(norm_a, norm_b);
        // Vertex 0 (weight 1.0 on bone1 rotated +90 deg around Z, translated +0.2 Z): (1,0,1) -> (0,1,1.2)
        assert!((Vec3::from(pos_a[0]) - Vec3::new(0.0, 1.0, 1.2)).length() < 1e-4, "got {:?}", pos_a[0]);
        assert!((Vec3::from(norm_a[0]) - Vec3::Y).length() < 1e-4, "got {:?}", norm_a[0]);
    }

    #[test]
    fn high_offset_full_body_skinned_head_uses_model_space_bounds_and_passes_dialogue_frustum() {
        // Mirrors real `override\DP_MineSctyOff.mdl` (Peragus Security Hologram `SecOff`: Head at
        // z=+3.225, raw verts z=-1.716..-1.449) and `override\N_AdmOnasiF.mdl` (Admiral Carth
        // Onasi: Head at z=+3.250, raw verts z=-1.703..-1.525). Previously `Scene::add` kept
        // node-local vertices in `item.geometry.positions`, placing the Head bounding sphere
        // underground at `floor - 1.61 m` so close-up dialogue cameras frustum-culled the head
        // while leaving rigid eyes/mouth floating in midair.
        use tsl_formats::mdl::{Face, Game, Mesh, NODE_HEADER, NODE_MESH, NODE_SKIN, Node, Skin, VertexData, VertexLayout};
        let raw_positions = vec![
            [-0.09, 0.08, -1.703],
            [0.09, 0.08, -1.703],
            [0.09, -0.08, -1.525],
            [-0.09, -0.08, -1.525],
        ];
        let raw_normals = vec![[0.0, 1.0, 0.0]; 4];
        let raw_uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        // head_g sits at world/model z = 1.62; Head node sits at z = 3.250.
        // In binary KOTOR MDL skins, qbone/tbone express bone_to_skin_inv = inverse(rest_head_g) * rest_Head,
        // i.e. translation (0, -0.002, 3.250 - 1.620 = +1.630).
        let skin_part = Skin {
            weights_offset: Some(0),
            indices_offset: Some(16),
            bone_map: vec![0.0, 1.0, 2.0, -1.0],
            qbones: vec![[1.0, 0.0, 0.0, 0.0]; 3],
            tbones: vec![
                [0.0, -0.002, 3.250],
                [0.0, -0.002, 1.770],
                [0.0, -0.002, 1.630],
            ],
            bone_constants: vec![0, 1, 2],
            bones: [0, 1, 2, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff],
        };
        let head_mesh_box = Box::new(Mesh {
            function_pointers: Game::KOTOR2_SKIN,
            faces: vec![
                Face { normal: [0.0, 1.0, 0.0], distance: 0.0, material: 0, adjacent: [0xffff; 3], vertices: [0, 1, 2] },
                Face { normal: [0.0, 1.0, 0.0], distance: 0.0, material: 0, adjacent: [0xffff; 3], vertices: [0, 2, 3] },
            ],
            bounding_box: [[-0.09, -0.08, -1.703], [0.09, 0.08, -1.525]],
            radius: 0.155,
            average: [0.0, 0.0, -1.614],
            diffuse: [1.0; 3],
            ambient: [1.0; 3],
            transparency_hint: 0,
            textures: ["P_CarthH01".into(), String::new()],
            texture_count: 1,
            index_lists: vec![vec![0, 1, 2, 0, 2, 3]],
            animate_uv: false,
            uv_direction: [0.0; 2],
            uv_jitter: 0.0,
            uv_jitter_speed: 0.0,
            lightmapped: false,
            rotate_texture: false,
            background_geometry: false,
            shadow: false,
            beaming: false,
            render: true,
            dirt_enabled: false,
            dirt_texture: 0,
            dirt_coordinate_space: 0,
            hide_in_holograms: false,
            total_area: 0.05,
            mdx_offset: 0,
            layout: VertexLayout {
                stride: 32,
                flags: 0,
                position: Some(0),
                normal: Some(12),
                color: None,
                uv: [Some(24), None, None, None],
                tangent: [None; 4],
            },
            vertices: raw_positions.clone(),
            vertex_data: VertexData {
                positions: raw_positions,
                normals: raw_normals,
                colors: Vec::new(),
                uvs: [raw_uvs, Vec::new(), Vec::new(), Vec::new()],
                tangent_spaces: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
                bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 4],
                bone_indices: vec![[2.0, 0.0, 0.0, 0.0]; 4],
            },
            kind: MeshKind::Skin(skin_part),
        });
        let model = Rc::new(Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: "n_admonasif_test".into(),
            classification: 4,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 4,
            child_model_count: 0,
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["n_admonasif_test".into(), "neck_g".into(), "head_g".into(), "Head".into()],
            nodes: vec![
                Node {
                    flags: NODE_HEADER,
                    supernode: 0,
                    name_index: 0,
                    name: "n_admonasif_test".into(),
                    parent: None,
                    children: vec![1, 3],
                    position: [0.0; 3],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: Part::None,
                },
                Node {
                    flags: NODE_HEADER,
                    supernode: 0,
                    name_index: 1,
                    name: "neck_g".into(),
                    parent: Some(0),
                    children: vec![2],
                    position: [0.0, 0.0, 1.48],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: Part::None,
                },
                Node {
                    flags: NODE_HEADER,
                    supernode: 0,
                    name_index: 2,
                    name: "head_g".into(),
                    parent: Some(1),
                    children: Vec::new(),
                    position: [0.0, 0.0, 0.14],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: Part::None,
                },
                Node {
                    flags: NODE_HEADER | NODE_MESH | NODE_SKIN,
                    supernode: 0,
                    name_index: 3,
                    name: "Head".into(),
                    parent: Some(0),
                    children: Vec::new(),
                    position: [0.0, -0.002, 3.250],
                    orientation: [1.0, 0.0, 0.0, 0.0],
                    controllers: Vec::new(),
                    part: Part::Mesh(head_mesh_box),
                },
            ],
            animations: Vec::new(),
        });
        let head_node = model.find("Head").expect("Head node");
        let head_mesh = model.nodes[head_node].mesh().expect("Head mesh");
        let MeshKind::Skin(head_skin) = &head_mesh.kind else {
            panic!("Head must be MeshKind::Skin");
        };
        let rest = Pose::rest(&model);
        let rest_model = rest.world(&model);
        let mut geom = mesh_geometry(head_mesh).expect("head geom");
        // Verify raw node-local Z is indeed deeply negative (-1.703..-1.525).
        assert!(geom.positions.iter().all(|p| p[2] < -1.4), "raw verts should be negative Z");

        let binding = skin_binding(&model, head_node, &rest_model, &geom, head_mesh, head_skin)
            .expect("skin_binding");
        assert!(binding.exe.is_some(), "ExeSkin must retain node-local source mesh");
        geom.positions = binding.rest_positions.iter().map(|p| p.to_array()).collect();
        geom.normals = binding.rest_normals.iter().map(|n| n.to_array()).collect();

        // Model-space bounds must sit at actual human head height (~1.54..1.73 m), NEVER underground!
        let (lo, hi) = geom.positions.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(a, b), p| (a.min(Vec3::from(*p)), b.max(Vec3::from(*p))),
        );
        assert!(lo.z > 1.50 && hi.z < 1.80, "Head bounds must be at head height, got {lo:?}..{hi:?}");

        // Close-up dialogue camera 1.35 m in front of the face aimed straight at Z = 9.02 + 1.65:
        // previously culled the underground (-1.61 m) head; with model-space bounds it MUST pass!
        let floor_z = 9.02f32;
        let base = Mat4::from_translation(Vec3::new(0.0, 0.0, floor_z));
        let cam_pos = Vec3::new(0.0, 1.35, floor_z + 1.65);
        let target = Vec3::new(0.0, 0.0, floor_z + 1.65);
        let view = Mat4::look_at_rh(cam_pos, target, Vec3::Z);
        let proj = Mat4::perspective_rh(55.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
        let frustum = crate::gpu::Frustum::from_view_proj(proj * view);
        let radius = (hi - lo).length() * 0.5;
        let pad = crate::gpu::frustum_cull_pad(true, true, false, false, radius);
        let (wc, wr, _, _) = crate::gpu::Frustum::transform_bounds_sphere(base, lo, hi, pad);
        assert!(
            frustum.intersects_sphere(wc, wr),
            "Close-up dialogue camera must NOT frustum-cull high-offset skinned Head (wc={wc:?}, wr={wr})"
        );

        // Verify ExeSkin still skins accurately under a 45-deg yaw head turn using its saved node-local mesh.
        let rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4);
        let mut posed = rest.clone();
        let head_bone = model.find("head_g").unwrap();
        posed.local[head_bone].1 = rot;
        let model_space = posed.world(&model);
        let (skinned_pos, _) = skin_vertices_raw(
            &model,
            &posed.local,
            &rest.local,
            &model_space,
            &rest_model,
            None,
            &binding,
            false,
        );
        for p in &skinned_pos {
            assert!(
                p[2] > 1.50 && p[2] < 1.80,
                "Rotated skinned Head vertex must remain at head height, got {p:?}"
            );
        }
    }

    #[test]
    fn retail_peragus_secoff_and_carth_heads_have_model_space_bounds_and_pass_frustum() {
        let Some(game) = crate::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let Ok(mut res) = Resources::new(&game, Some("101per"), crate::resources::DEFAULT_TEXTURE_PACK) else {
            return;
        };
        // Check full-body override models (`DP_MineSctyOff` = Peragus Security Hologram `SecOff`,
        // `N_AdmOnasiF` = Admiral Carth Onasi) when present, plus vanilla `N_ScrtyOffH`/`P_CarthH`.
        let mut checked_any = false;
        for model_name in ["DP_MineSctyOff", "N_AdmOnasiF"] {
            if res.model(model_name).is_none() {
                continue;
            }
            checked_any = true;
            let mut scene = Scene::blank();
            let floor_z = 9.02f32;
            let placed = Placed {
                kind: ObjectKind::Creature,
                object: None,
                model: model_name.to_string(),
                position: [0.0, 0.0, floor_z],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: model_name.to_string(),
                weapons: Vec::new(),
                client: None,
            };
            let inst = scene.add(&mut res, placed, None).expect("add creature");
            let head_item = scene
                .items
                .iter()
                .find(|it| it.instance == inst && it.name.eq_ignore_ascii_case("head"))
                .expect("Head draw item");
            let (lo, hi) = head_item.geometry.positions.iter().fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(a, b), p| (a.min(Vec3::from(*p)), b.max(Vec3::from(*p))),
            );
            assert!(
                lo.z > 1.25 && hi.z < 2.05,
                "{model_name} Head draw item bounds must be in model space at head height, got {lo:?}..{hi:?}"
            );
            let cam_pos = Vec3::new(0.0, 1.4, floor_z + 1.65);
            let target = Vec3::new(0.0, 0.0, floor_z + 1.65);
            let view = Mat4::look_at_rh(cam_pos, target, Vec3::Z);
            let proj = Mat4::perspective_rh(55.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
            let frustum = crate::gpu::Frustum::from_view_proj(proj * view);
            let radius = (hi - lo).length() * 0.5;
            let pad = crate::gpu::frustum_cull_pad(true, head_item.skin.is_some(), false, false, radius);
            let (wc, wr, _, _) =
                crate::gpu::Frustum::transform_bounds_sphere(scene.item_transform(head_item), lo, hi, pad);
            assert!(
                frustum.intersects_sphere(wc, wr),
                "{model_name} Head must pass close-up dialogue frustum culling (wc={wc:?}, wr={wr})"
            );
        }
        // Always also verify vanilla separate head models load cleanly if neither override is installed.
        if !checked_any {
            for head_name in ["N_ScrtyOffH", "P_CarthH"] {
                let mut scene = Scene::blank();
                let placed = Placed {
                    kind: ObjectKind::Creature,
                    object: None,
                    model: head_name.to_string(),
                    position: [0.0; 3],
                    facing: 0.0,
                    head: None,
                    head_texture: None,
                    texture: None,
                    tweak_colour: None,
                    animation: None,
                    template: head_name.to_string(),
                    weapons: Vec::new(),
                    client: None,
                };
                assert!(scene.add(&mut res, placed, None).is_some(), "{head_name} should load");
            }
        }
    }

    #[test]
    fn door_energy_shield_film_builds_layers_and_toggles_cleanly() {
        let mut scene = Scene::blank();
        let door_placed = Placed {
            kind: ObjectKind::Door,
            object: None,
            model: "dor_per01".to_string(),
            position: [73.6167, -12.3572, 9.0247],
            facing: 1.5676,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "sw_door_per013".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let door_geom = door_shield_double_face_quads(-2.30, 2.30, 0.312, -0.047, 2.953);
        let door_inst = scene.add_synthetic_item(
            "dor_per01",
            door_placed,
            door_geom,
            Material::default(),
            false,
            false,
            true,
        );
        // Seed a fake bumped-out VFX shell on the door to verify deactivation clears it too.
        scene.vfx.shells.insert(
            door_inst,
            crate::vfx::Shell {
                on: true,
                texture: Some(Rc::new(build_holotex_fallback_texture())),
                blending: tsl_formats::txi::Blending::Normal,
                bump: 0.02,
            },
        );
        assert!(scene.vfx.shell_of(door_inst).is_some());

        let shield_inst = scene
            .sync_door_energy_shield(door_inst, true)
            .expect("shield instance created");
        assert!(scene.door_energy_shield_active(door_inst));
        assert!(scene.instances[shield_inst].force_visible);
        assert!(!scene.instances[shield_inst].hidden);

        let shield_items: Vec<&DrawItem> = scene
            .items
            .iter()
            .filter(|it| it.instance == shield_inst)
            .collect();
        assert_eq!(shield_items.len(), 3, "shield must emit rim veil + 2 shimmering additive wave layers");
        assert!(shield_items.iter().all(|it| it.material.translucent() && it.material.two_sided));
        assert!(shield_items.iter().any(|it| it.material.linear_uv_scroll.is_some()));

        // Idempotent repeat ON must not duplicate instances or items.
        let count_before = scene.items.len();
        assert_eq!(scene.sync_door_energy_shield(door_inst, true), Some(shield_inst));
        assert_eq!(scene.items.len(), count_before);

        // Live state OFF must immediately hide the film AND clear the lingering door shell.
        scene.sync_door_energy_shield(door_inst, false);
        assert!(!scene.door_energy_shield_active(door_inst));
        assert!(scene.instances[shield_inst].hidden);
        assert!(scene.vfx.shell_of(door_inst).is_none());
    }

    #[test]
    fn creature_hologram_toggle_applies_holotex_clones_and_restores_without_leaks() {
        let mut scene = Scene::blank();
        let body_placed = Placed {
            kind: ObjectKind::Creature,
            object: None,
            model: "p_exile_body".to_string(),
            position: [86.37, -69.03, 8.95],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "player".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let geom = door_shield_double_face_quads(-0.25, 0.25, 0.15, 0.0, 1.45);
        let body = scene.add_synthetic_item(
            "p_exile_body",
            body_placed.clone(),
            geom.clone(),
            Material::default(),
            false,
            false,
            true,
        );
        let head = scene.add_synthetic_item(
            "p_exile_head",
            Placed { model: "p_exile_head".to_string(), ..body_placed },
            geom,
            Material::default(),
            false,
            false,
            true,
        );
        scene.instances[head].attach = Some((body, 0));

        let orig_item_count = scene.items.len();
        assert_eq!(orig_item_count, 2);
        assert!(!scene.creature_hologram_active(body));
        assert!(!scene.gob_flags.hologram(head));

        // Toggle ON: flags both body & attached head, loads holotex, hides original non-holo items,
        // and appends cached holo DrawItem clones so Gpu::load_new_items binds holotex on unit 1.
        assert!(scene.set_creature_hologram(body, true));
        assert!(scene.creature_hologram_active(body));
        assert!(scene.gob_flags.hologram(head));
        assert!(scene.gob_flags.holotex.is_some());
        assert_eq!(scene.items.len(), 4);
        assert!(scene.item_hidden(0) && scene.item_hidden(1));
        assert!(!scene.item_hidden(2) && !scene.item_hidden(3));

        // Toggle OFF: clears flags, hides holo clones, and restores originals cleanly.
        assert!(scene.set_creature_hologram(body, false));
        assert!(!scene.creature_hologram_active(body));
        assert!(!scene.gob_flags.hologram(head));
        assert!(!scene.item_hidden(0) && !scene.item_hidden(1));
        assert!(scene.item_hidden(2) && scene.item_hidden(3));

        // Repeat ON: reuses cached holo clones with zero DrawItem growth.
        assert!(scene.set_creature_hologram(body, true));
        assert_eq!(scene.items.len(), 4);
        assert!(scene.item_hidden(0) && scene.item_hidden(1));
        assert!(!scene.item_hidden(2) && !scene.item_hidden(3));
    }

    #[test]
    fn plc_plstccrt_glb_override_remaps_spark44_and_spark43_to_front_door_seam() {
        let src = "\
newmodel plc_plstccrt
beginmodelgeom plc_plstccrt
node dummy plc_plstccrt
  parent NULL
endnode
node dummy spark44
  parent plc_plstccrt
  position -0.006 0.004 0.815
endnode
node dummy spark43
  parent plc_plstccrt
  position 0.195 -0.278 0.609
endnode
endmodelgeom plc_plstccrt
donemodel plc_plstccrt
";
        let mdl = Rc::new(
            tsl_formats::mdl::parse_ascii(src.as_bytes(), tsl_formats::mdl::AsciiOptions::default())
                .expect("valid plc_plstccrt ascii"),
        );
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "plc_plstccrt".to_string(),
            position: [10.0, 20.0, 1.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "plc_plstccrt".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let mut scene = Scene::blank();
        let inst = scene.add_instance_for_test(mdl.clone(), placed, None, false);
        let base = Mat4::from_rotation_translation(
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 20.0, 1.0),
        );
        scene.instances[inst].base = base;
        let spark44_node = mdl.find("spark44").expect("spark44 node");
        let spark43_node = mdl.find("spark43").expect("spark43 node");
        let mk_emitter = || {
            crate::particles::Emitter::new(
                crate::particles::EmitterDef {
                    update: crate::particles::Update::Fountain,
                    render: crate::particles::Render::Normal,
                    blend: crate::particles::ParticleBlend::Normal,
                    spawn_type: 0,
                    flags: 0,
                    grid: (1, 1),
                    texture: String::new(),
                    chunk: None,
                    two_sided: false,
                    looping: true,
                    render_order: 0,
                    branch_count: 0,
                    smoothing: false,
                    frame_blending: false,
                },
                crate::particles::Values::default(),
            )
        };
        scene.emitters.push(SceneEmitter {
            instance: inst,
            node: spark44_node,
            emitter: mk_emitter(),
            texture: None,
            fogged: true,
            anim_time: None,
            target: None,
        });
        scene.emitters.push(SceneEmitter {
            instance: inst,
            node: spark43_node,
            emitter: mk_emitter(),
            texture: None,
            fogged: true,
            anim_time: None,
            target: None,
        });

        // 1. Vanilla mode (`plc_plstccrt_glb_active == false`): keep exact vanilla MDL node coords.
        scene.plc_plstccrt_glb_active = false;
        scene.update(0.05);
        let van44 = base.transform_point3(Vec3::new(-0.006, 0.004, 0.815));
        let van43 = base.transform_point3(Vec3::new(0.195, -0.278, 0.609));
        assert!((scene.emitters[0].emitter.pos - van44).length() < 1e-3);
        assert!((scene.emitters[1].emitter.pos - van43).length() < 1e-3);

        // 2. GLB override active: remap spark44 -> upper -Y door header (0.00, -0.345, 0.66)
        //    and spark43 -> front -Y door latch seam (0.00, -0.345, 0.42) oriented outward -Y.
        scene.plc_plstccrt_glb_active = true;
        scene.update(0.10);
        let glb44 = base.transform_point3(Vec3::new(0.00, -0.345, 0.66));
        let glb43 = base.transform_point3(Vec3::new(0.00, -0.345, 0.42));
        let expected_outward = base.transform_vector3(-Vec3::Y).normalize();
        assert!(
            (scene.emitters[0].emitter.pos - glb44).length() < 1e-3,
            "spark44 must remap to upper -Y door header {glb44:?}, got {:?}",
            scene.emitters[0].emitter.pos
        );
        assert!(
            (scene.emitters[1].emitter.pos - glb43).length() < 1e-3,
            "spark43 must remap to front -Y door latch seam {glb43:?}, got {:?}",
            scene.emitters[1].emitter.pos
        );
        assert!(
            scene.emitters[1].emitter.axes[2].dot(expected_outward) > 0.999,
            "spark43 emission +Z axis must face outward -Y {expected_outward:?}, got {:?}",
            scene.emitters[1].emitter.axes[2]
        );
    }

    #[test]
    fn moving_creature_interrupts_turn_or_talk_ff_instead_of_skating() {
        let mut t = tsl_formats::twoda::TwoDA::new(
            ["name", "stationary", "looping", "fireforget", "overlay", "hideequippeditems"]
                .map(String::from)
                .to_vec(),
        );
        for row in 0..420u16 {
            let (name, stationary, looping, ff) = match row {
                0 => ("walk", 0, 0, 0),
                2 => ("run", 0, 0, 0),
                6 => ("pause1", 1, 1, 0),
                367 => ("turnleft", 1, 0, 1),
                368 => ("turnright", 1, 0, 1),
                _ => ("", 1, 0, 0),
            };
            t.push_row(
                row.to_string(),
                [name.to_string(), stationary.to_string(), looping.to_string(), ff.to_string(), "0".into(), "0".into()].to_vec(),
            );
        }
        let mut scene = Scene::blank();
        scene.anim_table = Rc::new(crate::client_anim::AnimTable::new(&t));
        scene.animations = Some(Rc::new(t));
        let mdl = ascii_model("p_kreia", &[("pause1", 1.0), ("walk", 0.8), ("run", 0.6), ("turnleft", 0.6)]);
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: Some(tsl_world::ObjectId(0x9001)),
            model: "p_kreia".to_string(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "p_kreia".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let inst = scene.add_instance_for_test(mdl, placed, None, false);
        let set = crate::client_anim::ClientSet {
            set: crate::client_anim::AnimSet { humanoid: true, ..Default::default() },
            unpowered_item: false,
            holds_saber: false,
        };
        let mut rng = crate::grass::MsvcRand::seed(1);
        let mut cc = crate::client_anim::ClientCreature::new(set, &mut rng);
        // Simulate Kreia mid-turnleft (fire-and-forget row 367) with a queued stationary clip when
        // a cutscene starts walking her across the room.
        cc.anim.current = 367;
        cc.anim.remaining = 500;
        cc.anim.queue.push(crate::client_anim::Queued { id: 368, due: 0, time: 400, speed: 1.0 });
        cc.movement_state = Some(0);
        scene.instances[inst].client = Some(cc);

        let gait = crate::motion::Gait { walk_dist: 1.6, run_dist: 4.5, ..Default::default() };
        scene.drive_creature(inst, &gait, Vec3::new(0.0, 0.0, 0.0), 0.0, Some(0x2710), Some(false), (1.6, 4.5), 0.05);
        scene.drive_creature(inst, &gait, Vec3::new(0.0, 0.30, 0.0), 0.0, Some(0x2712), Some(false), (1.6, 4.5), 0.10);

        let anim = &scene.instances[inst].client.as_ref().unwrap().anim;
        assert_eq!(
            anim.current,
            crate::client_anim::ids::WALK,
            "translating cutscene creature must interrupt turnleft FF and play WALK instead of skating"
        );
        assert!(anim.queue.is_empty(), "queued stationary turn FF must clear once locomotion starts");
    }
}
