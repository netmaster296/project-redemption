//! Telos Polar Plateau (`261tel`) Real-Time Snow Accumulation & Force Disturbance Subsystem.
//!
//! Delivers two atmospheric polar systems driven automatically on `261tel` via `weather.rs`:
//! 1. **Real-Time Model Snow Accumulation (`PolarSnowClass` + `polar_snow_draw_params`):**
//!    - Tracks progressive per-instance outdoor snow accumulation on the Exile, party members
//!      (body/shoulders/robes, attached heads/hair on `headhook`, and headgear/helmets on
//!      `GoggleHook`), and patrolling **HK-50 Assassination Droids** (`HK501..HK503`, `P_HK47`).
//!    - HK-50s start pre-frosted (`0.80..0.94`) from patrolling outdoors in the blizzard, while
//!      the newly crashed Exile & party begin with a fresh crash-exit dusting (`0.24`) and build
//!      realistic snow accumulation over time outdoors (gently shedding if sheltered).
//!    - Strictly suppresses snow outside `261tel`, inside `261telf` shuttle crash interior
//!      (`x > 500 m`), inside `"The White Silence"` Polar Vision (`z > 90 m`), on pitch-black
//!      `pr_261_shadow`, on skyboxes/lightsabers, and when `PR_VANILLA_LIGHTING=1`.
//!    - Ships an exact 1:1 CPU reference evaluator (`eval_polar_snow_surface`) matching our WGSL
//!      functions in `skin_vp.wgsl` (and the shared snippet for `shader.wgsl` / `redeemed_pbr.wgsl`):
//!      directional sunlit-vs-glacial-shadow snow shading, triplanar clumping, anatomical face
//!      protection (zero chalk washout over eyes/skin!), icy Fresnel frost rim, and bloom-safe
//!      micro-crystalline snow sparkles.
//! 2. **Atmospheric Force Disturbance (`PolarForceDisturbance`):**
//!    - Spawns and animates haunting, lore-accurate Force anomaly visuals near the hidden Polar
//!      Academy glacier threshold (`[-14.0, -52.2, 18.11]`, framing the secluded south portal
//!      without obstructing the walkable alcove) and sympathetically around `"The White Silence"`
//!      eastern snow ridge rift (`[42.0, 24.0, 17.533]`) once `pr_261_rift` materializes:
//!      - 16 faceted levitating glacial ice shards silently orbiting against gravity
//!      - 12 ascending anti-gravity crystalline snow motes spiraling upward through the blizzard
//!      - 3 gossamer radially-feathered silver-blue Force-echo shimmer rings pulsing quietly from
//!        beneath the glacier crust (restrained atmospheric opacity -- NEVER gaudy neon!)
//!      - Proximity-gated, long-cooldown haunting low-frequency Force resonance audio cues using
//!        verified retail `sounds.bif` resrefs (`as_ot_tombvox_03`, `amb_cavewind_01..03`).

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use glam::{Mat4, Quat, Vec3, Vec4Swizzles};

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Blend, Geometry, Material, Scene};

/// `261tel` hidden Polar Academy south-facing glacier threshold anchor (verified walkmesh-safe
/// approach directly outside `hut2`'s walkable recessed alcove `Y=[-49.12, -47.49]`).
pub const POLAR_ACADEMY_DISTURBANCE_ANCHOR: Vec3 = Vec3::new(-14.00, -52.20, 18.11);

/// Secondary disturbance anchor matching `tsl_sim::polar_vision::POLAR_RIFT_POS` on the secluded
/// eastern snow ridge (activates automatically once all 3 HK-50s fall and `pr_261_rift` spawns).
pub const POLAR_RIDGE_RIFT_ANCHOR: Vec3 = Vec3::new(42.00, 24.00, 17.533);

/// World-X threshold separating `261telf` (shuttle crash interior cutscene room at `X=[852..857]`,
/// which lacks `DisableWeather=1` in vanilla `261tel.are`) from the outdoor Polar Plateau `261teld`.
pub const POLAR_CRASH_INTERIOR_X_MIN: f32 = 500.0;

/// World-Z threshold separating `"The White Silence"` Polar Vision arena (`[400, 400, 120]`) from
/// the outdoor Polar Plateau (`Z=[17..22]`).
pub const POLAR_VISION_Z_MIN: f32 = 90.0;

/// Verified retail `sounds.bif` haunting Force & sub-glacial resonance audio cues for `261tel`.
pub const POLAR_FORCE_RESONANCE_SOUNDS: [&str; 4] = [
    "as_ot_tombvox_03",
    "amb_cavewind_01",
    "amb_cavewind_02",
    "amb_cavewind_03",
];

/// Verified retail `sounds.bif` Arctic blizzard wind gust cues for `261tel`.
pub const POLAR_WIND_GUST_SOUNDS: [&str; 3] = [
    "amb_windgust_01",
    "amb_windgust_02",
    "amb_windgust_03",
];

/// Surface snow classification passed in `polar_snow.y` to `skin_vp.wgsl` / `shader.wgsl` /
/// `redeemed_pbr.wgsl`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PolarSnowClass {
    /// Disabled (non-`261tel`, indoor/vision, shadow apparition, skybox, lightsaber, VFX).
    #[default]
    None = 0,
    /// Humanoid/alien body, shoulders, cloak, robes & armor (height-biased upper mantle).
    HumanBody = 1,
    /// Attached head & hair mesh (`headhook`): hairline/crown biased, strictly sparing face/eyes.
    HeadAndHair = 2,
    /// Attached headgear, helmets, visors, masks & circlets (`GoggleHook`): crisp top frost cap.
    Headgear = 3,
    /// HK-50 (and HK-47) assassination droids: pre-frosted chassis dome, shoulders, collar & brow.
    Hk50Droid = 4,
    /// Exposed polar exterior props / hidden Academy portal surround (`pr_tel_polar_*`).
    PolarProp = 5,
}

impl PolarSnowClass {
    #[inline]
    pub const fn code(self) -> f32 {
        (self as u8) as f32
    }

    #[inline]
    pub const fn initial_accumulation(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::HumanBody => 0.26,
            Self::HeadAndHair => 0.36,
            Self::Headgear => 0.44,
            // HK-50s have already been lying in ambush out in the polar snowstorm.
            Self::Hk50Droid => 0.84,
            Self::PolarProp => 0.76,
        }
    }

    #[inline]
    pub const fn max_accumulation(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::HumanBody => 0.82,
            Self::HeadAndHair => 0.88,
            Self::Headgear => 0.90,
            Self::Hk50Droid => 0.94,
            Self::PolarProp => 0.88,
        }
    }

    #[inline]
    pub const fn accumulation_rate_per_sec(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::HumanBody => 0.048,
            Self::HeadAndHair => 0.056,
            Self::Headgear => 0.058,
            Self::Hk50Droid => 0.012,
            Self::PolarProp => 0.010,
        }
    }

    #[inline]
    pub const fn frost_rim_weight(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::HumanBody => 0.55,
            Self::HeadAndHair => 0.68,
            Self::Headgear => 0.85,
            Self::Hk50Droid => 0.95,
            Self::PolarProp => 0.70,
        }
    }
}

/// Returns `true` when `module` is the Telos Polar Plateau (`261tel`).
#[inline]
pub fn is_polar_plateau_module(module: &str) -> bool {
    module.trim().eq_ignore_ascii_case("261tel")
}

/// Returns `true` when `pos` lies inside an excluded non-outdoor `261tel` sub-zone
/// (`261telf` shuttle crash interior at `X > 500` or `"The White Silence"` Polar Vision at `Z > 90`).
#[inline]
pub fn is_polar_snow_excluded_position(pos: Vec3) -> bool {
    pos.x > POLAR_CRASH_INTERIOR_X_MIN || pos.z > POLAR_VISION_Z_MIN
}

/// Returns `true` if a model/template/texture string names an HK-50 (or HK-47) assassin droid.
pub fn is_hk50_identity(model: &str, template: &str, texture: Option<&str>) -> bool {
    let check = |s: &str| {
        let low = s.trim().to_ascii_lowercase();
        low.starts_with("n_hk50")
            || low.starts_with("hk50")
            || low.starts_with("c_hk50")
            || low.starts_with("c_drdassassin")
            || low == "p_hk47"
            || low.starts_with("p_hk47_")
            || low.starts_with("p_hk50")
    };
    check(model) || check(template) || texture.is_some_and(check)
}

/// Returns `true` if a model name is a lightsaber or handheld weapon that should never collect snow.
fn is_handheld_weapon_model(model: &str) -> bool {
    let low = model.trim().to_ascii_lowercase();
    low.starts_with("w_") || low.starts_with("g_w_") || low.contains("lghtsbr") || low.contains("saber")
}

/// Returns `true` if a model name is an attached head mesh (`pmh*`, `pfh*`, `p_*h`, `n_*h`).
fn is_head_model_name(model: &str) -> bool {
    let low = model.trim().to_ascii_lowercase();
    low.starts_with("pmh")
        || low.starts_with("pfh")
        || (low.ends_with('h') && (low.starts_with("p_") || low.starts_with("n_")))
}

/// Returns `true` if a model name is headgear/helmet/visor/mask/circlet (`i_mask*`, `i_head*`, etc.).
fn is_headgear_model_name(model: &str) -> bool {
    let low = model.trim().to_ascii_lowercase();
    low.starts_with("i_mask")
        || low.starts_with("i_head")
        || low.starts_with("i_circ")
        || low.starts_with("i_helm")
        || low.starts_with("i_visor")
        || low.starts_with("i_gogg")
        || low.starts_with("g_i_mask")
}

