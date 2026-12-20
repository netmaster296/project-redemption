//! The engine's vector and intersection helpers, step for step.
//!
//! Comparisons mirror the x87 status tests, NaN included: `fcomp` + `test ah, 0x41` + `jp`
//! is "not (a <= b)", `test ah, 1` + `jne` is "a < b or unordered" (written `!(a >= b)`)
//! and so on, so each condition below is the one the branch takes.

use tsl_formats::bwm::Vec3;

/// `fstp dword`: round to float.
#[inline]
pub(crate) fn r(x: f64) -> f32 {
    x as f32
}

#[inline]
pub(crate) fn w(x: f32) -> f64 {
    x as f64
}

/// Vector::operator-=, which despite its name returns `a - b`.
pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| r(w(a[i]) - w(b[i])))
}

/// operator*, which despite its name returns `a + b` (as `b + a`).
pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| r(w(b[i]) + w(a[i])))
}

pub(crate) fn scale(v: Vec3, s: f32) -> Vec3 {
    v.map(|c| r(w(s) * w(c)))
}

/// dotProd: `(a.x * b.x + a.y * b.y) + a.z * b.z`, stored as a float.
pub(crate) fn dot(a: Vec3, b: Vec3) -> f32 {
    r(w(a[0]) * w(b[0]) + w(a[1]) * w(b[1]) + w(a[2]) * w(b[2]))
}

/// The same sum computed inline by several functions, `z * z' + (y * y' + x * x')`: the
/// same value as `dot` (addition commutes), named for where the code has it inline.
pub(crate) fn dot_inline(a: Vec3, b: Vec3) -> f32 {
    r(w(a[2]) * w(b[2]) + (w(a[1]) * w(b[1]) + w(a[0]) * w(b[0])))
}

/// CRT sqrt of a float, its double result stored as a float.
pub(crate) fn sqrt_f(x: f32) -> f32 {
    r(w(x).sqrt())
}

/// vector_magnitude: the sum of squares is stored as a float before the sqrt.
pub(crate) fn length(v: Vec3) -> f32 {
    let (x, y, z) = (w(v[0]), w(v[1]), w(v[2]));
    sqrt_f(r(z * z + (y * y + x * x)))
}

/// normalize: `v` scaled to unit length, or (1, 0, 0) if it is shorter than 1e-9.
pub(crate) fn normalize(v: Vec3) -> Vec3 {
    let length = length(v);
    if w(length) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    scale(v, r(1.0 / w(length)))
}

/// `|x|` as the code takes it (`x >= 0 or unordered ? x : -x`), keeping a -0.
pub(crate) fn abs(x: f32) -> f32 {
    if !(x < 0.0) { x } else { -x }
}

/// PlaneHeightAtPoint: the height of the plane `normal. p + distance = 0` at
/// (x, y), `-(nx * x + distance + ny * y) / nz` stored as a float; 0 for a vertical plane.
pub(crate) fn plane_height(normal: Vec3, distance: f32, x: f32, y: f32) -> f32 {
    if normal[2] == 0.0 {
        return 0.0;
    }
    r(-(w(normal[0]) * w(x) + w(distance) + w(normal[1]) * w(y)) / w(normal[2]))
}

/// What polyhit found: where the segment meets the polygon's plane, and the plane's unit
/// normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PolyHit {
    pub point: Vec3,
    pub normal: Vec3,
}

