//! Wave 4A: Atris's Polar Academy (`262tel`) Crystalline Glacial Lighting, Secret Sith
//! Holocron Vault Accents, Force-Echo Shimmer Rings & Append-Only Glacial Ice-Mote Dust.
//!
//! Strictly scoped to module `262tel` and disabled under `PR_VANILLA_LIGHTING=1`.
//! - Austere 3951 BBY crystalline blue-white glacial lighting across the Grand Entrance Hall
//!   (`262telj`), Handmaiden Sparring Court (`262telg`), and Council Chamber (`262telt`),
//!   contrasting brooding deep-crimson Sith shadow accents inside Atris's Secret Holocron
//!   Meditation Chamber (`262telu`).
//! - Subtle, bloom-safe (`<= 0.76`) Force-echo shimmer rings orbiting Atris's 6 Jedi cyan
//!   and 4 corrupted Sith crimson holocron shrines in `262telu`.
//! - Gentle falling glacial ice-mote dust particles appended strictly via `scene.emitters.push`
//!   (ZERO `emitters.retain` calls, preserving all pre-existing emitter indices).

use std::f32::consts::TAU;
use std::rc::Rc;

use glam::{Mat4, Quat, Vec3, Vec4Swizzles};

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Blend, Geometry, Light, Material, Scene, SceneEmitter};

/// Bloom-safe emissive & dynamic-light ceiling enforced across all `262tel` accents.
pub const MAX_ACADEMY_EMISSIVE: f32 = 0.78;

/// Center of the Grand Entrance Hall (`262telj`) rotunda.
pub const GRAND_HALL_CENTER: Vec3 = Vec3::new(2.66, 23.00, 21.80);

/// Center of the Handmaiden Sparring Court (`262telg`, sparring mat center).
pub const SPARRING_COURT_CENTER: Vec3 = Vec3::new(-43.07, 68.44, 21.40);

/// Center of Atris's Jedi Council / Meeting Chamber (`262telt`).
pub const COUNCIL_CHAMBER_CENTER: Vec3 = Vec3::new(2.68, -38.55, 24.11);

/// Center of Atris's Secret Holocron Meditation Rotunda (`262telu`).
pub const HOLOCRON_CHAMBER_CENTER: Vec3 = Vec3::new(2.68, -115.27, 28.61);

/// World Y coordinate of `Door_01` sealing Atris's Secret Holocron Meditation Chamber.
pub const HOLOCRON_THRESHOLD_Y: f32 = -95.07;

/// Functional zone inside Atris's Polar Academy (`262tel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PolarAcademyZone {
    /// Grand Entrance Hall (`262telj`) and central connecting corridors.
    GrandHall,
    /// Handmaiden Sparring Court (`262telg`) and surrounding training hall.
    SparringCourt,
    /// Atris's Council / Meeting Chamber (`262telt`).
    CouncilChamber,
    /// Atris's Secret Holocron Meditation Chamber (`262telu`, `Y <= -95.07`).
    HolocronChamber,
    /// Protected retail wings (Handmaiden quarters `262tela..f`, prison `262teli`, hangar `262telp..r`).
    AuxiliaryWing,
}

/// Alignment of a holocron shrine in Atris's Secret Holocron Chamber (`262telu`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolocronAlignment {
    JediCyan,
    SithCrimson,
}

/// Exact world-space holocron shrine focal point (`Z = 32.02` at floating holocron crystal).
#[derive(Clone, Copy, Debug)]
pub struct HolocronShrineSpec {
    pub position: Vec3,
    pub alignment: HolocronAlignment,
    pub phase_rad: f32,
}

