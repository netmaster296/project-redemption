//! Telos IV Surface (`231tel` / `233tel`) Colossal Horizon-Extending Atmospheric Restoration
//! Shields, Bespoke Radiant Coastal Sky & Violent Exterior Chaos Waste Controller.
//!
//! Works strictly alongside declarative `[[room_replacements]]` (`tools/assets/telos_surface_shields_231tel.toml`,
//! mounting `pr_tel_surf_shield_pylon.glb`, `pr_tel_surf_shield_ray.glb`,
//! `pr_tel_surf_shield_curtain.glb`, and exterior `pr_tel_surf_chaos_waste.glb`) without touching
//! `redeemed_pbr.wgsl`, `gpu.rs`, `env_overhaul.rs`, or any `201tel..209tel` Citadel Station asset:
//!
//! 1. **Bespoke 4K Radiant Telos Surface Sky & Chaos Waste Divide:** Replaces `__pr_sky_dome`'s
//!    texture on `231tel`/`233tel` with `pack/textures/pr_tel_surf_sky.png` (blazing golden coastal
//!    sun at azimuth 52 deg ENE, elev 26.0 deg, serene deep sapphire zenith, sunlit marine cumulus,
//!    faint northern Citadel Station arc -- divided sharply along the outer land horizon from
//!    barren red-dust/obsidian Chaos Waste storm supercells, acid haze, and infinite shield beams!),
//!    strictly bloom-safe (`<= 208/255`).
//! 2. **Infinite-Horizon Restoration Shield Walls & Stratospheric Canopy Beams:** Injects animated
//!    additive upper-atmosphere harmonic shield columns, seamless pylon-to-pylon stratospheric
//!    filament arcs, AND 4 colossal `1,250 m` continental horizon-extending hex curtains stretching
//!    to the SW, NW, NE, and SE horizons so the containment walls visibly run to infinity!
//! 3. **Violent Exterior Chaos Waste Atmosphere & Periodic Forked Lightning Strictly OUTSIDE the Shields:**
//!    - Roiling horizontal-sheared rust-red dust storm walls & sickly yellow-green sulfuric acid
//!      mist curtains strictly outside the West, South, and East shield barriers (`ZERO` particles
//!      or dust inside the Restoration Zone!).
//!    - 6 staggered exterior forked 3D lightning bolts + storm-cloud sheet flashes firing every
//!      `~6-11 s` strictly outside the shields with realistic double-strike flicker + delayed
//!      subtle distant thunder via verified retail `chitin.key` WAVs (`as_wt_thunderds1`,
//!      `as_wt_thunderds2`, `amb_rumble_01`, `amb_rumble_02`).
//! 4. **Radiant Golden Coastal Sun Shafts & Rhythmic Cliff-Edge Pylon Bounce Beacons:** Delicate
//!    oblique golden sunlight shafts aligned 1:1 with `TELOS_231_SUN_DIRECTION` + bloom-safe
//!    pulsing cyan-emerald cliff bounce beacons.
//! 5. **Strictly Append-Only `scene.emitters` Invariant (`#124`):** Orphaned vanilla `Water_misty*`
//!    and non-bird `231telSB` glow emitters are silenced in-place (`NEVER` `retain`/`remove`!).
//!
//! 100% disabled under `PR_VANILLA_LIGHTING=1`.

use std::cell::Cell;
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

/// Core 12 monumental Restoration Shield pylons ringing `231tel`'s inner vista, synchronized 1:1
/// with `tools/assets/telos_surface_shields_231tel.toml` and `@scout`'s verified perimeter polyline.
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
    // 2 Eastern Framing Pylons behind blasted east cliffs (seated at seabed Z = 91.0)
    PylonAnchor { id: "east_01", world_pos: [565.0, 645.0, 91.0], yaw_deg: -58.0, crown_height: 85.0 },
    PylonAnchor { id: "east_02", world_pos: [560.0, 445.0, 91.0], yaw_deg: -88.0, crown_height: 85.0 },
];

/// Extended horizon-closing Restoration Shield pylons (South rim, East wall & SW/NW/NE/SE
/// continental arms, including intermediate `east_01b` closing `E1 -> E2` with zero gap)
/// matching `tools/assets/telos_surface_shields_231tel.toml`. Strictly outside playable bounds!
pub const TELOS_231_HORIZON_PYLONS: &[PylonAnchor] = &[
    // Receding South-West continental horizon arm (`X = 200.5`)
    PylonAnchor { id: "west_s1", world_pos: [200.5, -46.0, 118.0], yaw_deg: 90.0, crown_height: 85.0 },
    PylonAnchor { id: "west_s2", world_pos: [200.5, -142.0, 118.0], yaw_deg: 90.0, crown_height: 85.0 },
    PylonAnchor { id: "west_s3", world_pos: [200.5, -242.0, 118.0], yaw_deg: 90.0, crown_height: 85.0 },
    PylonAnchor { id: "west_s4", world_pos: [200.5, -340.0, 118.0], yaw_deg: 90.0, crown_height: 85.0 },
    // Southern containment rim (`Y = 42..48`, > 54 m south of walkable `Y >= 113.5`)
    PylonAnchor { id: "south_01", world_pos: [292.0, 42.0, 118.0], yaw_deg: 0.0, crown_height: 85.0 },
    PylonAnchor { id: "south_02", world_pos: [388.0, 42.0, 118.0], yaw_deg: 0.0, crown_height: 85.0 },
    PylonAnchor { id: "south_03", world_pos: [482.0, 48.0, 118.0], yaw_deg: -18.0, crown_height: 85.0 },
    // Eastern wall closing `E1 -> E2` & extending south-east (`X = 555..585`, > 50 m east of walkable `X <= 493.3`)
    PylonAnchor { id: "east_01b", world_pos: [562.5, 545.0, 91.0], yaw_deg: -88.5, crown_height: 85.0 },
    PylonAnchor { id: "east_03", world_pos: [560.0, 348.0, 116.0], yaw_deg: -90.0, crown_height: 85.0 },
    PylonAnchor { id: "east_04", world_pos: [560.0, 250.0, 116.0], yaw_deg: -90.0, crown_height: 85.0 },
    PylonAnchor { id: "east_05", world_pos: [555.0, 150.0, 118.0], yaw_deg: -96.0, crown_height: 85.0 },
    PylonAnchor { id: "east_s1", world_pos: [558.0, 56.0, 118.0], yaw_deg: -94.0, crown_height: 85.0 },
    PylonAnchor { id: "east_s2", world_pos: [585.0, -40.0, 118.0], yaw_deg: -105.7, crown_height: 85.0 },
    // Far NW & NE receding coastal continental horizon arms
    PylonAnchor { id: "far_nw1", world_pos: [152.0, 470.0, 91.0], yaw_deg: 54.0, crown_height: 85.0 },
    PylonAnchor { id: "far_nw2", world_pos: [72.0, 540.0, 91.0], yaw_deg: 48.0, crown_height: 85.0 },
    PylonAnchor { id: "far_ne1", world_pos: [638.0, 718.0, 91.0], yaw_deg: -38.0, crown_height: 85.0 },
    PylonAnchor { id: "far_ne2", world_pos: [720.0, 782.0, 91.0], yaw_deg: -32.0, crown_height: 85.0 },
];