/// polyhit for a polygon given counter-clockwise: where the segment from `start`
/// to `end` passes through it from its front (the side its normal faces) to its back. Edges
/// count as inside; a segment lying in the plane never hits; a polygon whose normal is
/// shorter than 1e-8 is never hit.
pub(crate) fn polyhit(poly: &[Vec3], start: Vec3, end: Vec3) -> Option<PolyHit> {
    let n = poly.len();
    let mut normal = [0.0f32; 3];
    for c in 0..n.saturating_sub(2) {
        let (v0, v1, v2) = (poly[c], poly[(c + 1) % n], poly[(c + 2) % n]);
        let a = sub(v2, v1);
        let b = sub(v1, v0);
        let cross = [
            r(w(a[2]) * w(b[1]) - w(a[1]) * w(b[2])),
            r(w(a[0]) * w(b[2]) - w(a[2]) * w(b[0])),
            r(w(a[1]) * w(b[0]) - w(a[0]) * w(b[1])),
        ];
        normal = std::array::from_fn(|i| r(w(cross[i]) + w(normal[i])));
    }
    let magnitude = length(normal);
    // The 1e-8 is a float constant stored as a double.
    if w(magnitude) < w(1e-8f32) {
        return None;
    }
    let inverse = r(1.0 / w(magnitude));
    let normal = normal.map(|c| r(w(inverse) * w(c)));
    let distance = r(-w(dot_inline(poly[0], normal)));
    let start_side = r(w(dot_inline(normal, start)) + w(distance));
    if start_side < 0.0 {
        return None;
    }
    let end_side = r(w(dot_inline(normal, end)) + w(distance));
    if end_side > 0.0 {
        return None;
    }
    if end_side == start_side {
        return None;
    }
    let t = r(w(start_side) / (w(start_side) - w(end_side)));
    let near = scale(end, t);
    let rest = r(1.0 - w(t));
    let far = scale(start, rest);
    let point: Vec3 = std::array::from_fn(|i| r(w(near[i]) + w(far[i])));
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let p = sub(point, a);
        let e = sub(b, a);
        let cross = [
            r(w(p[2]) * w(e[1]) - w(p[1]) * w(e[2])),
            r(w(p[0]) * w(e[2]) - w(p[2]) * w(e[0])),
            r(w(p[1]) * w(e[0]) - w(p[0]) * w(e[1])),
        ];
        let side = dot_inline(cross, normal);
        if !(side >= 0.0) {
            return None;
        }
    }
    Some(PolyHit { point, normal })
}

/// GetRelativeSpacing?: which faces of the box `p` is outside of (0x20/0x10 below
/// or above in x, 8/4 in y, 2/1 in z). An unordered coordinate is outside of none.
fn outcode(p: Vec3, min: Vec3, max: Vec3) -> u8 {
    let mut code = 0;
    for (axis, (below, above)) in [(0x20, 0x10), (8, 4), (2, 1)].into_iter().enumerate() {
        if min[axis] > p[axis] {
            code |= below;
        } else if max[axis] < p[axis] {
            code |= above;
        }
    }
    code
}

/// BoxIntersect: whether the segment from `p0` to `p1` touches the box.
pub(crate) fn box_intersect(p0: Vec3, p1: Vec3, min: Vec3, max: Vec3) -> bool {
    let code = outcode(p0, min, max);
    if code == 0 {
        return true;
    }
    if code & outcode(p1, min, max) != 0 {
        return false;
    }
    // For the face p0 is outside of on each axis, where the segment crosses that face's plane
    // and whether that point is within the face (edges included).
    let crosses = |axis: usize, plane: f32| {
        let t = r((w(plane) - w(p0[axis])) / (w(p1[axis]) - w(p0[axis])));
        let at = |i: usize| r((1.0 - w(t)) * w(p0[i]) + w(t) * w(p1[i]));
        let (u, v) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (1, 0),
        };
        let (cu, cv) = (at(u), at(v));
        min[u] <= cu && max[u] >= cu && min[v] <= cv && max[v] >= cv
    };
    for (axis, (below, above)) in [(0x20, 0x10), (8, 4), (2, 1)].into_iter().enumerate() {
        let hit = if code & below != 0 {
            crosses(axis, min[axis])
        } else if code & above != 0 {
            crosses(axis, max[axis])
        } else {
            false
        };
        if hit {
            return true;
        }
    }
    false
}

/// : where the segment from p0 to p1 meets the plane normal. p + distance
/// = 0 (at p0 if it is parallel to it).
pub(crate) fn segment_plane(normal: Vec3, distance: f32, p0: Vec3, p1: Vec3) -> Vec3 {
    let d = sub(p1, p0);
    let denominator = dot_inline(d, normal);
    let mut t = 0.0f32;
    if denominator != 0.0 {
        let at = dot_inline(p0, normal);
        t = r(-(w(distance) + w(at)) / w(denominator));
    }
    add(scale(d, t), p0)
}

/// Whether `v` is within the closed range between `a` and `b`, as tests it.
fn within(a: f32, b: f32, v: f32) -> bool {
    (a <= b && a <= v && b >= v) || (b <= a && b <= v && a >= v)
}

/// Whether `v` is outside the closed range between `a` and `b`, as tests it
/// (an unordered `v` is outside).
fn outside(a: f32, b: f32, v: f32) -> bool {
    (a <= b && (!(a <= v) || !(b >= v))) || (b <= a && (!(b <= v) || !(a >= v)))
}

