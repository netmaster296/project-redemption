//! Wave 5 Lane C: Peragus Mining Facility (`101per..106per`) & Republic Cruiser *Harbinger*
//! (`151har..153har`) Early-Playthrough Atmospheric Lighting & Append-Only Particle Emitters.
//!
//! Strictly scoped to playable Peragus (`101per..106per`) and derelict *Harbinger* (`151har..153har`)
//! modules and disabled under `PR_VANILLA_LIGHTING=1`. **Explicitly excludes `154har`** so Project
//! Redemption's 3960 BBY Malachor V Command Ship Bridge flashback (`malachor_bridge.rs`) remains
//! 100% untouched.
//!
//! - **Cold Clinical Medbay (`101per`, `105per`):** Sterile cryo-cyan & pale surgical blue-white
//!   overhead lighting with slow drifting cryo-mist dust motes.
//! - **Volatile Peragian Mine Shafts & Fuel Depot (`102per`, `103per`, `104per`, `106per`):**
//!   Smoldering amber-ochre furnace illumination contrasting cold dark-basalt shaft shadow fill,
//!   paired with drifting mine dust and volatile peragian spark embers.
//! - **Derelict *Harbinger* (`151har`, `152har`, `153har`):** Austere Republic naval cold
//!   steel-blue corridors contrasting dying crimson-amber emergency distress beacons and drifting
//!   derelict ash / damaged-conduit sparks.
//! - Strictly append-only on `scene.emitters` (`scene.emitters.push` ONLY, zero removal/reindexing)
//!   and bloom-safe across every light and particle colour (`<= MAX_PERAGUS_EMISSIVE = 0.76`).

use std::f32::consts::TAU;
use std::rc::Rc;

use glam::Vec3;

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Geometry, Light, Material, Scene, SceneEmitter};

/// Bloom-safe emissive & dynamic-light ceiling enforced across all Peragus / Harbinger accents.
pub const MAX_PERAGUS_EMISSIVE: f32 = 0.76;

/// All retail module ResRefs enhanced by this atmospheric pass (`154har` intentionally excluded!).
pub const PERAGUS_HARBINGER_MODULES: [&str; 9] = [
    "101per",
    "102per",
    "103per",
    "104per",
    "105per",
    "106per",
    "151har",
    "152har",
    "153har",
];

/// Atmospheric lighting & particle biome across Peragus and the derelict *Harbinger*.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeragusAtmosphereZone {
    /// Cold clinical medbay / dormitory decks (`101per`, `105per`).
    ClinicalMedbay,
    /// Volatile amber mining tunnels, fuel depot, asteroid exterior & hangar (`102per`, `103per`, `104per`, `106per`).
    VolatileMineShaft,
    /// Derelict *Harbinger* command, crew & engine decks (`151har`, `152har`, `153har`).
    HarbingerDerelict,
}

/// Bloom-safe lighting palette for a Peragus / *Harbinger* atmospheric biome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeragusLightPalette {
    /// Primary overhead ambient/key colour (strictly `<= MAX_PERAGUS_EMISSIVE`).
    pub key_rgb: Vec3,
    /// Secondary contrast accent colour (strictly `<= MAX_PERAGUS_EMISSIVE`).
    pub accent_rgb: Vec3,
    /// Key light multiplier.
    pub key_intensity: f32,
    /// Accent light multiplier.
    pub accent_intensity: f32,
    /// Soft dust-mote particle colour.
    pub dust_rgb: [f32; 3],
    /// Volatile spark / ember particle colour.
    pub ember_rgb: [f32; 3],
}

/// Returns `true` strictly for playable Peragus (`101per..106per`) and derelict *Harbinger*
/// (`151har..153har`) when lighting overrides are enabled. Never activates on `154har`!
#[inline]
pub fn is_peragus_harbinger_module(module: &str) -> bool {
    if vanilla_lighting_override_disabled() {
        return false;
    }
    let low = module.trim().to_ascii_lowercase();
    PERAGUS_HARBINGER_MODULES.contains(&low.as_str())
}

/// Maps a Peragus or *Harbinger* module ResRef to its atmospheric lighting zone.
pub fn classify_peragus_module(module: &str) -> Option<PeragusAtmosphereZone> {
    match module.trim().to_ascii_lowercase().as_str() {
        "101per" | "105per" => Some(PeragusAtmosphereZone::ClinicalMedbay),
        "102per" | "103per" | "104per" | "106per" => Some(PeragusAtmosphereZone::VolatileMineShaft),
        "151har" | "152har" | "153har" => Some(PeragusAtmosphereZone::HarbingerDerelict),
        _ => None,
    }
}

/// Calibrated per-module atmospheric lighting grade applied to `scene.lighting` across Peragus
/// (`101per..106per`), giving backwater mining decks (`102per`, T3-M4's `103per` Fuel Depot,
/// `105per` Dormitories) deep, morbid high-contrast shadows & warm industrial amber-rust pools
/// while keeping gameplay sightlines crisp and `101per` exterior Administration Console windows
/// 100% fog-free for the deep-space starfield and fractured Peragus vista.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeragusModuleLightingGrade {
    pub dyn_ambient: [f32; 3],
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    pub fog_on: bool,
    pub fog_near: f32,
    pub fog_far: f32,
    pub fog_colour: [f32; 3],
    /// Non-zero engages `shader.wgsl`'s energy-conserving interior shading path (`mood_scale`
    /// shadow contrast + local fixture light pools) while keeping baked emissives at 100%.
    pub interior_light_boost: f32,
    /// Optional interior key-fixture tint & intensity applied when `interior_light_boost > 0`.
    pub interior_key_diffuse: [f32; 3],
    pub interior_key_intensity: f32,
    /// Scales `zone_light_palette` dynamic point-light intensity for this module.
    pub point_light_scale: f32,
}

