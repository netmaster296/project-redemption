//! Vectors are `[x, y, z]`, quaternions `[w, x, y, z]` as the engine keeps them.

// The negated compares, the multiplication by -1 and the written-out clamps are the game's: a NaN
// takes the branch the x87 flags send it down, and `x * -1.0` keeps a NaN's sign where `-x` flips it.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply, clippy::manual_clamp)]

pub type V3 = [f32; 3];
pub type Q4 = [f32; 4];

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// The double -1e-5 compares each edge's side with (the float -1e-5 as a
/// double).
const EDGE_SLACK: f64 = -9.999_999_747_378_752e-6;
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
const RAD_TO_DEG: f64 = 57.295_776_367_187_5;
const PI_F: f64 = 3.141_592_741_012_573_2;

/// Vector::operator-=, each part a float.
pub fn sub(a: V3, b: V3) -> V3 {
    [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))]
}

/// operator*, each part a float.
pub fn add(a: V3, b: V3) -> V3 {
    [r(w(b[0]) + w(a[0])), r(w(b[1]) + w(a[1])), r(w(b[2]) + w(a[2]))]
}

/// operator*: `s * v`, and vectorComponentMult, `v * s`: each part a float.
pub fn scale(s: f32, v: V3) -> V3 {
    [r(w(s) * w(v[0])), r(w(s) * w(v[1])), r(w(s) * w(v[2]))]
}

/// dotProd: `(x + y) + z` of the products in doubles, a float.
pub fn dot(a: V3, b: V3) -> f32 {
    r((w(a[0]) * w(b[0]) + w(a[1]) * w(b[1])) + w(a[2]) * w(b[2]))
}

/// vector_magnitude: the squares' sum as a float, its square root as a float.
pub fn magnitude(v: V3) -> f32 {
    let squares = r((w(v[0]) * w(v[0]) + w(v[1]) * w(v[1])) + w(v[2]) * w(v[2]));
    r(w(squares).sqrt())
}

/// The cross product the engine writes inline: `a × b`, each part `p − q`
/// of two products in doubles, a float.
pub fn cross(a: V3, b: V3) -> V3 {
    [
        r(w(a[1]) * w(b[2]) - w(a[2]) * w(b[1])),
        r(w(a[2]) * w(b[0]) - w(a[0]) * w(b[2])),
        r(w(a[0]) * w(b[1]) - w(a[1]) * w(b[0])),
    ]
}

/// The inline Quaternion × Vector: unless
/// snap and w is exactly ±1, the nine products xx yy zz xy xz xw
/// yz yw zw stored as floats, then each part (vx m0 + vy m1) + vz m2 in doubles stored as a float.
/// The callers that undo a rotation pass the quaternion with its w negated (`w × -1.0`, a float).
pub fn rotate(q: Q4, v: V3, snap: bool) -> V3 {
    let [qw, x, y, z] = q;
    if snap && (qw == 1.0 || qw == -1.0) {
        return v;
    }
    let p = |a: f32, b: f32| w(r(w(a) * w(b)));
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw) = (p(x, y), p(x, z), p(x, qw));
    let (yz, yw, zw) = (p(y, z), p(y, qw), p(z, qw));
    let [vx, vy, vz] = v.map(w);
    [
        r((vx * (1.0 - (zz + yy) * 2.0) + vy * ((xy - zw) * 2.0)) + vz * ((yw + xz) * 2.0)),
        r((vx * ((zw + xy) * 2.0) + vy * (1.0 - (zz + xx) * 2.0)) + vz * ((yz - xw) * 2.0)),
        r((vx * ((xz - yw) * 2.0) + vy * ((xw + yz) * 2.0)) + vz * (1.0 - (yy + xx) * 2.0)),
    ]
}

/// The conjugate the engine takes inline before [`rotate`]: w times -1.0, stored as a float.
pub fn conjugate(q: Q4) -> Q4 {
    [r(w(q[0]) * -1.0), q[1], q[2], q[3]]
}

/// : the box corner below both points. Each part is
/// q's unless p's is strictly smaller (a NaN in either gives q's).
pub fn min_corner(p: V3, q: V3) -> V3 {
    let pick = |a: f32, b: f32| if b > a { a } else { b };
    [pick(p[0], q[0]), pick(p[1], q[1]), pick(p[2], q[2])]
}

