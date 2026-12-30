//! Nar Shaddaa Total Revamp (M4 / R3 — Lore-Accurate SWTOR / KOTOR II Pass).
//!
//! Covers all 10 in-scope modules (`301nar`–`307nar` and `350nar`–`352nar`, **strictly excluding
//! `371nar` swoop track**):
//! - **Pillar 1**: Seamless 1x-wrap 360° Hutt Space ecumenopolis panorama (`pr_nar_skyline.png`,
//!   square-texel cylinder with closed lower chasm fog cap + looming gas-swamp Nal Hutta + zero
//!   skybox neon blowout), realistic warm-white/crimson multi-lane sky-traffic rings
//!   (`pr_nar_traffic_lanes.png`), and 12 sleek sculpted `pr_nar_speeder` airspeeders orbiting
//!   safely through deep chasms and high upper-sky canyons.
//! - **Pillar 2**: Grounded SWTOR architectural signage & props (`pr_nar_neon_marquee`,
//!   `pr_nar_neon_pillar`, `pr_nar_holo_billboard`, `pr_nar_bounty_kiosk`), canon Aurebesh
//!   scrolling marquees (`pr_nar_signs_atlas.png`) & vertical hanging street banners
//!   (`pr_nar_vert_signs.png`), subtle architectural trim lighting (`__pr_nar_neon_bar_*`), and
//!   calibrated localized pulsing/flickering `Scene::lights` (NO neon purple/pink skybox wash!).
//! - **Pillar 3**: Lived-in reclaimed urban sprawl across every district:
//!   - **Affluent (`301nar`, `306nar`, `307nar`, `351nar`, `352nar`):** SWTOR Promenade Hutt gold,
//!     holo-teal & cantina crimson-amber marquees, vertical holo-pillars, armored bounty kiosks,
//!     high cantilevered holo-billboards, and bustling street commerce.
//!   - **Poor / Reclaimed Sprawl (`302nar`, `303nar`, `350nar`):** Dense reclaimed salvage awnings
//!     (`pr_nar_shanty_awning`), vendor salvage stalls (`pr_nar_reclaimed_stall`), industrial exhaust
//!     scrubbers (`pr_nar_vent_stack`), overhead jury-rigged cable gantries (`pr_nar_cable_arch`),
//!     flickering weathered Aurebesh signs, and sputtering sodium-amber worklamps.
//!   - **Jekk'Jekk Tarr (`304nar`, `305nar`):** Toxic cyanogen-emerald industrial haze, corroded
//!     scrubber stacks, overhead pipe gantries, and hazmat Aurebesh warning banners.
//! - **`301nar` Guard (`GAP-5`)**: Strictly preserves `engine/sim/src/phase_a.rs` Bazaar/HoloNet/
//!   UFC coordinates and *Korr* patrol lane by keeping standing props strictly on non-walkable
//!   perimeter ledges outside reserved zones and hanging props overhead (`Z >= floor + 3.25m`).
//! - Honors `PR_VANILLA_LIGHTING=1` for pure 1:1 vanilla comparison.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

use glam::{Mat4, Quat, Vec3};

use crate::area::{Area, ObjectKind, Placed};
use crate::env_overhaul::{
    active_env_override_keys, compute_playable_bounds, decode_png_rgba, hide_vanilla_skyboxes,
    make_rgba_loaded_texture,
};
use crate::planetary_lighting::vanilla_lighting_override_disabled;
use crate::resources::{LoadedTexture, Resources};
use crate::scene::{Blend, Geometry, Light, Material, Scene};

/// Minimum 3D clearance margin (meters) enforced between Nar Shaddaa signs/props and all static
/// room/placeable/door geometry so ZERO clipping occurs from any walkable camera angle.
const CLEARANCE_MARGIN_M: f32 = 0.35;
const STATIC_GRID_CELL_M: f32 = 2.5;

const TARGET_MODULES: &[&str] = &[
    "301nar", "302nar", "303nar", "304nar", "305nar", "306nar", "307nar", "350nar", "351nar",
    "352nar",
];

/// District classification for Nar Shaddaa visual & lighting palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NarDistrict {
    /// Promenade, Landing Pad, Yacht, Entertainment (`301/306/307/351/352`).
    Affluent,
    /// Refugee Sector, Docks, Reclaimed Shanties (`302/303/350`).
    Poor,
    /// Jekk'Jekk Tarr cyanogen-choked cantina & tunnels (`304/305`).
    ToxicJekk,
}

/// Live orbital sky-speeder state updated each frame in `Scene::update`.
#[derive(Clone, Debug)]
pub struct SpeederOrbit {
    pub instance: usize,
    pub center: Vec3,
    pub radius_x: f32,
    pub radius_y: f32,
    pub z_base: f32,
    pub z_bob: f32,
    pub angular_speed: f32,
    pub phase: f32,
}

/// Localized flickering/pulsing architectural accent light driven by `update_nar_shaddaa`.
#[derive(Clone, Debug)]
pub struct FlickerLight {
    pub light_idx: usize,
    pub base_color: Vec3,
    pub base_radius: f32,
    pub freq_hz: f32,
    pub phase: f32,
    pub flicker_depth: f32,
}

/// Runtime state attached to `Scene::nar_shaddaa` for Nar Shaddaa modules.
#[derive(Clone, Debug, Default)]
pub struct NarShaddaaState {
    pub module: String,
    pub district: Option<NarDistrict>,
    pub speeders: Vec<SpeederOrbit>,
    pub lights: Vec<FlickerLight>,
}

/// Returns `true` iff `module` is one of `301nar`–`307nar` or `350nar`–`352nar` (never `371nar`).
pub fn is_nar_shaddaa_module(module: &str) -> bool {
    let low = module.trim().to_ascii_lowercase();
    if low == "371nar" {
        return false;
    }
    TARGET_MODULES.contains(&low.as_str())
}

/// Classifies a target Nar Shaddaa module into its district palette (`None` for excluded modules
/// like `371nar`).
pub fn classify_district(module: &str) -> Option<NarDistrict> {
    let low = module.trim().to_ascii_lowercase();
    match low.as_str() {
        "301nar" | "306nar" | "307nar" | "351nar" | "352nar" => Some(NarDistrict::Affluent),
        "302nar" | "303nar" | "350nar" => Some(NarDistrict::Poor),
        "304nar" | "305nar" => Some(NarDistrict::ToxicJekk),
        _ => None,
    }
}

/// Returns `true` if `module` has open Nar Shaddaa chasm/sky vistas (`301/302/303/306/307/350/351/352`).
pub fn has_exterior_sky_chasm(module: &str, area: &Area) -> bool {
    if area
        .lighting
        .sky_dome
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("nar_ecumenopolis"))
    {
        return true;
    }
    let low = module.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "301nar" | "302nar" | "303nar" | "306nar" | "307nar" | "350nar" | "351nar" | "352nar"
    )
}

/// Returns `true` for modules with enclosed or semi-enclosed Promenade/cantina/yacht ceilings
/// (`304nar`, `305nar`, `306nar`, `307nar`, `351nar`, `352nar`) where overhead props must stay
/// compact (`Z ~ floor + 2.68m`) and skip tall exterior billboards/cable gantries.
pub fn has_low_interior_ceiling(module: &str) -> bool {
    let low = module.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "304nar" | "305nar" | "306nar" | "307nar" | "351nar" | "352nar"
    )
}

/// Computes KOTOR II `facing` (Z-rotation) so a `-Y`-front prop/banner placed along outbound ray
/// `angle` faces INWARD toward the walkable plaza (so local `-Y` points inward and local `-X`
/// sits at viewer screen-left, keeping canon Aurebesh 100% left-to-right!).
#[inline]
fn facing_inward_for_ray(angle: f32) -> f32 {
    angle - FRAC_PI_2
}
/// `301nar` (`GAP-5`) safety check: keeps Nar Shaddaa overhaul floor props away from
/// `engine/sim/src/phase_a.rs` Bazaar stalls, HoloNet kiosk, UFC arena props, and *Korr* patrol.
pub fn is_reserved_301nar_floor_zone(x: f32, y: f32) -> bool {
    // North Bazaar stalls & HoloNet kiosk (`X = -18.5..4.5, Y = 22.0..26.2`)
    let north_bazaar = (-21.0..=7.5).contains(&x) && (19.5..=28.8).contains(&y);
    // West Bazaar & Korr patrol lane (`X = -26.2..-24.2, Y = -14.5..12.0`)
    let west_bazaar_and_korr = (-29.0..=-21.5).contains(&x) && (-16.5..=14.5).contains(&y);
    // East Ring UFC (`X = 24.6, Y = -20.0..-4.5`, covering pylons at y=-16 and bz_rug_ring at y=-18)
    let east_ufc = (21.5..=28.5).contains(&x) && (-20.0..=-4.5).contains(&y);
    north_bazaar || west_bazaar_and_korr || east_ufc
}

#[derive(Clone, Debug)]
struct NarMetrics {
    center: Vec3,
    xy_radius: f32,
    floor_z: f32,
    has_wok: bool,
    room_centers: Vec<Vec3>,
    existing_objects: Vec<Vec3>,
}

fn inspect_nar_metrics(scene: &Scene, area: &Area) -> NarMetrics {
    let (center, area_radius) = compute_playable_bounds(scene);

    let mut room_centers = Vec::new();
    let mut z_sum = 0.0f64;
    let mut z_count = 0usize;

    if let Some(sim) = &area.sim {
        for room in &sim.walkmesh.rooms {
            let Some(bwm) = &room.walkmesh else { continue };
            if bwm.vertices.is_empty() {
                continue;
            }
            let mut r_sum = Vec3::ZERO;
            let mut r_cnt = 0usize;
            for v in &bwm.vertices {
                let p = Vec3::from(*v);
                if p.is_finite() {
                    z_sum += p.z as f64;
                    z_count += 1;
                    r_sum += p;
                    r_cnt += 1;
                }
            }
            if r_cnt > 0 {
                room_centers.push(r_sum / r_cnt as f32);
            }
        }
    }

    let has_wok = z_count > 0;
    let existing_objects: Vec<Vec3> = area
        .objects
        .iter()
        .map(|o| Vec3::from(o.position))
        .collect();

    let global_center = if !existing_objects.is_empty() {
        let mut xs: Vec<f32> = existing_objects.iter().map(|p| p.x).collect();
        let mut ys: Vec<f32> = existing_objects.iter().map(|p| p.y).collect();
        let mut zs: Vec<f32> = existing_objects.iter().map(|p| p.z).collect();
        xs.sort_by(f32::total_cmp);
        ys.sort_by(f32::total_cmp);
        zs.sort_by(f32::total_cmp);
        let mid = xs.len() / 2;
        Vec3::new(xs[mid], ys[mid], zs[mid])
    } else if !room_centers.is_empty() {
        let mut xs: Vec<f32> = room_centers.iter().map(|p| p.x).collect();
        let mut ys: Vec<f32> = room_centers.iter().map(|p| p.y).collect();
        xs.sort_by(f32::total_cmp);
        ys.sort_by(f32::total_cmp);
        let mid = xs.len() / 2;
        let fz = if has_wok { (z_sum / z_count as f64) as f32 } else { center.z };
        Vec3::new(xs[mid], ys[mid], fz)
    } else {
        center
    };

    let floor_z = if has_wok {
        if !existing_objects.is_empty() {
            global_center.z
        } else {
            (z_sum / z_count as f64) as f32
        }
    } else {
        center.z
    };

    let xy_radius = if !existing_objects.is_empty() {
        let mut dists: Vec<f32> = existing_objects
            .iter()
            .map(|p| (p.x - global_center.x).hypot(p.y - global_center.y))
            .collect();
        dists.sort_by(f32::total_cmp);
        let idx75 = (dists.len() * 3 / 4).min(dists.len() - 1);
        dists[idx75].clamp(30.0, 82.0)
    } else {
        area_radius.clamp(30.0, 82.0)
    };

    if room_centers.is_empty() {
        room_centers.push(global_center);
    } else {
        room_centers.sort_by(|a, b| {
            let da = (a.x - global_center.x).hypot(a.y - global_center.y);
            let db = (b.x - global_center.x).hypot(b.y - global_center.y);
            da.total_cmp(&db)
        });
    }

    NarMetrics {
        center: Vec3::new(global_center.x, global_center.y, floor_z),
        xy_radius,
        floor_z,
        has_wok,
        room_centers,
        existing_objects,
    }
}

fn is_walkable_at(area: &Area, x: f32, y: f32, z_hint: f32) -> bool {
    area.sim
        .as_ref()
        .and_then(|s| s.walkmesh.position_walkable([x, y, z_hint]).ok())
        .unwrap_or(false)
}

fn floor_height_at(area: &Area, x: f32, y: f32, fallback_z: f32) -> f32 {
    if let Some(sim) = &area.sim
        && let Ok((h, hit)) = sim.walkmesh.compute_height([x, y, fallback_z + 25.0], true, None)
        && hit.room.is_some()
    {
        return h;
    }
    fallback_z
}

fn clear_of_objects(metrics: &NarMetrics, pos: Vec3, min_dist: f32) -> bool {
    let md2 = min_dist * min_dist;
    metrics
        .existing_objects
        .iter()
        .all(|&o| Vec3::new(o.x - pos.x, o.y - pos.y, (o.z - pos.z) * 0.5).length_squared() >= md2)
}

fn has_non_walkable_halo(area: &Area, x: f32, y: f32, z_hint: f32) -> bool {
    if is_walkable_at(area, x, y, z_hint) {
        return false;
    }
    const HALO_DIRS: usize = 8;
    for r in [0.70f32, 1.40f32] {
        for d in 0..HALO_DIRS {
            let a = (d as f32 / HALO_DIRS as f32) * TAU;
            if is_walkable_at(area, x + a.cos() * r, y + a.sin() * r, z_hint) {
                return false;
            }
        }
    }
    true
}

