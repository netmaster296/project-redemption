use crate::area::{DirectLine, Rooms, compute_height, position_walkable, room_index, test_direct_line};
use crate::collision::WalkHitInfo;
use crate::geometry::{add, dot, length, normalize, r, scale, sub, w};
use crate::mesh::{Bad, Checked};
use crate::pathfind::ftol;
use crate::safe::{AreaObjects, CreatureTest, Walker, WalkerObjects, compute_safe_location, test_safe_location_point};
use crate::Vec3;

/// The near test's box either side of the first candidate.
const NEAR_SPAN: Vec3 = [0.01, 0.01, 0.0];
/// Below the lower of the two heights, the slack the door and placeable test allows
const HEIGHT_SLACK: f32 = 0.1;
/// ComputeSafeLocationInDirection's rows: (distance + 0.01) / radius.
const ROW_SLACK: f64 = 0.01;
/// ComputeNonVisibleLocation: squares of half-width under this.
const RING_LIMIT: f64 = 20.0;
/// ... and candidates no farther than this from the point.
const REACH: f64 = 30.0;
/// The most a candidate may be seen by (ComputeNonVisibleLocation's first bound, 0x60).
const MOST_SEEN: i32 = 0x60;
/// CountVisibleToPlayers: creatures within this squared distance.
const SEEN_REACH: f64 = 900.0;
/// ... with both ends of the sight line raised this much.
const EYE: f64 = 1.5;
/// : the turn between its eight directions.
const EIGHTH: f64 = 0.785_398_185_253_143_3;
/// ... the shortest fraction of the distance it halves down to.
const SHORTEST: f64 = 0.004_999_999_888_241_291;
/// A search with a step of 0 or less never ends unless it finds a place: beyond this many
/// candidates, decline.
const MAX_CANDIDATES: usize = 1_000_000;

/// CSWSArea::ComputeSafeLocationInDirection: a place for `walker` near `point`
/// along `direction`, else ComputeSafeLocation's (`range`, `check_line`). `walk` is
/// surfacemat.2da's "Walk" for a material, as in `compute_safe_location`.
///
/// `point + direction` first, at the height of the topmost face there; safe, it is the answer.
/// If that point isn't walkable, or a door or placeable is right at it ( over
/// ±0.01), the line check is dropped (for the search below and for ComputeSafeLocation). Then
/// rows across the direction (flattened and normalised): at distances d = radius, 2 radius,...
/// while under `range`, n = trunc((d + 0.01) / radius) and the candidates
/// `point + n * dir + j * perpendicular` for j from -n to n (whole metres, not radii: the
/// game's), each at the topmost face's height under it (looked up from the last candidate's
/// height). A candidate must be a safe point and, with the line check, have no door or
/// placeable between the point and it (between the lower of the two heights less 0.1 and that
/// height plus the walker's). Nothing found: ComputeSafeLocation from `point`.
///
/// Like the engine, it sets the area's walking creature to `walker` first; the
/// objects' tests here read `walker` directly.
#[allow(clippy::too_many_arguments)]
pub fn compute_safe_location_in_direction(
    rooms: &impl Rooms,
    objects: &impl AreaObjects,
    point: Vec3,
    direction: Vec3,
    range: f32,
    walker: &Walker,
    check_line: bool,
    walk: impl Fn(u32) -> Option<i32>,
) -> Checked<Option<Vec3>> {
    let step = walker.radius;
    let mut p = add(point, direction);
    p[2] = compute_height(rooms, p, false, None)?.0;
    if test_safe_location_point(rooms, objects, p, walker)? {
        return Ok(Some(p));
    }
    let mut check_line = check_line;
    if !position_walkable(rooms, p, &walk)? {
        check_line = false;
    } else {
        let (start, end) = (add(p, NEAR_SPAN.map(|c| -c)), add(p, NEAR_SPAN));
        let top = r(w(p[2]) + w(walker.height));
        if !objects.no_doors_or_placeables_near(start, end, p[2], top, walker.radius)? {
            check_line = false;
        }
    }
    let ahead = normalize([direction[0], direction[1], 0.0]);
    let across = [ahead[1], -ahead[0], 0.0];
    let mut tried = 0usize;
    let mut distance = step;
    // `fld d; fld range; fcompp; test ah, 0x41; jne`: on while range > d (not unordered).
    while range > distance {
        let rows = ftol((w(distance) + ROW_SLACK) / w(step));
        let mut j = rows.wrapping_neg();
        while j <= rows {
            tried += 1;
            if tried > MAX_CANDIDATES {
                return Err(Bad);
            }
            let sideways = scale(across, j as f32);
            let forward = add(point, scale(ahead, rows as f32));
            p = add(forward, sideways);
            p[2] = compute_height(rooms, p, false, None)?.0;
            if test_safe_location_point(rooms, objects, p, walker)? {
                // `fld cand.z; fld point.z; fcompp; test ah, 0x41; jne`: the candidate's
                // heights only when the point is above it.
                let (low, high) = if point[2] > p[2] {
                    (r(w(p[2]) - w(HEIGHT_SLACK)), r(w(p[2]) + w(walker.height)))
                } else {
                    (r(w(point[2]) - w(HEIGHT_SLACK)), r(w(point[2]) + w(walker.height)))
                };
                if !check_line || objects.no_doors_or_placeables_near(point, p, low, high, step)? {
                    return Ok(Some(p));
                }
            }
            if j == i32::MAX {
                // The engine's counter would wrap and go round for ever.
                return Err(Bad);
            }
            j += 1;
        }
        distance = r(w(distance) + w(step));
    }
    compute_safe_location(rooms, objects, point, range, walker, check_line, walk)
}