/// : the corner above both points, q's part unless p's is strictly larger.
pub fn max_corner(p: V3, q: V3) -> V3 {
    let pick = |a: f32, b: f32| if b < a { a } else { b };
    [pick(p[0], q[0]), pick(p[1], q[1]), pick(p[2], q[2])]
}

/// : the triangle's unit normal `(b − a) × (c − b)` (each
/// difference and each part of the cross product a float), scaled by `1 / |n|` (a float) unless its
/// magnitude is exactly 0, which gives (1, 0, 0) (a NaN magnitude scales).
pub fn triangle_normal(a: V3, b: V3, c: V3) -> V3 {
    let second = sub(c, b);
    let first = sub(b, a);
    let n = [
        r(w(second[2]) * w(first[1]) - w(second[1]) * w(first[2])),
        r(w(second[0]) * w(first[2]) - w(second[2]) * w(first[0])),
        r(w(second[1]) * w(first[0]) - w(second[0]) * w(first[1])),
    ];
    let m = magnitude(n);
    if m == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = r(1.0 / w(m));
    n.map(|c| r(w(inverse) * w(c)))
}

/// (out, a (points, count) pair): the largest of each coordinate over the
/// points, starting from the first; a point's coordinate replaces the running one unless it is
/// strictly smaller (a NaN replaces it). The count is the game's: none reads only the first point.
pub fn points_max(points: &[V3]) -> V3 {
    let mut m = points.first().copied().unwrap_or([0.0; 3]);
    for p in points {
        for k in 0..3 {
            m[k] = if p[k] < m[k] { m[k] } else { p[k] };
        }
    }
    m
}

/// : the smallest of each coordinate, a point's replacing the running one unless it
/// is strictly larger.
pub fn points_min(points: &[V3]) -> V3 {
    let mut m = points.first().copied().unwrap_or([0.0; 3]);
    for p in points {
        for k in 0..3 {
            m[k] = if p[k] > m[k] { m[k] } else { p[k] };
        }
    }
    m
}

/// : where the line through `a` and `b` meets
/// the plane normal · p + distance = 0: d = b − a (floats), t = −(distance + normal · a) /
/// (normal · d) (the dots as floats, the rest in doubles, a float; 0 when normal · d is exactly
/// 0), `t d + a` (floats).
pub fn segment_plane(normal: V3, distance: f32, a: V3, b: V3) -> V3 {
    let d = sub(b, a);
    let along = r((w(d[0]) * w(normal[0]) + w(d[1]) * w(normal[1])) + w(d[2]) * w(normal[2]));
    let mut t = 0.0f32;
    if along != 0.0 {
        let at = r((w(a[0]) * w(normal[0]) + w(a[1]) * w(normal[1])) + w(a[2]) * w(normal[2]));
        t = r(-(w(distance) + w(at)) / w(along));
    }
    let td = [r(w(t) * w(d[0])), r(w(t) * w(d[1])), r(w(t) * w(d[2]))];
    [r(w(td[0]) + w(a[0])), r(w(td[1]) + w(a[1])), r(w(td[2]) + w(a[2]))]
}

/// : the plane in
/// the frame of a part at `position` turned by `q`: its normal turned back (the conjugate through
/// [`rotate`]), the point `d × −n` (floats) less the position turned back, and `d' = −(p' · n')`.
pub fn plane_to_local(plane: [f32; 4], position: V3, q: Q4, snap: bool) -> [f32; 4] {
    let back = conjugate(q);
    let n = rotate(back, [plane[0], plane[1], plane[2]], snap);
    let negated = [r(-w(plane[0])), r(-w(plane[1])), r(-w(plane[2]))];
    let on = scale(plane[3], negated);
    let p = rotate(back, sub(on, position), snap);
    let d = r((w(p[0]) * w(n[0]) + w(p[1]) * w(n[1])) + w(p[2]) * w(n[2]));
    [n[0], n[1], n[2], r(-w(d))]
}

/// : where the quaternion turns the x axis, each part a float.
pub fn xdir(q: Q4) -> V3 {
    let [qw, x, y, z] = q.map(w);
    [r(1.0 - (z * z + y * y) * 2.0), r((z * qw + y * x) * 2.0), r((z * x - y * qw) * 2.0)]
}