/// Verified world coordinates of all 10 holocron shrines lining `262telu`'s outer chasm ring
/// (matching `tools/assets/telos_polar_academy_262tel.toml` 1:1, >= 2.85 m clear of walkable WOK).
pub const HOLOCRON_SHRINES: [HolocronShrineSpec; 10] = [
    HolocronShrineSpec { position: Vec3::new(-4.25, -100.74, 32.02), alignment: HolocronAlignment::JediCyan, phase_rad: 0.00 },
    HolocronShrineSpec { position: Vec3::new(-11.11, -107.54, 32.02), alignment: HolocronAlignment::JediCyan, phase_rad: 0.63 },
    HolocronShrineSpec { position: Vec3::new(-12.60, -117.00, 32.02), alignment: HolocronAlignment::JediCyan, phase_rad: 1.26 },
    HolocronShrineSpec { position: Vec3::new(17.98, -116.92, 32.02), alignment: HolocronAlignment::JediCyan, phase_rad: 1.88 },
    HolocronShrineSpec { position: Vec3::new(16.43, -107.47, 32.02), alignment: HolocronAlignment::JediCyan, phase_rad: 2.51 },
    HolocronShrineSpec { position: Vec3::new(9.70, -100.78, 32.02), alignment: HolocronAlignment::JediCyan, phase_rad: 3.14 },
    // Southern corrupted inner arc: Atris's hidden Sith Holocrons
    HolocronShrineSpec { position: Vec3::new(-8.25, -125.53, 32.02), alignment: HolocronAlignment::SithCrimson, phase_rad: 0.45 },
    HolocronShrineSpec { position: Vec3::new(0.30, -129.87, 32.02), alignment: HolocronAlignment::SithCrimson, phase_rad: 1.57 },
    HolocronShrineSpec { position: Vec3::new(5.15, -129.85, 32.02), alignment: HolocronAlignment::SithCrimson, phase_rad: 2.72 },
    HolocronShrineSpec { position: Vec3::new(13.67, -125.47, 32.02), alignment: HolocronAlignment::SithCrimson, phase_rad: 3.85 },
];

/// Calibrated bloom-safe lighting profile for a zone inside `262tel`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AcademyLightPalette {
    /// Crystalline glacial key light colour (strictly `<= MAX_ACADEMY_EMISSIVE`).
    pub glacial_key_rgb: Vec3,
    /// Secondary contrast shadow/accent colour (ominous deep crimson in `HolocronChamber`).
    pub accent_rgb: Vec3,
    /// Key light intensity scalar.
    pub key_intensity: f32,
    /// Accent light intensity scalar.
    pub accent_intensity: f32,
}

/// Returns `true` strictly for Atris's Polar Academy (`262tel`) when visual overrides are enabled.
#[inline]
pub fn is_polar_academy_module(module: &str) -> bool {
    !vanilla_lighting_override_disabled() && module.trim().eq_ignore_ascii_case("262tel")
}

/// Classifies a world-space point inside `262tel` into its functional architectural zone.
pub fn classify_academy_zone(world_pos: Vec3) -> PolarAcademyZone {
    if world_pos.y <= HOLOCRON_THRESHOLD_Y + 0.5 && world_pos.x > -24.0 && world_pos.x < 30.0 {
        return PolarAcademyZone::HolocronChamber;
    }
    if world_pos.y <= -16.0 && world_pos.y > HOLOCRON_THRESHOLD_Y + 0.5 && world_pos.x > -22.0 && world_pos.x < 28.0 {
        return PolarAcademyZone::CouncilChamber;
    }
    if world_pos.x <= -23.0 && world_pos.y >= 46.0 && world_pos.y <= 90.0 {
        return PolarAcademyZone::SparringCourt;
    }
    if world_pos.x >= -18.0 && world_pos.x <= 24.0 && world_pos.y >= -2.0 && world_pos.y <= 50.0 {
        return PolarAcademyZone::GrandHall;
    }
    PolarAcademyZone::AuxiliaryWing
}

/// Returns the calibrated 3951 BBY crystalline glacial vs. secret Sith crimson palette per zone.
pub fn zone_light_palette(zone: PolarAcademyZone) -> AcademyLightPalette {
    match zone {
        PolarAcademyZone::GrandHall => AcademyLightPalette {
            glacial_key_rgb: Vec3::new(0.54, 0.70, 0.78),
            accent_rgb: Vec3::new(0.38, 0.56, 0.72),
            key_intensity: 0.96,
            accent_intensity: 0.58,
        },
        PolarAcademyZone::SparringCourt => AcademyLightPalette {
            glacial_key_rgb: Vec3::new(0.56, 0.72, 0.78),
            accent_rgb: Vec3::new(0.42, 0.58, 0.72),
            key_intensity: 0.94,
            accent_intensity: 0.52,
        },
        PolarAcademyZone::CouncilChamber => AcademyLightPalette {
            glacial_key_rgb: Vec3::new(0.58, 0.72, 0.78),
            accent_rgb: Vec3::new(0.34, 0.46, 0.62),
            key_intensity: 0.92,
            accent_intensity: 0.54,
        },
        PolarAcademyZone::HolocronChamber => AcademyLightPalette {
            // Crystalline pale glacial-blue vault light contrasting ominous deep-crimson Sith shadows!
            glacial_key_rgb: Vec3::new(0.44, 0.68, 0.78),
            accent_rgb: Vec3::new(0.74, 0.14, 0.12),
            key_intensity: 0.88,
            accent_intensity: 0.92,
        },
        PolarAcademyZone::AuxiliaryWing => AcademyLightPalette {
            glacial_key_rgb: Vec3::new(0.48, 0.62, 0.74),
            accent_rgb: Vec3::new(0.36, 0.48, 0.60),
            key_intensity: 0.80,
            accent_intensity: 0.40,
        },
    }
}

