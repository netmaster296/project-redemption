//! Wave 5B: Dxun (`401dxn`..`404dxn`) & Onderon Iziz (`501ond`..`506ond`)
//! Atmospheric Lighting, Monsoon Rain-Mist Motes & Sun-Baked Iziz War-Smoke/Dust Plumes.
//!
//! Strictly scoped to Dxun (`401dxn`, `402dxn`, `403dxn`, `404dxn`) and Onderon Iziz
//! (`501ond`, `502ond`, `503ond`, `504ond`, `505ond`, `506ond`), completely excluding all
//! other modules and disabled cleanly when `PR_VANILLA_LIGHTING=1` is set.
//! - Dxun (`401..404dxn`): Monsoon emerald-slate jungle overcast contrast with damp canopy
//!   fill, subtle Clan Ordo relay amber / Freedon Nadd Sith ember accents (`<= 0.76`),
//!   and append-only drifting jungle rain-mist motes.
//! - Onderon Iziz (`501..506ond`): Warm sun-baked amber-sandstone sky haze contrasting cool
//!   masonry shadow fill, cast-bronze royal brazier hearth glow (`<= 0.76`), and subtle
//!   append-only sunlit sandstone dust / distant civil-war smoke wisps (`505ond` sky-ramp
//!   turret sequence stays strictly atmosphere-only with zero obstructive ground emitters).
//! - All injected lights use canonical `owner: usize::MAX, node: None, flares: Vec::new()`,
//!   all colours stay strictly `<= MAX_DXN_OND_EMISSIVE` (`0.76`, bloom-safe), and all
//!   particle emitters are appended strictly via `scene.emitters.push`.

use std::f32::consts::TAU;
use std::rc::Rc;

use glam::Vec3;

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Geometry, Light, Material, Scene, SceneEmitter};

/// Bloom-safe dynamic-light & emissive ceiling enforced across all Dxun & Onderon env accents.
pub const MAX_DXN_OND_EMISSIVE: f32 = 0.76;

/// Planetary biome classification for Wave 5B Dxun/Onderon environmental atmosphere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DxunOnderonPlanet {
    /// Dxun jungle moon (`401dxn..404dxn`): monsoon emerald-slate overcast + rain-mist motes.
    Dxun,
    /// Onderon walled city of Iziz (`501ond..506ond`): sun-baked amber-sandstone + war-smoke/dust.
    Onderon,
}

/// Target Dxun or Onderon module sector (`401..404dxn` & `501..506ond` only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DxunOnderonSector {
    DxunLanding401,
    DxunJungle402,
    DxunMandoCamp403,
    DxunMandoCache404,
    OnderonSpaceport501,
    OnderonMerchant502,
    OnderonCantina503,
    OnderonWesternSquare504,
    OnderonSkyRamp505,
    OnderonPalace506,
}

impl DxunOnderonSector {
    /// Returns the parent planet biome (`Dxun` or `Onderon`) for this sector.
    #[inline]
    pub fn planet(self) -> DxunOnderonPlanet {
        match self {
            Self::DxunLanding401
            | Self::DxunJungle402
            | Self::DxunMandoCamp403
            | Self::DxunMandoCache404 => DxunOnderonPlanet::Dxun,
            Self::OnderonSpaceport501
            | Self::OnderonMerchant502
            | Self::OnderonCantina503
            | Self::OnderonWesternSquare504
            | Self::OnderonSkyRamp505
            | Self::OnderonPalace506 => DxunOnderonPlanet::Onderon,
        }
    }
}

/// Calibrated bloom-safe atmospheric lighting & fog palette for a Dxun or Onderon sector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DxunOnderonPalette {
    /// Primary warm focal/key accent colour (amber relay/brazier or sunlit sandstone, `<= 0.76`).
    pub primary_key_rgb: Vec3,
    /// Cool contrasting shadow/overcast fill colour (monsoon emerald-slate or stone shade, `<= 0.76`).
    pub shadow_fill_rgb: Vec3,
    /// Secondary lore accent colour (ancient Sith ember on Dxun or antique gold on Onderon, `<= 0.76`).
    pub accent_rgb: Vec3,
    /// Atmospheric fog colour written into `scene.lighting.fog_colour`.
    pub fog_rgb: [f32; 3],
    /// Fog start distance (meters).
    pub fog_near: f32,
    /// Fog far distance (meters).
    pub fog_far: f32,
}

