//! Grass as the engine scatters it: quads on the room
//! walkmesh (AABB) faces whose surface material has grass, placed by the C runtime's rand
//! seeded per face, so the same blades land in the same places.
//!
//! - Scene::virtual method collects each room's AABB parts; Scene::virtual method puts
//! each face into a 2.6 m grid cell of its room (from the corner of the room's walkmesh
//! bounds) by its centroid; gives the face round(area * Grass_Density) blades.
//! - builds the blades: `srand(round(v1.y + v0.x + v2.z))` on the face's world
//! vertices, then per blade six rand calls: three barycentric weights (rand % 10000 /
//! 10000, normalized by their sum), the turn about +Z (2 pi times the fraction), the texture
//! quarter (picked by Grass_Prob_LL/LR/UL/UR, normalized to sum 1 by AurGrassAddInfo), and a
//! height scale 1 + (fraction - 0.5) * 0.4 applied to the top edge. The quad is
//! Grass_QuadSize wide and high, standing on the point.
//! - draws a cell with culling off, alpha test GL_GREATER 0.4, and fixed-function
//! lighting whose material has no ambient or diffuse: the colour is Grass_Emissive, the
//! alpha a fade by the squared distance from the camera to the cell's bounds (full under
//! 15 m, none past 30 m: 225 and 900 at ).

use std::collections::BTreeMap;

use glam::{Mat4, Vec3};
use tsl_formats::mdl::{Mesh, MeshKind};

/// The grid the engine buckets grass faces in.
pub const CELL_SIZE: f32 = 2.6;
/// glAlphaFunc reference while grass draws.
pub const ALPHA_TEST: f32 = 0.4;
pub const FADE_START: f32 = 225.0;
pub const FADE_END: f32 = 900.0;

/// The area's grass settings (.are Grass_*).
#[derive(Clone, Debug, PartialEq)]
pub struct GrassSettings {
    pub texture: String,
    pub density: f32,
    pub quad_size: f32,
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub emissive: [f32; 3],
    /// LL, LR, UL, UR, normalized to sum 1.
    pub probabilities: [f32; 4],
}

impl GrassSettings {
    pub fn active(&self) -> bool {
        self.density > 0.0 && self.quad_size > 0.0 && !self.texture.is_empty()
    }
}

/// The Microsoft C runtime's rand: a 32-bit LCG returning bits 16..30.
#[derive(Clone, Copy, Debug)]
pub struct MsvcRand(u32);

impl MsvcRand {
    pub fn seed(seed: i32) -> MsvcRand {
        MsvcRand(seed as u32)
    }

    pub fn rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214013).wrapping_add(2531011);
        ((self.0 >> 16) & 0x7fff) as i32
    }

    /// `(float)(rand % 10000) / 10000.0`, as the grass code computes its fractions.
    pub fn fraction(&mut self) -> f32 {
        (self.rand() % 10000) as f32 / 10000.0
    }
}

/// x87 FISTP in its default mode: round half to even.
fn round_even(v: f64) -> i32 {
    v.round_ties_even() as i32
}

/// One grass blade's quad: corners bottom-left, bottom-right, top-right, top-left, and their
/// texture coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct Blade {
    pub corners: [Vec3; 4],
    pub uvs: [[f32; 2]; 4],
    pub normal: Vec3,
}

/// The blades of one face, from its world-space corners.
pub fn face_blades(v: [Vec3; 3], normal: Vec3, settings: &GrassSettings) -> Vec<Blade> {
    let [v0, v1, v2] = v;
    let area = 0.5 * (v2 - v1).cross(v1 - v0).length();
    let count = round_even((area * settings.density) as f64);
    if count <= 0 {
        return Vec::new();
    }
    let mut rng = MsvcRand::seed(round_even(v1.y as f64 + v0.x as f64 + v2.z as f64));
    let half = settings.quad_size / 2.0;
    let q = settings.quad_size;
    let corners = [Vec3::new(-half, 0.0, 0.0), Vec3::new(half, 0.0, 0.0), Vec3::new(half, 0.0, q), Vec3::new(-half, 0.0, q)];
    let mut blades = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let (a, b, c) = (rng.fraction(), rng.fraction(), rng.fraction());
        let sum = a + b + c;
        let (a, b, c) = (a / sum, b / sum, c / sum);
        let point = v2 * c + v1 * b + v0 * a;
        let angle = {
            let f = rng.fraction();
            (f + f) * std::f32::consts::PI
        };
        let mut pick = rng.fraction();
        let mut quarter = 0;
        for (i, &p) in settings.probabilities.iter().enumerate() {
            if pick < p {
                quarter = i;
                break;
            }
            pick -= p;
        }
        let u0 = if quarter % 2 == 1 { 0.5 } else { 0.0 };
        let v0q = if (quarter / 2) % 2 == 1 { 0.5 } else { 0.0 };
        let scale = (rng.fraction() - 0.5) * 0.4 + 1.0;
        // Quaternion::Quaternion((0, 0, 1), angle) applied as the engine's matrix form.
        let (s, w) = ((angle / 2.0).sin(), (angle / 2.0).cos());
        let rotate = |p: Vec3| -> Vec3 {
            let (z, ww) = (s, w);
            Vec3::new(
                (1.0 - 2.0 * z * z) * p.x - 2.0 * z * ww * p.y,
                2.0 * z * ww * p.x + (1.0 - 2.0 * z * z) * p.y,
                p.z,
            )
        };
        let blade = Blade {
            corners: [
                rotate(corners[0]) + point,
                rotate(corners[1]) + point,
                rotate(corners[2]) * scale + point,
                rotate(corners[3]) * scale + point,
            ],
            uvs: [[u0, v0q], [u0 + 0.5, v0q], [u0 + 0.5, v0q + 0.5], [u0, v0q + 0.5]],
            normal,
        };
        blades.push(blade);
    }
    blades
}