#[derive(Clone, Debug)]
struct ManagedAcademyLight {
    light_index: usize,
    base_rgb: Vec3,
    base_radius: f32,
    base_mult: f32,
    pulse_hz: f32,
    phase: f32,
    is_sith_accent: bool,
}

#[derive(Clone, Debug)]
struct ShimmerRingHandle {
    instance: usize,
    anchor: Vec3,
    alignment: HolocronAlignment,
    orbit_speed: f32,
    phase: f32,
    tilt_rad: f32,
}

/// Live runtime state handle returned by [`apply_polar_academy_atmosphere`] and ticked every frame
/// by [`update_polar_academy`].
#[derive(Clone, Debug, Default)]
pub struct PolarAcademyState {
    pub active: bool,
    lights: Vec<ManagedAcademyLight>,
    shimmer_rings: Vec<ShimmerRingHandle>,
    emitter_indices: Vec<usize>,
    clock_s: f32,
}

impl PolarAcademyState {
    /// Number of managed dynamic point lights injected for `262tel`.
    pub fn managed_light_count(&self) -> usize {
        self.lights.len()
    }

    /// Number of floating Force-echo shimmer rings spawned in Atris's holocron chamber.
    pub fn shimmer_ring_count(&self) -> usize {
        self.shimmer_rings.len()
    }

    /// Number of append-only glacial ice-mote dust emitters attached to `scene.emitters`.
    pub fn ice_mote_emitter_count(&self) -> usize {
        self.emitter_indices.len()
    }

    /// Returns the indices of our appended `SceneEmitter`s (strictly append-only).
    pub fn emitter_indices(&self) -> &[usize] {
        &self.emitter_indices
    }
}

/// Builds a radially feathered translucent Force-echo ring texture (zero disk I/O, bloom-safe).
fn build_shimmer_ring_texture(name: &str, rgb: [u8; 3]) -> Rc<LoadedTexture> {
    const SZ: usize = 64;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            // Thin gossamer ring peaking at r = 0.78, fading smoothly to 0 at edges and center
            let ring_d = (r - 0.78).abs();
            let ring = (1.0 - (ring_d / 0.19).clamp(0.0, 1.0)).powf(2.2);
            let outer_fade = 1.0 - ((r - 0.90) / 0.10).clamp(0.0, 1.0);
            let alpha = (ring * outer_fade * 0.56).clamp(0.0, 0.58);
            let off = (y * SZ + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

/// Builds a soft circular crystalline ice-mote dust speck texture (non-blooming, zero hard edges).
fn build_ice_mote_texture(name: &str, rgb: [u8; 3]) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let core = (1.0 - r.clamp(0.0, 1.0)).powf(2.4);
            let off = (y * SZ + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (core * 210.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

/// Builds a double-sided flat unit quad (`[-radius, +radius]` in XY) for horizontal shimmer rings.
fn build_shimmer_quad_geometry(radius: f32) -> Geometry {
    let r = radius;
    Geometry {
        positions: vec![
            [-r, -r, 0.0],
            [r, -r, 0.0],
            [r, r, 0.0],
            [-r, r, 0.0],
            [-r, -r, 0.0],
            [-r, r, 0.0],
            [r, r, 0.0],
            [r, -r, 0.0],
        ],
        normals: vec![
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.0, 0.0, -1.0],
            [0.0, 0.0, -1.0],
            [0.0, 0.0, -1.0],
        ],
        uv0: vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            [0.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.0],
        ],
        uv1: vec![[0.0, 0.0]; 8],
        indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
    }
}

fn push_academy_light(
    scene: &mut Scene,
    out: &mut Vec<ManagedAcademyLight>,
    position: Vec3,
    rgb: Vec3,
    radius: f32,
    multiplier: f32,
    pulse_hz: f32,
    phase: f32,
    is_sith_accent: bool,
) {
    let clamped_rgb = rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_ACADEMY_EMISSIVE));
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
    out.push(ManagedAcademyLight {
        light_index: idx,
        base_rgb: clamped_rgb,
        base_radius: radius,
        base_mult: multiplier,
        pulse_hz,
        phase,
        is_sith_accent,
    });
}

