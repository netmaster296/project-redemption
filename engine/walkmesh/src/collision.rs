//! CSWCollisionMesh::NoNonWalkPolys: whether a creature can move along a segment
//! without touching a non-walkable face.

use tsl_formats::bwm::Vec3;

use crate::RoomMesh;
use crate::geometry::{
    add, circle_crossings, dot, dot_inline, length, normalize, r, scale, segment_plane, segments_cross, sqrt_f, sub, w,
};
use crate::mesh::{Bad, Checked};
use crate::room::material_bit;

/// The bounding box around the swept area is padded by this (a float constant widened).
const PAD: f32 = 0.01;
/// The circle around the end is this much wider than the creature.
const CIRCLE_SLACK: f32 = 0.001;
/// How much further back than touching a side the reported stop is.
const STOP_SLACK: f32 = 0.03;
/// The static "up" vector (set to (0, 0, 1) by ) the engine crosses
/// with to test whether a face covers the start.
const UP: Vec3 = [0.0, 0.0, 1.0];

/// `a x UP`, as the engine computes it (each component stored).
fn cross_up(a: Vec3) -> Vec3 {
    let (x, y, z) = (w(a[0]), w(a[1]), w(a[2]));
    let (ux, uy, uz) = (w(UP[0]), w(UP[1]), w(UP[2]));
    [r(z * uy - y * uz), r(x * uz - z * ux), r(y * ux - x * uy)]
}

/// The swept area: the rectangle from `start` to `end`, `radius` to each side, and a circle
/// of `radius` around `end`, with a padded bounding box.
struct Sweep {
    start: Vec3,
    end: Vec3,
    radius: f32,
    length: f32,
    along: Vec3,
    right: Vec3,
    width: f32,
    corners: [Vec3; 4],
    min: [f32; 2],
    max: [f32; 2],
}

impl Sweep {
    fn new(start: Vec3, end: Vec3, radius: f32) -> Sweep {
        let (a, b) = (start, end);
        let mut d = sub(b, a);
        d[2] = 0.0;
        let length = length(d);
        let along = normalize(d);
        let right = [along[1], -along[0], 0.0];
        let forward = scale(along, radius);
        let left = [-forward[1], forward[0], 0.0];
        let mut corners = [add(a, left), add(add(b, forward), left), sub(add(b, forward), left), sub(a, left)];
        let width = r(w(radius) + w(radius));
        // The corner extreme in each direction depends on the quadrant the segment heads into
        // (an unordered y counts as heading up).
        let quadrant: usize = match (a[0] <= b[0], !(a[1] > b[1])) {
            (true, true) => 1,
            (true, false) => 0,
            (false, true) => 2,
            (false, false) => 3,
        };
        let pad = w(PAD);
        let min = [r(w(corners[(quadrant + 3) % 4][0]) - pad), r(w(corners[(quadrant + 2) % 4][1]) - pad)];
        let max = [r(w(corners[(quadrant + 1) % 4][0]) + pad), r(w(corners[quadrant][1]) + pad)];
        // Then the far corners are pulled back to `end`.
        corners[1] = add(corners[1], scale(normalize(sub(corners[0], corners[1])), radius));
        corners[2] = add(corners[2], scale(normalize(sub(corners[3], corners[2])), radius));
        Sweep { start, end, radius, length, along, right, width, corners, min, max }
    }

    /// Whether the vertex is inside the swept area (seen from above).
    fn covers(&self, v: Vec3) -> bool {
        let offset = sub(v, self.corners[0]);
        let t = dot(offset, self.along);
        if !(self.length >= t) || !(t >= 0.0) {
            let to_end = sub(v, self.end);
            let distance = dot(to_end, to_end);
            w(self.radius) * w(self.radius) >= w(distance)
        } else {
            let s = dot(offset, self.right);
            self.width >= s && s >= 0.0
        }
    }
}

/// CSWCollisionMesh's hit report, CWalkHitInfo (0x48 bytes; its constructor zeroes it and
/// sets the object to OBJECT_INVALID). NoNonWalkPolys fills it when something is in the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkHitInfo {
    /// +0: 1 when a face is in the way, 2 when a face covers the start.
    pub kind: u32,
    /// +4: where to stop.
    pub stop: Vec3,
    /// : the normal to slide along.
    pub normal: Vec3,
    /// and : the side of the face that was met (both its corner for a corner).
    pub from: Vec3,
    pub to: Vec3,
    /// : the face's normal.
    pub face_normal: Vec3,
    /// : the object whose walkmesh this is (set by the area's callers).
    pub object: u32,
    /// : 1 a side, 2 a corner (or a side seen end on, or a side parallel to the walk), 3
    /// a face covering the start.
    pub detail: u32,
}