/// Verified retail KOTOR II `chitin.key` (`sounds.bif`) distant Chaos Waste thunder & rumble WAVs.
pub const CHAOS_WASTE_THUNDER_WAVS: &[&str] = &[
    "as_wt_thunderds1",
    "as_wt_thunderds2",
    "amb_rumble_01",
    "amb_rumble_02",
];

/// Definition of one exterior Chaos Waste lightning strike zone strictly OUTSIDE the Restoration Shields.
#[derive(Clone, Copy, Debug)]
pub struct ChaosLightningAnchor {
    pub id: &'static str,
    /// World-space `[x, y, z_ground]` of the distant strike strictly outside the shield perimeter.
    pub world_pos: [f32; 3],
    /// Facing yaw (degrees) orienting the forked lightning bolt toward the Restoration Zone valley.
    pub yaw_deg: f32,
    /// Strike height (metres) rising into the turbulent exterior red-dust storm ceiling.
    pub bolt_height: f32,
    /// Natural irregular repeat period (seconds, 6.4..11.1 s).
    pub period_s: f32,
    /// Initial staggered phase offset (seconds).
    pub phase_s: f32,
    /// Verified retail thunder WAV index into [`CHAOS_WASTE_THUNDER_WAVS`].
    pub thunder_idx: usize,
    /// Soft distant 2D thunder playback volume (`0..=127`).
    pub thunder_volume: u8,
}

