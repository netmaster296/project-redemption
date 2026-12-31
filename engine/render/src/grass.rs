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
/// Extended mid-distance grass draw range exclusively for Telos IV Surface (`231tel`/`233tel`):
/// full lush emerald blades out to 32 m (`1024 m^2`), smoothly tapering to 68 m (`4624 m^2`)!
pub const TELOS_FADE_START: f32 = 1024.0;
pub const TELOS_FADE_END: f32 = 4624.0;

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

/// Returns `true` when `settings` drives the Telos IV Surface Restoration Zone (`231tel` /
/// `232tel` exterior) coastal meadow (`Grass_TexName = "tel_grassfx"`) and clean-room
/// visual upgrades are enabled (`PR_VANILLA_LIGHTING != 1`).
pub fn is_telos_surface_grass(settings: &GrassSettings) -> bool {
    !crate::planetary_lighting::vanilla_lighting_override_disabled()
        && settings.texture.trim().eq_ignore_ascii_case("tel_grassfx")
}

/// UV horizontal band along the natural central hero grass blade in Quadrant UR of our
/// 1024x1024 pure 2x2 `tel_grassfx` override atlas (root-to-tip deep emerald -> sunlit jade ->
/// golden-emerald tip with central midrib vein, 100% opaque with zero side-bar artifacts).
pub const HERO_BLADE_U0: f32 = 0.7490;
pub const HERO_BLADE_U1: f32 = 0.7510;
const HERO_BLADE_V_ROOT: f32 = 0.515;
const HERO_BLADE_V_MID: f32 = 0.700;
const HERO_BLADE_V_TIP: f32 = 0.855;

/// Maximum per-face tuft cap for Telos surface upgraded meadows so huge walkmesh triangles stay
/// smooth and bounded in vertex upload cost.
const TELOS_MAX_TUFTS_PER_FACE: i32 = 420;
/// Sway active radius squared for Telos surface coastal meadows (30 m = 900 m^2).
const TELOS_SWAY_DIST2: f32 = 900.0;

