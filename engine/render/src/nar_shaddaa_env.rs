//! Wave 5 Lane C: Nar Shaddaa (`301nar` / `302nar`) Toxic-Amber Smog & Deep-Indigo Chasm
//! Atmospheric Lighting, Distant Animated Sky-Traffic Light Streams & Append-Only Rising
//! Industrial Steam Plumes.
//!
//! Strictly scoped to modules `301nar` (Refugee Landing Pad) and `302nar` (Refugee Quad),
//! completely excluding `371nar` (swoop track) and disabled under `PR_VANILLA_LIGHTING=1`.
//! - Toxic-amber sodium industrial smog lighting contrasting brooding deep-indigo chasm
//!   shadow-fill across `301nar` and `302nar` (bloom-safe `<= 0.78`).
//! - Distant animated multi-altitude sky-traffic light streams gliding cleanly through the
//!   outer ecumenopolis chasms well outside playable pads.
//! - Rising industrial steam and smog exhaust plumes appended strictly via
//!   `scene.emitters.push` (ZERO `emitters.retain` calls, preserving all prior emitter indices).

use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

use glam::{Mat4, Quat, Vec3, Vec4Swizzles};

use crate::area::{ObjectKind, Placed};
use crate::env_overhaul::make_rgba_loaded_texture;
use crate::particles::{self, Emitter, EmitterDef, ParticleBlend, Render, Update, Values};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::LoadedTexture;
use crate::scene::{Blend, Geometry, Light, Material, Scene, SceneEmitter};

/// Bloom-safe emissive & dynamic-light ceiling enforced across all `301nar`/`302nar` env accents.
pub const MAX_NAR_ENV_EMISSIVE: f32 = 0.78;

/// Target Nar Shaddaa exterior remaster sector (`301nar` or `302nar` only; never `371nar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NarEnvSector {
    /// Refugee Landing Pad (`301nar`): orbital docking pad, Ebon Hawk apron & landing plaza.
    LandingPad301,
    /// Refugee Quad (`302nar`): sunken tenement pit, Serroco/Exchange wall & upper chasm rim.
    RefugeeQuad302,
}

/// Calibrated bloom-safe toxic-amber smog vs. deep-indigo chasm lighting palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NarAtmospherePalette {
    /// Toxic-amber industrial sodium key colour (strictly `<= MAX_NAR_ENV_EMISSIVE`).
    pub toxic_amber_rgb: Vec3,
    /// Deep-indigo abyssal chasm shadow-fill colour (strictly `<= MAX_NAR_ENV_EMISSIVE`).
    pub deep_indigo_rgb: Vec3,
    /// Secondary weathered Hutt holo-teal / salvage accent colour (`<= MAX_NAR_ENV_EMISSIVE`).
    pub accent_rgb: Vec3,
    /// Atmospheric smog fog tint written into `scene.lighting.fog_colour`.
    pub smog_fog_rgb: [f32; 3],
    /// Smog fog start distance (meters).
    pub fog_near: f32,
    /// Smog fog far distance (meters).
    pub fog_far: f32,
}

/// Returns `true` strictly for `301nar` or `302nar` when visual overrides are enabled
/// (strictly `false` for `371nar` and under `PR_VANILLA_LIGHTING=1`).
#[inline]
pub fn is_nar_shaddaa_env_module(module: &str) -> bool {
    !vanilla_lighting_override_disabled() && classify_nar_sector(module).is_some()
}

/// Classifies a module name into [`NarEnvSector`] (`Some` only for `301nar`/`302nar`; `None` for
/// `371nar` and all other modules).
#[inline]
pub fn classify_nar_sector(module: &str) -> Option<NarEnvSector> {
    let low = module.trim().to_ascii_lowercase();
    match low.as_str() {
        "301nar" => Some(NarEnvSector::LandingPad301),
        "302nar" => Some(NarEnvSector::RefugeeQuad302),
        _ => None,
    }
}