/// 6 exterior Chaos Waste lightning strike sites strictly beyond the West, South-West, South,
/// South-East, and East Restoration Shield walls (`>= 180 m` outside the playable valley!).
pub const TELOS_231_CHAOS_LIGHTNING_SITES: &[ChaosLightningAnchor] = &[
    ChaosLightningAnchor {
        id: "west_storm_north",
        world_pos: [-110.0, 265.0, 118.0],
        yaw_deg: 90.0,
        bolt_height: 295.0,
        period_s: 7.4,
        phase_s: 1.6,
        thunder_idx: 0,
        thunder_volume: 54,
    },
    ChaosLightningAnchor {
        id: "west_storm_south",
        world_pos: [-95.0, -75.0, 118.0],
        yaw_deg: 72.0,
        bolt_height: 310.0,
        period_s: 9.1,
        phase_s: 4.2,
        thunder_idx: 1,
        thunder_volume: 48,
    },
    ChaosLightningAnchor {
        id: "southwest_waste",
        world_pos: [25.0, -295.0, 118.0],
        yaw_deg: 36.0,
        bolt_height: 325.0,
        period_s: 10.6,
        phase_s: 6.8,
        thunder_idx: 2,
        thunder_volume: 44,
    },
    ChaosLightningAnchor {
        id: "south_acid_basin",
        world_pos: [355.0, -245.0, 116.0],
        yaw_deg: 0.0,
        bolt_height: 300.0,
        period_s: 8.3,
        phase_s: 2.9,
        thunder_idx: 3,
        thunder_volume: 50,
    },
    ChaosLightningAnchor {
        id: "southeast_waste",
        world_pos: [760.0, -110.0, 118.0],
        yaw_deg: -48.0,
        bolt_height: 320.0,
        period_s: 11.1,
        phase_s: 8.5,
        thunder_idx: 0,
        thunder_volume: 42,
    },
    ChaosLightningAnchor {
        id: "east_slag_ridge",
        world_pos: [810.0, 290.0, 116.0],
        yaw_deg: -85.0,
        bolt_height: 290.0,
        period_s: 6.8,
        phase_s: 5.1,
        thunder_idx: 1,
        thunder_volume: 46,
    },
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

/// Live runtime handle for one exterior Chaos Waste lightning bolt & its accompanying storm-cloud
/// sheet flash strictly outside the Restoration Shields.
#[derive(Clone, Debug)]
pub struct ChaosLightningBoltState {
    pub id: &'static str,
    pub bolt_inst_idx: usize,
    pub bolt_item_idx: usize,
    pub flash_inst_idx: usize,
    pub flash_item_idx: usize,
    pub period_s: f32,
    pub phase_s: f32,
    pub thunder_wav: &'static str,
    pub thunder_volume: u8,
    /// Last strike cycle index for which distant thunder was emitted (`Cell` preserves `&self`!).
    pub last_thunder_cycle: Cell<u32>,
}

/// Live runtime state returned by [`apply_telos_surface_sky_and_shields`] and stepped each frame
/// by [`update_restoration_shields`].
#[derive(Clone, Debug, Default)]
pub struct RestorationShieldState {
    pub module: String,
    pub sky_swapped: bool,
    pub canopy_beams_added: usize,
    pub horizon_walls_added: usize,
    pub chaos_storm_curtains_added: usize,
    pub sun_shafts_added: usize,
    pub beacons: Vec<ShieldBeaconPulse>,
    pub chaos_lightning: Vec<ChaosLightningBoltState>,
}

/// Returns `true` strictly for Telos IV Surface Restoration Zone exterior modules (`231tel`, `233tel`).
/// Strictly excludes subterranean `232tel`, Citadel Station (`201tel`..`225tel`), Polar Plateau (`261tel`),
/// and R4 swoop track (`211tel`).
pub fn is_telos_surface_exterior_module(module: &str) -> bool {
    matches!(module.trim().to_ascii_lowercase().as_str(), "231tel" | "233tel")
}

/// Evaluates a realistic double-strike forked lightning flash envelope `(bolt_intensity, cloud_flash, cycle_id)`
/// at `time_s` for an exterior Chaos Waste strike site:
/// - `0.00..0.11 s` : razor-sharp primary bolt strike (`bolt = 1.0`, `cloud = 0.85`)
/// - `0.11..0.17 s` : brief ionization dip (`bolt = 0.18`, `cloud = 0.45`)
/// - `0.17..0.27 s` : crisp secondary re-strike (`bolt = 0.82`, `cloud = 0.72`)
/// - `0.27..0.62 s` : violent crimson-violet storm cloud afterglow fade (`bolt -> 0`, `cloud -> 0`)
/// - `0.62..period` : completely dark/hidden (`(0.0, 0.0)`) until the next strike!
pub fn eval_chaos_lightning_flash(time_s: f32, period_s: f32, phase_s: f32) -> (f32, f32, u32) {
    let p = period_s.max(2.0);
    let shifted = (time_s + phase_s).max(0.0);
    let cycle = (shifted / p).floor() as u32;
    let local_t = shifted - (cycle as f32) * p;
    if local_t >= 0.64 {
        return (0.0, 0.0, cycle);
    }
    let primary = (-((local_t - 0.045) / 0.042).powi(2)).exp();
    let restrike = 0.84 * (-((local_t - 0.215) / 0.038).powi(2)).exp();
    let bolt = (primary.max(restrike)).clamp(0.0, 1.0);
    let afterglow = if local_t > 0.03 {
        ((-((local_t - 0.06) / 0.24)).exp() * 0.68).clamp(0.0, 0.78)
    } else {
        (local_t / 0.03) * 0.68
    };
    let cloud = (bolt * 0.82).max(afterglow).clamp(0.0, 0.88);
    (bolt, cloud, cycle)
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
/// `u = 0..1` and gentle end tapers -- eliminating detached wing-fin half-arcs!
fn build_canopy_arc_texture() -> Rc<LoadedTexture> {
    const W: u32 = 128;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W as usize) * (H as usize) * 4];
    for y in 0..H as usize {
        let v = 1.0 - (y as f32 + 0.5) / (H as f32);
        let end_fade = (v / 0.10).clamp(0.0, 1.0) * ((1.0 - v) / 0.10).clamp(0.0, 1.0);
        let end_fade = end_fade * end_fade * (3.0 - 2.0 * end_fade);
        let pulse = 0.74 + 0.26 * (0.5 + 0.5 * (v * TAU * 6.0).sin());
        for x in 0..W as usize {
            let u = (x as f32 + 0.5) / (W as f32);
            let u_dist = (u - 0.5).abs() * 2.0;
            let edge_u = ((1.0 - u_dist) / 0.38).clamp(0.0, 1.0);
            let edge_u = edge_u * edge_u * (3.0 - 2.0 * edge_u);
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

/// Synthesizes a colossal horizon-receding translucent hex-and-pillar Restoration Shield wall
/// texture (`u = 0` near outer pylon -> `u = 1` vanishing smoothly into infinity at the horizon!).
fn build_horizon_shield_wall_texture() -> Rc<LoadedTexture> {
    const W: u32 = 256;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W as usize) * (H as usize) * 4];
    for y in 0..H as usize {
        // v = 0 at ground, v = 1 at upper sky (PNG row 0 is top v = 1)
        let v = 1.0 - (y as f32 + 0.5) / (H as f32);
        let top_t = ((0.78 - v) / 0.62).clamp(0.0, 1.0);
        let top_fade = (top_t * top_t * (3.0 - 2.0 * top_t)).powf(1.65);
        let bot_t = (v / 0.06).clamp(0.0, 1.0);
        let bot_fade = bot_t * bot_t * (3.0 - 2.0 * bot_t);
        let scan = (0.5 + 0.5 * (v * TAU * 18.0).sin()).powi(4);
        for x in 0..W as usize {
            let u = (x as f32 + 0.5) / (W as f32);
            // Smooth join at near pylon (`u=0..0.06`) + graceful atmospheric fade toward infinity (`u -> 1`)
            let near_fade = (u / 0.05).clamp(0.0, 1.0);
            let near_fade = near_fade * near_fade * (3.0 - 2.0 * near_fade);
            let far_fade = ((1.0 - u) / 0.82).clamp(0.0, 1.0).powf(1.35);
            // Perspective-spaced distant shield pylon beam columns marching toward the horizon!
            let u_persp = u.powf(0.72) * 10.0;
            let col_beam = (0.5 + 0.5 * (u_persp * TAU).cos()).powi(16);
            // Subtle hex-grid shimmer across the receding barrier
            let hex_a = (0.5 + 0.5 * ((u * 26.0 + v * 12.0) * TAU).sin()).powi(6);
            let hex_b = (0.5 + 0.5 * ((u * 26.0 - v * 12.0) * TAU).sin()).powi(6);
            let lattice = (hex_a.max(hex_b)) * 0.55;
            let alpha = ((0.06 + 0.28 * col_beam + 0.14 * lattice + 0.08 * scan)
                * top_fade
                * bot_fade
                * near_fade
                * far_fade)
                .clamp(0.0, 0.42);
            let r = (0.14 + 0.24 * col_beam + 0.14 * scan) * alpha;
            let g = (0.54 + 0.16 * col_beam + 0.10 * lattice) * alpha;
            let b = (0.64 + 0.12 * col_beam + 0.08 * lattice) * alpha;
            let idx = (y * W as usize + x) * 4;
            rgba[idx] = (r * 255.0).round().clamp(0.0, 176.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 184.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 192.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_tel_surf_horizon_wall_proc", W, H, rgba))
}

/// Deterministic smooth tileable hash-noise in `[0, 1]` for procedural Chaos Waste storm textures.
fn tile_fbm_2d(u: f32, v: f32, px: f32, py: f32, seed: u32) -> f32 {
    fn h2(ix: i32, iy: i32, s: u32) -> f32 {
        let mut n = (ix as u32)
            .wrapping_mul(374761393)
            .wrapping_add((iy as u32).wrapping_mul(668265263))
            .wrapping_add(s.wrapping_mul(1274126177));
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        n ^= n >> 16;
        (n & 0x00FF_FFFF) as f32 / 16777216.0
    }
    fn sample(u: f32, v: f32, fx: i32, fy: i32, s: u32) -> f32 {
        let x = u * fx as f32;
        let y = v * fy as f32;
        let x0 = x.floor() as i32;
        let y0 = y.floor() as i32;
        let dx = x - x0 as f32;
        let dy = y - y0 as f32;
        let sx = dx * dx * (3.0 - 2.0 * dx);
        let sy = dy * dy * (3.0 - 2.0 * dy);
        let i0 = x0.rem_euclid(fx);
        let i1 = (x0 + 1).rem_euclid(fx);
        let j0 = y0.rem_euclid(fy);
        let j1 = (y0 + 1).rem_euclid(fy);
        let a = h2(i0, j0, s);
        let b = h2(i1, j0, s);
        let c = h2(i0, j1, s);
        let d = h2(i1, j1, s);
        (a * (1.0 - sx) + b * sx) * (1.0 - sy) + (c * (1.0 - sx) + d * sx) * sy
    }
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut fx = px.max(2.0) as i32;
    let mut fy = py.max(2.0) as i32;
    for o in 0..4u32 {
        sum += sample(u, v, fx, fy, seed + o * 71) * amp;
        norm += amp;
        fx *= 2;
        fy *= 2;
        amp *= 0.5;
    }
    sum / norm.max(1e-6)
}

/// Synthesizes a turbulent exterior Chaos Waste storm curtain texture -- either violent rust-red
/// dust (`is_acid = false`) or sickly yellow-green sulfuric acid haze (`is_acid = true`), smoothly
/// faded to `alpha = 0` at top, bottom, and BOTH horizontal ends (`u in 0..0.15, 0.85..1.0`) so
/// curtains never exhibit a vertical knife-edge cutoff over open ocean or sky!
fn build_chaos_storm_texture(name: &str, is_acid: bool) -> Rc<LoadedTexture> {
    const W: u32 = 256;
    const H: u32 = 128;
    let mut rgba = vec![0u8; (W as usize) * (H as usize) * 4];
    for y in 0..H as usize {
        let v = 1.0 - (y as f32 + 0.5) / (H as f32);
        let top_cut = if is_acid { 0.58 } else { 0.80 };
        let top_t = ((top_cut - v) / (top_cut * 0.72)).clamp(0.0, 1.0);
        let top_fade = (top_t * top_t * (3.0 - 2.0 * top_t)).powf(1.55);
        let bot_t = (v / 0.10).clamp(0.0, 1.0);
        let bot_fade = bot_t * bot_t * (3.0 - 2.0 * bot_t);
        for x in 0..W as usize {
            let u = (x as f32 + 0.5) / (W as f32);
            let left_t = (u / 0.15).clamp(0.0, 1.0);
            let right_t = ((1.0 - u) / 0.15).clamp(0.0, 1.0);
            let end_fade = (left_t * left_t * (3.0 - 2.0 * left_t))
                * (right_t * right_t * (3.0 - 2.0 * right_t));
            let seed = if is_acid { 23941 } else { 23857 };
            let w1 = tile_fbm_2d(u, v, 5.0, 3.0, seed);
            let w2 = tile_fbm_2d((u + w1 * 0.18).rem_euclid(1.0), (v + w1 * 0.10).clamp(0.0, 0.999), 8.0, 4.0, seed + 17);
            let billow = ((w2 - 0.30) * 2.4).clamp(0.0, 1.0);
            let billow = billow * billow * (3.0 - 2.0 * billow);
            let alpha = (billow * top_fade * bot_fade * end_fade * if is_acid { 0.44 } else { 0.62 }).clamp(0.0, 0.66);
            let (r, g, b) = if is_acid {
                (
                    (0.38 + 0.24 * w1),
                    (0.48 + 0.20 * w2),
                    (0.08 + 0.08 * w1),
                )
            } else {
                (
                    (0.42 + 0.26 * w2),
                    (0.15 + 0.11 * w2),
                    (0.08 + 0.05 * w1),
                )
            };
            let idx = (y * W as usize + x) * 4;
            rgba[idx] = (r * 255.0).round().clamp(0.0, 186.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 180.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 160.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, W, H, rgba))
}

/// Synthesizes a razor-crisp procedural forked exterior Chaos Waste lightning bolt texture
/// (jagged incandescent main trunk + 3 branching forks + electric violet-amber corona, bloom-safe `<= 204`).
fn build_chaos_lightning_bolt_texture() -> Rc<LoadedTexture> {
    const W: u32 = 128;
    const H: u32 = 256;
    let mut rgba = vec![0u8; (W as usize) * (H as usize) * 4];
    // Deterministic jagged main trunk control points from top (`v=0.96`) down to ground (`v=0.04`)
    let trunk: &[(f32, f32)] = &[
        (0.52, 0.96), (0.47, 0.86), (0.56, 0.76), (0.44, 0.64),
        (0.53, 0.52), (0.46, 0.40), (0.58, 0.28), (0.48, 0.16), (0.51, 0.04),
    ];
    let branches: &[&[(f32, f32)]] = &[
        &[(0.56, 0.76), (0.68, 0.67), (0.76, 0.56), (0.81, 0.47)],
        &[(0.44, 0.64), (0.31, 0.54), (0.24, 0.42), (0.20, 0.34)],
        &[(0.53, 0.52), (0.65, 0.41), (0.72, 0.30)],
    ];
    fn seg_dist(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
        let vx = b.0 - a.0;
        let vy = b.1 - a.1;
        let l2 = vx * vx + vy * vy + 1e-8;
        let t = (((px - a.0) * vx + (py - a.1) * vy) / l2).clamp(0.0, 1.0);
        let dx = px - (a.0 + vx * t);
        let dy = py - (a.1 + vy * t);
        (dx * dx + dy * dy).sqrt()
    }

    for y in 0..H as usize {
        let v = 1.0 - (y as f32 + 0.5) / (H as f32);
        let env_v = (v / 0.06).clamp(0.0, 1.0) * ((1.0 - v) / 0.06).clamp(0.0, 1.0);
        for x in 0..W as usize {
            let u = (x as f32 + 0.5) / (W as f32);
            let mut d_main = 10.0f32;
            for seg in trunk.windows(2) {
                d_main = d_main.min(seg_dist(u, v, seg[0], seg[1]));
            }
            let mut d_branch = 10.0f32;
            for br in branches {
                for seg in br.windows(2) {
                    d_branch = d_branch.min(seg_dist(u, v, seg[0], seg[1]));
                }
            }
            let core_m = (-(d_main / 0.015).powi(2)).exp();
            let halo_m = (-(d_main / 0.065).powi(2)).exp() * 0.58;
            let core_b = (-(d_branch / 0.010).powi(2)).exp() * 0.72;
            let halo_b = (-(d_branch / 0.042).powi(2)).exp() * 0.34;
            let core = core_m.max(core_b);
            let halo = halo_m.max(halo_b);
            let edge_u = ((1.0 - (u - 0.5).abs() * 2.0) / 0.16).clamp(0.0, 1.0);
            let alpha = ((core * 0.92 + halo * 0.52) * env_v * edge_u).clamp(0.0, 0.95);
            // Electric white-amber core surrounded by violent crimson-violet wasteland discharge halo!
            let r = (0.76 * core + 0.68 * halo * (1.0 - core)).clamp(0.0, 0.79);
            let g = (0.75 * core + 0.32 * halo * (1.0 - core)).clamp(0.0, 0.78);
            let b = (0.72 * core + 0.62 * halo * (1.0 - core)).clamp(0.0, 0.78);
            let idx = (y * W as usize + x) * 4;
            rgba[idx] = (r * alpha * 255.0).round().clamp(0.0, 202.0) as u8;
            rgba[idx + 1] = (g * alpha * 255.0).round().clamp(0.0, 200.0) as u8;
            rgba[idx + 2] = (b * alpha * 255.0).round().clamp(0.0, 198.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_tel_surf_chaos_bolt_proc", W, H, rgba))
}

/// Synthesizes a broad silky radial storm-cloud sheet-flash glow texture illuminating the exterior
/// red-dust supercell behind each Chaos Waste lightning strike (zero hard quad edges!).
fn build_chaos_flash_texture() -> Rc<LoadedTexture> {
    const S: u32 = 128;
    let mut rgba = vec![0u8; (S as usize) * (S as usize) * 4];
    for y in 0..S as usize {
        let ny = ((y as f32 + 0.5) / S as f32 - 0.5) * 2.0;
        for x in 0..S as usize {
            let nx = ((x as f32 + 0.5) / S as f32 - 0.5) * 2.0;
            let r2 = nx * nx + ny * ny;
            let edge = ((1.0 - r2.sqrt()) / 0.35).clamp(0.0, 1.0);
            let edge = edge * edge * (3.0 - 2.0 * edge);
            let glow = (-r2 * 4.2).exp() * edge;
            let alpha = (glow * 0.58).clamp(0.0, 0.58);
            let idx = (y * S as usize + x) * 4;
            // Warm stormy crimson-gold/violet cloud sheet flash, strictly bloom-safe
            rgba[idx] = (0.76 * alpha * 255.0).round().clamp(0.0, 194.0) as u8;
            rgba[idx + 1] = (0.44 * alpha * 255.0).round().clamp(0.0, 178.0) as u8;
            rgba[idx + 2] = (0.58 * alpha * 255.0).round().clamp(0.0, 184.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture("__pr_tel_surf_chaos_flash_proc", S, S, rgba))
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
        let v = 1.0 - (y as f32 + 0.5) / (h as f32);
        let env_v = (v / 0.08).clamp(0.0, 1.0) * ((0.72 - v) / 0.56).clamp(0.0, 1.0).powf(1.65);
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
            rgba[idx] = (r * 255.0).round().clamp(0.0, 204.0) as u8;
            rgba[idx + 1] = (g * 255.0).round().clamp(0.0, 204.0) as u8;
            rgba[idx + 2] = (b * 255.0).round().clamp(0.0, 204.0) as u8;
            rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(make_rgba_loaded_texture(name, w, h, rgba))
}

/// Builds a crossed 3-vane volumetric sky-piercing beam mesh rising vertically from `z0` to `z1`.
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

/// Builds a vertical horizon-stretching or storm-curtain wall strip spanning from `p0` to `p1`
/// with height `height`, optional outward bow, and upright UVs (`u: 0..u_tiles`, `v: 1(bot)..0(top)`).
fn build_vertical_wall_strip(
    p0: Vec3,
    p1: Vec3,
    height: f32,
    u_segs: usize,
    u_tiles: f32,
) -> Geometry {
    let mut positions = Vec::with_capacity((u_segs + 1) * 2);
    let mut normals = Vec::with_capacity((u_segs + 1) * 2);
    let mut uv0 = Vec::with_capacity((u_segs + 1) * 2);
    let mut indices = Vec::with_capacity(u_segs * 6);

    let span = p1 - p0;
    let horiz = Vec3::new(span.x, span.y, 0.0).normalize_or_zero();
    let n = Vec3::new(-horiz.y, horiz.x, 0.0).to_array();

    for i in 0..=u_segs {
        let t = i as f32 / u_segs as f32;
        let base = p0.lerp(p1, t);
        positions.push(base.to_array());
        positions.push((base + Vec3::Z * height).to_array());
        normals.push(n);
        normals.push(n);
        let u = t * u_tiles;
        uv0.push([u, 1.0]);
        uv0.push([u, 0.0]);
    }
    for i in 0..u_segs as u32 {
        let a = i * 2;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        indices.extend_from_slice(&[a, c, d, a, d, b]);
    }

    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

/// Builds a crossed 2-plane vertical billboard mesh for a jagged exterior lightning bolt or cloud flash.
fn build_crossed_quad_geometry(width: f32, z0: f32, z1: f32) -> Geometry {
    let hw = width * 0.5;
    let mut positions = Vec::with_capacity(8);
    let mut normals = Vec::with_capacity(8);
    let mut uv0 = Vec::with_capacity(8);
    let mut indices = Vec::with_capacity(12);

    for k in 0..2 {
        let ang = (k as f32) * (PI * 0.5);
        let (ca, sa) = (ang.cos(), ang.sin());
        let n = [-sa, ca, 0.0];
        let b = positions.len() as u32;
        positions.push([-hw * ca, -hw * sa, z0]);
        positions.push([hw * ca, hw * sa, z0]);
        positions.push([hw * ca, hw * sa, z1]);
        positions.push([-hw * ca, -hw * sa, z1]);
        for _ in 0..4 {
            normals.push(n);
        }
        uv0.push([0.0, 1.0]);
        uv0.push([1.0, 1.0]);
        uv0.push([1.0, 0.0]);
        uv0.push([0.0, 0.0]);
        indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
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

fn synthetic_placed(name: &str, position: [f32; 3], facing: f32) -> Placed {
    Placed {
        kind: ObjectKind::Room,
        object: None,
        model: name.to_string(),
        position,
        facing,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template: name.to_string(),
    }
}

/// Applies the bespoke 4K radiant Telos Surface sky dome (with exterior Chaos Waste divide),
/// horizon-extending Restoration Shield walls & canopy beams, swirling exterior red-dust & acid
/// storm walls, periodic exterior forked lightning bolts, golden coastal sun shafts, and cliff
/// bounce beacons onto `scene` for `231tel` (and sky + sun shafts on `233tel`).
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

    // 1. Upgrade `__pr_sky_dome` directly to our bespoke 4K radiant golden-sun + Chaos Waste divide sky dome!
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

    // 2. High-altitude Restoration Shield canopy beams, horizon-extending walls & exterior Chaos Waste (`231tel`)
    if module == "231tel" {
        // Silence orphaned vanilla `231telD` additive `Water_misty*` pylon-base mist emitters AND
        // any non-bird `231telSB` vanilla force-wall glow emitters IN PLACE (never `retain`/`remove`
        // from `scene.emitters`, preserving all `SceneInstance::chunk_of` indices per #124!).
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
                let near_pylon = TELOS_231_PERIMETER_PYLONS
                    .iter()
                    .chain(TELOS_231_HORIZON_PYLONS.iter())
                    .any(|p| {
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

        // 2a. Colossal vertical stratospheric energy plumes rising above core perimeter pylons
        let plume_geom = build_crossed_beam_geometry(0.0, 385.0, 14.0, 74.0);
        for (idx, pylon) in TELOS_231_PERIMETER_PYLONS.iter().enumerate() {
            let name = format!("__pr_tel_surf_canopy_beam_{}", pylon.id);
            let placed = synthetic_placed(
                &name,
                [
                    pylon.world_pos[0],
                    pylon.world_pos[1],
                    pylon.world_pos[2] + pylon.crown_height,
                ],
                pylon.yaw_deg.to_radians(),
            );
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
                linear_uv_scroll: Some([0.014, 0.0]),
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item(&name, placed, plume_geom.clone(), mat, false, true, false);
            state.canopy_beams_added += 1;
        }

        // 2b. High-altitude sweeping stratospheric harmonic arcs linking consecutive core pylon crowns
        let arc_tex = build_canopy_arc_texture();
        for idx in 0..TELOS_231_PERIMETER_PYLONS.len().saturating_sub(1) {
            let a = &TELOS_231_PERIMETER_PYLONS[idx];
            let b = &TELOS_231_PERIMETER_PYLONS[idx + 1];
            let pa = Vec3::new(a.world_pos[0], a.world_pos[1], a.world_pos[2] + a.crown_height + 26.0);
            let pb = Vec3::new(b.world_pos[0], b.world_pos[1], b.world_pos[2] + b.crown_height + 26.0);
            let mid = (pa + pb) * 0.5;
            let arc_geom = build_canopy_arc_geometry(pa - mid, pb - mid, 68.0, 9.5);
            let name = format!("__pr_tel_surf_canopy_arc_{idx}");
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
                linear_uv_scroll: Some([0.010, 0.0]),
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item(&name, synthetic_placed(&name, mid.to_array(), 0.0), arc_geom, mat, false, true, false);
            state.canopy_beams_added += 1;
        }

        // 2c. 4 Colossal Horizon-Extending Continental Restoration Shield Walls (`1,250 m` long x `410 m` tall!)
        //     Extends straight from our outer pylons toward SW, NW, NE, and SE so the barrier visually
        //     runs to infinity along the horizon instead of stopping abruptly!
        let horizon_wall_tex = build_horizon_shield_wall_texture();
        let horizon_runs: &[(&str, Vec3, Vec3)] = &[
            // SW arm extending south-southwest along West cliff line (`X = 200.5`) from West_S4
            ("sw", Vec3::new(200.5, -340.0, 114.0), Vec3::new(140.0, -1580.0, 108.0)),
            // NW arm extending north-west from Far_NW2 into the far coastal horizon
            ("nw", Vec3::new(72.0, 540.0, 91.0), Vec3::new(-950.0, 1360.0, 91.0)),
            // NE arm extending north-east from Far_NE2 along the far sea horizon
            ("ne", Vec3::new(720.0, 782.0, 91.0), Vec3::new(1760.0, 1410.0, 91.0)),
            // SE arm extending south-southeast from East_S2 into the far eastern Chaos Waste
            ("se", Vec3::new(585.0, -40.0, 114.0), Vec3::new(980.0, -1240.0, 108.0)),
        ];
        for (idx, &(tag, p0, p1)) in horizon_runs.iter().enumerate() {
            let mid = (p0 + p1) * 0.5;
            let geom = build_vertical_wall_strip(p0 - mid, p1 - mid, 410.0, 16, 1.0);
            let name = format!("__pr_tel_surf_horizon_wall_{tag}");
            let mat = Material {
                diffuse_texture: Some(horizon_wall_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                alpha: 0.62,
                background: false,
                two_sided: true,
                uv_pulse_hz: 0.16 + (idx as f32) * 0.04,
                neon_emissive_boost: 0.60,
                linear_uv_scroll: Some([0.0, 0.0]),
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item(&name, synthetic_placed(&name, mid.to_array(), 0.0), geom, mat, false, true, false);
            state.horizon_walls_added += 1;
        }

        // 2d. Violent Swirling Exterior Chaos Waste Red-Dust & Sulfuric Acid Storm Curtains
        //     STRICTLY OUTSIDE the Restoration Shield perimeter (West X<=140, South Y<=-22, East X>=620)!
        //     Horizontally sheared live via `linear_uv_scroll` so turbulent red dust roils outside
        //     while the sunlit emerald Restoration Zone inside stays 100% calm and clear!
        let dust_tex = build_chaos_storm_texture("__pr_tel_surf_chaos_dust_proc", false);
        let acid_tex = build_chaos_storm_texture("__pr_tel_surf_chaos_acid_proc", true);
        let storm_walls: &[(&str, Vec3, Vec3, f32, f32, f32, bool)] = &[
            // (tag, p0, p1, height, u_tiles, pulse_hz, is_acid)
            // Trimmed strictly behind the West/South/East Chaos Waste ridges (`u_tiles = 1.0` so
            // horizontal `end_fade` dissolves cleanly at both curtain ends, never jutting over open ocean!).
            ("dust_west",  Vec3::new(112.0, -320.0, 108.0), Vec3::new(112.0, 330.0, 108.0),  235.0, 1.0,  0.16, false),
            ("acid_west",  Vec3::new(72.0,  -260.0, 104.0), Vec3::new(72.0,  310.0, 104.0),  125.0, 1.0,  0.14, true),
            ("dust_south", Vec3::new(95.0,  -36.0,  108.0), Vec3::new(620.0, -36.0, 108.0),  235.0, 1.0,  0.16, false),
            ("acid_south", Vec3::new(125.0, -76.0,  104.0), Vec3::new(585.0, -76.0, 104.0),  120.0, 1.0,  0.14, true),
            ("dust_east",  Vec3::new(668.0, -160.0, 108.0), Vec3::new(668.0, 430.0, 108.0),  235.0, 1.0,  0.16, false),
            ("acid_east",  Vec3::new(696.0, -110.0, 104.0), Vec3::new(696.0, 405.0, 104.0),  120.0, 1.0,  0.14, true),
        ];
        for &(tag, p0, p1, h, u_tiles, pulse_hz, is_acid) in storm_walls {
            let mid = (p0 + p1) * 0.5;
            let geom = build_vertical_wall_strip(p0 - mid, p1 - mid, h, 12, u_tiles);
            let name = format!("__pr_tel_surf_chaos_{tag}");
            let mat = Material {
                diffuse_texture: Some(if is_acid { acid_tex.clone() } else { dust_tex.clone() }),
                blending: Blend::Normal,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                alpha: if is_acid { 0.62 } else { 0.78 },
                background: false,
                two_sided: true,
                uv_pulse_hz: pulse_hz,
                neon_emissive_boost: if is_acid { 0.68 } else { 0.64 },
                linear_uv_scroll: None,
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item(&name, synthetic_placed(&name, mid.to_array(), 0.0), geom, mat, false, true, false);
            state.chaos_storm_curtains_added += 1;
        }

        // 2e. 6 Periodic Forked Chaos Waste Lightning Bolts + Storm-Cloud Sheet Flashes
        //     STRICTLY OUTSIDE the Restoration Shields (`update_restoration_shields` drives crisp
        //     double-strike flashes every 6.8..11.1 s + distant verified retail thunder WAVs!).
        let bolt_tex = build_chaos_lightning_bolt_texture();
        let flash_tex = build_chaos_flash_texture();
        for site in TELOS_231_CHAOS_LIGHTNING_SITES {
            let bolt_name = format!("__pr_tel_surf_chaos_bolt_{}", site.id);
            let bolt_geom = build_crossed_quad_geometry(92.0, 0.0, site.bolt_height);
            let bolt_mat = Material {
                diffuse_texture: Some(bolt_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                alpha: 0.0,
                background: false,
                two_sided: true,
                uv_pulse_hz: 0.0,
                neon_emissive_boost: 0.78,
                linear_uv_scroll: None,
                receive_sun_shadow: false,
                ..Default::default()
            };
            let bolt_item_idx = scene.items.len();
            let bolt_inst_idx = scene.add_synthetic_item(
                &bolt_name,
                synthetic_placed(&bolt_name, site.world_pos, site.yaw_deg.to_radians()),
                bolt_geom,
                bolt_mat,
                false,
                true,
                false,
            );
            scene.instances[bolt_inst_idx].hidden = true;

            let flash_name = format!("__pr_tel_surf_chaos_flash_{}", site.id);
            let flash_geom = build_crossed_quad_geometry(280.0, site.bolt_height * 0.28, site.bolt_height * 1.15);
            let flash_mat = Material {
                diffuse_texture: Some(flash_tex.clone()),
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                alpha: 0.0,
                background: false,
                two_sided: true,
                uv_pulse_hz: 0.0,
                neon_emissive_boost: 0.68,
                linear_uv_scroll: None,
                receive_sun_shadow: false,
                ..Default::default()
            };
            let flash_item_idx = scene.items.len();
            let flash_inst_idx = scene.add_synthetic_item(
                &flash_name,
                synthetic_placed(&flash_name, site.world_pos, site.yaw_deg.to_radians()),
                flash_geom,
                flash_mat,
                false,
                true,
                false,
            );
            scene.instances[flash_inst_idx].hidden = true;

            state.chaos_lightning.push(ChaosLightningBoltState {
                id: site.id,
                bolt_inst_idx,
                bolt_item_idx,
                flash_inst_idx,
                flash_item_idx,
                period_s: site.period_s,
                phase_s: site.phase_s,
                thunder_wav: CHAOS_WASTE_THUNDER_WAVS[site.thunder_idx % CHAOS_WASTE_THUNDER_WAVS.len()],
                thunder_volume: site.thunder_volume,
                last_thunder_cycle: Cell::new(u32::MAX),
            });
        }

        // 2f. Localized pulsing cyan-emerald cliff-edge pylon bounce lights (strictly bloom-safe)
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
            ([262.0, 265.0, 108.0], 210.0, 28.0, 14.0),
            ([330.0, 320.0, 94.0],  240.0, 34.0, 18.0),
            ([385.0, 355.0, 94.0],  260.0, 38.0, 20.0),
            ([445.0, 310.0, 96.0],  230.0, 32.0, 16.0),
            ([355.0, 215.0, 94.0],  200.0, 26.0, 14.0),
        ]
    } else {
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
        scene.add_synthetic_item(&name, synthetic_placed(&name, pos, 0.0), geom, mat, false, true, false);
        state.sun_shafts_added += 1;
    }

    state
}

/// Steps rhythmic cliff-edge Restoration Shield bounce beacons AND periodic distant Chaos Waste
/// forked lightning strikes + storm-cloud flashes + subtle delayed distant thunder (`chitin.key` WAVs).
/// Preserves `&RestorationShieldState` signature 100% for zero-friction `scene.rs` integration!
pub fn update_restoration_shields(state: &RestorationShieldState, scene: &mut Scene, time_s: f32) {
    for b in &state.beacons {
        if let Some(light) = scene.lights.get_mut(b.light_idx) {
            let wave = (time_s * b.pulse_hz * TAU + b.phase_rad).sin();
            let gain = (0.28 * (1.0 + b.depth * wave)).clamp(0.12, 0.42);
            light.colour = b.base_colour * gain;
            light.plain = b.base_colour;
            light.radius = b.base_radius * (1.0 + 0.06 * wave);
        }
    }

    for strike in &state.chaos_lightning {
        let (bolt_i, cloud_i, cycle) =
            eval_chaos_lightning_flash(time_s, strike.period_s, strike.phase_s);
        let bolt_vis = bolt_i >= 0.03;
        let cloud_vis = cloud_i >= 0.02;

        if let Some(inst) = scene.instances.get_mut(strike.bolt_inst_idx) {
            inst.hidden = !bolt_vis;
        }
        if let Some(item) = scene.items.get_mut(strike.bolt_item_idx) {
            item.material.alpha = (bolt_i * 0.92).clamp(0.0, 0.92);
            item.material.neon_emissive_boost = (0.20 + bolt_i * 0.60).clamp(0.20, 0.80);
        }
        if let Some(inst) = scene.instances.get_mut(strike.flash_inst_idx) {
            inst.hidden = !cloud_vis;
        }
        if let Some(item) = scene.items.get_mut(strike.flash_item_idx) {
            item.material.alpha = (cloud_i * 0.62).clamp(0.0, 0.62);
            item.material.neon_emissive_boost = (0.18 + cloud_i * 0.52).clamp(0.18, 0.72);
        }

        // Delayed subtle distant wasteland thunder (~0.85 s sound propagation delay after flash!)
        let (_, _, thunder_cycle) =
            eval_chaos_lightning_flash((time_s - 0.85).max(0.0), strike.period_s, strike.phase_s);
        let local_delayed = ((time_s - 0.85).max(0.0) + strike.phase_s) % strike.period_s.max(2.0);
        if time_s > 0.90
            && local_delayed < 0.30
            && strike.last_thunder_cycle.get() != thunder_cycle
        {
            strike.last_thunder_cycle.set(thunder_cycle);
            crate::sound_calls::push(crate::sound_calls::Call::OneShot2d {
                sound: strike.thunder_wav.to_string(),
                group: crate::weather::THUNDER_GROUP,
                volume: strike.thunder_volume,
            });
        }
        let _ = cycle;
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
    fn perimeter_and_horizon_pylons_stay_clear_of_all_231tel_playable_walkmesh_bounds() {
        assert_eq!(TELOS_231_PERIMETER_PYLONS.len(), 12);
        assert_eq!(TELOS_231_HORIZON_PYLONS.len(), 17);
        assert!(
            TELOS_231_HORIZON_PYLONS.iter().any(|p| p.id == "east_01b"),
            "east_01b must bridge E1 -> E2 with zero gap"
        );
        const PYLON_FOOTPRINT_RADIUS: f32 = 11.2;
        for p in TELOS_231_PERIMETER_PYLONS
            .iter()
            .chain(TELOS_231_HORIZON_PYLONS.iter())
        {
            let [x, y, z] = p.world_pos;
            assert!(z >= 90.0 && z <= 130.0, "{}: unexpected base Z {z}", p.id);
            assert!(p.crown_height >= 80.0, "{}: crown must tower skyward", p.id);
            // Playable 231tel walkmesh (from @scout #21/#22):
            //   231telA/B/C/D/E strictly live inside X in [215.0..493.3], Y in [113.5..324.9]!
            let clear_west = x + PYLON_FOOTPRINT_RADIUS <= 214.0;
            let clear_south = y + PYLON_FOOTPRINT_RADIUS <= 100.0;
            let clear_north = y - PYLON_FOOTPRINT_RADIUS >= 340.0;
            let clear_east = x - PYLON_FOOTPRINT_RADIUS >= 520.0;
            assert!(
                clear_west || clear_south || clear_north || clear_east,
                "pylon {} at ({x}, {y}) intrudes on playable 231tel walkmesh!",
                p.id
            );
        }
    }

    #[test]
    fn chaos_waste_lightning_sites_are_strictly_outside_shield_perimeter_and_flash_periodically() {
        assert_eq!(TELOS_231_CHAOS_LIGHTNING_SITES.len(), 6);
        for site in TELOS_231_CHAOS_LIGHTNING_SITES {
            let [x, y, _] = site.world_pos;
            // Must sit far OUTSIDE the entire shield perimeter (`X in [200..565], Y in [42..735]`)!
            let outside_west = x <= 140.0;
            let outside_south = y <= -30.0;
            let outside_east = x >= 620.0;
            assert!(
                outside_west || outside_south || outside_east,
                "lightning site {} at ({x}, {y}) must remain strictly outside shields!",
                site.id
            );
            assert!(site.period_s >= 5.0 && site.period_s <= 12.0);
            assert!(site.thunder_volume >= 30 && site.thunder_volume <= 70);
            let wav = CHAOS_WASTE_THUNDER_WAVS[site.thunder_idx % CHAOS_WASTE_THUNDER_WAVS.len()];
            assert!(
                matches!(wav, "as_wt_thunderds1" | "as_wt_thunderds2" | "amb_rumble_01" | "amb_rumble_02"),
                "thunder WAV {wav} must be a verified retail chitin.key asset"
            );
        }

        // Verify double-strike flash envelope peaks sharply, decays smoothly, then goes fully dark
        let (b_peak, c_peak, _) = eval_chaos_lightning_flash(0.045, 8.0, 0.0);
        assert!(b_peak > 0.90 && c_peak > 0.70, "primary flash must peak cleanly");
        let (b_restrike, _, _) = eval_chaos_lightning_flash(0.215, 8.0, 0.0);
        assert!(b_restrike > 0.75, "secondary re-strike must flicker cleanly");
        let (b_dark, c_dark, _) = eval_chaos_lightning_flash(3.5, 8.0, 0.0);
        assert_eq!(b_dark, 0.0);
        assert_eq!(c_dark, 0.0);
    }

    #[test]
    fn sky_swap_horizon_walls_chaos_waste_lightning_and_beacons_work_cleanly() {
        let mut scene = Scene::blank();
        scene.area_module = "231tel".to_string();
        scene.lighting.fog_colour = [0.38, 0.54, 0.64];

        let dummy_geom = build_crossed_beam_geometry(0.0, 10.0, 1.0, 1.0);
        scene.add_synthetic_item(
            "__pr_sky_dome",
            synthetic_placed("__pr_sky_dome", [350.0, 260.0, 100.0], 0.0),
            dummy_geom,
            Material::default(),
            true,
            true,
            false,
        );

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
            Some(dummy_sky),
            proc_ray,
        );
        assert_eq!(state.module, "231tel");
        assert!(state.sky_swapped, "__pr_sky_dome must receive bespoke Telos surface sky texture");
        assert_eq!(state.canopy_beams_added, 12 + 11);
        assert_eq!(state.horizon_walls_added, 4, "4 horizon-extending continental shield walls");
        assert_eq!(state.chaos_storm_curtains_added, 6, "3 exterior red-dust + 3 acid-mist walls");
        assert_eq!(state.chaos_lightning.len(), 6, "6 exterior forked lightning strike sites");
        assert_eq!(state.sun_shafts_added, 5);
        assert_eq!(state.beacons.len(), 3);

        // Verify bloom-safe ceilings & zero vertical scroll wrap on all shield/horizon/chaos meshes
        for item in &scene.items {
            if item.name.starts_with("__pr_tel_surf_") {
                assert!(item.material.two_sided);
                assert!(!item.material.receive_sun_shadow);
                assert!(
                    item.material.neon_emissive_boost <= 0.80,
                    "{} emissive boost {} exceeds bloom-safe cap",
                    item.name,
                    item.material.neon_emissive_boost
                );
                if let Some(scroll) = item.material.linear_uv_scroll {
                    assert_eq!(
                        scroll[1], 0.0,
                        "{} must keep vertical uv scroll 0.0 so top sky fade never wraps!",
                        item.name
                    );
                }
            }
        }

        // Verify lightning flashes become visible strictly during their strike window & hide between strikes!
        let s0 = &state.chaos_lightning[0]; // period=7.4, phase=1.6 -> strikes at t = 5.845 s!
        let t_strike = s0.period_s - s0.phase_s + 0.045;
        update_restoration_shields(&state, &mut scene, t_strike);
        assert!(!scene.instances[s0.bolt_inst_idx].hidden, "bolt must be visible at strike peak");
        assert!(scene.items[s0.bolt_item_idx].material.alpha > 0.75);
        assert!(!scene.instances[s0.flash_inst_idx].hidden, "storm-cloud flash must illuminate during strike");

        update_restoration_shields(&state, &mut scene, t_strike + 2.5);
        assert!(scene.instances[s0.bolt_inst_idx].hidden, "bolt must hide cleanly between strikes");
        assert!(scene.instances[s0.flash_inst_idx].hidden, "cloud flash must hide cleanly between strikes");

        // Verify rhythmic beacon pulsing modulates light color smoothly without blowout
        let idx = state.beacons[0].light_idx;
        update_restoration_shields(&state, &mut scene, 0.0);
        let c0 = scene.lights[idx].colour;
        update_restoration_shields(&state, &mut scene, 0.60);
        let c1 = scene.lights[idx].colour;
        assert!((c1 - c0).length() > 1e-3, "beacon light must breathe over time");
        assert!(c1.x.is_finite() && c1.y <= 0.45 && c1.z <= 0.50);
    }

    #[test]
    fn sun_shaft_geometry_aligns_with_telos_231_sun_direction() {
        let sun = Vec3::from(TELOS_231_SUN_DIRECTION).normalize();
        let geom = build_sun_shaft_geometry(sun, 200.0, 20.0, 10.0);
        assert_eq!(geom.positions.len(), 8);
        assert_eq!(geom.indices.len(), 12);
        let top_mid = (Vec3::from(geom.positions[2]) + Vec3::from(geom.positions[3])) * 0.5;
        assert!((top_mid - sun * 200.0).length() < 1e-3);
    }

    #[test]
    fn module_233tel_gets_sky_and_dynamic_sun_shafts_without_231tel_perimeter_pylons() {
        let mut scene = Scene::blank();
        scene.area_module = "233tel".to_string();
        let dummy_geom = build_crossed_beam_geometry(0.0, 10.0, 1.0, 1.0);
        scene.add_synthetic_item(
            "__pr_sky_dome",
            synthetic_placed("__pr_sky_dome", [512.0, 240.0, 108.0], 0.0),
            dummy_geom,
            Material::default(),
            true,
            true,
            false,
        );
        let dummy_sky = Rc::new(make_rgba_loaded_texture("__test_sky_233", 4, 2, vec![120, 160, 200, 255].repeat(8)));
        let proc_ray = build_procedural_beam_texture("__test_ray_233", 32, 64, [0.24, 0.72, 0.78], [0.78, 0.70, 0.36], true);

        let st = apply_telos_surface_sky_and_shields_inner(&mut scene, "233tel", Some(dummy_sky), proc_ray);
        assert_eq!(st.module, "233tel");
        assert!(st.sky_swapped);
        assert_eq!(st.canopy_beams_added, 0);
        assert_eq!(st.horizon_walls_added, 0);
        assert_eq!(st.chaos_lightning.len(), 0);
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
            let dummy_geom = build_crossed_beam_geometry(0.0, 1.0, 1.0, 1.0);
            let idx = scene.add_synthetic_item(
                model_name,
                synthetic_placed(model_name, [0.0; 3], 0.0),
                dummy_geom,
                Material::default(),
                false,
                true,
                false,
            );
            scene.instances[idx].model = Rc::new(model);
            scene.instances[idx].chunk_of = chunk_of;
            idx
        };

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
        scene.emitters[1].emitter.particles.clear();

        let proc_ray = build_procedural_beam_texture("__test_ray", 32, 64, [0.24, 0.72, 0.78], [0.78, 0.70, 0.36], true);
        let _ = apply_telos_surface_sky_and_shields_inner(&mut scene, "231tel", None, proc_ray);

        assert_eq!(scene.emitters.len(), 3, "scene.emitters must stay index-stable (append-only)");
        assert_eq!(scene.instances[inst_chunk].chunk_of, Some(1));
        assert_eq!(scene.emitters[1].instance, inst_crate, "index 1 must still be PLC_PlstcCrt, NOT Bao-Dur");
        assert!(scene.emitters[1].emitter.particles.is_empty());
        assert_eq!(scene.emitters[2].instance, inst_baodur, "Bao-Dur beamflame must remain at index 2");
        assert_eq!(scene.emitters[2].emitter.particles.len(), 1);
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