/// What CountVisibleToPlayers reads beyond the area's object list.
pub trait Players {
    /// The area's own object id.
    fn area_id(&self) -> u32;
    /// CGameObjectArray::GetGameObject(id), then its AsSWSCreature: the
    /// creature's position, None when no object has the id or it is no creature.
    fn creature_position(&self, id: u32) -> Option<Vec3>;
    /// CServerExoApp::GetClientObjectByObjectId(id) != 0: a player's game object has this id
    /// (never OBJECT_INVALID).
    fn player_object(&self, id: u32) -> bool;
    /// CSWSArea::ClearLineOfSight(from, to, .., OBJECT_INVALID, OBJECT_INVALID, 0, 0) == 1.
    fn clear_line_of_sight(&self, from: Vec3, to: Vec3) -> Checked<bool>;
}

/// What CountVisibleToPlayers leaves: its count and the area's object cursor (which
/// GetFirstObjectInArea and GetNextObjectInArea move).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visible {
    pub count: i32,
    pub cursor: u32,
}

/// CSWSArea::CountVisibleToPlayers(from, limit): the area's objects in its list's
/// order while fewer than `limit` are counted. A creature counts when a player's object has
/// the id at the area's - the area's own id, which no player's object has, so in this
/// build the count is always 0 - and it is
/// within 30 m (squared distance at most 900) and in sight: the line from `from` to it, both
/// ends raised 1.5, and the start's rise keeps adding up (the game's copy of `from` isn't
/// reset).
pub fn count_visible_to_players(objects: &impl AreaObjects, players: &impl Players, from: Vec3, limit: i32) -> Checked<Visible> {
    let count = objects.count();
    let mut cursor = 0usize;
    if count == 0 {
        return Ok(Visible { count: 0, cursor: 0 });
    }
    let mut eye = from;
    let mut seen = 0i32;
    let mut more = true;
    while more && seen < limit {
        let id = objects.id(cursor);
        if let Some(position) = players.creature_position(id)
            && players.player_object(players.area_id())
        {
            let d = sub(eye, position);
            // `fcomp 900; test ah, 0x41; jp`: on when less or equal.
            if w(dot(d, d)) <= SEEN_REACH {
                eye[2] = r(w(eye[2]) + EYE);
                let to = [position[0], position[1], r(w(position[2]) + EYE)];
                if players.clear_line_of_sight(eye, to)? {
                    seen += 1;
                }
            }
        }
        cursor += 1;
        more = cursor < count;
    }
    Ok(Visible { count: seen, cursor: cursor as u32 })
}

/// What ComputeNonVisibleLocation leaves: its answer and the out-parameter (None: a null walker,
/// untouched; else (-1, -1, -1) or the least seen place found).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NonVisible {
    pub found: bool,
    pub out: Option<Vec3>,
    /// The area's object cursor after the last count (None: no count ran).
    pub cursor: Option<u32>,
}