/// A grid cell's blades and bounds.
#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub blades: Vec<Blade>,
    pub min: Vec3,
    pub max: Vec3,
}

impl Cell {
    /// centre: operator* (the sum, stored) times f32(1 / 2.0)
    /// (vectorComponentMult), which f32 arithmetic gives exactly.
    pub fn centre(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn radius(&self) -> f32 {
        use crate::particles::x87::{magnitude, sub, w};
        (w(magnitude(sub(self.min.to_array(), self.max.to_array()))) / 2.0) as f32
    }

    /// The draw alpha at `camera`.
    pub fn fade(&self, camera: Vec3) -> f32 {
        fade(camera, self.centre(), self.radius())
    }
}

/// squared distance from the camera to a cell's bounds: vector_magnitude of
/// `camera − centre`, less the radius (stored), 0 when inside, squared (stored).
pub fn distance2(camera: Vec3, centre: Vec3, radius: f32) -> f32 {
    use crate::particles::x87::{magnitude, sub};
    let mut d = magnitude(sub(camera.to_array(), centre.to_array())) - radius;
    if d < 0.0 {
        d = 0.0;
    }
    d * d
}

pub fn fade_at(d2: f32) -> f32 {
    let (near, far) = (FADE_START as f64, FADE_END as f64);
    // `jne` on C0 | C3: a NaN distance falls through both tests to 0.
    if (d2 as f64) < near {
        1.0
    } else if (d2 as f64) < far {
        (1.0 - ((d2 as f64 - near) / (far - near))) as f32
    } else {
        0.0
    }
}

pub fn fade(camera: Vec3, centre: Vec3, radius: f32) -> f32 {
    fade_at(distance2(camera, centre, radius))
}

#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn sway(corners: &mut [[f32; 3]], wind: &crate::wind::Wind, frame_dt: f32, quad_size: f32) {
    use crate::particles::x87::{magnitude, w};
    // `jp` past the 0.1: a NaN frame time is held to 0.1 too.
    let dt = if !(frame_dt < 0.1) { 0.1f32 } else { frame_dt };
    let strength = magnitude(wind.global.to_array());
    let mut k = 1.0f32;
    if strength > 5.0 {
        k = (5.0 / w(strength)) as f32;
    }
    let step = ((w(dt) * w(quad_size)) * w(SWAY_SCALE)) as f32;
    let (blades, _) = corners.as_chunks_mut::<4>();
    for blade in blades {
        let (v0, v1, v3) = (blade[0], blade[1], blade[3]);
        let at = [((w(v0[0]) + w(v1[0])) * 0.5) as f32, ((w(v0[1]) + w(v1[1])) * 0.5) as f32, v0[2]];
        let g = wind.at_global(at, 1.0).map(|c| k * c);
        let pushed = wind.point_sources(at);
        let spring = [v0[0] - v3[0], v0[1] - v3[1], 0.0f32];
        let t = [g[0] + spring[0], g[1] + spring[1], g[2] + spring[2]];
        let sum = [pushed[0] + t[0], pushed[1] + t[1], pushed[2] + t[2]];
        if sum == [0.0; 3] {
            continue;
        }
        let x = ((w(step) * w(sum[0])) + w(v3[0])) as f32;
        let y = ((w(step) * w(sum[1])) + w(v3[1])) as f32;
        blade[3][0] = x;
        blade[3][1] = y;
        blade[2][0] = ((w(x) - w(v0[0])) + w(v1[0])) as f32;
        blade[2][1] = ((w(y) - w(v0[1])) + w(v1[1])) as f32;
    }
}