/// Roll: the roll left once the yaw and then the pitch are
/// taken out: `q ⊗ Quaternion(Z, −Yaw(q))`, the same with X and
/// the new Pitch, then the turned x axis's `atan2(−z, x)` (a float) times 57.2957763671875 (a float).
pub fn roll(q: Q4) -> f32 {
    use crate::head_turn::{fixed_order_mul, quaternion_pitch, quaternion_yaw};
    use tsl_world::object::quaternion;
    let angle = r(-w(quaternion_yaw(q)) * DEG_TO_RAD);
    let q = fixed_order_mul(q, quaternion([0.0, 0.0, 1.0], angle));
    let angle = r(-w(quaternion_pitch(q)) * DEG_TO_RAD);
    let q = fixed_order_mul(q, quaternion([1.0, 0.0, 0.0], angle));
    let x = xdir(q);
    let across = r(-w(x[2]));
    let radians = r(w(across).atan2(w(x[0])));
    r(w(radians) * RAD_TO_DEG)
}

/// : the turn taking +Z onto the direction: `n = normalize(d)`
/// `c = n × Z` (written out with Z's zeros), `s = |c|` held to [−1, 1]; for `s` exactly
/// 0 a turn about X by 0 (n.z above 0) or pi; else `a = asin(s)` (a float), `pi − a` when `n · Z`
/// is negative, about `normalize(c)`.
pub fn direction_quaternion(direction: V3) -> Q4 {
    use tsl_world::object::{normalize, quaternion};
    let n = normalize(direction);
    let up = [0.0f32, 0.0, 1.0];
    let c = [
        r(w(n[2]) * w(up[1]) - w(n[1]) * w(up[2])),
        r(w(n[0]) * w(up[2]) - w(n[2]) * w(up[0])),
        r(w(n[1]) * w(up[0]) - w(n[0]) * w(up[1])),
    ];
    let mut s = magnitude(c);
    if s > 1.0 {
        s = 1.0;
    }
    if s < -1.0 {
        s = -1.0;
    }
    if s == 0.0 {
        let angle = if n[2] > 0.0 { 0.0 } else { PI_F as f32 };
        return quaternion([1.0, 0.0, 0.0], angle);
    }
    let mut a = r(w(s).asin());
    let along = r((w(n[0]) * 0.0 + w(n[1]) * 0.0) + w(n[2]) * 1.0);
    if along < 0.0 {
        a = r(PI_F - w(a));
    }
    quaternion(normalize(c), a)
}

/// : where the segment `a`–`b`
/// crosses the polygon from its front: `da = n · a + d` and `db = n · b + d` (the dots as floats
/// then the sums), none when `da < 0`, `db > 0` or `da == db`; else `t = da / (da − db)`, the point
/// `t b + (1 − t) a` (each product, `1 − t` and each sum floats), inside when every edge's
/// `((p − vₖ) × (vₖ₊₁ − vₖ))`-style side (written as the engine does: the cross of the edge and the
/// point, dotted with the normal) is at least -1e-5. A polygon of no corners is always crossed.
pub fn segment_polygon(corners: &[V3], normal: V3, distance: f32, a: V3, b: V3) -> Option<V3> {
    let da = r(w(dot(normal, a)) + w(distance));
    let db = r(w(dot(normal, b)) + w(distance));
    if da < 0.0 || db > 0.0 || da == db {
        return None;
    }
    let t = r(w(da) / (w(da) - w(db)));
    let tb = [r(w(t) * w(b[0])), r(w(t) * w(b[1])), r(w(t) * w(b[2]))];
    let s = r(1.0 - w(t));
    let sa = [r(w(s) * w(a[0])), r(w(s) * w(a[1])), r(w(s) * w(a[2]))];
    let p = [r(w(tb[0]) + w(sa[0])), r(w(tb[1]) + w(sa[1])), r(w(tb[2]) + w(sa[2]))];
    let n = corners.len();
    for k in 0..n {
        let v = corners[k];
        let e = sub(p, v);
        let d = sub(corners[(k + 1) % n], v);
        let c = [
            r(w(e[2]) * w(d[1]) - w(e[1]) * w(d[2])),
            r(w(e[0]) * w(d[2]) - w(e[2]) * w(d[0])),
            r(w(e[1]) * w(d[0]) - w(e[0]) * w(d[1])),
        ];
        let side = dot(c, normal);
        if !(w(side) >= EDGE_SLACK) {
            return None;
        }
    }
    Some(p)
}