/// CSWSArea::ComputeNonVisibleLocation(point, walker, check, out): the place near
/// `point` safe for `walker` and seen by the fewest players' creatures (counted from `point`
/// not from the place), 1 as soon as one is seen by none. The point itself first, at the
/// topmost face's height; then squares of half-width 1, 1 + radius,... under 20, each the rows
/// along its bottom and top edge (x from left to right in steps of the radius) and then its
/// left and right edge between them, each candidate at the height under it looked up from the
/// last one's. A ring candidate must be safe, within 30 m of `point` and in clear sight of it.
/// `out` starts (-1, -1, -1) and holds the least seen place found. Since CountVisibleToPlayers
/// answers 0 in this build, the first such place is the answer.
pub fn compute_non_visible_location(
    rooms: &impl Rooms,
    objects: &impl AreaObjects,
    players: &impl Players,
    point: Vec3,
    walker: Option<&Walker>,
) -> Checked<NonVisible> {
    let Some(walker) = walker else { return Ok(NonVisible { found: false, out: None, cursor: None }) };
    let mut out = [-1.0f32; 3];
    let mut cursor = None;
    let step = walker.radius;
    let mut least = MOST_SEEN;
    let mut p = point;
    p[2] = compute_height(rooms, p, false, None)?.0;
    if test_safe_location_point(rooms, objects, p, walker)? {
        let seen = count_visible_to_players(objects, players, point, least)?;
        cursor = Some(seen.cursor);
        if seen.count < least {
            out = p;
            least = seen.count;
        }
        if seen.count == 0 {
            return Ok(NonVisible { found: true, out: Some(out), cursor });
        }
    }
    let mut tried = 0usize;
    // One candidate: Some(true) when it ends the search.
    let mut candidate = |p: &mut Vec3, x: f32, y: f32, out: &mut Vec3, least: &mut i32, cursor: &mut Option<u32>| -> Checked<bool> {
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
        // `fcomp 30; test ah, 0x41; jp`: on when at most 30.
        if !(w(length(sub(point, *p))) <= REACH) || !players.clear_line_of_sight(point, *p)? {
            return Ok(false);
        }
        let seen = count_visible_to_players(objects, players, point, *least)?;
        *cursor = Some(seen.cursor);
        if seen.count < *least {
            *out = *p;
            *least = seen.count;
        }
        Ok(seen.count == 0)
    };
    let mut ring = 1.0f32;
    // `fcomp 20; test ah, 5; jp`: on while less.
    while w(ring) < RING_LIMIT {
        let left = r(w(point[0]) - w(ring));
        let right = r(w(point[0]) + w(ring));
        let bottom = r(w(point[1]) - w(ring));
        let top = r(w(point[1]) + w(ring));
        let mut x = left;
        while right >= x {
            let mut y = bottom;
            while top >= y {
                if candidate(&mut p, x, y, &mut out, &mut least, &mut cursor)? {
                    return Ok(NonVisible { found: true, out: Some(out), cursor });
                }
                y = r(w(top) - w(bottom) + w(y));
            }
            x = r(w(x) + w(step));
        }
        let mut x = left;
        while right >= x {
            let mut y = r(w(bottom) + w(step));
            while w(y) <= w(top) - w(step) {
                if candidate(&mut p, x, y, &mut out, &mut least, &mut cursor)? {
                    return Ok(NonVisible { found: true, out: Some(out), cursor });
                }
                y = r(w(y) + w(step));
            }
            x = r(w(right) - w(left) + w(x));
        }
        ring = r(w(ring) + w(step));
    }
    Ok(NonVisible { found: false, out: Some(out), cursor })
}

