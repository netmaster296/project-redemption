//! Wave 5B (Entry #43 Section 7.7 + Entry #56/#58): `003ebo` Post-Polar Mid-Orbit
//! Telos IV Ascent Skybox, High-Altitude Blue-Ochre Earthshine, Cyan Holo-Bounce Light
//! & Append-Only Holo-Projector Motes.
//!
//! Strictly gated to `003ebo` when `(holocall_active || (PR_TSF_HAIL_DONE == 0 &&
//! 262TEL_Escape_Telos > 0 && 003EBO_BACKGROUND < 8))` so retro late-campaign saves
//! orbiting other planets (`003EBO_BACKGROUND >= 8`) never flash Telos and an active
//! TSF holocall never snaps off mid-conversation, and 100% disabled under
//! `PR_VANILLA_LIGHTING=1`.
//!
//! Design & Engine Invariants (Lane A `43d7978` Stage 0 Skybox GPU Primitives):
//! - Marks `pr_tel_ascent_sky` via `Scene::set_instance_skybox_bg(inst_idx, true)` so
//!   Stage 0 PBR (`PBR_FLAG_SKYBOX`) renders it unfogged, unshadowed, and cleanly behind
//!   `003eboq::Plane06` cockpit glass, toggling visibility via `inst.hidden` &
//!   `Scene::set_item_hidden`.
//! - Hides/restores competing retail `003eboq` `skybox_*`/`warp*` submeshes strictly via
//!   `Scene::set_item_hidden(item_idx, bool)` (zero `Geometry` mutation, zero GPU re-upload,
//!   preserving cockpit glass `Plane06` and outer `sphere` starfield).
//! - Custom dynamic point lights use `owner: usize::MAX` (unowned synthetic atmospheric
//!   lights; zeroed cleanly in-place upon restoration once `PR_TSF_HAIL_DONE != 0`).
//! - Cyan holo-projector rising motes are appended strictly via `scene.emitters.push(...)`
//!   and silenced in-place upon restoration (ZERO `emitters.retain`/`remove`/`clear`!).
//! - Automatically aligns the cyan holo-bounce light & holo-mote anchor to Officer Mei-Lin
//!   Korr (`pr_npc_meilin_korr` / `pr_tsf_holo` / `pr_tsf_korr`) if present in
//!   `scene.instances`, falling back to `pr_ebo_holo_proj`'s optical lens (`EBO_HOLO_LENS_WORLD`).
//! - Bloom-safe ceiling (`<= MAX_ASCENT_EMISSIVE = 0.74`) enforced on every RGB channel.

use std::f32::consts::TAU;
use std::rc::Rc;

use glam::{Vec3, Vec4Swizzles};

use crate::area::{ActiveLighting, ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Geometry, Light, Material, Scene, SceneEmitter};

/// Strict bloom-safe RGB ceiling enforced across all `003ebo` Telos ascent dynamic lights & motes.
pub const MAX_ASCENT_EMISSIVE: f32 = 0.74;

/// Declarative `[[room_replacements]]` resref for the inward-facing mid-orbit Telos IV sky dome.
pub const TELOS_ASCENT_SKY_RESREF: &str = "pr_tel_ascent_sky";

/// Declarative `[[room_replacements]]` resref for the *Ebon Hawk* cockpit comm holo-projector pedestal.
pub const EBO_HOLO_PROJ_RESREF: &str = "pr_ebo_holo_proj";

/// Verified world-space cockpit eye-point center (`003eboq` origin `(47.30, 80.9432, 0.0)` + `[5.40, -1.50, 3.20]`).
pub const EBO_COCKPIT_EYE_WORLD: Vec3 = Vec3::new(52.70, 79.4432, 3.20);

/// Verified world-space forward canopy earthshine light anchor right behind the cockpit viewport glass.
pub const EBO_CANOPY_EARTHSHINE_WORLD: Vec3 = Vec3::new(52.70, 82.80, 3.65);

/// Verified world-space deck anchor of `pr_ebo_holo_proj` (`003ebop` origin `(47.30, 78.80, 0.0)` + `[7.45, 2.55, 1.80]`).
pub const EBO_HOLO_PROJ_WORLD: Vec3 = Vec3::new(54.75, 81.35, 1.80);

/// Top optical cyan emitter lens height above deck (`Z = 1.80 + 1.14 = 2.94 m`).
pub const EBO_HOLO_LENS_WORLD: Vec3 = Vec3::new(54.75, 81.35, 2.94);

/// High-altitude planetary blue-ochre earthshine hemisphere & point-light palette (strictly bloom-safe).
pub const EARTHSHINE_HEMI_SKY: [f32; 3] = [0.28, 0.44, 0.58];
pub const EARTHSHINE_HEMI_GROUND: [f32; 3] = [0.34, 0.23, 0.15];
pub const EARTHSHINE_AMBIENT: [f32; 3] = [0.18, 0.21, 0.25];
pub const EARTHSHINE_DYN_AMBIENT: [f32; 3] = [0.23, 0.25, 0.28];
pub const EARTHSHINE_LIGHT_RGB: Vec3 = Vec3::new(0.46, 0.54, 0.64);
pub const EARTHSHINE_OCHRE_SHIFT: Vec3 = Vec3::new(0.08, -0.02, -0.08);
pub const HOLO_BOUNCE_CYAN_RGB: Vec3 = Vec3::new(0.16, 0.62, 0.72);

const HOLO_MOTE_BIRTHRATE: f32 = 12.0;
const HOLO_MOTE_ALPHA_MID: f32 = 0.42;

