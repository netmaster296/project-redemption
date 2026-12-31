//! Wave 5B: Dantooine (`601dan`, `605dan`, `650dan`) & Korriban (`701kor`, `702kor`)
//! Atmospheric Lighting, Dust-Haze Contrast & Strictly Append-Only Environmental Motes.
//!
//! Strictly scoped to Dantooine (`601dan` Khoonda Plains, `605dan` Jedi Enclave Courtyard,
//! `650dan` Ruined/Rebuilt Jedi Enclave) and Korriban (`701kor` Valley of the Dark Lords,
//! `702kor` Sith Academy), and disabled cleanly whenever `PR_VANILLA_LIGHTING=1` is set.
//!
//! - **Dantooine Pastoral & Enclave Ruins (`601dan`, `605dan`, `650dan`):**
//!   Warm golden afternoon sunlight contrasting cool sage-sky / weathered marble bounce fill,
//!   paired with gently drifting golden pollen and meadow spore motes.
//! - **Korriban Valley & Sith Academy (`701kor`, `702kor`):**
//!   Oppressive red-ochre canyon dust haze (`scene.lighting.fog_colour`) and smoldering
//!   crimson funeral-brazier glow contrasting brooding volcanic obsidian shadow fill, paired
//!   with swirling ochre canyon dust and rising dark-side ash-ember motes.
//! - Strictly append-only on `scene.emitters` (`scene.emitters.push` ONLY; zero removal or
//!   reindexing of prior emitters) and bloom-safe (`<= MAX_DAN_KOR_EMISSIVE = 0.76`).

use std::f32::consts::TAU;
use std::rc::Rc;

use glam::Vec3;

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Geometry, Light, Material, Scene, SceneEmitter};

/// Bloom-safe emissive & dynamic-light ceiling enforced across all Dantooine / Korriban accents.
pub const MAX_DAN_KOR_EMISSIVE: f32 = 0.76;

/// All retail module ResRefs enhanced by this atmospheric pass.
pub const DANTOOINE_KORRIBAN_MODULES: [&str; 5] = [
    "601dan",
    "605dan",
    "650dan",
    "701kor",
    "702kor",
];

/// Atmospheric biome classification across Dantooine and Korriban.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DantooineKorribanZone {
    /// Golden sunlit pastoral grasslands of Khoonda Plains (`601dan`).
    DantooinePlains,
    /// Warm golden-hour shafts across shattered Jedi Enclave ruins (`605dan`, `650dan`).
    DantooineEnclaveRuins,
    /// Oppressive red-ochre desert dust storms in Valley of the Dark Lords (`701kor`).
    KorribanValley,
    /// Austere crimson brazier light & suffocating tomb dust in Sith Academy (`702kor`).
    KorribanSithAcademy,
}

/// Calibrated bloom-safe lighting, fog haze, and particle mote palette for a zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DanKorAtmospherePalette {
    /// Primary sunlight or crimson brazier key colour (strictly `<= MAX_DAN_KOR_EMISSIVE`).
    pub key_rgb: Vec3,
    /// Secondary sky-fill or dark-obsidian shadow contrast colour (`<= MAX_DAN_KOR_EMISSIVE`).
    pub fill_rgb: Vec3,
    /// Key light multiplier.
    pub key_intensity: f32,
    /// Fill light multiplier.
    pub fill_intensity: f32,
    /// Atmospheric dust/pollen haze fog colour (`scene.lighting.fog_colour`).
    pub fog_rgb: [f32; 3],
    /// Fog near distance (meters).
    pub fog_near: f32,
    /// Fog far distance (meters).
    pub fog_far: f32,
    /// Soft drifting pollen (Dantooine) or red-ochre canyon dust (Korriban) colour.
    pub primary_mote_rgb: [f32; 3],
    /// Secondary sunlit spore (Dantooine) or rising volcanic ash-ember (Korriban) colour.
    pub accent_mote_rgb: [f32; 3],
}