/// Returns the calibrated per-module lighting grade for Peragus `101per..106per` (`None` outside
/// Peragus so `151har..153har` keep their existing naval lighting and `154har` stays untouched).
pub fn peragus_module_lighting_grade(module: &str) -> Option<PeragusModuleLightingGrade> {
    match module.trim().to_ascii_lowercase().as_str() {
        // 101per Administration Level: cool clinical shadows + ZERO fog washout (matching vanilla
        // 101per.are SunFogOn = 0) so stars, molten Peragus II, and drifting asteroids shine
        // crisply through the Administration Console panoramic viewport windows!
        "101per" => Some(PeragusModuleLightingGrade {
            dyn_ambient: [0.21, 0.24, 0.27],
            hemi_sky: [0.13, 0.17, 0.20],
            hemi_ground: [0.09, 0.09, 0.10],
            fog_on: false,
            fog_near: 180.0,
            fog_far: 520.0,
            fog_colour: [0.02, 0.03, 0.04],
            interior_light_boost: 0.34,
            interior_key_diffuse: [0.56, 0.72, 0.82],
            interior_key_intensity: 0.36,
            point_light_scale: 0.76,
        }),
        // 102per Mining Tunnels: dark morbid backwater basalt shadows with pockets of rusted
        // industrial amber work-light contrast (readable corridors, zero washed-out grey fill).
        "102per" => Some(PeragusModuleLightingGrade {
            dyn_ambient: [0.15, 0.14, 0.15],
            hemi_sky: [0.08, 0.09, 0.11],
            hemi_ground: [0.08, 0.05, 0.03],
            fog_on: true,
            fog_near: 18.0,
            fog_far: 115.0,
            fog_colour: [0.045, 0.042, 0.048],
            interior_light_boost: 0.42,
            interior_key_diffuse: [0.76, 0.48, 0.22],
            interior_key_intensity: 0.44,
            point_light_scale: 0.68,
        }),
        // 103per Fuel Depot (T3-M4's playable Peragus section!): rich dark industrial steel
        // shadows contrasting smoldering amber-rust fuel sumps so T3-M4's chassis, mining laser,
        // sonic mines, and patrolling droids pop crisply without bright washed-out fill.
        "103per" => Some(PeragusModuleLightingGrade {
            dyn_ambient: [0.14, 0.13, 0.13],
            hemi_sky: [0.075, 0.078, 0.092],
            hemi_ground: [0.09, 0.05, 0.025],
            fog_on: true,
            fog_near: 22.0,
            fog_far: 135.0,
            fog_colour: [0.048, 0.036, 0.032],
            interior_light_boost: 0.44,
            interior_key_diffuse: [0.78, 0.44, 0.18],
            interior_key_intensity: 0.42,
            point_light_scale: 0.66,
        }),
        // 104per Asteroid Exterior: leave `scene.lighting` untouched so Lane C's Burning Core
        // directional sun/starfield lighting in `planetary_lighting.toml` remains authoritative.
        "104per" => None,
        // 105per Dormitories: morbid abandoned quarters under dim emergency slate-blue shadows,
        // preserving the subtle light cryo fog & fumes from the nonstop MAX-setting fire-suppression
        // cryo turrets and collapsed-tunnel explosion (#243 / Entry #123)!
        "105per" => Some(PeragusModuleLightingGrade {
            dyn_ambient: [0.15, 0.17, 0.21],
            hemi_sky: [0.09, 0.12, 0.16],
            hemi_ground: [0.06, 0.07, 0.09],
            fog_on: true,
            fog_near: 22.0,
            fog_far: 135.0,
            fog_colour: [0.085, 0.115, 0.145],
            interior_light_boost: 0.36,
            interior_key_diffuse: [0.46, 0.64, 0.78],
            interior_key_intensity: 0.34,
            point_light_scale: 0.74,
        }),
        // 106per Hangar Bay: cavernous shadowed bay facing the open Peragus asteroid void.
        "106per" => Some(PeragusModuleLightingGrade {
            dyn_ambient: [0.17, 0.19, 0.22],
            hemi_sky: [0.11, 0.14, 0.18],
            hemi_ground: [0.08, 0.07, 0.06],
            fog_on: true,
            fog_near: 48.0,
            fog_far: 230.0,
            fog_colour: [0.048, 0.056, 0.068],
            interior_light_boost: 0.0,
            interior_key_diffuse: [0.0, 0.0, 0.0],
            interior_key_intensity: 0.0,
            point_light_scale: 0.78,
        }),
        _ => None,
    }
}

/// Framed exterior deep-space asteroid cluster `(world_pos, yaw_rad, drift_rad_s, bob_amp_m, bob_hz)`
/// placed strictly behind and framing the docked Republic cruiser *Harbinger* (`101perzc`
/// `V_Hammrhd01`, `X = [-25.8, 230.1]`, `Y = [-152.1, -85.5]`, `Z = [-42.9, 69.4]`) with
/// `>= 31 m` behind `Y_min = -152.1` (`>= 39 m` worst-corner Euclidean hull clearance) and
/// unobstructed sightlines through the `101per` Administration Console South viewport glass
/// (`PER_Wn01` `X = [71.0, 104.4]`, `Y = [-83.5, -77.9]`, `Z = [7.5, 18.4]`; console `comppnl003`
/// at `(87.74, -71.76, 9.56)`), zero walkmesh collision, unfogged!
pub const ADMIN_VISTA_ASTEROID_SPECS: [([f32; 3], f32, f32, f32, f32); 4] = [
    ([62.0, -186.0, 52.0], 0.42, 0.022, 0.55, 0.06),
    ([84.0, -214.0, 64.0], 1.85, -0.016, 0.70, 0.045),
    ([114.0, -194.0, 56.0], 3.10, 0.026, 0.45, 0.075),
    ([88.0, -184.0, -14.0], 4.60, -0.014, 0.80, 0.04),
];