/// GetRelativeSpacing?: the faces of the box `p` is outside of: 0x20 / 0x10 below the
/// box's min x / above its max x, 8 / 4 in y, 2 / 1 in z. An unordered coordinate is outside of none.
pub fn relative_spacing(p: V3, min: V3, max: V3) -> u8 {
    let mut code = 0;
    for (axis, (below, above)) in [(0x20u8, 0x10u8), (8, 4), (2, 1)].into_iter().enumerate() {
        if min[axis] > p[axis] {
            code |= below;
        } else if max[axis] < p[axis] {
            code |= above;
        }
    }
    code
}

/// What answers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoxHit {
    /// -1: the segment starts inside the box (nothing written).
    Inside,
    /// 0: it misses.
    Miss,
    /// 1..6: it enters through a face (min x, max x, min y, max y, min z, max z) at the point.
    Face(u32, V3),
}

/// : where the segment `a`–`b` enters the box. Inside
/// when `a` is in it; a miss when both ends are outside of a common face; else for each axis the
/// face `a` is outside of (the min one first): `t = (plane − a) / (b − a)` (doubles, a float)
/// the other two coordinates `(1 − t) a + t b` (floats), a hit when both lie within the box's
/// range (ends included).
pub fn box_segment(a: V3, b: V3, min: V3, max: V3) -> BoxHit {
    let code = relative_spacing(a, min, max);
    if code == 0 {
        return BoxHit::Inside;
    }
    if code & relative_spacing(b, min, max) != 0 {
        return BoxHit::Miss;
    }
    let at = |t: f32, k: usize| r((1.0 - w(t)) * w(a[k]) + w(t) * w(b[k]));
    let within = |k: usize, v: f32| min[k] <= v && max[k] >= v;
    let face = |axis: usize, plane: f32| -> Option<V3> {
        let t = r((w(plane) - w(a[axis])) / (w(b[axis]) - w(a[axis])));
        let (u, v) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        let (cu, cv) = (at(t, u), at(t, v));
        if !(within(u, cu) && within(v, cv)) {
            return None;
        }
        let mut p = [0.0; 3];
        p[axis] = plane;
        p[u] = cu;
        p[v] = cv;
        Some(p)
    };
    for (axis, (below, above)) in [(0x20u8, 0x10u8), (8, 4), (2, 1)].into_iter().enumerate() {
        let number = 1 + 2 * axis as u32;
        let hit = if code & below != 0 {
            face(axis, min[axis]).map(|p| (number, p))
        } else if code & above != 0 {
            face(axis, max[axis]).map(|p| (number + 1, p))
        } else {
            None
        };
        if let Some((n, p)) = hit {
            return BoxHit::Face(n, p);
        }
    }
    BoxHit::Miss
}

/// BoxIntersect: whether the segment touches the box: the same
/// faces, parameters and ranges as [`box_segment`] without the point (tsl-walkmesh holds the
/// server's copy).
pub fn box_intersect(a: V3, b: V3, min: V3, max: V3) -> bool {
    box_segment(a, b, min, max) != BoxHit::Miss
}

/// : whether `point` lies strictly within `radius` of the
/// segment `a`–`b`: none for a segment whose squared length (dotProd) is under 1e-9; else the
/// nearest point `a + clamp(ab · ap / |ab|², 0, 1) ab` (floats) and its distance (vector_magnitude).
pub fn segment_point_within(a: V3, b: V3, point: V3, radius: f32) -> bool {
    let ab = sub(b, a);
    let length = dot(ab, ab);
    if w(length) < 1e-9 {
        return false;
    }
    let t = r(w(dot(ab, sub(point, a))) / w(length));
    let lower = if t < 0.0 { 0.0 } else { t };
    let clamped = if lower > 1.0 {
        1.0
    } else if t < 0.0 {
        0.0
    } else {
        t
    };
    let nearest = add(a, scale(clamped, ab));
    let m = magnitude(sub(nearest, point));
    radius > m
}

