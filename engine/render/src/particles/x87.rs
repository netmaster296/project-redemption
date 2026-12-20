// The transcriptions keep the game's `* -1.0` and its compare order (they decide what a NaN or a
// signed zero gives).
#![allow(clippy::neg_multiply, clippy::neg_cmp_op_on_partial_ord)]

pub type V3 = [f32; 3];
pub type Q4 = [f32; 4];

/// `fld dword`: a float widened.
pub fn w(v: f32) -> f64 {
    v as f64
}

/// (_ftol2): return value truncated toward zero, the "integer indefinite" 0x80000000 for a
/// NaN or anything out of range.
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x <= -2_147_483_649.0 { i32::MIN } else { x.trunc() as i32 }
}

/// x87 FRNDINT in its default mode, then FISTP: round half to even.
pub fn frndint(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_647.5 || x <= -2_147_483_648.5 { i32::MIN } else { x.round_ties_even() as i32 }
}

/// (operator*, a sum): `b + a` per component.
pub fn add(a: V3, b: V3) -> V3 {
    [b[0] + a[0], b[1] + a[1], b[2] + a[2]]
}

/// (Vector::operator-=, a difference): `a - b` per component.
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(s: f32, v: V3) -> V3 {
    [s * v[0], s * v[1], s * v[2]]
}

/// vector_magnitude: the squares summed on the stack (z + (y + x)), stored, the
/// root (double) stored.
pub fn magnitude(v: V3) -> f32 {
    let [x, y, z] = v.map(w);
    let sum = (z * z + (y * y + x * x)) as f32;
    w(sum).sqrt() as f32
}

/// dotProd: (a.x b.x + a.y b.y) + a.z b.z on the stack, stored.
pub fn dot(a: V3, b: V3) -> f32 {
    tsl_world::object::dot(a, b)
}

/// normalize (the out-parameter form; Vector::Normalize is the same steps
/// in place): (1, 0, 0) under a magnitude of 1e-9, else each component times 1 / magnitude
/// (stored).
pub fn normalize(v: V3) -> V3 {
    tsl_world::object::normalize(v)
}

/// Quaternion::Quaternion(axis, angle).
pub fn quaternion(axis: V3, angle: f32) -> Q4 {
    tsl_world::object::quaternion(axis, angle)
}

/// Quaternion::zdir: where q turns the z axis.
pub fn zdir(q: Q4) -> V3 {
    let [qw, qx, qy, qz] = q.map(w);
    [((qy * qw + qz * qx) * 2.0) as f32, ((qz * qy - qx * qw) * 2.0) as f32, (1.0 - (qy * qy + qx * qx) * 2.0) as f32]
}

/// (Quaternion::xdir): where q turns the x axis.
pub fn xdir(q: Q4) -> V3 {
    let [qw, qx, qy, qz] = q.map(w);
    [(1.0 - (qz * qz + qy * qy) * 2.0) as f32, ((qz * qw + qy * qx) * 2.0) as f32, ((qz * qx - qy * qw) * 2.0) as f32]
}

/// Quaternion::ydir: where q turns the y axis.
pub fn ydir(q: Q4) -> V3 {
    tsl_world::object::ydir(q)
}

/// The product the moves write out inline: (-w, x, y, z) of `prev` (`* -1.0`
/// stored) with `cur`, each component summed on the stack in the order below and stored: the
/// turn from last frame's orientation to this one's (negated, which turns vectors the same).
pub fn turn_since(prev: Q4, cur: Q4) -> Q4 {
    let p = [(w(prev[0]) * -1.0) as f32, prev[1], prev[2], prev[3]].map(w);
    let q = cur.map(w);
    [
        ((((p[0] * q[0]) - (p[1] * q[1])) - (p[2] * q[2])) - (p[3] * q[3])) as f32,
        (((p[3] * q[2]) + ((p[0] * q[1]) + (p[1] * q[0]))) - (p[2] * q[3])) as f32,
        ((p[1] * q[3]) + ((p[0] * q[2]) + ((p[2] * q[0]) - (p[3] * q[1])))) as f32,
        ((p[0] * q[3]) + (((p[2] * q[1]) + (p[3] * q[0])) - (p[1] * q[2]))) as f32,
    ]
}