/// Exterior molten-Peragus rim light position strictly beyond the *Harbinger* hull (`Y <= -185`,
/// `53.9 m` behind `Y_min = -152.1`, `64.2 m` clear of `V_Hammrhd01`) illuminating the framed
/// deep-space asteroid cluster without encroaching on the *Harbinger* hull or interior deck.
pub const ADMIN_VISTA_RIM_LIGHT_POS: [f32; 3] = [88.0, -206.0, 48.0];
pub const ADMIN_VISTA_RIM_LIGHT_RADIUS: f32 = 110.0;

/// Returns the calibrated 3951 BBY bloom-safe lighting & particle palette for `zone`.
pub fn zone_light_palette(zone: PeragusAtmosphereZone) -> PeragusLightPalette {
    match zone {
        PeragusAtmosphereZone::ClinicalMedbay => PeragusLightPalette {
            key_rgb: Vec3::new(0.42, 0.66, 0.74),
            accent_rgb: Vec3::new(0.28, 0.50, 0.66),
            key_intensity: 0.76,
            accent_intensity: 0.48,
            dust_rgb: [0.54, 0.70, 0.75],
            ember_rgb: [0.38, 0.64, 0.72],
        },
        PeragusAtmosphereZone::VolatileMineShaft => PeragusLightPalette {
            key_rgb: Vec3::new(0.74, 0.42, 0.13),
            accent_rgb: Vec3::new(0.28, 0.40, 0.52),
            key_intensity: 0.78,
            accent_intensity: 0.50,
            dust_rgb: [0.64, 0.48, 0.30],
            ember_rgb: [0.75, 0.38, 0.10],
        },
        PeragusAtmosphereZone::HarbingerDerelict => PeragusLightPalette {
            key_rgb: Vec3::new(0.36, 0.54, 0.72),
            accent_rgb: Vec3::new(0.72, 0.22, 0.12),
            key_intensity: 0.86,
            accent_intensity: 0.78,
            dust_rgb: [0.50, 0.58, 0.68],
            ember_rgb: [0.74, 0.28, 0.12],
        },
    }
}

#[derive(Clone, Debug)]
struct ManagedPeragusLight {
    light_index: usize,
    base_rgb: Vec3,
    base_radius: f32,
    base_mult: f32,
    pulse_hz: f32,
    phase: f32,
    is_volatile: bool,
}

#[derive(Clone, Debug)]
struct DriftingVistaAsteroid {
    instance: usize,
    base_pos: Vec3,
    base_yaw: f32,
    drift_rad_s: f32,
    bob_amp_m: f32,
    bob_hz: f32,
    phase: f32,
}

/// Live runtime state handle returned by [`apply_peragus_atmosphere`] and ticked per frame
/// by [`update_peragus_atmosphere`].
#[derive(Clone, Debug, Default)]
pub struct PeragusAtmosphereState {
    pub active: bool,
    pub zone: Option<PeragusAtmosphereZone>,
    lights: Vec<ManagedPeragusLight>,
    emitter_indices: Vec<usize>,
    vista_asteroids: Vec<DriftingVistaAsteroid>,
    clock_s: f32,
}

impl PeragusAtmosphereState {
    pub fn managed_light_count(&self) -> usize {
        self.lights.len()
    }

    pub fn emitter_count(&self) -> usize {
        self.emitter_indices.len()
    }

    pub fn emitter_indices(&self) -> &[usize] {
        &self.emitter_indices
    }

    pub fn vista_asteroid_count(&self) -> usize {
        self.vista_asteroids.len()
    }
}

/// Verified landmark anchor sets `(pos, is_accent)` per module derived from retail `.lyt`/`.wok`.
fn module_anchor_specs(module_low: &str) -> &'static [([f32; 3], bool, f32)] {
    match module_low {
        // 101per: Medbay wakeup room (101per2a), Admin Hub (101peri), Atrium (101peras)
        "101per" => &[
            ([-1.5, 21.0, 12.2], false, 18.0),
            ([86.0, -24.0, 13.4], false, 28.0),
            ([84.0, -64.0, 11.2], true, 24.0),
        ],
        // 102per: Mining Tunnels west shaft (102pery), upper hub (102pera), connector (102pergg)
        // Tighter localized pools so deep basalt shadow corridors separate each industrial work lamp.
        "102per" => &[
            ([-52.0, -56.0, 6.8], false, 20.0),
            ([-18.0, 28.0, 6.8], true, 18.0),
            ([-54.0, -4.0, 6.8], false, 17.0),
        ],
        // 103per: Fuel Depot upper catwalk (103pera), lower fuel floor (103pers), north sump (103perp)
        "103per" => &[
            ([-46.0, 18.0, 25.8], false, 20.0),
            ([-28.0, 16.0, 16.5], false, 22.0),
            ([-30.0, 50.0, 16.2], true, 18.0),
        ],
        // 104per: Asteroid Exterior spacewalk hull catwalk (104pera)
        "104per" => &[
            ([12.0, -142.0, 267.0], false, 40.0),
            ([-36.0, -146.0, 263.0], true, 36.0),
        ],
        // 105per: Dormitories central bay (105pero) & east wing (105peri)
        "105per" => &[
            ([-18.0, -40.0, 12.6], false, 24.0),
            ([10.0, 8.0, 12.6], true, 22.0),
        ],
        // 106per: Hangar Bay 25/106 main floor (106per01) & upper gantries (106per10/12)
        "106per" => &[
            ([-18.0, 6.0, 5.2], false, 32.0),
            ([20.0, 34.0, 13.8], true, 24.0),
            ([-24.0, 32.0, 13.8], false, 24.0),
        ],
        // 151har: Harbinger Command Deck bridge (151har01) & command corridor (151har02/16)
        "151har" => &[
            ([34.0, 148.0, 3.4], false, 20.0),
            ([44.0, 122.0, 2.7], true, 18.0),
            ([42.0, 60.0, 2.6], true, 18.0),
        ],
        // 152har: Harbinger Medbay hall (152har36) & crew quarters flanks (152har30/28)
        "152har" => &[
            ([26.0, -27.0, 2.7], false, 26.0),
            ([0.0, -14.0, 2.6], true, 18.0),
            ([72.0, -34.0, 2.6], true, 18.0),
        ],
        // 153har: Harbinger Engine Deck main turbine bay (153harrr) & reactor bay (153harmm)
        "153har" => &[
            ([98.0, 20.0, 2.6], false, 26.0),
            ([60.0, -34.0, 2.8], true, 22.0),
            ([88.0, -16.0, 2.4], true, 20.0),
        ],
        _ => &[],
    }
}