/// Classifies a module name into [`DxunOnderonSector`] (`Some` strictly for `401..404dxn`
/// and `501..506ond`; `None` for all other modules).
#[inline]
pub fn classify_dxun_onderon_sector(module: &str) -> Option<DxunOnderonSector> {
    match module.trim().to_ascii_lowercase().as_str() {
        "401dxn" => Some(DxunOnderonSector::DxunLanding401),
        "402dxn" => Some(DxunOnderonSector::DxunJungle402),
        "403dxn" => Some(DxunOnderonSector::DxunMandoCamp403),
        "404dxn" => Some(DxunOnderonSector::DxunMandoCache404),
        "501ond" => Some(DxunOnderonSector::OnderonSpaceport501),
        "502ond" => Some(DxunOnderonSector::OnderonMerchant502),
        "503ond" => Some(DxunOnderonSector::OnderonCantina503),
        "504ond" => Some(DxunOnderonSector::OnderonWesternSquare504),
        "505ond" => Some(DxunOnderonSector::OnderonSkyRamp505),
        "506ond" => Some(DxunOnderonSector::OnderonPalace506),
        _ => None,
    }
}

/// Returns `true` strictly for Dxun (`401..404dxn`) and Onderon (`501..506ond`) modules
/// when visual overrides are enabled (`false` under `PR_VANILLA_LIGHTING=1`).
#[inline]
pub fn is_dxun_onderon_env_module(module: &str) -> bool {
    !vanilla_lighting_override_disabled() && classify_dxun_onderon_sector(module).is_some()
}

/// Returns the calibrated 3951 BBY bloom-safe atmospheric palette for `sector`.
pub fn sector_palette(sector: DxunOnderonSector) -> DxunOnderonPalette {
    match sector {
        DxunOnderonSector::DxunLanding401 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.70, 0.46, 0.18),
            shadow_fill_rgb: Vec3::new(0.16, 0.30, 0.26),
            accent_rgb: Vec3::new(0.66, 0.20, 0.10),
            fog_rgb: [0.14, 0.21, 0.19],
            fog_near: 44.0,
            fog_far: 260.0,
        },
        DxunOnderonSector::DxunJungle402 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.66, 0.42, 0.16),
            shadow_fill_rgb: Vec3::new(0.14, 0.28, 0.24),
            accent_rgb: Vec3::new(0.64, 0.18, 0.09),
            fog_rgb: [0.12, 0.19, 0.17],
            fog_near: 36.0,
            fog_far: 220.0,
        },
        DxunOnderonSector::DxunMandoCamp403 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.72, 0.46, 0.18),
            shadow_fill_rgb: Vec3::new(0.17, 0.29, 0.27),
            accent_rgb: Vec3::new(0.68, 0.36, 0.14),
            fog_rgb: [0.14, 0.20, 0.19],
            fog_near: 42.0,
            fog_far: 245.0,
        },
        DxunOnderonSector::DxunMandoCache404 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.68, 0.44, 0.18),
            shadow_fill_rgb: Vec3::new(0.14, 0.22, 0.24),
            accent_rgb: Vec3::new(0.54, 0.36, 0.16),
            fog_rgb: [0.11, 0.15, 0.15],
            fog_near: 28.0,
            fog_far: 150.0,
        },
        DxunOnderonSector::OnderonSpaceport501 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.74, 0.56, 0.30),
            shadow_fill_rgb: Vec3::new(0.28, 0.26, 0.32),
            accent_rgb: Vec3::new(0.72, 0.46, 0.18),
            fog_rgb: [0.42, 0.34, 0.24],
            fog_near: 68.0,
            fog_far: 380.0,
        },
        DxunOnderonSector::OnderonMerchant502 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.74, 0.54, 0.28),
            shadow_fill_rgb: Vec3::new(0.28, 0.25, 0.30),
            accent_rgb: Vec3::new(0.72, 0.44, 0.16),
            fog_rgb: [0.44, 0.35, 0.25],
            fog_near: 58.0,
            fog_far: 340.0,
        },
        DxunOnderonSector::OnderonCantina503 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.72, 0.48, 0.22),
            shadow_fill_rgb: Vec3::new(0.22, 0.18, 0.22),
            accent_rgb: Vec3::new(0.68, 0.40, 0.16),
            fog_rgb: [0.24, 0.18, 0.14],
            fog_near: 26.0,
            fog_far: 120.0,
        },
        DxunOnderonSector::OnderonWesternSquare504 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.74, 0.54, 0.28),
            shadow_fill_rgb: Vec3::new(0.27, 0.25, 0.31),
            accent_rgb: Vec3::new(0.70, 0.44, 0.18),
            fog_rgb: [0.43, 0.34, 0.24],
            fog_near: 56.0,
            fog_far: 330.0,
        },
        DxunOnderonSector::OnderonSkyRamp505 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.74, 0.52, 0.26),
            shadow_fill_rgb: Vec3::new(0.26, 0.24, 0.32),
            accent_rgb: Vec3::new(0.70, 0.40, 0.16),
            fog_rgb: [0.40, 0.31, 0.22],
            fog_near: 64.0,
            fog_far: 360.0,
        },
        DxunOnderonSector::OnderonPalace506 => DxunOnderonPalette {
            primary_key_rgb: Vec3::new(0.74, 0.54, 0.26),
            shadow_fill_rgb: Vec3::new(0.24, 0.22, 0.28),
            accent_rgb: Vec3::new(0.72, 0.48, 0.18),
            fog_rgb: [0.36, 0.28, 0.20],
            fog_near: 54.0,
            fog_far: 310.0,
        },
    }
}