/// Returns `true` strictly during the post-Polar-Academy mid-orbit Telos IV ascent aboard the
/// *Ebon Hawk* (`003ebo`):
/// - Always `false` under `PR_VANILLA_LIGHTING=1` or on any module other than `003ebo`.
/// - Active when `holocall_active` is true (so Officer Mei-Lin Korr's TSF orbital hail never
///   snaps off mid-conversation when `PR_TSF_HAIL_DONE` flips to `1`), OR when
///   `tsf_hail_done == 0 && escape_telos > 0 && ebo_bg < 8` (preventing retro late-campaign
///   saves orbiting other planets at `003EBO_BACKGROUND >= 8` from flashing Telos).
#[inline]
pub fn is_telos_ascent_active(
    module: &str,
    tsf_hail_done: i32,
    escape_telos: i32,
    ebo_bg: i32,
    holocall_active: bool,
) -> bool {
    if vanilla_lighting_override_disabled() {
        return false;
    }
    module.trim().eq_ignore_ascii_case("003ebo")
        && (holocall_active || (tsf_hail_done == 0 && escape_telos > 0 && ebo_bg < 8))
}

/// Live runtime state handle returned by [`apply_telos_ascent_atmosphere`], updated each frame by
/// [`update_telos_ascent_atmosphere`], and restored cleanly once `PR_TSF_HAIL_DONE != 0` and
/// the holocall finishes via [`restore_telos_ascent_atmosphere`] or [`sync_telos_ascent_atmosphere`].
#[derive(Clone, Debug, Default)]
pub struct TelosAscentAtmosphereState {
    pub active: bool,
    saved_lighting: Option<ActiveLighting>,
    earthshine_light_idx: Option<usize>,
    holo_light_idx: Option<usize>,
    mote_emitter_idx: Option<usize>,
    mote_anchor_inst: Option<usize>,
    hidden_vanilla_sky_items: Vec<usize>,
    clock_s: f32,
}

impl TelosAscentAtmosphereState {
    /// Index of the custom `owner: usize::MAX` planetary earthshine point light in `scene.lights`.
    pub fn earthshine_light_index(&self) -> Option<usize> {
        self.earthshine_light_idx
    }

    /// Index of the custom `owner: usize::MAX` cyan holo-bounce point light in `scene.lights`.
    pub fn holo_light_index(&self) -> Option<usize> {
        self.holo_light_idx
    }

    /// Index of the strictly append-only cyan holo-projector mote emitter in `scene.emitters`.
    pub fn mote_emitter_index(&self) -> Option<usize> {
        self.mote_emitter_idx
    }

    /// Original pre-ascent `ActiveLighting` snapshot stored for clean post-hail restoration.
    pub fn saved_lighting(&self) -> Option<&ActiveLighting> {
        self.saved_lighting.as_ref()
    }
}