/// Returns `true` strictly for Dantooine (`601/605/650dan`) and Korriban (`701/702kor`)
/// when visual lighting overrides are enabled (`false` under `PR_VANILLA_LIGHTING=1`).
#[inline]
pub fn is_dantooine_korriban_module(module: &str) -> bool {
    if vanilla_lighting_override_disabled() {
        return false;
    }
    classify_dantooine_korriban_module(module).is_some()
}

/// Classifies a retail module ResRef into [`DantooineKorribanZone`].
#[inline]
pub fn classify_dantooine_korriban_module(module: &str) -> Option<DantooineKorribanZone> {
    match module.trim().to_ascii_lowercase().as_str() {
        "601dan" => Some(DantooineKorribanZone::DantooinePlains),
        "605dan" | "650dan" => Some(DantooineKorribanZone::DantooineEnclaveRuins),
        "701kor" => Some(DantooineKorribanZone::KorribanValley),
        "702kor" => Some(DantooineKorribanZone::KorribanSithAcademy),
        _ => None,
    }
}

/// Returns the calibrated 3951 BBY bloom-safe lighting & mote palette for `zone`.
pub fn zone_atmosphere_palette(zone: DantooineKorribanZone) -> DanKorAtmospherePalette {
    match zone {
        DantooineKorribanZone::DantooinePlains => DanKorAtmospherePalette {
            key_rgb: Vec3::new(0.74, 0.62, 0.34),
            fill_rgb: Vec3::new(0.34, 0.48, 0.56),
            key_intensity: 0.96,
            fill_intensity: 0.58,
            fog_rgb: [0.46, 0.44, 0.32],
            fog_near: 72.0,
            fog_far: 380.0,
            primary_mote_rgb: [0.74, 0.66, 0.36],
            accent_mote_rgb: [0.64, 0.72, 0.34],
        },
        DantooineKorribanZone::DantooineEnclaveRuins => DanKorAtmospherePalette {
            key_rgb: Vec3::new(0.72, 0.56, 0.28),
            fill_rgb: Vec3::new(0.28, 0.40, 0.48),
            key_intensity: 0.92,
            fill_intensity: 0.60,
            fog_rgb: [0.36, 0.35, 0.26],
            fog_near: 58.0,
            fog_far: 310.0,
            primary_mote_rgb: [0.72, 0.62, 0.32],
            accent_mote_rgb: [0.62, 0.66, 0.34],
        },
        DantooineKorribanZone::KorribanValley => DanKorAtmospherePalette {
            key_rgb: Vec3::new(0.74, 0.30, 0.14),
            fill_rgb: Vec3::new(0.32, 0.14, 0.12),
            key_intensity: 0.94,
            fill_intensity: 0.66,
            fog_rgb: [0.28, 0.13, 0.09],
            fog_near: 44.0,
            fog_far: 245.0,
            primary_mote_rgb: [0.68, 0.34, 0.18],
            accent_mote_rgb: [0.74, 0.26, 0.08],
        },
        DantooineKorribanZone::KorribanSithAcademy => DanKorAtmospherePalette {
            key_rgb: Vec3::new(0.72, 0.24, 0.10),
            fill_rgb: Vec3::new(0.24, 0.16, 0.20),
            key_intensity: 0.90,
            fill_intensity: 0.62,
            fog_rgb: [0.18, 0.09, 0.08],
            fog_near: 28.0,
            fog_far: 165.0,
            primary_mote_rgb: [0.58, 0.28, 0.18],
            accent_mote_rgb: [0.74, 0.28, 0.08],
        },
    }
}

#[derive(Clone, Debug)]
struct ManagedDanKorLight {
    light_index: usize,
    base_rgb: Vec3,
    base_radius: f32,
    base_mult: f32,
    pulse_hz: f32,
    phase: f32,
    is_flickering_brazier: bool,
}

/// Live runtime state handle returned by [`apply_dantooine_korriban_env`] and stepped per frame
/// by [`update_dantooine_korriban_env`].
#[derive(Clone, Debug, Default)]
pub struct DantooineKorribanEnvState {
    pub active: bool,
    pub zone: Option<DantooineKorribanZone>,
    lights: Vec<ManagedDanKorLight>,
    emitter_indices: Vec<usize>,
    clock_s: f32,
}