impl WalkHitInfo {
    /// CWalkHitInfo::CWalkHitInfo.
    pub fn new() -> WalkHitInfo {
        WalkHitInfo {
            kind: 0,
            stop: [0.0; 3],
            normal: [0.0; 3],
            from: [0.0; 3],
            to: [0.0; 3],
            face_normal: [0.0; 3],
            object: 0x7f00_0000,
            detail: 0,
        }
    }

    pub fn from_words(w: [u32; 18]) -> WalkHitInfo {
        let v = |i: usize| [f32::from_bits(w[i]), f32::from_bits(w[i + 1]), f32::from_bits(w[i + 2])];
        WalkHitInfo { kind: w[0], stop: v(1), normal: v(4), from: v(7), to: v(10), face_normal: v(13), object: w[16], detail: w[17] }
    }

    pub fn to_words(self) -> [u32; 18] {
        let mut w = [0u32; 18];
        w[0] = self.kind;
        for (i, v) in [self.stop, self.normal, self.from, self.to, self.face_normal].into_iter().enumerate() {
            for k in 0..3 {
                w[1 + 3 * i + k] = v[k].to_bits();
            }
        }
        w[16] = self.object;
        w[17] = self.detail;
        w
    }
}

impl Default for WalkHitInfo {
    fn default() -> WalkHitInfo {
        WalkHitInfo::new()
    }
}

/// The obstacle nearest the start along the walk, as the face loop keeps it when there is a
/// report to fill: a corner inside the swept area, or where a side crosses its outline.
#[derive(Clone, Copy)]
struct Nearest {
    corner: bool,
    point: Vec3,
    face: usize,
    /// The corner, or the side's first corner, in the face.
    index: usize,
}

/// The face loop's verdict.
enum Sweep2 {
    Clear,
    /// Something is in the way (no report wanted: the first thing found).
    Blocked,
    /// A face covers the start (with a report).
    Covers,
    /// The obstacle nearest the start (with a report).
    Nearest(Nearest),
}

