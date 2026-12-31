//! Telos IV Surface (`231tel` / `233tel`) Colossal Atmospheric Restoration Shields &
//! Bespoke Radiant Coastal Sky Runtime Controller.
//!
//! Works strictly alongside declarative `[[room_replacements]]` (`tools/assets/telos_surface_shields_231tel.toml`,
//! mounting `pr_tel_surf_shield_pylon.glb`, `pr_tel_surf_shield_ray.glb`, and
//! `pr_tel_surf_shield_curtain.glb`) without touching `redeemed_pbr.wgsl`, `gpu.rs`,
//! `env_overhaul.rs`, or any `201tel..209tel` Citadel Station sky/asset:
//!
//! 1. **Bespoke 4K Radiant Telos Surface Sky Swap:** Replaces `__pr_sky_dome`'s texture on
//!    `231tel`/`233tel` with `pack/textures/pr_tel_surf_sky.png` (blazing golden coastal sun at
//!    azimuth 52° ENE, elev 26.0°, rich sapphire-cerulean zenith, sunlit cumulus clouds, and
//!    faint orbital Citadel Station arc high across the NW-N sky), keeping strict bloom safety
//!    (`<= 208/255`).
//! 2. **High-Altitude Volumetric Atmospheric Shield Canopy Beams:** Injects animated additive
//!    (`Blend::Additive`, GPU-scrolled via `linear_uv_scroll`) upper-atmosphere harmonic shield
//!    columns and sweeping pylon-to-pylon stratospheric link arcs rising to `Z = 560+ m` so the
//!    Restoration Shield Dome frames the entire valley dramatically from every vista.
//! 3. **Radiant Golden Coastal Sun Shafts:** Injects delicate oblique volumetric sunlight beams
//!    aligned 1:1 with `planetary_lighting::TELOS_231_SUN_DIRECTION` descending across the coastal
//!    bay and bluffs ("a beautiful day on Telos... a beautiful day to DIE").
//! 4. **Rhythmic Cliff-Edge Pylon Bounce Beacons:** Drives localized pulsing cyan-emerald
//!    harmonic bounce lights beside the closest western cliff pylons (`West_03`, `West_04`) to
//!    anchor the towering PBR megastructures cleanly into `231tel`'s blasted cliff walls.
//!
//! 100% disabled under `PR_VANILLA_LIGHTING=1`.

use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use glam::Vec3;

use crate::area::{Area, ObjectKind, Placed};
use crate::env_overhaul::{
    compute_playable_bounds, decode_png_rgba, make_rgba_loaded_texture,
};
use crate::planetary_lighting::{
    TELOS_231_SUN_DIRECTION, vanilla_lighting_override_disabled,
};
use crate::resources::{LoadedTexture, Resources};
use crate::scene::{Blend, Geometry, Light, Material, Scene};

/// World-space anchor for one colossal `231tel` perimeter Restoration Shield pylon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PylonAnchor {
    pub id: &'static str,
    pub world_pos: [f32; 3],
    pub yaw_deg: f32,
    /// Height above `world_pos[2]` where the pylon crown emitter aperture sits (112 m pylon -> 85 m).
    pub crown_height: f32,
}

/// All 12 monumental Restoration Shield pylons ringing `231tel`, synchronized 1:1 with
/// `tools/assets/telos_surface_shields_231tel.toml` and `@scout`'s verified perimeter polyline.
/// Every pylon keeps its full `11.2 m` base radius strictly outside all walkable `231tel` areas.
pub const TELOS_231_PERIMETER_PYLONS: &[PylonAnchor] = &[
    // 4 West Cliff Perimeter Pylons (world X = 200.5 -> >= 3.3 m clear of walkable X >= 215.0)
    PylonAnchor { id: "west_01", world_pos: [200.5, 47.1, 118.0], yaw_deg: 90.0, crown_height: 85.0 },
    PylonAnchor { id: "west_02", world_pos: [200.5, 136.2, 118.0], yaw_deg: 90.0, crown_height: 85.0 },
    PylonAnchor { id: "west_03", world_pos: [200.5, 225.9, 107.5], yaw_deg: 90.0, crown_height: 85.0 },
    PylonAnchor { id: "west_04", world_pos: [200.5, 312.3, 107.5], yaw_deg: 78.0, crown_height: 85.0 },
    // 6 Offshore Northern Bay Arc Pylons (ocean Z = 93.53, plinth seated at Z = 91.0)
    PylonAnchor { id: "north_01", world_pos: [231.0, 401.1, 91.0], yaw_deg: 62.0, crown_height: 85.0 },
    PylonAnchor { id: "north_02", world_pos: [254.1, 478.0, 91.0], yaw_deg: 48.0, crown_height: 85.0 },
    PylonAnchor { id: "north_03", world_pos: [290.0, 558.0, 91.0], yaw_deg: 32.0, crown_height: 85.0 },
    PylonAnchor { id: "north_04", world_pos: [340.0, 642.0, 91.0], yaw_deg: 16.0, crown_height: 85.0 },
    PylonAnchor { id: "north_05", world_pos: [406.0, 718.0, 91.0], yaw_deg: -4.0, crown_height: 85.0 },
    PylonAnchor { id: "north_06", world_pos: [494.0, 735.0, 91.0], yaw_deg: -26.0, crown_height: 85.0 },
    // 2 Distant Eastern Framing Pylons behind blasted east cliffs (X >= 560 -> >> 66 m clear of walkable X <= 493.3, ocean seabed Z = 91.0)
    PylonAnchor { id: "east_01", world_pos: [565.0, 645.0, 91.0], yaw_deg: -58.0, crown_height: 85.0 },
    PylonAnchor { id: "east_02", world_pos: [560.0, 445.0, 91.0], yaw_deg: -88.0, crown_height: 85.0 },
];

