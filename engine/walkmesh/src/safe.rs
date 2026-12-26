//! Where a creature can stand: CSWSArea::TestSafeLocationPoint, the search for the nearest such
//! place (ComputeSafeLocation, which AddToArea runs on every creature a GIT places), and the
//! creature test they share with TestDirectLine (NoCreaturesOnLine).

use crate::area::{DirectLine, DirectLineObjects, Rooms, compute_height, get_room, position_walkable, test_direct_line};
use crate::collision::WalkHitInfo;
use crate::geometry::{add, circle_crossings, dot, normalize, r, sqrt_f, sub, w};
use crate::mesh::{Bad, Checked};
use crate::Vec3;

/// OBJECT_INVALID.
pub const NO_OBJECT: u32 = 0x7f00_0000;
/// How close (in x and y, the bounds kept in double precision) a room's part of the safe
/// point's test segment must end to its end to have reached it.
const REACHED: f32 = 0.0001;
/// The safe point's test segment: from the point less these to the point plus them.
const SAFE_SPAN: Vec3 = [0.01, 0.01, 0.1];
/// The search's first test of the original point: a box this far either side (z 0).
const NEAR_SPAN: Vec3 = [0.01, 0.01, 0.0];
/// Below the lower of two heights, the slack the search's door and placeable test allows.
const HEIGHT_SLACK: f32 = 0.1;
/// Added to the walker's personal space in the creature test.
const PERSONAL_SLACK: f32 = 0.01;
/// The creature test looks this far past the line's ends in x and y (3 * 2).
const CREATURE_REACH: f64 = 3.0 * 2.0;
/// TestSafeLocationPoint has no limit on the rooms it walks through; a cycle would hang the
/// engine. Beyond this many, decline.
const MAX_ROOMS: usize = 1000;
/// The safe-location search with a step of 0 or less never ends unless it finds a place.
/// Beyond this many candidates (a search over 20 metres in steps of 0.1 tries about 160000),
/// decline.
const MAX_CANDIDATES: usize = 1_000_000;

/// What the queries read of the creature being placed or walking: its CPathfindInformation
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walker {
    /// : the creature's own id, which the creature test passes over.
    pub id: u32,
    /// and : two more creatures the creature test passes over (OBJECT_INVALID
    /// when none). TestDirectLine's creature test also lets a walk through a creature that
    /// already overlaps the first of them.
    pub ignore: [u32; 2],
    /// (appearance.2da PERSPACE): its radius against walls, doors and placeables, and
    /// the safe-location search's step.
    pub radius: f32,
    /// (CREPERSPACE): its radius against other creatures.
    pub personal_space: f32,
    /// (HEIGHT).
    pub height: f32,
    /// : set, the creature test passes over every creature.
    pub skip_creatures: bool,
    /// : the door or placeable the object test leaves out.
    pub object: u32,
}

impl Walker {
    pub fn new(id: u32, radius: f32, personal_space: f32, height: f32) -> Walker {
        Walker { id, ignore: [NO_OBJECT; 2], radius, personal_space, height, skip_creatures: false, object: NO_OBJECT }
    }
}

/// A creature, as the creature test sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Creature {
    /// Its position; the test uses x and y.
    pub position: Vec3,
    /// Its CPathfindInformation's (CREPERSPACE).
    pub personal_space: f32,
    /// Passed over by the test: dead (its GetDead), a party member at 0 hit points
    /// or below, or its byte set.
    pub passed_over: bool,
}

/// The area's objects, as the safe-location queries and the creature test read them.
pub trait AreaObjects {
    /// The length of the area's object list.
    fn count(&self) -> usize;
    /// The id at `index` in the list, which is sorted by x.
    fn id(&self, index: usize) -> u32;
    /// The x of the object with this id, or
    /// None when no object has the id.
    fn x(&self, id: u32) -> Option<f32>;
    /// CServerExoApp::GetCreatureByGameObjectID: the creature with this id, if it is one.
    fn creature(&self, id: u32) -> Option<Creature>;
    /// (the walker's creature, `other`): whether the creature test passes over
    /// `other` for the walker, when its caller asks for that. No caller here does.
    fn passes_over(&self, _walker: u32, _other: u32) -> Checked<bool> {
        Err(Bad)
    }
    /// CSWSArea::NoNonWalkPolysDetailed as TestDirectLine and TestSafeLocationPoint
    /// ask it (no report): no door or placeable but `leave_out` whose walkmesh is in the way
    /// of a creature of `radius` going from `start` to `end` between the heights.
    fn no_doors_or_placeables(&self, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, leave_out: u32) -> Checked<bool>;
    /// as ComputeSafeLocation asks it (leaving none out, no list): the same
    /// question over the same bounding boxes, with its own filter on the objects.
    fn no_doors_or_placeables_near(&self, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32) -> Checked<bool>;
}