/// The face loop of NoNonWalkPolys. Without a report it stops at the first face in the way;
/// with one it keeps the obstacle nearest the start along the walk (a strictly nearer one
/// replaces it), stopping only at a face that covers the start.
#[allow(clippy::too_many_arguments)]
fn faces_in_the_way(mesh: &RoomMesh, sweep: &Sweep, min_z: f32, max_z: f32, report: bool, tri: &mut [Vec3; 3]) -> Checked<Sweep2> {
    let m = &mesh.mesh;
    let a = sweep.start;
    let mask = mesh.masks().walk_check;
    let mut nearest: Option<Nearest> = None;
    let mut nearest_along = f32::MAX;
    let consider = |nearest: &mut Option<Nearest>, nearest_along: &mut f32, corner: bool, point: Vec3, face: usize, index: usize, any_side: bool| {
        let along = dot(sub(point, a), sweep.along);
        if (any_side || along >= 0.0) && *nearest_along > along {
            *nearest = Some(Nearest { corner, point, face, index });
            *nearest_along = along;
        }
    };
    for face in m.walkable_faces()..m.faces.len() {
        // The engine keeps the corners of the last face read: a negative vertex index leaves
        // that corner as it was.
        for (k, &index) in m.faces[face].iter().enumerate() {
            if (index as i32) >= 0 {
                tri[k] = m.vertex(index)?;
            }
        }
        let bit = material_bit(m.material(face)?);
        if !(max_z >= min_z) || mask & bit == 0 {
            continue;
        }
        let t = *tri;
        if !((sweep.max[0] >= t[0][0] || sweep.max[0] >= t[1][0] || sweep.max[0] >= t[2][0])
            && (sweep.min[0] <= t[0][0] || sweep.min[0] <= t[1][0] || sweep.min[0] <= t[2][0])
            && (sweep.max[1] >= t[0][1] || sweep.max[1] >= t[1][1] || sweep.max[1] >= t[2][1])
            && (sweep.min[1] <= t[0][1] || sweep.min[1] <= t[1][1] || sweep.min[1] <= t[2][1])
            && (max_z >= t[0][2] || max_z >= t[1][2] || max_z >= t[2][2])
            && (min_z <= t[0][2] || min_z <= t[1][2] || min_z <= t[2][2]))
        {
            continue;
        }
        let mut outside = [false; 3];
        for (k, &v) in t.iter().enumerate() {
            outside[k] = !sweep.covers(v);
            if !outside[k] && min_z <= v[2] && max_z >= v[2] {
                if !report {
                    return Ok(Sweep2::Blocked);
                }
                consider(&mut nearest, &mut nearest_along, true, v, face, k, true);
            }
        }
        for k in 0..3 {
            let next = (k + 1) % 3;
            if !outside[k] && !outside[next] {
                continue;
            }
            let (p, q) = (t[k], t[next]);
            let c = &sweep.corners;
            for s in [0, 2, 3] {
                let (crosses, [x, y], z) = segments_cross(p, q, c[s], c[(s + 1) % 4]);
                if crosses {
                    if !report {
                        return Ok(Sweep2::Blocked);
                    }
                    consider(&mut nearest, &mut nearest_along, false, [x, y, z.unwrap_or_default()], face, k, true);
                }
            }
            let centre = [sweep.end[0], sweep.end[1], 0.0];
            let radius = r(w(sweep.radius) + w(CIRCLE_SLACK));
            let (count, points) = circle_crossings(centre, radius, [p[0], p[1], 0.0], [q[0], q[1], 0.0]);
            if !report {
                if count as i32 > 0 {
                    return Ok(Sweep2::Blocked);
                }
                continue;
            }
            // Two points: the second is looked at first; one: the first.
            let order: &[usize] = match count {
                2 => &[1, 0],
                1 => &[0],
                _ => &[],
            };
            for &i in order {
                if let Some(point) = points[i] {
                    consider(&mut nearest, &mut nearest_along, false, point, face, k, false);
                }
            }
        }
        // A zero-area vertical wall triangle (e.g. an open door leaf whose 3 vertices share one
        // 2D line) has no horizontal footprint and cannot cover `start` seen from above; without
        // this guard, a walker colinear with the vertical plane gets a false `Sweep2::Covers`
        // (`kind = 2, detail = 3`) which disables wall sliding completely.
        let area2d = r((w(t[1][0]) - w(t[0][0])) * (w(t[2][1]) - w(t[0][1])) - (w(t[1][1]) - w(t[0][1])) * (w(t[2][0]) - w(t[0][0])));
        let covers_start = area2d.abs() > 1e-6
            && (0..3).all(|k| {
                let next = (k + 1) % 3;
                let edge = sub(t[next], t[k]);
                let normal = cross_up(sub(t[k], a));
                dot(edge, normal) >= 0.0
            });
        if covers_start {
            return Ok(if report { Sweep2::Covers } else { Sweep2::Blocked });
        }
    }
    Ok(match nearest {
        Some(n) if report => Sweep2::Nearest(n),
        _ => Sweep2::Clear,
    })
}

/// with only its first out-point asked for: the point of the line `p1 + t d1`
/// nearest the line `p2 + s d2`, found as where the first line meets the plane holding the
/// second and their common normal.
fn nearest_on_first_line(p1: Vec3, d1: Vec3, p2: Vec3, d2: Vec3) -> Vec3 {
    let cross = |u: Vec3, v: Vec3| -> Vec3 {
        let (u, v) = (u.map(w), v.map(w));
        [r(u[2] * v[1] - u[1] * v[2]), r(u[0] * v[2] - u[2] * v[0]), r(u[1] * v[0] - u[0] * v[1])]
    };
    // Vector::Normalize on a static: the same steps as normalize.
    let common = normalize(cross(d2, d1));
    let across = normalize(cross(common, d2));
    let distance = r(-w(dot_inline(p2, across)));
    let far = [r(w(d1[0]) + w(p1[0])), r(w(d1[1]) + w(p1[1])), r(w(d1[2]) + w(p1[2]))];
    segment_plane(across, distance, p1, far)
}

