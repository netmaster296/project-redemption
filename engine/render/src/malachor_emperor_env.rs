//! Wave 5B: Malachor V (`904mal` / `907mal`) & Postgame True Sith Emperor Threshold
//! Atmospheric Lighting, Storm-Fissure Pulse, Unknown Space Echo Void Ambiance,
//! and Strictly Append-Only Rising Volcanic Ash & Echo-Mote Emitters.
//!
//! Strictly scoped to modules `904mal` (Trayus Core) and `907mal` (Trayus Endgame/Collapse),
//! and completely disabled under `PR_VANILLA_LIGHTING=1` (`vanilla_lighting_override_disabled()`).
//! - **Trayus Storm Mode (`MalachorEnvMode::TrayusStorm`):** Brooding storm-wracked Malachor V
//!   obsidian-emerald and bruised-violet atmospheric lighting (`<= 0.76` bloom-safe!), pulsing
//!   abyssal storm-fissure bounce lights along the perimeter spires & Mass Shadow pylons, and
//!   append-only rising volcanic ash & faint storm-echo motes.
//! - **Emperor Threshold Mode (`MalachorEnvMode::EmperorThreshold`):** Solemn Unknown Space
//!   crimson-gold & deep-obsidian void ambiance framing `pr_emp_threshold_arch` (`pr_emp_gate`)
//!   and `pr_emp_sovereign_dais` (`pr_emp_meet`), with calm ascending sovereign gold-ash motes.
//! - **Append-Only Emitter Invariant:** All emitters append strictly via `scene.emitters.push`
//!   without ever pruning, removing, or clearing existing entries (preserving all prior indices).

use std::f32::consts::TAU;
use std::rc::Rc;

use glam::Vec3;

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Geometry, Light, Material, Scene, SceneEmitter};

/// Bloom-safe emissive & dynamic-light ceiling enforced across all `904mal`/`907mal` env accents.
pub const MAX_MALACHOR_ENV_EMISSIVE: f32 = 0.76;

/// Atmospheric mood governing `904mal` / `907mal` lighting and emitter palettes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MalachorEnvMode {
    /// Default Trayus Core storm-wracked obsidian-emerald & bruised-violet abyssal storm.
    TrayusStorm,
    /// Postgame True Sith Unknown Space Echo Threshold crimson-gold & abyssal obsidian ambiance.
    EmperorThreshold,
}

/// Calibrated bloom-safe atmospheric palette for Malachor V & the Emperor Threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MalachorAtmospherePalette {
    /// Primary fissure/threshold key colour (strictly `<= MAX_MALACHOR_ENV_EMISSIVE`).
    pub primary_rgb: Vec3,
    /// Secondary abyssal rim/fill colour (strictly `<= MAX_MALACHOR_ENV_EMISSIVE`).
    pub secondary_rgb: Vec3,
    /// Accent brazier/sovereign ember colour (strictly `<= MAX_MALACHOR_ENV_EMISSIVE`).
    pub accent_rgb: Vec3,
    /// Atmospheric chasm fog tint written into `scene.lighting.fog_colour`.
    pub fog_rgb: [f32; 3],
    /// Fog start distance (meters).
    pub fog_near: f32,
    /// Fog far distance (meters).
    pub fog_far: f32,
}

/// Returns `true` strictly for `904mal` or `907mal` when visual overrides are enabled
/// (strictly `false` for all other modules and under `PR_VANILLA_LIGHTING=1`).
#[inline]
pub fn is_malachor_emperor_module(module: &str) -> bool {
    !vanilla_lighting_override_disabled() && is_malachor_core_module_name(module)
}

/// Pure module-name matcher (`904mal` or `907mal`, case-insensitive).
#[inline]
pub fn is_malachor_core_module_name(module: &str) -> bool {
    matches!(module.trim().to_ascii_lowercase().as_str(), "904mal" | "907mal")
}