/// An area with no objects at all.
pub struct NoAreaObjects;

impl AreaObjects for NoAreaObjects {
    fn count(&self) -> usize {
        0
    }

    fn id(&self, _: usize) -> u32 {
        NO_OBJECT
    }

    fn x(&self, _: u32) -> Option<f32> {
        None
    }

    fn creature(&self, _: u32) -> Option<Creature> {
        None
    }

    fn no_doors_or_placeables(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: u32) -> Checked<bool> {
        Ok(true)
    }

    fn no_doors_or_placeables_near(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> Checked<bool> {
        Ok(true)
    }
}

/// CSWSArea::GetFirstObjectIndiceByX: a binary search of the area's object list
/// (trusting its order) for the first object whose x is at or past `x`. None when every
/// object's is less, or when the search meets an id with no object.
pub fn first_object_by_x(objects: &impl AreaObjects, x: f32) -> Option<usize> {
    let count = objects.count() as i32;
    let (mut low, mut high) = (0i32, count - 1);
    while low < high || low == count - 1 {
        let middle = (low + high) >> 1;
        let at = objects.x(objects.id(middle as usize))?;
        if !(x <= at) {
            low = middle + 1;
        } else if middle == high {
            return Some(middle as usize);
        } else {
            high = middle;
        }
    }
    (low == high).then_some(low as usize)
}

/// The four flags NoCreaturesOnLine's callers set (besides its out-parameter and report).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureTest {
    /// Its fourth argument: a distance that compares unordered lets the walk through.
    pub unordered_passes: bool,
    /// Its fifth: pass over the creatures `AreaObjects::passes_over` names (asked only when the
    /// walker's id is a creature's).
    pub passes_over: bool,
    /// Its seventh: let the walk through a creature that already overlaps the walker's first
    /// ignored creature (`Walker::ignore[0]`).
    pub overlap_passes: bool,
}

impl CreatureTest {
    /// As TestSafeLocationPoint asks it: (1, 0, -, 0).
    pub const SAFE_LOCATION: CreatureTest = CreatureTest { unordered_passes: true, passes_over: false, overlap_passes: false };
    /// As TestDirectLine asks it: (1, 0, -, 1).
    pub const DIRECT_LINE: CreatureTest = CreatureTest { unordered_passes: true, passes_over: false, overlap_passes: true };
}

/// NoCreaturesOnLine's answer: the creature in the way, if any, and what it leaves in its
/// out-parameter (None: untouched).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureLine {
    pub blocker: Option<u32>,
    /// OBJECT_INVALID when the line is clear (but not for a line of no length); the creature
    /// when one is in the way, except along y when the line's start is inside its circle: then
    /// it is the last creature `overlap_passes` let through, if any.
    pub out: Option<u32>,
}

/// CSWSArea::NoCreaturesOnLine without a CWalkHitInfo: the creature, if any, that
/// stands in the way of `walker` going from `start` to `end`, seen from above.
///
/// It looks at the creatures from 6 before the line's lowest x to 6 past its highest in the
/// area's list (not checking y until it has one), passing over the walker itself, its two
/// ignored creatures, and creatures `Creature::passed_over`. A creature is in the way when its
/// circle (both personal spaces, plus 0.01) reaches the line between its ends: for a line
/// along y (x unchanged), by the distance to the nearer end or the x range; otherwise by the
/// perpendicular distance and where the circle meets the line, against the line's x range.
/// Then has the last word, which nearly always says it is: only an unordered
/// distance (`unordered_passes`) or an overlap already there (`overlap_passes`) lets the walk
/// through. A line of no length is clear.
pub fn no_creatures_on_line(objects: &impl AreaObjects, start: Vec3, end: Vec3, walker: &Walker, test: CreatureTest) -> Checked<CreatureLine> {
    no_creatures_on_line_report(objects, start, end, walker, test, None)
}