/// The report for the nearest obstacle.
fn report_for(mesh: &RoomMesh, sweep: &Sweep, nearest: Nearest, tri: &mut [Vec3; 3]) -> Checked<WalkHitInfo> {
    let m = &mesh.mesh;
    let (a, b, radius) = (sweep.start, sweep.end, sweep.radius);
    for (k, &index) in m.faces.get(nearest.face).ok_or(Bad)?.iter().enumerate() {
        if (index as i32) >= 0 {
            tri[k] = m.vertex(index)?;
        }
    }
    let k = nearest.index;
    let (v, q, after) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
    let face_normal = m.normal(nearest.face)?;
    let p = nearest.point;
    let mut report = WalkHitInfo::new();
    report.kind = 1;
    report.face_normal = face_normal;
    // A vertical side (the same x and y at both ends, not the same height) counts as its
    // corner.
    if nearest.corner || (q[0] == v[0] && q[1] == v[1] && !(q[2] == v[2])) {
        let along = r(w(dot(sub(p, a), sweep.along)) + w(1e-3f32));
        let c1 = cross_up(sub(after, v));
        let c2 = cross_up(sub(v, q));
        // Vertical edges (every door .dwk wall quad has strictly vertical edges where dx=dy=0)
        // yield `cross_up([0, 0, dz]) == [0, 0, 0]`. `normalize([0,0,0])` returns `[1, 0, 0]` in
        // `geometry.rs`, which would skew the door slide normal by 45°-90°; skip degenerate
        // zero-length edge normals so door faces/jambs always slide cleanly!
        let has1 = dot(c1, c1) > 1e-12;
        let has2 = dot(c2, c2) > 1e-12;
        let mut normal = match (has1, has2) {
            (true, true) => normalize(add(normalize(c2), normalize(c1))),
            (true, false) => normalize(c1),
            (false, true) => normalize(c2),
            (false, false) => {
                let fn_xy = [face_normal[0], face_normal[1], 0.0];
                if dot(fn_xy, fn_xy) > 1e-12 {
                    normalize(fn_xy)
                } else {
                    normalize(sub(a, p))
                }
            }
        };
        let back = scale(sweep.along, r(w(along) - w(radius)));
        if dot(UP, face_normal) <= 0.0 && dot(normal, face_normal) < 0.0 {
            normal = normal.map(|c| -c);
        }
        report.stop = add(a, back);
        report.normal = normal;
        report.from = p;
        report.to = p;
        report.detail = 2;
        return Ok(report);
    }
    let flat = |v: Vec3| [v[0], v[1], 0.0];
    let (a2, b2, q2, v2) = (flat(a), flat(b), flat(q), flat(v));
    let mut side = normalize(sub(v2, q2));
    let side_normal = [-side[1], side[0], 0.0];
    let (b_across, b_along) = (dot(b, side_normal), dot(b, side));
    let (a_across, a_along) = (dot(a, side_normal), dot(a, side));
    let offset = r((w(b_along) - w(a_along)) / (w(b_across) - w(a_across)) * w(radius));
    let back_off = r(w(sqrt_f(r(w(offset) * w(offset) + w(radius) * w(radius)))) + w(STOP_SLACK));
    let d1 = sub(q2, v2);
    let d2 = sub(b2, a2);
    let (d1w, d2w) = (d1.map(w), d2.map(w));
    let parallel = [
        r(d1w[2] * d2w[1] - d1w[1] * d2w[2]),
        r(d1w[0] * d2w[2] - d1w[2] * d2w[0]),
        r(d1w[1] * d2w[0] - d1w[0] * d2w[1]),
    ] == [0.0; 3];
    if parallel {
        report.stop = a;
        report.normal = face_normal;
        report.from = a;
        report.to = a;
        report.detail = 2;
        return Ok(report);
    }
    let p = nearest_on_first_line(a2, d2, v2, d1);
    let mut stop = add(p, scale(normalize(sub(a, b)), back_off));
    stop[2] = a[2];
    let to_end = sub(b, a);
    let end_squared = dot(to_end, to_end);
    let to_stop = sub(stop, a);
    let stop_squared = dot(to_stop, to_stop);
    if end_squared < stop_squared {
        side = side.map(|c| -c);
        let side_normal = [-side[1], side[0], 0.0];
        let (b_across, b_along) = (dot(b, side_normal), dot(b, side));
        let (a_across, a_along) = (dot(a, side_normal), dot(a, side));
        let offset = r((w(b_along) - w(a_along)) / (w(b_across) - w(a_across)) * w(radius) + w(STOP_SLACK));
        let back_off = sqrt_f(r(w(offset) * w(offset) + w(radius) * w(radius)));
        stop = add(p, scale(normalize(sub(a, b)), back_off));
    }
    // The height, from the squared distances (the first stop's), away from the end's height.
    stop[2] = r((w(a[2]) - w(b[2])) * w(stop_squared) / w(end_squared) + w(a[2]));
    report.stop = stop;
    report.from = v;
    report.to = q;
    if q[0] == v[0] && q[1] == v[1] {
        report.normal = face_normal;
        report.detail = 2;
    } else {
        report.normal = side_normal;
        report.detail = 1;
    }
    Ok(report)
}