/// Builds a soft circular bloom-safe cyan holo-mote particle texture (zero disk I/O).
fn build_holo_mote_texture(name: &str) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let core = (1.0 - r.clamp(0.0, 1.0)).powf(2.2);
            let off = (y * SZ + x) * 4;
            rgba[off] = 68;
            rgba[off + 1] = 178;
            rgba[off + 2] = 196;
            rgba[off + 3] = (core * 212.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

fn is_resref_match(name: &str, target: &str) -> bool {
    name.trim().eq_ignore_ascii_case(target)
}

fn is_meilin_korr_instance(inst: &crate::scene::Instance) -> bool {
    is_resref_match(&inst.placed.template, "pr_npc_meilin_korr")
        || is_resref_match(&inst.placed.model, "pr_npc_meilin_korr")
        || is_resref_match(&inst.placed.template, "pr_tsf_korr")
        || is_resref_match(&inst.placed.model, "pr_tsf_korr")
        || is_resref_match(&inst.placed.template, "pr_tsf_holo")
        || is_resref_match(&inst.placed.model, "pr_tsf_holo")
        || is_resref_match(&inst.model.name, "pr_npc_meilin_korr")
}

/// Resolves the live world anchor `(lens_origin, bounce_light_pos)` for the cockpit holo-projector.
/// Aligns cleanly with Officer Mei-Lin Korr (`pr_npc_meilin_korr` / `pr_tsf_holo` / `pr_tsf_korr`)
/// if spawned, otherwise uses the verified cockpit `pr_ebo_holo_proj` optical lens coordinates.
fn resolve_holo_anchor(scene: &Scene) -> (Vec3, Vec3) {
    if let Some(inst) = scene
        .instances
        .iter()
        .find(|i| !i.hidden && is_meilin_korr_instance(i))
    {
        let p = inst.base.w_axis.xyz();
        let pos = if p.length_squared() > 1e-4 {
            p
        } else {
            Vec3::from(inst.placed.position)
        };
        return (pos + Vec3::new(0.0, 0.0, 0.20), pos + Vec3::new(0.0, 0.0, 1.15));
    }
    if let Some(inst) = scene.instances.iter().find(|i| {
        !i.hidden
            && (is_resref_match(&i.placed.template, EBO_HOLO_PROJ_RESREF)
                || is_resref_match(&i.placed.model, EBO_HOLO_PROJ_RESREF))
    }) {
        let pos = Vec3::from(inst.placed.position);
        return (pos + Vec3::new(0.0, 0.0, 1.14), pos + Vec3::new(0.0, 0.0, 1.62));
    }
    (EBO_HOLO_LENS_WORLD, EBO_HOLO_LENS_WORLD + Vec3::new(0.0, 0.0, 0.48))
}

/// Flags every `pr_tel_ascent_sky` instance as a Stage 0 PBR skybox (`set_instance_skybox_bg`)
/// and toggles live GPU visibility cleanly via `inst.hidden` & `Scene::set_item_hidden`.
fn set_ascent_sky_visibility(scene: &mut Scene, visible: bool) {
    let mut sky_inst_indices = Vec::new();
    for (idx, inst) in scene.instances.iter_mut().enumerate() {
        if is_resref_match(&inst.placed.template, TELOS_ASCENT_SKY_RESREF)
            || is_resref_match(&inst.placed.model, TELOS_ASCENT_SKY_RESREF)
            || is_resref_match(&inst.model.name, TELOS_ASCENT_SKY_RESREF)
        {
            inst.hidden = !visible;
            sky_inst_indices.push(idx);
        }
    }
    for &inst_idx in &sky_inst_indices {
        scene.set_instance_skybox_bg(inst_idx, true);
    }
    if !sky_inst_indices.is_empty() {
        let mut owned_items = Vec::new();
        for (item_idx, item) in scene.items.iter_mut().enumerate() {
            if sky_inst_indices.contains(&item.instance) {
                item.is_skybox_bg = true;
                item.affected_by_fog = false;
                item.material.receive_sun_shadow = false;
                owned_items.push(item_idx);
            }
        }
        for item_idx in owned_items {
            scene.set_item_hidden(item_idx, !visible);
        }
    }
}

/// Hides competing retail `003eboq` `skybox_*` and `warp*` draw items strictly via
/// `Scene::set_item_hidden(item_idx, true)` while preserving `Plane06` cockpit glass, outer
/// `sphere` starfield, and all baked vertex buffers untouched on the GPU.
fn hide_vanilla_003eboq_skyboxes(scene: &mut Scene, hidden_items: &mut Vec<usize>) {
    if !hidden_items.is_empty() {
        return;
    }
    let mut to_hide = Vec::new();
    for (item_idx, item) in scene.items.iter().enumerate() {
        let Some(inst) = scene.instances.get(item.instance) else {
            continue;
        };
        if !inst.model.name.trim().eq_ignore_ascii_case("003eboq") {
            continue;
        }
        let item_low = item.name.trim().to_ascii_lowercase();
        let node_low = inst
            .model
            .nodes
            .get(item.node)
            .map(|n| n.name.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let is_vanilla_planet = item_low.starts_with("skybox_")
            || node_low.starts_with("skybox_")
            || item_low.starts_with("warp")
            || node_low.starts_with("warp");
        if is_vanilla_planet && !scene.item_hidden(item_idx) {
            to_hide.push(item_idx);
        }
    }
    for item_idx in to_hide {
        scene.set_item_hidden(item_idx, true);
        hidden_items.push(item_idx);
    }
}

/// Restores all retail `003eboq` `skybox_*`/`warp*` items previously hidden via
/// `Scene::set_item_hidden(item_idx, false)`, restoring `hidden_item_count` cleanly.
fn restore_vanilla_003eboq_skyboxes(scene: &mut Scene, hidden_items: &mut Vec<usize>) {
    for item_idx in hidden_items.drain(..) {
        scene.set_item_hidden(item_idx, false);
    }
}

fn push_unowned_point_light(
    scene: &mut Scene,
    position: Vec3,
    rgb: Vec3,
    radius: f32,
    multiplier: f32,
) -> usize {
    let clamped = rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_ASCENT_EMISSIVE));
    let idx = scene.lights.len();
    scene.lights.push(Light {
        position,
        colour: clamped * multiplier,
        plain: clamped,
        radius,
        ambient_only: false,
        lights_objects: radius > 0.0 && clamped != Vec3::ZERO,
        affect_dynamic: true,
        dynamic_type: true,
        shadow: false,
        dyn_type: 1,
        priority: 4,
        fading: false,
        shadow_radius: 0.0,
        vertical: 0.0,
        owner: usize::MAX,
        node: None,
        base: (clamped, radius, multiplier),
        flare_radius: 0.0,
        flares: Vec::new(),
    });
    idx
}

fn append_holo_mote_emitter(scene: &mut Scene, pos: Vec3) -> (usize, usize) {
    const NAME: &str = "__pr_ebo_holo_motes";
    let placed = Placed {
        kind: ObjectKind::Placeable,
        object: None,
        model: NAME.to_string(),
        position: pos.to_array(),
        facing: 0.0,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template: NAME.to_string(),
    };
    let anchor_inst = scene.add_synthetic_item(
        NAME,
        placed,
        Geometry::default(),
        Material::default(),
        false,
        true,
        false,
    );
    let def = EmitterDef {
        update: Update::Fountain,
        render: Render::Normal,
        blend: ParticleBlend::Lighten,
        spawn_type: 0,
        flags: particles::flag::RANDOM,
        grid: (1, 1),
        texture: NAME.to_string(),
        chunk: None,
        two_sided: false,
        looping: true,
        render_order: 2,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    };
    let mut vals = Values::default();
    vals.set(particles::key::BIRTHRATE, &[HOLO_MOTE_BIRTHRATE]);
    vals.set(particles::key::LIFE_EXP, &[2.6]);
    vals.set(particles::key::VELOCITY, &[0.36]);
    vals.set(particles::key::RANDVEL, &[0.10]);
    vals.set(particles::key::GRAV, &[-0.08]);
    vals.set(particles::key::DRAG, &[0.25]);
    vals.set(particles::key::SPREAD, &[0.42]);
    vals.set(particles::key::XSIZE, &[0.22]);
    vals.set(particles::key::YSIZE, &[0.22]);
    vals.set(particles::key::SIZE_START, &[0.018]);
    vals.set(particles::key::SIZE_MID, &[0.032]);
    vals.set(particles::key::SIZE_END, &[0.010]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[HOLO_MOTE_ALPHA_MID]);
    vals.set(particles::key::ALPHA_END, &[0.0]);
    vals.set(particles::key::COLOR_START, &[0.18, 0.64, 0.72]);
    vals.set(particles::key::COLOR_MID, &[0.22, 0.68, 0.74]);
    vals.set(particles::key::COLOR_END, &[0.10, 0.44, 0.60]);

    let emitter_idx = scene.emitters.len();
    scene.emitters.push(SceneEmitter {
        instance: anchor_inst,
        node: 0,
        emitter: Emitter::new(def, vals),
        texture: Some(build_holo_mote_texture(NAME)),
        fogged: false,
        anim_time: None,
        target: None,
    });
    (emitter_idx, anchor_inst)
}