/// (area, out, origin, other, distance, walker): the point `distance` from
/// `origin` in one of eight directions that best gets away from `other`, which
/// CSWSCreature::AIActionCheckMoveAwayFromObject / FromLocation and ask for.
///
/// The directions turn from the one towards `other` (flattened only through its z of 0 after
/// the rotation) by k * pi/4 (k = 0..7): (s dir.y + c dir.x, c dir.y - s dir.x), with c and
/// s the CRT's cos and sin of the angle stored as a float. A point that lands within `distance`
/// of `other` goes as far again. With a walker, the point must be reached by a direct line
/// (TestDirectLine with its radius and height, clear); failing that, the walk is shortened by
/// halves (from the whole distance, down to 0.005 of it) until one is clear, and that point
/// counts only when it ends no nearer `other` than `origin` is. Each counted point scores its
/// distance from `other`, weighted by the turn (1 straight on - towards `other` - up to 256
/// straight back), and the best (the last of equals) wins; none (or no walker): `origin`.
pub fn point_away(rooms: &impl Rooms, objects: &impl AreaObjects, origin: Vec3, other: Vec3, distance: f32, walker: Option<&Walker>) -> Checked<Vec3> {
    let towards = sub(other, origin);
    let apart = dot(towards, towards);
    let dir = normalize(towards);
    let mut best = 0.0f32;
    let mut best_point = origin;
    for k in 0..8i32 {
        let angle = r(f64::from(k) * EIGHTH);
        let c1 = r(w(angle).cos());
        let s1 = r(w(angle).sin());
        let c2 = r(w(angle).cos());
        let s2 = r(w(angle).sin());
        let v = [r(w(s2) * w(dir[1]) + w(c2) * w(dir[0])), r(w(c1) * w(dir[1]) - w(s1) * w(dir[0])), 0.0];
        let mut p = add(origin, scale(v, distance));
        let e = sub(other, p);
        // `fld d*d; fcompp; test ah, 0x41; jne`: on when the square is below d*d.
        if r(w(distance) * w(distance)) > dot(e, e) {
            p = add(p, scale(v, distance));
        }
        let mut counted = false;
        if let Some(walker) = walker {
            if direct(rooms, objects, origin, p, walker)? {
                counted = true;
            } else {
                let mut found = false;
                let mut t = 1.0f32;
                // `fcomp 0.005; test ah, 1; jne`: off when below (or unordered).
                while w(t) >= SHORTEST && !found {
                    p = add(origin, scale(scale(v, distance), t));
                    if direct(rooms, objects, origin, p, walker)? {
                        found = true;
                    }
                    t = r(w(t) / 2.0);
                }
                if found {
                    let e = sub(other, p);
                    // `fld apart; fcompp; test ah, 0x41; jp`: on when apart <= the square.
                    if apart <= dot(e, e) {
                        counted = true;
                    }
                }
            }
        }
        if counted {
            let score = length(sub(p, other));
            let weight = match k {
                4 => 256.0,
                3 | 5 => 64.0,
                2 | 6 => 16.0,
                1 | 7 => 4.0,
                _ => 1.0,
            };
            let score = r(w(score) * weight);
            // `fld score; fld best; fcompp; test ah, 0x41; jp`: on when best <= score.
            if best <= score {
                best = score;
                best_point = p;
            }
        }
    }
    Ok(best_point)
}

/// TestDirectLine(start, end, &walker radius, walker height, 1, null) == 1, the area's
/// walking creature being `walker`.
fn direct(rooms: &impl Rooms, objects: &impl AreaObjects, start: Vec3, end: Vec3, walker: &Walker) -> Checked<bool> {
    let line = test_direct_line(rooms, start, end, walker.radius, walker.height, &mut WalkerObjects { objects, walker })?;
    Ok(line == DirectLine::Clear)
}

/// The per-room tables and read: the.are rooms' values (None: the
/// array's pointer is null) and the layout rooms' index into them (one byte per
/// layout room; : the game never writes it).
fn room_entry<T: Copy + Default>(rooms: &impl Rooms, point: Vec3, values: Option<&[T]>, index: &[u8]) -> Checked<T> {
    let Some(values) = values else { return Ok(T::default()) };
    // -1 (no room) is used as it is, reading before the index block.
    let room = room_index(rooms, point, false)?;
    let at = usize::try_from(room).map_err(|_| Bad)?;
    let entry = *index.get(at).ok_or(Bad)?;
    values.get(usize::from(entry)).copied().ok_or(Bad)
}

/// (area, point): the Force rating of the room under `point` (one dword
/// per.are room, through the index block). 0 when the area has none; declined where the
/// engine reads outside its arrays (no room under the point, an index past the ratings).
pub fn room_force_rating(rooms: &impl Rooms, point: Vec3, ratings: Option<&[u32]>, index: &[u8]) -> Checked<u32> {
    room_entry(rooms, point, ratings, index)
}

/// (area, point): the DisableWeather byte of the room under `point` (one
/// byte per.are room), as finds its entry; CSWCArea::Update asks it.
pub fn room_weather_disabled(rooms: &impl Rooms, point: Vec3, flags: Option<&[u8]>, index: &[u8]) -> Checked<u8> {
    room_entry(rooms, point, flags, index)
}

