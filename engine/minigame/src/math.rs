//! The vector, quaternion and RK4 helpers the minigame's code calls, as the engine computes them.
//!
//! Most are other packages' lifts living in tsl-render (aur_math.rs, rk4.rs, head_turn.rs) and
//! tsl-items (spawn_bag.rs); this crate sits below tsl-sim (the SWMG_* routines will drive it from
//! there), so it keeps its own copies rather than depend on the renderer. The tests at the bottom
//! pin each copy to the renderer's lift over random inputs. The three 6-float state helpers
//! are this package's own functions.
//!
//! the game's x87 code runs with the precision control at 53 bits: what an expression keeps on the
//! FPU stack is a double, what it stores is a float. `w` widens a float, `r` is a store.
//!
//! Vectors are `[x, y, z]`, quaternions `[w, x, y, z]` as the engine keeps them.

// The written-out compares and the multiplications by -1 are the game's: a NaN takes the branch the
// x87 flags send it down, and `x * -1.0` keeps a NaN's sign where `-x` flips it.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply, clippy::manual_clamp)]

pub type V3 = [f32; 3];
pub type Q4 = [f32; 4];
pub type State6 = [f32; 6];

#[inline]
pub fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
pub fn r(x: f64) -> f32 {
    x as f32
}

pub const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
pub const RAD_TO_DEG: f64 = 57.295_776_367_187_5;

/// operator*, each part a float.
pub fn add(a: V3, b: V3) -> V3 {
    [r(w(b[0]) + w(a[0])), r(w(b[1]) + w(a[1])), r(w(b[2]) + w(a[2]))]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [r(w(a[0]) - w(b[0])), r(w(a[1]) - w(b[1])), r(w(a[2]) - w(b[2]))]
}

/// operator*: `s * v`, and vectorComponentMult, `v * s`: each part a float.
pub fn scale(s: f32, v: V3) -> V3 {
    [r(w(s) * w(v[0])), r(w(s) * w(v[1])), r(w(s) * w(v[2]))]
}

/// dotProd: `(x + y) + z` of the products in doubles, a float.
pub fn dot(a: V3, b: V3) -> f32 {
    r((w(a[0]) * w(b[0]) + w(a[1]) * w(b[1])) + w(a[2]) * w(b[2]))
}

pub fn state6(first: V3, second: V3) -> State6 {
    [first[0], first[1], first[2], second[0], second[1], second[2]]
}

/// The two halves of a 6-float state.
pub fn halves(s: State6) -> (V3, V3) {
    ([s[0], s[1], s[2]], [s[3], s[4], s[5]])
}

/// : `a + b` for two 6-float states, the second halves first, each
/// through `operator*`.
pub fn add6(a: State6, b: State6) -> State6 {
    let ((av, ap), (bv, bp)) = (halves(a), halves(b));
    let p = add(ap, bp);
    let v = add(av, bv);
    state6(v, p)
}

/// : each float times the float `1 / s` (a
/// product, not a quotient: `1 / s` is stored first), or all zero for `s` = 0; a NaN `s` isn't 0
/// (tsl-render motion.rs `state6_over`).
pub fn state6_over(state: State6, s: f32) -> State6 {
    if s == 0.0 {
        return [0.0; 6];
    }
    let inverse = r(1.0 / w(s));
    state.map(|x| r(w(x) * w(inverse)))
}

/// The RK4 step writes out (the same as and the player's drive, tsl-render
/// rk4.rs `rk4_step`): over a state (velocity, position), the input the last step ended with and
/// this one's, and `dt`. `force(velocity, input)` is called four times, in this order: at the
/// start with the last input, twice at the middle with the inputs' mean, at the end with this
/// input. Each stage `k = (dt × force, dt × velocity)`; the middle states take half of it, the
/// last one all of it; the answer is `((((s + k1/6) + k2/3) + k3/3) + k4/6)`.
pub fn rk4_step(state: State6, last: V3, input: V3, dt: f32, mut force: impl FnMut(V3, V3) -> V3) -> State6 {
    let mid = scale(0.5, add(input, last));
    let (v, p) = halves(state);
    let stage = |a: V3, v: V3| state6(scale(dt, a), scale(dt, v));
    let half = |k: State6| {
        let (kv, kp) = halves(k);
        state6(scale(0.5, kv), scale(0.5, kp))
    };
    let from = |k: State6| {
        let (kv, kp) = halves(k);
        (add(v, kv), add(p, kp))
    };
    let a1 = force(v, last);
    let k1 = stage(a1, v);
    let (v2, _) = from(half(k1));
    let a2 = force(v2, mid);
    let k2 = stage(a2, v2);
    let (v3, _) = from(half(k2));
    let a3 = force(v3, mid);
    let k3 = stage(a3, v3);
    let (v4, _) = from(k3);
    let a4 = force(v4, input);
    let k4 = stage(a4, v4);
    let s1 = add6(state, state6_over(k1, 6.0));
    let s2 = add6(s1, state6_over(k2, 3.0));
    let s3 = add6(s2, state6_over(k3, 3.0));
    add6(s3, state6_over(k4, 6.0))
}