/// A walkway edge candidate carrying both the exact walkable floor origin (`walk_pos`) and the
/// unit outward horizontal ray (`outward`) pointing off the ledge/toward the wall, so 3D geometry
/// clearance and line-of-sight checks can shift candidates cleanly into verified open air.
#[derive(Clone, Copy, Debug)]
struct EdgeAnchor {
    walk_pos: Vec3,
    outward: Vec3,
    facing: f32,
}

#[derive(Clone, Copy, Debug)]
struct StaticTri {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    min_z: f32,
    max_z: f32,
}

#[derive(Clone, Copy, Debug)]
struct PlacedObb {
    pos: Vec3,
    facing: f32,
    local_min: Vec3,
    local_max: Vec3,
}

/// Fast 2D XY spatial hash grid indexing every static `Room`, `Placeable`, and `Door` triangle
/// in `Scene` for exact 3D 13-axis SAT OBB-vs-triangle clearance checks & Möller–Trumbore
/// line-of-sight queries (~1–2 ms per module).
struct StaticGeometryGrid {
    tris: Vec<StaticTri>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    seen_stamp: Vec<u32>,
    stamp: u32,
}

impl StaticGeometryGrid {
    fn from_scene(scene: &Scene) -> Self {
        let mut tris: Vec<StaticTri> = Vec::with_capacity(16384);
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::with_capacity(2048);

        for item in &scene.items {
            if item.is_skybox_bg
                || item.material.background
                || item.grass.is_some()
                || item.skin.is_some()
                || item.geometry.positions.is_empty()
                || item.geometry.indices.len() < 3
                || item.material.blending == Blend::Additive
                || item.name.starts_with("__pr_")
            {
                continue;
            }
            let Some(inst) = scene.instances.get(item.instance) else {
                continue;
            };
            if inst.hidden
                || inst.placed.model.starts_with("pr_nar_")
                || inst.placed.model.starts_with("__pr_")
                || !matches!(
                    inst.placed.kind,
                    ObjectKind::Room | ObjectKind::Placeable | ObjectKind::Door
                )
            {
                continue;
            }
            let xform = scene.item_transform(item);
            let positions = &item.geometry.positions;
            for tri in item.geometry.indices.chunks_exact(3) {
                let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                    continue;
                }
                let a = xform.transform_point3(Vec3::from(positions[i0]));
                let b = xform.transform_point3(Vec3::from(positions[i1]));
                let c = xform.transform_point3(Vec3::from(positions[i2]));
                if !a.is_finite() || !b.is_finite() || !c.is_finite() {
                    continue;
                }
                if (b - a).cross(c - a).length_squared() < 1e-6 {
                    continue;
                }
                let min_x = a.x.min(b.x).min(c.x);
                let max_x = a.x.max(b.x).max(c.x);
                let min_y = a.y.min(b.y).min(c.y);
                let max_y = a.y.max(b.y).max(c.y);
                let min_z = a.z.min(b.z).min(c.z);
                let max_z = a.z.max(b.z).max(c.z);

                let tri_idx = tris.len() as u32;
                tris.push(StaticTri {
                    a,
                    b,
                    c,
                    min_z,
                    max_z,
                });

                let cx0 = (min_x / STATIC_GRID_CELL_M).floor() as i32;
                let cx1 = (max_x / STATIC_GRID_CELL_M).floor() as i32;
                let cy0 = (min_y / STATIC_GRID_CELL_M).floor() as i32;
                let cy1 = (max_y / STATIC_GRID_CELL_M).floor() as i32;
                // Guard against giant stray sky-skirt triangles bloating thousands of cells
                if (cx1 - cx0) > 64 || (cy1 - cy0) > 64 {
                    continue;
                }
                for cx in cx0..=cx1 {
                    for cy in cy0..=cy1 {
                        cells.entry((cx, cy)).or_default().push(tri_idx);
                    }
                }
            }
        }