/// Emits one lush 3D Telos Surface coastal meadow tuft at `point`:
/// - 3 star-fanned, subtly canted multi-blade alpha-cutout tuft cards (~60 deg apart, varied
///   heights & outward splay, rooted slightly into slope so zero floating blades on hills).
/// - 2 sculpted 2-segment curved geometric individual tapered hero blades (`base -> mid -> needle
///   tip`) rising organically out of the tuft with fanned normals for volumetric sunlit shading.
fn push_telos_surface_tuft(
    out: &mut Vec<Blade>,
    rng: &mut MsvcRand,
    point: Vec3,
    face_normal: Vec3,
    settings: &GrassSettings,
) {
    let base_angle = rng.fraction() * std::f32::consts::TAU;
    let mut pick = rng.fraction();
    let mut quarter = 0usize;
    for (i, &p) in settings.probabilities.iter().enumerate() {
        if pick < p {
            quarter = i;
            break;
        }
        pick -= p;
    }

    // Slope-conforming growth axis: mostly skyward +Z blended gently with terrain normal.
    let growth_up = (Vec3::Z * 0.78 + face_normal * 0.22).normalize_or(Vec3::Z);
    let q = settings.quad_size.clamp(0.45, 1.50);
    // Sink root slightly into sloping terrain so zero blade bases float above curved hills.
    let root = point - Vec3::Z * 0.035;

    // 1) Three star-fanned multi-blade tuft planes (~60 deg spacing) for rich 360-deg density
    //    with zero card-edge vanishing and zero flat-box silhouette.
    let tuft_scale = 0.76 + rng.fraction() * 0.44;
    for plane_i in 0..3 {
        let ang = base_angle
            + (plane_i as f32) * (std::f32::consts::PI / 3.0)
            + (rng.fraction() - 0.5) * 0.34;
        let (sa, ca) = ang.sin_cos();
        let right = Vec3::new(ca, sa, 0.0);
        let fwd = Vec3::new(-sa, ca, 0.0);

        // Alternate quadrants subtly across planes for varied botanical blades & rare wildflowers.
        let pq = if plane_i == 0 {
            quarter
        } else {
            // Keep UR (3) & LR (1) dominant lush meadow blades, occasionally echoing quarter.
            let r = rng.fraction();
            if r < 0.52 {
                3
            } else if r < 0.88 {
                1
            } else {
                quarter
            }
        };
        let u0 = if pq % 2 == 1 { 0.5 } else { 0.0 };
        let v0q = if (pq / 2) % 2 == 1 { 0.5 } else { 0.0 };
        // Stay strictly inside the 12px transparent gutters along quadrant borders & midlines.
        let u_pad = 0.012;
        let v_pad_bot = 0.008;
        let v_pad_top = 0.012;

        let half_w = q * (0.28 + rng.fraction() * 0.11) * tuft_scale;
        let height = q * (0.36 + rng.fraction() * 0.26) * tuft_scale;
        // Slight outward splay at top edge so crossed cards read as an open organic fountain,
        // never a vertical box!
        let top_half_w = half_w * (1.12 + rng.fraction() * 0.10);
        let lean_amt = height * (0.10 + rng.fraction() * 0.14);
        let lean_dir = if plane_i % 2 == 0 { fwd } else { -fwd };
        let jitter = right * ((rng.fraction() - 0.5) * 0.09) + fwd * ((rng.fraction() - 0.5) * 0.09);
        let base_c = root + jitter;
        let top_c = base_c + growth_up * height + lean_dir * lean_amt;

        let shaded_normal = (face_normal * 0.74 + lean_dir * 0.26).normalize_or(Vec3::Z);
        out.push(Blade {
            corners: [
                base_c - right * half_w,
                base_c + right * half_w,
                top_c + right * top_half_w,
                top_c - right * top_half_w,
            ],
            uvs: [
                [u0 + u_pad, v0q + v_pad_bot],
                [u0 + 0.5 - u_pad, v0q + v_pad_bot],
                [u0 + 0.5 - u_pad, v0q + 0.5 - v_pad_top],
                [u0 + u_pad, v0q + 0.5 - v_pad_top],
            ],
            normal: shaded_normal,
        });
    }

    // 2) Two sculpted 2-segment curved individual tapered 3D hero blades of grass (`base -> mid
    //    -> razor-pointed needle tip`) arching outward from the tuft!
    for blade_i in 0..2 {
        let az = base_angle
            + (blade_i as f32) * std::f32::consts::PI
            + 0.48
            + (rng.fraction() - 0.5) * 1.15;
        let (sa, ca) = az.sin_cos();
        let out_dir = Vec3::new(ca, sa, 0.0);
        let side = Vec3::new(-sa, ca, 0.0);

        let radial_off = 0.03 + rng.fraction() * 0.14;
        let base_c = root + out_dir * radial_off + side * ((rng.fraction() - 0.5) * 0.08);
        let h = q * (0.42 + rng.fraction() * 0.34) * tuft_scale;
        let w_base = (0.024 + rng.fraction() * 0.015) * q;
        let w_mid = w_base * 0.54;
        let w_tip = 0.0025 * q; // Razor-sharp pointed grass blade tip!

        let arch = h * (0.28 + rng.fraction() * 0.30);
        let mid_c = base_c + growth_up * (h * 0.56) + out_dir * (arch * 0.32);
        let tip_c = base_c + growth_up * (h * 0.96) + out_dir * arch;

        let n_low = (face_normal * 0.72 + out_dir * 0.28).normalize_or(Vec3::Z);
        let n_hi = (face_normal * 0.56 + out_dir * 0.44).normalize_or(Vec3::Z);

        // Lower curved segment (root -> mid)
        out.push(Blade {
            corners: [
                base_c - side * w_base,
                base_c + side * w_base,
                mid_c + side * w_mid,
                mid_c - side * w_mid,
            ],
            uvs: [
                [HERO_BLADE_U0, HERO_BLADE_V_ROOT],
                [HERO_BLADE_U1, HERO_BLADE_V_ROOT],
                [HERO_BLADE_U1, HERO_BLADE_V_MID],
                [HERO_BLADE_U0, HERO_BLADE_V_MID],
            ],
            normal: n_low,
        });
        // Upper arching tapered tip segment (mid -> needle tip)
        out.push(Blade {
            corners: [
                mid_c - side * w_mid,
                mid_c + side * w_mid,
                tip_c + side * w_tip,
                tip_c - side * w_tip,
            ],
            uvs: [
                [HERO_BLADE_U0, HERO_BLADE_V_MID],
                [HERO_BLADE_U1, HERO_BLADE_V_MID],
                [HERO_BLADE_U1, HERO_BLADE_V_TIP],
                [HERO_BLADE_U0, HERO_BLADE_V_TIP],
            ],
            normal: n_hi,
        });
    }
}