#[derive(Clone, Debug)]
struct ManagedEnvLight {
    light_index: usize,
    base_rgb: Vec3,
    base_radius: f32,
    base_mult: f32,
    flicker_hz: f32,
    phase: f32,
    flicker_depth: f32,
}

/// Live runtime state handle returned by [`apply_dxun_onderon_env`] and ticked every frame
/// by [`update_dxun_onderon_env`].
#[derive(Clone, Debug, Default)]
pub struct DxunOnderonEnvState {
    pub active: bool,
    pub sector: Option<DxunOnderonSector>,
    lights: Vec<ManagedEnvLight>,
    emitter_indices: Vec<usize>,
    clock_s: f32,
}

impl DxunOnderonEnvState {
    /// Number of managed bloom-safe atmospheric lights injected into `scene.lights`.
    pub fn managed_light_count(&self) -> usize {
        self.lights.len()
    }

    /// Number of append-only rain-mist or sandstone dust/smoke emitters appended to `scene.emitters`.
    pub fn ambient_emitter_count(&self) -> usize {
        self.emitter_indices.len()
    }

    /// Indices of our appended `SceneEmitter`s (strictly append-only, preserving prior indices).
    pub fn emitter_indices(&self) -> &[usize] {
        &self.emitter_indices
    }
}

/// Builds a soft wispy radial atmospheric sprite texture in RAM (zero disk I/O, bloom-safe).
fn build_soft_wisp_texture(name: &str, rgb: [u8; 3], peak_alpha: f32) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    let clamped_peak = peak_alpha.clamp(0.10, 0.64);
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let core = (1.0 - r.clamp(0.0, 1.0)).powf(1.85);
            let swirl = 0.86 + 0.14 * ((u * 2.9 + v * 2.2).sin() * (v * 2.6 - u * 1.8).cos());
            let alpha = (core * swirl * clamped_peak).clamp(0.0, 0.66);
            let off = (y * SZ + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

/// Appends one canonical bloom-safe atmospheric `Light` (`owner: usize::MAX, node: None, flares: []`).
#[allow(clippy::too_many_arguments)]
fn push_env_light(
    scene: &mut Scene,
    out: &mut Vec<ManagedEnvLight>,
    position: Vec3,
    rgb: Vec3,
    radius: f32,
    multiplier: f32,
    flicker_hz: f32,
    phase: f32,
    flicker_depth: f32,
) {
    let clamped_rgb = rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_DXN_OND_EMISSIVE));
    let safe_mult = multiplier.clamp(0.10, 1.00);
    let idx = scene.lights.len();
    scene.lights.push(Light {
        position,
        colour: clamped_rgb * safe_mult,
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
        owner: usize::MAX,
        node: None,
        base: (clamped_rgb, radius, safe_mult),
        flare_radius: 0.0,
        flares: Vec::new(),
    });
    out.push(ManagedEnvLight {
        light_index: idx,
        base_rgb: clamped_rgb,
        base_radius: radius,
        base_mult: safe_mult,
        flicker_hz,
        phase,
        flicker_depth: flicker_depth.clamp(0.0, 0.25),
    });
}

/// Appends one ambient atmospheric `SceneEmitter` (STRICTLY APPEND-ONLY via `scene.emitters.push`).
#[allow(clippy::too_many_arguments)]
fn append_ambient_emitter(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    span_xy: (f32, f32),
    birthrate: f32,
    velocity: f32,
    gravity: f32,
    size_start: f32,
    size_mid: f32,
    size_end: f32,
    alpha_mid: f32,
    color_start: [f32; 3],
    color_end: [f32; 3],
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
        blend: ParticleBlend::Normal,
        spawn_type: 0,
        flags: particles::flag::RANDOM,
        grid: (1, 1),
        texture: name.to_string(),
        chunk: None,
        two_sided: false,
        looping: true,
        render_order: 2,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    };
    let mut vals = Values::default();
    vals.set(particles::key::BIRTHRATE, &[birthrate]);
    vals.set(particles::key::LIFE_EXP, &[5.6]);
    vals.set(particles::key::VELOCITY, &[velocity]);
    vals.set(particles::key::RANDVEL, &[0.32]);
    vals.set(particles::key::GRAV, &[gravity]);
    vals.set(particles::key::DRAG, &[0.45]);
    vals.set(particles::key::SPREAD, &[0.65]);
    vals.set(particles::key::XSIZE, &[span_xy.0]);
    vals.set(particles::key::YSIZE, &[span_xy.1]);
    vals.set(particles::key::SIZE_START, &[size_start]);
    vals.set(particles::key::SIZE_MID, &[size_mid]);
    vals.set(particles::key::SIZE_END, &[size_end]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[alpha_mid.clamp(0.05, 0.28)]);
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
        fogged: true,
        anim_time: None,
        target: None,
    });
    emitter_idx
}