/// : where segment p1-p2 crosses segment p3-p4 seen from above, with the height
/// of that point along p3-p4. Endpoints count; segments pointing the same way never cross.
/// The point is returned whether or not they cross (the engine writes it either way, its z
/// only when they do: `None` there).
pub(crate) fn segments_cross(p1: Vec3, p2: Vec3, p3: Vec3, p4: Vec3) -> (bool, [f32; 2], Option<f32>) {
    let (dx1, dy1) = (w(p2[0]) - w(p1[0]), w(p2[1]) - w(p1[1]));
    let (dx2, dy2) = (w(p4[0]) - w(p3[0]), w(p4[1]) - w(p3[1]));
    let mut cosine = r(dx1 * dx2 + dy1 * dy2);
    let length1 = sqrt_f(r(dy1 * dy1 + dx1 * dx1));
    let length2 = sqrt_f(r(dy2 * dy2 + dx2 * dx2));
    cosine = r(w(cosine) / w(length1));
    cosine = r(w(cosine) / w(length2));
    if cosine == 1.0 {
        return (false, [0.0; 2], None);
    }
    let (x, y);
    let mut hit = false;
    if p2[0] == p1[0] {
        let slope = r(dy2 / dx2);
        x = p1[0];
        y = r(w(p3[1]) - w(slope) * w(p3[0]) + w(slope) * w(p1[0]));
        if within(p3[1], p4[1], y) {
            hit = !(outside(p1[1], p2[1], y) || outside(p3[0], p4[0], x));
        }
    } else if p4[0] == p3[0] {
        let slope = r(dy1 / dx1);
        x = p3[0];
        y = r(w(p1[1]) - w(slope) * w(p1[0]) + w(slope) * w(p3[0]));
        if within(p1[1], p2[1], y) {
            hit = !(outside(p3[1], p4[1], y) || outside(p1[0], p2[0], x));
        }
    } else {
        let slope1 = r(dy1 / dx1);
        let slope2 = r(dy2 / dx2);
        if w(slope2) - w(slope1) == 0.0 {
            return (false, [0.0; 2], None);
        }
        // The line through p1-p2 as a vertical plane, then where p3-p4 (flattened) meets it.
        let raw = [r(w(p2[1]) - w(p1[1])), r(w(p1[0]) - w(p2[0])), 0.0];
        let normal = if length1 == 0.0 { raw } else { scale(raw, r(1.0 / w(length1))) };
        let distance = r(-w(dot(normal, [p1[0], p1[1], 0.0])));
        let at = segment_plane(normal, distance, [p3[0], p3[1], 0.0], [p4[0], p4[1], 0.0]);
        (x, y) = (at[0], at[1]);
        hit = if abs(slope2) > 1.0 { within(p3[1], p4[1], y) } else { within(p3[0], p4[0], x) };
        if hit {
            hit = !if abs(slope1) > 1.0 { outside(p1[1], p2[1], y) } else { outside(p1[0], p2[0], x) };
        }
    }
    if !hit {
        return (false, [x, y], None);
    }
    let across_x = abs(r(w(p3[0]) - w(p4[0])));
    let across_y = abs(r(w(p3[1]) - w(p4[1])));
    let t = if across_y <= across_x {
        r((w(x) - w(p3[0])) / (w(p4[0]) - w(p3[0])))
    } else {
        r((w(y) - w(p3[1])) / (w(p4[1]) - w(p3[1])))
    };
    let z = r((w(p4[2]) - w(p3[2])) * w(t) + w(p3[2]));
    (true, [x, y], Some(z))
}