/// The blades of one face, from its world-space corners.
pub fn face_blades(v: [Vec3; 3], normal: Vec3, settings: &GrassSettings) -> Vec<Blade> {
    let [v0, v1, v2] = v;
    let area = 0.5 * (v2 - v1).cross(v1 - v0).length();
    if is_telos_surface_grass(settings) {
        // Skip near-vertical cliff slivers that happen to carry a grass surface ID.
        if normal.z < 0.45 {
            return Vec::new();
        }
        // Rich coastal meadow density (~1.65x tuft count × 7 sculpted quads/tuft = dense lush
        // carpet of individual blades without saturating CPU vertex upload budgets).
        let tuft_count = round_even((area * settings.density * 1.65) as f64).clamp(0, TELOS_MAX_TUFTS_PER_FACE);
        if tuft_count <= 0 {
            return Vec::new();
        }
        let mut rng = MsvcRand::seed(round_even(v1.y as f64 + v0.x as f64 + v2.z as f64));
        let mut blades = Vec::with_capacity((tuft_count as usize) * 7);
        for _ in 0..tuft_count {
            let (a, b, c) = (rng.fraction(), rng.fraction(), rng.fraction());
            let sum = (a + b + c).max(1e-6);
            let point = v2 * (c / sum) + v1 * (b / sum) + v0 * (a / sum);
            push_telos_surface_tuft(&mut blades, &mut rng, point, normal, settings);
        }
        return blades;
    }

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

pub fn fade_at_range(d2: f32, near: f32, far: f32) -> f32 {
    let (near, far) = (near as f64, far as f64);
    // `jne` on C0 | C3: a NaN distance falls through both tests to 0.
    if (d2 as f64) < near {
        1.0
    } else if (d2 as f64) < far {
        (1.0 - ((d2 as f64 - near) / (far - near))) as f32
    } else {
        0.0
    }
}

pub fn fade_at(d2: f32) -> f32 {
    fade_at_range(d2, FADE_START, FADE_END)
}

pub fn fade(camera: Vec3, centre: Vec3, radius: f32) -> f32 {
    fade_at(distance2(camera, centre, radius))
}

/// Module-aware grass cell distance fade: uses extended `32–68 m` draw distance on Telos Surface
/// (`231tel`/`233tel`) when clean-room upgrades are active, keeping vanilla `15–30 m` everywhere else.
pub fn fade_for_module(module: &str, camera: Vec3, centre: Vec3, radius: f32) -> f32 {
    let d2 = distance2(camera, centre, radius);
    if !crate::planetary_lighting::vanilla_lighting_override_disabled()
        && crate::gpu::telos_surface::is_telos_surface_module(module)
    {
        fade_at_range(d2, TELOS_FADE_START, TELOS_FADE_END)
    } else {
        fade_at(d2)
    }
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

/// Per-quad structural role inside a Telos IV Surface coastal meadow cell so wind sway
/// preserves exact blade taper, initial outward arch, and watertight 2-segment blade continuity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TelosBladeRole {
    /// Star-fanned multi-blade tuft card: base (0,1) rooted, top (2,3) sways cleanly.
    TuftCard,
    /// Lower segment of a 2-segment curved geometric hero blade: base (0,1) rooted, mid (2,3) sways 0.36x.
    HeroLower,
    /// Upper needle-tip segment of a 2-segment curved hero blade: base (0,1) tracks previous mid, tip (2,3) sways 1.0x.
    HeroUpper,
}

fn is_hero_blade_uv(uvs: &[[f32; 2]; 4]) -> bool {
    (uvs[0][0] - HERO_BLADE_U0).abs() < 1e-4 && (uvs[1][0] - HERO_BLADE_U1).abs() < 1e-4
}

fn classify_telos_roles(blades: &[Blade]) -> Vec<TelosBladeRole> {
    let mut roles = Vec::with_capacity(blades.len());
    for b in blades {
        if is_hero_blade_uv(&b.uvs) {
            if b.uvs[0][1] < (HERO_BLADE_V_ROOT + HERO_BLADE_V_MID) * 0.5 {
                roles.push(TelosBladeRole::HeroLower);
            } else {
                roles.push(TelosBladeRole::HeroUpper);
            }
        } else {
            roles.push(TelosBladeRole::TuftCard);
        }
    }
    roles
}

/// Applies fluid travelling coastal ocean-breeze waves + global/point wind onto a Telos Surface
/// grass cell, preserving exact geometric taper, initial outward lean, arc-length droop, and
/// watertight 2-segment hero blade joints.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn sway_telos_surface(
    corners: &mut [[f32; 3]],
    rest: &[[f32; 3]],
    roles: &[TelosBladeRole],
    wind: &crate::wind::Wind,
    phase_time: f32,
    quad_size: f32,
) {
    let (cur_quads, _) = corners.as_chunks_mut::<4>();
    let (rest_quads, _) = rest.as_chunks::<4>();
    let g_dir_raw = Vec3::new(wind.global.x, wind.global.y, 0.0);
    let g_mag = g_dir_raw.length();
    // Coastal Telos trade wind baseline even when area wind gust dips momentarily.
    let (wind_dir_x, wind_dir_y, breeze_gain) = if g_mag > 0.05 {
        let inv = 1.0 / g_mag;
        (g_dir_raw.x * inv, g_dir_raw.y * inv, (0.55 + g_mag * 0.24).clamp(0.55, 1.65))
    } else {
        // Gentle prevailing onshore breeze (+X, +Y) across the Restoration Zone bluffs.
        (0.848f32, 0.530f32, 0.62)
    };
    let perp_x = -wind_dir_y;
    let perp_y = wind_dir_x;
    let q_scale = quad_size.clamp(0.45, 1.50);

    let mut prev_mid_disp = [0.0f32; 3];
    let mut prev_tip_disp = [0.0f32; 3];

    for (idx, ((dst, src), &role)) in cur_quads.iter_mut().zip(rest_quads.iter()).zip(roles.iter()).enumerate() {
        let root_x = 0.5 * (src[0][0] + src[1][0]);
        let root_y = 0.5 * (src[0][1] + src[1][1]);
        let root_z = 0.5 * (src[0][2] + src[1][2]);
        let top_z = 0.5 * (src[2][2] + src[3][2]);
        let seg_h = (top_z - root_z).max(0.18);

        if role == TelosBladeRole::HeroUpper && idx > 0 {
            // Watertight continuity: base corners (0,1) follow the exact mid-blade displacement
            // of HeroLower, and needle-tip corners (2,3) sweep smoothly to full tip deflection!
            dst[0] = [src[0][0] + prev_mid_disp[0], src[0][1] + prev_mid_disp[1], src[0][2] + prev_mid_disp[2]];
            dst[1] = [src[1][0] + prev_mid_disp[0], src[1][1] + prev_mid_disp[1], src[1][2] + prev_mid_disp[2]];
            dst[2] = [src[2][0] + prev_tip_disp[0], src[2][1] + prev_tip_disp[1], src[2][2] + prev_tip_disp[2]];
            dst[3] = [src[3][0] + prev_tip_disp[0], src[3][1] + prev_tip_disp[1], src[3][2] + prev_tip_disp[2]];
            continue;
        }

        // Travelling multi-octave coastal wind waves across world XY
        let w_primary = (root_x * 0.34 + root_y * 0.23 - phase_time * 2.15).sin();
        let w_gust = (root_x * 0.14 - root_y * 0.19 - phase_time * 0.94).sin();
        let w_flutter = (root_x * 1.85 + root_y * 1.42 - phase_time * 4.60).sin();

        // Always bias gently downwind (+0.28) + travelling gust wave + subtle cross-flutter
        let along = (0.28 + 0.52 * w_primary + 0.28 * w_gust + 0.10 * w_flutter) * breeze_gain;
        let lateral = (0.22 * w_gust + 0.14 * w_flutter) * breeze_gain;

        // Incorporate engine point wind sources (party movement, Force gusts, swoop turbulence)
        let pushed = wind.point_sources([root_x, root_y, root_z]);
        let amp = match role {
            TelosBladeRole::TuftCard => 0.14 * q_scale,
            TelosBladeRole::HeroLower => 0.24 * q_scale,
            TelosBladeRole::HeroUpper => 0.24 * q_scale,
        };

        let mut dx = (wind_dir_x * along + perp_x * lateral) * amp + pushed[0] * 0.16;
        let mut dy = (wind_dir_y * along + perp_y * lateral) * amp + pushed[1] * 0.16;
        // Clamp extreme gusts cleanly so blades bend gracefully without ever tearing horizontally.
        let max_deflect = (seg_h * 0.72).max(0.18);
        let d_len2 = dx * dx + dy * dy;
        if d_len2 > max_deflect * max_deflect {
            let s = max_deflect / d_len2.sqrt();
            dx *= s;
            dy *= s;
        }
        let bend_sq = dx * dx + dy * dy;
        // Natural cantilever arc-length preservation: tips bow gracefully downward when wind bends them.
        let dz_tip = -(0.34 * bend_sq / (seg_h * 1.65)).min(seg_h * 0.28);

        match role {
            TelosBladeRole::TuftCard => {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = [src[2][0] + dx, src[2][1] + dy, src[2][2] + dz_tip];
                dst[3] = [src[3][0] + dx, src[3][1] + dy, src[3][2] + dz_tip];
            }
            TelosBladeRole::HeroLower => {
                let mdx = dx * 0.38;
                let mdy = dy * 0.38;
                let mdz = dz_tip * 0.22;
                prev_mid_disp = [mdx, mdy, mdz];
                prev_tip_disp = [dx, dy, dz_tip];
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = [src[2][0] + mdx, src[2][1] + mdy, src[2][2] + mdz];
                dst[3] = [src[3][0] + mdx, src[3][1] + mdy, src[3][2] + mdz];
            }
            TelosBladeRole::HeroUpper => {}
        }
    }
}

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
    /// Exact rest-pose corners & structural roles when this cell belongs to upgraded Telos Surface grass.
    rest_corners: Vec<[f32; 3]>,
    roles: Vec<TelosBladeRole>,
    phase_time: f32,
}