/// Applies Dxun (`401..404dxn`) or Onderon Iziz (`501..506ond`) atmospheric fog, bloom-safe
/// key/shadow-fill/accent lights, and append-only rain-mist or sandstone dust/war-smoke emitters
/// based on `scene.area_module`.
///
/// No-op returning an inactive [`DxunOnderonEnvState`] for non-target modules or under
/// `PR_VANILLA_LIGHTING=1`.
pub fn apply_dxun_onderon_env(scene: &mut Scene) -> DxunOnderonEnvState {
    if vanilla_lighting_override_disabled() {
        return DxunOnderonEnvState::default();
    }
    let Some(sector) = classify_dxun_onderon_sector(&scene.area_module) else {
        return DxunOnderonEnvState::default();
    };

    let pal = sector_palette(sector);
    let mut state = DxunOnderonEnvState {
        active: true,
        sector: Some(sector),
        lights: Vec::new(),
        emitter_indices: Vec::new(),
        clock_s: 0.0,
    };

    // 1. Apply calibrated Dxun monsoon emerald-slate or Onderon sun-baked amber-sandstone fog
    scene.lighting.fog_on = true;
    scene.lighting.fog_colour = pal.fog_rgb;
    scene.lighting.fog_near = pal.fog_near;
    scene.lighting.fog_far = pal.fog_far;

    // 2. Inject bloom-safe (<= 0.76) atmospheric accent lights tied to verified perimeter props
    // Tuple: (world_pos, rgb, radius, mult, flicker_hz, phase, flicker_depth)
    let light_specs: &[(Vec3, Vec3, f32, f32, f32, f32, f32)] = match sector {
        DxunOnderonSector::DxunLanding401 => &[
            (Vec3::new(-123.35, -94.16, 46.55), pal.primary_key_rgb, 18.0, 0.86, 0.55, 0.0, 0.10),
            (Vec3::new(-44.26, -159.78, 46.80), pal.accent_rgb, 16.0, 0.82, 0.36, 1.1, 0.14),
            (Vec3::new(-46.68, -77.35, 55.20), pal.primary_key_rgb, 15.0, 0.84, 0.42, 2.2, 0.08),
            (Vec3::new(22.34, -87.42, 68.40), pal.primary_key_rgb, 18.0, 0.86, 0.58, 3.0, 0.10),
            (Vec3::new(79.27, -0.14, 92.10), pal.accent_rgb, 16.0, 0.82, 0.38, 4.1, 0.14),
            (Vec3::new(-80.0, -110.0, 56.0), pal.shadow_fill_rgb, 36.0, 0.78, 0.10, 0.5, 0.04),
        ],
        DxunOnderonSector::DxunJungle402 => &[
            (Vec3::new(43.63, 146.44, 22.90), pal.primary_key_rgb, 17.0, 0.84, 0.52, 0.2, 0.10),
            (Vec3::new(-55.95, 100.34, 2.90), pal.accent_rgb, 16.0, 0.82, 0.34, 1.4, 0.15),
            (Vec3::new(58.22, 1.08, 2.80), pal.primary_key_rgb, 16.0, 0.84, 0.45, 2.5, 0.08),
            (Vec3::new(108.07, 8.38, 3.40), pal.accent_rgb, 16.0, 0.82, 0.38, 3.6, 0.15),
            (Vec3::new(-92.12, -94.49, 14.10), pal.primary_key_rgb, 17.0, 0.84, 0.56, 4.7, 0.10),
            (Vec3::new(10.0, 40.0, 14.0), pal.shadow_fill_rgb, 38.0, 0.76, 0.10, 0.8, 0.04),
        ],
        DxunOnderonSector::DxunMandoCamp403 => &[
            (Vec3::new(-12.49, 1.49, 27.75), pal.primary_key_rgb, 18.0, 0.86, 0.52, 0.3, 0.10),
            (Vec3::new(-87.42, 48.98, 27.55), pal.accent_rgb, 16.0, 0.84, 0.46, 1.6, 0.09),
            (Vec3::new(-6.07, 91.08, 27.15), pal.accent_rgb, 16.0, 0.84, 0.48, 2.8, 0.09),
            (Vec3::new(-4.89, 166.91, 27.10), pal.primary_key_rgb, 18.0, 0.86, 0.54, 4.0, 0.10),
            (Vec3::new(-42.0, 74.0, 34.0), pal.shadow_fill_rgb, 36.0, 0.78, 0.12, 1.0, 0.04),
        ],
        DxunOnderonSector::DxunMandoCache404 => &[
            (Vec3::new(-9.88, -6.14, 1.85), pal.primary_key_rgb, 14.0, 0.82, 0.40, 0.4, 0.08),
            (Vec3::new(9.87, -2.47, 2.95), pal.accent_rgb, 14.0, 0.82, 0.55, 2.1, 0.10),
            (Vec3::new(0.0, 0.0, 5.20), pal.shadow_fill_rgb, 24.0, 0.74, 0.10, 1.2, 0.03),
        ],
        DxunOnderonSector::OnderonSpaceport501 => &[
            (Vec3::new(41.76, 110.25, 14.90), pal.accent_rgb, 16.0, 0.86, 0.62, 0.2, 0.11),
            (Vec3::new(-31.38, 90.21, 15.40), pal.primary_key_rgb, 20.0, 0.88, 0.78, 1.3, 0.13),
            (Vec3::new(-43.21, 135.77, 15.40), pal.primary_key_rgb, 20.0, 0.88, 0.82, 2.6, 0.13),
            (Vec3::new(4.0, 108.0, 24.0), pal.shadow_fill_rgb, 36.0, 0.74, 0.10, 0.7, 0.03),
        ],
        DxunOnderonSector::OnderonMerchant502 => &[
            (Vec3::new(7.70, -101.15, 12.60), pal.primary_key_rgb, 20.0, 0.88, 0.74, 0.1, 0.12),
            (Vec3::new(11.59, -83.54, 12.70), pal.accent_rgb, 18.0, 0.88, 0.84, 1.5, 0.14),
            (Vec3::new(75.57, -46.36, 12.15), pal.accent_rgb, 16.0, 0.86, 0.60, 2.4, 0.10),
            (Vec3::new(88.67, 22.28, 13.30), pal.primary_key_rgb, 20.0, 0.88, 0.76, 3.5, 0.12),
            (Vec3::new(9.88, 57.02, 12.15), pal.accent_rgb, 16.0, 0.86, 0.64, 4.8, 0.10),
            (Vec3::new(44.0, -24.0, 22.0), pal.shadow_fill_rgb, 38.0, 0.72, 0.10, 0.9, 0.03),
        ],
        DxunOnderonSector::OnderonCantina503 => &[
            (Vec3::new(126.41, 101.58, 2.65), pal.primary_key_rgb, 15.0, 0.86, 0.84, 0.4, 0.14),
            (Vec3::new(120.25, 99.75, 2.65), pal.accent_rgb, 15.0, 0.86, 0.78, 2.2, 0.14),
            (Vec3::new(118.0, 114.0, 5.50), pal.shadow_fill_rgb, 22.0, 0.72, 0.12, 1.0, 0.04),
        ],
        DxunOnderonSector::OnderonWesternSquare504 => &[
            (Vec3::new(-37.23, 118.79, 21.40), pal.accent_rgb, 16.0, 0.86, 0.62, 0.3, 0.10),
            (Vec3::new(-75.03, 117.11, 21.85), pal.primary_key_rgb, 20.0, 0.88, 0.76, 1.7, 0.12),
            (Vec3::new(-48.53, 8.26, 2.70), pal.primary_key_rgb, 18.0, 0.88, 0.82, 3.1, 0.14),
            (Vec3::new(17.50, -33.78, 2.15), pal.accent_rgb, 16.0, 0.86, 0.64, 4.4, 0.10),
            (Vec3::new(-40.0, 52.0, 26.0), pal.shadow_fill_rgb, 38.0, 0.74, 0.10, 0.6, 0.03),
        ],
        DxunOnderonSector::OnderonSkyRamp505 => &[
            // Atmosphere-only warm sandstone sky-ramp dusk key & cool shadow contrast (no ground props!)
            (Vec3::new(0.0, 40.0, 26.0), pal.primary_key_rgb, 42.0, 0.84, 0.14, 0.0, 0.05),
            (Vec3::new(0.0, -20.0, 18.0), pal.shadow_fill_rgb, 38.0, 0.76, 0.10, 1.5, 0.04),
        ],
        DxunOnderonSector::OnderonPalace506 => &[
            (Vec3::new(-6.85, 33.19, 2.70), pal.primary_key_rgb, 18.0, 0.88, 0.82, 0.2, 0.14),
            (Vec3::new(6.84, 33.19, 2.70), pal.primary_key_rgb, 18.0, 0.88, 0.86, 1.6, 0.14),
            (Vec3::new(13.65, 53.57, 2.15), pal.accent_rgb, 16.0, 0.86, 0.60, 2.9, 0.10),
            (Vec3::new(28.96, 177.79, 2.70), pal.primary_key_rgb, 18.0, 0.88, 0.80, 4.2, 0.14),
            (Vec3::new(0.0, 96.0, 18.0), pal.shadow_fill_rgb, 36.0, 0.74, 0.10, 0.8, 0.03),
        ],
    };
    for &(pos, rgb, radius, mult, hz, phase, depth) in light_specs {
        push_env_light(scene, &mut state.lights, pos, rgb, radius, mult, hz, phase, depth);
    }

    // 3. Append subtle atmospheric particle emitters (STRICTLY APPEND-ONLY via scene.emitters.push!)
    //    Dxun: drifting damp monsoon rain-mist motes; Onderon: warm sunlit dust / distant war-smoke plumes.
    match sector.planet() {
        DxunOnderonPlanet::Dxun => {
            let mist_tex = build_soft_wisp_texture("__pr_dxn_rain_mist", [148, 176, 166], 0.42);
            let mist_zones: &[(&str, Vec3, (f32, f32), f32)] = match sector {
                DxunOnderonSector::DxunLanding401 => &[
                    ("__pr_dxn_mist_401a", Vec3::new(-118.0, -96.0, 45.0), (14.0, 14.0), 4.0),
                    ("__pr_dxn_mist_401b", Vec3::new(-44.0, -154.0, 46.5), (14.0, 14.0), 3.6),
                    ("__pr_dxn_mist_401c", Vec3::new(20.0, -86.0, 67.5), (12.0, 12.0), 3.6),
                ],
                DxunOnderonSector::DxunJungle402 => &[
                    ("__pr_dxn_mist_402a", Vec3::new(-54.0, 98.0, 2.2), (16.0, 16.0), 4.2),
                    ("__pr_dxn_mist_402b", Vec3::new(60.0, 4.0, 2.6), (16.0, 16.0), 4.0),
                    ("__pr_dxn_mist_402c", Vec3::new(-90.0, -92.0, 13.0), (14.0, 14.0), 3.8),
                ],
                DxunOnderonSector::DxunMandoCamp403 => &[
                    ("__pr_dxn_mist_403a", Vec3::new(-14.0, 4.0, 26.8), (14.0, 14.0), 3.8),
                    ("__pr_dxn_mist_403b", Vec3::new(-84.0, 49.0, 27.2), (12.0, 12.0), 3.4),
                ],
                DxunOnderonSector::DxunMandoCache404 => &[
                    ("__pr_dxn_mist_404a", Vec3::new(0.0, -2.0, 2.8), (9.0, 9.0), 2.4),
                ],
                _ => &[],
            };
            for &(ename, epos, span, rate) in mist_zones {
                let idx = append_ambient_emitter(
                    scene,
                    ename,
                    epos,
                    span,
                    rate,
                    0.45,
                    0.18,
                    0.65,
                    1.90,
                    3.10,
                    0.16,
                    [0.42, 0.54, 0.48],
                    [0.24, 0.34, 0.30],
                    mist_tex.clone(),
                );
                state.emitter_indices.push(idx);
            }
        }
        DxunOnderonPlanet::Onderon => {
            // 505ond Sky Ramp turret sequence intentionally keeps zero ground emitters!
            let dust_tex = build_soft_wisp_texture("__pr_ond_sand_smoke", [192, 162, 118], 0.44);
            let smoke_zones: &[(&str, Vec3, (f32, f32), f32, f32)] = match sector {
                DxunOnderonSector::OnderonSpaceport501 => &[
                    ("__pr_ond_dust_501a", Vec3::new(40.0, 110.0, 14.0), (12.0, 12.0), 3.0, -0.14),
                    ("__pr_ond_dust_501b", Vec3::new(-34.0, 94.0, 14.2), (12.0, 12.0), 2.8, -0.12),
                ],
                DxunOnderonSector::OnderonMerchant502 => &[
                    ("__pr_ond_dust_502a", Vec3::new(10.0, -96.0, 11.4), (12.0, 12.0), 3.2, -0.16),
                    ("__pr_ond_dust_502b", Vec3::new(82.0, 18.0, 12.2), (12.0, 12.0), 3.0, -0.16),
                    ("__pr_ond_smoke_502c", Vec3::new(76.0, -48.0, 12.8), (8.0, 8.0), 3.4, -0.22),
                ],
                DxunOnderonSector::OnderonCantina503 => &[
                    ("__pr_ond_wisp_503a", Vec3::new(126.4, 101.6, 2.7), (2.2, 2.2), 1.8, -0.18),
                ],
                DxunOnderonSector::OnderonWesternSquare504 => &[
                    ("__pr_ond_smoke_504a", Vec3::new(-38.0, 118.0, 21.0), (10.0, 10.0), 3.4, -0.20),
                    ("__pr_ond_dust_504b", Vec3::new(-48.0, 10.0, 1.8), (12.0, 12.0), 3.0, -0.14),
                ],
                DxunOnderonSector::OnderonPalace506 => &[
                    ("__pr_ond_incense_506a", Vec3::new(-6.85, 33.19, 2.8), (2.4, 2.4), 2.0, -0.18),
                    ("__pr_ond_incense_506b", Vec3::new(6.84, 33.19, 2.8), (2.4, 2.4), 2.0, -0.18),
                ],
                DxunOnderonSector::OnderonSkyRamp505 => &[],
                _ => &[],
            };
            for &(ename, epos, span, rate, grav) in smoke_zones {
                let idx = append_ambient_emitter(
                    scene,
                    ename,
                    epos,
                    span,
                    rate,
                    0.65,
                    grav,
                    0.45,
                    1.55,
                    2.75,
                    0.18,
                    [0.64, 0.50, 0.32],
                    [0.44, 0.36, 0.28],
                    dust_tex.clone(),
                );
                state.emitter_indices.push(idx);
            }
        }
    }

    state
}