fn build_mote_texture(name: &str, rgb: [u8; 3], crisp_spark: bool) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    let exp = if crisp_spark { 3.2 } else { 2.2 };
    let peak_a = if crisp_spark { 224.0 } else { 190.0 };
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let core = (1.0 - r.clamp(0.0, 1.0)).powf(exp);
            let off = (y * SZ + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (core * peak_a).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

fn push_peragus_light(
    scene: &mut Scene,
    out: &mut Vec<ManagedPeragusLight>,
    position: Vec3,
    rgb: Vec3,
    radius: f32,
    multiplier: f32,
    pulse_hz: f32,
    phase: f32,
    is_volatile: bool,
) {
    let clamped_rgb = rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_PERAGUS_EMISSIVE));
    let owner = scene.instances.len().saturating_sub(1);
    let idx = scene.lights.len();
    scene.lights.push(Light {
        position,
        colour: clamped_rgb * multiplier,
        plain: clamped_rgb,
        radius,
        ambient_only: false,
        lights_objects: true,
        affect_dynamic: true,
        dynamic_type: true,
        shadow: false,
        dyn_type: 1,
        priority: 3,
        fading: false,
        shadow_radius: 0.0,
        vertical: 0.0,
        owner,
        node: None,
        base: (clamped_rgb, radius, multiplier),
        flare_radius: 0.0,
        flares: Vec::new(),
    });
    out.push(ManagedPeragusLight {
        light_index: idx,
        base_rgb: clamped_rgb,
        base_radius: radius,
        base_mult: multiplier,
        pulse_hz,
        phase,
        is_volatile,
    });
}

/// Appends one floating dust or volatile spark-ember `SceneEmitter` (STRICTLY APPEND-ONLY!).
#[allow(clippy::too_many_arguments)]
fn append_atmosphere_emitter(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    span_xy: (f32, f32),
    birthrate: f32,
    color_start: [f32; 3],
    color_end: [f32; 3],
    is_spark: bool,
    tex: Rc<LoadedTexture>,
) -> usize {
    let placed = Placed {
        kind: ObjectKind::Placeable,
        object: None,
        model: name.to_string(),
        position: pos.to_array(),
        facing: 0.0,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template: name.to_string(),
    };
    let anchor_inst = scene.add_synthetic_item(
        name,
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
        blend: if is_spark {
            ParticleBlend::Lighten
        } else {
            ParticleBlend::Normal
        },
        spawn_type: 0,
        flags: particles::flag::RANDOM,
        grid: (1, 1),
        texture: name.to_string(),
        chunk: None,
        two_sided: false,
        looping: true,
        render_order: 1,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    };
    let mut vals = Values::default();
    vals.set(particles::key::BIRTHRATE, &[birthrate]);
    vals.set(particles::key::LIFE_EXP, &[if is_spark { 3.2 } else { 6.4 }]);
    vals.set(particles::key::VELOCITY, &[if is_spark { 0.42 } else { 0.10 }]);
    vals.set(particles::key::RANDVEL, &[if is_spark { 0.55 } else { 0.16 }]);
    vals.set(particles::key::GRAV, &[if is_spark { -0.18 } else { 0.04 }]);
    vals.set(particles::key::DRAG, &[if is_spark { 0.48 } else { 0.34 }]);
    vals.set(particles::key::SPREAD, &[if is_spark { 1.15 } else { 0.65 }]);
    vals.set(particles::key::XSIZE, &[span_xy.0]);
    vals.set(particles::key::YSIZE, &[span_xy.1]);
    vals.set(particles::key::SIZE_START, &[if is_spark { 0.032 } else { 0.024 }]);
    vals.set(particles::key::SIZE_MID, &[if is_spark { 0.046 } else { 0.040 }]);
    vals.set(particles::key::SIZE_END, &[0.014]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[if is_spark { 0.46 } else { 0.28 }]);
    vals.set(particles::key::ALPHA_END, &[0.0]);
    vals.set(particles::key::COLOR_START, &color_start);
    vals.set(particles::key::COLOR_MID, &color_start);
    vals.set(particles::key::COLOR_END, &color_end);

    let emitter_idx = scene.emitters.len();
    scene.emitters.push(SceneEmitter {
        instance: anchor_inst,
        node: 0,
        emitter: Emitter::new(def, vals),
        texture: Some(tex),
        fogged: false,
        anim_time: None,
        target: None,
    });
    emitter_idx
}

