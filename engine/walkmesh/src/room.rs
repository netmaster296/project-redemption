//! One room's walkmesh and the engine's queries on it (CSWRoomSurfaceMesh, CSWCollisionMesh).
//!
//! Room walkmeshes are in area coordinates as stored, so points are used as given: the
//! engine's world-to-local step is a plain copy for them.

use tsl_formats::bwm::Vec3;

use crate::MaterialMasks;
use crate::geometry::{
    add, box_intersect, dot, normalize, plane_height, polyhit, r, scale, segments_cross, sub, w,
};
use crate::mesh::{Bad, Checked, MeshRef};

/// How far the engine reaches above and below a point when looking for the face under it.
const VERTICAL_REACH: f32 = 1000.0;
/// The engine's height when no face is found (CSWRoomSurfaceMesh::ComputeHeight).
pub const NO_FACE_HEIGHT: f32 = -9.0;
/// The nudge used to retry a vertical test that found nothing, in case it slipped between
/// faces along an edge.
const NUDGE: f32 = 0.001;
/// gives up after walking this many faces.
const MAX_FACES_WALKED: u32 = 0x200;

/// The hit report the engine's segment traces fill in (0x20 bytes; callers set it up with
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitReport {
    /// +0: the materials considered, as a bit mask (the trace sets it).
    pub mask: u32,
    /// +4: AABB split axes on which to visit the first child first (callers pass 0).
    pub direction: u32,
    /// +8: 1 once something was hit.
    pub found: u32,
    /// : the face hit, or -1.
    pub face: i32,
    /// : where.
    pub point: Vec3,
    /// : the face's material bit.
    pub bit: u32,
}

impl HitReport {
    pub fn new() -> HitReport {
        HitReport { mask: u32::MAX, direction: 0, found: 0, face: -1, point: [0.0; 3], bit: 0 }
    }

    pub fn from_words(w: [u32; 8]) -> HitReport {
        HitReport {
            mask: w[0],
            direction: w[1],
            found: w[2],
            face: w[3] as i32,
            point: [f32::from_bits(w[4]), f32::from_bits(w[5]), f32::from_bits(w[6])],
            bit: w[7],
        }
    }

    pub fn to_words(self) -> [u32; 8] {
        let [x, y, z] = self.point.map(f32::to_bits);
        [self.mask, self.direction, self.found, self.face as u32, x, y, z, self.bit]
    }
}

impl Default for HitReport {
    fn default() -> HitReport {
        HitReport::new()
    }
}

/// Where a segment first meets the walkmesh, coming from its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentHit {
    pub face: usize,
    pub point: Vec3,
}

/// CSWRoomSurfaceMesh::ComputeClippedLineSegment's answer: the part of a segment inside the
/// room's perimeter, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClippedSegment {
    /// The engine's return value: whether the segment starts inside the perimeter (or, when
    /// it starts outside, whether it enters within its length).
    pub inside: bool,
    pub start: Vec3,
    pub end: Vec3,
    /// The perimeter edge (index into the edge table) written to the edge out-parameter: that
    /// of the crossing nearest the start along the segment's line, extended forwards. None
    /// when the line crosses nothing (the engine leaves the out-parameter alone).
    pub exit_edge: Option<usize>,
}

/// answer and what it leaves in its out-parameters: the room's part of a
/// walk, with the heights it passes through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walk {
    /// The return value: 1 when the room places the walk on its walkable faces.
    pub placed: bool,
    /// The clipped segment, its ends dropped onto the walkmesh where faces were found.
    pub start: Vec3,
    pub end: Vec3,
    /// The lowest and highest walkmesh heights along the walk, starting from the values
    /// passed in.
    pub min_z: f32,
    pub max_z: f32,
    pub exit_edge: Option<usize>,
}

/// Stack-only top-2 perimeter crossings accumulator (zero heap allocations per `walk_segment`).
#[derive(Clone, Copy, Debug, Default)]
struct PerimeterCrossings {
    count: usize,
    first: Option<(Vec3, f32, usize)>,
    second: Option<(Vec3, f32, usize)>,
}