/// Ticks Dxun/Onderon atmospheric brazier/beacon/Sith-rune light modulation smoothly per frame.
pub fn update_dxun_onderon_env(state: &mut DxunOnderonEnvState, scene: &mut Scene, dt: f32) {
    if !state.active || !dt.is_finite() {
        return;
    }
    let step = dt.clamp(0.0, 0.25);
    state.clock_s += step;
    let t = state.clock_s;

    for ml in &state.lights {
        let Some(light) = scene.lights.get_mut(ml.light_index) else {
            continue;
        };
        let wave = (t * ml.flicker_hz * TAU + ml.phase).sin() * 0.65
            + (t * ml.flicker_hz * 1.73 * TAU + ml.phase * 1.3).cos() * 0.35;
        let factor = (1.0 + wave * ml.flicker_depth).clamp(0.70, 1.15);
        let rgb = (ml.base_rgb * factor).clamp(Vec3::ZERO, Vec3::splat(MAX_DXN_OND_EMISSIVE));
        light.plain = rgb;
        light.colour = rgb * ml.base_mult;
        light.radius = ml.base_radius * (0.96 + 0.04 * factor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_ten_dxun_onderon_modules_and_excludes_others() {
        let dxun = ["401dxn", "402dxn", "403dxn", "404dxn"];
        let onderon = ["501ond", "502ond", "503ond", "504ond", "505ond", "506ond"];
        for m in dxun {
            let s = classify_dxun_onderon_sector(m).expect("dxun module must classify");
            assert_eq!(s.planet(), DxunOnderonPlanet::Dxun);
            assert_eq!(classify_dxun_onderon_sector(&m.to_ascii_uppercase()), Some(s));
        }
        for m in onderon {
            let s = classify_dxun_onderon_sector(m).expect("onderon module must classify");
            assert_eq!(s.planet(), DxunOnderonPlanet::Onderon);
        }
        for other in ["", "201tel", "231tel", "301nar", "302nar", "371nar", "601dan", "701kor", "901mal"] {
            assert_eq!(classify_dxun_onderon_sector(other), None, "unexpected match for {other}");
        }
    }

    #[test]
    fn palettes_stay_strictly_bloom_safe_and_distinct_per_planet() {
        let all = [
            DxunOnderonSector::DxunLanding401,
            DxunOnderonSector::DxunJungle402,
            DxunOnderonSector::DxunMandoCamp403,
            DxunOnderonSector::DxunMandoCache404,
            DxunOnderonSector::OnderonSpaceport501,
            DxunOnderonSector::OnderonMerchant502,
            DxunOnderonSector::OnderonCantina503,
            DxunOnderonSector::OnderonWesternSquare504,
            DxunOnderonSector::OnderonSkyRamp505,
            DxunOnderonSector::OnderonPalace506,
        ];
        for s in all {
            let p = sector_palette(s);
            assert!(p.primary_key_rgb.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
            assert!(p.shadow_fill_rgb.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
            assert!(p.accent_rgb.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
            assert!(p.fog_far > p.fog_near);
            match s.planet() {
                DxunOnderonPlanet::Dxun => {
                    // Monsoon emerald-slate fog stays greener than red
                    assert!(p.fog_rgb[1] > p.fog_rgb[0], "Dxun fog should be monsoon emerald-slate");
                }
                DxunOnderonPlanet::Onderon => {
                    // Sun-baked amber-sandstone fog stays warmer (R > G > B)
                    assert!(p.fog_rgb[0] > p.fog_rgb[1] && p.fog_rgb[1] > p.fog_rgb[2]);
                }
            }
        }
    }

    #[test]
    fn apply_and_update_preserve_append_only_emitters_and_canonical_lights() {
        for module in [
            "401dxn", "402dxn", "403dxn", "404dxn",
            "501ond", "502ond", "503ond", "504ond", "506ond",
        ] {
            let mut scene = Scene::blank();
            scene.area_module = module.to_string();
            // Pre-seed one dummy emitter to prove strict append-only index preservation
            let dummy_tex = build_soft_wisp_texture("__preexisting", [128, 128, 128], 0.3);
            let pre_idx = append_ambient_emitter(
                &mut scene,
                "__preexisting_emitter",
                Vec3::ZERO,
                (1.0, 1.0),
                1.0,
                0.5,
                0.0,
                0.5,
                0.5,
                0.5,
                0.15,
                [0.5; 3],
                [0.5; 3],
                dummy_tex,
            );
            assert_eq!(pre_idx, 0);

            let mut st = apply_dxun_onderon_env(&mut scene);
            if !vanilla_lighting_override_disabled() {
                assert!(st.active, "{module} should activate");
                assert!(st.managed_light_count() >= 3, "{module} lights");
                assert!(st.ambient_emitter_count() >= 1, "{module} emitters");
                assert!(st.emitter_indices().iter().all(|&i| i > pre_idx));
                assert_eq!(scene.emitters.len(), 1 + st.ambient_emitter_count());
                assert_eq!(scene.emitters[0].emitter.def.texture, "__preexisting_emitter");
                for light in &scene.lights {
                    assert_eq!(light.owner, usize::MAX);
                    assert!(light.node.is_none());
                    assert!(light.flares.is_empty());
                    assert!(light.plain.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
                    assert!(light.colour.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
                }
                for _ in 0..8 {
                    update_dxun_onderon_env(&mut st, &mut scene, 0.033);
                }
                for light in &scene.lights {
                    assert!(light.plain.is_finite() && light.plain.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
                    assert!(light.colour.is_finite() && light.colour.max_element() <= MAX_DXN_OND_EMISSIVE + 1e-5);
                }
                // NaN / negative dt safety
                update_dxun_onderon_env(&mut st, &mut scene, f32::NAN);
                update_dxun_onderon_env(&mut st, &mut scene, -2.0);
            } else {
                assert!(!st.active);
                assert_eq!(st.managed_light_count(), 0);
                assert_eq!(st.ambient_emitter_count(), 0);
            }
        }
    }

    #[test]
    fn sky_ramp_505ond_is_atmosphere_only_and_non_target_modules_noop() {
        let mut s_non = Scene::blank();
        s_non.area_module = "301nar".to_string();
        let st_non = apply_dxun_onderon_env(&mut s_non);
        assert!(!st_non.active);
        assert_eq!(s_non.lights.len(), 0);
        assert_eq!(s_non.emitters.len(), 0);

        let mut s_505 = Scene::blank();
        s_505.area_module = "505ond".to_string();
        let st_505 = apply_dxun_onderon_env(&mut s_505);
        if !vanilla_lighting_override_disabled() {
            assert!(st_505.active);
            assert_eq!(st_505.ambient_emitter_count(), 0, "505ond must remain atmosphere-only");
            assert!(st_505.managed_light_count() >= 2);
        } else {
            assert!(!st_505.active);
        }
    }

    #[test]
    fn real_repo_glbs_textures_and_toml_fragment_verify_cleanly() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf();

        let expected_glbs = [
            "pack/models/pr_dxn_mando_beacon.glb",
            "pack/models/pr_dxn_sith_obelisk.glb",
            "pack/models/pr_dxn_supply_cache.glb",
            "pack/models/pr_ond_iziz_barricade.glb",
            "pack/models/pr_ond_bazaar_canopy.glb",
            "pack/models/pr_ond_plaza_lantern.glb",
        ];
        for rel in expected_glbs {
            let p = root.join(rel);
            assert!(p.is_file(), "missing real committed GLB: {}", p.display());
            let glb = crate::redeemed_glb::GlbAsset::load(&p)
                .unwrap_or_else(|e| panic!("GlbAsset::load failed for {rel}: {e}"));
            assert!(!glb.primitives.is_empty(), "{rel} has zero primitives");
            assert!(glb.odyssey_z_up, "{rel} must carry odyssey_z_up = true");
        }

        let expected_pngs = [
            "pack/textures/pr_dxn_mando_armor_albedo.png",
            "pack/textures/pr_dxn_sith_basalt_albedo.png",
            "pack/textures/pr_dxn_sith_basalt_normal.png",
            "pack/textures/pr_ond_sandstone_albedo.png",
            "pack/textures/pr_ond_sandstone_normal.png",
            "pack/textures/pr_ond_iziz_aurebesh_sign.png",
        ];
        for rel in expected_pngs {
            let p = root.join(rel);
            let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("read {rel}: {e}"));
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{rel} invalid PNG header");
        }

        let toml_path = root.join("tools/assets/dxun_onderon_overhaul_fragment.toml");
        let toml_src = std::fs::read_to_string(&toml_path).expect("read dxun_onderon TOML fragment");
        let doc: toml_edit::DocumentMut = toml_src.parse().expect("valid TOML syntax");
        let arr = doc
            .get("room_replacements")
            .and_then(|it| it.as_array_of_tables())
            .expect("room_replacements array");
        assert_eq!(arr.len(), 34, "expected 34 verified Dxun/Onderon placements");
        for tbl in arr.iter() {
            let rel_file = tbl
                .get("file")
                .and_then(|v| v.as_str())
                .expect("file string in placement");
            assert!(
                root.join("pack").join(rel_file).is_file(),
                "TOML references missing pack file: {rel_file}"
            );
        }
    }
}