/// Resolves the [`PolarSnowClass`] for `scene.instances[inst_idx]`.
///
/// Handles:
/// - Root creatures (Exile, Bao-Dur, party members -> `HumanBody`; HK-50s -> `Hk50Droid`).
/// - Attached heads on `headhook` -> `HeadAndHair` (strictly preserving HK-50s as `Hk50Droid`).
/// - Attached headgear/helmets/masks on `GoggleHook` -> `Headgear`.
/// - Exposed polar exterior props (`pr_tel_polar_*`) -> `PolarProp`.
/// - Strict exclusion of non-`261tel`, `PR_VANILLA_LIGHTING=1`, `pr_261_shadow`, `pr_261_snow`,
///   `261telf` (`x > 500`), Polar Vision (`z > 90`), skyboxes, and handheld weapons.
pub fn classify_instance_snow(
    scene: &Scene,
    inst_idx: usize,
    is_head_mesh: bool,
) -> PolarSnowClass {
    if vanilla_lighting_override_disabled() || !is_polar_plateau_module(&scene.area_module) {
        return PolarSnowClass::None;
    }
    let Some(inst) = scene.instances.get(inst_idx) else {
        return PolarSnowClass::None;
    };
    if inst.hidden || inst.model.name.starts_with("__pr_") {
        return PolarSnowClass::None;
    }

    let top_idx = scene.top_instance(inst_idx);
    let top_inst = scene.instances.get(top_idx).unwrap_or(inst);

    // Protect pitch-black `pr_261_shadow` apparition and elevated Polar Vision snowscape!
    if top_inst.placed.template.eq_ignore_ascii_case("pr_261_shadow")
        || top_inst.placed.template.eq_ignore_ascii_case("pr_261_snow")
        || inst.placed.template.eq_ignore_ascii_case("pr_261_shadow")
        || inst.placed.template.eq_ignore_ascii_case("pr_261_snow")
    {
        return PolarSnowClass::None;
    }

    let world_pos = top_inst.base.w_axis.truncate();
    if is_polar_snow_excluded_position(world_pos) {
        return PolarSnowClass::None;
    }

    // Exposed outdoor polar architectural props (e.g. hidden Academy glacier door surround).
    let tmpl_low = inst.placed.template.trim().to_ascii_lowercase();
    let mdl_low = inst.model.name.trim().to_ascii_lowercase();
    if inst.placed.kind == ObjectKind::Placeable
        && (tmpl_low.starts_with("pr_tel_polar_") || mdl_low.starts_with("pr_tel_polar_"))
    {
        return PolarSnowClass::PolarProp;
    }

    // Handheld weapons / lightsabers never collect snow.
    if inst.placed.kind == ObjectKind::Item
        && (is_handheld_weapon_model(&inst.model.name) || is_handheld_weapon_model(&inst.placed.model))
    {
        return PolarSnowClass::None;
    }

    // Check if attached to a head's `GoggleHook` (headgear/helmet/visor/mask!).
    if let Some((parent_idx, node_idx)) = inst.attach
        && let Some(parent) = scene.instances.get(parent_idx)
        && let Some(hook_node) = parent.model.nodes.get(node_idx)
    {
        let hook = hook_node.name.trim();
        if hook.eq_ignore_ascii_case(crate::dress::GOGGLE_HOOK) {
            return PolarSnowClass::Headgear;
        }
        if hook.eq_ignore_ascii_case("headhook") {
            if is_hk50_identity(
                &top_inst.model.name,
                &top_inst.placed.template,
                top_inst.placed.texture.as_deref(),
            ) {
                return PolarSnowClass::Hk50Droid;
            }
            return PolarSnowClass::HeadAndHair;
        }
    }

    if inst.placed.kind == ObjectKind::Item {
        if is_headgear_model_name(&inst.model.name) || is_headgear_model_name(&inst.placed.model) {
            return PolarSnowClass::Headgear;
        }
        return PolarSnowClass::None;
    }

    if inst.placed.kind != ObjectKind::Creature {
        return PolarSnowClass::None;
    }

    if is_hk50_identity(
        &top_inst.model.name,
        &top_inst.placed.template,
        top_inst.placed.texture.as_deref(),
    ) || is_hk50_identity(
        &inst.model.name,
        &inst.placed.template,
        inst.placed.texture.as_deref(),
    ) {
        return PolarSnowClass::Hk50Droid;
    }

    if is_head_mesh
        || inst.trauma.is_head > 0.5
        || is_head_model_name(&inst.model.name)
        || is_head_model_name(&inst.placed.model)
    {
        return PolarSnowClass::HeadAndHair;
    }

    PolarSnowClass::HumanBody
}

// ============================================================================
// 1. Live Per-Instance Snow Accumulation & Disturbance Runtime
// ============================================================================

#[derive(Clone, Debug)]
struct ShardOrbit {
    instance_idx: usize,
    item_idx: usize,
    anchor: Vec3,
    radius: f32,
    base_height: f32,
    orbit_speed: f32,
    phase: f32,
    bob_amp: f32,
    bob_freq: f32,
    tumble_axis: Vec3,
    tumble_speed: f32,
    scale: Vec3,
    ridge_only: bool,
}

#[derive(Clone, Debug)]
struct MoteAscent {
    instance_idx: usize,
    item_idx: usize,
    anchor: Vec3,
    radius: f32,
    height_span: f32,
    rise_speed: f32,
    swirl_speed: f32,
    phase: f32,
    scale: f32,
    ridge_only: bool,
}

#[derive(Clone, Debug)]
struct ShimmerRing {
    instance_idx: usize,
    item_idx: usize,
    anchor: Vec3,
    cycle_sec: f32,
    phase_offset: f32,
    min_radius: f32,
    max_radius: f32,
    z_lift: f32,
    max_alpha: f32,
    ridge_only: bool,
}

#[derive(Default)]
struct PolarDisturbanceScene {
    spawned: bool,
    time_s: f32,
    resonance_cooldown_s: f32,
    resonance_index: usize,
    gust_cooldown_s: f32,
    gust_index: usize,
    shards: Vec<ShardOrbit>,
    motes: Vec<MoteAscent>,
    rings: Vec<ShimmerRing>,
    pending_sounds: Vec<&'static str>,
}

struct PolarSnowRuntime {
    active_261tel: bool,
    outdoor_snowing: bool,
    wind_gust_01: f32,
    clock_s: f32,
    /// Per root-instance snow accumulation level (`0.0..=1.0`).
    accum_by_root: HashMap<usize, f32>,
    /// Active disturbance anchor (defaults to [`POLAR_ACADEMY_DISTURBANCE_ANCHOR`]).
    academy_anchor: Vec3,
    disturbance: PolarDisturbanceScene,
}

impl Default for PolarSnowRuntime {
    fn default() -> Self {
        Self {
            active_261tel: false,
            outdoor_snowing: false,
            wind_gust_01: 0.0,
            clock_s: 0.0,
            accum_by_root: HashMap::new(),
            academy_anchor: POLAR_ACADEMY_DISTURBANCE_ANCHOR,
            disturbance: PolarDisturbanceScene::default(),
        }
    }
}

static POLAR_RUNTIME: OnceLock<Mutex<PolarSnowRuntime>> = OnceLock::new();

fn runtime() -> &'static Mutex<PolarSnowRuntime> {
    POLAR_RUNTIME.get_or_init(|| Mutex::new(PolarSnowRuntime::default()))
}

/// Resets cached per-instance polar snow accumulation and disturbance state (called on area load).
pub fn reset_polar_snow_state() {
    if let Ok(mut rt) = runtime().lock() {
        *rt = PolarSnowRuntime::default();
    }
}

/// Overrides the primary Polar Plateau Force Disturbance anchor position (defaults to
/// [`POLAR_ACADEMY_DISTURBANCE_ANCHOR`]).
pub fn set_disturbance_anchor(anchor: Vec3) {
    if let Ok(mut rt) = runtime().lock() {
        rt.academy_anchor = anchor;
    }
}

/// Drains any queued haunting low-frequency Force resonance audio resrefs for external audio hosts
/// (note: `weather.rs` also receives them directly from [`step_polar_plateau`] and pushes them
/// onto `Weather::thunder`, which `sound.rs` plays automatically!).
pub fn drain_resonance_sounds() -> Vec<&'static str> {
    if let Ok(mut rt) = runtime().lock() {
        std::mem::take(&mut rt.disturbance.pending_sounds)
    } else {
        Vec::new()
    }
}

/// Returns the current global outdoor polar snow intensity (`0.0..=1.0`) and wind gust (`0.0..=1.0`).
pub fn polar_snow_telemetry() -> (bool, f32, f32) {
    if let Ok(rt) = runtime().lock() {
        (rt.active_261tel && rt.outdoor_snowing, rt.wind_gust_01, rt.clock_s)
    } else {
        (false, 0.0, 0.0)
    }
}

/// Zero-allocation per-draw GPU uniform pack for `shader.wgsl` (`DrawUniform::polar_snow`) and
/// `redeemed_pbr.wgsl` (`PbrDrawUniform::polar_snow`), mirroring `telos_surface.rs` conventions:
///
/// - `[0]`: snow accumulation intensity (`0.0..=1.0`, strictly `0.0` when inactive)
/// - `[1]`: [`PolarSnowClass::code`] (`1`=body, `2`=head/hair, `3`=headgear, `4`=HK-50, `5`=prop)
/// - `[2]`: reference root ground Z (`world_z` of the character's feet for height-biased snow)
/// - `[3]`: icy frost-rim & sparkle wind boost (`0.0..=1.0`)
pub fn polar_snow_draw_params(
    scene: &Scene,
    instance_idx: usize,
    is_head_mesh: bool,
) -> [f32; 4] {
    let class = classify_instance_snow(scene, instance_idx, is_head_mesh);
    if class == PolarSnowClass::None {
        return [0.0; 4];
    }
    let top_idx = scene.top_instance(instance_idx);
    let feet_z = scene
        .instances
        .get(top_idx)
        .map_or(18.11, |i| i.base.w_axis.z);

    let (accum, gust) = if let Ok(rt) = runtime().lock() {
        let base_acc = rt
            .accum_by_root
            .get(&top_idx)
            .copied()
            .unwrap_or_else(|| class.initial_accumulation());
        // Headgear & hair catch noticeably more wind-driven snow than lower body clothing.
        let class_boost = match class {
            PolarSnowClass::Headgear => 1.16,
            PolarSnowClass::HeadAndHair => 1.10,
            PolarSnowClass::Hk50Droid => 1.05,
            _ => 1.0,
        };
        ((base_acc * class_boost).clamp(0.0, class.max_accumulation()), rt.wind_gust_01)
    } else {
        (class.initial_accumulation(), 0.35)
    };

    if accum <= 0.001 {
        return [0.0; 4];
    }
    let frost_rim = (class.frost_rim_weight() * (0.72 + 0.28 * gust)).clamp(0.0, 1.0);
    [accum, class.code(), feet_z, frost_rim]
}