/// Returns the calibrated 3951 BBY toxic-amber smog vs. deep-indigo chasm palette for `sector`.
pub fn sector_atmosphere_palette(sector: NarEnvSector) -> NarAtmospherePalette {
    match sector {
        NarEnvSector::LandingPad301 => NarAtmospherePalette {
            toxic_amber_rgb: Vec3::new(0.74, 0.48, 0.16),
            deep_indigo_rgb: Vec3::new(0.16, 0.20, 0.42),
            accent_rgb: Vec3::new(0.18, 0.56, 0.64),
            smog_fog_rgb: [0.16, 0.13, 0.16],
            fog_near: 54.0,
            fog_far: 340.0,
        },
        NarEnvSector::RefugeeQuad302 => NarAtmospherePalette {
            toxic_amber_rgb: Vec3::new(0.72, 0.42, 0.14),
            deep_indigo_rgb: Vec3::new(0.14, 0.17, 0.38),
            accent_rgb: Vec3::new(0.68, 0.34, 0.12),
            smog_fog_rgb: [0.17, 0.13, 0.15],
            fog_near: 42.0,
            fog_far: 265.0,
        },
    }
}

#[derive(Clone, Debug)]
struct ManagedNarLight {
    light_index: usize,
    base_rgb: Vec3,
    base_radius: f32,
    base_mult: f32,
    flicker_hz: f32,
    phase: f32,
    flicker_depth: f32,
}

#[derive(Clone, Debug)]
struct SkyTrafficStream {
    instance: usize,
    center: Vec3,
    radius_x: f32,
    radius_y: f32,
    z_base: f32,
    z_bob: f32,
    angular_speed: f32,
    phase: f32,
}

/// Live runtime state handle returned by [`apply_nar_shaddaa_env`] and ticked every frame
/// by [`update_nar_shaddaa_env`].
#[derive(Clone, Debug, Default)]
pub struct NarShaddaaEnvState {
    pub active: bool,
    pub sector: Option<NarEnvSector>,
    lights: Vec<ManagedNarLight>,
    traffic_streams: Vec<SkyTrafficStream>,
    emitter_indices: Vec<usize>,
    clock_s: f32,
}

impl NarShaddaaEnvState {
    /// Number of managed toxic-amber / deep-indigo atmospheric lights injected.
    pub fn managed_light_count(&self) -> usize {
        self.lights.len()
    }

    /// Number of distant animated sky-traffic light streams orbiting the outer chasm.
    pub fn traffic_stream_count(&self) -> usize {
        self.traffic_streams.len()
    }

    /// Number of append-only rising industrial steam vent emitters attached to `scene.emitters`.
    pub fn steam_emitter_count(&self) -> usize {
        self.emitter_indices.len()
    }

    /// Indices of our appended `SceneEmitter`s (strictly append-only).
    pub fn emitter_indices(&self) -> &[usize] {
        &self.emitter_indices
    }
}