/// NoCreaturesOnLine with or without a CWalkHitInfo (TestDirectLine passes its own on). A
/// creature in the way of a line across y is described in the report by (where
/// the walk meets its circle, the normal there, a tangent either side) and named in its
/// object field; along y the report is left alone.
pub fn no_creatures_on_line_report(
    objects: &impl AreaObjects,
    start: Vec3,
    end: Vec3,
    walker: &Walker,
    test: CreatureTest,
    report: Option<&mut WalkHitInfo>,
) -> Checked<CreatureLine> {
    let mut out = None;
    if start == end {
        return Ok(CreatureLine { blocker: None, out });
    }
    let reach = r(w(walker.personal_space) + w(PERSONAL_SLACK));
    let passes_over = test.passes_over && objects.creature(walker.id).is_some();
    let dy = r(w(end[1]) - w(start[1]));
    let dx = r(w(end[0]) - w(start[0]));
    let max_x = if start[0] < end[0] { end[0] } else { start[0] };
    let min_x = if start[0] > end[0] { end[0] } else { start[0] };
    let max_y = if start[1] < end[1] { end[1] } else { start[1] };
    let min_y = if start[1] > end[1] { end[1] } else { start[1] };
    // The line y = slope * x + intercept, and cos of its angle, unless it runs along y.
    let along_y = dx == 0.0;
    let (slope, intercept, cos) = if along_y {
        (0.0f32, 0.0f32, 0.0f32)
    } else {
        let slope = r(w(dy) / w(dx));
        let intercept = r(w(start[1]) - w(slope) * w(start[0]));
        (slope, intercept, sqrt_f(r(1.0 / (w(slope) * w(slope) + 1.0))))
    };
    let mut last = objects.count() as i32 - 1;
    if let Some(i) = first_object_by_x(objects, r(CREATURE_REACH + w(max_x))) {
        last = i as i32;
    }
    let mut index = 0i32;
    if let Some(i) = first_object_by_x(objects, r(w(min_x) - CREATURE_REACH)) {
        index = i as i32;
    }
    let top = r(CREATURE_REACH + w(max_y));
    let bottom = r(w(min_y) - CREATURE_REACH);
    while index <= last {
        let id = objects.id(index as usize);
        index += 1;
        let Some(other) = objects.creature(id) else { continue };
        if id == walker.id || id == walker.ignore[0] || id == walker.ignore[1] || other.passed_over {
            continue;
        }
        if passes_over && objects.passes_over(walker.id, id)? {
            continue;
        }
        if walker.skip_creatures {
            continue;
        }
        let both = r(w(reach) + w(other.personal_space));
        let [ox, oy, _] = other.position;
        if top < oy || bottom > oy {
            continue;
        }
        let near_corner = |x: f32, y: f32| {
            let d = sub([x, y, 0.0], [ox, oy, 0.0]);
            r(w(both) * w(both)) >= dot(d, d)
        };
        let reaches = if along_y {
            if min_y >= oy {
                near_corner(min_x, min_y)
            } else if max_y <= oy {
                near_corner(max_x, max_y)
            } else {
                w(ox) >= w(min_x) - w(both) && w(ox) <= w(max_x) + w(both)
            }
        } else {
            let off = r(w(oy) - (w(intercept) + w(ox) * w(slope)));
            let distance = r(w(r(w(off).abs())) * w(cos));
            if !(both > distance) {
                continue;
            }
            let side = if w(oy) < w(slope) * w(ox) + w(intercept) { -1.0 } else { 1.0 };
            let foot = r(w(side) * w(distance) * w(slope) * w(cos) + w(ox));
            let half = r(w(sqrt_f(r(w(both) * w(both) - w(distance) * w(distance)))) * w(cos));
            let (low, high) = (w(foot) - w(half), w(foot) + w(half));
            (w(min_x) <= low || w(min_x) <= high) && (w(max_x) >= low || w(max_x) >= high)
        };
        if !reaches {
            continue;
        }
        let (blocked, wrote) = in_the_way(objects, walker, [ox, oy, 0.0], id, start, both, test);
        if wrote {
            out = Some(id);
        }
        if blocked {
            // Across, NoCreaturesOnLine fills the report and writes the out-parameter itself.
            if !along_y {
                if let Some(report) = report {
                    report_creature(other.position, both, start, end, report);
                    report.object = id;
                }
                out = Some(id);
            }
            return Ok(CreatureLine { blocker: Some(id), out });
        }
    }
    Ok(CreatureLine { blocker: None, out: Some(NO_OBJECT) })
}