/// Appends one gentle falling glacial ice-mote dust `SceneEmitter` (strictly append-only!).
fn append_ice_mote_emitter(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    span_xy: (f32, f32),
    birthrate: f32,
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
        render_order: 1,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    };
    let mut vals = Values::default();
    vals.set(particles::key::BIRTHRATE, &[birthrate]);
    vals.set(particles::key::LIFE_EXP, &[6.5]);
    vals.set(particles::key::VELOCITY, &[0.12]);
    vals.set(particles::key::RANDVEL, &[0.18]);
    vals.set(particles::key::GRAV, &[0.06]);
    vals.set(particles::key::DRAG, &[0.35]);
    vals.set(particles::key::SPREAD, &[0.65]);
    vals.set(particles::key::XSIZE, &[span_xy.0]);
    vals.set(particles::key::YSIZE, &[span_xy.1]);
    vals.set(particles::key::SIZE_START, &[0.026]);
    vals.set(particles::key::SIZE_MID, &[0.044]);
    vals.set(particles::key::SIZE_END, &[0.018]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[0.32]);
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

/// Initializes Atris's Polar Academy (`262tel`) atmosphere on area load:
/// - Crystalline glacial blue-white lighting in Grand Hall, Sparring Court & Council Chamber
/// - Contrasting crystalline cyan vs. ominous deep-crimson Sith accent lighting in `262telu`
/// - Subtle hovering Force-echo shimmer rings around all 10 holocron shrines in `262telu`
/// - Gentle append-only falling glacial ice-mote dust emitters (`scene.emitters.push` ONLY)
///
/// Strictly returns an inactive default state outside `262tel` or under `PR_VANILLA_LIGHTING=1`.
pub fn apply_polar_academy_atmosphere(scene: &mut Scene) -> PolarAcademyState {
    if !is_polar_academy_module(&scene.area_module) {
        return PolarAcademyState::default();
    }

    let mut state = PolarAcademyState {
        active: true,
        lights: Vec::new(),
        shimmer_rings: Vec::new(),
        emitter_indices: Vec::new(),
        clock_s: 0.0,
    };

    // 1. Spawn subtle hovering Force-echo shimmer rings around all 10 Holocron Shrines in `262telu`
    let jedi_ring_tex = build_shimmer_ring_texture("__pr_acad_jedi_ring", [132, 184, 198]);
    let sith_ring_tex = build_shimmer_ring_texture("__pr_acad_sith_ring", [188, 42, 38]);
    let ring_geom = build_shimmer_quad_geometry(1.18);

    for (idx, shrine) in HOLOCRON_SHRINES.iter().enumerate() {
        let (tex, tint, orbit_speed, tilt_rad) = match shrine.alignment {
            HolocronAlignment::JediCyan => (jedi_ring_tex.clone(), Vec3::new(0.46, 0.70, 0.76), 0.32, 0.16),
            HolocronAlignment::SithCrimson => (sith_ring_tex.clone(), Vec3::new(0.74, 0.15, 0.12), -0.44, 0.28),
        };
        let mut mat = Material::default();
        mat.diffuse_texture = Some(tex);
        mat.blending = Blend::Additive;
        mat.alpha = 0.56;
        mat.self_illum = tint;
        mat.two_sided = true;
        mat.receive_sun_shadow = false;

        let ring_name = format!("__pr_acad_holo_ring_{idx:02}");
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: ring_name.clone(),
            position: shrine.position.to_array(),
            facing: shrine.phase_rad,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: ring_name.clone(),
        };
        let inst_idx = scene.add_synthetic_item(
            &ring_name,
            placed,
            ring_geom.clone(),
            mat,
            false,
            true,
            false,
        );
        state.shimmer_rings.push(ShimmerRingHandle {
            instance: inst_idx,
            anchor: shrine.position,
            alignment: shrine.alignment,
            orbit_speed,
            phase: shrine.phase_rad,
            tilt_rad,
        });
    }

    // 2. Inject calibrated crystalline glacial blue-white & secret Sith crimson accent lights
    let grand = zone_light_palette(PolarAcademyZone::GrandHall);
    push_academy_light(
        scene,
        &mut state.lights,
        GRAND_HALL_CENTER + Vec3::new(0.0, 0.0, 4.6),
        grand.glacial_key_rgb,
        24.0,
        grand.key_intensity,
        0.10,
        0.0,
        false,
    );
    let sparring = zone_light_palette(PolarAcademyZone::SparringCourt);
    push_academy_light(
        scene,
        &mut state.lights,
        SPARRING_COURT_CENTER + Vec3::new(0.0, 0.0, 4.4),
        sparring.glacial_key_rgb,
        22.0,
        sparring.key_intensity,
        0.08,
        1.1,
        false,
    );
    let council = zone_light_palette(PolarAcademyZone::CouncilChamber);
    push_academy_light(
        scene,
        &mut state.lights,
        COUNCIL_CHAMBER_CENTER + Vec3::new(0.0, 0.0, 7.2),
        council.glacial_key_rgb,
        26.0,
        council.key_intensity,
        0.09,
        2.0,
        false,
    );

    // Atris's Secret Holocron Chamber (`262telu`): crystalline north Jedi aura vs. ominous deep-crimson south Sith aura!
    let vault = zone_light_palette(PolarAcademyZone::HolocronChamber);
    push_academy_light(
        scene,
        &mut state.lights,
        Vec3::new(2.68, -104.00, 33.80),
        vault.glacial_key_rgb,
        20.0,
        vault.key_intensity,
        0.18,
        0.5,
        false,
    );
    // Two warm/ominous deep-crimson shadow accents radiating from the corrupted southern Sith holocron arc
    push_academy_light(
        scene,
        &mut state.lights,
        Vec3::new(-3.80, -125.60, 32.40),
        vault.accent_rgb,
        17.5,
        vault.accent_intensity,
        0.24,
        0.9,
        true,
    );
    push_academy_light(
        scene,
        &mut state.lights,
        Vec3::new(9.20, -125.60, 32.40),
        vault.accent_rgb,
        17.5,
        vault.accent_intensity,
        0.26,
        2.4,
        true,
    );

    // 3. Append gentle falling glacial ice-mote dust emitters (STRICTLY APPEND-ONLY!)
    let ice_mote_tex = build_ice_mote_texture("__pr_acad_ice_mote", [176, 198, 212]);
    let sith_mote_tex = build_ice_mote_texture("__pr_acad_sith_mote", [188, 72, 66]);

    state.emitter_indices.push(append_ice_mote_emitter(
        scene,
        "__pr_acad_dust_grand_hall",
        GRAND_HALL_CENTER + Vec3::new(0.0, 0.0, 3.8),
        (16.0, 16.0),
        10.0,
        [0.64, 0.74, 0.78],
        [0.48, 0.62, 0.72],
        ice_mote_tex.clone(),
    ));
    state.emitter_indices.push(append_ice_mote_emitter(
        scene,
        "__pr_acad_dust_sparring",
        SPARRING_COURT_CENTER + Vec3::new(0.0, 0.0, 3.6),
        (14.0, 14.0),
        8.0,
        [0.66, 0.74, 0.78],
        [0.50, 0.64, 0.74],
        ice_mote_tex.clone(),
    ));
    state.emitter_indices.push(append_ice_mote_emitter(
        scene,
        "__pr_acad_dust_council",
        COUNCIL_CHAMBER_CENTER + Vec3::new(0.0, 0.0, 5.2),
        (18.0, 18.0),
        9.0,
        [0.64, 0.72, 0.78],
        [0.46, 0.58, 0.70],
        ice_mote_tex.clone(),
    ));
    state.emitter_indices.push(append_ice_mote_emitter(
        scene,
        "__pr_acad_dust_holocron_jedi",
        Vec3::new(2.68, -109.50, 33.40),
        (16.0, 12.0),
        9.0,
        [0.54, 0.72, 0.78],
        [0.38, 0.58, 0.72],
        ice_mote_tex,
    ));
    state.emitter_indices.push(append_ice_mote_emitter(
        scene,
        "__pr_acad_dust_holocron_sith",
        Vec3::new(2.68, -124.50, 32.80),
        (14.0, 9.0),
        7.0,
        [0.72, 0.22, 0.20],
        [0.48, 0.12, 0.12],
        sith_mote_tex,
    ));

    state
}