/// the sway's scale.
pub const SWAY_SCALE: f32 = 1.0;

/// A drawn cell's swaying blades (the scene's): its draw item, its corners as the vertex
/// buffer holds them, how many times they have moved.
#[derive(Clone, Debug)]
pub struct Swaying {
    pub item: usize,
    /// The grass type's : the area's Grass_QuadSize.
    pub quad_size: f32,
    pub centre: Vec3,
    pub radius: f32,
    pub corners: Vec<[f32; 3]>,
    pub positions: Vec<Vec3>,
    pub version: u32,
}

impl Swaying {
    pub fn new(item: usize, cell: &Cell, quad_size: f32) -> Swaying {
        let corners: Vec<[f32; 3]> = cell.blades.iter().flat_map(|b| b.corners.map(|c| c.to_array())).collect();
        let positions = corners.iter().map(|c| Vec3::from(*c)).collect();
        Swaying { item, quad_size, centre: cell.centre(), radius: cell.radius(), corners, positions, version: 0 }
    }

    /// part before the draw: the sway when the cell is nearer than 225 (squared)
    /// from `camera`. True when a corner moved.
    pub fn frame(&mut self, camera: Vec3, wind: &crate::wind::Wind, frame_dt: f32) -> bool {
        // `jne` on C0 | C3: a NaN distance doesn't sway.
        let d2 = distance2(camera, self.centre, self.radius);
        if d2 >= FADE_START || d2.is_nan() {
            return false;
        }
        let before = self.corners.clone();
        sway(&mut self.corners, wind, frame_dt, self.quad_size);
        if before == self.corners {
            return false;
        }
        self.positions = self.corners.iter().map(|c| Vec3::from(*c)).collect();
        self.version = self.version.wrapping_add(1);
        true
    }
}

/// The grass of one room: its walkmesh faces with grass materials (`grass_material`),
/// transformed by each AABB node's world matrix, bucketed into cells.
pub fn room_cells(
    meshes: &[(&Mesh, Mat4)],
    grass_material: impl Fn(u32) -> bool,
    settings: &GrassSettings,
) -> Vec<Cell> {
    let world = |m: &Mat4, mesh: &Mesh, i: u16| m.transform_point3(Vec3::from(mesh.vertices[i as usize]));
    // The room's walkmesh bounds give the grid origin.
    let mut origin = Vec3::splat(f32::MAX);
    for (mesh, m) in meshes {
        for v in &mesh.vertices {
            origin = origin.min(m.transform_point3(Vec3::from(*v)));
        }
    }
    let mut cells: BTreeMap<(i32, i32), Cell> = BTreeMap::new();
    for (mesh, m) in meshes {
        if !matches!(mesh.kind, MeshKind::Aabb(_)) {
            continue;
        }
        for face in &mesh.faces {
            if !grass_material(face.material) || face.vertices.iter().any(|&i| i as usize >= mesh.vertices.len()) {
                continue;
            }
            let v = face.vertices.map(|i| world(m, mesh, i));
            let normal = m.transform_vector3(Vec3::from(face.normal)).normalize_or_zero();
            let centroid = (v[0] + v[1] + v[2]) / 3.0;
            let key = (((centroid.x - origin.x) / CELL_SIZE).floor() as i32, ((centroid.y - origin.y) / CELL_SIZE).floor() as i32);
            let blades = face_blades(v, normal, settings);
            let cell = cells.entry(key).or_insert_with(|| Cell { blades: Vec::new(), min: Vec3::splat(f32::MAX), max: Vec3::splat(f32::MIN) });
            for p in v {
                cell.min = cell.min.min(p);
                cell.max = cell.max.max(p);
            }
            cell.blades.extend(blades);
        }
    }
    cells.into_values().filter(|c| !c.blades.is_empty()).collect()
}