/// : the report for a creature in the way (its position, `space` around it): where
/// the walk meets the circle, the circle's normal
/// there, and a tangent of length 1 either side as the side met. No crossing: left alone.
pub(crate) fn report_creature(center: Vec3, space: f32, start: Vec3, end: Vec3, report: &mut WalkHitInfo) {
    let (count, points) = circle_crossings(center, space, start, end);
    let first = points[0].unwrap_or([0.0; 3]);
    let second = points[1].unwrap_or([0.0; 3]);
    let at = match count {
        2 => {
            let to_first = sub(first, start);
            let first_distance = dot(to_first, to_first);
            let to_second = sub(second, start);
            if first_distance > dot(to_second, to_second) { second } else { first }
        }
        1 => first,
        _ => return,
    };
    let normal = normalize(sub(at, center));
    let tangent = [-normal[1], normal[0], normal[2]];
    report.kind = 1;
    report.stop = at;
    report.normal = normal;
    report.from = sub(at, tangent);
    report.to = add(at, tangent);
    report.detail = 1;
    report.face_normal = normal;
}

/// : whether a creature the line reaches is in the way, and whether it wrote the
/// out-parameter. It is in the way unless the distance from the line's start to it compares
/// unordered (with `unordered_passes`), or (with `overlap_passes`) it already overlaps the
/// walker's first ignored creature. Past the start-inside test it names the creature in the
/// out-parameter.
pub(crate) fn in_the_way(objects: &impl AreaObjects, walker: &Walker, position: Vec3, id: u32, start: Vec3, both: f32, test: CreatureTest) -> (bool, bool) {
    let d = sub(position, start);
    let distance = dot(d, d);
    let reach = r(w(both) * w(both));
    if reach >= distance {
        return (true, false);
    }
    if test.unordered_passes && (reach.is_nan() || distance.is_nan()) {
        return (false, false);
    }
    if test.overlap_passes
        && let (Some(first), Some(other)) = (objects.creature(walker.ignore[0]), objects.creature(id))
    {
        let apart = sub(first.position, other.position);
        let apart = [apart[0], apart[1], 0.0];
        let both = r(w(other.personal_space) + w(first.personal_space));
        if r(w(both) * w(both)) > dot(apart, apart) {
            return (false, true);
        }
    }
    (true, true)
}

/// CSWSArea::TestSafeLocationPoint: whether `walker` can stand at `point`.
///
/// It walks a short diagonal segment through the point (from 0.01, 0.01, 0.1 below to as much
/// above) room by room from the room under its start, as TestDirectLine walks, testing each
/// room's part for walls (CSWSRoom::NoNonWalkPolysOnRoom, between the point's height less 0.1
/// and that plus the walker's height and 0.1); it fails off the walkmesh or into a placeholder
/// room. Then no door or placeable may be in the way of the last room's part of it, and no
/// creature (`no_creatures_on_line`).
pub fn test_safe_location_point(rooms: &impl Rooms, objects: &impl AreaObjects, point: Vec3, walker: &Walker) -> Checked<bool> {
    let radius = walker.radius;
    let mut start = add(point, SAFE_SPAN.map(|c| -c));
    let end = add(point, SAFE_SPAN);
    let min_z = r(w(point[2]) - w(HEIGHT_SLACK));
    let max_z = r(w(min_z) + w(walker.height) + w(HEIGHT_SLACK));
    let Some(mut room) = get_room(rooms, start, None)?.room else { return Ok(false) };
    // The edge out-parameter keeps its value when a clip finds no crossing.
    let mut edge = None;
    let near = |target: f32, v: f32| w(v) >= w(target) - w(REACHED) && w(v) <= w(target) + w(REACHED);
    for _ in 0..MAX_ROOMS {
        let mesh = rooms.mesh(room).ok_or(Bad)?;
        let clip = mesh.clip_segment(start, end)?;
        if clip.exit_edge.is_some() {
            edge = clip.exit_edge;
        }
        if !crate::collision::no_non_walk_polys(&mesh, clip.start, clip.end, min_z, max_z, radius)? {
            return Ok(false);
        }
        let mut done = near(end[0], clip.end[0]) && near(end[1], clip.end[1]);
        if !done {
            let beyond = mesh.adjacent_room(edge.ok_or(Bad)?)?;
            // Treat negative transitions (including -1), out-of-range indices (e.g. TSLRCM
            // wk_904male.wok transition 8 in a 4-room layout), self-loops, and placeholders
            // as off-walkmesh boundaries rather than failing the query with Err(Bad).
            let Some(next) = usize::try_from(beyond).ok().filter(|&n| n < rooms.count() && n != room) else {
                return Ok(false);
            };
            if rooms.is_placeholder(next) {
                return Ok(false);
            }
            room = next;
            if clip.start == clip.end {
                done = true;
            }
            start = clip.end;
        }
        if done {
            if !objects.no_doors_or_placeables(start, end, min_z, max_z, radius, walker.object)? {
                return Ok(false);
            }
            return Ok(no_creatures_on_line(objects, start, end, walker, CreatureTest::SAFE_LOCATION)?.blocker.is_none());
        }
    }
    Err(Bad)
}