/// : where the circle (as a sphere, though callers flatten everything) around
/// `center` crosses the segment from `p0` to `p1`: the engine's count (1 for a tangent
/// point on the segment, else the roots in [0, 1] of the two) and the points (the first
/// root that is on the segment first).
pub(crate) fn circle_crossings(center: Vec3, radius: f32, p0: Vec3, p1: Vec3) -> (u32, [Option<Vec3>; 2]) {
    let d = sub(p1, p0);
    let f = sub(p0, center);
    let a = dot(d, d);
    let b = r(w(dot(d, f)) * 2.0);
    let c = r(w(dot(f, f)) - w(radius) * w(radius));
    let discriminant = r(w(b) * w(b) - w(a) * w(c) * 4.0);
    let on_segment = |t: f32| !(t < 0.0) && t <= 1.0 && !t.is_nan();
    let point = |t: f32| add(scale(d, t), p0);
    if discriminant == 0.0 {
        let t = r(-w(b) / (w(a) * 2.0));
        return if on_segment(t) { (1, [Some(point(t)), None]) } else { (0, [None, None]) };
    }
    if !(discriminant > 0.0) {
        return (0, [None, None]);
    }
    let mut count = 2;
    let mut points = [None, None];
    let minus_b = -w(b);
    let root = sqrt_f(discriminant);
    let t = r((w(root) + minus_b) / (w(a) * 2.0));
    if on_segment(t) {
        points[0] = Some(point(t));
    } else {
        count -= 1;
    }
    let root = sqrt_f(discriminant);
    let t = r((minus_b - w(root)) / (w(a) * 2.0));
    if on_segment(t) {
        if count == 2 {
            points[1] = Some(point(t));
        } else {
            points[0] = Some(point(t));
        }
    } else {
        count -= 1;
    }
    (count, points)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const TRIANGLE: [Vec3; 3] = [[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [0.0, 2.0, 1.0]];

    pub(crate) fn close(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
    }

    fn hit(start: Vec3, end: Vec3) -> Option<Vec3> {
        polyhit(&TRIANGLE, start, end).map(|h| h.point)
    }

    #[test]
    fn triangle_is_hit_from_the_front_only() {
        let point = hit([0.5, 0.5, 5.0], [0.5, 0.5, -5.0]).unwrap();
        assert!(close(point, [0.5, 0.5, 1.0]), "{point:?}");
        assert_eq!(hit([0.5, 0.5, -5.0], [0.5, 0.5, 5.0]), None);
        // Edges count; outside does not.
        assert!(hit([1.0, 1.0, 5.0], [1.0, 1.0, 0.0]).is_some());
        assert_eq!(hit([1.5, 1.5, 5.0], [1.5, 1.5, 0.0]), None);
        // Stopping short of the plane misses.
        assert_eq!(hit([0.5, 0.5, 5.0], [0.5, 0.5, 2.0]), None);
    }

    #[test]
    fn box_test() {
        let (min, max) = ([0.0; 3], [1.0; 3]);
        assert!(box_intersect([0.5; 3], [9.0; 3], min, max));
        assert!(box_intersect([-1.0, 0.5, 0.5], [2.0, 0.5, 0.5], min, max));
        assert!(!box_intersect([-1.0, 0.5, 0.5], [-0.5, 0.5, 0.5], min, max));
        assert!(!box_intersect([-1.0, 2.0, 0.5], [2.0, 2.0, 0.5], min, max));
        // Touching a face counts.
        assert!(box_intersect([0.5, 0.5, 5.0], [0.5, 0.5, 1.0], min, max));
    }

    #[test]
    fn crossing_segments() {
        let cross = |a, b, c, d| {
            let (hit, [x, y], z) = segments_cross(a, b, c, d);
            hit.then(|| [x, y, z.unwrap()])
        };
        assert_eq!(cross([0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 4.0], [2.0, 0.0, 0.0]), Some([1.0, 1.0, 2.0]));
        // Vertical and horizontal, meeting at an endpoint.
        assert_eq!(cross([1.0, 0.0, 0.0], [1.0, 2.0, 0.0], [0.0, 2.0, 0.0], [1.0, 2.0, 0.0]), Some([1.0, 2.0, 0.0]));
        assert_eq!(cross([0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0], [3.0, -1.0, 0.0]), None);
        assert_eq!(cross([0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 2.0, 0.0]), None);
    }

    #[test]
    fn circle() {
        let count = |p0, p1| circle_crossings([0.0; 3], 1.0, p0, p1).0;
        assert_eq!(count([-2.0, 0.0, 0.0], [2.0, 0.0, 0.0]), 2);
        assert_eq!(count([0.0, 0.0, 0.0], [2.0, 0.0, 0.0]), 1);
        assert_eq!(count([-0.5, 0.0, 0.0], [0.5, 0.0, 0.0]), 0);
        assert_eq!(count([-2.0, 3.0, 0.0], [2.0, 3.0, 0.0]), 0);
        // A vertical edge seen from above is a point: no crossing, even on the circle.
        assert_eq!(count([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]), 0);
    }

    #[test]
    fn normalize_short_vectors_to_x() {
        assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([0.0, 3.0, 4.0]), [0.0, 0.6, 0.8]);
    }
}