/// : whether segment p1-p2 crosses p3-p4 seen from
/// above, and what the engine leaves in its out-parameter: x and y (None for both when it
/// returns before writing them) and z (None: untouched). Where neither segment is vertical
/// the engine writes the whole point where p3-p4 (flattened) meets p1-p2's vertical plane, z
/// included, before testing the ranges; a crossing's z is then its height along p3-p4.
pub fn segment_crossing(p1: Vec3, p2: Vec3, p3: Vec3, p4: Vec3) -> (bool, Option<[f32; 2]>, Option<f32>) {
    let (hit, at, z) = crate::geometry::segments_cross(p1, p2, p3, p4);
    match crossing_branch(p1, p2, p3, p4) {
        Branch::Early => (hit, None, z),
        Branch::Vertical => (hit, Some(at), z),
        Branch::General(plane_z) => (hit, Some(at), z.or(Some(plane_z))),
    }
}

/// Which way goes: one of its two early returns (segments pointing the same way
/// equal slopes), a vertical segment, or the general case with the plane point's z. The same
/// steps as `segments_cross`.
enum Branch {
    Early,
    Vertical,
    General(f32),
}

fn crossing_branch(p1: Vec3, p2: Vec3, p3: Vec3, p4: Vec3) -> Branch {
    use crate::geometry::{segment_plane, sqrt_f};
    let (dx1, dy1) = (w(p2[0]) - w(p1[0]), w(p2[1]) - w(p1[1]));
    let (dx2, dy2) = (w(p4[0]) - w(p3[0]), w(p4[1]) - w(p3[1]));
    let mut cosine = r(dx1 * dx2 + dy1 * dy2);
    let length1 = sqrt_f(r(dy1 * dy1 + dx1 * dx1));
    let length2 = sqrt_f(r(dy2 * dy2 + dx2 * dx2));
    cosine = r(w(cosine) / w(length1));
    cosine = r(w(cosine) / w(length2));
    if cosine == 1.0 {
        return Branch::Early;
    }
    if p2[0] == p1[0] || p4[0] == p3[0] {
        return Branch::Vertical;
    }
    let slope1 = r(dy1 / dx1);
    let slope2 = r(dy2 / dx2);
    if w(slope2) - w(slope1) == 0.0 {
        return Branch::Early;
    }
    let raw = [r(w(p2[1]) - w(p1[1])), r(w(p1[0]) - w(p2[0])), 0.0];
    let normal = if length1 == 0.0 { raw } else { scale(raw, r(1.0 / w(length1))) };
    let distance = r(-w(dot(normal, [p1[0], p1[1], 0.0])));
    Branch::General(segment_plane(normal, distance, [p3[0], p3[1], 0.0], [p4[0], p4[1], 0.0])[2])
}

/// : the engine's count of
/// where the segment crosses the circle, and what it writes to its two out-parameters.
pub fn circle_segment_crossings(center: Vec3, radius: f32, p0: Vec3, p1: Vec3) -> (u32, [Option<Vec3>; 2]) {
    crate::geometry::circle_crossings(center, radius, p0, p1)
}

/// (area; center, space, start, end, report): NoCreaturesOnLine's report of a
/// creature in the way. Returns the engine's answer (1 without a report, else
/// count) and fills `report` as the engine does.
pub fn creature_report(center: Vec3, space: f32, start: Vec3, end: Vec3, report: Option<&mut WalkHitInfo>) -> u32 {
    let Some(report) = report else { return 1 };
    let (count, _) = crate::geometry::circle_crossings(center, space, start, end);
    crate::safe::report_creature(center, space, start, end, report);
    count
}