/// TestDirectLine's doors, placeables and creatures as a walker meets them (the area's walking
/// creature, which ComputeSafeLocation sets to its own): NoNonWalkPolysDetailed with
/// the heights widened by 1000 each way, then (unless the walker skips them, and failing a
/// radius of 0 or less) NoCreaturesOnLine as TestDirectLine asks it.
pub struct WalkerObjects<'a, O: AreaObjects> {
    pub objects: &'a O,
    pub walker: &'a Walker,
}

impl<O: AreaObjects> DirectLineObjects for WalkerObjects<'_, O> {
    fn objects(&mut self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<bool> {
        // TestDirectLine widens the heights by 1000 each way.
        let (low, high) = (r(w(min_z) - 1000.0), r(w(max_z) + 1000.0));
        self.objects.no_doors_or_placeables(start, end, low, high, self.walker.radius, self.walker.object)
    }

    fn creatures(&mut self, start: Vec3, end: Vec3) -> Checked<bool> {
        if self.walker.skip_creatures {
            return Ok(true);
        }
        // The engine's test fails a radius of 0 or less, and NaN.
        let radius = self.walker.radius;
        if radius.is_nan() || radius <= 0.0 {
            return Ok(false);
        }
        Ok(no_creatures_on_line(self.objects, start, end, self.walker, CreatureTest::DIRECT_LINE)?.blocker.is_none())
    }
}

/// Like [`WalkerObjects`], additionally capturing the blocking creature's object id (the `hit`
/// out-parameter of `CSWSArea::TestDirectLine`) so callers like party-follow trail smoothing can
/// treat blocking party members as non-blocking.
pub struct HitWalkerObjects<'a, O: AreaObjects> {
    pub objects: &'a O,
    pub walker: &'a Walker,
    pub hit: Option<u32>,
}

impl<O: AreaObjects> DirectLineObjects for HitWalkerObjects<'_, O> {
    fn objects(&mut self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<bool> {
        let (low, high) = (r(w(min_z) - 1000.0), r(w(max_z) + 1000.0));
        self.objects.no_doors_or_placeables(start, end, low, high, self.walker.radius, self.walker.object)
    }

    fn creatures(&mut self, start: Vec3, end: Vec3) -> Checked<bool> {
        if self.walker.skip_creatures {
            return Ok(true);
        }
        let radius = self.walker.radius;
        if radius.is_nan() || radius <= 0.0 {
            return Ok(false);
        }
        let line = no_creatures_on_line(self.objects, start, end, self.walker, CreatureTest::DIRECT_LINE)?;
        self.hit = line.blocker.or(line.out);
        Ok(line.blocker.is_none())
    }
}

/// How a search candidate's direct line back to the original point must turn out.
#[derive(Clone, Copy)]
enum Line {
    /// Clear, or only a creature in the way (the rows above and below).
    ClearOrCreature,
    /// Anything but off the walkmesh (the columns between).
    OnWalkmesh,
}