impl DantooineKorribanEnvState {
    /// Number of managed atmospheric / brazier dynamic lights injected.
    pub fn managed_light_count(&self) -> usize {
        self.lights.len()
    }

    /// Number of append-only pollen/dust/ember emitters attached to `scene.emitters`.
    pub fn emitter_count(&self) -> usize {
        self.emitter_indices.len()
    }

    /// Strictly append-only indices into `scene.emitters`.
    pub fn emitter_indices(&self) -> &[usize] {
        &self.emitter_indices
    }
}

/// Verified retail `.lyt`/`.wok` landmark anchor sets `(world_pos, is_fill_accent, radius)`
/// matching Khoonda Plains, Jedi Enclave, Valley of the Dark Lords, and Sith Academy.
fn module_anchor_specs(module_low: &str) -> &'static [([f32; 3], bool, f32)] {
    match module_low {
        // 601dan: Khoonda Estate plaza (601dana), west plains road (601danb), east plains (601danf)
        "601dan" => &[
            ([340.0, 134.0, 14.5], false, 44.0),
            ([258.0, 152.0, 13.0], true, 38.0),
            ([462.0, 118.0, 16.5], false, 42.0),
        ],
        // 605dan: Enclave facade courtyard (605danc), salvager ridge (605dane), east approach (605dana)
        "605dan" => &[
            ([126.0, 136.0, 8.8], false, 36.0),
            ([188.0, 128.0, 9.6], true, 34.0),
            ([308.0, 84.0, 9.2], false, 34.0),
        ],
        // 650dan: Ruined Enclave atrium (650dan_03), east wing (650dan_04), Council hall (650dan_13)
        "650dan" => &[
            ([82.0, 92.0, 10.6], false, 26.0),
            ([112.0, 92.0, 10.2], true, 20.0),
            ([102.0, 38.0, 9.4], false, 26.0),
        ],
        // 701kor: Valley landing basin (701kore), canyon ramp (701korb), Sith Academy gate approach (701korc)
        "701kor" => &[
            ([78.0, 198.0, 9.5], false, 42.0),
            ([72.0, 62.0, 18.0], true, 34.0),
            ([48.0, 26.0, 18.5], false, 32.0),
        ],
        // 702kor: Sith Academy vestibule (702korp), central hub (702korr), library (702kor2b), training pit (702korx)
        "702kor" => &[
            ([121.5, 146.0, 5.2], false, 24.0),
            ([121.5, 72.0, 8.2], false, 28.0),
            ([96.0, 114.0, 7.6], true, 22.0),
            ([186.0, 52.0, 10.4], false, 24.0),
        ],
        _ => &[],
    }
}

/// Builds a soft procedural pollen/dust/ember mote sprite texture in RAM (zero disk I/O).
fn build_mote_texture(name: &str, rgb: [u8; 3], is_ember: bool) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    let exp = if is_ember { 3.0 } else { 2.0 };
    let peak_a = if is_ember { 216.0 } else { 176.0 };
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

fn push_managed_light(
    scene: &mut Scene,
    out: &mut Vec<ManagedDanKorLight>,
    position: Vec3,
    rgb: Vec3,
    radius: f32,
    multiplier: f32,
    pulse_hz: f32,
    phase: f32,
    is_flickering_brazier: bool,
) {
    let clamped_rgb = rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_DAN_KOR_EMISSIVE));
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
        owner: usize::MAX,
        node: None,
        base: (clamped_rgb, radius, multiplier),
        flare_radius: 0.0,
        flares: Vec::new(),
    });
    out.push(ManagedDanKorLight {
        light_index: idx,
        base_rgb: clamped_rgb,
        base_radius: radius,
        base_mult: multiplier,
        pulse_hz,
        phase,
        is_flickering_brazier,
    });
}