/// The inline Quaternion × Vector (tsl-render aur_math.rs `rotate`): unless `snap` (
/// 1 in the game) and w is exactly ±1, the nine products stored as floats, then each part
/// `(vx m0 + vy m1) + vz m2` in doubles stored as a float.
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

pub fn fixed_order_mul(l: Q4, a: Q4) -> Q4 {
    let p = |i: usize, j: usize| w(l[i]) * w(a[j]);
    [
        r(((p(0, 0) - p(1, 1)) - p(2, 2)) - p(3, 3)),
        r(((p(0, 1) + p(1, 0)) + p(3, 2)) - p(2, 3)),
        r(((p(2, 0) - p(3, 1)) + p(0, 2)) + p(1, 3)),
        r(((p(2, 1) + p(3, 0)) - p(1, 2)) + p(0, 3)),
    ]
}

/// Quaternion::Quaternion(axis, angle).
pub fn quaternion(axis: V3, angle: f32) -> Q4 {
    tsl_world::object::quaternion(axis, angle)
}

pub fn normalize(v: V3) -> V3 {
    tsl_world::object::normalize(v)
}

/// Quaternion::ydir.
pub fn ydir(q: Q4) -> V3 {
    tsl_world::object::ydir(q)
}

/// (Quaternion::xdir): where q turns the x axis, each part a float.
pub fn xdir(q: Q4) -> V3 {
    let [qw, x, y, z] = q.map(w);
    [r(1.0 - (z * z + y * y) * 2.0), r((z * qw + y * x) * 2.0), r((z * x - y * qw) * 2.0)]
}

/// Quaternion::zdir: where q turns the z axis, each part a float.
pub fn zdir(q: Q4) -> V3 {
    let [qw, x, y, z] = q.map(w);
    [r((y * qw + z * x) * 2.0), r((z * y - x * qw) * 2.0), r(1.0 - (y * y + x * x) * 2.0)]
}

/// `Pitch(vector)`: the elevation in degrees.
pub fn pitch(v: V3) -> f32 {
    let [x, y, z] = v.map(w);
    let yy = r(y * y);
    let xx = r(x * x);
    let sum = r(w(yy) + w(xx));
    let flat = r(w(sum).sqrt());
    let angle = r(z.atan2(w(flat)));
    r(w(angle) * RAD_TO_DEG)
}

/// `Yaw(vector)`: the heading in degrees, 0 for x = y = 0.
pub fn yaw(v: V3) -> f32 {
    if v[1] == 0.0 && v[0] == 0.0 {
        return 0.0;
    }
    let heading = r((-w(v[0])).atan2(w(v[1])));
    r(w(heading) * RAD_TO_DEG)
}

/// YawPitchRoll, degrees.
pub fn yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> Q4 {
    let rad = |d: f32| r(w(d) * DEG_TO_RAD);
    let (yaw, pitch, roll) = (rad(yaw), rad(pitch), rad(roll));
    let p = quaternion([1.0, 0.0, 0.0], pitch);
    let y = quaternion([0.0, 0.0, 1.0], yaw);
    let rr = quaternion([0.0, 1.0, 0.0], roll);
    fixed_order_mul(rr, fixed_order_mul(p, y))
}

/// Yaw of a quaternion.
pub fn quaternion_yaw(q: Q4) -> f32 {
    let [qw, x, y, z] = q.map(w);
    let dx = r((y * x - z * qw) * 2.0);
    let dy = r(1.0 - (x * x + z * z) * 2.0);
    if dy == 0.0 && dx == 0.0 {
        return 0.0;
    }
    let radians = r((-w(dx)).atan2(w(dy)));
    r(w(radians) * RAD_TO_DEG)
}

/// Pitch of a quaternion.
pub fn quaternion_pitch(q: Q4) -> f32 {
    let [x, y, z] = ydir(q);
    let xx = r(w(x) * w(x));
    let yy = r(w(y) * w(y));
    let sum = r(w(yy) + w(xx));
    let root = r(w(sum).sqrt());
    let angle = r(w(z).atan2(w(root)));
    r(w(angle) * RAD_TO_DEG)
}

/// Roll: the roll left once the yaw and then the pitch
/// are taken out.
pub fn roll(q: Q4) -> f32 {
    let angle = r(-w(quaternion_yaw(q)) * DEG_TO_RAD);
    let q = fixed_order_mul(q, quaternion([0.0, 0.0, 1.0], angle));
    let angle = r(-w(quaternion_pitch(q)) * DEG_TO_RAD);
    let q = fixed_order_mul(q, quaternion([1.0, 0.0, 0.0], angle));
    let x = xdir(q);
    let across = r(-w(x[2]));
    let radians = r(w(across).atan2(w(x[0])));
    r(w(radians) * RAD_TO_DEG)
}