/// CSWSArea::ComputeSafeLocation: the nearest place to `point` where `walker` can
/// stand, if any within `range`. `walk` is surfacemat.2da's "Walk" for a material (None where
/// the engine's read would fail).
///
/// The point itself first, at the walkmesh height of the face under it. Failing that, rings
/// of points around it: squares of half-width 1, 1 + radius,... while under `range` (or, for
/// a `range` of 0 or less, from the radius while at most its magnitude, at least the radius)
/// each the rows along its bottom and top edge (x from left to right in steps of the radius)
/// and then its left and right edge between them, at the height of the topmost face there
/// (each height looked up from the last one's). A candidate must be a safe point; with
/// `check_line`, which the search drops when the original point isn't walkable or a door or
/// placeable is right at it, it must also see the original point by a direct line, and no door
/// or placeable may be between them.
pub fn compute_safe_location(
    rooms: &impl Rooms,
    objects: &impl AreaObjects,
    point: Vec3,
    range: f32,
    walker: &Walker,
    check_line: bool,
    walk: impl Fn(u32) -> Option<i32>,
) -> Checked<Option<Vec3>> {
    let step = walker.radius;
    let mut p = point;
    p[2] = compute_height(rooms, p, true, None)?.0;
    if test_safe_location_point(rooms, objects, p, walker)? {
        return Ok(Some(p));
    }
    let mut check_line = check_line;
    if !position_walkable(rooms, p, walk)? {
        check_line = false;
    } else {
        let (start, end) = (add(p, NEAR_SPAN.map(|c| -c)), add(p, NEAR_SPAN));
        let top = r(w(p[2]) + w(walker.height));
        if !objects.no_doors_or_placeables_near(start, end, p[2], top, walker.radius)? {
            check_line = false;
        }
    }
    let positive = range > 0.0;
    let (mut ring, range) = if positive {
        (1.0f32, range)
    } else {
        let range = r(-w(range));
        (step, if step > range { step } else { range })
    };
    // A step of 0 or less never gets anywhere, and the engine would search for ever: give up
    // after many more candidates than any real search tries.
    let mut tried = 0usize;
    let mut candidate = |p: &mut Vec3, x: f32, y: f32, line: Line| -> Checked<bool> {
        tried += 1;
        if tried > MAX_CANDIDATES {
            return Err(Bad);
        }
        p[0] = x;
        p[1] = y;
        p[2] = compute_height(rooms, *p, false, None)?.0;
        if !test_safe_location_point(rooms, objects, *p, walker)? {
            return Ok(false);
        }
        let (low, high) = if !(point[2] > p[2]) { (point[2], p[2]) } else { (p[2], point[2]) };
        let low = r(w(low) - w(HEIGHT_SLACK));
        let high = r(w(high) + w(walker.height));
        if !check_line {
            return Ok(true);
        }
        let seen = test_direct_line(rooms, *p, point, walker.radius, walker.height, &mut WalkerObjects { objects, walker })?;
        let seen = match line {
            Line::ClearOrCreature => matches!(seen, DirectLine::Clear | DirectLine::Creature),
            Line::OnWalkmesh => seen != DirectLine::OffWalkmesh,
        };
        Ok(seen && objects.no_doors_or_placeables_near(*p, point, low, high, step)?)
    };
    while if positive { range > ring } else { range >= ring } {
        let left = r(w(point[0]) - w(ring));
        let right = r(w(point[0]) + w(ring));
        let bottom = r(w(point[1]) - w(ring));
        let top = r(w(point[1]) + w(ring));
        let mut x = left;
        while right >= x {
            let mut y = bottom;
            while top >= y {
                if candidate(&mut p, x, y, Line::ClearOrCreature)? {
                    return Ok(Some(p));
                }
                y = r(w(top) - w(bottom) + w(y));
            }
            x = r(w(x) + w(step));
        }
        let mut x = left;
        while right >= x {
            let mut y = r(w(bottom) + w(step));
            while w(y) <= w(top) - w(step) {
                if candidate(&mut p, x, y, Line::OnWalkmesh)? {
                    return Ok(Some(p));
                }
                y = r(w(y) + w(step));
            }
            x = r(w(right) - w(left) + w(x));
        }
        ring = r(w(ring) + w(step));
    }
    Ok(None)
}