/// Advances `261tel` real-time character/droid snow accumulation AND animates the haunting
/// Polar Plateau Force Disturbance (levitating ice shards, anti-gravity snow motes, quiet
/// silver-blue Force-echo shimmer rings, and proximity-gated resonance audio).
///
/// Called automatically each frame by `Weather::frame` when in `261tel`. Returns any newly
/// triggered verified retail `sounds.bif` one-shot resrefs for `Weather::thunder`.
pub fn step_polar_plateau(
    scene: &mut Scene,
    dt: f32,
    outdoor_snowing: bool,
    wind_gust_01: f32,
    ambient_on: bool,
) -> Vec<&'static str> {
    if vanilla_lighting_override_disabled() || !is_polar_plateau_module(&scene.area_module) {
        return Vec::new();
    }
    let dt = dt.clamp(0.0, 0.25);
    if dt <= 0.0 {
        return Vec::new();
    }

    let listener_pos = scene
        .shadow_focus
        .and_then(|i| scene.instances.get(i))
        .map(|i| i.base.w_axis.xyz())
        .or(scene.camera_at)
        .unwrap_or(POLAR_ACADEMY_DISTURBANCE_ANCHOR);
    let in_excluded_zone = is_polar_snow_excluded_position(listener_pos);
    let has_eastern_rift = scene.instances.iter().any(|i| {
        !i.hidden
            && (i.placed.template.eq_ignore_ascii_case("pr_dist_rift")
                || i.model.name.eq_ignore_ascii_case("pr_dist_rift"))
    });

    // Snapshot root instances & their snow classes without holding the mutex across Scene borrows.
    let mut root_classes: Vec<(usize, PolarSnowClass)> = Vec::new();
    for idx in 0..scene.instances.len() {
        let inst = &scene.instances[idx];
        if inst.attach.is_some() {
            continue;
        }
        let cls = classify_instance_snow(scene, idx, false);
        if cls != PolarSnowClass::None {
            root_classes.push((idx, cls));
        }
    }

    let mut sounds_out = Vec::new();
    let Ok(mut rt) = runtime().lock() else {
        return sounds_out;
    };
    rt.active_261tel = true;
    rt.outdoor_snowing = outdoor_snowing && !in_excluded_zone;
    rt.wind_gust_01 = wind_gust_01.clamp(0.0, 1.0);
    rt.clock_s += dt;

    // 1. Update progressive per-root snow accumulation.
    let is_outdoor_snowing = rt.outdoor_snowing;
    let gust_mult = 0.85 + 0.65 * rt.wind_gust_01;
    for &(root_idx, cls) in &root_classes {
        let entry = rt
            .accum_by_root
            .entry(root_idx)
            .or_insert_with(|| cls.initial_accumulation());
        if is_outdoor_snowing {
            let rate = cls.accumulation_rate_per_sec() * gust_mult;
            *entry = (*entry + rate * dt).min(cls.max_accumulation());
        } else {
            // Gently melt/shake off snow if stepping into a sheltered interior.
            let floor = if cls == PolarSnowClass::Hk50Droid { 0.45 } else { 0.0 };
            *entry = (*entry - 0.075 * dt).max(floor);
        }
    }
    // Prune stale indices if scene shrank.
    let inst_len = scene.instances.len();
    rt.accum_by_root.retain(|&idx, _| idx < inst_len);

    // 2. Lazily materialize the haunting Polar Force Disturbance meshes (zero disk I/O).
    let academy_anchor = rt.academy_anchor;
    if !rt.disturbance.spawned {
        spawn_polar_force_disturbance(scene, &mut rt.disturbance, academy_anchor);
        rt.disturbance.spawned = true;
    }

    // 3. Animate levitating ice shards, ascending anti-gravity motes & quiet Force-echo rings.
    animate_polar_force_disturbance(
        scene,
        &mut rt.disturbance,
        dt,
        !in_excluded_zone,
        has_eastern_rift,
    );

    // 4. Proximity-gated haunting low-frequency Force resonance audio cue (atmospheric, never spammy).
    if ambient_on && !in_excluded_zone {
        rt.disturbance.resonance_cooldown_s = (rt.disturbance.resonance_cooldown_s - dt).max(0.0);
        rt.disturbance.gust_cooldown_s = (rt.disturbance.gust_cooldown_s - dt).max(0.0);

        let d_acad = listener_pos.distance(academy_anchor);
        let d_ridge = if has_eastern_rift {
            listener_pos.distance(POLAR_RIDGE_RIFT_ANCHOR)
        } else {
            f32::MAX
        };
        let nearest = d_acad.min(d_ridge);
        if nearest < 30.0 && rt.disturbance.resonance_cooldown_s <= 0.0 {
            let cue = POLAR_FORCE_RESONANCE_SOUNDS
                [rt.disturbance.resonance_index % POLAR_FORCE_RESONANCE_SOUNDS.len()];
            rt.disturbance.resonance_index = rt.disturbance.resonance_index.wrapping_add(1);
            // Closer to the threshold -> slightly tighter haunting resonance cadence (16..24 s).
            let prox_t = (nearest / 30.0).clamp(0.0, 1.0);
            rt.disturbance.resonance_cooldown_s = 16.0 + 8.0 * prox_t;
            rt.disturbance.pending_sounds.push(cue);
            sounds_out.push(cue);
        } else if rt.wind_gust_01 > 0.72 && rt.disturbance.gust_cooldown_s <= 0.0 {
            let gust_cue = POLAR_WIND_GUST_SOUNDS
                [rt.disturbance.gust_index % POLAR_WIND_GUST_SOUNDS.len()];
            rt.disturbance.gust_index = rt.disturbance.gust_index.wrapping_add(1);
            rt.disturbance.gust_cooldown_s = 22.0;
            sounds_out.push(gust_cue);
        }
    }

    sounds_out
}

// ============================================================================
// 2. Procedural Polar Force Disturbance Geometry & Feathered Textures
// ============================================================================

/// Builds a crisp faceted hexagonal glacial ice-crystal bipyramid mesh (`24` tris, outward normals).
fn build_ice_crystal_geometry() -> Geometry {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uv0 = Vec::new();
    let mut uv1 = Vec::new();
    let mut indices = Vec::new();

    const SIDES: usize = 6;
    let apex_top = Vec3::new(0.0, 0.0, 1.0);
    let apex_bot = Vec3::new(0.0, 0.0, -0.78);
    let mut ring = [Vec3::ZERO; SIDES];
    for (i, slot) in ring.iter_mut().enumerate() {
        let a = (i as f32 / SIDES as f32) * TAU + 0.18;
        let jitter = 0.86 + 0.24 * (((i * 7 + 3) % 5) as f32 / 4.0);
        let z_off = if i % 2 == 0 { 0.10 } else { -0.08 };
        *slot = Vec3::new(a.cos() * 0.42 * jitter, a.sin() * 0.42 * jitter, z_off);
    }

    let mut push_tri = |a: Vec3, b: Vec3, c: Vec3, ua: [f32; 2], ub: [f32; 2], uc: [f32; 2]| {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let base = positions.len() as u32;
        positions.extend_from_slice(&[a.to_array(), b.to_array(), c.to_array()]);
        normals.extend_from_slice(&[n.to_array(); 3]);
        uv0.extend_from_slice(&[ua, ub, uc]);
        uv1.extend_from_slice(&[[0.0, 0.0]; 3]);
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };

    for i in 0..SIDES {
        let ni = (i + 1) % SIDES;
        let u0 = i as f32 / SIDES as f32;
        let u1 = (i + 1) as f32 / SIDES as f32;
        // Upper crystal crown (CCW outward)
        push_tri(ring[i], ring[ni], apex_top, [u0, 0.45], [u1, 0.45], [0.5 * (u0 + u1), 1.0]);
        // Lower crystal keel (CCW outward)
        push_tri(ring[ni], ring[i], apex_bot, [u1, 0.45], [u0, 0.45], [0.5 * (u0 + u1), 0.0]);
    }

    Geometry {
        positions,
        normals,
        uv0,
        uv1,
        indices,
    }
}

/// Builds a horizontal annulus ribbon (`r = 0.62..1.00`, unit radius, `v = 0` inner -> `v = 1` outer)
/// for gossamer Force-echo shimmer distortion rings pulsing quietly from beneath the glacier.
fn build_shimmer_ring_geometry(segs: usize) -> Geometry {
    let mut positions = Vec::with_capacity((segs + 1) * 2);
    let mut normals = Vec::with_capacity((segs + 1) * 2);
    let mut uv0 = Vec::with_capacity((segs + 1) * 2);
    let mut uv1 = Vec::with_capacity((segs + 1) * 2);
    let mut indices = Vec::with_capacity(segs * 6);

    let r_in = 0.58f32;
    let r_out = 1.00f32;
    for i in 0..=segs {
        let t = i as f32 / segs as f32;
        let a = t * TAU;
        let (ca, sa) = (a.cos(), a.sin());
        positions.push([ca * r_in, sa * r_in, 0.0]);
        normals.push([0.0, 0.0, 1.0]);
        uv0.push([t * 4.0, 0.0]);
        uv1.push([0.0, 0.0]);

        positions.push([ca * r_out, sa * r_out, 0.0]);
        normals.push([0.0, 0.0, 1.0]);
        uv0.push([t * 4.0, 1.0]);
        uv1.push([0.0, 0.0]);
    }
    for i in 0..segs {
        let base = (i * 2) as u32;
        indices.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
    }
    Geometry {
        positions,
        normals,
        uv0,
        uv1,
        indices,
    }
}