impl PerimeterCrossings {
    #[inline]
    fn insert(&mut self, point: Vec3, along_dist: f32, edge: usize) {
        self.count += 1;
        match self.first {
            None => self.first = Some((point, along_dist, edge)),
            Some((_, d0, _)) if along_dist < d0 => {
                self.second = self.first;
                self.first = Some((point, along_dist, edge));
            }
            Some(_) => match self.second {
                None => self.second = Some((point, along_dist, edge)),
                Some((_, d1, _)) if along_dist < d1 => {
                    self.second = Some((point, along_dist, edge));
                }
                Some(_) => {}
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RoomMesh<'a> {
    pub mesh: MeshRef<'a>,
    masks: MaterialMasks,
}

impl<'a> RoomMesh<'a> {
    pub fn new(mesh: impl Into<MeshRef<'a>>, masks: MaterialMasks) -> RoomMesh<'a> {
        RoomMesh { mesh: mesh.into(), masks }
    }

    pub fn masks(&self) -> MaterialMasks {
        self.masks
    }

    /// : walks the AABB tree from `node`, testing the segment against each leaf
    /// face whose material is in `hit.mask` (polyhit); each hit shortens the segment (`end`)
    /// and records the face. Returns the number of hits.
    fn trace_node(&self, node: i32, start: Vec3, end: &mut Vec3, hit: &mut HitReport, depth: usize) -> Checked<u32> {
        // The engine has no limit; a cycle would overflow its stack.
        if depth > self.mesh.aabbs.len() {
            return Err(Bad);
        }
        let n = self.mesh.node(node)?;
        if !box_intersect(start, *end, n.min, n.max) {
            return Ok(0);
        }
        if n.face == -1 {
            let order = if hit.direction & n.split_axis == 0 { [1, 0] } else { [0, 1] };
            let first = self.trace_node(n.children[order[0]], start, end, hit, depth + 1)?;
            let second = self.trace_node(n.children[order[1]], start, end, hit, depth + 1)?;
            return Ok(first.wrapping_add(second));
        }
        let face = usize::try_from(n.face).map_err(|_| Bad)?;
        let bit = material_bit(self.mesh.material(face)?);
        if hit.mask & bit == 0 {
            return Ok(0);
        }
        let triangle = self.mesh.triangle(face)?;
        match polyhit(&triangle, start, *end) {
            Some(h) => {
                *end = h.point;
                hit.face = face as i32;
                hit.bit = bit;
                Ok(1)
            }
            None => Ok(0),
        }
    }

    /// / ab0 / be0: the hit nearest `start` among faces whose material is in
    /// `mask`, filled into `hit` as the engine does; with `retry`, when nothing was found
    /// (the report's face is still -1), tried once more moved 0.001 along (1, 1, 0). Returns
    /// the engine's return value (the report's `found`).
    fn trace(&self, mask: u32, retry: bool, start: Vec3, end: Vec3, hit: &mut HitReport) -> Checked<u32> {
        if self.mesh.aabbs.is_empty() {
            return Ok(0);
        }
        hit.mask = mask;
        let (mut start, mut end) = (start, end);
        let mut count = self.trace_node(self.mesh.aabb_root as i32, start, &mut end, hit, 0)?;
        if retry && hit.face == -1 {
            let step = scale(normalize([1.0, 1.0, 0.0]), NUDGE);
            start = add(start, step);
            end = add(end, step);
            count = self.trace_node(self.mesh.aabb_root as i32, start, &mut end, hit, 0)?;
        }
        if count > 0 {
            hit.found = 1;
            hit.point = end;
        }
        Ok(hit.found)
    }

    /// : faces that block line of sight; no retry.
    pub fn trace_line_of_sight(&self, start: Vec3, end: Vec3, hit: &mut HitReport) -> Checked<u32> {
        self.trace(self.masks.line_of_sight, false, start, end, hit)
    }

    /// : walk-check faces, retried once nudged.
    pub fn trace_walk_check(&self, start: Vec3, end: Vec3, hit: &mut HitReport) -> Checked<u32> {
        self.trace(self.masks.walk_check, true, start, end, hit)
    }

    /// : faces of any material, retried once nudged. (The engine also times it
    /// into a global nothing reads.)
    pub fn trace_any(&self, start: Vec3, end: Vec3, hit: &mut HitReport) -> Checked<u32> {
        self.trace(self.masks.all, true, start, end, hit)
    }

    fn hit_of(report: HitReport, found: u32) -> Option<SegmentHit> {
        (found != 0).then_some(SegmentHit { face: report.face as usize, point: report.point })
    }

    /// The first walk-check face along the segment.
    pub fn walk_check_hit(&self, start: Vec3, end: Vec3) -> Checked<Option<SegmentHit>> {
        let mut report = HitReport::new();
        let found = self.trace_walk_check(start, end, &mut report)?;
        Ok(Self::hit_of(report, found))
    }

    /// The first face of any material along the segment.
    pub fn any_hit(&self, start: Vec3, end: Vec3) -> Checked<Option<SegmentHit>> {
        let mut report = HitReport::new();
        let found = self.trace_any(start, end, &mut report)?;
        Ok(Self::hit_of(report, found))
    }

    /// The first face along the segment that blocks line of sight ( with a
    /// fresh report).
    pub fn line_of_sight_hit(&self, start: Vec3, end: Vec3) -> Checked<Option<SegmentHit>> {
        let mut report = HitReport::new();
        let found = self.trace_line_of_sight(start, end, &mut report)?;
        Ok(Self::hit_of(report, found))
    }

    /// : the face under (x, y), testing a vertical segment from z = 1000 down to
    /// z = -1000 (absolute heights; `point`'s own z is ignored) against walk-check faces, or
    /// all faces. The topmost such face wins. If none is found, retries once moved 0.001
    /// along `nudge` (callers pass their direction of travel). -1 for none.
    pub fn face_at(&self, point: Vec3, walk_check_only: bool, nudge: Vec3) -> Checked<i32> {
        if !self.mesh.world_space {
            return Err(Bad);
        }
        let mut top = [point[0], point[1], VERTICAL_REACH];
        let mut bottom = [point[0], point[1], -VERTICAL_REACH];
        let mut report = HitReport::new();
        let test = |top, bottom, report: &mut HitReport| {
            if walk_check_only { self.trace_walk_check(top, bottom, report) } else { self.trace_any(top, bottom, report) }
        };
        test(top, bottom, &mut report)?;
        if report.face == -1 {
            let step = scale(normalize(nudge), NUDGE);
            top = add(top, step);
            bottom = add(bottom, step);
            test(top, bottom, &mut report)?;
        }
        Ok(report.face)
    }

    /// CSWRoomSurfaceMesh::ComputeHeight: the height of `face`'s plane at (x, y)
    /// from the normal and distance stored in the file; 0 for a vertical face.
    pub fn height_on_face(&self, face: usize, x: f32, y: f32) -> Checked<f32> {
        Ok(plane_height(self.mesh.normal(face)?, self.mesh.distance(face)?, x, y))
    }

    /// CSWRoomSurfaceMesh::ComputeHeight: the height of the face `face_at` finds
    /// under (x, y), nudging along (1, 1, 0); -9 if there is none.
    pub fn compute_height(&self, point: Vec3, walk_check_only: bool) -> Checked<f32> {
        match self.face_at(point, walk_check_only, [1.0, 1.0, 0.0])? {
            -1 => Ok(NO_FACE_HEIGHT),
            face => self.height_on_face(usize::try_from(face).map_err(|_| Bad)?, point[0], point[1]),
        }
    }

    /// The material of the topmost face under (x, y) (z from 1000 to -1000), or 0.
    fn material_at(&self, point: Vec3, walk_check_only: bool) -> Checked<u32> {
        if !self.mesh.world_space {
            return Err(Bad);
        }
        let top = [point[0], point[1], VERTICAL_REACH];
        let bottom = [point[0], point[1], -VERTICAL_REACH];
        let mut report = HitReport::new();
        if walk_check_only {
            self.trace_walk_check(top, bottom, &mut report)?;
        } else {
            self.trace_any(top, bottom, &mut report)?;
        }
        match report.face {
            -1 => Ok(0),
            face => self.mesh.material(usize::try_from(face).map_err(|_| Bad)?),
        }
    }

    /// CSWRoomSurfaceMesh::GetSurfaceMaterialWalkCheckOnly: the material of the
    /// topmost walk-check face under (x, y), or 0 if there is none.
    pub fn walk_check_material(&self, point: Vec3) -> Checked<u32> {
        self.material_at(point, true)
    }

    /// : the material of the topmost face of any material under (x, y), or 0.
    pub fn any_material(&self, point: Vec3) -> Checked<u32> {
        self.material_at(point, false)
    }

    /// CSWSRoom::GetAdjacentRoom: the room beyond a perimeter edge
    /// as an index into the area's layout, or -1.
    pub fn adjacent_room(&self, edge: usize) -> Checked<i32> {
        Ok(self.mesh.edges.get(edge).ok_or(Bad)?.transition)
    }

    /// : where the line from `start` towards `end` (seen from above, extended
    /// past `end`) crosses the room's perimeter at or ahead of `start`, keeping the total count
    /// and the two nearest crossings (equal ones in the order found), each with its edge. An odd
    /// count means `start` is inside. A vertex lying exactly on the line is counted per the
    /// engine's rules: once where the perimeter passes through the line, twice where it only
    /// touches it, with special cases for perimeter edges along the line.
    fn perimeter_crossings(&self, start: Vec3, end: Vec3) -> Checked<PerimeterCrossings> {
        let mesh = &self.mesh;
        let along = normalize([r(w(end[0]) - w(start[0])), r(w(end[1]) - w(start[1])), 0.0]);
        let across = [-along[1], along[0], 0.0];
        let start_along = dot(start, along);
        let start_across = dot(start, across);
        let mut crossings = PerimeterCrossings::default();
        // The across-coordinate of the last on-line vertex's neighbourhood (local_4).
        let mut last_across = start_across;
        let mut loop_start = 0usize;
        for &loop_end in mesh.perimeters {
            let loop_end = loop_end as usize;
            if loop_start < loop_end {
                let mut previous_vertex = mesh.edge_start(loop_end - 1)?;
                let mut vertex = mesh.edge_start(loop_start)?;
                let mut vertex_across = dot(vertex, across);
                for e in loop_start..loop_end {
                    let next = if e + 1 == loop_end { loop_start } else { e + 1 };
                    let next_vertex = mesh.edge_start(next)?;
                    let next_across = dot(next_vertex, across);
                    if (vertex_across < start_across && next_across > start_across)
                        || (start_across > next_across && vertex_across > start_across)
                    {
                        let t = r((w(start_across) - w(next_across)) / (w(vertex_across) - w(next_across)));
                        let point = add(scale(vertex, t), scale(next_vertex, r(1.0 - w(t))));
                        let point_along = dot(point, along);
                        if point_along >= start_along {
                            crossings.insert(point, point_along, e);
                        }
                    }
                    if start_across == vertex_across {
                        let vertex_along = dot(vertex, along);
                        if start_along <= vertex_along {
                            let previous_across = dot(previous_vertex, across);
                            let flat = vertex_across == previous_across && next_across == vertex_across;
                            if !flat {
                                let passes = if start_across == last_across {
                                    if start_across != previous_across {
                                        last_across = previous_across;
                                    }
                                    true
                                } else {
                                    let crosses = (start_across > last_across && start_across > next_across)
                                        || (start_across < last_across && start_across < next_across);
                                    last_across = start_across;
                                    crosses
                                };
                                if passes {
                                    crossings.insert(vertex, vertex_along, e);
                                    let touches = (start_across > previous_across && start_across > next_across)
                                        || (start_across < previous_across && start_across < next_across);
                                    if start_along != vertex_along && touches {
                                        crossings.insert(vertex, vertex_along, e);
                                    }
                                }
                            }
                        }
                    }
                    previous_vertex = vertex;
                    vertex = next_vertex;
                    vertex_across = next_across;
                }
            }
            loop_start = loop_end;
        }
        Ok(crossings)
    }

    /// CSWRoomSurfaceMesh::ComputeClippedLineSegment: the part of the segment
    /// inside the room's perimeter, seen from above.
    ///
    /// Starting inside, the segment is cut where it first leaves (or kept whole if it ends
    /// inside). Starting outside, it runs from where it first enters to where it next leaves
    /// and `inside` is false unless it enters within its length. A segment of no length is
    /// tested as a point by casting towards +y.
    pub fn clip_segment(&self, start: Vec3, end: Vec3) -> Checked<ClippedSegment> {
        let flat_start = [start[0], start[1], 0.0];
        let mut flat_end = [end[0], end[1], 0.0];
        let whole = |inside: bool, exit_edge| ClippedSegment { inside, start, end, exit_edge };
        if flat_start == flat_end {
            flat_end[1] = r(w(flat_end[1]) + 1.0);
            let crossings = self.perimeter_crossings(flat_start, flat_end)?;
            return Ok(whole(crossings.count % 2 == 1, crossings.first.map(|c| c.2)));
        }
        let crossings = self.perimeter_crossings(flat_start, flat_end)?;
        let span = sub(flat_end, flat_start);
        let length_squared = dot(span, span);
        let Some((first, _, exit_edge)) = crossings.first else { return Ok(whole(false, None)) };
        let exit_edge = Some(exit_edge);
        // Within the segment's length: the engine's test, which an unordered distance passes.
        let within = |point: Vec3| {
            let offset = sub([point[0], point[1], 0.0], flat_start);
            !(length_squared < dot(offset, offset))
        };
        if crossings.count % 2 == 1 {
            let end = if within(first) { first } else { end };
            return Ok(ClippedSegment { inside: true, start, end, exit_edge });
        }
        if !within(first) {
            return Ok(whole(false, exit_edge));
        }
        let (second, _, second_edge) = crossings.second.ok_or(Bad)?;
        let end = if within(second) { second } else { end };
        Ok(ClippedSegment { inside: true, start: first, end, exit_edge: Some(second_edge) })
    }

    /// : the walkable faces beyond each side of a face (the adjacency entry / 3
    /// truncating as C does), all -1 for a face past the walkable ones.
    fn neighbours(&self, face: usize) -> Checked<[i32; 3]> {
        if face >= self.mesh.walkable_faces() {
            return Ok([-1; 3]);
        }
        let sides = self.mesh.adjacency.get(face).ok_or(Bad)?;
        Ok(sides.map(|s| if s == -1 { -1 } else { s / 3 }))
    }

    /// (the room step of CSWSArea::TestDirectLine): clips the segment to the
    /// room, then walks the walkable faces from the face under `start` towards `end`
    /// crossing into neighbouring faces, to find the walkmesh heights along the way. Ends at
    /// the face holding `end`, or where the walk leaves the walkable faces. `min_z` and
    /// `max_z` are the caller's (TestDirectLine passes 0): the first face sets both.
    ///
    /// Not placed where the engine returns 0: the clip says the segment is outside, there is
    /// no walk-check face under `start`, `end` lies behind every side of a face, a crossing
    /// cannot be found (as on sliver faces, nearly a line seen from above), or the walk passes
    /// 512 faces. The out-parameters are as the engine leaves them in every case.
    pub fn walk_segment(&self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<Walk> {
        let clip = self.clip_segment(start, end)?;
        let mut walk = Walk { placed: false, start: clip.start, end: clip.end, min_z, max_z, exit_edge: clip.exit_edge };
        if !clip.inside {
            return Ok(walk);
        }
        // The engine's tests on the heights seen.
        let range = |walk: &mut Walk, z: f32| {
            if walk.max_z <= z {
                walk.max_z = z;
            } else if walk.min_z >= z {
                walk.min_z = z;
            }
        };
        let mut position = clip.start;
        let mut face = self.face_at(position, true, sub(end, start))?;
        if face == -1 {
            return Ok(walk);
        }
        if clip.start[0] == clip.end[0] && clip.start[1] == clip.end[1] && (face as usize) >= self.mesh.walkable_faces() {
            return Ok(walk);
        }
        let vertical = |point: Vec3| ([point[0], point[1], VERTICAL_REACH], [point[0], point[1], -VERTICAL_REACH]);
        if face >= 0 {
            let triangle = self.mesh.triangle(face as usize)?;
            let (top, bottom) = vertical(position);
            if let Some(hit) = polyhit(&triangle, top, bottom) {
                position[2] = hit.point[2];
                walk.start[2] = hit.point[2];
            }
        }
        let mut walked = 0;
        loop {
            if face < 0 || walked >= MAX_FACES_WALKED {
                if walked >= MAX_FACES_WALKED || face != -1 {
                    return Ok(walk);
                }
                // Off the walkable faces: the room's part of the walk ends here.
                range(&mut walk, position[2]);
                walk.placed = true;
                return Ok(walk);
            }
            walked += 1;
            let current = face as usize;
            let tri = self.mesh.triangle(current)?;
            let neighbours = self.neighbours(current)?;
            if walked == 1 {
                walk.max_z = position[2];
                walk.min_z = position[2];
            } else {
                range(&mut walk, position[2]);
            }
            let mut inside = [false; 3];
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                let side = r((w(b[0]) - w(a[0])) * (w(end[1]) - w(a[1])) + (w(a[1]) - w(b[1])) * (w(end[0]) - w(a[0])));
                inside[k] = side >= 0.0;
            }
            match inside.iter().filter(|&&i| i).count() {
                0 => return Ok(walk),
                3 => {
                    let mut end_z = end[2];
                    let (top, bottom) = vertical(end);
                    if let Some(hit) = polyhit(&tri, top, bottom) {
                        end_z = hit.point[2];
                        walk.end[2] = hit.point[2];
                    }
                    range(&mut walk, end_z);
                    walk.placed = true;
                    return Ok(walk);
                }
                // One side faces away from `end`: the walk must leave through it.
                2 => {
                    for k in (0..3).rev().filter(|&k| !inside[k]) {
                        let (crosses, [x, y], z) = segments_cross(position, end, tri[k], tri[(k + 1) % 3]);
                        if !crosses {
                            return Ok(walk);
                        }
                        face = neighbours[k];
                        position = [x, y, z.unwrap_or_default()];
                    }
                }
                // Two sides face away: leave through whichever the segment crosses, trying
                // the later side first.
                _ => {
                    let mut found = false;
                    for k in (0..3).rev() {
                        if found || inside[k] {
                            continue;
                        }
                        let (crosses, [x, y], z) = segments_cross(position, end, tri[k], tri[(k + 1) % 3]);
                        if crosses {
                            found = true;
                            face = neighbours[k];
                            position = [x, y, z.unwrap_or_default()];
                        }
                    }
                    if !found {
                        return Ok(walk);
                    }
                }
            }
        }
    }
}

/// The engine's `1 << material` (the shift count taken mod 32, as x86 does).
pub(crate) fn material_bit(material: u32) -> u32 {
    1 << (material & 31)
}

#[cfg(test)]
mod tests {
    use crate::geometry::tests::close;
    use crate::test_mesh::{NONWALK, STONE, two_rooms};

    #[test]
    fn heights_and_materials() {
        let area = two_rooms();
        let (flat, ramp) = (area.room_mesh(0).unwrap(), area.room_mesh(1).unwrap());
        assert_eq!(flat.compute_height([0.5, 0.5, 0.0], false), Ok(0.0));
        assert!((ramp.compute_height([6.0, 1.0, 0.0], true).unwrap() - 1.0).abs() < 1e-6);
        assert_eq!(ramp.compute_height([20.0, 1.0, 0.0], true), Ok(super::NO_FACE_HEIGHT));
        assert_eq!(flat.walk_check_material([2.5, 2.5, 0.0]), Ok(NONWALK));
        assert_eq!(flat.walk_check_material([0.5, 0.5, 0.0]), Ok(STONE));
        assert_eq!(flat.walk_check_material([9.0, 9.0, 0.0]), Ok(0));
        // A vertical segment never hits the vertical wall.
        let face = ramp.face_at([7.0, 3.0, 0.0], false, [1.0, 1.0, 0.0]).unwrap();
        assert_eq!(ramp.mesh.material(face as usize), Ok(STONE));
    }

    #[test]
    fn walls_block_sight_from_their_front_only() {
        let area = two_rooms();
        let ramp = area.room_mesh(1).unwrap();
        let hit = ramp.line_of_sight_hit([5.0, 3.0, 2.5], [7.5, 3.0, 2.5]).unwrap().unwrap();
        assert!(close(hit.point, [7.0, 3.0, 2.5]), "{hit:?}");
        assert_eq!(ramp.line_of_sight_hit([7.5, 3.0, 2.5], [5.0, 3.0, 2.5]), Ok(None));
    }

    #[test]
    fn clipping_to_the_perimeter() {
        let area = two_rooms();
        let flat = area.room_mesh(0).unwrap();
        // Leaving across x = 4, whose edge leads to room 1.
        let clip = flat.clip_segment([1.0, 1.5, 0.0], [6.0, 1.5, 0.0]).unwrap();
        assert!(clip.inside);
        assert!(close(clip.end, [4.0, 1.5, 0.0]), "{clip:?}");
        assert_eq!(flat.adjacent_room(clip.exit_edge.unwrap()), Ok(1));
        // Wholly inside: kept whole.
        let clip = flat.clip_segment([1.0, 1.5, 0.0], [3.5, 1.5, 0.0]).unwrap();
        assert!(clip.inside && clip.end == [3.5, 1.5, 0.0]);
        // Starting outside and entering: from where it enters to where it leaves, and exit_edge is the far edge.
        let clip = flat.clip_segment([-1.0, 1.5, 0.0], [9.0, 1.5, 0.0]).unwrap();
        assert!(clip.inside && close(clip.start, [0.0, 1.5, 0.0]) && close(clip.end, [4.0, 1.5, 0.0]), "{clip:?}");
        assert_eq!(flat.adjacent_room(clip.exit_edge.unwrap()), Ok(1));
        // Entering on the shared x = 4 border from Room 0 across Room 1 towards x = 10:
        // exit_edge must be the far edge (adjacent_room == -1), not the x = 4 entry edge back to Room 0.
        let ramp = area.room_mesh(1).unwrap();
        let clip = ramp.clip_segment([4.0, 0.5, 0.0], [10.0, 0.5, 0.0]).unwrap();
        assert!(clip.inside && close(clip.end, [8.0, 0.5, 2.0]), "{clip:?}");
        assert_eq!(ramp.adjacent_room(clip.exit_edge.unwrap()), Ok(-1));
        // Starting outside and stopping short.
        assert!(!flat.clip_segment([-2.0, 1.5, 0.0], [-1.0, 1.5, 0.0]).unwrap().inside);
        // Into the non-walkable square: its border is a perimeter loop too.
        let clip = flat.clip_segment([0.5, 2.5, 0.0], [3.5, 2.5, 0.0]).unwrap();
        assert!(close(clip.end, [2.0, 2.5, 0.0]) && flat.adjacent_room(clip.exit_edge.unwrap()) == Ok(-1), "{clip:?}");
        // A point: inside or not.
        assert!(flat.clip_segment([1.0, 1.0, 0.0], [1.0, 1.0, 0.0]).unwrap().inside);
        assert!(!flat.clip_segment([2.5, 2.5, 0.0], [2.5, 2.5, 0.0]).unwrap().inside);
    }

    #[test]
    fn rays_through_perimeter_corners() {
        let area = two_rooms();
        let flat = area.room_mesh(0).unwrap();
        // Out through the corner (4, 4): passing through a vertex counts once.
        let clip = flat.clip_segment([1.0, 1.0, 0.0], [6.0, 6.0, 0.0]).unwrap();
        assert!(clip.inside && close(clip.end, [4.0, 4.0, 0.0]), "{clip:?}");
        // From outside, grazing the corner (4, 0): touching counts twice, so it never enters.
        assert!(!flat.clip_segment([5.0, 1.0, 0.0], [6.0, 0.0, 0.0]).unwrap().inside);
    }

    #[test]
    fn walking_records_heights() {
        let area = two_rooms();
        let ramp = area.room_mesh(1).unwrap();
        let walk = ramp.walk_segment([4.5, 1.2, 0.0], [7.5, 1.7, 0.0], 0.0, 0.0).unwrap();
        // Heights found by a vertical test from 1000 down to -1000 are only good to about
        // 1e-4: the crossing's parameter is rounded to float.
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(walk.placed && near(walk.min_z, 0.25) && near(walk.max_z, 1.75), "{walk:?}");
        assert!(near(walk.start[2], 0.25) && near(walk.end[2], 1.75), "{walk:?}");
        // Leaving the room: ends on the perimeter, heights up to there.
        let flat = area.room_mesh(0).unwrap();
        let walk = flat.walk_segment([1.0, 1.5, 0.0], [6.0, 1.5, 0.0], 0.0, 0.0).unwrap();
        assert!(walk.placed && close(walk.end, [4.0, 1.5, 0.0]) && walk.max_z == 0.0, "{walk:?}");
        // Not over the room.
        assert!(!flat.walk_segment([-1.0, 1.5, 0.0], [-2.0, 1.5, 0.0], 0.0, 0.0).unwrap().placed);
    }
}