/// Initializes Peragus (`101per..106per`) and derelict *Harbinger* (`151har..153har`) atmospheric
/// lighting and strictly append-only floating dust & volatile spark-ember emitters on area load.
///
/// Strictly returns an inactive default state on `154har`, non-Peragus/Harbinger modules, or
/// whenever `PR_VANILLA_LIGHTING=1` is set.
pub fn apply_peragus_atmosphere(scene: &mut Scene) -> PeragusAtmosphereState {
    if !is_peragus_harbinger_module(&scene.area_module) {
        return PeragusAtmosphereState::default();
    }
    let module_low = scene.area_module.trim().to_ascii_lowercase();
    let Some(zone) = classify_peragus_module(&module_low) else {
        return PeragusAtmosphereState::default();
    };
    let pal = zone_light_palette(zone);
    let anchors = module_anchor_specs(&module_low);

    let mut state = PeragusAtmosphereState {
        active: true,
        zone: Some(zone),
        lights: Vec::new(),
        emitter_indices: Vec::new(),
        vista_asteroids: Vec::new(),
        clock_s: 0.0,
    };

    let point_light_scale = if let Some(grade) = peragus_module_lighting_grade(&module_low) {
        scene.lighting.dyn_ambient = grade.dyn_ambient;
        scene.lighting.hemi_sky = grade.hemi_sky;
        scene.lighting.hemi_ground = grade.hemi_ground;
        scene.lighting.fog_on = grade.fog_on;
        scene.lighting.fog_near = grade.fog_near;
        scene.lighting.fog_far = grade.fog_far;
        scene.lighting.fog_colour = grade.fog_colour;
        if grade.interior_light_boost > 0.001 {
            scene.lighting.interior_light_boost = grade.interior_light_boost;
            scene.lighting.diffuse = grade.interior_key_diffuse;
            scene.lighting.sun_intensity = grade.interior_key_intensity;
            scene.lighting.sun_map_enabled = false;
            scene.lighting.shadow_strength = 0.0;
        }
        grade.point_light_scale
    } else {
        1.0
    };

    // 101per Administration Console exterior deep-space vista: clear fog flags on exterior
    // viewport hull/cruiser/asteroid meshes (`101perbl`, `101perzc` *Harbinger*) and frame
    // slow-drifting backlit Peragus asteroids strictly behind and framing the *Harbinger*
    // outside the South Administration Console panoramic windows, illuminated by molten Peragus
    // planetary rim light.
    if module_low == "101per" {
        for item in &mut scene.items {
            let inst_name = scene
                .instances
                .get(item.instance)
                .map(|i| i.model.name.trim().to_ascii_lowercase())
                .unwrap_or_default();
            if inst_name == "101perbl"
                || inst_name == "101perzc"
                || inst_name.contains("asteroid_drift")
            {
                item.affected_by_fog = false;
            }
        }
        for (idx, &(pos_arr, yaw_rad, drift_rad_s, bob_amp_m, bob_hz)) in
            ADMIN_VISTA_ASTEROID_SPECS.iter().enumerate()
        {
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: "pr_per_asteroid_drift".to_string(),
                position: pos_arr,
                facing: yaw_rad,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: "pr_per_asteroid_drift".to_string(),
            };
            let inst_idx = scene.add_synthetic_item(
                "pr_per_asteroid_drift",
                placed,
                Geometry::default(),
                Material::default(),
                false,
                true,
                false,
            );
            state.vista_asteroids.push(DriftingVistaAsteroid {
                instance: inst_idx,
                base_pos: Vec3::from(pos_arr),
                base_yaw: yaw_rad,
                drift_rad_s,
                bob_amp_m,
                bob_hz,
                phase: idx as f32 * 1.45,
            });
        }
        // Dedicated exterior molten-Peragus rim light strictly beyond the *Harbinger* hull
        // (`Y = -206`, `53.9 m` behind `Y_min = -152.1`, `> 120 m` outside the interior glass)
        // so the drifting deep-space asteroid silhouettes gleam warmly against the starfield
        // without touching the *Harbinger* hull interior or brightening the Administration room.
        push_peragus_light(
            scene,
            &mut state.lights,
            Vec3::from(ADMIN_VISTA_RIM_LIGHT_POS),
            Vec3::new(0.76, 0.42, 0.16),
            ADMIN_VISTA_RIM_LIGHT_RADIUS,
            0.95,
            0.09,
            0.4,
            false,
        );
    }

    let dust_rgb_u8 = [
        (pal.dust_rgb[0] * 255.0).round() as u8,
        (pal.dust_rgb[1] * 255.0).round() as u8,
        (pal.dust_rgb[2] * 255.0).round() as u8,
    ];
    let ember_rgb_u8 = [
        (pal.ember_rgb[0] * 255.0).round() as u8,
        (pal.ember_rgb[1] * 255.0).round() as u8,
        (pal.ember_rgb[2] * 255.0).round() as u8,
    ];
    let dust_tex = build_mote_texture("__pr_per_dust_mote", dust_rgb_u8, false);
    let ember_tex = build_mote_texture("__pr_per_spark_ember", ember_rgb_u8, true);

    for (idx, &(pos_arr, is_accent, radius)) in anchors.iter().enumerate() {
        let pos = Vec3::from(pos_arr);
        let (rgb, mult, is_volatile) = if is_accent {
            (
                pal.accent_rgb,
                pal.accent_intensity * point_light_scale,
                zone == PeragusAtmosphereZone::HarbingerDerelict,
            )
        } else {
            (
                pal.key_rgb,
                pal.key_intensity * point_light_scale,
                zone == PeragusAtmosphereZone::VolatileMineShaft,
            )
        };
        let pulse_hz = if is_volatile { 0.42 + idx as f32 * 0.09 } else { 0.12 + idx as f32 * 0.04 };
        push_peragus_light(
            scene,
            &mut state.lights,
            pos,
            rgb,
            radius,
            mult,
            pulse_hz,
            idx as f32 * 1.15,
            is_volatile,
        );

        let dust_name = format!("__pr_per_dust_{module_low}_{idx:02}");
        state.emitter_indices.push(append_atmosphere_emitter(
            scene,
            &dust_name,
            pos - Vec3::new(0.0, 0.0, 0.6),
            (14.0, 14.0),
            if zone == PeragusAtmosphereZone::ClinicalMedbay { 7.5 } else { 9.0 },
            pal.dust_rgb,
            [pal.dust_rgb[0] * 0.72, pal.dust_rgb[1] * 0.72, pal.dust_rgb[2] * 0.76],
            false,
            dust_tex.clone(),
        ));

        // Append subtle volatile spark embers in mine shafts / fuel bays and damaged Harbinger decks!
        if zone != PeragusAtmosphereZone::ClinicalMedbay && idx < 2 {
            let ember_name = format!("__pr_per_ember_{module_low}_{idx:02}");
            state.emitter_indices.push(append_atmosphere_emitter(
                scene,
                &ember_name,
                pos - Vec3::new(0.0, 0.0, 1.4),
                (10.0, 10.0),
                if zone == PeragusAtmosphereZone::VolatileMineShaft { 6.5 } else { 5.0 },
                pal.ember_rgb,
                [pal.ember_rgb[0] * 0.55, pal.ember_rgb[1] * 0.35, pal.ember_rgb[2] * 0.30],
                true,
                ember_tex.clone(),
            ));
        }
    }

    state
}