/// Localized pulsing cyan-emerald atmospheric bounce light attached to a cliff-edge pylon.
#[derive(Clone, Debug)]
pub struct ShieldBeaconPulse {
    pub light_idx: usize,
    pub base_colour: Vec3,
    pub base_radius: f32,
    pub pulse_hz: f32,
    pub phase_rad: f32,
    pub depth: f32,
}

/// Live runtime state returned by [`apply_telos_surface_sky_and_shields`] and stepped each frame
/// by [`update_restoration_shields`].
#[derive(Clone, Debug, Default)]
pub struct RestorationShieldState {
    pub module: String,
    pub sky_swapped: bool,
    pub canopy_beams_added: usize,
    pub sun_shafts_added: usize,
    pub beacons: Vec<ShieldBeaconPulse>,
}

/// Returns `true` strictly for Telos IV Surface Restoration Zone exterior modules (`231tel`, `233tel`).
/// Strictly excludes subterranean `232tel`, Citadel Station (`201tel`..`225tel`), Polar Plateau (`261tel`),
/// and R4 swoop track (`211tel`).
pub fn is_telos_surface_exterior_module(module: &str) -> bool {
    matches!(module.trim().to_ascii_lowercase().as_str(), "231tel" | "233tel")
}

/// Loads `pack/textures/pr_tel_surf_sky.png` with seamless sub-horizon fog harmonization and strict
/// `<= 208/255` bloom-safe cap matching `env_overhaul.rs::load_planetary_sky_texture`.
pub fn load_telos_surface_sky_texture(
    res: &mut Resources,
    fog_colour: [f32; 3],
) -> Option<Rc<LoadedTexture>> {
    let pack_dir = crate::discover_pack_dir()?;
    let tex_path = pack_dir.join("textures").join("pr_tel_surf_sky.png");
    if !tex_path.is_file() {
        return None;
    }
    let fog_q = fog_colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let cache_key = format!(
        "__pr_tel_surf_sky_{:02x}{:02x}{:02x}",
        fog_q[0], fog_q[1], fog_q[2]
    );
    res.custom_texture(&cache_key, |_| {
        let bytes = std::fs::read(&tex_path).ok()?;
        let (w, h, mut rgba) = decode_png_rgba(&bytes)?;
        if h > 16 {
            let row_bytes = (w as usize) * 4;
            let blend_start = ((h as f32) * 0.88) as usize;
            let span = (h as usize).saturating_sub(blend_start).max(1) as f32;
            let dst_rgb = [
                fog_colour[0].clamp(0.0, 1.0) * 255.0,
                fog_colour[1].clamp(0.0, 1.0) * 255.0,
                fog_colour[2].clamp(0.0, 1.0) * 255.0,
            ];
            for row in blend_start..h as usize {
                let t = ((row - blend_start) as f32 / span).clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                let row_off = row * row_bytes;
                for x in 0..w as usize {
                    let px = row_off + x * 4;
                    for c in 0..3 {
                        let src = rgba[px + c] as f32;
                        rgba[px + c] =
                            (src * (1.0 - smooth) + dst_rgb[c] * smooth).round().clamp(0.0, 208.0) as u8;
                    }
                    rgba[px + 3] = 255;
                }
            }
        }
        for px in rgba.chunks_exact_mut(4) {
            px[0] = px[0].min(208);
            px[1] = px[1].min(208);
            px[2] = px[2].min(208);
            px[3] = 255;
        }
        Some(make_rgba_loaded_texture(&cache_key, w, h, rgba))
    })
}

/// Loads `pack/textures/pr_tel_surf_shield_ray.png` or synthesizes a crisp bloom-safe procedural
/// harmonic beam texture when running standalone/in unit tests without pack files.
fn load_or_build_shield_ray_texture(res: &mut Resources) -> Rc<LoadedTexture> {
    if let Some(pack_dir) = crate::discover_pack_dir() {
        let path = pack_dir.join("textures").join("pr_tel_surf_shield_ray.png");
        if path.is_file()
            && let Some(tex) = res.custom_texture("__pr_tel_surf_shield_ray_tex", |_| {
                let bytes = std::fs::read(&path).ok()?;
                let (w, h, rgba) = decode_png_rgba(&bytes)?;
                Some(make_rgba_loaded_texture("__pr_tel_surf_shield_ray_tex", w, h, rgba))
            })
        {
            return tex;
        }
    }
    build_procedural_beam_texture(
        "__pr_tel_surf_shield_ray_proc",
        128,
        256,
        [0.24, 0.72, 0.78],
        [0.78, 0.70, 0.36],
        true,
    )
}

/// Synthesizes a silky Gaussian volumetric golden coastal sun-shaft texture (zero hard quad edges!).
fn build_sun_shaft_texture() -> Rc<LoadedTexture> {
    build_procedural_beam_texture(
        "__pr_tel_surf_sun_shaft_proc",
        128,
        256,
        [0.80, 0.66, 0.34],
        [0.80, 0.75, 0.56],
        false,
    )
}