fn set_mote_emitter_active(scene: &mut Scene, emitter_idx: usize, active: bool) {
    let Some(se) = scene.emitters.get_mut(emitter_idx) else {
        return;
    };
    let birth = if active { HOLO_MOTE_BIRTHRATE } else { 0.0 };
    let alpha = if active { HOLO_MOTE_ALPHA_MID } else { 0.0 };
    se.emitter.base.set(particles::key::BIRTHRATE, &[birth]);
    se.emitter.values.set(particles::key::BIRTHRATE, &[birth]);
    se.emitter.base.set(particles::key::ALPHA_MID, &[alpha]);
    se.emitter.values.set(particles::key::ALPHA_MID, &[alpha]);
    if !active {
        se.emitter.particles.clear();
        se.emitter.acc = 0.0;
    }
}

fn apply_earthshine_lighting_override(lighting: &mut ActiveLighting) {
    lighting.hemi_sky = EARTHSHINE_HEMI_SKY;
    lighting.hemi_ground = EARTHSHINE_HEMI_GROUND;
    lighting.ambient = EARTHSHINE_AMBIENT;
    lighting.dyn_ambient = EARTHSHINE_DYN_AMBIENT;
}

/// Initializes the `003ebo` Post-Polar Mid-Orbit Telos IV Ascent atmosphere on area load:
/// - When `active == true` (and inside `003ebo`, with `PR_VANILLA_LIGHTING` disabled):
///   - Snapshots `scene.lighting` for clean restoration once the hail ends.
///   - Blends high-altitude planetary blue-ochre earthshine onto `scene.lighting`.
///   - Shows `pr_tel_ascent_sky` in Stage 0 PBR (`set_instance_skybox_bg(inst_idx, true)`)
///     and hides competing retail `003eboq` `skybox_*` items via `Scene::set_item_hidden`.
///   - Injects two `owner: usize::MAX` point lights (canopy blue-ochre earthshine + cyan holo-bounce).
///   - Appends one subtle rising cyan holo-projector mote emitter strictly via `scene.emitters.push`.
/// - When `active == false`:
///   - Hides `pr_tel_ascent_sky` if present and returns an inactive default state.
pub fn apply_telos_ascent_atmosphere(
    scene: &mut Scene,
    active: bool,
) -> TelosAscentAtmosphereState {
    if vanilla_lighting_override_disabled()
        || !scene.area_module.trim().eq_ignore_ascii_case("003ebo")
    {
        return TelosAscentAtmosphereState::default();
    }

    if !active {
        set_ascent_sky_visibility(scene, false);
        return TelosAscentAtmosphereState::default();
    }

    let mut state = TelosAscentAtmosphereState {
        active: true,
        saved_lighting: Some(scene.lighting.clone()),
        earthshine_light_idx: None,
        holo_light_idx: None,
        mote_emitter_idx: None,
        mote_anchor_inst: None,
        hidden_vanilla_sky_items: Vec::new(),
        clock_s: 0.0,
    };

    // 1. High-altitude blue-ochre planetary earthshine ambient/hemisphere bounce
    apply_earthshine_lighting_override(&mut scene.lighting);

    // 2. Reveal pr_tel_ascent_sky in Stage 0 PBR skybox pass & hide retail 003eboq skyboxes
    set_ascent_sky_visibility(scene, true);
    hide_vanilla_003eboq_skyboxes(scene, &mut state.hidden_vanilla_sky_items);

    // 3. Inject custom `owner: usize::MAX` planetary earthshine + cyan holo-bounce point lights
    let (mote_origin, holo_light_pos) = resolve_holo_anchor(scene);
    state.earthshine_light_idx = Some(push_unowned_point_light(
        scene,
        EBO_CANOPY_EARTHSHINE_WORLD,
        EARTHSHINE_LIGHT_RGB,
        14.0,
        0.92,
    ));
    state.holo_light_idx = Some(push_unowned_point_light(
        scene,
        holo_light_pos,
        HOLO_BOUNCE_CYAN_RGB,
        5.2,
        0.95,
    ));

    // 4. Append subtle rising cyan holo-projector motes (STRICTLY APPEND-ONLY!)
    let (em_idx, anchor_inst) = append_holo_mote_emitter(scene, mote_origin);
    state.mote_emitter_idx = Some(em_idx);
    state.mote_anchor_inst = Some(anchor_inst);

    state
}