/// Steps Peragus / *Harbinger* atmospheric lights (subtle volatile furnace flicker & derelict
/// emergency distress pulse). Pure zero-allocation per-frame update; no-op outside scope.
pub fn update_peragus_atmosphere(state: &mut PeragusAtmosphereState, scene: &mut Scene, dt: f32) {
    if !state.active || !is_peragus_harbinger_module(&scene.area_module) {
        return;
    }
    let dt = dt.clamp(0.0, 0.25);
    state.clock_s += dt;
    let t = state.clock_s;

    for ml in &state.lights {
        if let Some(light) = scene.lights.get_mut(ml.light_index) {
            let wave = (t * ml.pulse_hz * TAU + ml.phase).sin();
            let harmonic = (t * ml.pulse_hz * 2.3 * TAU + ml.phase * 1.7).cos();
            let mod_amp = if ml.is_volatile { 0.14 } else { 0.04 };
            let mult = (ml.base_mult * (1.0 + mod_amp * (0.72 * wave + 0.28 * harmonic)))
                .clamp(0.30, 1.12);
            let rgb = ml.base_rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_PERAGUS_EMISSIVE));
            light.colour = rgb * mult;
            light.plain = rgb;
            light.radius = ml.base_radius * (1.0 + 0.03 * wave);
        }
    }
    for ast in &state.vista_asteroids {
        let yaw = ast.base_yaw + t * ast.drift_rad_s;
        let dz = (t * ast.bob_hz * TAU + ast.phase).sin() * ast.bob_amp_m;
        let dx = (t * ast.bob_hz * 0.55 * TAU + ast.phase * 1.3).cos() * (ast.bob_amp_m * 0.65);
        scene.set_transform(ast.instance, ast.base_pos + Vec3::new(dx, 0.0, dz), yaw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn peragus_atmosphere_is_strictly_scoped_and_protects_154har() {
        for m in PERAGUS_HARBINGER_MODULES {
            assert!(is_peragus_harbinger_module(m), "{m} must activate");
            assert!(is_peragus_harbinger_module(&m.to_ascii_uppercase()));
            assert!(classify_peragus_module(m).is_some());
        }
        // 154har MUST NEVER activate (protected for malachor_bridge.rs!), nor any other planet!
        for excluded in ["154har", "154HAR", "201tel", "231tel", "262tel", "301nar", "003ebo", ""] {
            assert!(
                !is_peragus_harbinger_module(excluded),
                "{excluded} must NEVER activate peragus_atmosphere"
            );
            let mut scene = Scene::blank();
            scene.area_module = excluded.to_string();
            let state = apply_peragus_atmosphere(&mut scene);
            assert!(!state.active);
            assert_eq!(state.managed_light_count(), 0);
            assert_eq!(state.emitter_count(), 0);
            assert!(scene.lights.is_empty());
            assert!(scene.emitters.is_empty());
        }
    }

    #[test]
    fn lighting_contrasts_clinical_medbay_volatile_mines_and_harbinger_bloom_safe() {
        let med = zone_light_palette(PeragusAtmosphereZone::ClinicalMedbay);
        let mine = zone_light_palette(PeragusAtmosphereZone::VolatileMineShaft);
        let harb = zone_light_palette(PeragusAtmosphereZone::HarbingerDerelict);

        // Medbay is cold clinical cryo-cyan (B > R)
        assert!(med.key_rgb.z > med.key_rgb.x + 0.20);
        // Mine shaft is volatile warm amber (R > G > B)
        assert!(mine.key_rgb.x > mine.key_rgb.y && mine.key_rgb.y > mine.key_rgb.z);
        // Harbinger pairs cold naval steel-blue key with crimson-amber emergency accent
        assert!(harb.key_rgb.z > harb.key_rgb.x);
        assert!(harb.accent_rgb.x > 0.65 && harb.accent_rgb.z < 0.20);

        for zone in [
            PeragusAtmosphereZone::ClinicalMedbay,
            PeragusAtmosphereZone::VolatileMineShaft,
            PeragusAtmosphereZone::HarbingerDerelict,
        ] {
            let p = zone_light_palette(zone);
            assert!(p.key_rgb.max_element() <= MAX_PERAGUS_EMISSIVE + 1e-5);
            assert!(p.accent_rgb.max_element() <= MAX_PERAGUS_EMISSIVE + 1e-5);
            assert!(p.dust_rgb.iter().copied().fold(0.0_f32, f32::max) <= MAX_PERAGUS_EMISSIVE + 1e-5);
            assert!(p.ember_rgb.iter().copied().fold(0.0_f32, f32::max) <= MAX_PERAGUS_EMISSIVE + 1e-5);
        }
    }

    #[test]
    fn emitters_are_strictly_append_only_and_lights_animate_cleanly() {
        let mut scene = Scene::blank();
        scene.area_module = "103per".to_string();

        let dummy_tex = build_mote_texture("preexisting", [128, 128, 128], false);
        let e0 = append_atmosphere_emitter(
            &mut scene,
            "pre_emitter_0",
            Vec3::ZERO,
            (1.0, 1.0),
            1.0,
            [0.4, 0.4, 0.4],
            [0.4, 0.4, 0.4],
            false,
            dummy_tex.clone(),
        );
        let e1 = append_atmosphere_emitter(
            &mut scene,
            "pre_emitter_1",
            Vec3::ZERO,
            (1.0, 1.0),
            1.0,
            [0.4, 0.4, 0.4],
            [0.4, 0.4, 0.4],
            false,
            dummy_tex,
        );
        assert_eq!((e0, e1), (0, 1));

        let mut state = apply_peragus_atmosphere(&mut scene);
        assert!(state.active);
        assert_eq!(state.zone, Some(PeragusAtmosphereZone::VolatileMineShaft));
        assert_eq!(state.managed_light_count(), 3);
        assert_eq!(state.emitter_count(), 5);
        assert_eq!(scene.emitters.len(), 7);
        assert_eq!(scene.emitters[0].emitter.def.texture, "pre_emitter_0");
        assert_eq!(scene.emitters[1].emitter.def.texture, "pre_emitter_1");
        assert!(state.emitter_indices().iter().all(|&i| i >= 2));

        let c0 = scene.lights[0].colour;
        for _ in 0..15 {
            update_peragus_atmosphere(&mut state, &mut scene, 0.1);
        }
        assert_ne!(c0, scene.lights[0].colour, "Volatile mine-shaft light must flicker subtly");
        for l in &scene.lights {
            assert!(l.plain.max_element() <= MAX_PERAGUS_EMISSIVE + 1e-5);
        }
    }

    #[test]
    fn toml_fragment_parses_cleanly_protects_154har_and_has_zero_non_ascii_or_retain() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest_dir.parent().unwrap().parent().unwrap();
        let toml_path = repo_root
            .join("tools")
            .join("assets")
            .join("peragus_harbinger_overhaul_fragment.toml");
        let toml_src = std::fs::read_to_string(&toml_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", toml_path.display()));

        assert!(
            toml_src.bytes().all(|b| b.is_ascii()),
            "peragus_harbinger_overhaul_fragment.toml must be strictly pure ASCII"
        );
        let rs_src = include_str!("peragus_atmosphere.rs");
        assert!(
            rs_src.bytes().all(|b| b.is_ascii()),
            "peragus_atmosphere.rs must be strictly pure ASCII"
        );
        let prod_src = rs_src.split("#[cfg(test)]").next().unwrap_or(rs_src);
        let forbidden_retain = concat!("emitters.", "retain");
        assert!(
            prod_src
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .all(|l| !l.contains(forbidden_retain)),
            "peragus_atmosphere.rs production code must stay strictly append-only on scene.emitters"
        );

        let real_pack = repo_root.join("pack");
        for stem in [
            "pr_per_asteroid_drift.glb",
            "pr_per_kolto_stasis.glb",
            "pr_per_fuel_manifold.glb",
            "pr_har_hull_rib.glb",
        ] {
            let glb_path = real_pack.join("models").join(stem);
            assert!(glb_path.is_file(), "missing committed Peragus/Harbinger GLB: {}", glb_path.display());
            let asset = crate::redeemed_glb::GlbAsset::load(&glb_path)
                .unwrap_or_else(|e| panic!("failed to parse {}: {e}", glb_path.display()));
            assert!(asset.odyssey_z_up, "{stem} must declare extras.odyssey_z_up == true");
            assert!(!asset.primitives.is_empty(), "{stem} must contain mesh primitives");
        }
        let parsed = crate::env_overhaul::parse_room_replacements_toml(&toml_src, &real_pack);

        assert_eq!(parsed.len(), 34, "expected all 34 verified Peragus/Harbinger placements");
        assert!(
            parsed.iter().all(|e| !e.modules.iter().any(|m| m == "154har")),
            "154har MUST NEVER receive Peragus/Harbinger replacements"
        );
        assert!(
            parsed
                .iter()
                .all(|e| e.modules.len() == 1 && PERAGUS_HARBINGER_MODULES.contains(&e.modules[0].as_str())),
            "every placement must be strictly scoped to 101per..106per or 151har..153har"
        );
    }

    #[test]
    fn t3_fuel_depot_103per_and_mining_tunnels_102per_are_darker_moody_yet_readable() {
        for m in ["102per", "103per"] {
            let mut scene = Scene::blank();
            scene.area_module = m.to_string();
            let state = apply_peragus_atmosphere(&mut scene);
            assert!(state.active);
            // Deeper moody ambient/hemi than old over-bright `[0.26..0.32]` fill, yet strictly
            // above pitch-black floor so corridors, mines, and T3-M4 remain crisp and readable!
            let dyn_luma = scene.lighting.dyn_ambient[0] * 0.30
                + scene.lighting.dyn_ambient[1] * 0.59
                + scene.lighting.dyn_ambient[2] * 0.11;
            let hemi_luma = scene.lighting.hemi_sky[0] * 0.30
                + scene.lighting.hemi_sky[1] * 0.59
                + scene.lighting.hemi_sky[2] * 0.11;
            assert!(
                (0.12..=0.18).contains(&dyn_luma),
                "{m} dyn_ambient luma {dyn_luma:.3} should be moody yet readable"
            );
            assert!(
                (0.06..=0.12).contains(&hemi_luma),
                "{m} hemi_sky luma {hemi_luma:.3} should drive deep interior contrast"
            );
            assert!(
                scene.lighting.interior_light_boost >= 0.38,
                "{m} must enable interior_light_boost for mood_scale contrast + warm fixture pools"
            );
            assert!(
                scene.lighting.fog_on && scene.lighting.fog_colour[0] < 0.06,
                "{m} fog should be dark industrial haze, not bright grey-cyan"
            );
            assert!(
                scene.lights.iter().all(|l| l.radius <= 24.0),
                "{m} dynamic lights should form localized industrial pools, not room-wide wash"
            );
        }
        // Verify 105per Dormitories preserves light cryo fire-suppression fog & fumes (#243)
        let mut s105 = Scene::blank();
        s105.area_module = "105per".to_string();
        let st105 = apply_peragus_atmosphere(&mut s105);
        assert!(st105.active);
        assert!(
            s105.lighting.fog_on
                && s105.lighting.fog_colour[2] > s105.lighting.fog_colour[0]
                && s105.lighting.fog_colour[2] >= 0.12,
            "105per must preserve light cool cryo fire-suppression fog ({:?})",
            s105.lighting.fog_colour
        );
        // Verify 154har remains completely untouched (no lighting grade, no state).
        assert!(peragus_module_lighting_grade("154har").is_none());
    }

    #[test]
    fn admin_console_101per_disables_fog_and_frames_unfogged_drifting_asteroids() {
        let mut scene = Scene::blank();
        scene.area_module = "101per".to_string();
        scene.lighting.fog_on = true;
        scene.lighting.fog_near = 28.0;
        scene.lighting.fog_far = 165.0;
        scene.lighting.fog_colour = [0.11, 0.14, 0.13];

        let mut state = apply_peragus_atmosphere(&mut scene);
        assert!(state.active);
        assert!(
            !scene.lighting.fog_on,
            "101per must disable fog so stars and Peragus outside Admin Console windows never wash out"
        );
        assert_eq!(state.vista_asteroid_count(), ADMIN_VISTA_ASTEROID_SPECS.len());
        let ast_instances: Vec<_> = scene
            .instances
            .iter()
            .filter(|i| i.placed.model == "pr_per_asteroid_drift")
            .collect();
        assert_eq!(ast_instances.len(), ADMIN_VISTA_ASTEROID_SPECS.len());
        // Retail `101perzc` *Harbinger* (`V_Hammrhd01`) outer hull AABB:
        // X=[-25.8, 230.1], Y=[-152.1, -85.5], Z=[-42.9, 69.4].
        // Every framed asteroid must clear the *Harbinger* hull envelope by >= 25 m behind
        // `Y_min = -152.1` (`Y <= -177.1`) and frame cleanly above (`Z >= 46.0`) or below
        // (`Z <= -10.0`) the cruiser fuselage band (`Z = [-4, 40]`) so zero asteroids impale,
        // obscure, or hide behind the *Harbinger*.
        const HARBINGER_Y_MIN: f32 = -152.1;
        const MIN_HULL_CLEARANCE_M: f32 = 25.0;
        let rim_pos = Vec3::from(ADMIN_VISTA_RIM_LIGHT_POS);
        assert!(
            rim_pos.y <= HARBINGER_Y_MIN - MIN_HULL_CLEARANCE_M && rim_pos.y <= -185.0,
            "101per exterior rim light {:?} must sit strictly outside the Harbinger hull (Y <= -185)",
            rim_pos
        );
        for inst in &ast_instances {
            let p = inst.placed.position;
            assert!(
                !inst.model.affected_by_fog,
                "101per vista asteroids must be unfogged in vacuum"
            );
            assert!(
                p[1] <= HARBINGER_Y_MIN - MIN_HULL_CLEARANCE_M,
                "101per vista asteroid {:?} must sit >= 25 m behind Harbinger Y_min ({HARBINGER_Y_MIN})",
                p
            );
            assert!(
                p[2] >= 46.0 || p[2] <= -10.0,
                "101per vista asteroid {:?} must frame cleanly above (Z>=46) or below (Z<=-10) Harbinger fuselage",
                p
            );
            let dist_to_rim = Vec3::from(p).distance(rim_pos);
            assert!(
                dist_to_rim < ADMIN_VISTA_RIM_LIGHT_RADIUS,
                "101per vista asteroid {:?} ({dist_to_rim:.1} m) must lie within exterior rim light radius",
                p
            );
        }

        let first_idx = state.vista_asteroids[0].instance;
        let yaw_before = scene.instances[first_idx].placed.facing;
        let pos_before = scene.instances[first_idx].placed.position;
        update_peragus_atmosphere(&mut state, &mut scene, 0.25);
        update_peragus_atmosphere(&mut state, &mut scene, 0.25);
        assert_ne!(
            scene.instances[first_idx].placed.facing, yaw_before,
            "101per vista asteroids must gently tumble in space"
        );
        assert_ne!(
            scene.instances[first_idx].placed.position[2], pos_before[2],
            "101per vista asteroids must drift gently in space"
        );
    }
}