/// Synthesizes a continuous horizontal stratospheric harmonic arc texture spanning cleanly from
/// pylon crown (`v = 0`) to pylon crown (`v = 1`) with smooth Gaussian vertical cross-section across
/// `u = 0..1` and gentle end tapers — eliminating detached wing-fin half-arcs!
fn build_canopy_arc_texture() -> Rc<LoadedTexture> {
    const W: u32 = 128;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W as usize) * (H as usize) * 4];
    for y in 0..H as usize {
        // v = 0..1 runs continuously along the full pylon-to-pylon bridge span.
        let v = 1.0 - (y as f32 + 0.5) / (H as f32);
        let end_fade = (v / 0.10).clamp(0.0, 1.0) * ((1.0 - v) / 0.10).clamp(0.0, 1.0);
        let end_fade = end_fade * end_fade * (3.0 - 2.0 * end_fade);
        let pulse = 0.74 + 0.26 * (0.5 + 0.5 * (v * TAU * 6.0).sin());
        for x in 0..W as usize {
            let u = (x as f32 + 0.5) / (W as f32);
            let u_dist = (u - 0.5).abs() * 2.0;
            let edge_u = ((1.0 - u_dist) / 0.38).clamp(0.0, 1.0);
            let edge_u = edge_u * edge_u * (3.0 - 2.0 * edge_u);
            // Delicate twin harmonic filaments nestled inside a silky translucent atmospheric ribbon
            let core = (-(u_dist / 0.24).powi(2)).exp();
            let halo = (-(u_dist / 0.62).powi(2)).exp();
            let alpha = ((core * 0.44 + halo * 0.18) * pulse * end_fade * edge_u).clamp(0.0, 0.56);
            let r = (0.18 + 0.46 * core) * alpha;
            let g = (0.58 + 0.16 * core) * alpha;
            let b = (0.68 + 0.08 * halo) * alpha;
            let idx = (y * W as usize + x) * 4;
            rgba[idx] = (r * 255.0).round().clamp(0.0, 178.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 186.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 192.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_tel_surf_canopy_arc_proc", W, H, rgba))
}

fn build_procedural_beam_texture(
    name: &str,
    w: u32,
    h: u32,
    base_rgb: [f32; 3],
    core_rgb: [f32; 3],
    with_scanlines: bool,
) -> Rc<LoadedTexture> {
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h as usize {
        // v = 0 at bottom, v = 1 at top (top-row-first PNG order -> row 0 is top v=1)
        let v = 1.0 - (y as f32 + 0.5) / (h as f32);
        let env_v = (v / 0.08).clamp(0.0, 1.0) * ((1.0 - v) / 0.45).clamp(0.0, 1.0).powf(1.65);
        let scan = if with_scanlines {
            0.70 + 0.30 * (0.5 + 0.5 * (v * TAU * 10.0).sin()).powi(3)
        } else {
            0.85 + 0.15 * (v * PI).sin()
        };
        for x in 0..w as usize {
            let u = (x as f32 + 0.5) / (w as f32);
            let u_dist = (u - 0.5).abs() * 2.0;
            let edge_u = ((1.0 - u_dist) / 0.40).clamp(0.0, 1.0);
            let edge_u = edge_u * edge_u * (3.0 - 2.0 * edge_u);
            let core_u = (-(u_dist / 0.34).powi(2)).exp();
            let halo_u = (-(u_dist / 0.68).powi(2)).exp();
            let alpha = ((core_u * 0.48 + halo_u * 0.22) * scan * env_v * edge_u).clamp(0.0, 0.72);
            let mix_t = (core_u * 0.75).clamp(0.0, 1.0);
            let r = (base_rgb[0] * (1.0 - mix_t) + core_rgb[0] * mix_t) * alpha;
            let g = (base_rgb[1] * (1.0 - mix_t) + core_rgb[1] * mix_t) * alpha;
            let b = (base_rgb[2] * (1.0 - mix_t) + core_rgb[2] * mix_t) * alpha;
            let idx = (y * w as usize + x) * 4;
            // For additive blending, pre-attenuate RGB by alpha and stay strictly bloom-safe (<= 204).
            rgba[idx] = (r * 255.0).round().clamp(0.0, 204.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 204.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 204.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, w, h, rgba))
}

/// Builds a crossed 3-vane volumetric sky-piercing beam mesh rising vertically from `z0` to `z1`
/// (60° spacing so it reads smoothly volumetric from every angle with zero billboard popping).
fn build_crossed_beam_geometry(z0: f32, z1: f32, w0: f32, w1: f32) -> Geometry {
    const VANES: usize = 3;
    const V_SEGS: usize = 8;
    let mut positions = Vec::with_capacity(VANES * (V_SEGS + 1) * 2);
    let mut normals = Vec::with_capacity(VANES * (V_SEGS + 1) * 2);
    let mut uv0 = Vec::with_capacity(VANES * (V_SEGS + 1) * 2);
    let mut indices = Vec::with_capacity(VANES * V_SEGS * 6);

    for k in 0..VANES {
        let ang = (k as f32) * (PI / VANES as f32);
        let (ca, sa) = (ang.cos(), ang.sin());
        let n = [-sa, ca, 0.0];
        let base_v = positions.len() as u32;
        for iv in 0..=V_SEGS {
            let tv = iv as f32 / V_SEGS as f32;
            let z = z0 + (z1 - z0) * tv;
            let hw = 0.5 * (w0 + (w1 - w0) * tv.powf(1.15));
            positions.push([-hw * ca, -hw * sa, z]);
            positions.push([hw * ca, hw * sa, z]);
            normals.push(n);
            normals.push(n);
            uv0.push([0.0, 1.0 - tv]);
            uv0.push([1.0, 1.0 - tv]);
        }
        for iv in 0..V_SEGS as u32 {
            let a = base_v + iv * 2;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }

    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

/// Builds a sweeping arched stratospheric energy bridge ribbon curving high between two pylon crowns.
fn build_canopy_arc_geometry(p0: Vec3, p1: Vec3, arch_lift: f32, half_width: f32) -> Geometry {
    const SEGS: usize = 14;
    let mut positions = Vec::with_capacity((SEGS + 1) * 2);
    let mut normals = Vec::with_capacity((SEGS + 1) * 2);
    let mut uv0 = Vec::with_capacity((SEGS + 1) * 2);
    let mut indices = Vec::with_capacity(SEGS * 6);

    let span = p1 - p0;
    let horiz_dir = Vec3::new(span.x, span.y, 0.0).normalize_or_zero();
    let side_n = Vec3::new(-horiz_dir.y, horiz_dir.x, 0.0);

    for i in 0..=SEGS {
        let t = i as f32 / SEGS as f32;
        let arc_z = (t * PI).sin() * arch_lift;
        let ctr = p0.lerp(p1, t) + Vec3::Z * arc_z;
        let hw = half_width * (0.65 + 0.55 * (t * PI).sin());
        positions.push((ctr - Vec3::Z * hw).to_array());
        positions.push((ctr + Vec3::Z * hw).to_array());
        normals.push(side_n.to_array());
        normals.push(side_n.to_array());
        uv0.push([0.0, t]);
        uv0.push([1.0, t]);
    }
    for i in 0..SEGS as u32 {
        let a = i * 2;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        indices.extend_from_slice(&[a, b, d, a, d, c]);
    }

    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

/// Builds an oblique volumetric golden sun-shaft descending from `origin` along `-sun_dir`.
fn build_sun_shaft_geometry(sun_dir: Vec3, length: f32, w_top: f32, w_bot: f32) -> Geometry {
    let dir = sun_dir.normalize_or_zero();
    let axis = if dir.length_squared() > 1e-4 { dir } else { Vec3::Z };
    let up_ref = if axis.z.abs() > 0.92 { Vec3::X } else { Vec3::Z };
    let right_a = axis.cross(up_ref).normalize_or_zero();
    let right_b = axis.cross(right_a).normalize_or_zero();

    let mut positions = Vec::with_capacity(8);
    let mut normals = Vec::with_capacity(8);
    let mut uv0 = Vec::with_capacity(8);
    let mut indices = Vec::with_capacity(12);

    // Two crossed perpendicular oblique light ribbons aligned to the exact solar ray vector
    for &(r_vec, n_vec) in &[(right_a, right_b), (right_b, right_a)] {
        let base_v = positions.len() as u32;
        let p_bot = Vec3::ZERO;
        let p_top = axis * length;
        let hwb = w_bot * 0.5;
        let hwt = w_top * 0.5;
        positions.push((p_bot - r_vec * hwb).to_array());
        positions.push((p_bot + r_vec * hwb).to_array());
        positions.push((p_top - r_vec * hwt).to_array());
        positions.push((p_top + r_vec * hwt).to_array());
        for _ in 0..4 {
            normals.push(n_vec.to_array());
        }
        uv0.push([0.0, 1.0]);
        uv0.push([1.0, 1.0]);
        uv0.push([0.0, 0.0]);
        uv0.push([1.0, 0.0]);
        indices.extend_from_slice(&[base_v, base_v + 1, base_v + 3, base_v, base_v + 3, base_v + 2]);
    }

    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

/// Applies the bespoke 4K radiant Telos Surface sky dome texture, animated stratospheric
/// Restoration Shield canopy beams, oblique golden coastal sun shafts, and pulsing cliff-pylon
/// bounce lights onto `scene` for `231tel` (and sky + sun shafts on `233tel`).
///
/// Safe to invoke right after `env_overhaul::apply_sky_dome(scene, res, area)`.
pub fn apply_telos_surface_sky_and_shields(
    scene: &mut Scene,
    res: &mut Resources,
    area: &Area,
) -> RestorationShieldState {
    if vanilla_lighting_override_disabled() {
        return RestorationShieldState::default();
    }
    let module = if !scene.area_module.trim().is_empty() {
        scene.area_module.trim().to_ascii_lowercase()
    } else {
        area.name.trim().to_ascii_lowercase()
    };
    if !is_telos_surface_exterior_module(&module) {
        return RestorationShieldState::default();
    }

    let sky_tex = load_telos_surface_sky_texture(res, scene.lighting.fog_colour);
    let ray_tex = load_or_build_shield_ray_texture(res);
    apply_telos_surface_sky_and_shields_inner(scene, &module, sky_tex, ray_tex)
}

fn apply_telos_surface_sky_and_shields_inner(
    scene: &mut Scene,
    module: &str,
    sky_tex: Option<Rc<LoadedTexture>>,
    ray_tex: Rc<LoadedTexture>,
) -> RestorationShieldState {
    let mut state = RestorationShieldState {
        module: module.to_string(),
        ..Default::default()
    };

    // 1. Upgrade `__pr_sky_dome` directly to our bespoke 4K radiant golden-sun coastal sky dome!
    if let Some(sky_tex) = sky_tex {
        let mut swapped = false;
        for item in &mut scene.items {
            if item.name == "__pr_sky_dome" {
                item.material.diffuse_texture = Some(sky_tex.clone());
                item.material.neon_emissive_boost = 1.0;
                swapped = true;
            }
        }
        state.sky_swapped = swapped;
    }

    // 2. High-altitude animated additive Restoration Shield canopy beams & stratospheric link arcs (`231tel`)
    if module == "231tel" {
        // Silence orphaned vanilla `231telD` additive `Water_misty*` pylon-base mist emitters AND
        // any non-bird `231telSB` vanilla force-wall glow emitters IN PLACE (never `retain`/`remove`
        // from `scene.emitters`, because `SceneInstance::chunk_of` and weather/FX rigs hold raw
        // `scene.emitters` indices — shifting indices glued `PLC_JunkBin01` plasteel cylinder
        // shards onto `p_baodurbb:beamflame`!). Also hide leftover vanilla `TEL_Force_Wall_*`
        // meshes and clear nearby pylon lens flares.
        let instances_ref = &scene.instances;
        for em in &mut scene.emitters {
            let Some(inst) = instances_ref.get(em.instance) else {
                continue;
            };
            let node_low = inst
                .model
                .nodes
                .get(em.node)
                .map(|n| n.name.to_ascii_lowercase())
                .unwrap_or_default();
            let mdl_low = inst.model.name.to_ascii_lowercase();
            let tex_low = em.emitter.def.texture.trim().to_ascii_lowercase();
            let silence = node_low.starts_with("water_misty")
                || (mdl_low.ends_with("telsb") && !tex_low.contains("bird"));
            if silence {
                em.emitter.def.update = crate::particles::Update::Explosion;
                em.emitter.def.chunk = None;
                em.emitter.base.set(crate::particles::key::BIRTHRATE, &[0.0]);
                em.emitter.base.set(crate::particles::key::LIFE_EXP, &[0.0]);
                em.emitter.values.set(crate::particles::key::BIRTHRATE, &[0.0]);
                em.emitter.values.set(crate::particles::key::LIFE_EXP, &[0.0]);
                em.emitter.particles.clear();
                em.emitter.blasts.clear();
                em.emitter.detonate = false;
                em.texture = None;
            }
        }
        for item in &mut scene.items {
            let tex_low = item
                .material
                .diffuse_texture
                .as_ref()
                .map(|t| t.name.to_ascii_lowercase())
                .unwrap_or_default();
            if tex_low.contains("tel_force_wall") {
                item.geometry = Rc::new(Geometry::default());
            }
        }
        for light in &mut scene.lights {
            if !light.flares.is_empty() || light.flare_radius > 0.0 {
                let near_pylon = TELOS_231_PERIMETER_PYLONS.iter().any(|p| {
                    let dx = light.position.x - p.world_pos[0];
                    let dy = light.position.y - p.world_pos[1];
                    dx * dx + dy * dy < 45.0 * 45.0
                });
                if near_pylon {
                    light.flare_radius = 0.0;
                    light.flares.clear();
                }
            }
        }

        // Colossal vertical stratospheric energy plumes rising above every perimeter pylon (`Z_crown..+390 m`)
        let plume_geom = build_crossed_beam_geometry(0.0, 385.0, 14.0, 74.0);
        for (idx, pylon) in TELOS_231_PERIMETER_PYLONS.iter().enumerate() {
            let name = format!("__pr_tel_surf_canopy_beam_{}", pylon.id);
            let placed = Placed {
                kind: ObjectKind::Room,
                object: None,
                model: name.clone(),
                position: [
                    pylon.world_pos[0],
                    pylon.world_pos[1],
                    pylon.world_pos[2] + pylon.crown_height,
                ],
                facing: pylon.yaw_deg.to_radians(),
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: name.clone(),
            };
            let mat = Material {
                diffuse_texture: Some(ray_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                alpha: 0.72,
                background: false,
                two_sided: true,
                uv_pulse_hz: 0.24 + (idx as f32 % 4.0) * 0.06,
                neon_emissive_boost: 0.66,
                // Azimuthal U-drift ONLY (`scroll_v = 0.0`) so `pr_tel_surf_shield_ray.png`'s
                // top-28% alpha=0 sky fade never wraps its bright base flare onto upper beam rims!
                linear_uv_scroll: Some([0.014, 0.0]),
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item(&name, placed, plume_geom.clone(), mat, false, true, false);
            state.canopy_beams_added += 1;
        }

        // High-altitude sweeping stratospheric harmonic arcs linking consecutive pylon crowns (`Z ~ 220..360 m`)
        // Uses our dedicated continuous horizontal filament texture (`arc_tex`, NEVER `ray_tex`!) so
        // arcs bridge seamlessly pylon-to-pylon with zero detached curved wing-fin flaps!
        let arc_tex = build_canopy_arc_texture();
        for idx in 0..TELOS_231_PERIMETER_PYLONS.len().saturating_sub(1) {
            let a = &TELOS_231_PERIMETER_PYLONS[idx];
            let b = &TELOS_231_PERIMETER_PYLONS[idx + 1];
            let pa = Vec3::new(a.world_pos[0], a.world_pos[1], a.world_pos[2] + a.crown_height + 26.0);
            let pb = Vec3::new(b.world_pos[0], b.world_pos[1], b.world_pos[2] + b.crown_height + 26.0);
            let mid = (pa + pb) * 0.5;
            let arc_geom = build_canopy_arc_geometry(pa - mid, pb - mid, 68.0, 9.5);
            let name = format!("__pr_tel_surf_canopy_arc_{idx}");
            let placed = Placed {
                kind: ObjectKind::Room,
                object: None,
                model: name.clone(),
                position: mid.to_array(),
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: name.clone(),
            };
            let mat = Material {
                diffuse_texture: Some(arc_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                alpha: 0.42,
                background: false,
                two_sided: true,
                uv_pulse_hz: 0.19 + (idx as f32 % 3.0) * 0.05,
                neon_emissive_boost: 0.46,
                // Keep `scroll_v = 0.0` so end-tapers stay anchored cleanly at each pylon crown!
                linear_uv_scroll: Some([0.010, 0.0]),
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item(&name, placed, arc_geom, mat, false, true, false);
            state.canopy_beams_added += 1;
        }

        // Localized pulsing cyan-emerald cliff-edge pylon bounce lights anchoring West_03 & West_04
        // (seated cleanly on the basalt cliff edge away from translucent shield curtains and held
        // strictly bloom-safe so cliffs glow softly without creating circular cyan orbs!)
        for (idx, &(pos, radius, phase)) in [
            ([224.0, 225.9, 118.0], 34.0f32, 0.0f32),
            ([224.0, 312.3, 116.0], 34.0f32, 1.9f32),
            ([252.0, 376.0, 104.0], 36.0f32, 3.6f32),
        ]
        .iter()
        .enumerate()
        {
            let base_colour = Vec3::new(0.14, 0.42, 0.48);
            let light_idx = scene.lights.len();
            scene.lights.push(Light {
                position: Vec3::from(pos),
                colour: base_colour * 0.28,
                plain: base_colour,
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
                owner: 0,
                node: None,
                base: (base_colour, radius, 0.28),
                flare_radius: 0.0,
                flares: Vec::new(),
            });
            state.beacons.push(ShieldBeaconPulse {
                light_idx,
                base_colour,
                base_radius: radius,
                pulse_hz: 0.42 + (idx as f32) * 0.09,
                phase_rad: phase,
                depth: 0.16,
            });
        }
    }

    // 3. Delicate radiant golden coastal volumetric sun-shaft god-rays aligned 1:1 with the visible sun!
    let sun_dir = Vec3::from(TELOS_231_SUN_DIRECTION).normalize();
    let shaft_tex = build_sun_shaft_texture();
    let shaft_anchors: Vec<([f32; 3], f32, f32, f32)> = if module == "231tel" {
        vec![
            ([262.0, 265.0, 108.0], 210.0, 28.0, 14.0), // Crash plateau golden vista shaft
            ([330.0, 320.0, 94.0],  240.0, 34.0, 18.0), // Coastal bay turquoise shallow shaft
            ([385.0, 355.0, 94.0],  260.0, 38.0, 20.0), // Main beach & ocean sparkle shaft
            ([445.0, 310.0, 96.0],  230.0, 32.0, 16.0), // East coastal headland shaft
            ([355.0, 215.0, 94.0],  200.0, 26.0, 14.0), // South creek emerald oasis grove shaft
        ]
    } else {
        // Dynamically anchor 233tel exterior golden sun shafts across actual playable room bounds
        let (center, radius) = compute_playable_bounds(scene);
        let spread = (radius * 0.35).clamp(18.0, 55.0);
        vec![
            ([center.x - spread, center.y + spread * 0.35, center.z], 220.0, 30.0, 16.0),
            ([center.x + spread, center.y - spread * 0.25, center.z], 230.0, 32.0, 16.0),
        ]
    };

    for (idx, &(pos, len, w_top, w_bot)) in shaft_anchors.iter().enumerate() {
        let geom = build_sun_shaft_geometry(sun_dir, len, w_top, w_bot);
        let name = format!("__pr_tel_surf_sun_shaft_{idx}");
        let placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: name.clone(),
            position: pos,
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: name.clone(),
        };
        let mat = Material {
            diffuse_texture: Some(shaft_tex.clone()),
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::ONE,
            alpha: 0.34,
            background: false,
            two_sided: true,
            uv_pulse_hz: 0.12 + (idx as f32 % 3.0) * 0.03,
            neon_emissive_boost: 0.34,
            linear_uv_scroll: Some([0.006, 0.0]),
            receive_sun_shadow: false,
            ..Default::default()
        };
        scene.add_synthetic_item(&name, placed, geom, mat, false, true, false);
        state.sun_shafts_added += 1;
    }

    state
}

/// Steps rhythmic harmonic breathing on the cliff-edge Restoration Shield pylon bounce beacons.
pub fn update_restoration_shields(state: &RestorationShieldState, scene: &mut Scene, time_s: f32) {
    if state.beacons.is_empty() {
        return;
    }
    for b in &state.beacons {
        if let Some(light) = scene.lights.get_mut(b.light_idx) {
            let wave = (time_s * b.pulse_hz * TAU + b.phase_rad).sin();
            let gain = (0.65 * (1.0 + b.depth * wave)).clamp(0.25, 1.05);
            light.colour = b.base_colour * gain;
            light.plain = b.base_colour;
            light.radius = b.base_radius * (1.0 + 0.06 * wave);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_gating_covers_231tel_and_233tel_only() {
        assert!(is_telos_surface_exterior_module("231tel"));
        assert!(is_telos_surface_exterior_module("231TEL"));
        assert!(is_telos_surface_exterior_module("233tel"));
        for excluded in [
            "232tel", "201tel", "202tel", "203tel", "204tel", "207tel", "209tel",
            "211tel", "261tel", "262tel", "601dan", "301nar", "",
        ] {
            assert!(
                !is_telos_surface_exterior_module(excluded),
                "{excluded} must NOT trigger Telos surface restoration shields"
            );
        }
    }

    #[test]
    fn perimeter_pylons_stay_clear_of_all_231tel_playable_walkmesh_bounds() {
        assert_eq!(TELOS_231_PERIMETER_PYLONS.len(), 12);
        const PYLON_FOOTPRINT_RADIUS: f32 = 11.2;
        for p in TELOS_231_PERIMETER_PYLONS {
            let [x, y, z] = p.world_pos;
            assert!(z >= 90.0 && z <= 130.0, "{}: unexpected base Z {z}", p.id);
            assert!(p.crown_height >= 80.0, "{}: crown must tower skyward", p.id);
            // Playable 231tel walkmesh (from @scout #21/#22):
            //   231telA/B/C/D/E strictly live inside X in [215.0..493.3], Y in [113.5..324.9]!
            let clear_west = x + PYLON_FOOTPRINT_RADIUS <= 214.0;
            let clear_north = y - PYLON_FOOTPRINT_RADIUS >= 340.0;
            let clear_east = x - PYLON_FOOTPRINT_RADIUS >= 520.0;
            assert!(
                clear_west || clear_north || clear_east,
                "pylon {} at ({x}, {y}) intrudes on playable 231tel walkmesh!",
                p.id
            );
        }
    }

    #[test]
    fn sky_swap_canopy_beams_sun_shafts_and_beacon_pulse_work_cleanly() {
        let mut scene = Scene::blank();
        scene.area_module = "231tel".to_string();
        scene.lighting.fog_colour = [0.38, 0.54, 0.64];

        // Add a dummy `__pr_sky_dome` item simulating `env_overhaul::apply_sky_dome`
        let dummy_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "__pr_sky_dome".to_string(),
            position: [350.0, 260.0, 100.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "__pr_sky_dome".to_string(),
        };
        let dummy_geom = build_crossed_beam_geometry(0.0, 10.0, 1.0, 1.0);
        scene.add_synthetic_item("__pr_sky_dome", dummy_placed, dummy_geom, Material::default(), true, true, false);

        let dummy_sky = Rc::new(make_rgba_loaded_texture(
            "__test_pr_tel_surf_sky",
            4,
            2,
            vec![120, 160, 200, 255].repeat(8),
        ));
        let proc_ray = build_procedural_beam_texture(
            "__test_shield_ray",
            64,
            128,
            [0.24, 0.72, 0.78],
            [0.78, 0.70, 0.36],
            true,
        );

        let state = apply_telos_surface_sky_and_shields_inner(
            &mut scene,
            "231tel",
            Some(dummy_sky.clone()),
            proc_ray,
        );
        assert_eq!(state.module, "231tel");
        assert!(state.sky_swapped, "__pr_sky_dome must receive bespoke Telos surface sky texture");
        assert_eq!(state.canopy_beams_added, 12 + 11, "12 vertical plumes + 11 stratospheric link arcs");
        assert_eq!(state.sun_shafts_added, 5, "5 golden coastal volumetric sun shafts");
        assert_eq!(state.beacons.len(), 3, "3 pulsing cliff-edge bounce beacons");

        // Verify bloom-safe emissive ceilings & additive blending on every injected canopy beam & sun shaft.
        for item in &scene.items {
            if item.name.starts_with("__pr_tel_surf_canopy_") || item.name.starts_with("__pr_tel_surf_sun_shaft_") {
                assert_eq!(item.material.blending, Blend::Additive);
                assert!(item.material.two_sided);
                assert!(!item.material.receive_sun_shadow);
                assert!(
                    item.material.neon_emissive_boost <= 0.80,
                    "{} emissive boost {} exceeds bloom-safe cap",
                    item.name,
                    item.material.neon_emissive_boost
                );
                assert!(item.material.linear_uv_scroll.is_some());
            }
        }

        // Verify rhythmic beacon pulsing modulates light color smoothly without NaN or blowout.
        let idx = state.beacons[0].light_idx;
        update_restoration_shields(&state, &mut scene, 0.0);
        let c0 = scene.lights[idx].colour;
        update_restoration_shields(&state, &mut scene, 0.60);
        let c1 = scene.lights[idx].colour;
        assert!((c1 - c0).length() > 1e-3, "beacon light must breathe over time");
        assert!(c1.x.is_finite() && c1.y <= 0.90 && c1.z <= 0.95);
    }

    #[test]
    fn sun_shaft_geometry_aligns_with_telos_231_sun_direction() {
        let sun = Vec3::from(TELOS_231_SUN_DIRECTION).normalize();
        let geom = build_sun_shaft_geometry(sun, 200.0, 20.0, 10.0);
        assert_eq!(geom.positions.len(), 8);
        assert_eq!(geom.indices.len(), 12);
        // Midpoint of top edge of first ribbon must equal `sun * 200.0`.
        let top_mid = (Vec3::from(geom.positions[2]) + Vec3::from(geom.positions[3])) * 0.5;
        assert!((top_mid - sun * 200.0).length() < 1e-3);
    }

    #[test]
    fn module_233tel_gets_sky_and_dynamic_sun_shafts_without_231tel_perimeter_pylons() {
        let mut scene = Scene::blank();
        scene.area_module = "233tel".to_string();
        let dummy_placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "__pr_sky_dome".to_string(),
            position: [512.0, 240.0, 108.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "__pr_sky_dome".to_string(),
        };
        let dummy_geom = build_crossed_beam_geometry(0.0, 10.0, 1.0, 1.0);
        scene.add_synthetic_item("__pr_sky_dome", dummy_placed, dummy_geom, Material::default(), true, true, false);
        let dummy_sky = Rc::new(make_rgba_loaded_texture("__test_sky_233", 4, 2, vec![120, 160, 200, 255].repeat(8)));
        let proc_ray = build_procedural_beam_texture("__test_ray_233", 32, 64, [0.24, 0.72, 0.78], [0.78, 0.70, 0.36], true);

        let st = apply_telos_surface_sky_and_shields_inner(&mut scene, "233tel", Some(dummy_sky), proc_ray);
        assert_eq!(st.module, "233tel");
        assert!(st.sky_swapped);
        assert_eq!(st.canopy_beams_added, 0, "231tel-specific pylon plumes must NOT spawn in 233tel");
        assert_eq!(st.beacons.len(), 0);
        assert_eq!(st.sun_shafts_added, 2);
    }

    #[test]
    fn telos_231_silences_water_misty_in_place_without_shifting_chunk_of_indices() {
        use crate::particles::{Emitter, EmitterDef, Particle, ParticleBlend, Placement, Render, Update, Values, key};
        use crate::scene::SceneEmitter;
        use tsl_formats::mdl::Model;

        let mut scene = Scene::blank();
        scene.area_module = "231tel".to_string();

        let add_dummy = |scene: &mut Scene, model_name: &str, node_name: &str, chunk_of: Option<usize>| -> usize {
            let ascii = format!(
                "newmodel {model_name}\n\
                 beginmodelgeom {model_name}\n\
                 node dummy {node_name}\n\
                   parent NULL\n\
                 endnode\n\
                 endmodelgeom {model_name}\n\
                 donemodel {model_name}\n"
            );
            let model = Model::parse_ascii(ascii.as_bytes()).expect("parse dummy mdl");
            let placed = Placed {
                kind: ObjectKind::Room,
                object: None,
                model: model_name.to_string(),
                position: [0.0; 3],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: model_name.to_string(),
            };
            let idx = scene.add_instance_for_test(Rc::new(model), placed, None, false);
            scene.instances[idx].chunk_of = chunk_of;
            idx
        };

        // Inst 0: 231telD room holding `Water_misty01` (emitter idx 0)
        // Inst 1: PLC_PlstcCrt holding `ChunkyEmitTech52` (emitter idx 1)
        // Inst 2: PLC_JunkBin01 chunk mesh bound to `chunk_of = Some(1)`
        // Inst 3: p_baodurbb holding `beamflame` (emitter idx 2)
        let inst_room = add_dummy(&mut scene, "231telD", "Water_misty01", None);
        let inst_crate = add_dummy(&mut scene, "PLC_PlstcCrt", "ChunkyEmitTech52", None);
        let inst_chunk = add_dummy(&mut scene, "PLC_JunkBin01", "PLC_JunkBin01", Some(1));
        let inst_baodur = add_dummy(&mut scene, "p_baodurbb", "beamflame", None);

        let make_em = |inst: usize, update: Update, tex: &str, chunk: Option<&str>, birthrate: f32| {
            let mut base = Values::default();
            base.set(key::BIRTHRATE, &[birthrate]);
            base.set(key::LIFE_EXP, &[2.0]);
            let mut emitter = Emitter::new(
                EmitterDef {
                    update,
                    render: Render::Normal,
                    blend: ParticleBlend::Lighten,
                    spawn_type: 0,
                    flags: 0,
                    grid: (1, 1),
                    texture: tex.to_string(),
                    chunk: chunk.map(str::to_string),
                    two_sided: false,
                    looping: true,
                    render_order: 0,
                    branch_count: 0,
                    smoothing: false,
                    frame_blending: false,
                },
                base,
            );
            emitter.particles.push(Particle {
                pos: Vec3::new(1.0, 2.0, 3.0),
                ..Default::default()
            });
            SceneEmitter {
                instance: inst,
                node: 0,
                emitter,
                texture: Some(Rc::new(make_rgba_loaded_texture(tex, 2, 2, vec![255; 16]))),
                fogged: false,
                anim_time: None,
                target: None,
            }
        };

        scene.emitters.push(make_em(inst_room, Update::Fountain, "fx_mist", None, 12.0));
        scene.emitters.push(make_em(inst_crate, Update::Explosion, "", Some("PLC_JunkBin01"), 0.0));
        scene.emitters.push(make_em(inst_baodur, Update::Fountain, "fx_baodur_arm", None, 8.0));
        // Clear PLC_PlstcCrt unexploded chunk particles; keep Water_misty + Bao-Dur live.
        scene.emitters[1].emitter.particles.clear();

        let proc_ray = build_procedural_beam_texture("__test_ray", 32, 64, [0.24, 0.72, 0.78], [0.78, 0.70, 0.36], true);
        let _ = apply_telos_surface_sky_and_shields_inner(&mut scene, "231tel", None, proc_ray);

        // Emitter Vec length and chunk_of binding MUST NOT shift!
        assert_eq!(scene.emitters.len(), 3, "scene.emitters must stay index-stable (append-only)");
        assert_eq!(scene.instances[inst_chunk].chunk_of, Some(1));
        assert_eq!(scene.emitters[1].instance, inst_crate, "index 1 must still be PLC_PlstcCrt, NOT Bao-Dur");
        assert!(scene.emitters[1].emitter.particles.is_empty(), "unexploded plasteel crate must stay empty");
        assert_eq!(scene.emitters[2].instance, inst_baodur, "Bao-Dur beamflame must remain at index 2");
        assert_eq!(scene.emitters[2].emitter.particles.len(), 1, "Bao-Dur arm glow must remain intact");

        // Water_misty01 at index 0 must be silenced in place and emit 0 particles when stepped.
        assert_eq!(scene.emitters[0].emitter.def.update, Update::Explosion);
        assert!(scene.emitters[0].emitter.particles.is_empty());
        assert!(scene.emitters[0].texture.is_none());
        assert_eq!(scene.emitters[0].emitter.base.get(key::BIRTHRATE), 0.0);
        let mut rng = crate::grass::MsvcRand::seed(42);
        let at = Placement {
            world: glam::Mat4::IDENTITY,
            gob: None,
            scale: 1.0,
            target: None,
            local: glam::Quat::IDENTITY,
            wind: None,
            fade: None,
        };
        scene.emitters[0].emitter.step(&at, 0.5, &mut rng);
        assert!(scene.emitters[0].emitter.particles.is_empty(), "silenced Water_misty01 must spawn 0 particles");
    }
}