impl Swaying {
    pub fn new(item: usize, cell: &Cell, quad_size: f32) -> Swaying {
        let corners: Vec<[f32; 3]> = cell.blades.iter().flat_map(|b| b.corners.map(|c| c.to_array())).collect();
        let positions = corners.iter().map(|c| Vec3::from(*c)).collect();
        let is_telos = cell.blades.iter().any(|b| is_hero_blade_uv(&b.uvs));
        let (rest_corners, roles) = if is_telos {
            (corners.clone(), classify_telos_roles(&cell.blades))
        } else {
            (Vec::new(), Vec::new())
        };
        Swaying {
            item,
            quad_size,
            centre: cell.centre(),
            radius: cell.radius(),
            corners,
            positions,
            version: 0,
            rest_corners,
            roles,
            phase_time: 0.0,
        }
    }

    /// part before the draw: the sway when the cell is nearer than 225 (squared)
    /// from `camera` (or 576 squared / 24 m for upgraded Telos Surface meadows).
    /// True when a corner moved.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn frame(&mut self, camera: Vec3, wind: &crate::wind::Wind, frame_dt: f32) -> bool {
        let d2 = distance2(camera, self.centre, self.radius);
        if !self.roles.is_empty() {
            if d2 >= TELOS_SWAY_DIST2 || d2.is_nan() {
                return false;
            }
            let dt = if !(frame_dt < 0.1) { 0.1f32 } else { frame_dt.max(0.0) };
            self.phase_time += dt;
            let before = self.corners.clone();
            sway_telos_surface(&mut self.corners, &self.rest_corners, &self.roles, wind, self.phase_time, self.quad_size);
            if before == self.corners {
                return false;
            }
            self.positions = self.corners.iter().map(|c| Vec3::from(*c)).collect();
            self.version = self.version.wrapping_add(1);
            return true;
        }
        // `jne` on C0 | C3: a NaN distance doesn't sway.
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