/// Returns the calibrated 3951 BBY bloom-safe atmospheric palette for `mode`.
pub fn malachor_atmosphere_palette(mode: MalachorEnvMode) -> MalachorAtmospherePalette {
    match mode {
        MalachorEnvMode::TrayusStorm => MalachorAtmospherePalette {
            // Sickly storm-emerald fissure light vs bruised abyssal violet chasm fill
            primary_rgb: Vec3::new(0.22, 0.64, 0.46),
            secondary_rgb: Vec3::new(0.40, 0.18, 0.62),
            accent_rgb: Vec3::new(0.66, 0.30, 0.14),
            fog_rgb: [0.09, 0.11, 0.12],
            fog_near: 38.0,
            fog_far: 245.0,
        },
        MalachorEnvMode::EmperorThreshold => MalachorAtmospherePalette {
            // Solemn Unknown Space crimson-gold Void Threshold vs deep obsidian-violet abyss
            primary_rgb: Vec3::new(0.68, 0.24, 0.16),
            secondary_rgb: Vec3::new(0.58, 0.40, 0.14),
            accent_rgb: Vec3::new(0.36, 0.16, 0.50),
            fog_rgb: [0.11, 0.08, 0.10],
            fog_near: 34.0,
            fog_far: 225.0,
        },
    }
}

#[derive(Clone, Debug)]
struct ManagedMalachorLight {
    light_index: usize,
    storm_rgb: Vec3,
    threshold_rgb: Vec3,
    base_radius: f32,
    base_mult: f32,
    pulse_hz: f32,
    phase: f32,
    pulse_depth: f32,
}

/// Live runtime state handle returned by [`apply_malachor_emperor_env`] and ticked every frame
/// by [`update_malachor_emperor_env`].
#[derive(Clone, Debug, Default)]
pub struct MalachorEmperorEnvState {
    pub active: bool,
    pub mode: Option<MalachorEnvMode>,
    lights: Vec<ManagedMalachorLight>,
    emitter_indices: Vec<usize>,
    clock_s: f32,
}

impl MalachorEmperorEnvState {
    /// Number of managed abyssal storm / Emperor Threshold bounce lights injected into `scene.lights`.
    pub fn managed_light_count(&self) -> usize {
        self.lights.len()
    }

    /// Number of append-only rising volcanic ash & Force-echo mote emitters attached to `scene.emitters`.
    pub fn emitter_count(&self) -> usize {
        self.emitter_indices.len()
    }

    /// Exact indices of our appended `SceneEmitter`s inside `scene.emitters`.
    pub fn emitter_indices(&self) -> &[usize] {
        &self.emitter_indices
    }
}

/// Builds a soft wispy radial volcanic-ash / Force-echo mote sprite texture in RAM (zero disk I/O).
fn build_ash_mote_texture(name: &str, rgb: [u8; 3], peak_alpha: f32) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    let clamped_peak = peak_alpha.clamp(0.10, 0.72);
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let core = (1.0 - r.clamp(0.0, 1.0)).powf(2.1);
            let grain = 0.84 + 0.16 * ((u * 4.3 + v * 2.9).sin() * (v * 3.7 - u * 2.1).cos());
            let alpha = (core * grain * clamped_peak).clamp(0.0, clamped_peak);
            let off = (y * SZ + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

#[allow(clippy::too_many_arguments)]
fn push_malachor_light(
    scene: &mut Scene,
    out: &mut Vec<ManagedMalachorLight>,
    position: Vec3,
    storm_rgb: Vec3,
    threshold_rgb: Vec3,
    mode: MalachorEnvMode,
    radius: f32,
    multiplier: f32,
    pulse_hz: f32,
    phase: f32,
    pulse_depth: f32,
) {
    let s_rgb = storm_rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_MALACHOR_ENV_EMISSIVE));
    let t_rgb = threshold_rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_MALACHOR_ENV_EMISSIVE));
    let active_rgb = match mode {
        MalachorEnvMode::TrayusStorm => s_rgb,
        MalachorEnvMode::EmperorThreshold => t_rgb,
    };
    let idx = scene.lights.len();
    scene.lights.push(Light {
        position,
        colour: active_rgb * multiplier,
        plain: active_rgb,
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
        base: (active_rgb, radius, multiplier),
        flare_radius: 0.0,
        flares: Vec::new(),
    });
    out.push(ManagedMalachorLight {
        light_index: idx,
        storm_rgb: s_rgb,
        threshold_rgb: t_rgb,
        base_radius: radius,
        base_mult: multiplier,
        pulse_hz,
        phase,
        pulse_depth,
    });
}