/// Builds a soft wispy radial steam/smog puff sprite texture in RAM (zero disk I/O, bloom-safe).
fn build_steam_puff_texture(name: &str, rgb: [u8; 3]) -> Rc<LoadedTexture> {
    const SZ: usize = 32;
    let mut rgba = vec![0u8; SZ * SZ * 4];
    for y in 0..SZ {
        for x in 0..SZ {
            let u = (x as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / SZ as f32 * 2.0 - 1.0;
            let r = (u * u + v * v).sqrt();
            let puff = (1.0 - r.clamp(0.0, 1.0)).powf(1.8);
            let swirl = 0.85 + 0.15 * ((u * 3.1 + v * 2.4).sin() * (v * 2.7 - u * 1.9).cos());
            let alpha = (puff * swirl * 0.62).clamp(0.0, 0.66);
            let off = (y * SZ + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, SZ as u32, SZ as u32, rgba))
}

/// Builds an elongated tapered horizontal light-stream streak texture (headlight/taillight trail).
fn build_traffic_streak_texture(name: &str, rgb: [u8; 3]) -> Rc<LoadedTexture> {
    const W: usize = 64;
    const H: usize = 16;
    let mut rgba = vec![0u8; W * H * 4];
    for y in 0..H {
        let v = (y as f32 + 0.5) / H as f32 * 2.0 - 1.0;
        let core_y = (1.0 - v.abs().clamp(0.0, 1.0)).powf(2.0);
        for x in 0..W {
            let u = (x as f32 + 0.5) / W as f32;
            // Bright leading head near u = 0.86 tapering cleanly into a wispy comet tail toward u = 0.0
            let head = if u <= 0.86 {
                (u / 0.86).powf(2.2)
            } else {
                (1.0 - (u - 0.86) / 0.14).clamp(0.0, 1.0)
            };
            let alpha = (head * core_y * 0.72).clamp(0.0, 0.76);
            let off = (y * W + x) * 4;
            rgba[off] = rgb[0];
            rgba[off + 1] = rgb[1];
            rgba[off + 2] = rgb[2];
            rgba[off + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, W as u32, H as u32, rgba))
}

/// Builds a double-sided crossed ribbon quad along local `+Y` (length `len`, width/height `w`)
/// so distant chasm sky-traffic light streaks remain readable from both low and high vantage angles.
fn build_traffic_ribbon_geometry(len: f32, half_w: f32) -> Geometry {
    let hl = len * 0.5;
    let hw = half_w;
    Geometry {
        positions: vec![
            // Horizontal ribbon in XY
            [-hw, -hl, 0.0],
            [hw, -hl, 0.0],
            [hw, hl, 0.0],
            [-hw, hl, 0.0],
            // Vertical crossed ribbon in YZ
            [0.0, -hl, -hw],
            [0.0, -hl, hw],
            [0.0, hl, hw],
            [0.0, hl, -hw],
        ],
        normals: vec![
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ],
        uv0: vec![
            [0.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.0],
            [0.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.0],
        ],
        uv1: vec![[0.0, 0.0]; 8],
        indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
    }
}

fn push_nar_env_light(
    scene: &mut Scene,
    out: &mut Vec<ManagedNarLight>,
    position: Vec3,
    rgb: Vec3,
    radius: f32,
    multiplier: f32,
    flicker_hz: f32,
    phase: f32,
    flicker_depth: f32,
) {
    let clamped_rgb = rgb.clamp(Vec3::ZERO, Vec3::splat(MAX_NAR_ENV_EMISSIVE));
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
    out.push(ManagedNarLight {
        light_index: idx,
        base_rgb: clamped_rgb,
        base_radius: radius,
        base_mult: multiplier,
        flicker_hz,
        phase,
        flicker_depth,
    });
}

/// Appends one rising industrial steam / smog exhaust vent `SceneEmitter` (STRICTLY APPEND-ONLY!).
fn append_steam_plume_emitter(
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
        render_order: 2,
        branch_count: 0,
        smoothing: false,
        frame_blending: false,
    };
    let mut vals = Values::default();
    vals.set(particles::key::BIRTHRATE, &[birthrate]);
    vals.set(particles::key::LIFE_EXP, &[5.2]);
    vals.set(particles::key::VELOCITY, &[1.35]);
    vals.set(particles::key::RANDVEL, &[0.38]);
    // Negative gravity produces buoyant rising industrial steam plumes
    vals.set(particles::key::GRAV, &[-0.24]);
    vals.set(particles::key::DRAG, &[0.42]);
    vals.set(particles::key::SPREAD, &[0.42]);
    vals.set(particles::key::XSIZE, &[span_xy.0]);
    vals.set(particles::key::YSIZE, &[span_xy.1]);
    vals.set(particles::key::SIZE_START, &[0.55]);
    vals.set(particles::key::SIZE_MID, &[1.85]);
    vals.set(particles::key::SIZE_END, &[3.20]);
    vals.set(particles::key::ALPHA_START, &[0.0]);
    vals.set(particles::key::ALPHA_MID, &[0.26]);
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

fn stream_pose(s: &SkyTrafficStream, time: f32) -> (Vec3, f32) {
    let theta = s.phase + s.angular_speed * time.max(0.0);
    let x = s.center.x + s.radius_x * theta.cos();
    let y = s.center.y + s.radius_y * theta.sin();
    let z = s.z_base + (theta * 2.0 + s.phase).sin() * s.z_bob;
    let vx = -s.radius_x * theta.sin() * s.angular_speed;
    let vy = s.radius_y * theta.cos() * s.angular_speed;
    let yaw = vy.atan2(vx) - FRAC_PI_2;
    (Vec3::new(x, y, z), yaw)
}

/// Initializes Nar Shaddaa (`301nar` / `302nar`) Wave 5 atmospheric lighting, distant chasm
/// sky-traffic light streams, and append-only rising industrial steam plumes.
///
/// Strictly returns an inactive no-op state for `371nar`, all non-target modules, or whenever
/// `PR_VANILLA_LIGHTING=1` is set.
pub fn apply_nar_shaddaa_env(scene: &mut Scene) -> NarShaddaaEnvState {
    if vanilla_lighting_override_disabled() {
        return NarShaddaaEnvState::default();
    }
    let Some(sector) = classify_nar_sector(&scene.area_module) else {
        return NarShaddaaEnvState::default();
    };

    let pal = sector_atmosphere_palette(sector);
    let mut state = NarShaddaaEnvState {
        active: true,
        sector: Some(sector),
        lights: Vec::new(),
        traffic_streams: Vec::new(),
        emitter_indices: Vec::new(),
        clock_s: 0.0,
    };

    // 1. Calibrate toxic-amber smog & deep-indigo chasm atmospheric fog tint
    scene.lighting.fog_on = true;
    scene.lighting.fog_near = pal.fog_near;
    scene.lighting.fog_far = pal.fog_far;
    scene.lighting.fog_colour = pal.smog_fog_rgb;

    // 2. Inject calibrated toxic-amber industrial floodlights vs. deep-indigo chasm shadow fills
    let light_specs: &[(Vec3, Vec3, f32, f32, f32, f32, f32)] = match sector {
        NarEnvSector::LandingPad301 => &[
            // Ebon Hawk Landing Pad rim gantries (toxic-amber sodium floodlights)
            (Vec3::new(-133.86, 51.40, 14.20), pal.toxic_amber_rgb, 26.0, 0.92, 0.24, 0.0, 0.08),
            (Vec3::new(-131.37, 1.50, 14.20), pal.toxic_amber_rgb, 26.0, 0.92, 0.28, 1.2, 0.08),
            (Vec3::new(-157.50, 25.20, 14.20), pal.toxic_amber_rgb, 24.0, 0.88, 0.22, 2.4, 0.08),
            // Deep-indigo abyssal chasm up-fill framing Ebon Hawk pad & causeway
            (Vec3::new(-149.20, 44.30, 8.20), pal.deep_indigo_rgb, 28.0, 0.84, 0.12, 0.6, 0.05),
            (Vec3::new(-115.20, 5.20, 8.20), pal.deep_indigo_rgb, 28.0, 0.84, 0.14, 1.8, 0.05),
            // Weathered Hutt holo-pylon cool teal rim accent on NE apron & causeway overlook
            (Vec3::new(-117.97, 45.87, 13.40), pal.accent_rgb, 18.0, 0.78, 0.46, 0.9, 0.12),
            (Vec3::new(-70.08, 53.88, 13.40), pal.accent_rgb, 18.0, 0.78, 0.52, 2.1, 0.12),
        ],
        NarEnvSector::RefugeeQuad302 => &[
            // Sunken Refugee Pit sodium smog canopy warmth (over non-walkable rooftops)
            (Vec3::new(-36.0, 134.0, 15.10), pal.toxic_amber_rgb, 24.0, 0.90, 0.68, 0.3, 0.16),
            (Vec3::new(-40.0, 98.0, 15.10), pal.toxic_amber_rgb, 24.0, 0.88, 0.74, 1.5, 0.18),
            (Vec3::new(36.0, 94.0, 14.10), pal.accent_rgb, 22.0, 0.84, 0.82, 2.7, 0.18),
            // Brooding deep-indigo chasm shadow fills along the dividing parapet & outer rims
            (Vec3::new(12.0, 112.0, 19.20), pal.deep_indigo_rgb, 28.0, 0.86, 0.14, 0.8, 0.06),
            (Vec3::new(12.0, 144.0, 19.20), pal.deep_indigo_rgb, 26.0, 0.84, 0.16, 2.0, 0.06),
            (Vec3::new(-89.2, 132.0, 21.00), pal.toxic_amber_rgb, 24.0, 0.86, 0.32, 1.1, 0.10),
            (Vec3::new(66.8, 114.0, 21.00), pal.deep_indigo_rgb, 26.0, 0.82, 0.18, 2.9, 0.06),
        ],
    };
    for &(pos, rgb, radius, mult, hz, phase, depth) in light_specs {
        push_nar_env_light(scene, &mut state.lights, pos, rgb, radius, mult, hz, phase, depth);
    }

    // 3. Spawn distant animated chasm sky-traffic light streams (well outside all playable pads)
    let head_tex = build_traffic_streak_texture("__pr_nar_env_head_streak", [188, 148, 72]);
    let tail_tex = build_traffic_streak_texture("__pr_nar_env_tail_streak", [184, 48, 38]);
    let ribbon_geom = build_traffic_ribbon_geometry(14.5, 0.55);

    let orbit_center = match sector {
        NarEnvSector::LandingPad301 => Vec3::new(-52.0, 14.0, 9.67),
        NarEnvSector::RefugeeQuad302 => Vec3::new(-12.0, 112.0, 12.0),
    };
    // 10 multi-altitude outer chasm lanes (radius 118..172m, Z below/above decks for clean parallax)
    let lane_specs: &[(f32, f32, f32, f32, f32, bool)] = &[
        (124.0, 114.0, -16.0, 1.6, 0.14, true),
        (132.0, 122.0, -12.0, 1.4, -0.16, false),
        (140.0, 134.0, 26.0, 2.2, 0.13, true),
        (148.0, 138.0, 32.0, 2.0, -0.12, false),
        (156.0, 148.0, 40.0, 2.5, 0.11, true),
        (164.0, 152.0, 48.0, 2.8, -0.10, false),
        (128.0, 120.0, -22.0, 1.8, 0.15, false),
        (144.0, 136.0, 36.0, 2.1, 0.12, true),
        (158.0, 146.0, 44.0, 2.4, -0.11, true),
        (170.0, 160.0, 54.0, 3.0, 0.09, false),
    ];

    for (idx, &(rx, ry, z_off, z_bob, ang_spd, is_head)) in lane_specs.iter().enumerate() {
        let phase = (idx as f32 / lane_specs.len() as f32) * TAU;
        let stream = SkyTrafficStream {
            instance: 0,
            center: orbit_center,
            radius_x: rx,
            radius_y: ry,
            z_base: orbit_center.z + z_off,
            z_bob,
            angular_speed: ang_spd,
            phase,
        };
        let (init_pos, init_yaw) = stream_pose(&stream, 0.0);
        let (tex, tint) = if is_head {
            (head_tex.clone(), Vec3::new(0.74, 0.56, 0.24))
        } else {
            (tail_tex.clone(), Vec3::new(0.72, 0.18, 0.14))
        };
        let mut mat = Material::default();
        mat.diffuse_texture = Some(tex);
        mat.blending = Blend::Additive;
        mat.alpha = 0.68;
        mat.self_illum = tint;
        mat.two_sided = true;
        mat.receive_sun_shadow = false;

        let name = format!("__pr_nar_env_traffic_{idx:02}");
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: name.clone(),
            position: init_pos.to_array(),
            facing: init_yaw,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: name.clone(),
        };
        let inst_idx = scene.add_synthetic_item(
            &name,
            placed,
            ribbon_geom.clone(),
            mat,
            false,
            true,
            false,
        );
        state.traffic_streams.push(SkyTrafficStream {
            instance: inst_idx,
            ..stream
        });
    }

    // 4. Append rising industrial steam & smog exhaust plumes (STRICTLY APPEND-ONLY!)
    let steam_warm_tex = build_steam_puff_texture("__pr_nar_env_steam_warm", [168, 146, 118]);
    let steam_smog_tex = build_steam_puff_texture("__pr_nar_env_steam_smog", [122, 128, 148]);

    let vent_specs: &[(&str, Vec3, (f32, f32), f32, bool)] = match sector {
        NarEnvSector::LandingPad301 => &[
            ("__pr_nar_env_vent_pad_n", Vec3::new(-133.86, 51.80, 9.80), (1.8, 1.2), 6.5, true),
            ("__pr_nar_env_vent_pad_s", Vec3::new(-131.37, 1.10, 9.80), (1.8, 1.2), 6.5, true),
            ("__pr_nar_env_vent_pad_w", Vec3::new(-157.80, 25.20, 9.80), (1.6, 1.6), 7.0, false),
            ("__pr_nar_env_vent_crane_nw", Vec3::new(-149.20, 44.60, 10.20), (1.4, 1.4), 5.5, false),
            ("__pr_nar_env_vent_crane_sw", Vec3::new(-147.30, 6.80, 10.20), (1.4, 1.4), 5.5, true),
            ("__pr_nar_env_vent_causeway", Vec3::new(-70.08, 54.20, 10.00), (1.6, 1.4), 6.0, false),
        ],
        NarEnvSector::RefugeeQuad302 => &[
            ("__pr_nar_env_vent_quad_w", Vec3::new(-89.20, 132.00, 16.20), (1.8, 1.4), 7.0, true),
            ("__pr_nar_env_vent_quad_e", Vec3::new(66.80, 114.00, 16.20), (1.8, 1.4), 7.0, false),
            ("__pr_nar_env_vent_quad_n", Vec3::new(10.00, 187.50, 16.20), (1.8, 1.2), 6.5, true),
            ("__pr_nar_env_vent_pit_nw", Vec3::new(-36.00, 134.00, 12.20), (1.5, 1.5), 5.8, true),
            ("__pr_nar_env_vent_divider", Vec3::new(12.00, 112.00, 15.20), (1.4, 1.6), 6.2, false),
            ("__pr_nar_env_vent_serroco", Vec3::new(36.00, 94.00, 11.20), (1.5, 1.5), 5.8, true),
        ],
    };

    for &(vname, vpos, span, rate, warm) in vent_specs {
        let (c0, c1, tex) = if warm {
            ([0.64, 0.50, 0.32], [0.34, 0.28, 0.30], steam_warm_tex.clone())
        } else {
            ([0.46, 0.48, 0.58], [0.22, 0.24, 0.36], steam_smog_tex.clone())
        };
        let idx = append_steam_plume_emitter(scene, vname, vpos, span, rate, c0, c1, tex);
        state.emitter_indices.push(idx);
    }

    state
}

/// Steps Nar Shaddaa (`301nar` / `302nar`) animated chasm sky-traffic light streams and
/// subtle toxic-amber industrial lighting modulation every frame (zero heap allocations).
/// Strictly a no-op when inactive or outside `301nar`/`302nar`.
pub fn update_nar_shaddaa_env(state: &mut NarShaddaaEnvState, scene: &mut Scene, dt: f32) {
    if !state.active || !is_nar_shaddaa_env_module(&scene.area_module) {
        return;
    }
    let dt = dt.clamp(0.0, 0.25);
    state.clock_s += dt;
    let t = state.clock_s;

    let focus_pos = scene
        .shadow_focus
        .and_then(|i| scene.instances.get(i))
        .map(|inst| inst.base.w_axis.xyz())
        .or(scene.camera_at)
        .unwrap_or(Vec3::ZERO);

    // 1. Advance distant chasm sky-traffic light streams smoothly along tangent headings
    for stream in &state.traffic_streams {
        let Some(inst) = scene.instances.get_mut(stream.instance) else {
            continue;
        };
        let (pos, yaw) = stream_pose(stream, t);
        inst.placed.position = pos.to_array();
        inst.placed.facing = yaw;
        inst.base = Mat4::from_rotation_translation(Quat::from_rotation_z(yaw), pos);
        if !inst.world.is_empty() {
            inst.world[0] = inst.base;
        }
    }

    // 2. Subtle organic industrial sodium-lamp pulse / voltage sag (bloom-safe <= MAX_NAR_ENV_EMISSIVE)
    for ml in &state.lights {
        let Some(light) = scene.lights.get_mut(ml.light_index) else {
            continue;
        };
        let wave = (t * ml.flicker_hz * TAU + ml.phase).sin() * 0.65
            + (t * (ml.flicker_hz * 2.19) * TAU + ml.phase * 1.4).sin() * 0.35;
        let mod_scale = (1.0 - ml.flicker_depth * 0.5) + wave * (ml.flicker_depth * 0.5);
        // Gentle proximity lift within 36m so nearby gantries/canopies feel rich without clipping
        let dist = (light.position - focus_pos).length();
        let prox = 1.0 + (1.0 - (dist / 36.0).clamp(0.0, 1.0)) * 0.06;
        let rgb = (ml.base_rgb * (mod_scale * prox).clamp(0.55, 1.04))
            .clamp(Vec3::ZERO, Vec3::splat(MAX_NAR_ENV_EMISSIVE));
        light.colour = rgb * ml.base_mult;
        light.plain = rgb;
        light.radius = ml.base_radius;
        light.lights_objects = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf()
    }

    #[test]
    fn nar_env_strictly_scoped_to_301nar_and_302nar_excluding_371nar() {
        assert_eq!(classify_nar_sector("301nar"), Some(NarEnvSector::LandingPad301));
        assert_eq!(classify_nar_sector("301NAR"), Some(NarEnvSector::LandingPad301));
        assert_eq!(classify_nar_sector("302nar"), Some(NarEnvSector::RefugeeQuad302));
        assert_eq!(classify_nar_sector(" 302NAR "), Some(NarEnvSector::RefugeeQuad302));
        // Strictly exclude 371nar swoop track and all other modules!
        assert_eq!(classify_nar_sector("371nar"), None);
        assert_eq!(classify_nar_sector("371NAR"), None);
        assert_eq!(classify_nar_sector("303nar"), None);
        assert_eq!(classify_nar_sector("262tel"), None);
        assert_eq!(classify_nar_sector("231tel"), None);
        assert!(!is_nar_shaddaa_env_module("371nar"));
        assert!(!is_nar_shaddaa_env_module("262tel"));
        if !vanilla_lighting_override_disabled() {
            assert!(is_nar_shaddaa_env_module("301nar"));
            assert!(is_nar_shaddaa_env_module("302nar"));
        }
    }

    #[test]
    fn nar_env_palettes_are_bloom_safe_and_toxic_amber_vs_indigo() {
        for sector in [NarEnvSector::LandingPad301, NarEnvSector::RefugeeQuad302] {
            let p = sector_atmosphere_palette(sector);
            // Toxic amber has warm R > G > B and stays strictly <= MAX_NAR_ENV_EMISSIVE
            assert!(p.toxic_amber_rgb.x > p.toxic_amber_rgb.y);
            assert!(p.toxic_amber_rgb.y > p.toxic_amber_rgb.z);
            assert!(p.toxic_amber_rgb.max_element() <= MAX_NAR_ENV_EMISSIVE);
            // Deep indigo chasm fill is cool B > G >= R and strictly <= MAX_NAR_ENV_EMISSIVE
            assert!(p.deep_indigo_rgb.z > p.deep_indigo_rgb.y);
            assert!(p.deep_indigo_rgb.max_element() <= MAX_NAR_ENV_EMISSIVE);
            assert!(p.accent_rgb.max_element() <= MAX_NAR_ENV_EMISSIVE);
            assert!(p.fog_near > 15.0 && p.fog_far > p.fog_near + 100.0);
        }
    }

    #[test]
    fn apply_and_update_301nar_and_302nar_animates_sky_traffic_and_appends_steam_emitters() {
        if vanilla_lighting_override_disabled() {
            return;
        }
        // 371nar must stay a complete no-op!
        let mut s371 = Scene::blank();
        s371.area_module = "371nar".to_string();
        let st371 = apply_nar_shaddaa_env(&mut s371);
        assert!(!st371.active);
        assert_eq!(st371.managed_light_count(), 0);
        assert_eq!(st371.traffic_stream_count(), 0);
        assert_eq!(st371.steam_emitter_count(), 0);
        assert!(s371.emitters.is_empty());

        for module in ["301nar", "302nar"] {
            let mut scene = Scene::blank();
            scene.area_module = module.to_string();
            // Seed 2 pre-existing emitters to prove strictly append-only preservation!
            let sentinel_tex = build_steam_puff_texture("__sentinel", [100, 100, 100]);
            let pre0 = append_steam_plume_emitter(
                &mut scene,
                "__pre_existing_0",
                Vec3::ZERO,
                (1.0, 1.0),
                1.0,
                [0.4, 0.4, 0.4],
                [0.2, 0.2, 0.2],
                sentinel_tex.clone(),
            );
            let pre1 = append_steam_plume_emitter(
                &mut scene,
                "__pre_existing_1",
                Vec3::X,
                (1.0, 1.0),
                1.0,
                [0.4, 0.4, 0.4],
                [0.2, 0.2, 0.2],
                sentinel_tex,
            );
            assert_eq!((pre0, pre1), (0, 1));

            let mut state = apply_nar_shaddaa_env(&mut scene);
            assert!(state.active, "{module} should activate");
            assert_eq!(state.managed_light_count(), 7);
            assert_eq!(state.traffic_stream_count(), 10);
            assert_eq!(state.steam_emitter_count(), 6);
            assert_eq!(scene.emitters.len(), 2 + 6);
            // Strictly append-only: our indices start at 2 and prior emitters 0..2 are intact!
            assert_eq!(state.emitter_indices(), &[2, 3, 4, 5, 6, 7]);
            assert_eq!(scene.emitters[0].emitter.def.texture, "__pre_existing_0");
            assert_eq!(scene.emitters[1].emitter.def.texture, "__pre_existing_1");

            // Check bloom-safe bounds on all injected lights
            for l in &scene.lights {
                assert!(
                    l.plain.max_element() <= MAX_NAR_ENV_EMISSIVE + 1e-4,
                    "{module} light exceeded bloom ceiling: {:?}",
                    l.plain
                );
            }

            let first_stream_inst = state.traffic_streams[0].instance;
            let p0 = Vec3::from(scene.instances[first_stream_inst].placed.position);
            update_nar_shaddaa_env(&mut state, &mut scene, 0.10);
            update_nar_shaddaa_env(&mut state, &mut scene, 0.20);
            update_nar_shaddaa_env(&mut state, &mut scene, 0.20);
            let p1 = Vec3::from(scene.instances[first_stream_inst].placed.position);
            assert!(
                (p1 - p0).length() > 2.0,
                "{module} sky-traffic stream failed to advance smoothly: p0={p0:?} p1={p1:?}"
            );
            // Still strictly append-only after updates!
            assert_eq!(scene.emitters.len(), 8);
        }
    }

    #[test]
    fn source_file_is_pure_ascii_no_bom_and_zero_emitters_retain() {
        let src_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("nar_shaddaa_env.rs");
        let bytes = std::fs::read(&src_path).expect("read nar_shaddaa_env.rs");
        assert!(!bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "UTF-8 BOM forbidden");
        assert!(
            bytes.iter().all(|&b| b < 0x80),
            "nar_shaddaa_env.rs must remain 100% pure 7-bit ASCII"
        );
        let text = String::from_utf8(bytes).expect("utf8");
        let code_only = text.split("#[cfg(test)]").next().unwrap_or(&text);
        for line in code_only.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            assert!(
                !trimmed.contains("emitters.retain")
                    && !trimmed.contains("emitters.remove")
                    && !trimmed.contains("emitters.clear"),
                "strictly append-only scene.emitters required, found: {trimmed}"
            );
        }
    }

    #[test]
    fn nar_shaddaa_overhaul_fragment_toml_roundtrip_and_clearance_audit() {
        let root = repo_root();
        let frag_path = root.join("tools").join("assets").join("nar_shaddaa_overhaul_fragment.toml");
        let raw_bytes = std::fs::read(&frag_path).expect("read nar_shaddaa_overhaul_fragment.toml");
        assert!(!raw_bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "TOML fragment must not have BOM");
        assert!(raw_bytes.iter().all(|&b| b < 0x80), "TOML fragment must be 100% pure ASCII");

        let pack = root.join("pack");
        let toml_text = String::from_utf8(raw_bytes).expect("utf8");
        let entries = crate::env_overhaul::parse_room_replacements_toml(&toml_text, &pack);
        assert_eq!(entries.len(), 33, "expected 33 verified 301nar/302nar room_replacements");

        // Verify all 6 hero GLBs & 6 standalone seamless 1024px PBR textures exist in worktree pack/
        for glb in [
            "pr_nar_sky_megatower.glb",
            "pr_nar_cargo_gantry.glb",
            "pr_nar_dock_crane.glb",
            "pr_nar_hutt_holopylon.glb",
            "pr_nar_refugee_barricade.glb",
            "pr_nar_refugee_canopy.glb",
        ] {
            assert!(
                pack.join("models").join(glb).is_file(),
                "missing hero GLB pack/models/{glb}"
            );
        }
        for tex in [
            "pr_nar_ecumenopolis_albedo.png",
            "pr_nar_ecumenopolis_normal.png",
            "pr_nar_smog_gantry_albedo.png",
            "pr_nar_smog_gantry_normal.png",
            "pr_nar_hutt_aurebesh_atlas.png",
            "pr_nar_refugee_tarp_albedo.png",
        ] {
            assert!(
                pack.join("textures").join(tex).is_file(),
                "missing standalone PBR texture pack/textures/{tex}"
            );
        }

        // Verify every placement targets ONLY 301nar or 302nar, clears Ebon Hawk & GAP-5!
        let room_origin = |room: &str| -> Vec3 {
            match room {
                "301nara" => Vec3::new(-191.5420, 28.2171, 0.0),
                "301nard" => Vec3::new(20.4716, -107.5230, 0.0),
                "301nark" => Vec3::new(-55.5204, 156.0870, 0.0),
                "302nars" => Vec3::new(-27.5000, 117.5000, 0.0),
                "302narr" => Vec3::new(66.7900, 116.1600, 0.0),
                "302nart" => Vec3::new(-63.0000, 128.0000, 0.0),
                "302narab" => Vec3::new(8.0000, 163.0000, 0.0),
                other => panic!("unexpected room {other}"),
            }
        };

        for e in &entries {
            assert_eq!(e.modules.len(), 1);
            let m = e.modules[0].as_str();
            assert!(m == "301nar" || m == "302nar", "unexpected module {m}");
            let room = e.room.as_deref().expect("room_replacement must declare room");
            let world = room_origin(room) + Vec3::from(e.offset);
            if m == "301nar" {
                let d_ebon = (world.x - (-133.35)).hypot(world.y - 26.35);
                assert!(
                    d_ebon >= 19.0,
                    "301nar {} too close to Ebon Hawk: {d_ebon:.2}m",
                    e.resref
                );
                assert!(
                    !crate::nar_shaddaa::is_reserved_301nar_floor_zone(world.x, world.y),
                    "301nar {} intruded into GAP-5 reserved zone at {world:?}",
                    e.resref
                );
            }
        }
    }
}