    #[test]
    fn telos_surface_grass_builds_fanned_tufts_and_tapered_two_segment_blades() {
        let settings = GrassSettings {
            texture: "tel_grassfx".into(),
            density: 2.0,
            quad_size: 1.0,
            ambient: [0.2; 3],
            diffuse: [0.5; 3],
            emissive: [0.3, 0.5, 0.2],
            probabilities: [0.05, 0.35, 0.15, 0.45],
        };
        assert!(is_telos_surface_grass(&settings));
        let v = [Vec3::new(0.0, 0.0, 2.0), Vec3::new(4.0, 0.0, 2.0), Vec3::new(0.0, 4.0, 2.0)];
        let blades = face_blades(v, Vec3::Z, &settings);
        // Area = 8.0 m^2 -> round(8 * 2 * 1.65) = 26 tufts * 7 quads/tuft = 182 quads.
        assert_eq!(blades.len(), 26 * 7);
        assert_eq!(face_blades(v, Vec3::Z, &settings), blades);

        for chunk in blades.chunks_exact(7) {
            // Quads 0..3: star-fanned multi-blade tuft cards (inset UVs, rooted slightly into ground)
            for card in &chunk[0..3] {
                assert!(card.corners[0].z < 2.0 && card.corners[0].z > 1.90);
                assert!(card.corners[2].z > 2.20 && card.corners[2].z < 2.90);
                assert!(card.normal.length() > 0.99 && card.normal.z > 0.5);
                assert!(!is_hero_blade_uv(&card.uvs));
            }
            // Quads (3,4) and (5,6): 2-segment curved individual tapered hero blades
            for pair in [(3, 4), (5, 6)] {
                let lo = &chunk[pair.0];
                let hi = &chunk[pair.1];
                assert!(is_hero_blade_uv(&lo.uvs));
                assert!(is_hero_blade_uv(&hi.uvs));
                // Watertight mid-blade joint: lower top edge matches upper base edge!
                assert!((lo.corners[3] - hi.corners[0]).length() < 1e-5);
                assert!((lo.corners[2] - hi.corners[1]).length() < 1e-5);
                // Needle taper: tip width must be much narrower than root width!
                let base_w = (lo.corners[1] - lo.corners[0]).length();
                let mid_w = (lo.corners[2] - lo.corners[3]).length();
                let tip_w = (hi.corners[2] - hi.corners[3]).length();
                assert!(base_w > mid_w && mid_w > tip_w && tip_w < base_w * 0.25);
            }
        }

        // Steep cliff slivers (normal.z < 0.45) must not grow grass.
        assert!(face_blades(v, Vec3::new(0.95, 0.0, 0.20).normalize(), &settings).is_empty());
    }