/// Steps Atris's Polar Academy (`262tel`) dynamic lighting and Force-echo holocron shimmer rings.
/// Pure zero-allocation per-frame update; strictly a no-op when inactive or outside `262tel`.
pub fn update_polar_academy(state: &mut PolarAcademyState, scene: &mut Scene, dt: f32) {
    if !state.active || !is_polar_academy_module(&scene.area_module) {
        return;
    }
    let dt = dt.clamp(0.0, 0.25);
    state.clock_s += dt;
    let t = state.clock_s;

    let player_pos = scene
        .shadow_focus
        .and_then(|i| scene.instances.get(i))
        .map(|inst| inst.base.w_axis.xyz())
        .or(scene.camera_at)
        .unwrap_or(GRAND_HALL_CENTER);
    let in_holocron_vault = classify_academy_zone(player_pos) == PolarAcademyZone::HolocronChamber;
    let sith_presence_gain = if in_holocron_vault { 1.14 } else { 0.88 };

    // 1. Breathe crystalline glacial & deep-crimson Sith accent lights (strictly bloom-safe!)
    for ml in &state.lights {
        if let Some(light) = scene.lights.get_mut(ml.light_index) {
            let wave = (t * ml.pulse_hz * TAU + ml.phase).sin();
            let mod_amp = if ml.is_sith_accent { 0.14 } else { 0.05 };
            let gain = if ml.is_sith_accent { sith_presence_gain } else { 1.0 };
            let mult = (ml.base_mult * gain * (1.0 + mod_amp * wave)).clamp(0.25, 1.15);
            let rgb = ml.base_rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_ACADEMY_EMISSIVE));
            light.colour = rgb * mult;
            light.plain = rgb;
            light.radius = ml.base_radius * (1.0 + 0.04 * wave);
        }
    }

    // 2. Orbit & softly bob Force-echo shimmer rings around Atris's 10 holocron shrines
    for ring in &state.shimmer_rings {
        if let Some(inst) = scene.instances.get_mut(ring.instance) {
            let bob = (t * 0.75 + ring.phase).sin() * 0.14;
            let yaw = t * ring.orbit_speed + ring.phase;
            let wobble = (t * 0.55 + ring.phase * 1.3).cos() * 0.08;
            let scale_pulse = match ring.alignment {
                HolocronAlignment::JediCyan => 1.0 + 0.05 * (t * 0.60 + ring.phase).sin(),
                HolocronAlignment::SithCrimson => 1.0 + 0.09 * (t * 0.85 + ring.phase).sin(),
            };
            let rot = Quat::from_rotation_z(yaw)
                * Quat::from_rotation_x(ring.tilt_rad + wobble);
            let pos = ring.anchor + Vec3::new(0.0, 0.0, bob);
            inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(scale_pulse), rot, pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn polar_academy_is_strictly_scoped_to_262tel_and_respects_vanilla_flag() {
        assert!(is_polar_academy_module("262tel"));
        assert!(is_polar_academy_module("262TEL"));
        for other in ["261tel", "231tel", "232tel", "233tel", "201tel", "204tel", "003ebo", ""] {
            assert!(!is_polar_academy_module(other), "{other} must never activate polar_academy");
            let mut scene = Scene::blank();
            scene.area_module = other.to_string();
            let state = apply_polar_academy_atmosphere(&mut scene);
            assert!(!state.active);
            assert_eq!(state.managed_light_count(), 0);
            assert_eq!(state.shimmer_ring_count(), 0);
            assert_eq!(state.ice_mote_emitter_count(), 0);
            assert!(scene.lights.is_empty());
            assert!(scene.emitters.is_empty());
        }
    }

    #[test]
    fn lighting_contrasts_crystalline_glacial_blue_against_deep_crimson_sith_vault_bloom_safe() {
        let grand = zone_light_palette(PolarAcademyZone::GrandHall);
        let sparring = zone_light_palette(PolarAcademyZone::SparringCourt);
        let vault = zone_light_palette(PolarAcademyZone::HolocronChamber);

        // Grand Hall & Sparring Court are crystalline glacial blue-white (B > G > R)
        assert!(grand.glacial_key_rgb.z > grand.glacial_key_rgb.x);
        assert!(sparring.glacial_key_rgb.z > sparring.glacial_key_rgb.x);

        // Atris's Holocron Vault pairs glacial blue key with ominous deep-crimson Sith accent (R >> G, B)
        assert!(vault.glacial_key_rgb.z > vault.glacial_key_rgb.x);
        assert!(vault.accent_rgb.x > 0.65 && vault.accent_rgb.y < 0.20 && vault.accent_rgb.z < 0.20);

        for zone in [
            PolarAcademyZone::GrandHall,
            PolarAcademyZone::SparringCourt,
            PolarAcademyZone::CouncilChamber,
            PolarAcademyZone::HolocronChamber,
            PolarAcademyZone::AuxiliaryWing,
        ] {
            let p = zone_light_palette(zone);
            assert!(p.glacial_key_rgb.max_element() <= MAX_ACADEMY_EMISSIVE + 1e-5);
            assert!(p.accent_rgb.max_element() <= MAX_ACADEMY_EMISSIVE + 1e-5);
        }

        // Verify zone classifier hits every iconic landmark accurately
        assert_eq!(classify_academy_zone(GRAND_HALL_CENTER), PolarAcademyZone::GrandHall);
        assert_eq!(classify_academy_zone(SPARRING_COURT_CENTER), PolarAcademyZone::SparringCourt);
        assert_eq!(classify_academy_zone(COUNCIL_CHAMBER_CENTER), PolarAcademyZone::CouncilChamber);
        assert_eq!(classify_academy_zone(HOLOCRON_CHAMBER_CENTER), PolarAcademyZone::HolocronChamber);
        assert_eq!(classify_academy_zone(Vec3::new(68.44, 92.34, 15.89)), PolarAcademyZone::AuxiliaryWing);
    }

    #[test]
    fn emitters_are_strictly_append_only_and_rings_animate_smoothly() {
        let mut scene = Scene::blank();
        scene.area_module = "262tel".to_string();

        // Seed 2 pre-existing emitters to guarantee we NEVER remove or reindex existing emitters!
        let dummy_tex = build_ice_mote_texture("preexisting", [128, 128, 128]);
        let pre0 = append_ice_mote_emitter(
            &mut scene,
            "pre_emitter_0",
            Vec3::ZERO,
            (1.0, 1.0),
            1.0,
            [0.5, 0.5, 0.5],
            [0.5, 0.5, 0.5],
            dummy_tex.clone(),
        );
        let pre1 = append_ice_mote_emitter(
            &mut scene,
            "pre_emitter_1",
            Vec3::ZERO,
            (1.0, 1.0),
            1.0,
            [0.5, 0.5, 0.5],
            [0.5, 0.5, 0.5],
            dummy_tex,
        );
        assert_eq!((pre0, pre1), (0, 1));

        let mut state = apply_polar_academy_atmosphere(&mut scene);
        assert!(state.active);
        assert_eq!(state.shimmer_ring_count(), 10);
        assert_eq!(state.managed_light_count(), 6);
        assert_eq!(state.ice_mote_emitter_count(), 5);
        assert_eq!(scene.emitters.len(), 7);
        assert_eq!(scene.emitters[0].emitter.def.texture, "pre_emitter_0");
        assert_eq!(scene.emitters[1].emitter.def.texture, "pre_emitter_1");
        assert!(state.emitter_indices().iter().all(|&i| i >= 2));

        // Step animation and verify shimmer rings smoothly orbit/bob & lights stay bloom-safe
        let ring0_inst = state.shimmer_rings[0].instance;
        let base0 = scene.instances[ring0_inst].base;
        scene.camera_at = Some(HOLOCRON_CHAMBER_CENTER);
        for _ in 0..20 {
            update_polar_academy(&mut state, &mut scene, 0.1);
        }
        let base1 = scene.instances[ring0_inst].base;
        assert_ne!(base0, base1, "Force-echo shimmer rings must animate smoothly");
        for l in &scene.lights {
            assert!(
                l.plain.max_element() <= MAX_ACADEMY_EMISSIVE + 1e-5,
                "Academy light plain colour must stay bloom-safe: {:?}",
                l.plain
            );
        }
    }

    #[test]
    fn toml_placements_clear_protected_zones_and_zero_non_ascii_bytes() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest_dir.parent().unwrap().parent().unwrap();
        let toml_path = repo_root.join("tools").join("assets").join("telos_polar_academy_262tel.toml");
        let toml_src = std::fs::read_to_string(&toml_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", toml_path.display()));

        // Rule 8: strictly 0 non-ASCII bytes in both polar_academy.rs and TOML fragment!
        assert!(
            toml_src.bytes().all(|b| b.is_ascii()),
            "telos_polar_academy_262tel.toml must contain strictly pure ASCII bytes"
        );
        let rs_src = include_str!("polar_academy.rs");
        assert!(
            rs_src.bytes().all(|b| b.is_ascii()),
            "polar_academy.rs must contain strictly pure ASCII bytes"
        );
        let prod_src = rs_src.split("#[cfg(test)]").next().unwrap_or(rs_src);
        let forbidden_retain = concat!("emitters.", "retain");
        assert!(
            prod_src
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .all(|l| !l.contains(forbidden_retain)),
            "polar_academy.rs production code must stay strictly append-only on scene.emitters"
        );

        // Parse every [[room_replacements]] placement and verify room-relative -> world clearance!
        let doc = toml_src
            .parse::<toml_edit::DocumentMut>()
            .expect("valid TOML document");
        let tables = doc
            .get("room_replacements")
            .and_then(|i| i.as_array_of_tables())
            .expect("room_replacements array of tables");
        assert_eq!(tables.len(), 28, "expected 28 verified 262tel placements");

        let room_origin = |r: &str| -> Vec3 {
            match r {
                "262telj" => Vec3::new(2.65787, 53.4213, 0.0),
                "262telg" => Vec3::new(-40.8748, 46.2454, 0.0),
                "262telt" => Vec3::new(32.09, -38.549, 0.0),
                "262telu" => Vec3::new(15.6262, -82.4925, 0.0),
                other => panic!("unexpected 262tel room placement in protected wing: {other}"),
            }
        };

        let mut jedi_shrines = 0usize;
        let mut sith_shrines = 0usize;
        let mut hid_vanilla_holocrons = false;

        for tbl in tables.iter() {
            let room = tbl.get("room").and_then(|v| v.as_str()).unwrap();
            let resref = tbl.get("resref").and_then(|v| v.as_str()).unwrap();
            assert!(resref.starts_with("pr_tel_acad_"));
            assert!(resref.len() <= 28);
            let off_arr = tbl.get("offset").and_then(|v| v.as_array()).unwrap();
            let off = Vec3::new(
                off_arr.get(0).unwrap().as_float().unwrap() as f32,
                off_arr.get(1).unwrap().as_float().unwrap() as f32,
                off_arr.get(2).unwrap().as_float().unwrap() as f32,
            );
            let world = room_origin(room) + off;

            if resref == "pr_tel_acad_holocron_jedi" {
                jedi_shrines += 1;
            }
            if resref == "pr_tel_acad_holocron_sith" {
                sith_shrines += 1;
            }
            if let Some(hides) = tbl.get("hide_nodes").and_then(|v| v.as_array()) {
                if hides.iter().any(|v| v.as_str() == Some("holocrons01")) {
                    hid_vanilla_holocrons = true;
                }
            }

            // 1. Handmaiden Sparring Mat (262telg X=[-51,-35], Y=[60,76]) 100% clear!
            let in_sparring_mat = world.x >= -51.5 && world.x <= -34.5 && world.y >= 59.5 && world.y <= 76.5;
            assert!(!in_sparring_mat, "{resref} at {world:?} intrudes on Handmaiden sparring mat");

            // 2. Ebon Hawk Hangar (X > 32, Y > 46) 100% clear!
            assert!(!(world.x > 32.0 && world.y > 46.0), "{resref} at {world:?} intrudes on Ebon Hawk hangar");

            // 3. Force-Cage Prison (262teli X=[-8,10], Y=[62,79]) 100% clear!
            assert!(
                !(world.x >= -8.5 && world.x <= 10.5 && world.y >= 61.5 && world.y <= 79.5),
                "{resref} at {world:?} intrudes on prison cages"
            );

            // 4. Holocron Meditation walkable platform (R <= 12.6 m around (2.68, -115.27)) 100% clear!
            if room == "262telu" && world.y < -100.0 {
                let d_plat = Vec3::new(world.x - 2.68, world.y - (-115.27), 0.0).length();
                assert!(
                    d_plat >= 14.4,
                    "holocron shrine {resref} at {world:?} too close to walkable platform (R={d_plat:.2})"
                );
            }
        }

        assert_eq!(jedi_shrines, 6, "expected 6 Jedi cyan holocron shrines");
        assert_eq!(sith_shrines, 4, "expected 4 corrupted Sith crimson holocron shrines");
        assert!(hid_vanilla_holocrons, "must hide vanilla low-poly holocrons01 mesh");

        // Verify exact engine parser round-trip via env_overhaul::parse_room_replacements_toml
        let tmp_pack = std::env::temp_dir().join("pr_test_262tel_pack");
        let tmp_models = tmp_pack.join("models");
        std::fs::create_dir_all(&tmp_models).expect("create temp pack/models");
        for stem in [
            "pr_tel_acad_ice_column.glb",
            "pr_tel_acad_court_rib.glb",
            "pr_tel_acad_marble_rib.glb",
            "pr_tel_acad_holocron_jedi.glb",
            "pr_tel_acad_holocron_sith.glb",
        ] {
            std::fs::write(tmp_models.join(stem), b"glTF").expect("write dummy glb");
        }
        let parsed = crate::env_overhaul::parse_room_replacements_toml(&toml_src, &tmp_pack);
        let _ = std::fs::remove_dir_all(&tmp_pack);
        assert_eq!(
            parsed.len(),
            28,
            "env_overhaul::parse_room_replacements_toml must accept all 28 262tel entries"
        );
        assert!(
            parsed.iter().all(|e| e.modules == ["262tel"]),
            "every polar academy replacement must be strictly scoped to 262tel"
        );
    }
}