/// CSWCollisionMesh::NoNonWalkPolys on a room walkmesh: whether a creature of
/// `radius` can move from `start` to `end` without touching a non-walkable face (any face
/// after the walkable ones) of a walk-check material that reaches into heights `min_z` to
/// `max_z`.
///
/// A face is in the way if, after a rough bounding-box and height filter, one of its corners
/// is inside the swept area at a height within the range, one of its sides crosses the
/// area's outline (any height), or it covers `start` seen from above. Segments of no length
/// (seen from above) are clear.
///
/// With a `report` (CWalkHitInfo) it looks on past the first obstacle for the one nearest the
/// start and describes it: where to stop, the normal to slide along, the side or corner met
/// (`WalkHitInfo`). A face covering the start is reported at once (kind 2, detail 3).
///
/// An object's walkmesh (a door's or placeable's) works in its own coordinates: the ends and
/// the heights go in through its placement, and the report's
/// points come back out through LocalToWorld and its slide normal through; the
/// face normal is reported as the mesh has it.
pub fn no_non_walk_polys_report(
    mesh: &RoomMesh,
    start: Vec3,
    end: Vec3,
    min_z: f32,
    max_z: f32,
    radius: f32,
    report: Option<&mut WalkHitInfo>,
) -> Checked<bool> {
    let place = mesh.mesh.placement;
    let local = !mesh.mesh.world_space;
    let (a, b, min_z, max_z) = if local {
        (place.to_local(start), place.to_local(end), place.height_to_local(min_z), place.height_to_local(max_z))
    } else {
        (start, end, min_z, max_z)
    };
    if a[0] == b[0] && a[1] == b[1] {
        return Ok(true);
    }
    let sweep = Sweep::new(a, b, radius);
    let mut tri = [[0.0f32; 3]; 3];
    match faces_in_the_way(mesh, &sweep, min_z, max_z, report.is_some(), &mut tri)? {
        Sweep2::Clear => Ok(true),
        Sweep2::Blocked => Ok(false),
        Sweep2::Covers => {
            if let Some(report) = report {
                report.kind = 2;
                report.detail = 3;
            }
            Ok(false)
        }
        Sweep2::Nearest(nearest) => {
            let mut filled = report_for(mesh, &sweep, nearest, &mut tri)?;
            if local {
                filled.stop = place.to_world(filled.stop);
                filled.normal = place.rotate(filled.normal);
                filled.face_normal = place.rotate(filled.face_normal);
                filled.from = place.to_world(filled.from);
                filled.to = place.to_world(filled.to);
            }
            if let Some(report) = report {
                let object = report.object;
                *report = WalkHitInfo { object, ..filled };
            }
            Ok(false)
        }
    }
}

/// NoNonWalkPolys without a hit report.
pub fn no_non_walk_polys(mesh: &RoomMesh, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32) -> Checked<bool> {
    no_non_walk_polys_report(mesh, start, end, min_z, max_z, radius, None)
}

#[cfg(test)]
mod tests {
    use super::no_non_walk_polys;
    use crate::test_mesh::two_rooms;

    #[test]
    fn non_walkable_faces_in_the_way() {
        let area = two_rooms();
        let (flat, ramp) = (area.room_mesh(0).unwrap(), area.room_mesh(1).unwrap());
        let clear = |mesh, a, b, lo, hi, radius| no_non_walk_polys(mesh, a, b, lo, hi, radius).unwrap();
        // The wall's foot crosses the path.
        assert!(!clear(&ramp, [5.0, 3.0, 0.5], [7.5, 3.0, 1.75], 0.4, 3.85, 0.3));
        // Beside the wall, or below or above its heights: clear.
        assert!(clear(&ramp, [5.0, 1.0, 0.5], [7.5, 1.0, 1.75], 0.4, 3.85, 0.3));
        assert!(clear(&ramp, [5.0, 3.0, 0.5], [7.5, 3.0, 1.75], 5.0, 6.0, 0.3));
        // Ending 0.2 short of the hole: clear for a thin creature, not for a wide one (the
        // hole's corner at (2, 2) is within 0.6 of the end).
        assert!(clear(&flat, [0.5, 2.5, 0.0], [1.8, 2.5, 0.0], -0.1, 2.1, 0.1));
        assert!(!clear(&flat, [0.5, 2.5, 0.0], [1.8, 2.5, 0.0], -0.1, 2.1, 0.6));
        // Standing on it.
        assert!(!clear(&flat, [2.5, 2.4, 0.0], [2.5, 2.6, 0.0], -0.1, 2.1, 0.01));
    }