/// Builds a compact crossed 2-quad crystalline snowflake/mote star so ascending anti-gravity motes
/// remain visible from every 360-degree camera angle without billboard jitter.
fn build_mote_star_geometry() -> Geometry {
    let mut positions = Vec::with_capacity(8);
    let mut normals = Vec::with_capacity(8);
    let mut uv0 = Vec::with_capacity(8);
    let mut uv1 = Vec::with_capacity(8);
    let mut indices = Vec::with_capacity(12);

    let quads = [
        ([-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, -1.0, -1.0], [0.0, 1.0, -1.0], [0.0, 1.0, 1.0], [0.0, -1.0, 1.0], [1.0, 0.0, 0.0]),
    ];
    for (p0, p1, p2, p3, n) in quads {
        let b = positions.len() as u32;
        positions.extend_from_slice(&[p0, p1, p2, p3]);
        normals.extend_from_slice(&[n; 4]);
        uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        uv1.extend_from_slice(&[[0.0, 0.0]; 4]);
        indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    Geometry {
        positions,
        normals,
        uv0,
        uv1,
        indices,
    }
}

/// Procedurally synthesizes a silky radially-feathered translucent silver-blue shimmer ring texture
/// (`64x64` RGBA8, zero hard polygon edges!).
fn make_shimmer_ring_texture() -> Rc<LoadedTexture> {
    let w = 64u32;
    let h = 64u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        // Smooth bell curve peaking cleanly at v=0.52 and fading to 0.0 at v=0 and v=1.
        let radial = (v * PI).sin().max(0.0).powf(2.2);
        let crest = (-((v - 0.54) * 5.8).powi(2)).exp();
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let wave = 0.78 + 0.22 * (u * TAU * 3.0 + v * 4.0).sin();
            let a = (radial * (0.45 + 0.55 * crest) * wave).clamp(0.0, 1.0);
            let r = (146.0 + 48.0 * crest) as u8;
            let g = (192.0 + 34.0 * crest) as u8;
            let b = (224.0 + 22.0 * crest) as u8;
            let off = ((y * w + x) * 4) as usize;
            rgba[off] = r;
            rgba[off + 1] = g;
            rgba[off + 2] = b;
            rgba[off + 3] = (a * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_polar_echo_ring", w, h, rgba))
}

/// Procedurally synthesizes a soft crystalline ice-mote star texture (`64x64` RGBA8).
fn make_ice_mote_texture() -> Rc<LoadedTexture> {
    let s = 64u32;
    let mut rgba = vec![0u8; (s * s * 4) as usize];
    for y in 0..s {
        let ny = (y as f32 + 0.5) / s as f32 * 2.0 - 1.0;
        for x in 0..s {
            let nx = (x as f32 + 0.5) / s as f32 * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let core = (1.0 - smoothstep_cpu(0.0, 0.92, r)).powf(2.4);
            let ang = ny.atan2(nx);
            let crystal_arm = (ang * 3.0).cos().abs().powf(6.0) * (1.0 - smoothstep_cpu(0.15, 0.95, r));
            let a = (core * 0.85 + crystal_arm * 0.35).clamp(0.0, 1.0);
            let off = ((y * s + x) * 4) as usize;
            rgba[off] = 204;
            rgba[off + 1] = 224;
            rgba[off + 2] = 242;
            rgba[off + 3] = (a * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_polar_ice_mote", s, s, rgba))
}

/// Procedurally synthesizes a faceted glacial ice crystal texture (`64x64` RGBA8) with pale
/// frost veins and deep translucent cyan-silver internal depth.
fn make_ice_crystal_texture() -> Rc<LoadedTexture> {
    let s = 64u32;
    let mut rgba = vec![0u8; (s * s * 4) as usize];
    for y in 0..s {
        let v = y as f32 / s as f32;
        for x in 0..s {
            let u = x as f32 / s as f32;
            let tip = ((v - 0.5).abs() * 2.0).clamp(0.0, 1.0);
            let vein = (0.5 + 0.5 * (u * TAU * 4.0 + v * 9.0).sin()).powf(5.0);
            let r = (140.0 + 62.0 * tip + 24.0 * vein).min(220.0) as u8;
            let g = (176.0 + 44.0 * tip + 18.0 * vein).min(228.0) as u8;
            let b = (206.0 + 28.0 * tip + 14.0 * vein).min(238.0) as u8;
            let off = ((y * s + x) * 4) as usize;
            rgba[off] = r;
            rgba[off + 1] = g;
            rgba[off + 2] = b;
            rgba[off + 3] = 224;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_polar_ice_shard", s, s, rgba))
}

fn spawn_polar_force_disturbance(
    scene: &mut Scene,
    dist: &mut PolarDisturbanceScene,
    academy_anchor: Vec3,
) {
    let shard_geom = build_ice_crystal_geometry();
    let ring_geom = build_shimmer_ring_geometry(36);
    let mote_geom = build_mote_star_geometry();

    let shard_tex = make_ice_crystal_texture();
    let ring_tex = make_shimmer_ring_texture();
    let mote_tex = make_ice_mote_texture();

    let anchors = [
        (academy_anchor, false, 10usize, 8usize, 2usize),
        (POLAR_RIDGE_RIFT_ANCHOR, true, 6usize, 4usize, 1usize),
    ];

    let mut shard_seq = 0usize;
    let mut mote_seq = 0usize;
    let mut ring_seq = 0usize;

    for (anchor, ridge_only, n_shards, n_motes, n_rings) in anchors {
        // 1. Levitating crystalline glacial ice shards orbiting slowly against gravity.
        for k in 0..n_shards {
            let kf = k as f32;
            let phase = (kf / n_shards as f32) * TAU + (shard_seq as f32) * 0.37;
            // Academy threshold shards frame the approach at r=2.0..5.2m (keeping center walkway clear).
            let radius = if ridge_only {
                1.35 + (k % 3) as f32 * 0.72
            } else {
                2.25 + (k % 4) as f32 * 0.85
            };
            let base_height = 1.05 + ((k * 5 + 1) % 7) as f32 * 0.52;
            let orbit_speed = (0.14 + (k % 3) as f32 * 0.055) * if k % 2 == 0 { 1.0 } else { -0.82 };
            let scale_s = 0.065 + (k % 4) as f32 * 0.028;
            let scale = Vec3::new(scale_s, scale_s * 0.82, scale_s * (1.85 + (k % 3) as f32 * 0.55));
            let axis = Vec3::new(
                (phase * 1.3).cos(),
                (phase * 1.7).sin(),
                0.45 + 0.35 * (phase * 0.7).cos(),
            )
            .normalize_or_zero();

            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: format!("__pr_polar_shard_{shard_seq}"),
                position: (anchor + Vec3::new(phase.cos() * radius, phase.sin() * radius, base_height)).to_array(),
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: format!("__pr_polar_shard_{shard_seq}"),
                weapons: Vec::new(),
                client: None,
            };
            let mat = Material {
                diffuse_texture: Some(Rc::clone(&shard_tex)),
                blending: Blend::Normal,
                diffuse: Vec3::new(0.76, 0.88, 0.96),
                ambient: Vec3::new(0.42, 0.58, 0.74),
                self_illum: Vec3::new(0.14, 0.24, 0.36),
                alpha: 0.84,
                two_sided: false,
                receive_sun_shadow: false,
                ..Material::default()
            };
            let item_idx = scene.items.len();
            let inst_idx = scene.add_synthetic_item(
                &format!("__pr_polar_shard_{shard_seq}"),
                placed,
                shard_geom.clone(),
                mat,
                false,
                true,
                true,
            );
            dist.shards.push(ShardOrbit {
                instance_idx: inst_idx,
                item_idx,
                anchor,
                radius,
                base_height,
                orbit_speed,
                phase,
                bob_amp: 0.14 + (k % 3) as f32 * 0.07,
                bob_freq: 0.55 + (k % 4) as f32 * 0.18,
                tumble_axis: axis,
                tumble_speed: 0.24 + (k % 3) as f32 * 0.12,
                scale,
                ridge_only,
            });
            shard_seq += 1;
        }

        // 2. Ascending anti-gravity crystalline snow motes defying the falling blizzard.
        for k in 0..n_motes {
            let phase = (k as f32 / n_motes as f32) * TAU + 0.5;
            let radius = 1.15 + (k % 4) as f32 * 0.95;
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: format!("__pr_polar_mote_{mote_seq}"),
                position: anchor.to_array(),
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: format!("__pr_polar_mote_{mote_seq}"),
                weapons: Vec::new(),
                client: None,
            };
            let mat = Material {
                diffuse_texture: Some(Rc::clone(&mote_tex)),
                blending: Blend::Normal,
                diffuse: Vec3::new(0.80, 0.90, 0.98),
                ambient: Vec3::new(0.55, 0.68, 0.82),
                self_illum: Vec3::new(0.26, 0.38, 0.50),
                alpha: 0.42,
                two_sided: true,
                receive_sun_shadow: false,
                ..Material::default()
            };
            let item_idx = scene.items.len();
            let inst_idx = scene.add_synthetic_item(
                &format!("__pr_polar_mote_{mote_seq}"),
                placed,
                mote_geom.clone(),
                mat,
                false,
                true,
                true,
            );
            dist.motes.push(MoteAscent {
                instance_idx: inst_idx,
                item_idx,
                anchor,
                radius,
                height_span: 4.2 + (k % 3) as f32 * 0.9,
                rise_speed: 0.28 + (k % 3) as f32 * 0.09,
                swirl_speed: 0.22 * if k % 2 == 0 { 1.0 } else { -1.0 },
                phase,
                scale: 0.055 + (k % 3) as f32 * 0.022,
                ridge_only,
            });
            mote_seq += 1;
        }

        // 3. Quiet ethereal cold-blue/silver Force-echo shimmer distortion rings pulsing beneath glacier.
        for k in 0..n_rings {
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: format!("__pr_polar_ring_{ring_seq}"),
                position: (anchor + Vec3::new(0.0, 0.0, 0.14)).to_array(),
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: format!("__pr_polar_ring_{ring_seq}"),
                weapons: Vec::new(),
                client: None,
            };
            let mat = Material {
                diffuse_texture: Some(Rc::clone(&ring_tex)),
                blending: Blend::Normal,
                diffuse: Vec3::new(0.58, 0.76, 0.92),
                ambient: Vec3::new(0.32, 0.48, 0.64),
                self_illum: Vec3::new(0.22, 0.36, 0.50),
                alpha: 0.18,
                two_sided: true,
                receive_sun_shadow: false,
                ..Material::default()
            };
            let item_idx = scene.items.len();
            let inst_idx = scene.add_synthetic_item(
                &format!("__pr_polar_ring_{ring_seq}"),
                placed,
                ring_geom.clone(),
                mat,
                false,
                true,
                true,
            );
            dist.rings.push(ShimmerRing {
                instance_idx: inst_idx,
                item_idx,
                anchor,
                cycle_sec: 7.5 + k as f32 * 1.4,
                phase_offset: k as f32 / n_rings.max(1) as f32,
                min_radius: if ridge_only { 1.1 } else { 1.6 },
                max_radius: if ridge_only { 5.2 } else { 6.8 },
                z_lift: 0.12 + k as f32 * 0.10,
                max_alpha: if ridge_only { 0.24 } else { 0.20 },
                ridge_only,
            });
            ring_seq += 1;
        }
    }
}

fn animate_polar_force_disturbance(
    scene: &mut Scene,
    dist: &mut PolarDisturbanceScene,
    dt: f32,
    outdoor_visible: bool,
    has_eastern_rift: bool,
) {
    dist.time_s += dt;
    let t = dist.time_s;

    for s in &dist.shards {
        let show = outdoor_visible && (!s.ridge_only || has_eastern_rift);
        if let Some(inst) = scene.instances.get_mut(s.instance_idx) {
            inst.hidden = !show;
            if show {
                let ang = s.phase + t * s.orbit_speed;
                let r_breathe = s.radius * (1.0 + 0.05 * (t * 0.45 + s.phase).sin());
                let z = s.base_height + s.bob_amp * (t * s.bob_freq + s.phase * 1.7).sin();
                let pos = s.anchor + Vec3::new(ang.cos() * r_breathe, ang.sin() * r_breathe, z);
                let rot = Quat::from_axis_angle(s.tumble_axis, t * s.tumble_speed + s.phase);
                let xf = Mat4::from_scale_rotation_translation(s.scale, rot, pos);
                inst.base = xf;
                if let Some(w0) = inst.world.first_mut() {
                    *w0 = xf;
                }
            }
        }
        if show && let Some(item) = scene.items.get_mut(s.item_idx) {
            let pulse = 0.78 + 0.22 * (t * 0.85 + s.phase).sin();
            item.material.self_illum = Vec3::new(0.14, 0.24, 0.36) * pulse;
        }
    }

    for m in &dist.motes {
        let show = outdoor_visible && (!m.ridge_only || has_eastern_rift);
        if let Some(inst) = scene.instances.get_mut(m.instance_idx) {
            inst.hidden = !show;
            if show {
                let cycle = ((t * m.rise_speed + m.phase * 0.31) % m.height_span) / m.height_span;
                let ang = m.phase + t * m.swirl_speed + cycle * 2.4;
                let r = m.radius * (0.85 + 0.28 * (cycle * PI).sin());
                let z = 0.32 + cycle * m.height_span;
                let pos = m.anchor + Vec3::new(ang.cos() * r, ang.sin() * r, z);
                let rot = Quat::from_rotation_z(ang * 0.5);
                let envelope = (cycle * PI).sin().max(0.0);
                let sc = m.scale * (0.55 + 0.45 * envelope);
                let xf = Mat4::from_scale_rotation_translation(Vec3::splat(sc), rot, pos);
                inst.base = xf;
                if let Some(w0) = inst.world.first_mut() {
                    *w0 = xf;
                }
                if let Some(item) = scene.items.get_mut(m.item_idx) {
                    item.material.alpha = 0.48 * envelope;
                }
            }
        }
    }

    for r in &dist.rings {
        let show = outdoor_visible && (!r.ridge_only || has_eastern_rift);
        if let Some(inst) = scene.instances.get_mut(r.instance_idx) {
            inst.hidden = !show;
            if show {
                let u = ((t / r.cycle_sec) + r.phase_offset).fract();
                // Gentle ease-out radial expansion from beneath the glacier snow crust.
                let ease = 1.0 - (1.0 - u) * (1.0 - u);
                let rad = r.min_radius + (r.max_radius - r.min_radius) * ease;
                let fade_in = smoothstep_cpu(0.0, 0.18, u);
                let fade_out = 1.0 - smoothstep_cpu(0.45, 1.0, u);
                let pos = r.anchor + Vec3::new(0.0, 0.0, r.z_lift + 0.14 * ease);
                let rot = Quat::from_rotation_z(t * 0.12 + r.phase_offset * TAU);
                let xf = Mat4::from_scale_rotation_translation(Vec3::new(rad, rad, 1.0), rot, pos);
                inst.base = xf;
                if let Some(w0) = inst.world.first_mut() {
                    *w0 = xf;
                }
                if let Some(item) = scene.items.get_mut(r.item_idx) {
                    item.material.alpha = r.max_alpha * fade_in * fade_out;
                }
            }
        }
    }
}

/// Patches the vanilla `15m x 15m` square hole cut into `261teld.grund` directly underneath
/// hidden vanilla `hut1` (`X=[-21.50,-6.50], Y=[-52.50,-37.50], Z=18.11`) using `grund`'s exact
/// live diffuse snow texture (`261teld__tel_snw.png`) and UV tiling scale so `pr_tel_polar_door.glb`
/// sits seamlessly on continuous Arctic snow with zero grey square cutout from any camera angle!
pub fn apply_polar_plateau_ground_patch(scene: &mut Scene, area: &crate::area::Area) -> bool {
    if vanilla_lighting_override_disabled() {
        return false;
    }
    let module = if !scene.area_module.trim().is_empty() {
        scene.area_module.trim().to_ascii_lowercase()
    } else {
        area.module.trim().to_ascii_lowercase()
    };
    if !is_polar_plateau_module(&module) {
        return false;
    }
    if scene
        .items
        .iter()
        .any(|it| it.name == "__pr_261_polar_door_ground_patch")
    {
        return false;
    }
    // Clone `261teld.grund`'s exact upgraded snow texture & material reflectance so lighting matches 1:1.
    let (snow_tex, base_diff, base_amb) = scene
        .items
        .iter()
        .find(|it| it.name.eq_ignore_ascii_case("grund") && it.material.diffuse_texture.is_some())
        .map(|it| (it.material.diffuse_texture.clone(), it.material.diffuse, it.material.ambient))
        .unwrap_or((None, Vec3::splat(0.86), Vec3::splat(0.76)));

    // Build an 8x8 subdivided 15.6m x 15.6m terrain patch centered at `[-14.0, -45.0, 18.109]`
    // spanning `X=[-21.8, -6.2], Y=[-52.8, -37.2]` -- strictly sealing `hut1`'s exact `15m x 15m`
    // cutout (`X=[-21.50,-6.50], Y=[-52.50,-37.50]`) without extending out over the sloping south
    // approach (`Y < -53`), and matching `261teld.grund`'s bright lightmapped snow albedo 1:1!
    const N: usize = 8;
    const HALF: f32 = 7.8;
    const UV_SCALE: f32 = 0.0625; // 16m snow tile matching `261teld.grund`
    let cx = -14.0f32;
    let cy = -45.0f32;
    let mut positions = Vec::with_capacity((N + 1) * (N + 1));
    let mut normals = Vec::with_capacity((N + 1) * (N + 1));
    let mut uv0 = Vec::with_capacity((N + 1) * (N + 1));
    let mut indices = Vec::with_capacity(N * N * 6);
    for iy in 0..=N {
        let fy = (iy as f32 / N as f32) * 2.0 - 1.0;
        let ly = fy * HALF;
        for ix in 0..=N {
            let fx = (ix as f32 / N as f32) * 2.0 - 1.0;
            let lx = fx * HALF;
            let edge = lx.abs().max(ly.abs());
            let rim_dip = ((edge - 7.45) / 0.35).clamp(0.0, 1.0) * 0.025;
            positions.push([lx, ly, -rim_dip]);
            normals.push([0.0, 0.0, 1.0]);
            uv0.push([(cx + lx) * UV_SCALE, (cy + ly) * UV_SCALE]);
        }
    }
    for iy in 0..N as u32 {
        for ix in 0..N as u32 {
            let row = (N as u32) + 1;
            let a = iy * row + ix;
            let b = a + 1;
            let c = a + row;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let geom = Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    };
    let placed = Placed {
        kind: ObjectKind::Room,
        object: None,
        model: "__pr_261_polar_door_ground_patch".to_string(),
        position: [cx, cy, 18.108],
        facing: 0.0,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template: "__pr_261_polar_door_ground_patch".to_string(),
    };
    let mat = Material {
        diffuse_texture: snow_tex,
        blending: Blend::Opaque,
        diffuse: base_diff.max(Vec3::splat(0.92)),
        ambient: base_amb.max(Vec3::splat(0.84)),
        // Match `261teld.grund`'s baked snow lightmap brightness seamlessly (strictly bloom-safe < 0.80)!
        self_illum: Vec3::new(0.46, 0.52, 0.58),
        alpha: 1.0,
        two_sided: false,
        receive_sun_shadow: true,
        ..Material::default()
    };
    scene.add_synthetic_item(
        "__pr_261_polar_door_ground_patch",
        placed,
        geom,
        mat,
        false,
        false,
        false,
    );
    true
}

// ============================================================================
// 3. Canonical CPU Reference Snow Shader Evaluator (1:1 Parity with `skin_vp.wgsl`)
// ============================================================================

/// Evaluated snow accumulation & icy sparkle lighting sample matching `skin_vp.wgsl` 1:1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolarSnowSample {
    /// Final organic snow coverage blend weight (`0.0..=0.84`, NEVER 1.0 flat chalk!).
    pub coverage: f32,
    /// Shaded snow colour in sRGB (sunlit pale snow vs. cool glacial-blue shadowed snow).
    pub snow_srgb: Vec3,
    /// View-dependent crystalline ice micro-sparkle additive contribution (bloom-safe).
    pub sparkle_srgb: Vec3,
    /// Sub-zero icy Fresnel frost rim tint along wind-chilled silhouettes.
    pub frost_rim_srgb: Vec3,
    /// Final blended output colour in sRGB (clamped strictly bloom-safe).
    pub out_srgb: Vec3,
    /// Effective PBR roughness (`0.10..=0.92`) after powdery snow lands on metal/cloth.
    pub out_roughness: f32,
    /// Effective PBR metallic (`0.0..=1.0`) reduced cleanly to dielectric snow where covered.
    pub out_metallic: f32,
}

#[inline]
fn smoothstep_cpu(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn snow_hash3(p: Vec3) -> f32 {
    let q = (p * Vec3::new(0.1031, 0.1030, 0.0973)).fract();
    let d = q.dot(Vec3::new(q.y, q.x, q.z) + Vec3::splat(33.33));
    ((q.x + q.y) * q.z + d * 0.17).fract()
}

fn snow_noise3(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p.fract();
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let n000 = snow_hash3(i + Vec3::new(0.0, 0.0, 0.0));
    let n100 = snow_hash3(i + Vec3::new(1.0, 0.0, 0.0));
    let n010 = snow_hash3(i + Vec3::new(0.0, 1.0, 0.0));
    let n110 = snow_hash3(i + Vec3::new(1.0, 1.0, 0.0));
    let n001 = snow_hash3(i + Vec3::new(0.0, 0.0, 1.0));
    let n101 = snow_hash3(i + Vec3::new(1.0, 0.0, 1.0));
    let n011 = snow_hash3(i + Vec3::new(0.0, 1.0, 1.0));
    let n111 = snow_hash3(i + Vec3::new(1.0, 1.0, 1.0));
    let nx00 = n000 + (n100 - n000) * u.x;
    let nx10 = n010 + (n110 - n010) * u.x;
    let nx01 = n001 + (n101 - n001) * u.x;
    let nx11 = n011 + (n111 - n011) * u.x;
    let nxy0 = nx00 + (nx10 - nx00) * u.y;
    let nxy1 = nx01 + (nx11 - nx01) * u.y;
    nxy0 + (nxy1 - nxy0) * u.z
}

fn snow_fbm3(p: Vec3) -> f32 {
    snow_noise3(p) * 0.64 + snow_noise3(p * 2.17 + Vec3::new(5.3, 2.7, 8.1)) * 0.36
}

/// Evaluates physically grounded upward-normal snow accumulation, anatomical face protection,
/// sunlit-vs-glacial-shadow snow shading, icy Fresnel rim, and crystalline micro-sparkle glints.
///
/// Matches the WGSL functions in `engine/render/src/skin_vp.wgsl` 1:1.
#[allow(clippy::too_many_arguments)]
pub fn eval_polar_snow_surface(
    base_srgb: Vec3,
    base_roughness: f32,
    base_metallic: f32,
    world_pos: Vec3,
    local_pos: Vec3,
    world_normal: Vec3,
    view_dir: Vec3,
    sun_dir: Vec3,
    polar_snow: [f32; 4],
) -> PolarSnowSample {
    let accum = polar_snow[0].clamp(0.0, 1.0);
    let class_code = polar_snow[1];
    let feet_z = polar_snow[2];
    let frost_weight = polar_snow[3].clamp(0.0, 1.0);
    if accum <= 0.001 || class_code < 0.5 {
        return PolarSnowSample {
            coverage: 0.0,
            snow_srgb: Vec3::ZERO,
            sparkle_srgb: Vec3::ZERO,
            frost_rim_srgb: Vec3::ZERO,
            out_srgb: base_srgb,
            out_roughness: base_roughness,
            out_metallic: base_metallic,
        };
    }

    let n = world_normal.normalize_or_zero();
    let v = view_dir.normalize_or_zero();
    let s = sun_dir.normalize_or_zero();
    let up = n.z;

    // High-frequency crisp flake-clump breakup so powdery snow flecks sit organically ON visible
    // dark hair strands, cloth weave, and HK-50 armor ridges (ZERO smooth "swim-cap/bib" coating!).
    let sample_p = local_pos * 18.0 + world_pos * 2.2;
    let n_clump = snow_fbm3(sample_p);
    let n_grain = snow_noise3(local_pos * 54.0 + Vec3::new(3.1, 7.4, 1.9));
    let flake_breakup = smoothstep_cpu(0.36, 0.74, n_clump * 0.62 + n_grain * 0.38);

    let height_above_feet = (world_pos.z - feet_z).max(0.0);

    // Per-class upward threshold, height bias, flake breakup floor, and maximum opacity cap.
    let (up_lo, up_hi, region_weight, max_cov, flake_floor) = if class_code < 1.5 {
        // Class 1: Humanoid Body -- crisp powdery dusting on shoulders/collar/cloak, subtle boot-cuff snow.
        let shoulder_bias = smoothstep_cpu(0.88, 1.38, height_above_feet);
        let boot_cuff = (1.0 - smoothstep_cpu(0.05, 0.20, height_above_feet)) * 0.38;
        let w = (0.18 + 1.05 * shoulder_bias + boot_cuff).clamp(0.0, 1.20);
        (0.38, 0.82, w, 0.58, 0.22)
    } else if class_code < 2.5 {
        // Class 2: Attached Head & Hair (`headhook`, ~0.22 m scale, +Y face, +Z crown/hair).
        // Powdery white snow flecks scattered ON visible dark hair strands -- strictly sparing face/eyes!
        let crown_hair = smoothstep_cpu(0.032, 0.095, local_pos.z);
        let back_hair = 1.0 - smoothstep_cpu(0.005, 0.058, local_pos.y);
        let front_face_guard =
            smoothstep_cpu(0.015, 0.062, local_pos.y) * (1.0 - smoothstep_cpu(0.058, 0.105, local_pos.z));
        let hair_zone = (crown_hair * 0.94 + back_hair * 0.55).clamp(0.0, 1.0) * (1.0 - front_face_guard * 0.98);
        (0.38, 0.82, 0.06 + 1.18 * hair_zone, 0.54, 0.20)
    } else if class_code < 3.5 {
        // Class 3: Headgear / Helmets / Visors (`GoggleHook`): crisp powdery snow cap on top rim!
        let top_cap = 0.55 + 0.65 * smoothstep_cpu(-0.02, 0.06, local_pos.z);
        (0.30, 0.74, top_cap, 0.68, 0.36)
    } else if class_code < 4.5 {
        // Class 4: HK-50 Assassination Droid -- sharp bright packed-snow ridges on head dome, optical
        // brow, collar plates & broad shoulder pauldrons (`z >= 1.10 m`), wind-scoured metal below!
        let upper_chassis = smoothstep_cpu(0.84, 1.44, height_above_feet);
        let w = 0.42 + 0.94 * upper_chassis;
        (0.30, 0.72, w, 0.78, 0.48)
    } else {
        // Class 5: Outdoor Polar Prop / Glacier Door Surround.
        (0.34, 0.76, 0.90, 0.72, 0.42)
    };

    let raw_up = smoothstep_cpu(up_lo, up_hi, up + (n_clump - 0.5) * 0.22);
    let breakup_w = flake_floor + (1.0 - flake_floor) * flake_breakup;
    let coverage = (raw_up * accum * region_weight * breakup_w).clamp(0.0, max_cov);

    // Physically grounded polar snow colour: sunlit crisp Arctic white vs. cool glacial-blue
    // shadow troughs (NEVER flat `(1, 1, 1)` chalk washout, strictly bloom-safe <= 0.835!).
    let ndl = (n.dot(s) * 0.5 + 0.5).clamp(0.0, 1.0);
    let shadow_snow = Vec3::new(0.56, 0.67, 0.80);
    let sunlit_snow = Vec3::new(0.82, 0.835, 0.84);
    let grain_mod = 0.94 + 0.08 * n_grain;
    let snow_srgb = (shadow_snow + (sunlit_snow - shadow_snow) * smoothstep_cpu(0.14, 0.80, ndl)) * grain_mod;

    // Sparse view-dependent crystalline ice micro-sparkle glints (strictly bloom-safe!).
    let half_v = (v + s).normalize_or_zero();
    let spark_cell = (world_pos * 58.0 + local_pos * 24.0).floor();
    let spark_rnd = snow_hash3(spark_cell);
    let spark_mask = smoothstep_cpu(0.955, 0.995, spark_rnd);
    let ndh = n.dot(half_v).max(0.0);
    let glint = spark_mask * ndh.powf(24.0) * coverage * 0.24;
    let sparkle_srgb = Vec3::new(0.84, 0.92, 1.00) * glint;

    // Icy sub-zero Fresnel frost rim along silhouettes (strongest on metallic HK-50s & headgear).
    let ndv = n.dot(v).abs().clamp(0.0, 1.0);
    let fres = (1.0 - ndv).powf(3.6);
    let rim_up = smoothstep_cpu(-0.20, 0.65, up);
    let frost_rim_srgb = Vec3::new(0.62, 0.78, 0.94) * (fres * rim_up * accum * frost_weight * 0.16);

    let blended = base_srgb * (1.0 - coverage) + snow_srgb * coverage + sparkle_srgb + frost_rim_srgb;
    // Soft bloom-safe ceiling (`<= 0.835`, strictly below `glow.rs` 0.847 threshold!).
    let out_srgb = blended.clamp(Vec3::ZERO, Vec3::splat(0.835));

    let out_roughness = (base_roughness * (1.0 - coverage) + (0.82 - 0.12 * n_grain) * coverage).clamp(0.10, 0.94);
    let out_metallic = (base_metallic * (1.0 - coverage * 0.92)).clamp(0.0, 1.0);

    PolarSnowSample {
        coverage,
        snow_srgb,
        sparkle_srgb,
        frost_rim_srgb,
        out_srgb,
        out_roughness,
        out_metallic,
    }
}

/// Canonical ready-to-drop-in WGSL snippet documenting the exact 14-line call for `shader.wgsl`
/// and `redeemed_pbr.wgsl` (paired with `skin_vp.wgsl` functions).
pub const SHADER_WGSL_INTEGRATION_NOTE: &str =
    "DrawUniform/PbrDrawUniform add `polar_snow: vec4<f32>` (fits inside existing 768B stride; \
     bump sun_shadow.rs:353 DRAW_UNIFORM_BYTE_SIZE 688->704), filled via \
     `crate::weather::polar_snow::polar_snow_draw_params(scene, inst_idx, is_head)`, \
     concatenating `skin_vp.wgsl` into `shader.wgsl` and calling `apply_polar_snow_srgb` / \
     `redeemed_pbr.wgsl::apply_polar_snow`.";

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::mdl::{Game, Model, NODE_HEADER, Node, Part};

    fn make_test_model(name: &str, nodes: &[&str]) -> Rc<Model> {
        let node_list: Vec<Node> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| Node {
                flags: NODE_HEADER,
                supernode: i as u16,
                name_index: i as u16,
                name: (*n).to_string(),
                parent: if i == 0 { None } else { Some(0) },
                children: if i == 0 { (1..nodes.len()).collect() } else { Vec::new() },
                position: [0.0; 3],
                orientation: [1.0, 0.0, 0.0, 0.0],
                controllers: Vec::new(),
                part: Part::None,
            })
            .collect();
        Rc::new(Model {
            game: Game::Kotor2,
            function_pointers: Game::KOTOR2_MODEL,
            name: name.to_string(),
            classification: 0x04,
            subclassification: 0,
            unknown: 0,
            affected_by_fog: true,
            node_count: node_list.len() as u32,
            child_model_count: 0,
            bounding_box: [[-0.5, -0.5, 0.0], [0.5, 0.5, 1.8]],
            radius: 1.0,
            animation_scale: 1.0,
            supermodel: None,
            head_root: None,
            mdx_offset: 0,
            mdx_size: 0,
            names: nodes.iter().map(|s| (*s).to_string()).collect(),
            nodes: node_list,
            animations: Vec::new(),
        })
    }

    fn make_placed(kind: ObjectKind, model: &str, template: &str, texture: Option<&str>, pos: Vec3) -> Placed {
        Placed {
            kind,
            object: None,
            model: model.to_string(),
            position: pos.to_array(),
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: texture.map(str::to_string),
            tweak_colour: None,
            animation: None,
            template: template.to_string(),
            weapons: Vec::new(),
            client: None,
        }
    }

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn polar_snow_classifies_body_head_headgear_hk50_and_excludes_shadow_and_interior() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_polar_snow_state();
        let mut scene = Scene::blank();
        scene.area_module = "261tel".to_string();

        let plateau_pos = Vec3::new(-55.0, 20.0, 18.11);
        let body_m = make_test_model("pmbim", &["rootdummy", "headhook"]);
        let head_m = make_test_model("pmha01", &["rootdummy", "GoggleHook"]);
        let helm_m = make_test_model("i_mask_001", &["rootdummy"]);
        let saber_m = make_test_model("w_lghtsbr_001", &["rootdummy"]);
        let hk50_m = make_test_model("p_hk47", &["rootdummy", "head"]);

        let body_idx = scene.add_instance_for_test(
            body_m.clone(),
            make_placed(ObjectKind::Creature, "pmbim", "exile", None, plateau_pos),
            None,
            false,
        );
        scene.instances[body_idx].base = Mat4::from_translation(plateau_pos);

        let head_idx = scene.add_instance_for_test(
            head_m,
            make_placed(ObjectKind::Creature, "pmha01", "exile", None, plateau_pos),
            Some((body_idx, 1)),
            false,
        );
        scene.instances[head_idx].trauma.is_head = 1.0;

        let helm_idx = scene.add_instance_for_test(
            helm_m,
            make_placed(ObjectKind::Item, "i_mask_001", "exile", None, plateau_pos),
            Some((head_idx, 1)),
            false,
        );

        let saber_idx = scene.add_instance_for_test(
            saber_m,
            make_placed(ObjectKind::Item, "w_lghtsbr_001", "exile", None, plateau_pos),
            None,
            false,
        );

        let hk50_idx = scene.add_instance_for_test(
            hk50_m,
            make_placed(ObjectKind::Creature, "p_hk47", "n_hk50_002", Some("c_hk50"), Vec3::new(-59.7, 67.4, 18.0)),
            None,
            false,
        );
        scene.instances[hk50_idx].base = Mat4::from_translation(Vec3::new(-59.7, 67.4, 18.0));

        // Shadow apparition in Polar Vision must NEVER receive snow.
        let shadow_idx = scene.add_instance_for_test(
            body_m.clone(),
            make_placed(ObjectKind::Creature, "p_atrisbb", "pr_261_shadow", None, Vec3::new(400.0, 407.0, 120.0)),
            None,
            false,
        );
        scene.instances[shadow_idx].base = Mat4::from_translation(Vec3::new(400.0, 407.0, 120.0));

        // Crash interior `261telf` (X=854) must NEVER receive snow.
        let interior_idx = scene.add_instance_for_test(
            body_m,
            make_placed(ObjectKind::Creature, "pmbim", "exile_int", None, Vec3::new(854.0, -210.0, 20.32)),
            None,
            false,
        );
        scene.instances[interior_idx].base = Mat4::from_translation(Vec3::new(854.0, -210.0, 20.32));

        assert_eq!(classify_instance_snow(&scene, body_idx, false), PolarSnowClass::HumanBody);
        assert_eq!(classify_instance_snow(&scene, head_idx, true), PolarSnowClass::HeadAndHair);
        assert_eq!(classify_instance_snow(&scene, helm_idx, false), PolarSnowClass::Headgear);
        assert_eq!(classify_instance_snow(&scene, saber_idx, false), PolarSnowClass::None);
        assert_eq!(classify_instance_snow(&scene, hk50_idx, false), PolarSnowClass::Hk50Droid);
        assert_eq!(classify_instance_snow(&scene, shadow_idx, false), PolarSnowClass::None);
        assert_eq!(classify_instance_snow(&scene, interior_idx, false), PolarSnowClass::None);

        // Outside 261tel -> strictly disabled.
        scene.area_module = "231tel".to_string();
        assert_eq!(classify_instance_snow(&scene, body_idx, false), PolarSnowClass::None);
        assert_eq!(classify_instance_snow(&scene, hk50_idx, false), PolarSnowClass::None);
    }

    #[test]
    fn polar_snow_accumulates_progressively_and_hk50_starts_prefrosted() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_polar_snow_state();
        let mut scene = Scene::blank();
        scene.area_module = "261tel".to_string();
        let pos = Vec3::new(-14.0, -55.0, 18.11);

        let body_m = make_test_model("pmbim", &["rootdummy", "headhook"]);
        let hk50_m = make_test_model("p_hk47", &["rootdummy"]);

        let exile = scene.add_instance_for_test(
            body_m,
            make_placed(ObjectKind::Creature, "pmbim", "exile", None, pos),
            None,
            false,
        );
        scene.instances[exile].base = Mat4::from_translation(pos);
        scene.shadow_focus = Some(exile);

        let hk50 = scene.add_instance_for_test(
            hk50_m,
            make_placed(ObjectKind::Creature, "p_hk47", "n_hk50_002", Some("c_hk50"), Vec3::new(-59.7, 67.4, 18.0)),
            None,
            false,
        );
        scene.instances[hk50].base = Mat4::from_translation(Vec3::new(-59.7, 67.4, 18.0));

        let p0_exile = polar_snow_draw_params(&scene, exile, false);
        let p0_hk50 = polar_snow_draw_params(&scene, hk50, false);
        assert!(p0_exile[0] >= 0.20 && p0_exile[0] <= 0.30, "fresh crash exit dusting: {p0_exile:?}");
        assert!(p0_hk50[0] >= 0.78, "patrolling HK-50 must spawn visibly snowy: {p0_hk50:?}");

        // Simulate 45 seconds outdoors in the Arctic snowstorm.
        let mut audio_cues = Vec::new();
        for _ in 0..450 {
            let cues = step_polar_plateau(&mut scene, 0.1, true, 0.65, true);
            audio_cues.extend(cues);
        }

        let p1_exile = polar_snow_draw_params(&scene, exile, false);
        let p1_hk50 = polar_snow_draw_params(&scene, hk50, false);
        assert!(
            p1_exile[0] > p0_exile[0] + 0.35,
            "Exile snow must build progressively outdoors: before={} after={}",
            p0_exile[0],
            p1_exile[0]
        );
        assert!(p1_hk50[0] >= 0.85 && p1_hk50[0] <= 0.95, "HK-50 stays heavily frosted: {p1_hk50:?}");

        // Near the Academy threshold (`dist = 2.8m < 30m`), Force disturbance spawns shards/motes/rings + cues!
        assert!(
            scene.instances.iter().any(|i| i.model.name.starts_with("__pr_polar_shard_")),
            "Force disturbance must spawn levitating glacial ice shards"
        );
        assert!(
            scene.instances.iter().any(|i| i.model.name.starts_with("__pr_polar_ring_")),
            "Force disturbance must spawn subtle Force-echo shimmer rings"
        );
        assert!(
            audio_cues.iter().any(|c| POLAR_FORCE_RESONANCE_SOUNDS.contains(c)),
            "Approaching Polar Force Disturbance must emit verified low-frequency resonance audio: {audio_cues:?}"
        );
    }

    #[test]
    fn polar_snow_shading_spares_face_frosts_hair_headgear_hk50_and_never_washes_chalk_white() {
        let sun = Vec3::new(0.58, 0.62, 0.53).normalize();
        let view = Vec3::new(0.0, -0.92, 0.38).normalize();
        let skin = Vec3::new(0.72, 0.56, 0.48);
        let dark_hair = Vec3::new(0.18, 0.14, 0.12);
        let hk_metal = Vec3::new(0.28, 0.31, 0.36);

        // 1. Hair crown (+Z normal, top of head) collects crisp visible snow.
        let hair_top = eval_polar_snow_surface(
            dark_hair, 0.72, 0.0,
            Vec3::new(-14.0, -52.0, 19.75), Vec3::new(0.0, -0.02, 0.11),
            Vec3::new(0.0, 0.05, 0.99), view, sun,
            [0.82, PolarSnowClass::HeadAndHair.code(), 18.11, 0.68],
        );
        // 2. Forward cheek/face (+Y normal, below hairline) stays protected from opaque chalk!
        let cheek = eval_polar_snow_surface(
            skin, 0.50, 0.0,
            Vec3::new(-14.0, -52.0, 19.64), Vec3::new(0.03, 0.08, 0.01),
            Vec3::new(0.15, 0.96, 0.22), view, sun,
            [0.82, PolarSnowClass::HeadAndHair.code(), 18.11, 0.68],
        );
        assert!(
            hair_top.coverage > 0.18 && hair_top.coverage <= 0.54,
            "Hair crown must collect crisp flecked non-swimcap snow: {}",
            hair_top.coverage
        );
        assert!(
            cheek.coverage < 0.05,
            "Eyes/cheeks/face MUST stay spared from chalky snow washout: {}",
            cheek.coverage
        );

        // 3. Headgear top rim & HK-50 shoulder/dome collect crisp snow and drop metallic -> dielectric.
        let helm_top = eval_polar_snow_surface(
            hk_metal, 0.32, 0.85,
            Vec3::new(-14.0, -52.0, 19.82), Vec3::new(0.0, 0.0, 0.08),
            Vec3::new(0.0, -0.10, 0.99), view, sun,
            [0.85, PolarSnowClass::Headgear.code(), 18.11, 0.85],
        );
        let hk_dome = eval_polar_snow_surface(
            hk_metal, 0.28, 0.88,
            Vec3::new(-59.7, 67.4, 19.65), Vec3::new(0.0, 0.0, 1.65),
            Vec3::new(0.05, 0.05, 0.99), view, sun,
            [0.88, PolarSnowClass::Hk50Droid.code(), 18.00, 0.95],
        );
        let hk_underside = eval_polar_snow_surface(
            hk_metal, 0.28, 0.88,
            Vec3::new(-59.7, 67.4, 18.60), Vec3::new(0.0, 0.0, 0.60),
            Vec3::new(0.0, 0.0, -0.95), view, sun,
            [0.88, PolarSnowClass::Hk50Droid.code(), 18.00, 0.95],
        );
        assert!(helm_top.coverage > 0.32, "Headgear top must collect snow: {}", helm_top.coverage);
        assert!(hk_dome.coverage > 0.45, "HK-50 dome/shoulders must collect snow: {}", hk_dome.coverage);
        assert!(hk_dome.out_roughness > 0.50 && hk_dome.out_metallic < 0.52, "Snow on HK-50 metal must become powdery dielectric");
        assert!(hk_underside.coverage < 0.001, "Downward undersides must collect zero snow: {}", hk_underside.coverage);

        // 4. Shaded vs. sunlit snow colour must have cool glacial-blue depth (NEVER flat 1,1,1 white).
        let shaded_dome = eval_polar_snow_surface(
            hk_metal, 0.28, 0.88,
            Vec3::new(-59.7, 67.4, 19.65), Vec3::new(0.0, 0.0, 1.65),
            Vec3::new(-0.55, -0.55, 0.63).normalize(), view, sun,
            [0.88, PolarSnowClass::Hk50Droid.code(), 18.00, 0.95],
        );
        assert!(
            shaded_dome.snow_srgb.z > shaded_dome.snow_srgb.x + 0.08,
            "Shadowed snow must read cool glacial blue, not flat grey/white: {:?}",
            shaded_dome.snow_srgb
        );
        assert!(
            hk_dome.out_srgb.max_element() <= 0.836,
            "Snow output must stay bloom-safe (<= 0.835): {:?}",
            hk_dome.out_srgb
        );
    }

    #[test]
    fn skin_vp_wgsl_parses_cleanly_with_polar_snow_functions() {
        let skin_vp = include_str!("skin_vp.wgsl");
        assert!(skin_vp.contains("fn apply_polar_snow_srgb("));
        assert!(skin_vp.contains("fn apply_polar_snow_pbr("));
        assert!(skin_vp.contains("fn polar_snow_vertex_factor("));

        // Live GPU/wgpu WGSL compilation & validation check (proves zero syntax/type/name errors
        // both standalone AND when concatenated with arb_modes.wgsl + shader.wgsl!).
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            }))
        })
        .expect("wgpu adapter available for live WGSL validation");
        let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("polar_snow_wgsl_test"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            memory_hints: Default::default(),
            trace: wgpu::Trace::Off,
        }))
        .expect("wgpu device for live WGSL validation");

        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let probe_wgsl = format!(
            "{skin_vp}\n\
             @group(0) @binding(0) var<storage, read_write> out_buf: array<vec4<f32>>;\n\
             @compute @workgroup_size(1) fn cs_probe() {{\n\
                 let ps = vec4<f32>(0.85, 4.0, 18.11, 0.95);\n\
                 let vf = polar_snow_vertex_factor(vec3<f32>(0.0, 0.0, 19.6), vec3<f32>(0.0, 0.0, 1.0), ps);\n\
                 let srgb = apply_polar_snow_srgb(vec3<f32>(0.3, 0.3, 0.35), vec3<f32>(0.0, 0.0, 19.6), vec3<f32>(0.0, 0.0, 0.1), vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, -3.0, 19.8), vec3<f32>(0.58, 0.62, 0.53), ps);\n\
                 let pbr = apply_polar_snow_pbr(vec3<f32>(0.1, 0.1, 0.12), 0.35, 0.85, vec3<f32>(0.0, 0.0, 19.6), vec3<f32>(0.0, 0.0, 0.1), vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, -3.0, 19.8), vec3<f32>(0.58, 0.62, 0.53), ps);\n\
                 out_buf[0] = vec4<f32>(srgb + pbr.albedo_lin + pbr.sparkle_lin + pbr.frost_rim_lin, vf + pbr.coverage);\n\
             }}\n"
        );
        let _m1 = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("skin_vp_polar_snow_probe"),
            source: wgpu::ShaderSource::Wgsl(probe_wgsl.into()),
        });
        let err1 = pollster::block_on(device.pop_error_scope());
        assert!(err1.is_none(), "skin_vp.wgsl polar_snow failed wgpu validation: {err1:?}");

        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let combined = format!(
            "{}\n{}\n{}",
            include_str!("arb_modes.wgsl"),
            skin_vp,
            include_str!("shader.wgsl")
        );
        let _m2 = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("arb_skin_vp_shader_combined"),
            source: wgpu::ShaderSource::Wgsl(combined.into()),
        });
        let err2 = pollster::block_on(device.pop_error_scope());
        assert!(
            err2.is_none(),
            "arb_modes.wgsl + skin_vp.wgsl + shader.wgsl failed wgpu validation: {err2:?}"
        );
    }

    #[test]
    fn polar_force_disturbance_orbits_shards_and_hides_inside_crash_interior_and_vision() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_polar_snow_state();
        let mut scene = Scene::blank();
        scene.area_module = "261tel".to_string();
        let body_m = make_test_model("pmbim", &["rootdummy"]);
        let exile = scene.add_instance_for_test(
            body_m,
            make_placed(ObjectKind::Creature, "pmbim", "exile", None, Vec3::new(-14.0, -54.0, 18.11)),
            None,
            false,
        );
        scene.instances[exile].base = Mat4::from_translation(Vec3::new(-14.0, -54.0, 18.11));
        scene.shadow_focus = Some(exile);

        step_polar_plateau(&mut scene, 0.1, true, 0.5, false);
        let shard_idx = scene
            .instances
            .iter()
            .position(|i| i.model.name == "__pr_polar_shard_0")
            .expect("primary academy disturbance shard spawned");
        let pos0 = scene.instances[shard_idx].base.w_axis.truncate();
        assert!(!scene.instances[shard_idx].hidden);

        // Advance 2.5s outdoors -> shard visibly orbits & bobs against gravity!
        for _ in 0..25 {
            step_polar_plateau(&mut scene, 0.1, true, 0.5, false);
        }
        let pos1 = scene.instances[shard_idx].base.w_axis.truncate();
        assert!(
            pos0.distance(pos1) > 0.25,
            "levitating ice shard must orbit smoothly over time: pos0={pos0:?} pos1={pos1:?}"
        );

        // Move Exile into `261telf` crash interior (X=854) -> disturbance hides cleanly!
        scene.instances[exile].base = Mat4::from_translation(Vec3::new(854.0, -210.0, 20.32));
        step_polar_plateau(&mut scene, 0.1, true, 0.5, false);
        assert!(
            scene.instances[shard_idx].hidden,
            "disturbance must hide when player is in 261telf crash interior"
        );

        // Move Exile into Polar Vision (Z=120) -> disturbance stays hidden!
        scene.instances[exile].base = Mat4::from_translation(Vec3::new(400.0, 391.0, 120.0));
        step_polar_plateau(&mut scene, 0.1, true, 0.5, false);
        assert!(
            scene.instances[shard_idx].hidden,
            "disturbance must hide inside The White Silence Polar Vision"
        );
    }
}