impl crate::Area {
    /// TestSafeLocationPoint among `objects`.
    pub fn test_safe_location_point(&self, objects: &impl AreaObjects, point: Vec3, walker: &Walker) -> Checked<bool> {
        test_safe_location_point(self, objects, point, walker)
    }

    /// ComputeSafeLocation among `objects`, with the area's surface materials.
    pub fn compute_safe_location(&self, objects: &impl AreaObjects, point: Vec3, range: f32, walker: &Walker, check_line: bool) -> Checked<Option<Vec3>> {
        compute_safe_location(self, objects, point, range, walker, check_line, |m| Some(self.materials.walk(m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_mesh::two_rooms;

    /// Creatures standing in an area with no doors or placeables, the list sorted by x.
    struct Crowd(Vec<(u32, Creature)>);

    impl Crowd {
        fn new(mut creatures: Vec<(u32, Creature)>) -> Crowd {
            creatures.sort_by(|a, b| a.1.position[0].total_cmp(&b.1.position[0]));
            Crowd(creatures)
        }
    }

    impl AreaObjects for Crowd {
        fn count(&self) -> usize {
            self.0.len()
        }

        fn id(&self, index: usize) -> u32 {
            self.0[index].0
        }

        fn x(&self, id: u32) -> Option<f32> {
            self.creature(id).map(|c| c.position[0])
        }

        fn creature(&self, id: u32) -> Option<Creature> {
            self.0.iter().find(|(i, _)| *i == id).map(|(_, c)| *c)
        }

        fn no_doors_or_placeables(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, _: u32) -> Checked<bool> {
            Ok(true)
        }

        fn no_doors_or_placeables_near(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> Checked<bool> {
            Ok(true)
        }
    }

    fn standing(x: f32, y: f32) -> Creature {
        Creature { position: [x, y, 0.0], personal_space: 0.5, passed_over: false }
    }

    fn walker() -> Walker {
        Walker::new(1, 0.3, 0.5, 1.0)
    }

    #[test]
    fn first_object_by_x_is_a_lower_bound() {
        let crowd = Crowd::new([1.0, 2.0, 2.0, 3.0].iter().enumerate().map(|(i, &x)| (10 + i as u32, standing(x, 0.0))).collect());
        assert_eq!(first_object_by_x(&crowd, 2.0), Some(1));
        assert_eq!(first_object_by_x(&crowd, 0.0), Some(0));
        assert_eq!(first_object_by_x(&crowd, 2.5), Some(3));
        assert_eq!(first_object_by_x(&crowd, 3.0), Some(3));
        assert_eq!(first_object_by_x(&crowd, 4.0), None);
        assert_eq!(first_object_by_x(&Crowd::new(Vec::new()), 0.0), None);
        // An id with no object ends the search.
        assert_eq!(first_object_by_x(&NoAreaObjects, 0.0), None);
    }

    #[test]
    fn creatures_in_the_way() {
        let w = walker();
        let test = CreatureTest::SAFE_LOCATION;
        let blocked = |c: Creature, start: Vec3, end: Vec3| no_creatures_on_line(&Crowd::new(vec![(7, c)]), start, end, &w, test).unwrap().blocker;
        // Along y: within both personal spaces and 0.01 (1.01) of the line, or not.
        assert_eq!(blocked(standing(1.0, 2.0), [0.0, 0.0, 0.0], [0.0, 4.0, 0.0]), Some(7));
        assert_eq!(blocked(standing(1.1, 2.0), [0.0, 0.0, 0.0], [0.0, 4.0, 0.0]), None);
        // Past the end, by the distance to it.
        assert_eq!(blocked(standing(0.0, 4.9), [0.0, 0.0, 0.0], [0.0, 4.0, 0.0]), Some(7));
        assert_eq!(blocked(standing(0.0, 5.1), [0.0, 0.0, 0.0], [0.0, 4.0, 0.0]), None);
        // Across: by the perpendicular distance.
        assert_eq!(blocked(standing(2.0, 3.0), [0.0, 0.0, 0.0], [4.0, 4.0, 0.0]), Some(7));
        assert_eq!(blocked(standing(2.0, 3.5), [0.0, 0.0, 0.0], [4.0, 4.0, 0.0]), None);
        // The walker itself, the ones it ignores and the dead are passed over.
        let crowd = Crowd::new(vec![(1, standing(2.0, 2.0))]);
        assert_eq!(no_creatures_on_line(&crowd, [0.0; 3], [4.0, 4.0, 0.0], &w, test).unwrap().blocker, None);
        let dead = Creature { passed_over: true, ..standing(2.0, 2.0) };
        assert_eq!(blocked(dead, [0.0; 3], [4.0, 4.0, 0.0]), None);
        // A line of no length is clear.
        assert_eq!(blocked(standing(0.0, 0.0), [0.0; 3], [0.0; 3]), None);
    }

    #[test]
    fn safe_points_keep_off_walls_and_creatures() {
        let area = two_rooms();
        let w = walker();
        // The non-walkable square (2, 2)-(3, 3): 0.2 away is too close for a radius of 0.3.
        assert!(area.test_safe_location_point(&NoAreaObjects, [1.5, 2.5, 0.0], &w).unwrap());
        assert!(!area.test_safe_location_point(&NoAreaObjects, [1.8, 2.5, 0.0], &w).unwrap());
        // Off the walkmesh.
        assert!(!area.test_safe_location_point(&NoAreaObjects, [-1.0, 1.0, 0.0], &w).unwrap());
        // On a creature.
        let crowd = Crowd::new(vec![(7, standing(1.0, 1.0))]);
        assert!(!area.test_safe_location_point(&crowd, [1.0, 1.0, 0.0], &w).unwrap());
        // Across the room border, on the ramp.
        assert!(area.test_safe_location_point(&NoAreaObjects, [4.0, 1.0, 0.0], &w).unwrap());
    }

    #[test]
    fn safe_location_treats_out_of_range_transition_as_unsafe_not_err() {
        use crate::test_mesh::{STONE, materials, room, square};
        use tsl_formats::bwm::{Vec3, Walkmesh};

        let mut tris = Vec::new();
        for x in 0..4 {
            for y in 0..4 {
                tris.extend(square(x as f32, y as f32, |_, _| 0.0, STONE));
            }
        }
        let wok = Walkmesh::parse(
            &room(&tris, |a: Vec3, b: Vec3| if a[0] == 4.0 && b[0] == 4.0 { 8 } else { -1 }).write(),
        )
        .unwrap();
        let area = crate::Area {
            rooms: vec![crate::Room { model: tsl_formats::ResRef::new("wk_904male"), position: [0.0; 3], walkmesh: Some(wok) }],
            materials: materials(),
        };
        let w = walker();
        // Straddling the x = 4 border whose transition is 8 (>= rooms.count()): Ok(false), not Err(Bad).
        assert_eq!(area.test_safe_location_point(&NoAreaObjects, [4.0, 2.0, 0.0], &w), Ok(false));
    }

    #[test]
    fn the_search_starts_at_the_point() {
        let area = two_rooms();
        let w = walker();
        // Safe where it is, at the walkmesh's height.
        assert_eq!(area.compute_safe_location(&NoAreaObjects, [1.0, 1.0, 5.0], 20.0, &w, true).unwrap(), Some([1.0, 1.0, 0.0]));
        assert_eq!(area.compute_safe_location(&NoAreaObjects, [5.0, 1.0, 9.0], 20.0, &w, true).unwrap(), Some([5.0, 1.0, 0.5]));
        // A creature there: the first ring (half-width 1) from its bottom-left corner, by rows
        // stepping x by the radius; (0, 0), (0, 2) and (0.3, 0) are off the floor's edge.
        let crowd = Crowd::new(vec![(7, standing(1.0, 1.0))]);
        assert_eq!(area.compute_safe_location(&crowd, [1.0, 1.0, 0.0], 20.0, &w, true).unwrap(), Some([0.3, 2.0, 0.0]));
        // Nowhere within a range of 1 (the first ring is never tried).
        assert_eq!(area.compute_safe_location(&crowd, [1.0, 1.0, 0.0], 1.0, &w, true).unwrap(), None);
        // A step of 0 searches for ever: declined.
        let stuck = Walker { radius: 0.0, ..w };
        let far = Crowd::new(vec![(7, standing(1.0, 1.0))]);
        assert!(area.compute_safe_location(&far, [-5.0, -5.0, 0.0], 20.0, &stuck, false).is_err());
    }
}