    /// Round 5 door-collision regression test:
    /// 1. A rotated vertical door quad (`dx = dy = 0` vertical edges, like Peragus `dor_per01` and
    ///    Harbinger `dor_har01` `.dwk` files) must report a clean world-space horizontal slide
    ///    normal and rotated `face_normal`, NEVER skewed by `normalize([0,0,0]) == [1,0,0]`.
    /// 2. A zero-area vertical open door leaf must NEVER return false `Sweep2::Covers` (`kind=2, detail=3`).
    #[test]
    fn vertical_door_leaf_does_not_skew_slide_normal_or_trigger_false_covers() {
        use super::{WalkHitInfo, no_non_walk_polys_report};
        use crate::test_mesh::{NONWALK, room};
        use crate::{MaterialMasks, MeshRef, Placement, RoomMesh};

        // Vertical quad in local space spanning X in [-1, 1], Y = 0, Z in [0, 2.5].
        // Both triangles have strictly vertical edges (dx=dy=0) and zero 2D XY area.
        let mut bwm = room(
            &[
                ([[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 2.5]], NONWALK),
                ([[-1.0, 0.0, 0.0], [1.0, 0.0, 2.5], [-1.0, 0.0, 2.5]], NONWALK),
            ],
            |_, _| -1,
        );
        bwm.mesh_type = 0; // local-space object walkmesh (like .dwk / .pwk)

        // Rotate door 90 degrees around +Z (`[qw, x, y, z]`) so the quad lies along X = 0
        // (Y in [-1, 1]), facing +X.
        let half = std::f32::consts::FRAC_PI_4;
        let rot90 = [half.cos(), 0.0, 0.0, half.sin()];
        let masks = MaterialMasks { walkable: 0, walk_check: u32::MAX, line_of_sight: 0, all: u32::MAX };
        let mesh = RoomMesh::new(
            MeshRef::from(&bwm).placed(Placement { position: [0.0, 0.0, 0.0], offset: [0.0, 0.0, 0.0], orientation: rot90 }),
            masks,
        );

        // 1. Walking into the vertical corner at (0, 1, *) from (-1, 1.1, 0) -> (0.5, 0.9, 0):
        //    must produce kind=1 (slideable hit) with world-space face_normal ≈ [1, 0, 0] and
        //    slide normal aligned with ±X (NOT skewed diagonally by bogus [1, 0, 0] in local space!).
        let mut hit = WalkHitInfo::new();
        let clear = no_non_walk_polys_report(&mesh, [1.0, 1.15, 0.0], [-0.5, 0.95, 0.0], -0.1, 2.0, 0.4, Some(&mut hit)).unwrap();
        assert!(!clear, "vertical door edge should block intersecting walk");
        assert_eq!(hit.kind, 1, "must report slideable kind=1 (not kind=2 Covers), got {hit:?}");
        assert!(
            hit.face_normal[0].abs() > 0.95 && hit.face_normal[1].abs() < 0.05,
            "rotated local door face_normal must be transformed to world space (±X), got {:?}",
            hit.face_normal
        );
        assert!(
            hit.normal[0].abs() > 0.95 && hit.normal[1].abs() < 0.05,
            "vertical door edge slide normal must not be skewed by degenerate [0,0,0] cross_up, got {:?}",
            hit.normal
        );

        // 2. Starting right next to the zero-area vertical leaf and stepping parallel along it
        //    must NEVER falsely trigger kind=2, detail=3 (`Sweep2::Covers`).
        let mut parallel_hit = WalkHitInfo::new();
        let _ = no_non_walk_polys_report(&mesh, [0.05, 0.0, 0.0], [0.05, 0.5, 0.0], -0.1, 2.0, 0.4, Some(&mut parallel_hit)).unwrap();
        assert_ne!(
            (parallel_hit.kind, parallel_hit.detail),
            (2, 3),
            "zero-area vertical open door leaf must NEVER report false Covers (kind=2, detail=3): {parallel_hit:?}"
        );
    }
}