/// Appends one golden pollen/spore or Korriban dust/ash-ember `SceneEmitter` (STRICTLY APPEND-ONLY!).
#[allow(clippy::too_many_arguments)]
fn append_env_emitter(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    span_xy: (f32, f32),
    birthrate: f32,
    color_start: [f32; 3],
    color_end: [f32; 3],
    is_rising_ember: bool,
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
        blend: if is_rising_ember {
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
    vals.set(particles::key::LIFE_EXP, &[if is_rising_ember { 4.0 } else { 7.2 }]);
    vals.set(particles::key::VELOCITY, &[if is_rising_ember { 0.34 } else { 0.14 }]);
    vals.set(particles::key::RANDVEL, &[if is_rising_ember { 0.42 } else { 0.22 }]);
    vals.set(particles::key::GRAV, &[if is_rising_ember { -0.14 } else { 0.02 }]);
    vals.set(particles::key::DRAG, &[if is_rising_ember { 0.44 } else { 0.30 }]);
    vals.set(particles::key::SPREAD, &[if is_rising_ember { 1.05 } else { 0.85 }]);
    vals.set(particles::key::XSIZE, &[span_xy.0]);
    vals.set(particles::key::YSIZE, &[span_xy.1]);
    vals.set(particles::key::SIZE_START, &[if is_rising_ember { 0.030 } else { 0.028 }]);
    vals.set(particles::key::SIZE_MID, &[if is_rising_ember { 0.048 } else { 0.044 }]);
    vals.set(particles::key::SIZE_END, &[0.014]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[if is_rising_ember { 0.44 } else { 0.30 }]);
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

/// Applies Dantooine (`601/605/650dan`) golden sunlight & pastoral pollen motes or Korriban
/// (`701/702kor`) oppressive red-ochre dust haze & rising ash-ember motes on area load.
///
/// Strictly returns an inactive default state outside `DANTOOINE_KORRIBAN_MODULES` or when
/// `PR_VANILLA_LIGHTING=1` is set.
pub fn apply_dantooine_korriban_env(scene: &mut Scene) -> DantooineKorribanEnvState {
    if !is_dantooine_korriban_module(&scene.area_module) {
        return DantooineKorribanEnvState::default();
    }
    let module_low = scene.area_module.trim().to_ascii_lowercase();
    let Some(zone) = classify_dantooine_korriban_module(&module_low) else {
        return DantooineKorribanEnvState::default();
    };
    let pal = zone_atmosphere_palette(zone);
    let anchors = module_anchor_specs(&module_low);
    let is_korriban = matches!(
        zone,
        DantooineKorribanZone::KorribanValley | DantooineKorribanZone::KorribanSithAcademy
    );

    // Apply atmospheric pastoral warmth (Dantooine) or oppressive red-ochre dust haze (Korriban).
    scene.lighting.fog_colour = pal.fog_rgb;
    scene.lighting.fog_near = pal.fog_near;
    scene.lighting.fog_far = pal.fog_far;

    let mut state = DantooineKorribanEnvState {
        active: true,
        zone: Some(zone),
        lights: Vec::new(),
        emitter_indices: Vec::new(),
        clock_s: 0.0,
    };

    let pri_u8 = [
        (pal.primary_mote_rgb[0] * 255.0).round() as u8,
        (pal.primary_mote_rgb[1] * 255.0).round() as u8,
        (pal.primary_mote_rgb[2] * 255.0).round() as u8,
    ];
    let acc_u8 = [
        (pal.accent_mote_rgb[0] * 255.0).round() as u8,
        (pal.accent_mote_rgb[1] * 255.0).round() as u8,
        (pal.accent_mote_rgb[2] * 255.0).round() as u8,
    ];
    let primary_tex = build_mote_texture(
        if is_korriban { "__pr_kor_ochre_dust" } else { "__pr_dan_gold_pollen" },
        pri_u8,
        false,
    );
    let accent_tex = build_mote_texture(
        if is_korriban { "__pr_kor_ash_ember" } else { "__pr_dan_meadow_spore" },
        acc_u8,
        is_korriban,
    );

    for (idx, &(pos_arr, is_fill, radius)) in anchors.iter().enumerate() {
        let pos = Vec3::from(pos_arr);
        let (rgb, mult) = if is_fill {
            (pal.fill_rgb, pal.fill_intensity)
        } else {
            (pal.key_rgb, pal.key_intensity)
        };
        let is_brazier = is_korriban && !is_fill;
        let pulse_hz = if is_brazier {
            0.48 + idx as f32 * 0.11
        } else {
            0.10 + idx as f32 * 0.03
        };
        push_managed_light(
            scene,
            &mut state.lights,
            pos,
            rgb,
            radius,
            mult,
            pulse_hz,
            idx as f32 * 1.25,
            is_brazier,
        );

        let span = if matches!(
            zone,
            DantooineKorribanZone::DantooinePlains | DantooineKorribanZone::KorribanValley
        ) {
            (22.0, 22.0)
        } else {
            (14.0, 14.0)
        };
        let primary_name = if is_korriban {
            format!("__pr_kor_dust_{module_low}_{idx:02}")
        } else {
            format!("__pr_dan_pollen_{module_low}_{idx:02}")
        };
        state.emitter_indices.push(append_env_emitter(
            scene,
            &primary_name,
            pos - Vec3::new(0.0, 0.0, 2.2),
            span,
            if is_korriban { 10.5 } else { 8.5 },
            pal.primary_mote_rgb,
            [
                pal.primary_mote_rgb[0] * 0.72,
                pal.primary_mote_rgb[1] * 0.72,
                pal.primary_mote_rgb[2] * 0.70,
            ],
            false,
            primary_tex.clone(),
        ));

        if idx < 2 {
            let accent_name = if is_korriban {
                format!("__pr_kor_ember_{module_low}_{idx:02}")
            } else {
                format!("__pr_dan_spore_{module_low}_{idx:02}")
            };
            state.emitter_indices.push(append_env_emitter(
                scene,
                &accent_name,
                pos - Vec3::new(0.0, 0.0, 3.0),
                (span.0 * 0.75, span.1 * 0.75),
                if is_korriban { 6.0 } else { 5.5 },
                pal.accent_mote_rgb,
                [
                    pal.accent_mote_rgb[0] * 0.60,
                    pal.accent_mote_rgb[1] * 0.50,
                    pal.accent_mote_rgb[2] * 0.42,
                ],
                is_korriban,
                accent_tex.clone(),
            ));
        }
    }

    state
}

/// Steps Dantooine golden-sunlight drift and Korriban funeral-brazier flicker cleanly per frame.
/// Zero allocations; no-op outside scope or under `PR_VANILLA_LIGHTING=1`.
pub fn update_dantooine_korriban_env(
    state: &mut DantooineKorribanEnvState,
    scene: &mut Scene,
    dt: f32,
) {
    if !state.active || !is_dantooine_korriban_module(&scene.area_module) {
        return;
    }
    let dt = dt.clamp(0.0, 0.25);
    state.clock_s += dt;
    let t = state.clock_s;

    for ml in &state.lights {
        if let Some(light) = scene.lights.get_mut(ml.light_index) {
            let wave = (t * ml.pulse_hz * TAU + ml.phase).sin();
            let harmonic = (t * ml.pulse_hz * 2.15 * TAU + ml.phase * 1.6).cos();
            let mod_amp = if ml.is_flickering_brazier { 0.13 } else { 0.035 };
            let mult = (ml.base_mult * (1.0 + mod_amp * (0.70 * wave + 0.30 * harmonic)))
                .clamp(0.32, 1.12);
            let rgb = ml.base_rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_DAN_KOR_EMISSIVE));
            light.colour = rgb * mult;
            light.plain = rgb;
            light.radius = ml.base_radius * (1.0 + 0.025 * wave);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn dantooine_korriban_env_is_strictly_scoped_to_five_target_modules() {
        for m in DANTOOINE_KORRIBAN_MODULES {
            assert!(is_dantooine_korriban_module(m), "{m} must activate");
            assert!(is_dantooine_korriban_module(&m.to_ascii_uppercase()));
            assert!(classify_dantooine_korriban_module(m).is_some());
        }
        for excluded in [
            "602dan", "604dan", "610dan", "710kor", "711kor", "101per", "154har", "201tel",
            "301nar", "401dxn", "501ond", "904mal", "003ebo", "",
        ] {
            assert!(
                !is_dantooine_korriban_module(excluded),
                "{excluded} must NEVER activate dantooine_korriban_env"
            );
            let mut scene = Scene::blank();
            scene.area_module = excluded.to_string();
            let state = apply_dantooine_korriban_env(&mut scene);
            assert!(!state.active);
            assert_eq!(state.managed_light_count(), 0);
            assert_eq!(state.emitter_count(), 0);
            assert!(scene.lights.is_empty());
            assert!(scene.emitters.is_empty());
        }
    }

    #[test]
    fn palettes_contrast_golden_dantooine_against_red_ochre_korriban_and_stay_bloom_safe() {
        let dan_p = zone_atmosphere_palette(DantooineKorribanZone::DantooinePlains);
        let dan_e = zone_atmosphere_palette(DantooineKorribanZone::DantooineEnclaveRuins);
        let kor_v = zone_atmosphere_palette(DantooineKorribanZone::KorribanValley);
        let kor_a = zone_atmosphere_palette(DantooineKorribanZone::KorribanSithAcademy);

        // Dantooine is warm pastoral golden sunlight (high R & G, cool sky fill)
        assert!(dan_p.key_rgb.x > 0.65 && dan_p.key_rgb.y > 0.55);
        assert!(dan_p.fill_rgb.z > dan_p.fill_rgb.x);
        assert!(dan_e.key_rgb.y > kor_v.key_rgb.y + 0.20);

        // Korriban is oppressive red-ochre desert/crimson (R dominates G & B sharply)
        assert!(kor_v.key_rgb.x > kor_v.key_rgb.y * 2.0);
        assert!(kor_v.fog_rgb[0] > kor_v.fog_rgb[2] * 2.5);
        assert!(kor_a.key_rgb.x > kor_a.key_rgb.y * 2.5);
        assert!(kor_a.fog_far < dan_p.fog_far);

        for zone in [
            DantooineKorribanZone::DantooinePlains,
            DantooineKorribanZone::DantooineEnclaveRuins,
            DantooineKorribanZone::KorribanValley,
            DantooineKorribanZone::KorribanSithAcademy,
        ] {
            let p = zone_atmosphere_palette(zone);
            assert!(p.key_rgb.max_element() <= MAX_DAN_KOR_EMISSIVE + 1e-5);
            assert!(p.fill_rgb.max_element() <= MAX_DAN_KOR_EMISSIVE + 1e-5);
            assert!(p.primary_mote_rgb.iter().copied().fold(0.0_f32, f32::max) <= MAX_DAN_KOR_EMISSIVE + 1e-5);
            assert!(p.accent_mote_rgb.iter().copied().fold(0.0_f32, f32::max) <= MAX_DAN_KOR_EMISSIVE + 1e-5);
        }
    }

    #[test]
    fn emitters_are_strictly_append_only_and_lights_animate_cleanly() {
        let mut scene = Scene::blank();
        scene.area_module = "701kor".to_string();

        let pre_tex = build_mote_texture("preexisting", [120, 120, 120], false);
        let e0 = append_env_emitter(
            &mut scene,
            "pre_emitter_0",
            Vec3::ZERO,
            (1.0, 1.0),
            1.0,
            [0.4, 0.4, 0.4],
            [0.4, 0.4, 0.4],
            false,
            pre_tex.clone(),
        );
        let e1 = append_env_emitter(
            &mut scene,
            "pre_emitter_1",
            Vec3::ZERO,
            (1.0, 1.0),
            1.0,
            [0.4, 0.4, 0.4],
            [0.4, 0.4, 0.4],
            false,
            pre_tex,
        );
        assert_eq!((e0, e1), (0, 1));

        let mut state = apply_dantooine_korriban_env(&mut scene);
        assert!(state.active);
        assert_eq!(state.zone, Some(DantooineKorribanZone::KorribanValley));
        assert_eq!(state.managed_light_count(), 3);
        assert_eq!(state.emitter_count(), 5);
        assert_eq!(scene.emitters.len(), 7);
        assert_eq!(scene.emitters[0].emitter.def.texture, "pre_emitter_0");
        assert_eq!(scene.emitters[1].emitter.def.texture, "pre_emitter_1");
        assert!(state.emitter_indices().iter().all(|&i| i >= 2));

        // Verify red-ochre Korriban dust haze applied to scene lighting
        assert!(scene.lighting.fog_colour[0] > scene.lighting.fog_colour[2] * 2.5);

        let c0 = scene.lights[0].colour;
        for _ in 0..16 {
            update_dantooine_korriban_env(&mut state, &mut scene, 0.1);
        }
        assert_ne!(c0, scene.lights[0].colour, "Korriban brazier/haze key must animate cleanly");
        for l in &scene.lights {
            assert!(l.plain.max_element() <= MAX_DAN_KOR_EMISSIVE + 1e-5);
            assert_eq!(l.owner, usize::MAX);
        }

        // Also exercise Dantooine golden pastoral plains (`601dan`) & Sith Academy (`702kor`)
        let mut dan_scene = Scene::blank();
        dan_scene.area_module = "601dan".to_string();
        let mut dan_state = apply_dantooine_korriban_env(&mut dan_scene);
        assert!(dan_state.active);
        assert_eq!(dan_state.zone, Some(DantooineKorribanZone::DantooinePlains));
        assert_eq!(dan_state.managed_light_count(), 3);
        assert_eq!(dan_state.emitter_count(), 5);
        update_dantooine_korriban_env(&mut dan_state, &mut dan_scene, 0.15);

        let mut acad_scene = Scene::blank();
        acad_scene.area_module = "702kor".to_string();
        let mut acad_state = apply_dantooine_korriban_env(&mut acad_scene);
        assert!(acad_state.active);
        assert_eq!(acad_state.zone, Some(DantooineKorribanZone::KorribanSithAcademy));
        assert_eq!(acad_state.managed_light_count(), 4);
        assert_eq!(acad_state.emitter_count(), 6);
        update_dantooine_korriban_env(&mut acad_state, &mut acad_scene, 0.15);
    }

    #[test]
    fn toml_fragment_parses_against_real_repo_glbs_and_enforces_pure_ascii_hygiene() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let repo_root = manifest_dir.parent().unwrap().parent().unwrap();
        let toml_path = repo_root
            .join("tools")
            .join("assets")
            .join("dantooine_korriban_overhaul_fragment.toml");
        let toml_src = std::fs::read_to_string(&toml_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", toml_path.display()));

        assert!(
            toml_src.bytes().all(|b| b.is_ascii()),
            "dantooine_korriban_overhaul_fragment.toml must be strictly pure ASCII"
        );
        let rs_src = include_str!("dantooine_korriban_env.rs");
        assert!(
            rs_src.bytes().all(|b| b.is_ascii()),
            "dantooine_korriban_env.rs must be strictly pure ASCII"
        );
        let prod_src = rs_src.split("#[cfg(test)]").next().unwrap_or(rs_src);
        let forbidden_retain = concat!("emitters.", "retain");
        assert!(
            prod_src
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .all(|l| !l.contains(forbidden_retain)),
            "dantooine_korriban_env.rs production code must stay strictly append-only on scene.emitters"
        );

        let pack_dir = repo_root.join("pack");
        for stem in [
            "pr_dan_enclave_colonnade.glb",
            "pr_dan_khoonda_relay.glb",
            "pr_dan_field_shrine.glb",
            "pr_kor_sith_obelisk.glb",
            "pr_kor_tomb_brazier.glb",
            "pr_kor_salvage_rig.glb",
        ] {
            let glb = pack_dir.join("models").join(stem);
            let bytes = std::fs::read(&glb)
                .unwrap_or_else(|e| panic!("missing real GLB {}: {e}", glb.display()));
            assert!(bytes.len() > 64_000, "GLB {} unexpectedly small", glb.display());
            assert_eq!(&bytes[..4], b"glTF", "GLB {} missing binary glTF magic header", glb.display());
        }

        let parsed = crate::env_overhaul::parse_room_replacements_toml(&toml_src, &pack_dir);
        assert_eq!(parsed.len(), 38, "expected all 38 verified Dantooine/Korriban placements");
        assert!(
            parsed
                .iter()
                .all(|e| e.modules.len() == 1 && DANTOOINE_KORRIBAN_MODULES.contains(&e.modules[0].as_str())),
            "every placement must be strictly scoped to 601/605/650dan or 701/702kor"
        );
    }
}