    #[test]
    fn telos_surface_sway_preserves_taper_watertight_joints_and_arc_droop() {
        let settings = GrassSettings {
            texture: "tel_grassfx".into(),
            density: 2.0,
            quad_size: 1.0,
            ambient: [0.2; 3],
            diffuse: [0.5; 3],
            emissive: [0.3, 0.5, 0.2],
            probabilities: [0.05, 0.35, 0.15, 0.45],
        };
        let v = [Vec3::new(0.0, 0.0, 1.0), Vec3::new(2.0, 0.0, 1.0), Vec3::new(0.0, 2.0, 1.0)];
        let blades = face_blades(v, Vec3::Z, &settings);
        let cell = Cell { blades, min: Vec3::new(0.0, 0.0, 1.0), max: Vec3::new(2.0, 2.0, 2.0) };
        let mut sw = Swaying::new(0, &cell, settings.quad_size);
        let mut rand = MsvcRand::seed(42);
        let mut wind = crate::wind::Wind::new(&mut rand);
        wind.set_power(1);

        // Active even at 18 m (beyond vanilla 15 m cap, within Telos 24 m sway bubble).
        let moved = sw.frame(Vec3::new(19.0, 1.0, 1.5), &wind, 0.05);
        assert!(moved);
        assert_eq!(sw.version, 1);

        // Verify roots stay anchored, hero blade taper width stays razor-thin, joints stay watertight,
        // and tips bow downward gracefully (`dz <= 0`).
        let quads: Vec<&[[f32; 3]]> = sw.corners.chunks_exact(4).collect();
        let rest_q: Vec<&[[f32; 3]]> = sw.rest_corners.chunks_exact(4).collect();
        for tuft_idx in 0..(quads.len() / 7) {
            let b = tuft_idx * 7;
            // Tuft card roots stay anchored
            for k in 0..3 {
                assert_eq!(quads[b + k][0], rest_q[b + k][0]);
                assert_eq!(quads[b + k][1], rest_q[b + k][1]);
                assert!(quads[b + k][2][2] <= rest_q[b + k][2][2] + 1e-5);
            }
            for pair in [(3, 4), (5, 6)] {
                let lo = quads[b + pair.0];
                let hi = quads[b + pair.1];
                let lo_r = rest_q[b + pair.0];
                let hi_r = rest_q[b + pair.1];
                // Root anchored
                assert_eq!(lo[0], lo_r[0]);
                assert_eq!(lo[1], lo_r[1]);
                // Watertight mid-blade seam after sway
                assert!((Vec3::from(lo[3]) - Vec3::from(hi[0])).length() < 1e-5);
                assert!((Vec3::from(lo[2]) - Vec3::from(hi[1])).length() < 1e-5);
                // Tip width preserved identically (never widened to root width!)
                let tip_w_now = (Vec3::from(hi[2]) - Vec3::from(hi[3])).length();
                let tip_w_rest = (Vec3::from(hi_r[2]) - Vec3::from(hi_r[3])).length();
                assert!((tip_w_now - tip_w_rest).abs() < 1e-5);
                // Natural cantilever arc droop
                assert!(hi[2][2] <= hi_r[2][2] + 1e-5);
            }
        }
    }
}