        let tri_count = tris.len();
        Self {
            tris,
            cells,
            seen_stamp: vec![0u32; tri_count],
            stamp: 0,
        }
    }

    fn next_stamp(&mut self) -> u32 {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.seen_stamp.fill(0);
            self.stamp = 1;
        }
        self.stamp
    }

    /// Returns `true` iff any static triangle intersects `obb` expanded by `margin_xy` on X/Y,
    /// `margin_z_bot` downward on Z, and `margin_z_top` upward on Z.
    fn intersects_obb(
        &mut self,
        obb: PlacedObb,
        margin_xy: f32,
        margin_z_bot: f32,
        margin_z_top: f32,
    ) -> bool {
        if self.tris.is_empty() {
            return false;
        }
        let exp_min = Vec3::new(
            obb.local_min.x - margin_xy,
            obb.local_min.y - margin_xy,
            obb.local_min.z - margin_z_bot,
        );
        let exp_max = Vec3::new(
            obb.local_max.x + margin_xy,
            obb.local_max.y + margin_xy,
            obb.local_max.z + margin_z_top,
        );
        let local_center = (exp_min + exp_max) * 0.5;
        let half = (exp_max - exp_min) * 0.5;
        let rot = Quat::from_rotation_z(obb.facing);
        let inv_rot = rot.conjugate();
        let center_world = obb.pos + rot * local_center;

        let (sin_f, cos_f) = obb.facing.sin_cos();
        let wx = half.x * cos_f.abs() + half.y * sin_f.abs();
        let wy = half.x * sin_f.abs() + half.y * cos_f.abs();
        let world_min_z = center_world.z - half.z;
        let world_max_z = center_world.z + half.z;

        let cx0 = ((center_world.x - wx) / STATIC_GRID_CELL_M).floor() as i32;
        let cx1 = ((center_world.x + wx) / STATIC_GRID_CELL_M).floor() as i32;
        let cy0 = ((center_world.y - wy) / STATIC_GRID_CELL_M).floor() as i32;
        let cy1 = ((center_world.y + wy) / STATIC_GRID_CELL_M).floor() as i32;

        let stamp = self.next_stamp();
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let Some(bucket) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                for &idx in bucket {
                    let i = idx as usize;
                    if self.seen_stamp[i] == stamp {
                        continue;
                    }
                    self.seen_stamp[i] = stamp;
                    let t = &self.tris[i];
                    if t.max_z < world_min_z || t.min_z > world_max_z {
                        continue;
                    }
                    let v0 = inv_rot * (t.a - center_world);
                    let v1 = inv_rot * (t.b - center_world);
                    let v2 = inv_rot * (t.c - center_world);
                    if tri_intersects_centered_aabb(v0, v1, v2, half) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Möller–Trumbore 3D segment-vs-triangle test: returns `true` iff any static surface blocks
    /// the line of sight strictly between `p0` and `p1` (`t in (0.04, 0.96)`).
    fn segment_blocked(&mut self, p0: Vec3, p1: Vec3) -> bool {
        if self.tris.is_empty() {
            return false;
        }
        let dir = p1 - p0;
        if dir.length_squared() < 1e-4 {
            return false;
        }
        let min_x = p0.x.min(p1.x);
        let max_x = p0.x.max(p1.x);
        let min_y = p0.y.min(p1.y);
        let max_y = p0.y.max(p1.y);
        let min_z = p0.z.min(p1.z);
        let max_z = p0.z.max(p1.z);

        let cx0 = (min_x / STATIC_GRID_CELL_M).floor() as i32;
        let cx1 = (max_x / STATIC_GRID_CELL_M).floor() as i32;
        let cy0 = (min_y / STATIC_GRID_CELL_M).floor() as i32;
        let cy1 = (max_y / STATIC_GRID_CELL_M).floor() as i32;

        let stamp = self.next_stamp();
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                let Some(bucket) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                for &idx in bucket {
                    let i = idx as usize;
                    if self.seen_stamp[i] == stamp {
                        continue;
                    }
                    self.seen_stamp[i] = stamp;
                    let t = &self.tris[i];
                    if t.max_z < min_z || t.min_z > max_z {
                        continue;
                    }
                    if segment_hits_triangle(p0, dir, t.a, t.b, t.c) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Exact Akenine-Möller 13-axis Separating Axis Theorem test for triangle `(v0, v1, v2)` vs
/// origin-centered AABB `[-half, +half]`.
fn tri_intersects_centered_aabb(v0: Vec3, v1: Vec3, v2: Vec3, half: Vec3) -> bool {
    // 1. 3 AABB axes (X, Y, Z)
    if v0.x.min(v1.x).min(v2.x) > half.x || v0.x.max(v1.x).max(v2.x) < -half.x {
        return false;
    }
    if v0.y.min(v1.y).min(v2.y) > half.y || v0.y.max(v1.y).max(v2.y) < -half.y {
        return false;
    }
    if v0.z.min(v1.z).min(v2.z) > half.z || v0.z.max(v1.z).max(v2.z) < -half.z {
        return false;
    }

    let e0 = v1 - v0;
    let e1 = v2 - v1;
    let e2 = v0 - v2;

    // 2. Triangle face normal axis
    let normal = e0.cross(e1);
    let r_n = half.x * normal.x.abs() + half.y * normal.y.abs() + half.z * normal.z.abs();
    if normal.dot(v0).abs() > r_n {
        return false;
    }

    // 3. 9 edge x coordinate-axis cross-product separating axes
    let edges = [e0, e1, e2];
    for e in edges {
        // Axis = (1,0,0) x e = (0, -e.z, e.y)
        let ax = Vec3::new(0.0, -e.z, e.y);
        if separated_on_axis(ax, v0, v1, v2, half) {
            return false;
        }
        // Axis = (0,1,0) x e = (e.z, 0, -e.x)
        let ay = Vec3::new(e.z, 0.0, -e.x);
        if separated_on_axis(ay, v0, v1, v2, half) {
            return false;
        }
        // Axis = (0,0,1) x e = (-e.y, e.x, 0)
        let az = Vec3::new(-e.y, e.x, 0.0);
        if separated_on_axis(az, v0, v1, v2, half) {
            return false;
        }
    }

    true
}

#[inline]
fn separated_on_axis(axis: Vec3, v0: Vec3, v1: Vec3, v2: Vec3, half: Vec3) -> bool {
    if axis.length_squared() < 1e-10 {
        return false;
    }
    let p0 = axis.dot(v0);
    let p1 = axis.dot(v1);
    let p2 = axis.dot(v2);
    let r = half.x * axis.x.abs() + half.y * axis.y.abs() + half.z * axis.z.abs();
    p0.min(p1).min(p2) > r || p0.max(p1).max(p2) < -r
}

fn segment_hits_triangle(p0: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> bool {
    let e1 = b - a;
    let e2 = c - a;
    let h = dir.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-7 {
        return false;
    }
    let inv_det = 1.0 / det;
    let s = p0 - a;
    let u = inv_det * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let v = inv_det * dir.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = inv_det * e2.dot(q);
    t > 0.04 && t < 0.96
}

/// Exact 5-axis (Z + 4 horizontal 2D SAT) overlap test between two Z-rotated Nar Shaddaa OBBs
/// with `margin` padding so newly spawned signs and props never clip into each other.
fn obbs_overlap(a: PlacedObb, b: PlacedObb, margin: f32) -> bool {
    let a_min_z = a.pos.z + a.local_min.z - margin;
    let a_max_z = a.pos.z + a.local_max.z + margin;
    let b_min_z = b.pos.z + b.local_min.z;
    let b_max_z = b.pos.z + b.local_max.z;
    if a_max_z < b_min_z || b_max_z < a_min_z {
        return false;
    }

    let (sa, ca) = a.facing.sin_cos();
    let (sb, cb) = b.facing.sin_cos();
    let ax = Vec3::new(ca, sa, 0.0);
    let ay = Vec3::new(-sa, ca, 0.0);
    let bx = Vec3::new(cb, sb, 0.0);
    let by = Vec3::new(-sb, cb, 0.0);

    let a_lc = (a.local_min + a.local_max) * 0.5;
    let a_h = (a.local_max - a.local_min) * 0.5 + Vec3::splat(margin);
    let b_lc = (b.local_min + b.local_max) * 0.5;
    let b_h = (b.local_max - b.local_min) * 0.5;

    let ca_w = a.pos + ax * a_lc.x + ay * a_lc.y;
    let cb_w = b.pos + bx * b_lc.x + by * b_lc.y;
    let d = Vec3::new(cb_w.x - ca_w.x, cb_w.y - ca_w.y, 0.0);

    for axis in [ax, ay, bx, by] {
        let ra = a_h.x * ax.dot(axis).abs() + a_h.y * ay.dot(axis).abs();
        let rb = b_h.x * bx.dot(axis).abs() + b_h.y * by.dot(axis).abs();
        if d.dot(axis).abs() > ra + rb {
            return false;
        }
    }
    true
}

fn glb_prop_local_bounds(resref: &str) -> (Vec3, Vec3) {
    match resref {
        "pr_nar_neon_marquee" => (Vec3::new(-1.73, -0.25, 0.0), Vec3::new(1.73, 0.36, 1.42)),
        "pr_nar_holo_billboard" => (Vec3::new(-2.40, -0.22, 0.0), Vec3::new(2.40, 0.48, 2.44)),
        "pr_nar_neon_pillar" => (Vec3::new(-0.49, -0.38, 0.32), Vec3::new(0.49, 0.38, 3.88)),
        "pr_nar_bounty_kiosk" => (Vec3::new(-0.62, -0.62, 0.32), Vec3::new(0.62, 0.62, 2.65)),
        "pr_nar_shanty_awning" => (Vec3::new(-1.87, -1.04, 0.32), Vec3::new(1.88, 1.01, 2.84)),
        "pr_nar_reclaimed_stall" => (Vec3::new(-1.16, -0.75, 0.32), Vec3::new(1.27, 0.55, 2.47)),
        "pr_nar_vent_stack" => (Vec3::new(-0.66, -0.48, 0.32), Vec3::new(0.58, 0.48, 2.69)),
        "pr_nar_cable_arch" => (Vec3::new(-2.41, -0.26, 0.0), Vec3::new(2.41, 0.26, 1.15)),
        _ => (Vec3::new(-0.75, -0.75, 0.0), Vec3::new(0.75, 0.75, 2.0)),
    }
}

fn is_standing_prop_resref(resref: &str) -> bool {
    matches!(
        resref,
        "pr_nar_neon_pillar"
            | "pr_nar_bounty_kiosk"
            | "pr_nar_shanty_awning"
            | "pr_nar_reclaimed_stall"
            | "pr_nar_vent_stack"
    )
}

/// Scans every walkable room centroid (`metrics.room_centers`) plus the global center along 16
/// radial directions to discover inner chasm ledges, balcony railings, and outer perimeter drops
/// (`is_walkable == true -> false` boundaries) up to `target_count` well-spaced `EdgeAnchor`s.
fn find_walkway_edge_anchors(
    module: &str,
    area: &Area,
    metrics: &NarMetrics,
    target_count: usize,
    min_spacing: f32,
) -> Vec<EdgeAnchor> {
    let mut anchors: Vec<EdgeAnchor> = Vec::new();
    let is_301 = module.eq_ignore_ascii_case("301nar");

    let mut origins = Vec::with_capacity(24);
    origins.push(metrics.center);
    for &rc in &metrics.room_centers {
        if origins.len() >= 24 {
            break;
        }
        if origins.iter().all(|&o| (o.x - rc.x).hypot(o.y - rc.y) >= 8.0) {
            origins.push(rc);
        }
    }

    const RAYS: usize = 16;
    const STEPS: usize = 42;
    let ray_len = (metrics.xy_radius * 0.85).clamp(20.0, 48.0);
    let mut per_origin_candidates: Vec<Vec<EdgeAnchor>> = Vec::with_capacity(origins.len());

    for (o_idx, &origin) in origins.iter().enumerate() {
        let mut local = Vec::new();
        for r_idx in 0..RAYS {
            let angle = (r_idx as f32 / RAYS as f32) * TAU + (o_idx as f32) * 0.23;
            let dx = angle.cos();
            let dy = angle.sin();
            let facing_inward = facing_inward_for_ray(angle);

            let mut was_walkable = is_walkable_at(area, origin.x, origin.y, origin.z + 2.0);
            let mut last_walk_pos = if was_walkable {
                Some((origin.x, origin.y, floor_height_at(area, origin.x, origin.y, origin.z)))
            } else {
                None
            };

            for s in 1..=STEPS {
                let dist = (s as f32 / STEPS as f32) * ray_len;
                let px = origin.x + dx * dist;
                let py = origin.y + dy * dist;
                let now_walkable = is_walkable_at(area, px, py, origin.z + 2.0);

                if now_walkable {
                    let fz = floor_height_at(area, px, py, origin.z);
                    last_walk_pos = Some((px, py, fz));
                    was_walkable = true;
                } else if was_walkable && let Some((wx, wy, fz)) = last_walk_pos {
                    was_walkable = false;
                    let walk_pos = Vec3::new(wx, wy, fz);
                    if is_301 && is_reserved_301nar_floor_zone(wx + dx * 0.8, wy + dy * 0.8) {
                        continue;
                    }
                    local.push(EdgeAnchor {
                        walk_pos,
                        outward: Vec3::new(dx, dy, 0.0),
                        facing: facing_inward,
                    });
                }
            }
        }
        per_origin_candidates.push(local);
    }

    let d2 = min_spacing * min_spacing;
    let mut pass = 0usize;
    loop {
        if anchors.len() >= target_count {
            break;
        }
        let mut added_any = false;
        for cands in &per_origin_candidates {
            if anchors.len() >= target_count {
                break;
            }
            if let Some(&cand) = cands.get(pass) {
                added_any = true;
                if anchors.iter().all(|a| (a.walk_pos - cand.walk_pos).length_squared() >= d2) {
                    anchors.push(cand);
                }
            }
        }
        if !added_any {
            break;
        }
        pass += 1;
    }

    if anchors.len() < (target_count / 3).max(6) {
        let fallback_r = (metrics.xy_radius * 0.55).clamp(10.0, 42.0);
        for k in 0..target_count {
            if anchors.len() >= target_count {
                break;
            }
            let angle = (k as f32 / target_count as f32) * TAU + 0.15;
            let walk_pos = Vec3::new(
                metrics.center.x + angle.cos() * fallback_r,
                metrics.center.y + angle.sin() * fallback_r,
                metrics.floor_z,
            );
            let facing = facing_inward_for_ray(angle);
            if is_301 && is_reserved_301nar_floor_zone(walk_pos.x, walk_pos.y) {
                continue;
            }
            if anchors.iter().all(|a| (a.walk_pos - walk_pos).length_squared() >= d2) {
                anchors.push(EdgeAnchor {
                    walk_pos,
                    outward: Vec3::new(angle.cos(), angle.sin(), 0.0),
                    facing,
                });
            }
        }
    }

    anchors
}

/// Attempts to place an overhead sign, banner, marquee, or billboard near `anchor`, shifting into
/// verified 3D clear space (`>= 0.35m` from ALL static room/placeable/door triangles and all
/// previously placed Nar Shaddaa OBBs, with an unobstructed sightline from the walkable edge).
fn resolve_clear_overhead(
    grid: &mut StaticGeometryGrid,
    placed: &[PlacedObb],
    anchor: EdgeAnchor,
    nominal_outward: f32,
    nominal_z_above_floor: f32,
    min_bottom_above_floor: f32,
    local_min: Vec3,
    local_max: Vec3,
    is_low_ceiling: bool,
    is_301: bool,
) -> Option<(Vec3, PlacedObb)> {
    let right = Vec3::new(anchor.facing.cos(), anchor.facing.sin(), 0.0);
    let eye = anchor.walk_pos + Vec3::Z * 1.65;

    let shifts: &[(f32, f32, f32)] = if is_low_ceiling {
        &[
            (0.0, 0.0, 0.0),
            (-0.45, 0.0, 0.0),
            (-0.85, 0.0, 0.0),
            (-1.25, 0.0, 0.0),
            (0.40, 0.0, 0.0),
            (-0.55, 0.0, -0.28),
            (-0.85, 0.0, 0.32),
            (0.0, 0.95, 0.0),
            (0.0, -0.95, 0.0),
            (-0.75, 0.95, 0.0),
            (-0.75, -0.95, 0.0),
            (-1.10, 0.0, -0.25),
        ]
    } else {
        &[
            (0.0, 0.0, 0.0),
            (-0.45, 0.0, 0.0),
            (-0.90, 0.0, 0.0),
            (0.65, 0.0, 0.0),
            (0.0, 0.0, 0.85),
            (-0.75, 0.0, 0.85),
            (0.75, 0.0, 0.85),
            (0.0, 0.0, -0.55),
            (-0.75, 0.0, -0.55),
            (0.0, 1.15, 0.0),
            (0.0, -1.15, 0.0),
            (-0.70, 1.15, 0.0),
            (-0.70, -1.15, 0.0),
            (1.25, 0.0, 0.55),
            (-1.35, 0.0, 0.55),
            (0.0, 0.0, 1.60),
        ]
    };

    for &(d_out, d_side, d_z) in shifts {
        let pos = anchor.walk_pos
            + anchor.outward * (nominal_outward + d_out)
            + right * d_side
            + Vec3::Z * (nominal_z_above_floor + d_z);
        if pos.z + local_min.z < anchor.walk_pos.z + min_bottom_above_floor {
            continue;
        }
        if is_301 && is_reserved_301nar_floor_zone(pos.x, pos.y) {
            continue;
        }
        let obb = PlacedObb {
            pos,
            facing: anchor.facing,
            local_min,
            local_max,
        };
        if placed.iter().any(|&p| obbs_overlap(obb, p, CLEARANCE_MARGIN_M)) {
            continue;
        }
        if grid.intersects_obb(obb, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M) {
            continue;
        }
        let target_center = pos + Quat::from_rotation_z(anchor.facing) * ((local_min + local_max) * 0.5);
        if grid.segment_blocked(eye, target_center) {
            continue;
        }
        return Some((pos, obb));
    }
    None
}

/// Attempts to place a floor-standing prop on a non-walkable ledge outside the walkway, shifting
/// along the ledge if needed to guarantee `>= 0.35m` XY & top-Z clearance from walls, railings,
/// pillars, and placeables while remaining visible and off the walkable floor.
fn resolve_clear_standing(
    module: &str,
    area: &Area,
    metrics: &NarMetrics,
    grid: &mut StaticGeometryGrid,
    placed: &[PlacedObb],
    anchor: EdgeAnchor,
    resref: &str,
) -> Option<(Vec3, PlacedObb)> {
    let is_301 = module.eq_ignore_ascii_case("301nar");
    let is_interior_bar = module.eq_ignore_ascii_case("304nar") || module.eq_ignore_ascii_case("305nar");
    let (local_min, local_max) = glb_prop_local_bounds(resref);
    let right = Vec3::new(anchor.facing.cos(), anchor.facing.sin(), 0.0);
    let eye = anchor.walk_pos + Vec3::Z * 1.75;

    let shifts: &[(f32, f32)] = &[
        (1.55, 0.0),
        (2.05, 0.0),
        (1.25, 0.0),
        (1.65, 0.95),
        (1.65, -0.95),
        (2.20, 0.95),
        (2.20, -0.95),
        (2.60, 0.0),
    ];

    for &(step_out, d_side) in shifts {
        let pos = anchor.walk_pos + anchor.outward * step_out + right * d_side;
        if is_301 && is_reserved_301nar_floor_zone(pos.x, pos.y) {
            continue;
        }
        if !clear_of_objects(metrics, pos, 2.5) {
            continue;
        }
        if metrics.has_wok
            && !is_interior_bar
            && !has_non_walkable_halo(area, pos.x, pos.y, anchor.walk_pos.z + 1.5)
        {
            continue;
        }
        let obb = PlacedObb {
            pos,
            facing: anchor.facing,
            local_min,
            local_max,
        };
        if placed.iter().any(|&p| obbs_overlap(obb, p, CLEARANCE_MARGIN_M)) {
            continue;
        }
        // Standing props rest on floor (`local_min.z = 0.32`), so test `0.35m` XY + top-Z clearance
        // from `z = +0.32m` upward (zero false floor hits, strict wall/railing/arch clearance!)
        if grid.intersects_obb(obb, CLEARANCE_MARGIN_M, 0.0, CLEARANCE_MARGIN_M) {
            continue;
        }
        let head_target = pos + Vec3::Z * 1.75;
        if grid.segment_blocked(eye, head_target) {
            continue;
        }
        return Some((pos, obb));
    }
    None
}

/// Resolves a clear overhead corridor span position for `pr_nar_cable_arch` in poor/toxic modules.
fn resolve_clear_cable_arch(
    grid: &mut StaticGeometryGrid,
    placed: &[PlacedObb],
    pos_base: Vec3,
    floor_z: f32,
    facing_base: f32,
) -> Option<(Vec3, f32, PlacedObb)> {
    let (local_min, local_max) = glb_prop_local_bounds("pr_nar_cable_arch");
    let trials: &[(f32, f32, f32, f32)] = &[
        (0.0, 0.0, 0.0, 0.0),
        (0.0, 0.0, 0.45, 0.0),
        (0.0, 0.0, -0.30, 0.0),
        (0.0, 0.0, 0.0, FRAC_PI_2),
        (0.0, 0.0, 0.45, FRAC_PI_2),
        (0.0, 0.0, 0.90, 0.0),
        (0.75, 0.0, 0.20, 0.0),
        (-0.75, 0.0, 0.20, 0.0),
        (0.0, 0.75, 0.20, FRAC_PI_2),
        (0.0, -0.75, 0.20, FRAC_PI_2),
    ];
    for &(dx, dy, dz, df) in trials {
        let pos = pos_base + Vec3::new(dx, dy, dz);
        if pos.z < floor_z + 2.85 {
            continue;
        }
        let facing = facing_base + df;
        let obb = PlacedObb {
            pos,
            facing,
            local_min,
            local_max,
        };
        if placed.iter().any(|&p| obbs_overlap(obb, p, CLEARANCE_MARGIN_M)) {
            continue;
        }
        if grid.intersects_obb(obb, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M) {
            continue;
        }
        return Some((pos, facing, obb));
    }
    None
}

/// Finds high-clearance overhead corridor span anchors (`Z = floor + z_offset`) across walkable
/// room centroids so poor/industrial sectors (`302nar`, `303nar`, `350nar`, `304nar`, `305nar`)
/// feature dense overhead jury-rigged cable gantries, lanterns, and flickering sector placards
/// without obstructing any floor path.
fn find_corridor_overhead_anchors(
    module: &str,
    area: &Area,
    metrics: &NarMetrics,
    max_count: usize,
    z_offset: f32,
    min_spacing: f32,
) -> Vec<(Vec3, f32, f32)> {
    let mut anchors: Vec<(Vec3, f32, f32)> = Vec::new();
    let is_301 = module.eq_ignore_ascii_case("301nar");
    for (idx, &rc) in metrics.room_centers.iter().enumerate() {
        if anchors.len() >= max_count {
            break;
        }
        if is_301 && is_reserved_301nar_floor_zone(rc.x, rc.y) {
            continue;
        }
        if metrics.has_wok && !is_walkable_at(area, rc.x, rc.y, rc.z + 1.5) {
            continue;
        }
        let fz = floor_height_at(area, rc.x, rc.y, rc.z);
        let pos = Vec3::new(rc.x, rc.y, fz + z_offset);
        let dir = Vec3::new(rc.x - metrics.center.x, rc.y - metrics.center.y, 0.0);
        let facing = if dir.length_squared() > 1.0 {
            dir.y.atan2(dir.x)
        } else {
            (idx as f32) * FRAC_PI_2
        };
        let d2 = min_spacing * min_spacing;
        if anchors.iter().all(|(p, _, _)| (*p - pos).length_squared() >= d2) {
            anchors.push((pos, fz, facing));
        }
    }
    anchors
}

struct NarTextureBundle {
    skyline: Option<Rc<LoadedTexture>>,
    traffic: Option<Rc<LoadedTexture>>,
    signs: [Option<Rc<LoadedTexture>>; 16],
    vert_signs: [Option<Rc<LoadedTexture>>; 8],
}

/// Visual & physical geometry specification for each of the 16 distinct tiles in
/// `pr_nar_signs_atlas.png` (4x4 grid, 512x512 RGBA per tile).
#[derive(Clone, Copy, Debug)]
struct SignTileSpec {
    width: f32,
    height: f32,
    uv_scroll: Option<[f32; 2]>,
    has_bottom_bar: bool,
    bar_key: &'static str,
    bar_rgb: [u8; 3],
}

fn sign_tile_spec(tile: usize, is_low_ceiling: bool) -> SignTileSpec {
    let s = if is_low_ceiling { 0.74 } else { 1.0 };
    match tile {
        // 0: Octagonal Cantina / Juma Juice (Hutt Gold + Crimson-Amber)
        0 => SignTileSpec {
            width: 3.05 * s,
            height: 1.46 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_hutt_gold",
            bar_rgb: [248, 184, 58],
        },
        // 1: Notched Pazaak / Sabacc High Stakes
        1 => SignTileSpec {
            width: 2.95 * s,
            height: 1.44 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_cantina_crimson",
            bar_rgb: [226, 78, 38],
        },
        // 2: Circular VIP Lounge Medallion (1:1 aspect, borderless cutout, no bottom rail)
        2 => SignTileSpec {
            width: 1.88 * s,
            height: 1.88 * s,
            uv_scroll: None,
            has_bottom_bar: false,
            bar_key: "__pr_nar_bar_holo_teal",
            bar_rgb: [54, 210, 224],
        },
        // 3: Heraldic Hutt Cartel Shield (1:1 aspect, tapered cutout, no bottom rail)
        3 => SignTileSpec {
            width: 1.86 * s,
            height: 1.86 * s,
            uv_scroll: None,
            has_bottom_bar: false,
            bar_key: "__pr_nar_bar_hutt_gold",
            bar_rgb: [248, 184, 58],
        },
        // 4: Notched Exchange Bounty Target Tablet
        4 => SignTileSpec {
            width: 3.00 * s,
            height: 1.44 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_holo_teal",
            bar_rgb: [54, 210, 224],
        },
        // 5: Starport Dock 301 Directional Panel (`>>>`)
        5 => SignTileSpec {
            width: 3.30 * s,
            height: 1.50 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_hutt_gold",
            bar_rgb: [248, 184, 58],
        },
        // 6: Slanted Swoop Arena Racing Wing
        6 => SignTileSpec {
            width: 3.25 * s,
            height: 1.48 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_cantina_crimson",
            bar_rgb: [226, 78, 38],
        },
        // 7: Notched Czerka Droids & Ship Parts
        7 => SignTileSpec {
            width: 2.95 * s,
            height: 1.42 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_holo_teal",
            bar_rgb: [54, 210, 224],
        },
        // 8: Riveted Vogga Fuel Docks (`>>>`)
        8 => SignTileSpec {
            width: 3.25 * s,
            height: 1.48 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_sodium_amber",
            bar_rgb: [246, 152, 46],
        },
        // 9: Refugee Bazaar / Black Market Trade Scales
        9 => SignTileSpec {
            width: 2.90 * s,
            height: 1.40 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_rust_copper",
            bar_rgb: [212, 86, 34],
        },
        // 10: Octagonal Kolto Med-Stims Clinic
        10 => SignTileSpec {
            width: 2.85 * s,
            height: 1.40 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_holo_teal",
            bar_rgb: [54, 210, 224],
        },
        // 11: Riveted Salvage & Repairs Hydrospanner
        11 => SignTileSpec {
            width: 2.95 * s,
            height: 1.42 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_sodium_amber",
            bar_rgb: [246, 152, 46],
        },
        // 12: Hazard-Striped Jekk'Jekk Alien Lounge
        12 => SignTileSpec {
            width: 2.95 * s,
            height: 1.42 * s,
            uv_scroll: None,
            has_bottom_bar: true,
            bar_key: "__pr_nar_bar_cyanogen",
            bar_rgb: [54, 224, 118],
        },
        // 13: Stop-Sign Octagonal Toxic Gas Biohazard (1:1 aspect, no bottom rail)
        13 => SignTileSpec {
            width: 1.88 * s,
            height: 1.88 * s,
            uv_scroll: None,
            has_bottom_bar: false,
            bar_key: "__pr_nar_bar_haz_amber",
            bar_rgb: [232, 156, 36],
        },
        // 14: Ultra-Wide Seamless Scrolling Promenade Ticker (scrolls continuously!)
        14 => SignTileSpec {
            width: 4.35 * s,
            height: 0.86 * s,
            uv_scroll: Some([0.072, 0.0]),
            has_bottom_bar: false,
            bar_key: "__pr_nar_bar_hutt_gold",
            bar_rgb: [248, 184, 58],
        },
        // 15: Circular Sector 301 Holo-Beacon (1:1 aspect, no bottom rail)
        _ => SignTileSpec {
            width: 1.88 * s,
            height: 1.88 * s,
            uv_scroll: None,
            has_bottom_bar: false,
            bar_key: "__pr_nar_bar_holo_teal",
            bar_rgb: [54, 210, 224],
        },
    }
}

fn district_sign_pools(district: NarDistrict) -> (&'static [usize], &'static [usize]) {
    match district {
        // Affluent Promenade: 10 distinct horizontal signs & 5 vertical pennants!
        NarDistrict::Affluent => (&[0, 4, 2, 5, 1, 6, 3, 7, 14, 15], &[0, 2, 1, 3, 6]),
        // Poor / Reclaimed Sprawl: 7 distinct weathered/trade signs & 4 vertical pennants!
        NarDistrict::Poor => (&[8, 9, 11, 10, 5, 6, 14], &[4, 5, 6, 3]),
        // Jekk'Jekk Tarr: 4 toxic/cantina/medical signs & 2 vertical banners!
        NarDistrict::ToxicJekk => (&[12, 13, 0, 10], &[7, 0]),
    }
}

/// Picks the next tile from `pool` avoiding repeats of `last_tile` or any tile placed within
/// `no_repeat_radius` meters of `pos`, advancing `cursor` round-robin so every district showcases
/// full visual variety.
fn pick_non_repeating_tile(
    pool: &[usize],
    cursor: &mut usize,
    pos: Vec3,
    placed_tiles: &[(Vec3, usize)],
    last_tile: Option<usize>,
    no_repeat_radius: f32,
) -> usize {
    let r2 = no_repeat_radius * no_repeat_radius;
    for step in 0..pool.len() {
        let cand = pool[(*cursor + step) % pool.len()];
        if Some(cand) == last_tile && pool.len() > 1 {
            continue;
        }
        let near_dup = placed_tiles
            .iter()
            .any(|&(p, t)| t == cand && (p - pos).length_squared() < r2);
        if !near_dup {
            *cursor = (*cursor + step + 1) % pool.len();
            return cand;
        }
    }
    let fallback = pool[*cursor % pool.len()];
    *cursor = (*cursor + 1) % pool.len();
    fallback
}

fn build_nar_skyline_from_bytes(cache_key: &str, bytes: &[u8], fog_colour: [f32; 3]) -> Option<LoadedTexture> {
    let (w, h, mut rgba) = decode_png_rgba(bytes)?;
    let row_bytes = (w as usize) * 4;
    // Blend bottom 15% chasm nadir smoothly into `scene.lighting.fog_colour` (seamless horizon abyss)
    let blend_start = ((h as f32) * 0.85) as usize;
    let span = (h as usize).saturating_sub(blend_start).max(1) as f32;
    for row in blend_start..h as usize {
        let t = ((row - blend_start) as f32 / span).clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        let row_off = row * row_bytes;
        for x in 0..w as usize {
            let px = row_off + x * 4;
            for c in 0..3 {
                let src = rgba[px + c] as f32;
                let dst = fog_colour[c].clamp(0.0, 1.0) * 255.0;
                rgba[px + c] = (src * (1.0 - smooth) + dst * smooth).round().clamp(0.0, 255.0) as u8;
            }
            rgba[px + 3] = 255;
        }
    }
    Some(make_rgba_loaded_texture(cache_key, w, h, rgba))
}

fn preload_nar_textures(
    res: &mut Resources,
    fog_colour: [f32; 3],
    load_sky_and_traffic: bool,
    needed_signs: &[usize],
    needed_verts: &[usize],
) -> NarTextureBundle {
    let mut bundle = NarTextureBundle {
        skyline: None,
        traffic: None,
        signs: std::array::from_fn(|_| None),
        vert_signs: std::array::from_fn(|_| None),
    };
    let Some(pack_dir) = crate::discover_pack_dir() else {
        return bundle;
    };

    let fog_q = fog_colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let sky_key = format!("__pr_nar_skyline_v2_{:02x}{:02x}{:02x}", fog_q[0], fog_q[1], fog_q[2]);
    let traffic_key = "__pr_nar_traffic_lanes_v2";

    if load_sky_and_traffic {
        bundle.skyline = res.cached_texture(&sky_key);
        bundle.traffic = res.cached_texture(traffic_key);
    }
    let mut missing_signs: Vec<usize> = Vec::new();
    for &t in needed_signs {
        let t = t.min(15);
        let key = format!("__pr_nar_sign_v3_t{t}");
        if let Some(cached) = res.cached_texture(&key) {
            bundle.signs[t] = Some(cached);
        } else if !missing_signs.contains(&t) {
            missing_signs.push(t);
        }
    }
    let mut missing_verts: Vec<usize> = Vec::new();
    for &s in needed_verts {
        let s = s.min(7);
        let vkey = format!("__pr_nar_vsign_v3_s{s}");
        if let Some(cached) = res.cached_texture(&vkey) {
            bundle.vert_signs[s] = Some(cached);
        } else if !missing_verts.contains(&s) {
            missing_verts.push(s);
        }
    }

    let need_sky = load_sky_and_traffic && bundle.skyline.is_none();
    let need_traffic = load_sky_and_traffic && bundle.traffic.is_none();
    if !need_sky && !need_traffic && missing_signs.is_empty() && missing_verts.is_empty() {
        return bundle;
    }

    let sky_path = pack_dir.join("textures").join("pr_nar_skyline.png");
    let traffic_path = pack_dir.join("textures").join("pr_nar_traffic_lanes.png");
    let signs_path = pack_dir.join("textures").join("pr_nar_signs_atlas.png");
    let vsigns_path = pack_dir.join("textures").join("pr_nar_vert_signs.png");

    let mut built_sky: Option<LoadedTexture> = None;
    let mut built_traffic: Option<LoadedTexture> = None;
    let mut built_signs: Vec<(usize, LoadedTexture)> = Vec::new();
    let mut built_vsigns: Vec<(usize, LoadedTexture)> = Vec::new();

    std::thread::scope(|s| {
        let sky_handle = if need_sky && sky_path.is_file() {
            let sky_key_ref = &sky_key;
            let sky_path_ref = &sky_path;
            Some(s.spawn(move || {
                let bytes = std::fs::read(sky_path_ref).ok()?;
                build_nar_skyline_from_bytes(sky_key_ref, &bytes, fog_colour)
            }))
        } else {
            None
        };

        let traffic_handle = if need_traffic && traffic_path.is_file() {
            let traffic_path_ref = &traffic_path;
            Some(s.spawn(move || {
                let bytes = std::fs::read(traffic_path_ref).ok()?;
                let (w, h, rgba) = decode_png_rgba(&bytes)?;
                Some(make_rgba_loaded_texture(traffic_key, w, h, rgba))
            }))
        } else {
            None
        };

        let signs_handle = if !missing_signs.is_empty() && signs_path.is_file() {
            let signs_path_ref = &signs_path;
            let missing_ref = &missing_signs;
            Some(s.spawn(move || -> Vec<(usize, LoadedTexture)> {
                let Ok(bytes) = std::fs::read(signs_path_ref) else {
                    return Vec::new();
                };
                let Some((w, h, rgba)) = decode_png_rgba(&bytes) else {
                    return Vec::new();
                };
                let tw = (w / 4).max(1);
                let th = (h / 4).max(1);
                let src_row_bytes = (w as usize) * 4;
                let dst_row_bytes = (tw as usize) * 4;
                let rgba_slice = rgba.as_slice();
                std::thread::scope(|ts| {
                    let t_handles: Vec<_> = missing_ref
                        .iter()
                        .map(|&t| {
                            ts.spawn(move || {
                                let tx = (t % 4) as u32 * tw;
                                let ty = (t / 4) as u32 * th;
                                let mut out = vec![0u8; dst_row_bytes * (th as usize)];
                                for row in 0..th as usize {
                                    let sy = ty as usize + row;
                                    let src_off = sy * src_row_bytes + (tx as usize) * 4;
                                    let dst_off = row * dst_row_bytes;
                                    out[dst_off..dst_off + dst_row_bytes]
                                        .copy_from_slice(&rgba_slice[src_off..src_off + dst_row_bytes]);
                                }
                                let key = format!("__pr_nar_sign_v3_t{t}");
                                (t, make_rgba_loaded_texture(&key, tw, th, out))
                            })
                        })
                        .collect();
                    t_handles.into_iter().filter_map(|h| h.join().ok()).collect()
                })
            }))
        } else {
            None
        };

        let vsigns_handle = if !missing_verts.is_empty() && vsigns_path.is_file() {
            let vsigns_path_ref = &vsigns_path;
            let missing_v_ref = &missing_verts;
            Some(s.spawn(move || -> Vec<(usize, LoadedTexture)> {
                let Ok(bytes) = std::fs::read(vsigns_path_ref) else {
                    return Vec::new();
                };
                let Some((w, h, rgba)) = decode_png_rgba(&bytes) else {
                    return Vec::new();
                };
                let sw = (w / 8).max(1);
                let src_row_bytes = (w as usize) * 4;
                let dst_row_bytes = (sw as usize) * 4;
                let rgba_slice = rgba.as_slice();
                std::thread::scope(|vs| {
                    let v_handles: Vec<_> = missing_v_ref
                        .iter()
                        .map(|&si| {
                            vs.spawn(move || {
                                let sx = (si.min(7) as u32) * sw;
                                let mut out = vec![0u8; dst_row_bytes * (h as usize)];
                                for row in 0..h as usize {
                                    let src_off = row * src_row_bytes + (sx as usize) * 4;
                                    let dst_off = row * dst_row_bytes;
                                    out[dst_off..dst_off + dst_row_bytes]
                                        .copy_from_slice(&rgba_slice[src_off..src_off + dst_row_bytes]);
                                }
                                let key = format!("__pr_nar_vsign_v3_s{si}");
                                (si, make_rgba_loaded_texture(&key, sw, h, out))
                            })
                        })
                        .collect();
                    v_handles.into_iter().filter_map(|h| h.join().ok()).collect()
                })
            }))
        } else {
            None
        };

        if let Some(h) = sky_handle {
            built_sky = h.join().ok().flatten();
        }
        if let Some(h) = traffic_handle {
            built_traffic = h.join().ok().flatten();
        }
        if let Some(h) = signs_handle {
            built_signs = h.join().unwrap_or_default();
        }
        if let Some(h) = vsigns_handle {
            built_vsigns = h.join().unwrap_or_default();
        }
    });

    if let Some(tex) = built_sky {
        bundle.skyline = Some(res.insert_custom_texture(&sky_key, tex));
    }
    if let Some(tex) = built_traffic {
        bundle.traffic = Some(res.insert_custom_texture(traffic_key, tex));
    }
    for (t, tex) in built_signs {
        let key = format!("__pr_nar_sign_v3_t{t}");
        bundle.signs[t] = Some(res.insert_custom_texture(&key, tex));
    }
    for (si, tex) in built_vsigns {
        let key = format!("__pr_nar_vsign_v3_s{si}");
        bundle.vert_signs[si] = Some(res.insert_custom_texture(&key, tex));
    }

    bundle
}

fn load_neon_bar_texture(res: &mut Resources, name: &str, rgb: [u8; 3]) -> Option<Rc<LoadedTexture>> {
    res.custom_texture(name, |_| {
        const W: u32 = 8;
        const H: u32 = 8;
        let mut rgba = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            let edge = if y == 0 || y == H - 1 { 0.68 } else { 1.0 };
            for _ in 0..W {
                rgba.push((rgb[0] as f32 * edge).round() as u8);
                rgba.push((rgb[1] as f32 * edge).round() as u8);
                rgba.push((rgb[2] as f32 * edge).round() as u8);
                rgba.push(255);
            }
        }
        Some(make_rgba_loaded_texture(name, W, H, rgba))
    })
}

/// Builds a seamless 1x-wrap 360° Hutt Space ecumenopolis sky dome + square-texel vertical
/// skyline cylinder (`dz / dv = 1.9635 * R`, matching `4096x1280` aspect `3.20` so Nal Hutta is
/// 100% circular and spires never distort) with a closed lower chasm fog bowl (zero hard cutoff!).
fn build_nar_skybox_geometry(radius: f32) -> Geometry {
    const SLICES: usize = 72;
    let rings: &[(f32, f32, f32)] = &[
        (radius * 0.02, radius * 0.96, 0.005),  // Zenith hazy night cap
        (radius * 0.56, radius * 0.87, 0.050),  // Upper dusk transition
        (radius * 0.92, radius * 0.78, 0.095),  // Dome shoulder
        (radius, radius * 0.75, 0.100),         // Top of square-texel cylinder (+36.9°)
        (radius, radius * 0.50, 0.227),         // Nal Hutta band (+26.6°)
        (radius, radius * 0.28, 0.339),         // Tallest Hutt / Exchange spires (+15.6°)
        (radius, radius * 0.10, 0.431),         // Mid skyline canyon (+5.7°)
        (radius, 0.0, 0.482),                   // Exact 0° horizon
        (radius, -radius * 0.24, 0.604),        // Deep abyssal tower flanks (-13.5°)
        (radius, -radius * 0.52, 0.747),        // Lower warm smog gulf (-27.5°)
        (radius, -radius * 0.72, 0.849),        // Chasm fog blend start (-35.8°)
        (radius * 0.60, -radius * 0.80, 0.935), // Closed chasm bowl (eliminates bottom ring seam)
        (radius * 0.02, -radius * 0.84, 0.995), // Closed chasm nadir fog cap
    ];

    let r_count = rings.len() - 1;
    let mut positions = Vec::with_capacity(rings.len() * (SLICES + 1));
    let mut normals = Vec::with_capacity(rings.len() * (SLICES + 1));
    let mut uv0 = Vec::with_capacity(rings.len() * (SLICES + 1));
    let mut indices = Vec::with_capacity(r_count * SLICES * 6);

    for &(ring_r, z, v) in rings {
        for s in 0..=SLICES {
            let u = s as f32 / SLICES as f32; // Seamless 1.0x wrap: ONE looming Nal Hutta!
            let phi = u * TAU;
            let cx = phi.cos();
            let cy = phi.sin();
            positions.push([cx * ring_r, cy * ring_r, z]);
            normals.push([-cx, -cy, 0.0]);
            uv0.push([u, v]);
        }
    }

    let stride = SLICES + 1;
    for r in 0..r_count {
        for s in 0..SLICES {
            let a = (r * stride + s) as u32;
            let b = a + 1;
            let c = ((r + 1) * stride + s) as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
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

fn build_traffic_ring_geometry(radius: f32, half_height: f32, u_repeats: f32) -> Geometry {
    const SLICES: usize = 64;
    let mut positions = Vec::with_capacity((SLICES + 1) * 2);
    let mut normals = Vec::with_capacity((SLICES + 1) * 2);
    let mut uv0 = Vec::with_capacity((SLICES + 1) * 2);
    let mut indices = Vec::with_capacity(SLICES * 6);

    for row in 0..=1 {
        let z = if row == 0 { half_height } else { -half_height };
        let v = if row == 0 { 0.04 } else { 0.96 };
        for s in 0..=SLICES {
            let u = (s as f32 / SLICES as f32) * u_repeats;
            let phi = (s as f32 / SLICES as f32) * TAU;
            let cx = phi.cos();
            let cy = phi.sin();
            positions.push([cx * radius, cy * radius, z]);
            normals.push([-cx, -cy, 0.0]);
            uv0.push([u, v]);
        }
    }

    let stride = SLICES + 1;
    for s in 0..SLICES {
        let a = s as u32;
        let b = a + 1;
        let c = (stride + s) as u32;
        let d = c + 1;
        indices.extend_from_slice(&[a, b, c, b, d, c]);
    }

    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

fn build_marquee_banner_geometry(width: f32, height: f32) -> Geometry {
    let hw = width * 0.5;
    let hh = height * 0.5;
    let positions = vec![
        [-hw, 0.0, hh],
        [hw, 0.0, hh],
        [hw, 0.0, -hh],
        [-hw, 0.0, -hh],
    ];
    let normals = vec![[0.0, -1.0, 0.0]; 4];
    // Full [0..1] UVs so circular medallions, heraldic shields, and swallowtail/arrow pennants
    // display their complete silhouette alpha-cutouts with zero edge cropping.
    let uv0 = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices = vec![0, 1, 2, 0, 2, 3];
    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

/// Thin 3D horizontal architectural light strip (`width x depth x height`) running cleanly along
/// chasm edges and overhead building cornices (`receive_sun_shadow = false`, `two_sided = true`).
fn build_neon_bar_geometry(width: f32, depth: f32, height: f32) -> Geometry {
    let (hx, hy, hz) = (width * 0.5, depth * 0.5, height * 0.5);
    let positions = vec![
        [-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz], [-hx, hy, -hz],
        [hx, -hy, hz], [-hx, -hy, hz], [-hx, -hy, -hz], [hx, -hy, -hz],
        [-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz],
        [-hx, hy, -hz], [hx, hy, -hz], [hx, -hy, -hz], [-hx, -hy, -hz],
    ];
    let normals = vec![
        [0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0], [0.0, -1.0, 0.0], [0.0, -1.0, 0.0], [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0], [0.0, 0.0, -1.0], [0.0, 0.0, -1.0], [0.0, 0.0, -1.0],
    ];
    let mut uv0 = Vec::with_capacity(16);
    for _ in 0..4 {
        uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    }
    let indices = vec![
        0, 1, 2, 0, 2, 3,
        4, 5, 6, 4, 6, 7,
        8, 9, 10, 8, 10, 11,
        12, 13, 14, 12, 14, 15,
    ];
    Geometry {
        positions,
        normals,
        uv0: uv0.clone(),
        uv1: uv0,
        indices,
    }
}

fn add_glb_prop_anchor(scene: &mut Scene, resref: &str, pos: Vec3, facing: f32, force_visible: bool) -> usize {
    let placed = Placed {
        kind: ObjectKind::Placeable,
        object: None,
        model: resref.to_string(),
        position: [pos.x, pos.y, pos.z],
        facing,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        weapons: Vec::new(),
        client: None,
        template: resref.to_string(),
    };
    scene.add_synthetic_item(
        resref,
        placed,
        Geometry::default(),
        Material::default(),
        false,
        force_visible,
        true,
    )
}

fn push_nar_neon_light(
    scene: &mut Scene,
    lights: &mut Vec<FlickerLight>,
    pos: Vec3,
    color: Vec3,
    radius: f32,
    freq_hz: f32,
    phase: f32,
    flicker_depth: f32,
) {
    let light_idx = scene.lights.len();
    let mut light = Light {
        position: pos,
        colour: color,
        plain: color,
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
        base: (color, radius, 1.0),
        flare_radius: 0.0,
        flares: Vec::new(),
    };
    light.colour = color;
    light.plain = color;
    light.lights_objects = true;
    scene.lights.push(light);
    lights.push(FlickerLight {
        light_idx,
        base_color: color,
        base_radius: radius,
        freq_hz,
        phase,
        flicker_depth,
    });
}

fn district_accent_light(district: NarDistrict, idx: usize) -> (Vec3, f32, f32) {
    match district {
        // SWTOR Nar Shaddaa Promenade palette: warm Hutt Gold, Holo-Teal, and Cantina Crimson-Amber
        // (ZERO purple/hot-magenta flooding walls!)
        NarDistrict::Affluent => match idx % 3 {
            0 => (Vec3::new(0.95, 0.70, 0.24), 0.45, 0.10),
            1 => (Vec3::new(0.24, 0.78, 0.84), 0.55, 0.11),
            _ => (Vec3::new(0.88, 0.36, 0.16), 0.70, 0.12),
        },
        // Reclaimed urban sprawl: sputtering industrial sodium-amber, rust-copper & aged utility teal
        NarDistrict::Poor => match idx % 3 {
            0 => (Vec3::new(0.96, 0.58, 0.20), 2.8, 0.22),
            1 => (Vec3::new(0.86, 0.38, 0.15), 1.8, 0.18),
            _ => (Vec3::new(0.42, 0.72, 0.74), 3.6, 0.25),
        },
        // Jekk'Jekk Tarr: toxic cyanogen-emerald & industrial hazard amber
        NarDistrict::ToxicJekk => {
            if idx % 2 == 0 {
                (Vec3::new(0.22, 0.88, 0.46), 1.15, 0.18)
            } else {
                (Vec3::new(0.88, 0.58, 0.16), 0.85, 0.14)
            }
        }
    }
}

/// Applies lore-accurate Nar Shaddaa Pillars 1, 2, and 3 onto `scene` when loading `301nar`–`307nar`
/// or `350nar`–`352nar` (strictly skipping `371nar` and honoring `PR_VANILLA_LIGHTING=1`).
pub fn apply_nar_shaddaa(scene: &mut Scene, res: &mut Resources, area: &Area) {
    if vanilla_lighting_override_disabled() {
        return;
    }
    let module = area.module.trim().to_ascii_lowercase();
    let Some(district) = classify_district(&module) else {
        return;
    };

    let metrics = inspect_nar_metrics(scene, area);
    let mut static_grid = StaticGeometryGrid::from_scene(scene);
    let mut placed_obbs: Vec<PlacedObb> = Vec::with_capacity(96);

    let env_keys: HashSet<String> = active_env_override_keys();
    let has_chasm = has_exterior_sky_chasm(&module, area);
    let (sign_pool, vert_pool) = district_sign_pools(district);
    let tex_bundle = preload_nar_textures(res, scene.lighting.fog_colour, has_chasm, sign_pool, vert_pool);

    let mut state = NarShaddaaState {
        module: module.clone(),
        district: Some(district),
        speeders: Vec::new(),
        lights: Vec::new(),
    };

    // --- Pillar 1: 360° Lore-Accurate Hutt Space Skybox, Sky-Traffic Ribbons & 12 Airspeeders ---
    if has_chasm {
        hide_vanilla_skyboxes(scene);
        let sky_radius = (metrics.xy_radius + 125.0).clamp(165.0, 275.0);

        if let Some(sky_tex) = tex_bundle.skyline.clone() {
            let geom = build_nar_skybox_geometry(sky_radius);
            let placed = Placed {
                kind: ObjectKind::Room,
                object: None,
                model: "__pr_nar_skybox".to_string(),
                position: [metrics.center.x, metrics.center.y, metrics.floor_z],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                weapons: Vec::new(),
                client: None,
                template: "__pr_nar_skybox".to_string(),
            };
            let mat = Material {
                diffuse_texture: Some(sky_tex),
                blending: Blend::Normal,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::ONE,
                background: true,
                two_sided: true,
                // Strict 1.0x unboosted emissive -> ZERO neon skybox wash or bloom blowout!
                neon_emissive_boost: 1.0,
                receive_sun_shadow: false,
                ..Default::default()
            };
            scene.add_synthetic_item("__pr_nar_skybox", placed, geom, mat, true, true, false);
        }

        if let Some(lane_tex) = tex_bundle.traffic.clone() {
            // Multi-depth Star Wars headlight/taillight traffic rivers weaving through abyss & canyon
            let ring_specs = [
                (metrics.xy_radius * 0.72, -18.0, 6.0, 0.095f32, 4.0),
                (sky_radius * 0.54, -11.0, 6.5, -0.080, 5.0),
                (sky_radius * 0.64, 12.5, 7.5, 0.085, 5.0),
                (sky_radius * 0.75, 22.0, 9.0, -0.072, 6.0),
                (sky_radius * 0.84, 34.0, 10.5, 0.062, 6.0),
                (sky_radius * 0.91, 48.0, 12.0, -0.052, 7.0),
            ];
            for (idx, &(r_ring, z_off, half_h, u_speed, u_rep)) in ring_specs.iter().enumerate() {
                let ring_r = r_ring.clamp(24.0, sky_radius - 14.0);
                let geom = build_traffic_ring_geometry(ring_r, half_h, u_rep);
                let name = format!("__pr_nar_traffic_ring_{idx}");
                let placed = Placed {
                    kind: ObjectKind::Room,
                    object: None,
                    model: name.clone(),
                    position: [metrics.center.x, metrics.center.y, metrics.floor_z + z_off],
                    facing: (idx as f32) * 0.48,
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
                    diffuse_texture: Some(lane_tex.clone()),
                    blending: Blend::Additive,
                    diffuse: Vec3::ZERO,
                    ambient: Vec3::ZERO,
                    self_illum: Vec3::ONE,
                    background: true,
                    two_sided: true,
                    linear_uv_scroll: Some([u_speed, 0.0]),
                    neon_emissive_boost: 0.62,
                    receive_sun_shadow: false,
                    ..Default::default()
                };
                scene.add_synthetic_item(&name, placed, geom, mat, true, true, false);
            }
        }

        if env_keys.contains("pr_nar_speeder") {
            // 12 sleek Star Wars airspeeders strictly outside playable plazas/bridges:
            // deep chasm lanes (z <= -11m) + wide/high skyline canyon lanes (z >= +16m)
            let speeder_tracks: [(f32, f32, f32); 12] = [
                (metrics.xy_radius * 0.66, -16.5, 0.20),
                (metrics.xy_radius * 0.78, -12.0, -0.23),
                (sky_radius * 0.50, -14.5, 0.17),
                (sky_radius * 0.60, -11.0, -0.18),
                (metrics.xy_radius * 0.92, 16.5, 0.21),
                (metrics.xy_radius * 1.02, 20.5, -0.19),
                (sky_radius * 0.58, 18.0, 0.16),
                (sky_radius * 0.66, 24.5, -0.15),
                (sky_radius * 0.74, 28.0, 0.14),
                (sky_radius * 0.80, 34.0, -0.13),
                (sky_radius * 0.86, 22.0, 0.12),
                (sky_radius * 0.90, 40.0, -0.11),
            ];
            for (s, &(r_track, z_off, speed)) in speeder_tracks.iter().enumerate() {
                let min_r = if z_off > 0.0 {
                    (metrics.xy_radius * 0.86).max(36.0)
                } else {
                    (metrics.xy_radius * 0.62).max(26.0)
                };
                let rx0 = r_track.clamp(min_r, sky_radius - 16.0);
                let ry0 = (rx0 * if s % 2 == 0 { 0.92 } else { 1.07 }).clamp(min_r, sky_radius - 16.0);
                let z_base0 = metrics.floor_z + z_off;
                let phase = (s as f32 / speeder_tracks.len() as f32) * TAU;
                let Some((rx, ry, z_base)) = resolve_clear_speeder_orbit(
                    &mut static_grid,
                    metrics.center,
                    rx0,
                    ry0,
                    z_base0,
                    0.85,
                    speed,
                    phase,
                    sky_radius,
                ) else {
                    continue;
                };
                let (init_pos, init_yaw) = speeder_transform(
                    metrics.center,
                    rx,
                    ry,
                    z_base,
                    0.85,
                    speed,
                    phase,
                    scene.time,
                );
                let inst_idx = add_glb_prop_anchor(scene, "pr_nar_speeder", init_pos, init_yaw, true);
                state.speeders.push(SpeederOrbit {
                    instance: inst_idx,
                    center: metrics.center,
                    radius_x: rx,
                    radius_y: ry,
                    z_base,
                    z_bob: 0.85,
                    angular_speed: speed,
                    phase,
                });
            }
        }
    }

    // --- Pillar 2 & 3: Geometry-Cleared Grounded Props, Overhead Gantries & 16-Tile Canon Signage ---
    // Gather a generous pool of walkway-edge candidates so skipping colliding spots never starves
    // module richness while enforcing exact 0.35m 3D clearance from every room & placeable mesh!
    let is_301 = module.eq_ignore_ascii_case("301nar");
    let edge_candidates = find_walkway_edge_anchors(&module, area, &metrics, 72, 3.0);

    let ledge_target = match district {
        NarDistrict::Poor => 26,
        NarDistrict::Affluent => 22,
        NarDistrict::ToxicJekk => 18,
    };
    let mut placed_standing_positions: Vec<Vec3> = Vec::new();
    let mut standing_idx = 0usize;
    for &anchor in &edge_candidates {
        if placed_standing_positions.len() >= ledge_target {
            break;
        }
        if placed_standing_positions
            .iter()
            .any(|&p| (p - anchor.walk_pos).length_squared() < 4.4 * 4.4)
        {
            continue;
        }
        let prop_resref = match district {
            NarDistrict::Affluent => match standing_idx % 5 {
                0 | 2 => "pr_nar_neon_pillar",
                1 | 3 => "pr_nar_bounty_kiosk",
                _ => {
                    if env_keys.contains("pr_nar_reclaimed_stall") {
                        "pr_nar_reclaimed_stall"
                    } else {
                        "pr_nar_neon_pillar"
                    }
                }
            },
            NarDistrict::Poor => match standing_idx % 4 {
                0 => "pr_nar_shanty_awning",
                1 => {
                    if env_keys.contains("pr_nar_reclaimed_stall") {
                        "pr_nar_reclaimed_stall"
                    } else {
                        "pr_nar_shanty_awning"
                    }
                }
                2 => "pr_nar_vent_stack",
                _ => "pr_nar_neon_pillar",
            },
            NarDistrict::ToxicJekk => {
                if standing_idx % 3 == 2 {
                    "pr_nar_neon_pillar"
                } else {
                    "pr_nar_vent_stack"
                }
            }
        };
        if !env_keys.contains(prop_resref) {
            standing_idx += 1;
            continue;
        }
        if let Some((pos, obb)) = resolve_clear_standing(
            &module,
            area,
            &metrics,
            &mut static_grid,
            &placed_obbs,
            anchor,
            prop_resref,
        ) {
            add_glb_prop_anchor(scene, prop_resref, pos, anchor.facing, true);
            placed_obbs.push(obb);
            placed_standing_positions.push(pos);
            standing_idx += 1;

            if state.lights.len() < 16 {
                let (col, freq, depth) = district_accent_light(district, standing_idx);
                push_nar_neon_light(
                    scene,
                    &mut state.lights,
                    pos + Vec3::Z * 2.15,
                    col,
                    10.5,
                    freq,
                    (standing_idx as f32) * 0.85,
                    depth,
                );
            }
        }
    }

    // Overhead reclaimed utility cable gantries spanning poor/toxic corridors & alleys (`z >= floor + 2.85m`),
    // verified against exact 3D ceiling/wall/arch geometry. Strictly skipped in Affluent modules!
    if env_keys.contains("pr_nar_cable_arch") {
        let arch_max = match district {
            NarDistrict::Poor => 12,
            NarDistrict::ToxicJekk => 8,
            NarDistrict::Affluent => 0,
        };
        if arch_max > 0 {
            let corridor_arches = find_corridor_overhead_anchors(&module, area, &metrics, arch_max * 2, 3.25, 9.5);
            let mut placed_arches = 0usize;
            for (pos_base, fz, facing_base) in corridor_arches {
                if placed_arches >= arch_max {
                    break;
                }
                if let Some((pos, facing, obb)) =
                    resolve_clear_cable_arch(&mut static_grid, &placed_obbs, pos_base, fz, facing_base)
                {
                    add_glb_prop_anchor(scene, "pr_nar_cable_arch", pos, facing, true);
                    placed_obbs.push(obb);
                    placed_arches += 1;
                    if state.lights.len() < 22 && placed_arches % 2 == 1 {
                        let (col, freq, depth) = district_accent_light(district, placed_arches);
                        push_nar_neon_light(
                            scene,
                            &mut state.lights,
                            pos - Vec3::Z * 0.15,
                            col,
                            9.5,
                            freq,
                            (placed_arches as f32) * 1.15,
                            depth,
                        );
                    }
                }
            }
        }
    }

    // Overhead canon Aurebesh signage:
    // - Exact 0.35m 3D clearance from ALL static room/placeable/door geometry + line-of-sight guard
    // - 16 distinct 4x4 atlas sign silhouettes (octagons, circles, shields, slanted wings, notched
    //   tablets, riveted plates, wide scrolling tickers) + 8 distinct vertical pennants
    // - Zero adjacent repeats + ~2:1 ratio of varied atlas signs to 3D GLB marquees/billboards
    let is_low_ceiling = !has_chasm || has_low_interior_ceiling(&module);
    let open_sky_exterior = has_chasm && !is_low_ceiling;
    let sign_base_z = if is_low_ceiling { 2.75 } else { 3.90 };
    let min_headroom = if is_low_ceiling { 2.10 } else { 2.45 };
    let overhead_target = if is_low_ceiling { 26 } else { 32 };

    let mut placed_overhead_anchors: Vec<Vec3> = Vec::new();
    let mut placed_sign_tiles: Vec<(Vec3, usize)> = Vec::new();
    let mut placed_vert_tiles: Vec<(Vec3, usize)> = Vec::new();
    let mut sign_cursor = 0usize;
    let mut vert_cursor = 0usize;
    let mut last_sign_tile: Option<usize> = None;
    let mut last_vert_tile: Option<usize> = None;
    let mut overhead_idx = 0usize;
    let mut glb_sign_count = 0usize;
    let mut banner_count = 0usize;

    for &anchor in &edge_candidates {
        if placed_overhead_anchors.len() >= overhead_target {
            break;
        }
        if placed_overhead_anchors
            .iter()
            .any(|&p| (p - anchor.walk_pos).length_squared() < 4.1 * 4.1)
        {
            continue;
        }

        // Every 3rd clear anchor gets a 3D framed GLB (`pr_nar_holo_billboard` or
        // `pr_nar_neon_marquee`), while the remaining ~67% showcase the 16 varied atlas signs!
        let want_glb = (overhead_idx % 3 == 0) && glb_sign_count < 10;
        let mut placed_pos: Option<Vec3> = None;

        if want_glb {
            let prefer_billboard = open_sky_exterior
                && (glb_sign_count % 2 == 1)
                && env_keys.contains("pr_nar_holo_billboard");
            let try_order: &[(&str, f32)] = if prefer_billboard {
                &[
                    ("pr_nar_holo_billboard", sign_base_z + 1.45),
                    ("pr_nar_neon_marquee", sign_base_z),
                ]
            } else {
                &[(
                    "pr_nar_neon_marquee",
                    if is_low_ceiling { sign_base_z - 0.35 } else { sign_base_z },
                )]
            };

            for &(resref, z_nom) in try_order {
                if !env_keys.contains(resref) {
                    continue;
                }
                let (lmin, lmax) = glb_prop_local_bounds(resref);
                if let Some((pos, obb)) = resolve_clear_overhead(
                    &mut static_grid,
                    &placed_obbs,
                    anchor,
                    0.55,
                    z_nom,
                    min_headroom,
                    lmin,
                    lmax,
                    is_low_ceiling,
                    is_301,
                ) {
                    add_glb_prop_anchor(scene, resref, pos, anchor.facing, true);
                    placed_obbs.push(obb);
                    placed_pos = Some(pos);
                    glb_sign_count += 1;
                    break;
                }
            }
        }

        // Standalone varied-silhouette canon Aurebesh sign (+ flush emitter rail on rectangular signs)
        if placed_pos.is_none() {
            let tile = pick_non_repeating_tile(
                sign_pool,
                &mut sign_cursor,
                anchor.walk_pos,
                &placed_sign_tiles,
                last_sign_tile,
                16.0,
            );
            let spec = sign_tile_spec(tile, is_low_ceiling);
            let bar_extra_bot = if spec.has_bottom_bar { 0.08 } else { 0.0 };
            let lmin = Vec3::new(-spec.width * 0.5 - 0.04, -0.06, -spec.height * 0.5 - bar_extra_bot);
            let lmax = Vec3::new(spec.width * 0.5 + 0.04, 0.06, spec.height * 0.5);
            let z_nom = sign_base_z
                + if open_sky_exterior && banner_count % 4 == 2 {
                    1.15
                } else if is_low_ceiling {
                    0.0
                } else {
                    0.25
                };

            if let Some((pos, obb)) = resolve_clear_overhead(
                &mut static_grid,
                &placed_obbs,
                anchor,
                0.55,
                z_nom,
                min_headroom,
                lmin,
                lmax,
                is_low_ceiling,
                is_301,
            ) {
                if let Some(sign_tex) = tex_bundle.signs[tile].clone() {
                    let geom = build_marquee_banner_geometry(spec.width, spec.height);
                    let name = format!("__pr_nar_banner_{overhead_idx}_t{tile}");
                    let placed_item = Placed {
                        kind: ObjectKind::Placeable,
                        object: None,
                        model: name.clone(),
                        position: [pos.x, pos.y, pos.z],
                        facing: anchor.facing,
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
                        diffuse_texture: Some(sign_tex),
                        blending: Blend::Normal,
                        diffuse: Vec3::ZERO,
                        ambient: Vec3::ZERO,
                        self_illum: Vec3::ONE,
                        two_sided: true,
                        uv_pulse_hz: if district == NarDistrict::Poor {
                            1.25 + (overhead_idx as f32 % 3.0) * 0.42
                        } else {
                            0.46 + (overhead_idx as f32 % 4.0) * 0.14
                        },
                        neon_emissive_boost: 1.28,
                        linear_uv_scroll: spec.uv_scroll,
                        receive_sun_shadow: false,
                        ..Default::default()
                    };
                    scene.add_synthetic_item(&name, placed_item, geom, mat, false, true, true);
                    placed_obbs.push(obb);
                    placed_pos = Some(pos);
                    placed_sign_tiles.push((pos, tile));
                    last_sign_tile = Some(tile);
                    banner_count += 1;

                    if spec.has_bottom_bar
                        && let Some(bar_tex) = load_neon_bar_texture(res, spec.bar_key, spec.bar_rgb)
                    {
                        let bar_geom = build_neon_bar_geometry(spec.width + 0.08, 0.08, 0.07);
                        let bar_name = format!("__pr_nar_neon_bar_{overhead_idx}");
                        let bar_placed = Placed {
                            kind: ObjectKind::Placeable,
                            object: None,
                            model: bar_name.clone(),
                            position: [pos.x, pos.y, pos.z - spec.height * 0.5 - 0.04],
                            facing: anchor.facing,
                            head: None,
                            head_texture: None,
                            texture: None,
                            tweak_colour: None,
                            animation: None,
                            weapons: Vec::new(),
                            client: None,
                            template: bar_name.clone(),
                        };
                        let bar_mat = Material {
                            diffuse_texture: Some(bar_tex),
                            blending: Blend::Normal,
                            diffuse: Vec3::ZERO,
                            ambient: Vec3::ZERO,
                            self_illum: Vec3::ONE,
                            two_sided: true,
                            uv_pulse_hz: 0.42 + (overhead_idx as f32 % 4.0) * 0.16,
                            neon_emissive_boost: 1.22,
                            receive_sun_shadow: false,
                            ..Default::default()
                        };
                        scene.add_synthetic_item(&bar_name, bar_placed, bar_geom, bar_mat, false, true, true);
                    }
                }
            }
        }

        if let Some(pos) = placed_pos {
            placed_overhead_anchors.push(anchor.walk_pos);
            overhead_idx += 1;

            // Tall vertical hanging SWTOR Aurebesh pennant banners on open-sky exterior chasm rims
            // (independently cleared with 0.35m 3D SAT check + non-repeating strip selection!)
            if open_sky_exterior && overhead_idx % 2 == 1 && placed_vert_tiles.len() < 10 {
                let vtile = pick_non_repeating_tile(
                    vert_pool,
                    &mut vert_cursor,
                    anchor.walk_pos,
                    &placed_vert_tiles,
                    last_vert_tile,
                    18.0,
                );
                let (vw, vh) = (0.86f32, 3.05f32);
                let vlmin = Vec3::new(-vw * 0.5, -0.06, -vh * 0.5);
                let vlmax = Vec3::new(vw * 0.5, 0.06, vh * 0.5);
                let right = Vec3::new(anchor.facing.cos(), anchor.facing.sin(), 0.0);
                let v_anchor = EdgeAnchor {
                    walk_pos: anchor.walk_pos + right * 2.55,
                    outward: anchor.outward,
                    facing: anchor.facing,
                };
                if let Some((vpos, vobb)) = resolve_clear_overhead(
                    &mut static_grid,
                    &placed_obbs,
                    v_anchor,
                    0.95,
                    sign_base_z + 0.95,
                    2.20,
                    vlmin,
                    vlmax,
                    false,
                    is_301,
                ) && let Some(vsign_tex) = tex_bundle.vert_signs[vtile].clone()
                {
                    let vgeom = build_marquee_banner_geometry(vw, vh);
                    let vname = format!("__pr_nar_vbanner_{overhead_idx}_s{vtile}");
                    let vplaced = Placed {
                        kind: ObjectKind::Placeable,
                        object: None,
                        model: vname.clone(),
                        position: [vpos.x, vpos.y, vpos.z],
                        facing: anchor.facing,
                        head: None,
                        head_texture: None,
                        texture: None,
                        tweak_colour: None,
                        animation: None,
                        weapons: Vec::new(),
                        client: None,
                        template: vname.clone(),
                    };
                    let vmat = Material {
                        diffuse_texture: Some(vsign_tex),
                        blending: Blend::Normal,
                        diffuse: Vec3::ZERO,
                        ambient: Vec3::ZERO,
                        self_illum: Vec3::ONE,
                        two_sided: true,
                        uv_pulse_hz: 0.48 + (overhead_idx as f32 % 3.0) * 0.18,
                        neon_emissive_boost: 1.24,
                        // Lock silhouette cutout & top icon cleanly (no vertical UV scroll!)
                        linear_uv_scroll: None,
                        receive_sun_shadow: false,
                        ..Default::default()
                    };
                    scene.add_synthetic_item(&vname, vplaced, vgeom, vmat, false, true, true);
                    placed_obbs.push(vobb);
                    placed_vert_tiles.push((vpos, vtile));
                    last_vert_tile = Some(vtile);
                }
            }

            if state.lights.len() < 22 {
                let (col, freq, depth) = district_accent_light(district, overhead_idx);
                push_nar_neon_light(
                    scene,
                    &mut state.lights,
                    pos,
                    col,
                    10.5,
                    freq,
                    (overhead_idx as f32) * 0.85,
                    depth,
                );
            }
        }
    }

    scene.nar_shaddaa = Some(state);
}

fn resolve_clear_speeder_orbit(
    grid: &mut StaticGeometryGrid,
    center: Vec3,
    mut rx: f32,
    mut ry: f32,
    mut z_base: f32,
    z_bob: f32,
    angular_speed: f32,
    phase: f32,
    sky_radius: f32,
) -> Option<(f32, f32, f32)> {
    let max_r = (sky_radius - 14.0).max(rx);
    let lmin = Vec3::new(-1.6, -2.6, -0.5);
    let lmax = Vec3::new(1.6, 2.6, 1.1);
    let period = TAU / angular_speed.abs().max(0.05);
    for _attempt in 0..14 {
        let mut hit = false;
        for k in 0..36 {
            let t = (k as f32 / 36.0) * period;
            let (pos, yaw) = speeder_transform(center, rx, ry, z_base, z_bob, angular_speed, phase, t);
            let obb = PlacedObb {
                pos,
                facing: yaw,
                local_min: lmin,
                local_max: lmax,
            };
            if grid.intersects_obb(obb, 2.0, 1.5, 1.5) {
                hit = true;
                break;
            }
        }
        if !hit {
            return Some((rx, ry, z_base));
        }
        rx = (rx + 12.0).min(max_r);
        ry = (ry + 12.0).min(max_r);
        z_base += if z_base < center.z { -8.0 } else { 9.0 };
    }
    None
}

fn speeder_transform(
    center: Vec3,
    rx: f32,
    ry: f32,
    z_base: f32,
    z_bob: f32,
    angular_speed: f32,
    phase: f32,
    time: f32,
) -> (Vec3, f32) {
    let theta = phase + angular_speed * time.max(0.0);
    let x = center.x + rx * theta.cos();
    let y = center.y + ry * theta.sin();
    let z = z_base + (theta * 2.0 + phase).sin() * z_bob;
    let vx = -rx * theta.sin() * angular_speed;
    let vy = ry * theta.cos() * angular_speed;
    let yaw = vy.atan2(vx) - FRAC_PI_2;
    (Vec3::new(x, y, z), yaw)
}

/// Steps animated Nar Shaddaa sky-speeders and flickering architectural lights for scene `time`.
pub fn update_nar_shaddaa(scene: &mut Scene, time: f32) {
    let Some(state) = scene.nar_shaddaa.as_ref() else {
        return;
    };

    for sp in &state.speeders {
        let Some(inst) = scene.instances.get_mut(sp.instance) else {
            continue;
        };
        let (pos, yaw) = speeder_transform(
            sp.center,
            sp.radius_x,
            sp.radius_y,
            sp.z_base,
            sp.z_bob,
            sp.angular_speed,
            sp.phase,
            time,
        );
        inst.placed.position = [pos.x, pos.y, pos.z];
        inst.placed.facing = yaw;
        inst.base = Mat4::from_rotation_translation(Quat::from_rotation_z(yaw), pos);
        if !inst.world.is_empty() {
            inst.world[0] = inst.base;
        }
    }

    for fl in &state.lights {
        let Some(light) = scene.lights.get_mut(fl.light_idx) else {
            continue;
        };
        let wave = (time * fl.freq_hz * TAU + fl.phase).sin() * 0.65
            + (time * (fl.freq_hz * 2.37) * TAU + fl.phase * 1.7).sin() * 0.35;
        let mod_scale = (1.0 - fl.flicker_depth * 0.5) + wave * (fl.flicker_depth * 0.5);
        let c = fl.base_color * mod_scale.max(0.35);
        light.colour = c;
        light.plain = c;
        light.radius = fl.base_radius;
        light.lights_objects = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_modules_and_371nar_exclusion() {
        for m in [
            "301nar", "302nar", "303nar", "304nar", "305nar", "306nar", "307nar", "350nar",
            "351nar", "352nar",
        ] {
            assert!(is_nar_shaddaa_module(m), "{m} should be targeted");
            assert!(classify_district(m).is_some());
        }
        assert!(!is_nar_shaddaa_module("371nar"));
        assert!(!is_nar_shaddaa_module("371NAR"));
        assert!(classify_district("371nar").is_none());
        assert!(!is_nar_shaddaa_module("601dan"));
    }

    #[test]
    fn affluent_vs_poor_classification() {
        assert_eq!(classify_district("301nar"), Some(NarDistrict::Affluent));
        assert_eq!(classify_district("306nar"), Some(NarDistrict::Affluent));
        assert_eq!(classify_district("307nar"), Some(NarDistrict::Affluent));
        assert_eq!(classify_district("351nar"), Some(NarDistrict::Affluent));
        assert_eq!(classify_district("352nar"), Some(NarDistrict::Affluent));

        assert_eq!(classify_district("302nar"), Some(NarDistrict::Poor));
        assert_eq!(classify_district("303nar"), Some(NarDistrict::Poor));
        assert_eq!(classify_district("350nar"), Some(NarDistrict::Poor));

        assert_eq!(classify_district("304nar"), Some(NarDistrict::ToxicJekk));
        assert_eq!(classify_district("305nar"), Some(NarDistrict::ToxicJekk));
    }

    #[test]
    fn reserved_301nar_bazaar_and_korr_zones_protected() {
        assert!(is_reserved_301nar_floor_zone(-10.0, 24.0));
        assert!(is_reserved_301nar_floor_zone(-24.2, 3.0));
        assert!(is_reserved_301nar_floor_zone(24.6, -9.5));
        assert!(is_reserved_301nar_floor_zone(21.8, -16.0));
        assert!(is_reserved_301nar_floor_zone(27.4, -16.0));
        assert!(is_reserved_301nar_floor_zone(24.6, -18.0));
        assert!(!is_reserved_301nar_floor_zone(45.0, 45.0));
    }

    #[test]
    fn skybox_geometry_uses_single_wrap_and_closed_chasm_cap() {
        let geom = build_nar_skybox_geometry(200.0);
        let max_u = geom.uv0.iter().map(|uv| uv[0]).fold(0.0f32, f32::max);
        let min_z = geom.positions.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
        assert!((max_u - 1.0).abs() < 1e-4, "skybox should wrap 1.0x for single Nal Hutta, got {max_u}");
        assert!(min_z <= -160.0, "skybox lower chasm cap must extend cleanly below horizon: {min_z}");
    }

    #[test]
    fn inward_facing_and_banner_uv_read_left_to_right_from_plaza() {
        // Ray along +X (angle = 0): plaza is at -X, sign sits at +X.
        let yaw = facing_inward_for_ray(0.0);
        let rot = Quat::from_rotation_z(yaw);
        let local_front_neg_y = rot * Vec3::NEG_Y;
        // Front (-Y) MUST point inward toward the plaza (-X)
        assert!((local_front_neg_y - Vec3::NEG_X).length() < 1e-5, "front={local_front_neg_y:?}");
        // Viewer standing at plaza (-X) looking toward sign (+X) with +Z up has screen-left = +Y
        let viewer_forward = Vec3::X;
        let viewer_right = viewer_forward.cross(Vec3::Z); // -Y
        let viewer_left = -viewer_right; // +Y
        let geom = build_marquee_banner_geometry(4.0, 1.0);
        let p_u0 = rot * Vec3::from(geom.positions[0]); // uv.x == 0.0
        let p_u1 = rot * Vec3::from(geom.positions[1]); // uv.x == 1.0
        assert!(p_u0.dot(viewer_left) > 1.0, "u=0 must lie on viewer screen-left: {p_u0:?}");
        assert!(p_u1.dot(viewer_right) > 1.0, "u=1 must lie on viewer screen-right: {p_u1:?}");
    }

    #[test]
    fn update_nar_shaddaa_animates_speeders_and_flickers_lights() {
        let mut scene = Scene::blank();
        let spd_idx = add_glb_prop_anchor(&mut scene, "pr_nar_speeder", Vec3::ZERO, 0.0, true);
        let mut lights = Vec::new();
        push_nar_neon_light(
            &mut scene,
            &mut lights,
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(0.95, 0.70, 0.24),
            10.0,
            1.5,
            0.0,
            0.30,
        );
        scene.nar_shaddaa = Some(NarShaddaaState {
            module: "306nar".to_string(),
            district: Some(NarDistrict::Affluent),
            speeders: vec![SpeederOrbit {
                instance: spd_idx,
                center: Vec3::ZERO,
                radius_x: 40.0,
                radius_y: 40.0,
                z_base: 5.0,
                z_bob: 1.0,
                angular_speed: 0.4,
                phase: 0.0,
            }],
            lights,
        });

        update_nar_shaddaa(&mut scene, 0.1);
        let p0 = scene.instances[spd_idx].placed.position;
        let c0 = scene.lights[0].colour;

        update_nar_shaddaa(&mut scene, 1.3);
        let p1 = scene.instances[spd_idx].placed.position;
        let c1 = scene.lights[0].colour;

        assert!((Vec3::from(p1) - Vec3::from(p0)).length() > 1.0);
        assert!((c1 - c0).length() > 0.01);
    }

    #[test]
    fn static_geometry_grid_sat_collision_and_clear_shift() {
        // Synthetic wall along X = 2.0 (Y in [-5, 5], Z in [0, 6])
        let mut grid = StaticGeometryGrid {
            tris: vec![
                StaticTri {
                    a: Vec3::new(2.0, -5.0, 0.0),
                    b: Vec3::new(2.0, 5.0, 0.0),
                    c: Vec3::new(2.0, 5.0, 6.0),
                    min_z: 0.0,
                    max_z: 6.0,
                },
                StaticTri {
                    a: Vec3::new(2.0, -5.0, 0.0),
                    b: Vec3::new(2.0, 5.0, 6.0),
                    c: Vec3::new(2.0, -5.0, 6.0),
                    min_z: 0.0,
                    max_z: 6.0,
                },
            ],
            cells: HashMap::new(),
            seen_stamp: vec![0, 0],
            stamp: 0,
        };
        for cx in -1..=2 {
            for cy in -3..=3 {
                grid.cells.insert((cx, cy), vec![0, 1]);
            }
        }

        // Box straddling wall at X = 2.0 collides; box at X = 1.8 within 0.35m margin ALSO collides!
        let clipped = PlacedObb {
            pos: Vec3::new(1.80, 0.0, 3.5),
            facing: -FRAC_PI_2,
            local_min: Vec3::new(-1.5, -0.06, -0.6),
            local_max: Vec3::new(1.5, 0.06, 0.6),
        };
        assert!(grid.intersects_obb(clipped, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M));

        // Resolver shifts nominal candidate at X = 1.95 (walk_pos = 1.4, outward = +X, nom = 0.55)
        // cleanly inward away from the wall into verified visible open space (`X <= 1.59`)!
        let anchor = EdgeAnchor {
            walk_pos: Vec3::new(1.40, 0.0, 0.0),
            outward: Vec3::X,
            facing: facing_inward_for_ray(0.0),
        };
        let (pos, obb) = resolve_clear_overhead(
            &mut grid,
            &[],
            anchor,
            0.55,
            3.5,
            2.2,
            Vec3::new(-1.4, -0.06, -0.6),
            Vec3::new(1.4, 0.06, 0.6),
            false,
            false,
        )
        .expect("should shift into clear space on player's side of wall");
        assert!(pos.x <= 1.59, "shifted sign must clear wall at X=2.0 by >=0.35m, got x={}", pos.x);
        assert!(!grid.intersects_obb(obb, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M, CLEARANCE_MARGIN_M));
        assert!(!grid.segment_blocked(Vec3::new(1.40, 0.0, 1.65), pos));
    }

    #[test]
    fn real_nar_shaddaa_metrics_and_skybox_diagnostics() {
        let install = std::path::Path::new(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        if !install.is_dir() || vanilla_lighting_override_disabled() {
            return;
        }
        for module in ["301nar", "302nar", "303nar", "306nar"] {
            let mut res = Resources::new(install, Some(module), crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
            let area = Area::load(&mut res, module, true).unwrap();
            let scene = Scene::build(&mut res, &area, 1.0);
            let ns = scene.nar_shaddaa.as_ref().expect("nar_shaddaa state");
            let banner_count = scene.items.iter().filter(|i| i.name.starts_with("__pr_nar_banner_")).count();
            let vbanner_count = scene.items.iter().filter(|i| i.name.starts_with("__pr_nar_vbanner_")).count();
            let bar_count = scene.items.iter().filter(|i| i.name.starts_with("__pr_nar_neon_bar_")).count();
            let ring_count = scene.items.iter().filter(|i| i.name.starts_with("__pr_nar_traffic_ring_")).count();
            let distinct_banner_textures: HashSet<String> = scene
                .items
                .iter()
                .filter(|i| i.name.starts_with("__pr_nar_banner_") || i.name.starts_with("__pr_nar_vbanner_"))
                .filter_map(|i| i.material.diffuse_texture.as_ref().map(|t| t.name.clone()))
                .collect();
            let glb_prop_count = scene
                .instances
                .iter()
                .filter(|i| i.placed.model.starts_with("pr_nar_") && i.placed.model != "pr_nar_speeder")
                .count();
            eprintln!(
                "[{module}] banners={banner_count} vbanners={vbanner_count} bars={bar_count} glb_props={glb_prop_count} distinct_sign_tex={}",
                distinct_banner_textures.len()
            );

            let sky_item = scene.items.iter().find(|i| i.name == "__pr_nar_skybox").expect("missing __pr_nar_skybox");
            assert!(
                sky_item.material.neon_emissive_boost <= 1.05,
                "{module} skybox must not have neon emissive blowout: {}",
                sky_item.material.neon_emissive_boost
            );
            assert!(ring_count >= 4, "{module} expected >=4 traffic rings, got {ring_count}");
            assert!(banner_count >= 8, "{module} expected >=8 banners, got {banner_count}");
            assert!(bar_count >= 8, "{module} expected >=8 neon bars, got {bar_count}");
            if module == "301nar" {
                assert!(
                    distinct_banner_textures.len() >= 6,
                    "301nar expected >=6 distinct sign textures, got {}: {:?}",
                    distinct_banner_textures.len(),
                    distinct_banner_textures
                );
            }
            assert!(!ns.lights.is_empty(), "{module} expected localized lights");
            for fl in &ns.lights {
                assert_eq!(scene.lights[fl.light_idx].owner, usize::MAX, "{module} light must use owner=usize::MAX");
            }
            for ring in scene.items.iter().filter(|i| i.name.starts_with("__pr_nar_traffic_ring_")) {
                assert!(ring.material.neon_emissive_boost <= 0.70, "{module} traffic ring emissive too bright: {}", ring.material.neon_emissive_boost);
            }
            if module == "306nar" {
                let arch_cnt = scene.instances.iter().filter(|i| i.placed.model == "pr_nar_cable_arch").count();
                assert_eq!(arch_cnt, 0, "306nar Promenade must never spawn industrial cable arches in its low ceiling");
            }

            // Independent 3D SAT audit: EVERY spawned Nar Shaddaa sign, banner, vertical banner,
            // emitter rail, marquee, billboard, standing prop, and cable arch MUST have >= 0.35m
            // clearance from ALL static room/placeable/door triangles in the scene!
            let mut audit_grid = StaticGeometryGrid::from_scene(&scene);
            let mut collisions = Vec::new();
            for item in &scene.items {
                if item.name.starts_with("__pr_nar_banner_")
                    || item.name.starts_with("__pr_nar_vbanner_")
                    || item.name.starts_with("__pr_nar_neon_bar_")
                {
                    let inst = &scene.instances[item.instance];
                    let mut lmin = Vec3::splat(f32::MAX);
                    let mut lmax = Vec3::splat(f32::MIN);
                    for p in &item.geometry.positions {
                        let v = Vec3::from(*p);
                        lmin = lmin.min(v);
                        lmax = lmax.max(v);
                    }
                    let obb = PlacedObb {
                        pos: Vec3::from(inst.placed.position),
                        facing: inst.placed.facing,
                        local_min: lmin,
                        local_max: lmax,
                    };
                    if audit_grid.intersects_obb(
                        obb,
                        CLEARANCE_MARGIN_M - 0.02,
                        CLEARANCE_MARGIN_M - 0.02,
                        CLEARANCE_MARGIN_M - 0.02,
                    ) {
                        collisions.push(format!("{} @ {:?}", item.name, inst.placed.position));
                    }
                }
            }
            for inst in &scene.instances {
                let m = inst.placed.model.as_str();
                if m.starts_with("pr_nar_") && m != "pr_nar_speeder" {
                    let (lmin, lmax) = glb_prop_local_bounds(m);
                    let obb = PlacedObb {
                        pos: Vec3::from(inst.placed.position),
                        facing: inst.placed.facing,
                        local_min: lmin,
                        local_max: lmax,
                    };
                    let bot_margin = if is_standing_prop_resref(m) {
                        0.0
                    } else {
                        CLEARANCE_MARGIN_M - 0.02
                    };
                    if audit_grid.intersects_obb(
                        obb,
                        CLEARANCE_MARGIN_M - 0.02,
                        bot_margin,
                        CLEARANCE_MARGIN_M - 0.02,
                    ) {
                        collisions.push(format!("{m} @ {:?}", inst.placed.position));
                    }
                }
            }
            // Also verify all orbiting sky-speeders clear static room/chasm masonry across 36 angles!
            for (s_idx, sp) in ns.speeders.iter().enumerate() {
                let period = TAU / sp.angular_speed.abs().max(0.05);
                for k in 0..36 {
                    let t = (k as f32 / 36.0) * period;
                    let (pos, yaw) = speeder_transform(
                        sp.center,
                        sp.radius_x,
                        sp.radius_y,
                        sp.z_base,
                        sp.z_bob,
                        sp.angular_speed,
                        sp.phase,
                        t,
                    );
                    let obb = PlacedObb {
                        pos,
                        facing: yaw,
                        local_min: Vec3::new(-1.5, -2.5, -0.4),
                        local_max: Vec3::new(1.5, 2.5, 1.0),
                    };
                    if audit_grid.intersects_obb(obb, 1.0, 1.0, 1.0) {
                        collisions.push(format!("speeder[{s_idx}] @ angle {k}/36 {pos:?}"));
                        break;
                    }
                }
            }
            assert!(
                collisions.is_empty(),
                "{module} had {} static-geometry clipping violations: {:?}",
                collisions.len(),
                collisions
            );

            if let Some(sim) = &area.sim {
                for inst in &scene.instances {
                    if is_standing_prop_resref(inst.placed.model.as_str()) {
                        let [x, y, z] = inst.placed.position;
                        assert!(
                            !sim.walkmesh.position_walkable([x, y, z + 1.5]).unwrap_or(false),
                            "{module} standing prop {} intruded onto walkable floor at {:?}",
                            inst.placed.model,
                            inst.placed.position
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn gpu_renders_nar_skybox_and_banners() {
        let Some(pack_dir) = crate::discover_pack_dir() else {
            return;
        };
        let sky_path = pack_dir.join("textures").join("pr_nar_skyline.png");
        if !sky_path.is_file() {
            return;
        }
        let mut scene = Scene::blank();
        let bytes = std::fs::read(&sky_path).unwrap();
        let (w, h, rgba) = crate::env_overhaul::decode_png_rgba(&bytes).unwrap();
        let tex = Rc::new(make_rgba_loaded_texture("__pr_nar_sky_test", w, h, rgba));
        let geom = build_nar_skybox_geometry(160.0);
        let placed = Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "__pr_nar_skybox".to_string(),
            position: [0.0, 0.0, 0.0],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            template: "__pr_nar_skybox".to_string(),
        };
        let mat = Material {
            diffuse_texture: Some(tex),
            blending: Blend::Normal,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::ONE,
            background: true,
            two_sided: true,
            neon_emissive_boost: 1.0,
            receive_sun_shadow: false,
            ..Default::default()
        };
        scene.add_synthetic_item("__pr_nar_skybox", placed, geom, mat, true, true, false);

        let instance = crate::gpu::preferred_wgpu_instance();
        let Ok(mut gpu) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 1)) else {
            return;
        };
        gpu.load_scene(&scene);
        let cam = crate::camera::Camera::new(Vec3::new(0.0, 0.0, 5.0), 0.0, 5.0);
        let opts = crate::gpu::Options {
            width: 128,
            height: 128,
            samples: 1,
            fog: crate::gpu::FogMode::Game,
            gamma: 1.0,
            clear: [0.0, 0.0, 0.0],
            glow: false,
            soft_shadows: false,
        };
        let rgba_out = gpu.render_rgba(&scene, &cam, &opts, &mut |_, _, _, _| {}).unwrap();
        let non_black = rgba_out.chunks_exact(4).filter(|px| px[0] > 5 || px[1] > 5 || px[2] > 5).count();
        assert!(non_black > 1000, "skybox rendered only {non_black} non-black pixels");

        let install = std::path::Path::new(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        if install.is_dir() && !vanilla_lighting_override_disabled() {
            let mut res = Resources::new(install, Some("306nar"), crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
            let area = Area::load(&mut res, "306nar", true).unwrap();
            let mut rscene = Scene::build(&mut res, &area, 1.5);
            let rcam = crate::camera::Camera::new(Vec3::new(28.0, 0.0, 13.5), 180.0, 4.0);
            rscene.gob_flags.nv2x = crate::render_states::GpuClass::default().nv2x_level_shaders();
            rscene.set_view(rcam.position, rcam.orientation());
            rscene.warm_weather();
            rscene.camera_at = Some(rcam.position);
            rscene.update(2.0);
            if let Ok(mut gpu4) = pollster::block_on(crate::gpu::Gpu::new(&instance, None, 4)) {
                crate::env_overhaul::apply_env_models_to_gpu(&mut gpu4, None);
                gpu4.load_scene(&rscene);
                let mut ropts4 = opts;
                ropts4.width = 320;
                ropts4.height = 180;
                ropts4.samples = 4;
                ropts4.glow = gpu4.initialize_frame_buffer_modifications(true);
                ropts4.soft_shadows = true;
                ropts4.gamma = 0.7256;
                ropts4.clear = rscene.lighting.fog_colour;
                let out306_4 = gpu4.render_rgba(&rscene, &rcam, &ropts4, &mut |_, _, _, _| {}).unwrap();
                let top_px4 = &out306_4[(30 * 320 + 160) * 4..(30 * 320 + 160) * 4 + 4];
                let unique_top4: usize = out306_4[..320 * 60 * 4]
                    .chunks_exact(4)
                    .filter(|px| px[0] != top_px4[0] || px[1] != top_px4[1] || px[2] != top_px4[2])
                    .count();
                assert!(unique_top4 > 1000, "306nar skybox upper frame lacked skyline detail: {unique_top4}");
            }
        }
    }
}