/// Cleanly restores `003ebo` to normal ship-interior lighting, hides `pr_tel_ascent_sky`, and
/// un-hides retail `003eboq` `skybox_*` items via `Scene::set_item_hidden(idx, false)` once
/// Officer Mei-Lin Korr's TSF orbital hail concludes (`PR_TSF_HAIL_DONE != 0`).
/// Preserves all `scene.lights` and `scene.emitters` indices (zero `retain`/`remove`/`clear`!).
pub fn restore_telos_ascent_atmosphere(
    state: &mut TelosAscentAtmosphereState,
    scene: &mut Scene,
) {
    if let Some(saved) = state.saved_lighting.take() {
        scene.lighting = saved;
    }
    set_ascent_sky_visibility(scene, false);
    restore_vanilla_003eboq_skyboxes(scene, &mut state.hidden_vanilla_sky_items);

    for light_idx in [state.earthshine_light_idx, state.holo_light_idx]
        .into_iter()
        .flatten()
    {
        if let Some(l) = scene.lights.get_mut(light_idx) {
            l.colour = Vec3::ZERO;
            l.plain = Vec3::ZERO;
            l.radius = 0.0;
            l.lights_objects = false;
        }
    }
    if let Some(em_idx) = state.mote_emitter_idx {
        set_mote_emitter_active(scene, em_idx, false);
    }
    state.active = false;
}

/// Synchronizes live `TelosAscentAtmosphereState` with an updated `active` flag (e.g., when
/// `PR_TSF_HAIL_DONE` transitions `0 -> 1` and the TSF holocall ends mid-module on `003ebo`).
pub fn sync_telos_ascent_atmosphere(
    state: &mut TelosAscentAtmosphereState,
    scene: &mut Scene,
    active: bool,
) {
    if vanilla_lighting_override_disabled()
        || !scene.area_module.trim().eq_ignore_ascii_case("003ebo")
    {
        if state.active {
            restore_telos_ascent_atmosphere(state, scene);
        }
        return;
    }
    if state.active && !active {
        restore_telos_ascent_atmosphere(state, scene);
    } else if !state.active && active {
        if state.earthshine_light_idx.is_some()
            && state.holo_light_idx.is_some()
            && state.mote_emitter_idx.is_some()
        {
            state.saved_lighting = Some(scene.lighting.clone());
            apply_earthshine_lighting_override(&mut scene.lighting);
            set_ascent_sky_visibility(scene, true);
            hide_vanilla_003eboq_skyboxes(scene, &mut state.hidden_vanilla_sky_items);
            if let Some(idx) = state.earthshine_light_idx
                && let Some(l) = scene.lights.get_mut(idx)
            {
                let c = EARTHSHINE_LIGHT_RGB.clamp(Vec3::ZERO, Vec3::splat(MAX_ASCENT_EMISSIVE));
                l.colour = c * 0.92;
                l.plain = c;
                l.radius = 14.0;
                l.lights_objects = true;
            }
            if let Some(idx) = state.holo_light_idx
                && let Some(l) = scene.lights.get_mut(idx)
            {
                let c = HOLO_BOUNCE_CYAN_RGB.clamp(Vec3::ZERO, Vec3::splat(MAX_ASCENT_EMISSIVE));
                l.colour = c * 0.95;
                l.plain = c;
                l.radius = 5.2;
                l.lights_objects = true;
            }
            if let Some(em_idx) = state.mote_emitter_idx {
                set_mote_emitter_active(scene, em_idx, true);
            }
            state.active = true;
        } else {
            *state = apply_telos_ascent_atmosphere(scene, true);
        }
    }
}