/// (area; walker, position, id, start, both, unordered passes, overlap passes
/// out): the engine's answer (0: the creature is in the way, 1: the walk passes) and whether it
/// wrote `id` to the out-parameter.
#[allow(clippy::too_many_arguments)]
pub fn creature_in_the_way(
    objects: &impl AreaObjects,
    walker: &Walker,
    position: Vec3,
    id: u32,
    start: Vec3,
    both: f32,
    unordered_passes: bool,
    overlap_passes: bool,
) -> (u32, bool) {
    let test = CreatureTest { unordered_passes, passes_over: false, overlap_passes };
    let (in_the_way, wrote) = crate::safe::in_the_way(objects, walker, position, id, start, both, test);
    (u32::from(!in_the_way), wrote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe::{Creature, NoAreaObjects};
    use crate::test_mesh::two_rooms;

    struct Crowd(Vec<(u32, Creature)>);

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

    /// Players over a crowd: `players` names the ids a player's object has.
    struct Seen<'a> {
        crowd: &'a Crowd,
        area: u32,
        players: Vec<u32>,
        sight: bool,
    }

    impl Players for Seen<'_> {
        fn area_id(&self) -> u32 {
            self.area
        }
        fn creature_position(&self, id: u32) -> Option<Vec3> {
            self.crowd.creature(id).map(|c| c.position)
        }
        fn player_object(&self, id: u32) -> bool {
            self.players.contains(&id)
        }
        fn clear_line_of_sight(&self, _: Vec3, _: Vec3) -> Checked<bool> {
            Ok(self.sight)
        }
    }

    #[test]
    fn in_direction_takes_the_point_ahead_when_safe() {
        let area = two_rooms();
        let w = walker();
        let walk = |m| Some(area.materials.walk(m));
        // (1, 1) + (1, 0): safe, at the floor's height.
        let r = compute_safe_location_in_direction(&area, &NoAreaObjects, [1.0, 1.0, 0.0], [1.0, 0.0, 0.0], 20.0, &w, true, walk).unwrap();
        assert_eq!(r, Some([2.0, 1.0, 0.0]));
        // On the ramp the height is the walkmesh's.
        let r = compute_safe_location_in_direction(&area, &NoAreaObjects, [5.0, 1.0, 9.0], [1.0, 0.0, 0.0], 20.0, &w, true, walk).unwrap();
        assert_eq!(r, Some([6.0, 1.0, 1.0]));
    }

    #[test]
    fn in_direction_rows_step_whole_metres_across() {
        let area = two_rooms();
        let w = walker();
        let walk = |m| Some(area.materials.walk(m));
        // A creature on the point ahead (2, 1): the first row is d = 0.3, n = trunc(0.31 / 0.3)
        // = 1, so j = -1, 0, 1 across +x's perpendicular (0, -1): (2, 2), (2, 1), (2, 0).
        // (2, 2) is the non-walkable square's corner (too close), (2, 1) the creature, (2, 0)
        // the floor's edge. At d = 0.6, n = 2: (3, 3) and (3, 2) touch the square, (3, 1) is
        // within the creature's 1.01, (3, 0) and (3, -1) off the floor. At d = 0.9, n = 3:
        // (4, 4) is the edge, (4, 3) the first safe place (on the ramp's foot).
        let crowd = Crowd(vec![(7, standing(2.0, 1.0))]);
        let r = compute_safe_location_in_direction(&area, &crowd, [1.0, 1.0, 0.0], [1.0, 0.0, 0.0], 20.0, &w, true, walk).unwrap();
        assert_eq!(r, Some([4.0, 3.0, 0.0]));
        // A range not past the radius goes straight to ComputeSafeLocation.
        let r = compute_safe_location_in_direction(&area, &crowd, [1.0, 1.0, 0.0], [1.0, 0.0, 0.0], 0.3, &w, true, walk).unwrap();
        assert_eq!(r, area.compute_safe_location(&crowd, [1.0, 1.0, 0.0], 0.3, &w, true).unwrap());
    }

    #[test]
    fn players_are_counted_through_the_areas_own_id() {
        let crowd = Crowd(vec![(7, standing(1.0, 1.0)), (8, standing(2.0, 1.0)), (9, standing(50.0, 1.0))]);
        // No player's object has the area's id (the build's case): none counted, the cursor
        // walks the list.
        let none = Seen { crowd: &crowd, area: 0x10, players: vec![7, 8], sight: true };
        assert_eq!(count_visible_to_players(&crowd, &none, [0.0; 3], 0x60).unwrap(), Visible { count: 0, cursor: 3 });
        // Were it found, the two within 30 m would count; the limit stops the walk.
        let all = Seen { crowd: &crowd, area: 0x10, players: vec![0x10], sight: true };
        assert_eq!(count_visible_to_players(&crowd, &all, [0.0; 3], 0x60).unwrap(), Visible { count: 2, cursor: 3 });
        assert_eq!(count_visible_to_players(&crowd, &all, [0.0; 3], 1).unwrap(), Visible { count: 1, cursor: 1 });
        assert_eq!(count_visible_to_players(&crowd, &all, [0.0; 3], 0).unwrap(), Visible { count: 0, cursor: 0 });
        let empty = Crowd(Vec::new());
        assert_eq!(count_visible_to_players(&empty, &all, [0.0; 3], 5).unwrap(), Visible { count: 0, cursor: 0 });
    }

    #[test]
    fn non_visible_takes_the_first_safe_place() {
        let area = two_rooms();
        let w = walker();
        let crowd = Crowd(vec![(7, standing(1.0, 1.0))]);
        let seen = Seen { crowd: &crowd, area: 0x10, players: vec![], sight: true };
        // The point itself is taken by the creature: the first ring's first safe place.
        let r = compute_non_visible_location(&area, &crowd, &seen, [1.0, 1.0, 0.0], Some(&w)).unwrap();
        assert!(r.found);
        assert_eq!(r.out, Some([0.3, 2.0, 0.0]));
        // A free point is its own answer.
        let r = compute_non_visible_location(&area, &crowd, &seen, [3.5, 1.0, 0.0], Some(&w)).unwrap();
        assert_eq!(r.out, Some([3.5, 1.0, 0.0]));
        // No walker: 0 and the out-parameter untouched.
        let r = compute_non_visible_location(&area, &crowd, &seen, [3.5, 1.0, 0.0], None).unwrap();
        assert_eq!(r, NonVisible { found: false, out: None, cursor: None });
        // Never in sight from the point: nothing, out stays (-1, -1, -1).
        let blind = Seen { sight: false, ..seen };
        let r = compute_non_visible_location(&area, &crowd, &blind, [1.0, 1.0, 0.0], Some(&w)).unwrap();
        assert_eq!(r.out, Some([-1.0; 3]));
        assert!(!r.found);
    }

    #[test]
    fn point_away_prefers_straight_back() {
        let area = two_rooms();
        let w = walker();
        // From (1.5, 1.5) away from (0.5, 1.5), 1 m: straight back, weighted 256; the float
        // sin(pi) leaves y a step under 1.5.
        let p = point_away(&area, &NoAreaObjects, [1.5, 1.5, 0.0], [0.5, 1.5, 0.0], 1.0, Some(&w)).unwrap();
        assert_eq!(p, [2.5, f32::from_bits(1.5f32.to_bits() - 1), 0.0]);
        // No walker: the origin.
        let p = point_away(&area, &NoAreaObjects, [1.5, 1.5, 0.0], [0.5, 1.5, 0.0], 1.0, None).unwrap();
        assert_eq!(p, [1.5, 1.5, 0.0]);
    }

    #[test]
    fn room_tables_go_through_the_index_block() {
        let area = two_rooms();
        // Room 1 (the ramp) maps to .are room 0, room 0 to .are room 1.
        let index = [1u8, 0];
        assert_eq!(room_force_rating(&area, [1.0, 1.0, 0.0], Some(&[5, 9]), &index), Ok(9));
        assert_eq!(room_force_rating(&area, [5.0, 1.0, 0.5], Some(&[5, 9]), &index), Ok(5));
        assert_eq!(room_force_rating(&area, [1.0, 1.0, 0.0], None, &index), Ok(0));
        // No room under the point: the engine reads before the block.
        assert!(room_force_rating(&area, [-5.0, 1.0, 0.0], Some(&[5, 9]), &index).is_err());
        assert_eq!(room_weather_disabled(&area, [1.0, 1.0, 0.0], Some(&[0, 1]), &index), Ok(1));
    }

    #[test]
    fn crossing_wrappers() {
        // Crossing at (1, 1), z along p3-p4.
        let (hit, at, z) = segment_crossing([0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0], [2.0, 0.0, 4.0]);
        assert!(hit);
        assert_eq!(at, Some([1.0, 1.0]));
        assert_eq!(z, Some(2.0));
        // Parallel: an early return, nothing written.
        let (hit, at, _) = segment_crossing([0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 1.0, 0.0], [2.0, 3.0, 0.0]);
        assert!(!hit);
        assert_eq!(at, None);
        assert_eq!(creature_report([0.0; 3], 1.0, [-2.0, 0.0, 0.0], [2.0, 0.0, 0.0], None), 1);
        let mut report = WalkHitInfo::new();
        assert_eq!(creature_report([0.0; 3], 1.0, [-2.0, 0.0, 0.0], [2.0, 0.0, 0.0], Some(&mut report)), 2);
        assert_eq!(report.stop, [-1.0, 0.0, 0.0]);
    }
}