/// Appends one rising volcanic-ash or Force-echo mote `SceneEmitter` (STRICTLY APPEND-ONLY!).
#[allow(clippy::too_many_arguments)]
fn push_rising_mote_emitter(
    scene: &mut Scene,
    emitter_indices: &mut Vec<usize>,
    name: &str,
    position: Vec3,
    spread_xy: f32,
    birthrate: f32,
    life_exp: f32,
    rise_vel: f32,
    size_start: f32,
    size_end: f32,
    col_start: [f32; 3],
    col_end: [f32; 3],
    alpha_mid: f32,
    additive: bool,
    texture: Rc<LoadedTexture>,
) -> usize {
    let placed = Placed {
        kind: ObjectKind::Placeable,
        object: None,
        model: name.to_string(),
        position: position.to_array(),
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

    let c0 = [
        col_start[0].clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
        col_start[1].clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
        col_start[2].clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
    ];
    let c1 = [
        ((c0[0] + col_end[0]) * 0.5).clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
        ((c0[1] + col_end[1]) * 0.5).clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
        ((c0[2] + col_end[2]) * 0.5).clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
    ];
    let c2 = [
        col_end[0].clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
        col_end[1].clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
        col_end[2].clamp(0.0, MAX_MALACHOR_ENV_EMISSIVE),
    ];

    let def = EmitterDef {
        update: Update::Fountain,
        render: Render::Normal,
        blend: if additive {
            ParticleBlend::Lighten
        } else {
            ParticleBlend::Normal
        },
        spawn_type: 0,
        flags: particles::flag::RANDOM | particles::flag::AFFECTED_BY_WIND,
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
    vals.set(particles::key::LIFE_EXP, &[life_exp]);
    vals.set(particles::key::VELOCITY, &[rise_vel]);
    vals.set(particles::key::RANDVEL, &[rise_vel * 0.42]);
    // Negative gravity drives slow buoyant rising volcanic ash / Force-echo motes out of the chasm
    vals.set(particles::key::GRAV, &[-0.18]);
    vals.set(particles::key::DRAG, &[0.12]);
    vals.set(particles::key::SPREAD, &[0.65]);
    vals.set(particles::key::XSIZE, &[spread_xy]);
    vals.set(particles::key::YSIZE, &[spread_xy]);
    vals.set(particles::key::SIZE_START, &[size_start]);
    vals.set(particles::key::SIZE_MID, &[(size_start + size_end) * 0.55]);
    vals.set(particles::key::SIZE_END, &[size_end]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[alpha_mid.clamp(0.0, 0.64)]);
    vals.set(particles::key::ALPHA_END, &[0.0]);
    vals.set(particles::key::COLOR_START, &c0);
    vals.set(particles::key::COLOR_MID, &c1);
    vals.set(particles::key::COLOR_END, &c2);

    let idx = scene.emitters.len();
    scene.emitters.push(SceneEmitter {
        instance: anchor_inst,
        node: 0,
        emitter: Emitter::new(def, vals),
        texture: Some(texture),
        fogged: !additive,
        anim_time: None,
        target: None,
    });
    emitter_indices.push(idx);
    idx
}

/// Applies Malachor V (`904mal` / `907mal`) storm-wracked atmosphere + Unknown Space Echo Threshold
/// accent lighting and append-only rising volcanic ash / Force-echo mote emitters onto `scene`,
/// reading `&scene.area_module` directly (matching `apply_polar_academy_atmosphere`).
///
/// Defaults to [`MalachorEnvMode::TrayusStorm`]; call [`apply_malachor_emperor_env_mode`] or
/// [`set_emperor_threshold_active`] when the Postgame True Sith Emperor Threshold activates.
pub fn apply_malachor_emperor_env(scene: &mut Scene) -> MalachorEmperorEnvState {
    apply_malachor_emperor_env_mode(scene, MalachorEnvMode::TrayusStorm)
}

/// Applies Malachor V (`904mal` / `907mal`) atmospheric lighting and emitters in the explicit `mode`.
pub fn apply_malachor_emperor_env_mode(
    scene: &mut Scene,
    mode: MalachorEnvMode,
) -> MalachorEmperorEnvState {
    if !is_malachor_emperor_module(&scene.area_module) {
        return MalachorEmperorEnvState::default();
    }

    let palette = malachor_atmosphere_palette(mode);
    scene.lighting.fog_colour = palette.fog_rgb;
    scene.lighting.fog_near = palette.fog_near;
    scene.lighting.fog_far = palette.fog_far;

    let mut lights = Vec::with_capacity(14);

    // 1. Hero Northern Abyss: Echo Threshold Archway (0, 48) & Sovereign Dais (0, 62)
    push_malachor_light(
        scene,
        &mut lights,
        Vec3::new(0.0, 48.0, 4.8),
        Vec3::new(0.46, 0.20, 0.64), // Storm mode: brooding abyssal violet portal halo
        Vec3::new(0.70, 0.26, 0.16), // Threshold mode: solemn Unknown Space crimson-gold glow
        mode,
        28.0,
        1.0,
        0.28,
        0.0,
        0.10,
    );
    push_malachor_light(
        scene,
        &mut lights,
        Vec3::new(0.0, 62.0, 5.2),
        Vec3::new(0.42, 0.26, 0.14), // Quiet tarnished-gold silhouette rim on the Sovereign Dais
        Vec3::new(0.66, 0.44, 0.16), // Awakened Emperor Dais solemn gold-ember glow
        mode,
        24.0,
        1.0,
        0.22,
        1.2,
        0.09,
    );

    // 2. Flanking Mass Shadow Gravity-Rift Pylons (NW, NE, W, E, SW, SE)
    let pylon_specs: [(Vec3, f32); 6] = [
        (Vec3::new(-20.0, 44.0, 4.2), 0.4),
        (Vec3::new(20.0, 44.0, 4.2), 1.9),
        (Vec3::new(-32.0, 12.0, 3.4), 3.1),
        (Vec3::new(32.0, 12.0, 3.4), 4.5),
        (Vec3::new(-28.0, -18.0, 3.4), 5.2),
        (Vec3::new(28.0, -18.0, 3.4), 2.6),
    ];
    for (pos, phase) in pylon_specs {
        push_malachor_light(
            scene,
            &mut lights,
            pos,
            Vec3::new(0.24, 0.62, 0.46), // Malachor sickly storm-emerald rift light
            Vec3::new(0.48, 0.20, 0.56), // Deepened Void-violet resonance under Threshold
            mode,
            19.0,
            0.95,
            0.42,
            phase,
            0.13,
        );
    }

    // 3. South Causeway & North Rim Storm-Censer Braziers (warm smoldering volcanic ember bounce)
    let brazier_specs: [(Vec3, f32); 6] = [
        (Vec3::new(-5.8, -46.0, 2.8), 0.3),
        (Vec3::new(5.8, -46.0, 2.8), 1.5),
        (Vec3::new(-5.8, -60.0, 2.8), 2.7),
        (Vec3::new(5.8, -60.0, 2.8), 3.9),
        (Vec3::new(-7.2, 41.0, 2.8), 4.8),
        (Vec3::new(7.2, 41.0, 2.8), 5.7),
    ];
    for (pos, phase) in brazier_specs {
        push_malachor_light(
            scene,
            &mut lights,
            pos,
            Vec3::new(0.66, 0.30, 0.14),
            Vec3::new(0.70, 0.34, 0.14),
            mode,
            13.5,
            0.92,
            1.35,
            phase,
            0.08,
        );
    }

    // 4. Strictly Append-Only Rising Volcanic Ash & Echo-Mote Emitters (never mutates/prunes prior entries)
    let mut emitter_indices = Vec::with_capacity(8);
    let tex_ash = build_ash_mote_texture("pr_mal_ash_mote", [158, 168, 164], 0.52);
    let tex_echo = build_ash_mote_texture("pr_mal_echo_mote", [132, 184, 168], 0.58);
    let tex_gold = build_ash_mote_texture("pr_emp_gold_mote", [184, 134, 72], 0.56);

    // Chasm rising volcanic ash drifts around Trayus Core perimeter (well off walkable floor)
    let ash_zones: [(&str, Vec3); 4] = [
        ("__pr_mal_ash_sw", Vec3::new(-22.0, -24.0, -4.5)),
        ("__pr_mal_ash_se", Vec3::new(22.0, -24.0, -4.5)),
        ("__pr_mal_ash_nw", Vec3::new(-28.0, 14.0, -4.5)),
        ("__pr_mal_ash_ne", Vec3::new(28.0, 14.0, -4.5)),
    ];
    for (name, pos) in ash_zones {
        push_rising_mote_emitter(
            scene,
            &mut emitter_indices,
            name,
            pos,
            11.0,
            7.0,
            7.5,
            1.65,
            0.18,
            0.44,
            [0.34, 0.38, 0.38],
            [0.16, 0.24, 0.22],
            0.44,
            false,
            Rc::clone(&tex_ash),
        );
    }

    // Faint storm-emerald / violet Force-echo motes ascending near the NW/NE Mass Shadow pylons
    for (name, pos) in [
        ("__pr_mal_echo_nw", Vec3::new(-20.0, 44.0, -1.5)),
        ("__pr_mal_echo_ne", Vec3::new(20.0, 44.0, -1.5)),
    ] {
        push_rising_mote_emitter(
            scene,
            &mut emitter_indices,
            name,
            pos,
            4.5,
            5.5,
            6.2,
            2.10,
            0.14,
            0.34,
            [0.24, 0.62, 0.48],
            [0.42, 0.20, 0.60],
            0.48,
            true,
            Rc::clone(&tex_echo),
        );
    }

    // Solemn crimson-gold sovereign echo ash ascending through the Unknown Space Threshold & Dais
    for (name, pos) in [
        ("__pr_emp_void_gate", Vec3::new(0.0, 48.0, -1.2)),
        ("__pr_emp_void_dais", Vec3::new(0.0, 62.0, 0.8)),
    ] {
        push_rising_mote_emitter(
            scene,
            &mut emitter_indices,
            name,
            pos,
            6.2,
            6.5,
            7.0,
            1.45,
            0.16,
            0.36,
            [0.68, 0.32, 0.14],
            [0.54, 0.38, 0.16],
            0.46,
            true,
            Rc::clone(&tex_gold),
        );
    }

    MalachorEmperorEnvState {
        active: true,
        mode: Some(mode),
        lights,
        emitter_indices,
        clock_s: 0.0,
    }
}

/// Switches a live [`MalachorEmperorEnvState`] between `TrayusStorm` and `EmperorThreshold`
/// atmospheric palettes without recreating lights or touching `scene.emitters`.
pub fn set_emperor_threshold_active(
    state: &mut MalachorEmperorEnvState,
    scene: &mut Scene,
    threshold_active: bool,
) {
    if !state.active {
        return;
    }
    let next_mode = if threshold_active {
        MalachorEnvMode::EmperorThreshold
    } else {
        MalachorEnvMode::TrayusStorm
    };
    if state.mode == Some(next_mode) {
        return;
    }
    state.mode = Some(next_mode);
    let palette = malachor_atmosphere_palette(next_mode);
    scene.lighting.fog_colour = palette.fog_rgb;
    scene.lighting.fog_near = palette.fog_near;
    scene.lighting.fog_far = palette.fog_far;

    for ml in &state.lights {
        if let Some(light) = scene.lights.get_mut(ml.light_index) {
            let rgb = match next_mode {
                MalachorEnvMode::TrayusStorm => ml.storm_rgb,
                MalachorEnvMode::EmperorThreshold => ml.threshold_rgb,
            };
            light.plain = rgb;
            light.colour = rgb * ml.base_mult;
            light.base = (rgb, ml.base_radius, ml.base_mult);
        }
    }
}

/// Ticks subtle abyssal storm-fissure breathing & Threshold harmonic light modulation each frame.
pub fn update_malachor_emperor_env(state: &mut MalachorEmperorEnvState, scene: &mut Scene, dt: f32) {
    if !state.active || !dt.is_finite() || dt <= 0.0 {
        return;
    }
    let step = dt.min(0.25);
    state.clock_s += step;
    let t = state.clock_s;
    let mode = state.mode.unwrap_or(MalachorEnvMode::TrayusStorm);

    for ml in &state.lights {
        let Some(light) = scene.lights.get_mut(ml.light_index) else {
            continue;
        };
        let base_rgb = match mode {
            MalachorEnvMode::TrayusStorm => ml.storm_rgb,
            MalachorEnvMode::EmperorThreshold => ml.threshold_rgb,
        };
        let wave = (t * ml.pulse_hz * TAU + ml.phase).sin();
        let harmonic = (t * ml.pulse_hz * 1.618 * TAU + ml.phase * 0.7).cos();
        let gain = (1.0 + ml.pulse_depth * (0.72 * wave + 0.28 * harmonic)).clamp(0.74, 1.12);
        let mod_rgb = (base_rgb * gain).clamp(Vec3::ZERO, Vec3::splat(MAX_MALACHOR_ENV_EMISSIVE));
        light.plain = mod_rgb;
        light.colour = mod_rgb * ml.base_mult;
    }
}

// ====================================================================================================
// Unit Tests
// ====================================================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redeemed_glb::GlbAsset;
    use std::path::Path;

    fn scene_for(module: &str) -> Scene {
        let mut s = Scene::blank();
        s.area_module = module.to_string();
        s
    }

    #[test]
    fn module_scoping_covers_only_904mal_and_907mal() {
        assert!(is_malachor_core_module_name("904mal"));
        assert!(is_malachor_core_module_name("904MAL"));
        assert!(is_malachor_core_module_name("907mal"));
        assert!(is_malachor_core_module_name(" 907MAL "));
        assert!(!is_malachor_core_module_name("901mal"));
        assert!(!is_malachor_core_module_name("903mal"));
        assert!(!is_malachor_core_module_name("231tel"));
        assert!(!is_malachor_core_module_name("262tel"));
        assert!(!is_malachor_core_module_name("301nar"));
    }

    #[test]
    fn palettes_and_injected_lights_are_strictly_bloom_safe() {
        for mode in [MalachorEnvMode::TrayusStorm, MalachorEnvMode::EmperorThreshold] {
            let p = malachor_atmosphere_palette(mode);
            for c in [p.primary_rgb, p.secondary_rgb, p.accent_rgb] {
                assert!(c.max_element() <= MAX_MALACHOR_ENV_EMISSIVE + 1e-6);
                assert!(c.min_element() >= 0.0);
            }
            let mut scene = scene_for("904mal");
            let mut st = apply_malachor_emperor_env_mode(&mut scene, mode);
            assert!(st.active);
            assert_eq!(st.mode, Some(mode));
            assert!(st.managed_light_count() >= 12);
            for light in &scene.lights {
                assert_eq!(light.owner, usize::MAX);
                assert!(light.node.is_none());
                assert!(light.flares.is_empty());
                assert!(light.plain.max_element() <= MAX_MALACHOR_ENV_EMISSIVE + 1e-5);
            }
            // Tick across 120 frames and verify bloom ceiling holds strictly!
            for _ in 0..120 {
                update_malachor_emperor_env(&mut st, &mut scene, 1.0 / 30.0);
                for light in &scene.lights {
                    assert!(light.plain.is_finite());
                    assert!(light.plain.max_element() <= MAX_MALACHOR_ENV_EMISSIVE + 1e-5);
                }
            }
        }
    }

    #[test]
    fn emitters_are_strictly_append_only_and_threshold_mode_switches_cleanly() {
        let mut scene = scene_for("907mal");
        // Pre-seed 2 existing scene emitters; indices 0 and 1 MUST stay intact!
        let seed_tex = build_ash_mote_texture("seed", [100, 100, 100], 0.4);
        let mut dummy_idx = Vec::new();
        let pre0 = push_rising_mote_emitter(
            &mut scene,
            &mut dummy_idx,
            "pre_emitter_0",
            Vec3::ZERO,
            1.0,
            1.0,
            1.0,
            1.0,
            0.1,
            0.2,
            [0.2, 0.2, 0.2],
            [0.1, 0.1, 0.1],
            0.3,
            false,
            Rc::clone(&seed_tex),
        );
        let pre1 = push_rising_mote_emitter(
            &mut scene,
            &mut dummy_idx,
            "pre_emitter_1",
            Vec3::X,
            1.0,
            1.0,
            1.0,
            1.0,
            0.1,
            0.2,
            [0.2, 0.2, 0.2],
            [0.1, 0.1, 0.1],
            0.3,
            false,
            seed_tex,
        );
        assert_eq!((pre0, pre1), (0, 1));
        assert_eq!(scene.emitters.len(), 2);

        let mut st = apply_malachor_emperor_env(&mut scene);
        assert!(st.active);
        assert_eq!(st.mode, Some(MalachorEnvMode::TrayusStorm));
        assert_eq!(st.emitter_count(), 8);
        assert_eq!(scene.emitters.len(), 10);
        assert_eq!(st.emitter_indices()[0], 2);
        assert_eq!(scene.emitters[0].emitter.def.texture, "pre_emitter_0");
        assert_eq!(scene.emitters[1].emitter.def.texture, "pre_emitter_1");

        let before_arch_rgb = scene.lights[0].plain;
        set_emperor_threshold_active(&mut st, &mut scene, true);
        assert_eq!(st.mode, Some(MalachorEnvMode::EmperorThreshold));
        assert_eq!(scene.emitters.len(), 10, "mode toggle must never delete emitters");
        assert_ne!(
            scene.lights[0].plain, before_arch_rgb,
            "Threshold mode must shift archway light toward crimson-gold"
        );
        assert!(scene.lights[0].plain.x > scene.lights[0].plain.z);
    }

    #[test]
    fn non_malachor_modules_leave_scene_untouched() {
        let mut scene = scene_for("231tel");
        let st = apply_malachor_emperor_env(&mut scene);
        assert!(!st.active);
        assert_eq!(st.managed_light_count(), 0);
        assert_eq!(st.emitter_count(), 0);
        assert!(scene.lights.is_empty());
        assert!(scene.emitters.is_empty());
    }

    #[test]
    fn malachor_fragment_toml_parses_cleanly_and_clears_trayus_core_arena() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("repo root");
        let toml_path = root
            .join("tools")
            .join("assets")
            .join("malachor_emperor_fragment.toml");
        let raw_bytes = std::fs::read(&toml_path).expect("read malachor_emperor_fragment.toml");
        assert!(
            !raw_bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
            "TOML must have zero UTF-8 BOM"
        );
        assert!(
            raw_bytes.iter().all(|&b| b < 0x80),
            "TOML must contain strictly 7-bit ASCII bytes"
        );
        let text = String::from_utf8(raw_bytes).expect("utf8");
        let doc = text
            .parse::<toml_edit::DocumentMut>()
            .expect("strict toml_edit parse");
        let arr = doc
            .get("room_replacements")
            .and_then(|item| item.as_array_of_tables())
            .expect("[[room_replacements]] array");
        assert_eq!(arr.len(), 24, "expected 24 verified Malachor/Emperor placements");

        let mut seen_resrefs = std::collections::HashSet::new();
        for tbl in arr.iter() {
            let resref = tbl.get("resref").and_then(|v| v.as_str()).expect("resref");
            let file = tbl.get("file").and_then(|v| v.as_str()).expect("file");
            let room = tbl.get("room").and_then(|v| v.as_str()).expect("room");
            let modules: Vec<&str> = tbl
                .get("modules")
                .and_then(|v| v.as_array())
                .expect("modules")
                .iter()
                .map(|x| x.as_str().expect("module str"))
                .collect();
            let offset: Vec<f64> = tbl
                .get("offset")
                .and_then(|v| v.as_array())
                .expect("offset")
                .iter()
                .map(|x| x.as_float().or_else(|| x.as_integer().map(|i| i as f64)).expect("f64"))
                .collect();
            assert_eq!(offset.len(), 3);
            assert_eq!(room.to_ascii_lowercase(), "904mal");
            assert_eq!(modules, vec!["904mal", "907mal"]);
            assert!(file.starts_with("models/pr_"));
            assert!(file.ends_with(".glb"));
            // Room 904mal origin is (0,0,0), so offset XY == world XY; verify >= 28m clear of Trayus Core!
            let core_r = offset[0].hypot(offset[1]);
            assert!(
                core_r >= 28.0,
                "{resref} crowds Trayus Core arena: {core_r:.2}m < 28.0m"
            );
            seen_resrefs.insert(resref.to_string());
        }
        for required in [
            "pr_mal_trayus_spire",
            "pr_mal_shadow_pylon",
            "pr_emp_threshold_arch",
            "pr_emp_sovereign_dais",
            "pr_mal_storm_brazier",
        ] {
            assert!(
                seen_resrefs.contains(required),
                "missing hero asset {required} in malachor_emperor_fragment.toml"
            );
        }

        // Enforce zero non-ASCII bytes, zero BOM, and zero emitter deletion in this Rust module!
        let src_bytes = include_str!("malachor_emperor_env.rs").as_bytes();
        assert!(!src_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert!(src_bytes.iter().all(|&b| b < 0x80));
        let prod_section = include_str!("malachor_emperor_env.rs")
            .split("#[cfg(test)]")
            .next()
            .expect("production section");
        for forbidden in [
            concat!("emitters.", "retain"),
            concat!("emitters.", "remove"),
            concat!("emitters.", "clear"),
        ] {
            assert!(
                !prod_section.contains(forbidden),
                "forbidden emitter mutation {forbidden} in production code"
            );
        }
    }

    #[test]
    fn committed_malachor_glb_and_png_pack_binaries_load_cleanly() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("repo root");

        for glb_name in [
            "pr_mal_trayus_spire.glb",
            "pr_mal_shadow_pylon.glb",
            "pr_emp_threshold_arch.glb",
            "pr_emp_sovereign_dais.glb",
            "pr_mal_storm_brazier.glb",
        ] {
            let p = root.join("pack").join("models").join(glb_name);
            let asset = GlbAsset::load(&p)
                .unwrap_or_else(|e| panic!("GlbAsset::load failed for {}: {e}", p.display()));
            assert!(
                asset.odyssey_z_up,
                "{glb_name} must declare extras.odyssey_z_up = true"
            );
            assert!(
                !asset.primitives.is_empty(),
                "{glb_name} must contain non-empty rendered primitives"
            );
        }

        const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        for png_name in [
            "pr_mal_basalt_albedo.png",
            "pr_mal_basalt_normal.png",
            "pr_mal_sith_bronze_albedo.png",
            "pr_mal_sith_bronze_normal.png",
            "pr_emp_runic_stone_albedo.png",
        ] {
            let p = root.join("pack").join("textures").join(png_name);
            let data = std::fs::read(&p)
                .unwrap_or_else(|e| panic!("missing or unreadable PNG {}: {e}", p.display()));
            assert!(data.len() > 24, "{png_name} truncated");
            assert_eq!(&data[0..8], &PNG_SIG, "{png_name} invalid PNG signature");
            assert_eq!(&data[12..16], b"IHDR", "{png_name} missing IHDR chunk");
            let w = u32::from_be_bytes(data[16..20].try_into().unwrap());
            let h = u32::from_be_bytes(data[20..24].try_into().unwrap());
            assert_eq!((w, h), (1024, 1024), "{png_name} expected 1024x1024 POT texture");
        }
    }
}