/// Per-frame zero-allocation animation stepping high-altitude planetary blue-ochre earthshine
/// roll modulation, subtle hologram scanline cyan bounce flicker, and live alignment to
/// `pr_npc_meilin_korr` / `pr_tsf_holo` / `pr_ebo_holo_proj`.
pub fn update_telos_ascent_atmosphere(
    state: &mut TelosAscentAtmosphereState,
    scene: &mut Scene,
    dt: f32,
) {
    if !state.active
        || vanilla_lighting_override_disabled()
        || !scene.area_module.trim().eq_ignore_ascii_case("003ebo")
    {
        return;
    }
    let dt = dt.clamp(0.0, 0.25);
    state.clock_s += dt;
    let t = state.clock_s;

    let (mote_origin, holo_light_pos) = resolve_holo_anchor(scene);

    // 1. Subtle orbital climb earthshine shift between pale cerulean limb and warm Telos ochre bounce
    if let Some(idx) = state.earthshine_light_idx
        && let Some(l) = scene.lights.get_mut(idx)
    {
        let slow_roll = (t * 0.14 * TAU).sin();
        let rgb = (EARTHSHINE_LIGHT_RGB + EARTHSHINE_OCHRE_SHIFT * slow_roll)
            .clamp(Vec3::ZERO, Vec3::splat(MAX_ASCENT_EMISSIVE));
        let mult = (0.90 + 0.06 * (t * 0.21 * TAU).cos()).clamp(0.75, 1.00);
        l.position = EBO_CANOPY_EARTHSHINE_WORLD;
        l.plain = rgb;
        l.colour = rgb * mult;
        l.radius = 14.0;
        l.lights_objects = true;
    }

    // 2. Crisp Star Wars comm hologram cyan scanline bounce flicker (strictly bloom-safe!)
    if let Some(idx) = state.holo_light_idx
        && let Some(l) = scene.lights.get_mut(idx)
    {
        let carrier = (t * 1.65 * TAU).sin() * 0.06 + (t * 4.30 * TAU).sin() * 0.035;
        let mult = (0.92 + carrier).clamp(0.72, 1.04);
        let rgb = HOLO_BOUNCE_CYAN_RGB.clamp(Vec3::ZERO, Vec3::splat(MAX_ASCENT_EMISSIVE));
        l.position = holo_light_pos;
        l.plain = rgb;
        l.colour = rgb * mult;
        l.radius = 5.2 * (1.0 + carrier * 0.35);
        l.lights_objects = true;
    }

    // 3. Keep append-only holo-mote anchor aligned to Mei-Lin Korr or pr_ebo_holo_proj lens
    if let Some(anchor_idx) = state.mote_anchor_inst {
        scene.set_transform(anchor_idx, mote_origin, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn ascent_activation_gate_guards_retro_saves_and_active_holocall() {
        if vanilla_lighting_override_disabled() {
            assert!(!is_telos_ascent_active("003ebo", 0, 1, 2, false));
            assert!(!is_telos_ascent_active("003ebo", 1, 1, 8, true));
            return;
        }
        // Active immediately post-Polar ascent while orbiting Telos (ebo_bg < 8)
        assert!(is_telos_ascent_active("003ebo", 0, 1, 0, false));
        assert!(is_telos_ascent_active("003EBO", 0, 2, 7, false));
        // Active mid-conversation during holocall even after PR_TSF_HAIL_DONE flips to 1 or ebo_bg >= 8
        assert!(is_telos_ascent_active("003ebo", 1, 1, 2, true));
        assert!(is_telos_ascent_active("003ebo", 1, 1, 8, true));
        // Inactive on retro late-campaign saves orbiting other planets (003EBO_BACKGROUND >= 8)
        assert!(!is_telos_ascent_active("003ebo", 0, 1, 8, false));
        assert!(!is_telos_ascent_active("003ebo", 0, 1, 10, false));
        // Inactive once PR_TSF_HAIL_DONE != 0 and holocall has ended
        assert!(!is_telos_ascent_active("003ebo", 1, 1, 2, false));
        assert!(!is_telos_ascent_active("003ebo", 2, 1, 2, false));
        // Inactive pre-Polar escape (262TEL_Escape_Telos == 0)
        assert!(!is_telos_ascent_active("003ebo", 0, 0, 0, false));
        assert!(!is_telos_ascent_active("003ebo", 0, -1, 0, false));
        // Inactive on all non-003ebo modules even if holocall_active is true
        for other in ["201tel", "202tel", "231tel", "261tel", "262tel", "004ebo", ""] {
            assert!(
                !is_telos_ascent_active(other, 0, 1, 2, false),
                "{other} must never activate telos ascent"
            );
            assert!(
                !is_telos_ascent_active(other, 0, 1, 2, true),
                "{other} must never activate telos ascent during holocall"
            );
        }
    }

    #[test]
    fn apply_update_and_restore_manage_stage0_skybox_lights_emitters_and_lighting() {
        let mut scene = Scene::blank();
        scene.area_module = "003ebo".to_string();
        let orig_lighting = scene.lighting.clone();

        // Seed a pre-existing emitter to guarantee strictly append-only scene.emitters invariant!
        let (pre_em, _) = append_holo_mote_emitter(&mut scene, Vec3::ZERO);
        assert_eq!(pre_em, 0);

        // Seed a zero-geometry [[room_replacements]] PBR anchor (exact env_overhaul.rs path)
        // AND a DrawItem-backed instance so both Stage 0 skybox & set_item_hidden paths are verified.
        let sky_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: TELOS_ASCENT_SKY_RESREF.to_string(),
            position: EBO_COCKPIT_EYE_WORLD.to_array(),
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: TELOS_ASCENT_SKY_RESREF.to_string(),
        };
        let sky_inst = scene.add_synthetic_item(
            TELOS_ASCENT_SKY_RESREF,
            sky_placed.clone(),
            Geometry::default(),
            Material::default(),
            false,
            true,
            true,
        );
        let sky_mesh_inst = scene.add_synthetic_item(
            TELOS_ASCENT_SKY_RESREF,
            sky_placed,
            Geometry {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uv0: vec![[0.0, 0.0]; 3],
                uv1: vec![[0.0, 0.0]; 3],
                indices: vec![0, 1, 2],
            },
            Material::default(),
            false,
            true,
            true,
        );
        let sky_item_idx = scene
            .items
            .iter()
            .position(|it| it.instance == sky_mesh_inst)
            .expect("DrawItem-backed skybox item");

        let mut state = apply_telos_ascent_atmosphere(&mut scene, true);
        if vanilla_lighting_override_disabled() {
            assert!(!state.active);
            assert_eq!(scene.lighting, orig_lighting);
            assert!(scene.lights.is_empty());
            assert_eq!(scene.emitters.len(), 1);
            return;
        }
        assert!(state.active);
        assert!(
            !scene.instances[sky_inst].hidden,
            "zero-geometry pr_tel_ascent_sky PBR anchor must be visible while active"
        );
        assert!(
            scene.instance_is_skybox_bg(sky_inst),
            "zero-geometry pr_tel_ascent_sky PBR anchor must be flagged Stage 0 via set_instance_skybox_bg"
        );
        assert!(
            !scene.instance_affected_by_fog(sky_inst),
            "Stage 0 skybox dome must never be fogged"
        );
        assert!(scene.instance_is_skybox_bg(sky_mesh_inst));
        assert!(!scene.item_hidden(sky_item_idx));
        assert_eq!(scene.lighting.hemi_sky, EARTHSHINE_HEMI_SKY);
        assert_eq!(scene.lighting.hemi_ground, EARTHSHINE_HEMI_GROUND);
        assert_eq!(scene.emitters.len(), 2, "must append cleanly after pre-existing emitter");
        assert_eq!(state.mote_emitter_index(), Some(1));

        // Verify both custom point lights use owner == usize::MAX and stay bloom-safe!
        let es_idx = state.earthshine_light_index().expect("earthshine light");
        let hl_idx = state.holo_light_index().expect("holo light");
        assert_eq!(scene.lights[es_idx].owner, usize::MAX);
        assert_eq!(scene.lights[hl_idx].owner, usize::MAX);
        assert!(scene.lights[es_idx].lights_objects);
        assert!(scene.lights[hl_idx].lights_objects);
        assert!(scene.lights[es_idx].plain.max_element() <= MAX_ASCENT_EMISSIVE + 1e-5);
        assert!(scene.lights[hl_idx].plain.max_element() <= MAX_ASCENT_EMISSIVE + 1e-5);

        // Step animation and verify smooth modulation & bloom-safe clamp
        let before_hl = scene.lights[hl_idx].colour;
        update_telos_ascent_atmosphere(&mut state, &mut scene, 0.12);
        let after_hl = scene.lights[hl_idx].colour;
        assert_ne!(before_hl, after_hl, "holo bounce light must shimmer smoothly over time");
        assert!(scene.lights[hl_idx].plain.max_element() <= MAX_ASCENT_EMISSIVE + 1e-5);
        assert!(scene.lights[es_idx].plain.max_element() <= MAX_ASCENT_EMISSIVE + 1e-5);

        // Restore cleanly once hail concludes via sync_telos_ascent_atmosphere(..., false)
        sync_telos_ascent_atmosphere(&mut state, &mut scene, false);
        assert!(!state.active);
        assert!(scene.instances[sky_inst].hidden, "pr_tel_ascent_sky anchor must hide after hail clears");
        assert!(scene.instances[sky_mesh_inst].hidden);
        assert!(scene.item_hidden(sky_item_idx), "sky draw item must hide via set_item_hidden");
        assert_eq!(scene.lighting, orig_lighting, "original 003ebo lighting must restore bit-for-bit");
        assert_eq!(scene.emitters.len(), 2, "scene.emitters must NEVER shrink on restore");
        assert_eq!(scene.lights[es_idx].radius, 0.0);
        assert_eq!(scene.lights[hl_idx].radius, 0.0);
        assert!(!scene.lights[es_idx].lights_objects);
        assert!(!scene.lights[hl_idx].lights_objects);
        assert_eq!(
            scene.emitters[1].emitter.values.get(particles::key::BIRTHRATE),
            0.0,
            "mote emitter must silence in-place on restore"
        );
    }

    #[test]
    fn holo_light_aligns_automatically_with_meilin_korr_and_pr_tsf_holo() {
        for tpl in ["pr_npc_meilin_korr", "pr_tsf_holo"] {
            let mut scene = Scene::blank();
            scene.area_module = "003ebo".to_string();
            let korr_pos = [54.75, 81.35, 2.94];
            let placed = Placed {
                kind: ObjectKind::Creature,
                object: None,
                model: tpl.to_string(),
                position: korr_pos,
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: tpl.to_string(),
            };
            let _ = scene.add_synthetic_item(
                tpl,
                placed,
                Geometry::default(),
                Material::default(),
                false,
                true,
                false,
            );
            let state = apply_telos_ascent_atmosphere(&mut scene, true);
            if vanilla_lighting_override_disabled() {
                assert!(!state.active);
                assert!(scene.lights.is_empty());
                return;
            }
            let hl_idx = state.holo_light_index().expect("holo light");
            let p = scene.lights[hl_idx].position;
            assert!((p.x - korr_pos[0]).abs() < 1e-3, "x mismatch for {tpl}");
            assert!((p.y - korr_pos[1]).abs() < 1e-3, "y mismatch for {tpl}");
            assert!((p.z - (korr_pos[2] + 1.15)).abs() < 1e-3, "z mismatch for {tpl}");
        }
    }

    #[test]
    fn vanilla_003eboq_skyboxes_hide_via_set_item_hidden_preserving_plane06_and_geometry() {
        let mut scene = Scene::blank();
        scene.area_module = "003ebo".to_string();
        let make_node = |idx: u16, name: &str| tsl_formats::mdl::Node {
            flags: tsl_formats::mdl::NODE_HEADER,
            supernode: 0,
            name_index: idx,
            name: name.to_string(),
            parent: None,
            children: Vec::new(),
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            controllers: Vec::new(),
            part: tsl_formats::mdl::Part::None,
        };
        let room_mdl = Rc::new(tsl_formats::mdl::Model {
            game: tsl_formats::mdl::Game::Kotor2,
            function_pointers: tsl_formats::mdl::Game::KOTOR2_MODEL,
            name: "003eboq".to_string(),
            classification: 0,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: 2,
            child_model_count: 0,
            bounding_box: [[-50.0; 3], [50.0; 3]],
            radius: 50.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: vec!["skybox_262TEL".to_string(), "Plane06".to_string()],
            nodes: vec![make_node(0, "skybox_262TEL"), make_node(1, "Plane06")],
            animations: Vec::new(),
        });
        let room_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "003eboq".to_string(),
            position: [47.3, 80.9432, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "003eboq".to_string(),
        };
        let room_idx = scene.add_instance_for_test(room_mdl, room_placed, None, false);
        let tri = || {
            Rc::new(Geometry {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uv0: vec![[0.0, 0.0]; 3],
                uv1: vec![[0.0, 0.0]; 3],
                indices: vec![0, 1, 2],
            })
        };
        for (node, name) in [(0, "skybox_262TEL"), (1, "Plane06")] {
            scene.items.push(crate::scene::DrawItem {
                instance: room_idx,
                node,
                name: name.to_string(),
                geometry: tri(),
                skin: None,
                material: Material::default(),
                is_object: false,
                tweak: None,
                affected_by_fog: true,
                grass: None,
                dangly: None,
                is_skybox_bg: false,
            });
        }

        let mut state = apply_telos_ascent_atmosphere(&mut scene, true);
        if vanilla_lighting_override_disabled() {
            assert!(!state.active);
            assert!(!scene.item_hidden(0));
            assert!(!scene.item_hidden(1));
            return;
        }
        assert!(
            scene.item_hidden(0),
            "vanilla 003eboq skybox_262TEL must hide via Scene::set_item_hidden"
        );
        assert_eq!(
            scene.items[0].geometry.positions.len(),
            3,
            "baked GPU geometry must remain untouched (zero Geometry::default swap)"
        );
        assert!(
            !scene.item_hidden(1),
            "cockpit viewport glass Plane06 must remain visible"
        );
        assert_eq!(scene.hidden_item_count(), 1);

        restore_telos_ascent_atmosphere(&mut state, &mut scene);
        assert!(!scene.item_hidden(0), "vanilla skybox_262TEL must restore via set_item_hidden");
        assert!(!scene.item_hidden(1));
        assert_eq!(
            scene.hidden_item_count(),
            0,
            "hidden_item_count must return cleanly to 0 for O(1) GPU short-circuit"
        );
    }

    #[test]
    fn inactive_or_non_003ebo_scene_makes_zero_mutations() {
        let mut other = Scene::blank();
        other.area_module = "262tel".to_string();
        let st = apply_telos_ascent_atmosphere(&mut other, true);
        assert!(!st.active);
        assert!(other.lights.is_empty());
        assert!(other.emitters.is_empty());

        let mut inactive = Scene::blank();
        inactive.area_module = "003ebo".to_string();
        let st2 = apply_telos_ascent_atmosphere(&mut inactive, false);
        assert!(!st2.active);
        assert!(inactive.lights.is_empty());
        assert!(inactive.emitters.is_empty());
    }

    #[test]
    fn fragment_toml_and_source_satisfy_ascii_append_only_and_parser_roundtrip() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest_dir.parent().unwrap().parent().unwrap();
        let toml_path = repo_root
            .join("tools")
            .join("assets")
            .join("telos_ascent_skybox_fragment.toml");
        let toml_src = std::fs::read_to_string(&toml_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", toml_path.display()));

        assert!(
            toml_src.bytes().all(|b| b.is_ascii()),
            "telos_ascent_skybox_fragment.toml must be strictly pure ASCII"
        );
        let rs_src = include_str!("telos_ascent_skybox.rs");
        assert!(
            rs_src.bytes().all(|b| b.is_ascii()),
            "telos_ascent_skybox.rs must be strictly pure ASCII"
        );
        let prod_src = rs_src.split("#[cfg(test)]").next().unwrap_or(rs_src);
        for forbidden in [
            concat!("emitters.", "retain"),
            concat!("emitters.", "remove"),
            concat!("emitters.", "clear"),
        ] {
            assert!(
                prod_src
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("//"))
                    .all(|l| !l.contains(forbidden)),
                "production code must never call {forbidden}"
            );
        }

        // Verify real committed pack GLBs load via GlbAsset::load & POT PNG carries valid 1024x1024 IHDR
        let pack_dir = repo_root.join("pack");
        for glb_name in ["pr_tel_ascent_sky.glb", "pr_ebo_holo_proj.glb"] {
            let p = pack_dir.join("models").join(glb_name);
            assert!(p.is_file(), "missing real repo GLB {}", p.display());
            let asset = crate::redeemed_glb::GlbAsset::load(&p)
                .unwrap_or_else(|e| panic!("GlbAsset::load failed on {glb_name}: {e}"));
            assert!(asset.odyssey_z_up, "{glb_name} must declare extras.odyssey_z_up == true");
            assert!(!asset.primitives.is_empty(), "{glb_name} must contain non-empty primitives");
        }
        let sky_png = pack_dir.join("textures").join("pr_tel_ascent_sky.png");
        let png_bytes = std::fs::read(&sky_png)
            .unwrap_or_else(|e| panic!("missing real repo PNG {}: {e}", sky_png.display()));
        assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n", "pr_tel_ascent_sky.png must be a valid PNG");
        let pw = u32::from_be_bytes([png_bytes[16], png_bytes[17], png_bytes[18], png_bytes[19]]);
        let ph = u32::from_be_bytes([png_bytes[20], png_bytes[21], png_bytes[22], png_bytes[23]]);
        assert_eq!((pw, ph), (1024, 1024), "pr_tel_ascent_sky.png must be 1024x1024 POT");

        let parsed = crate::env_overhaul::parse_room_replacements_toml(&toml_src, &pack_dir);
        assert_eq!(parsed.len(), 2, "expected pr_tel_ascent_sky and pr_ebo_holo_proj entries");
        assert_eq!(parsed[0].resref, TELOS_ASCENT_SKY_RESREF);
        assert_eq!(parsed[0].room.as_deref(), Some("003eboq"));
        assert_eq!(parsed[0].modules, vec!["003ebo"]);
        assert_eq!(parsed[1].resref, EBO_HOLO_PROJ_RESREF);
        assert_eq!(parsed[1].room.as_deref(), Some("003ebop"));
        assert_eq!(parsed[1].modules, vec!["003ebo"]);
        assert_eq!(parsed[1].colliders.len(), 1);
    }
}