pub fn lines_closest(p1: V3, d1: V3, p2: V3, d2: V3) -> (f32, V3, V3) {
    use tsl_world::object::normalize;
    let c = normalize(cross(d1, d2));
    let o1 = r(-w(dot(p1, c)));
    let o2 = r(-w(dot(p2, c)));
    let gap = r(w(o1) - w(o2));
    let distance = if gap < 0.0 { r(-w(gap)) } else { gap };
    let side2 = normalize(cross(d2, c));
    let plane2 = r(-w(dot(p2, side2)));
    let first = segment_plane(side2, plane2, p1, add(p1, d1));
    let side1 = normalize(cross(d1, c));
    let plane1 = r(-w(dot(p1, side1)));
    let second = segment_plane(side1, plane1, p2, add(p2, d2));
    (distance, first, second)
}

pub fn quaternion(axis: V3, angle: f32) -> Q4 {
    tsl_world::object::quaternion(axis, angle)
}

/// : the rotation matrix of `q` (w first) with
/// the translation in its last column, column-major as GL takes it. The nine products xx yy zz xy
/// xz xw yz yw zw are floats; each entry (p ± q) × 2.0 or 1 − (p + q) × 2.0 in doubles, a float
/// (`yy + zz`, `xy + zw`, `xz − yw`; `xy − zw`, `xx + zz`, `yz + xw`; `xz + yw`, `yz − xw`, `xx + yy`).
pub fn quaternion_matrix(t: V3, q: Q4) -> [f32; 16] {
    let [qw, x, y, z] = q;
    let p = |a: f32, b: f32| w(r(w(a) * w(b)));
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw) = (p(x, y), p(x, z), p(x, qw));
    let (yz, yw, zw) = (p(y, z), p(y, qw), p(z, qw));
    [
        r(1.0 - (yy + zz) * 2.0),
        r((xy + zw) * 2.0),
        r((xz - yw) * 2.0),
        0.0,
        r((xy - zw) * 2.0),
        r(1.0 - (xx + zz) * 2.0),
        r((yz + xw) * 2.0),
        0.0,
        r((xz + yw) * 2.0),
        r((yz - xw) * 2.0),
        r(1.0 - (xx + yy) * 2.0),
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

/// The static block Homogenize fills: every caller gets its address, so a second
/// call before the first's value is used overwrites it (the GL calls that take it use it at once).
pub const HOMOGENIZE_BLOCK: u32 = 0x00a7_d848;

/// Homogenize: `(x, y, z, w)` into the static
/// block [`HOMOGENIZE_BLOCK`] (x, y, z copied as words, w through the FPU), whose address it answers.
pub fn homogenize(v: V3, w_: f32) -> [f32; 4] {
    homogenize_bits(v.map(f32::to_bits), w_.to_bits()).map(f32::from_bits)
}

/// [`homogenize`] on the floats' bits: x, y and z as they are, w through `fld dword; fstp dword`, which quiets a
/// signalling NaN (written on the bits: LLVM folds a float widened and narrowed again to the float itself).
pub fn homogenize_bits(v: [u32; 3], w_: u32) -> [u32; 4] {
    let signalling = w_ & 0x7f80_0000 == 0x7f80_0000 && w_ & 0x007f_ffff != 0 && w_ & 0x0040_0000 == 0;
    [v[0], v[1], v[2], if signalling { w_ | 0x0040_0000 } else { w_ }]
}

/// : the cubic Bezier from `p0` to `p3` through `p1` and
/// `p2` at `t` by de Casteljau, each step `u a + t b` (`u = 1 − t` a float) summed in doubles and
/// stored as a float: `p0 p1`, `p1 p2`, `p2 p3`, then the two pairs of those, then the last.
pub fn bezier(p0: f32, p3: f32, p1: f32, p2: f32, t: f32) -> f32 {
    let u = r(1.0 - w(t));
    let step = |a: f32, b: f32| r(w(u) * w(a) + w(t) * w(b));
    let a = step(p0, p1);
    let b = step(p1, p2);
    let c = step(p2, p3);
    let a = step(a, b);
    let b = step(b, c);
    step(a, b)
}

pub fn bezier_vector(p0: V3, p3: V3, p1: V3, p2: V3, t: f32) -> V3 {
    let u = r(1.0 - w(t));
    let step = |a: V3, b: V3| add(scale(u, a), scale(t, b));
    let a = step(p0, p1);
    let b = step(p1, p2);
    let c = step(p2, p3);
    let a = step(a, b);
    let b = step(b, c);
    step(a, b)
}

const BIT_LADDER: [(u32, i32); 5] = [(0xffff_0000, 16), (0xff00_ff00, 8), (0xf0f0_f0f0, 4), (0xcccc_cccc, 2), (0xaaaa_aaaa, 1)];

/// : the index of its highest set bit (0 for 0 and for 1): for each mask
/// of [`BIT_LADDER`] that meets the word, the word keeps only that mask's bits and the step is added.
/// (the texture sizes) calls it.
pub fn highest_bit(mut x: u32) -> i32 {
    let mut answer = 0;
    for (mask, step) in BIT_LADDER {
        if x & mask != 0 {
            x &= mask;
            answer += step;
        }
    }
    answer
}

/// The absolute value writes inline: `-v` (a float) when `v < 0`, else `v`.
fn abs_quiet(v: f32) -> f32 {
    if v < 0.0 { r(-w(v)) } else { v }
}

/// : the gap between the segments `p0`–`p1` and
/// `q0`–`q1` measured as the largest coordinate of `w + sc u − tc v` in size (the closest points'
/// parameters by the usual clamped solution: u = p1 − p0, v = q1 − q0, w = p0 − q0, the dots as
/// dotProd, 1e-8 for parallel lines and for parameters taken as 0).
pub fn segments_gap(p0: V3, p1: V3, q0: V3, q1: V3) -> f32 {
    let u = sub(p1, p0);
    let v = sub(q1, q0);
    let wv = sub(p0, q0);
    let a = dot(u, u);
    let b = dot(u, v);
    let c = dot(v, v);
    let d = dot(u, wv);
    let e = dot(v, wv);
    let denominator = r(w(a) * w(c) - w(b) * w(b));
    let (mut sn, mut sd, mut tn, mut td);
    sd = denominator;
    td = denominator;
    if w(denominator) < 1e-8 {
        sn = 0.0;
        sd = 1.0;
        tn = e;
        td = c;
    } else {
        sn = r(w(b) * w(e) - w(c) * w(d));
        tn = r(w(a) * w(e) - w(b) * w(d));
        if sn < 0.0 {
            sn = 0.0;
            tn = e;
            td = c;
        } else if sd < sn {
            sn = sd;
            tn = r(w(e) + w(b));
            td = c;
        }
    }
    if tn < 0.0 {
        tn = 0.0;
        if -w(d) < 0.0 {
            sn = 0.0;
        } else if w(a) < -w(d) {
            sn = sd;
        } else {
            sn = r(-w(d));
            sd = a;
        }
    } else if td < tn {
        tn = td;
        let m = -w(d) + w(b);
        if m < 0.0 {
            sn = 0.0;
        } else if w(a) < m {
            sn = sd;
        } else {
            sn = r(m);
            sd = a;
        }
    }
    const SMALL: f64 = 9.999_999_939_225_29e-9;
    let sc = if w(abs_f32(sn)) < SMALL { 0.0 } else { r(w(sn) / w(sd)) };
    let tc = if w(abs_f32(tn)) < SMALL { 0.0 } else { r(w(tn) / w(td)) };
    let tv = scale(tc, v);
    let su = scale(sc, u);
    let near = add(wv, su);
    let gap = sub(near, tv);
    let (x, y, z) = (gap[0], gap[1], gap[2]);
    let yz = if abs_quiet(z) < abs_quiet(y) { abs_quiet(y) } else { abs_quiet(z) };
    if yz < abs_quiet(x) { abs_quiet(x) } else { yz }
}

/// _fabs on a float's double, back to a float: the size without its sign (a NaN stays one).
fn abs_f32(v: f32) -> f32 {
    r(w(v).abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_keep_the_second_points_part_on_ties_and_nans() {
        assert_eq!(min_corner([1.0, 5.0, -2.0], [2.0, 4.0, -2.0]), [1.0, 4.0, -2.0]);
        assert_eq!(max_corner([1.0, 5.0, -2.0], [2.0, 4.0, -2.0]), [2.0, 5.0, -2.0]);
        let nan = f32::NAN;
        assert_eq!(min_corner([nan, 0.0, 0.0], [3.0, 0.0, 0.0])[0], 3.0);
        assert!(min_corner([3.0, 0.0, 0.0], [nan, 0.0, 0.0])[0].is_nan());
        // -0 against +0: equal, so q's.
        assert_eq!(min_corner([-0.0, 0.0, 0.0], [0.0, 0.0, 0.0])[0].to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn a_triangle_normal() {
        // Counterclockwise seen from +Z: (b - a) x (c - b) = +Z.
        assert_eq!(triangle_normal([0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        // A degenerate one: (1, 0, 0).
        assert_eq!(triangle_normal([1.0; 3], [1.0; 3], [1.0; 3]), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn the_segment_crosses_a_polygon_from_its_front_only() {
        let tri = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let up = [0.0, 0.0, 1.0];
        assert_eq!(segment_polygon(&tri, up, 0.0, [0.2, 0.2, 1.0], [0.2, 0.2, -1.0]), Some([0.2, 0.2, 0.0]));
        assert_eq!(segment_polygon(&tri, up, 0.0, [0.2, 0.2, -1.0], [0.2, 0.2, 1.0]), None);
        assert_eq!(segment_polygon(&tri, up, 0.0, [0.8, 0.8, 1.0], [0.8, 0.8, -1.0]), None);
        // Ending on the plane counts, starting on it too (da = 0 is not below 0).
        assert_eq!(segment_polygon(&tri, up, 0.0, [0.2, 0.2, 1.0], [0.2, 0.2, 0.0]), Some([0.2, 0.2, 0.0]));
        // Lying in the plane: da == db.
        assert_eq!(segment_polygon(&tri, up, 0.0, [0.2, 0.2, 0.0], [0.3, 0.2, 0.0]), None);
        // No corners: any crossing counts.
        assert_eq!(segment_polygon(&[], up, 0.0, [5.0, 5.0, 1.0], [5.0, 5.0, -1.0]), Some([5.0, 5.0, 0.0]));
    }

    #[test]
    fn the_box_faces_in_order() {
        let (lo, hi) = ([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        assert_eq!(box_segment([0.5; 3], [3.0; 3], lo, hi), BoxHit::Inside);
        assert_eq!(box_segment([-1.0, 0.5, 0.5], [2.0, 0.5, 0.5], lo, hi), BoxHit::Face(1, [0.0, 0.5, 0.5]));
        assert_eq!(box_segment([2.0, 0.5, 0.5], [-1.0, 0.5, 0.5], lo, hi), BoxHit::Face(2, [1.0, 0.5, 0.5]));
        assert_eq!(box_segment([0.5, 0.5, 2.0], [0.5, 0.5, -1.0], lo, hi), BoxHit::Face(6, [0.5, 0.5, 1.0]));
        assert_eq!(box_segment([-1.0, -1.0, 0.5], [-2.0, 2.0, 0.5], lo, hi), BoxHit::Miss);
        // Outside of the min x and min y faces, crossing the x plane outside the box: the y face.
        assert_eq!(box_segment([-0.2, -2.0, 0.5], [1.0, 2.0, 0.5], lo, hi), BoxHit::Face(3, [0.4, 0.0, 0.5]));
    }

    #[test]
    fn a_point_near_a_segment() {
        assert!(segment_point_within([0.0; 3], [10.0, 0.0, 0.0], [5.0, 0.5, 0.0], 1.0));
        assert!(!segment_point_within([0.0; 3], [10.0, 0.0, 0.0], [5.0, 1.0, 0.0], 1.0));
        assert!(!segment_point_within([0.0; 3], [10.0, 0.0, 0.0], [-0.9, 0.0, 1.0], 1.0));
        // A point segment: none.
        assert!(!segment_point_within([1.0; 3], [1.0; 3], [1.0; 3], 5.0));
    }

    #[test]
    fn the_largest_and_smallest_corners_of_points() {
        let p = [[1.0, 5.0, 2.0], [3.0, -1.0, 2.5], [0.0, 0.0, 9.0]];
        assert_eq!(points_max(&p), [3.0, 5.0, 9.0]);
        assert_eq!(points_min(&p), [0.0, -1.0, 2.0]);
    }

    #[test]
    fn a_plane_moves_into_a_parts_frame() {
        // The plane z = 1 (n = +Z, d = -1) seen from a part at (0, 0, 3), unturned: z = -2.
        let p = plane_to_local([0.0, 0.0, 1.0, -1.0], [0.0, 0.0, 3.0], [1.0, 0.0, 0.0, 0.0], true);
        assert_eq!(p, [0.0, 0.0, 1.0, 2.0]);
    }

    #[test]
    fn roll_of_a_turn_about_x() {
        // A camera turned 30 degrees about its forward axis has a roll of about 30 (or -30).
        let half = 15f32.to_radians();
        let q = [half.cos(), 0.0, half.sin(), 0.0];
        assert!((roll(q).abs() - 30.0).abs() < 1e-3, "{}", roll(q));
        assert_eq!(roll([1.0, 0.0, 0.0, 0.0]), 0.0);
    }

    #[test]
    fn quaternion_identity_at_angle_zero_and_a_quarter_turn() {
        assert_eq!(quaternion([0.0, 0.0, 5.0], 0.0), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(quaternion([0.0, 0.0, 5.0], -0.0), [1.0, 0.0, 0.0, 0.0]);
        // A NaN angle goes on (the fcomp's parity), a zero axis normalizes to (1, 0, 0).
        assert!(quaternion([0.0, 0.0, 1.0], f32::NAN)[0].is_nan());
        let q = quaternion([0.0; 3], std::f32::consts::PI);
        assert!(q[1] > 0.99 && q[2] == 0.0 && q[3] == 0.0, "{q:?}");
        let q = quaternion([0.0, 0.0, 2.0], std::f32::consts::FRAC_PI_2);
        assert_eq!(q[3], (f64::from((std::f32::consts::FRAC_PI_2 as f64 / 2.0) as f32).sin() as f32));
    }

    #[test]
    fn the_quaternion_matrix_of_a_turn_and_the_translation() {
        let m = quaternion_matrix([4.0, 5.0, 6.0], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(m, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 4.0, 5.0, 6.0, 1.0]);
        // 180 degrees about z: x -> -x, y -> -y.
        let m = quaternion_matrix([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!((m[0], m[5], m[10]), (-1.0, -1.0, 1.0));
    }

    #[test]
    fn homogenize_appends_w() {
        assert_eq!(homogenize([1.0, 2.0, 3.0], 0.5), [1.0, 2.0, 3.0, 0.5]);
    }

    #[test]
    fn bezier_ends_and_the_middle() {
        assert_eq!(bezier(1.0, 4.0, 2.0, 3.0, 0.0), 1.0);
        assert_eq!(bezier(1.0, 4.0, 2.0, 3.0, 1.0), 4.0);
        // Evenly spaced points: a straight line.
        assert_eq!(bezier(0.0, 3.0, 1.0, 2.0, 0.5), 1.5);
        assert_eq!(bezier_vector([0.0; 3], [3.0; 3], [1.0; 3], [2.0; 3], 0.5), [1.5; 3]);
        // The float form sums the products in doubles before it stores; the vector form stores each
        // product first: 0.1 · 3 + 0.9 · 1e-8 differs between the two at some t.
        let differ = (0..200).any(|k| {
            let t = k as f32 / 199.0;
            let s = bezier(1e-8, 0.3, 0.1, 0.7, t);
            let v = bezier_vector([1e-8; 3], [0.3; 3], [0.1; 3], [0.7; 3], t)[0];
            s.to_bits() != v.to_bits()
        });
        assert!(differ, "the two forms should round differently somewhere");
    }

    #[test]
    fn highest_bit_ladder() {
        assert_eq!(highest_bit(0), 0);
        assert_eq!(highest_bit(1), 0);
        assert_eq!(highest_bit(2), 1);
        assert_eq!(highest_bit(3), 1);
        assert_eq!(highest_bit(5), 2);
        assert_eq!(highest_bit(256), 8);
        assert_eq!(highest_bit(511), 8);
        assert_eq!(highest_bit(0x8000_0000), 31);
        assert_eq!(highest_bit(u32::MAX), 31);
        for k in 0..32 {
            assert_eq!(highest_bit(1 << k), k);
        }
    }

    #[test]
    fn segments_gap_of_crossing_and_parallel_segments() {
        assert_eq!(segments_gap([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, -1.0, 2.0], [0.0, 1.0, 2.0]), 2.0);
        assert_eq!(segments_gap([0.0; 3], [1.0, 0.0, 0.0], [0.0, 3.0, 0.0], [1.0, 3.0, 0.0]), 3.0);
    }
}