/// vector_magnitude: the squares' sum as a float, its square root as a float.
pub fn magnitude(v: V3) -> f32 {
    let squares = r((w(v[0]) * w(v[0]) + w(v[1]) * w(v[1])) + w(v[2]) * w(v[2]));
    r(w(squares).sqrt())
}

/// pi as a double.
const PI_F: f64 = 3.141_592_741_012_573_2;

pub fn direction_quaternion(direction: V3) -> Q4 {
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

fn abs_f32(v: f32) -> f32 {
    v.abs()
}

/// The absolute value writes inline: `-v` (a float) when `v < 0`, else `v`.
fn abs_quiet(v: f32) -> f32 {
    if v < 0.0 { r(-w(v)) } else { v }
}

/// : the gap
/// between the segments `p0`–`p1` and `q0`–`q1` as the largest coordinate of the closest points'
/// difference in size.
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u32);

    impl Random {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }
        fn f(&mut self) -> f32 {
            match self.next() % 16 {
                0 => 0.0,
                1 => 1.0,
                2 => -1.0,
                _ => (self.next() as f32 / u32::MAX as f32) * 20.0 - 10.0,
            }
        }
        fn v(&mut self) -> V3 {
            [self.f(), self.f(), self.f()]
        }
        fn q(&mut self) -> Q4 {
            [self.f(), self.f(), self.f(), self.f()]
        }
    }

    fn same(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()))
    }

    /// Each copy gives the bits of the lift it mirrors.
    #[test]
    fn the_copies_match_the_renderers_and_the_items_lifts() {
        use tsl_render::aur_math as am;
        let mut g = Random(0x1234_5678);
        for _ in 0..4000 {
            let (a, b, c, d) = (g.v(), g.v(), g.v(), g.v());
            let q = g.q();
            assert!(same(&add(a, b), &am::add(a, b)));
            assert!(same(&sub(a, b), &am::sub(a, b)));
            assert!(same(&scale(a[0], b), &am::scale(a[0], b)));
            assert!(same(&[dot(a, b)], &[am::dot(a, b)]));
            assert!(same(&rotate(q, a, true), &am::rotate(q, a, true)));
            assert!(same(&rotate(q, a, false), &am::rotate(q, a, false)));
            assert!(same(&conjugate(q), &am::conjugate(q)));
            assert!(same(&xdir(q), &am::xdir(q)));
            assert!(same(&[roll(q)], &[am::roll(q)]));
            assert!(same(&[segments_gap(a, b, c, d)], &[am::segments_gap(a, b, c, d)]));
            assert!(same(&direction_quaternion(a), &am::direction_quaternion(a)));
            let r2 = g.q();
            assert!(same(&fixed_order_mul(q, r2), &tsl_render::head_turn::fixed_order_mul(q, r2)));
            assert!(same(&[quaternion_yaw(q)], &[tsl_render::head_turn::quaternion_yaw(q)]));
            assert!(same(&[quaternion_pitch(q)], &[tsl_render::head_turn::quaternion_pitch(q)]));
            assert!(same(&yaw_pitch_roll(a[0], a[1], a[2]), &tsl_render::head_turn::yaw_pitch_roll(a[0], a[1], a[2])));
            assert!(same(&[pitch(a)], &[tsl_items::spawn_bag::pitch(a)]));
            assert!(same(&[yaw(a)], &[tsl_items::spawn_bag::yaw(a)]));
            assert!(same(&zdir(q), &tsl_render::behaviors::zdir(q)));
            let s: State6 = [a[0], a[1], a[2], b[0], b[1], b[2]];
            assert!(same(&state6_over(s, c[0]), &tsl_render::motion::state6_over(s, c[0])));
            let input = c;
            let force = |v: V3, u: V3| sub(scale(2.0, u), scale(0.5, v));
            let f2 = |v: [f32; 3], u: [f32; 3]| tsl_render::rk4::sub3(tsl_render::rk4::scale3(u, 2.0), tsl_render::rk4::scale3(v, 0.5));
            assert!(same(&rk4_step(s, d, input, b[2], force), &tsl_render::rk4::rk4_step(s, d, input, b[2], f2)));
        }
    }

    #[test]
    fn the_six_float_helpers() {
        assert_eq!(state6([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(add6([1.0; 6], [0.5; 6]), [1.5; 6]);
        assert_eq!(state6_over([3.0; 6], 0.0), [0.0; 6]);
        // A product with the float 1/3, not a quotient: 1/3 rounds first.
        let third = 1.0f32 / 3.0;
        assert_eq!(state6_over([3.0; 6], 3.0)[0], 3.0 * third);
    }
}