impl crate::scene::Scene {
    /// For a still: the near cells' sway run for 3 s of PARTICLE_STEP frames at the camera
    /// `set_view` gave and the wind as it stands (not replayed: no table is redrawn, no rand
    /// drawn), so the blades lean as in a game that has been running. Once per scene.
    pub fn warm_grass(&mut self) {
        let Some(camera) = self.camera_at else { return };
        if self.grass_warmed {
            return;
        }
        self.grass_warmed = true;
        let steps = (3.0 / crate::scene::PARTICLE_STEP).ceil() as u32;
        for _ in 0..steps {
            for g in &mut self.grass_sway {
                g.frame(camera, &self.wind, crate::scene::PARTICLE_STEP);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cells_radius_matches_expected() {
        let cell = Cell { blades: Vec::new(), min: Vec3::new(4.75, 0.0, 160.85852), max: Vec3::new(188.1922, 1.0, 237.80905) };
        assert_eq!(cell.radius().to_bits(), 0x42c6_ee43);
        assert_eq!(cell.centre().to_array().map(f32::to_bits), [0x42c0_f134, 0x3f00_0000, 0x4347_5573]);
    }

    #[test]
    fn msvc_rand_sequence() {
        // srand(1): the documented first values of the Microsoft CRT.
        let mut r = MsvcRand::seed(1);
        assert_eq!([r.rand(), r.rand(), r.rand(), r.rand()], [41, 18467, 6334, 26500]);
        assert_eq!(round_even(2.5), 2);
        assert_eq!(round_even(-1.5), -2);
    }

    /// mapping: 1 under 225, the line down to 0 at 900, 0
    /// from there (and for a NaN: both `jne` tests take the unordered result).
    #[test]
    fn the_fade_maps_the_squared_distance() {
        assert_eq!(fade_at(0.0), 1.0);
        assert_eq!(fade_at(224.999_98), 1.0);
        assert_eq!(fade_at(225.0), 1.0);
        assert_eq!(fade_at(562.5), 0.5);
        assert_eq!(fade_at(900.0), 0.0);
        assert_eq!(fade_at(f32::NAN), 0.0);
        assert_eq!(distance2(Vec3::new(3.0, 4.0, 0.0), Vec3::ZERO, 2.0), 9.0);
        assert_eq!(distance2(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, 2.0), 0.0);
    }

    /// in still air: the spring alone pulls the top-left corner toward above the
    /// bottom-left by `dt × Grass_QuadSize` of the gap, the top-right follows; an upright blade
    /// stays put (the sum is 0); the frame time is held to 0.1.
    #[test]
    fn grass_springs_back_in_still_air() {
        let mut rand = MsvcRand::seed(1);
        let mut wind = crate::wind::Wind::new(&mut rand);
        wind.set_power(0);
        let mut corners = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.4, 0.0, 1.0], [0.4, 0.0, 1.0], [5.0, 5.0, 0.0], [6.0, 5.0, 0.0], [6.0, 5.0, 1.0], [5.0, 5.0, 1.0]];
        sway(&mut corners, &wind, 0.05, 1.0);
        // 0.05 × (0 − 0.4) + 0.4 on the stack; the top-right is the top-left plus the bottom's
        // width.
        let x = (0.05f32 as f64 * (-0.4f32) as f64 + 0.4f32 as f64) as f32;
        assert_eq!(corners[3], [x, 0.0, 1.0]);
        assert_eq!(corners[2], [((x as f64 - 0.0) + 1.0) as f32, 0.0, 1.0]);
        assert_eq!(&corners[4..], &[[5.0, 5.0, 0.0], [6.0, 5.0, 0.0], [6.0, 5.0, 1.0], [5.0, 5.0, 1.0]]);
        let mut held = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.4, 0.0, 1.0], [0.4, 0.0, 1.0]];
        sway(&mut held, &wind, 0.5, 1.0);
        assert_eq!(held[3][0], (0.1f32 as f64 * (-0.4f32) as f64 + 0.4f32 as f64) as f32);
    }

    #[test]
    fn blades_land_on_their_face() {
        let settings = GrassSettings {
            texture: "grass".into(),
            density: 2.5,
            quad_size: 1.5,
            ambient: [1.0; 3],
            diffuse: [1.0; 3],
            emissive: [0.5; 3],
            probabilities: [0.25; 4],
        };
        let v = [Vec3::new(0.0, 0.0, 1.0), Vec3::new(4.0, 0.0, 1.0), Vec3::new(0.0, 4.0, 1.0)];
        let blades = face_blades(v, Vec3::Z, &settings);
        assert_eq!(blades.len(), 20);
        for b in &blades {
            let foot = (b.corners[0] + b.corners[1]) * 0.5;
            assert!(foot.x >= -1e-4 && foot.y >= -1e-4 && foot.x + foot.y <= 4.0 + 1e-4);
            assert!((b.corners[0].z - 1.0).abs() < 1e-5);
            let height = b.corners[3].z - 1.0;
            assert!((1.2..=1.8).contains(&height));
        }
        // Deterministic: the same face gives the same blades.
        assert_eq!(face_blades(v, Vec3::Z, &settings), blades);
    }
}