/// The product the spread and the dead-space turn write out inline: `s · q` with
/// `q` the particle's orientation, each component summed in the order below and stored.
pub fn turn_by(s: Q4, q: Q4) -> Q4 {
    let (p, s) = (q.map(w), s.map(w));
    [
        ((((p[0] * s[0]) - (p[1] * s[1])) - (p[2] * s[2])) - (p[3] * s[3])) as f32,
        (((p[3] * s[2]) + ((p[0] * s[1]) + (p[1] * s[0]))) - (p[2] * s[3])) as f32,
        ((p[1] * s[3]) + ((p[0] * s[2]) + ((p[2] * s[0]) - (p[3] * s[1])))) as f32,
        ((p[0] * s[3]) + (((p[2] * s[1]) + (p[3] * s[0])) - (p[1] * s[2]))) as f32,
    ]
}

/// The rotation of `v` by `q` as the engine writes it out: the
/// nine products stored as floats, each component `C + (B + A)` on the stack, stored.
pub fn rotate(q: Q4, v: V3) -> V3 {
    let [qw, qx, qy, qz] = q.map(w);
    let p = |a: f64, b: f64| w((a * b) as f32);
    let (xx, yy, zz) = (p(qx, qx), p(qy, qy), p(qz, qz));
    let (xy, xz, xw) = (p(qx, qy), p(qx, qz), p(qx, qw));
    let (yz, yw, zw) = (p(qy, qz), p(qy, qw), p(qz, qw));
    let [vx, vy, vz] = v.map(w);
    [
        (vz * ((yw + xz) * 2.0) + (vy * ((xy - zw) * 2.0) + vx * (1.0 - (zz + yy) * 2.0))) as f32,
        (vz * ((yz - xw) * 2.0) + (vy * (1.0 - (zz + xx) * 2.0) + vx * ((zw + xy) * 2.0))) as f32,
        (vz * (1.0 - (yy + xx) * 2.0) + (vy * ((xw + yz) * 2.0) + vx * ((xz - yw) * 2.0))) as f32,
    ]
}

/// [`rotate`] behind shortcut (1 in the game): a quaternion whose w is exactly
/// 1 or -1 leaves the vector as it is.
pub fn rotate_unless_identity(shortcut: bool, q: Q4, v: V3) -> V3 {
    if shortcut && (q[0] == 1.0 || q[0] == -1.0) { v } else { rotate(q, v) }
}

/// The quaternion as glam holds it.
pub fn to_quat(q: Q4) -> glam::Quat {
    glam::Quat::from_xyzw(q[1], q[2], q[3], q[0])
}

/// A glam quaternion as the engine holds it (w, x, y, z).
pub fn from_quat(q: glam::Quat) -> Q4 {
    [q.w, q.x, q.y, q.z]
}

/// The vector as glam holds it.
pub fn to_vec3(v: V3) -> glam::Vec3 {
    glam::Vec3::from(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ftol_truncates_and_gives_int_min_outside() {
        assert_eq!(ftol(2.9), 2);
        assert_eq!(ftol(-2.9), -2);
        assert_eq!(ftol(f64::NAN), i32::MIN);
        assert_eq!(ftol(3e9), i32::MIN);
        assert_eq!(frndint(2.5), 2);
        assert_eq!(frndint(3.5), 4);
    }

    #[test]
    fn the_axes_of_a_turn() {
        // A quarter turn about +Z: x goes to y, y to -x, z stays.
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let q = [h, 0.0, 0.0, h];
        let close = |a: V3, b: V3| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(close(xdir(q), [0.0, 1.0, 0.0]));
        assert!(close(ydir(q), [-1.0, 0.0, 0.0]));
        assert!(close(zdir(q), [0.0, 0.0, 1.0]));
        assert!(close(rotate(q, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
        // turn_since(q, q) is the negated identity: it leaves vectors where they are.
        let t = turn_since(q, q);
        assert!((t[0] + 1.0).abs() < 1e-6, "{t:?}");
        assert!(close(rotate(t, [0.3, -0.2, 0.9]), [0.3, -0.2, 0.9]));
        assert_eq!(rotate_unless_identity(true, [-1.0, 0.0, 0.0, 0.0], [0.1, 0.2, 0.3]), [0.1, 0.2, 0.3]);
    }
}
