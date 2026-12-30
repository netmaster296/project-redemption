//! An area's rooms and the engine's area-level walkmesh queries (CSWSArea).
//!
//! The queries are written against `Rooms`, so they run the same over an area built from the
//! install (`Area`) and over the game's own CSWSArea in memory.

use tsl_formats::ResRef;
use tsl_formats::bwm::{Vec3, Walkmesh};
use tsl_formats::lyt::Layout;

use crate::geometry::{r, sub, w};
use crate::mesh::{Bad, Checked};
use crate::room::{HitReport, Walk};
use crate::{RoomMesh, SurfaceMaterials};

/// The layout name of a placeholder room, which has no walkmesh (CSWRoom::SetRoomInfo).
const PLACEHOLDER_ROOM: &str = "****";
/// How far above and below a point GetRoom looks for a floor.
const ROOM_REACH: f64 = 1000.0;
/// TestDirectLine gives up after this many rooms.
const MAX_ROOMS_CROSSED: u32 = 100;
/// How close (in x and y) a room's part of a walk must end to the target to have reached it.
const REACHED: f32 = 0.0001;
/// The slack TestDirectLine adds to the height range a walk passes through.
const HEIGHT_SLACK: f32 = 0.1;

/// An area's rooms, in layout order (perimeter edges name rooms by this index).
pub trait Rooms {
    fn count(&self) -> usize;
    /// The room's walkmesh. Every room has one in the engine; it is empty (never hit) for a
    /// placeholder room or a room without a .wok, and None here means the same.
    fn mesh(&self, room: usize) -> Option<RoomMesh<'_>>;
    /// CSWRoom's placeholder flag: its layout name is "****".
    fn is_placeholder(&self, room: usize) -> bool;
}

/// A room of an area built from the install.
#[derive(Clone, Debug)]
pub struct Room {
    pub model: ResRef,
    /// Where the layout places the room's model (unused by the walkmesh).
    pub position: Vec3,
    /// None for a placeholder room or when the room has no walkmesh.
    pub walkmesh: Option<Walkmesh>,
}

impl Room {
    pub fn is_placeholder(&self) -> bool {
        self.model.as_str() == PLACEHOLDER_ROOM
    }
}

#[derive(Clone, Debug)]
pub struct Area {
    pub rooms: Vec<Room>,
    pub materials: SurfaceMaterials,
}

impl Rooms for Area {
    fn count(&self) -> usize {
        self.rooms.len()
    }

    fn mesh(&self, room: usize) -> Option<RoomMesh<'_>> {
        self.room_mesh(room)
    }

    fn is_placeholder(&self, room: usize) -> bool {
        self.rooms.get(room).is_some_and(Room::is_placeholder)
    }
}

/// CSWSArea::TestDirectLine's verdict on a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectLine {
    /// The walk stays on walkable faces all the way (the engine's 1).
    Clear,
    /// `start` is over no room, the walk crosses a perimeter edge with no room (or a
    /// placeholder room) beyond, or it passes through 100 rooms (0).
    OffWalkmesh,
    /// A room cannot place the walk on its walkable faces, or a non-walkable face is in the
    /// way (-1).
    Blocked,
    /// A door or placeable is in the way (-2).
    Object,
    /// A creature is in the way (-3).
    Creature,
}

impl DirectLine {
    /// The engine's return value.
    pub fn engine_code(self) -> i32 {
        match self {
            DirectLine::Clear => 1,
            DirectLine::OffWalkmesh => 0,
            DirectLine::Blocked => -1,
            DirectLine::Object => -2,
            DirectLine::Creature => -3,
        }
    }
}

/// What GetRoom finds: the room, the walk-check face it found there (the face
/// out-parameter, -1 if none), and the new value of the hint out-parameter when the engine
/// writes it (a room found other than through the hint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoundRoom {
    pub room: Option<usize>,
    pub face: i32,
    pub hint: Option<usize>,
}

/// CSWSArea::GetRoom: the first room, trying `hint` first (if it is a room) and
/// then the rest in layout order, with a walk-check face crossed by a vertical segment from
/// 1000 above `point` to 1000 below it; with the topmost such face. The first room that has
/// one wins, not the one whose face is nearest.
///
/// One hit report serves every room tried, as in the engine. The engine then moves the
/// report's point by the room's layout position, which callers discard.
pub fn get_room(rooms: &impl Rooms, point: Vec3, hint: Option<i32>) -> Checked<FoundRoom> {
    let top = [point[0], point[1], r(w(point[2]) + ROOM_REACH)];
    let bottom = [point[0], point[1], r(w(point[2]) - ROOM_REACH)];
    let mut report = HitReport::new();
    let mut found = FoundRoom { room: None, face: -1, hint: None };
    let try_room = |room: usize, report: &mut HitReport| -> Checked<bool> {
        Ok(match rooms.mesh(room) {
            Some(mesh) => mesh.trace_walk_check(top, bottom, report)? != 0,
            None => false,
        })
    };
    let hinted = hint.and_then(|h| usize::try_from(h).ok()).filter(|&h| h < rooms.count());
    if let Some(room) = hinted
        && try_room(room, &mut report)?
    {
        found.room = Some(room);
        found.face = report.face;
        return Ok(found);
    }
    let skip = hint.unwrap_or(-1);
    for room in 0..rooms.count() {
        if room as i64 == skip as i64 {
            continue;
        }
        if try_room(room, &mut report)? {
            found.room = Some(room);
            found.face = report.face;
            found.hint = hint.map(|_| room);
            return Ok(found);
        }
    }
    Ok(found)
}

/// : the
/// index of the first room, in layout order (no hint), whose walk-check faces (with
/// `any_material`, faces of any material) a vertical segment from 1000 above
/// `point` to 1000 below it crosses; -1 if none. One hit report serves every room tried.
pub fn room_index(rooms: &impl Rooms, point: Vec3, any_material: bool) -> Checked<i32> {
    let top = [point[0], point[1], r(w(point[2]) + ROOM_REACH)];
    let bottom = [point[0], point[1], r(w(point[2]) - ROOM_REACH)];
    let mut report = HitReport::new();
    for room in 0..rooms.count() {
        let Some(mesh) = rooms.mesh(room) else { continue };
        let found = if any_material { mesh.trace_any(top, bottom, &mut report)? } else { mesh.trace_walk_check(top, bottom, &mut report)? };
        if found != 0 {
            return Ok(room as i32);
        }
    }
    Ok(-1)
}

/// : the material of the topmost face of any
/// material under (x, y) in the room GetRoom finds for the point, or 0 over
/// no room.
pub fn material_under(rooms: &impl Rooms, point: Vec3) -> Checked<u32> {
    let found = get_room(rooms, point, None)?;
    let Some(room) = found.room else { return Ok(0) };
    match rooms.mesh(room) {
        Some(mesh) => mesh.any_material(point),
        None => Ok(0),
    }
}

/// CSWSArea::ComputeHeight, which CServerExoApp::ComputeHeight calls
/// without a hint: the walkmesh height under `point`, and the room it is in.
///
/// The room is `get_room`'s. With `use_found_face`, the height is that face's plane at
/// (x, y). Without it, the room looks again from z = 1000 down to -1000 (absolute) for the
/// topmost face of any material, and gives -9 if there is none. Over no room: 0. Returned
/// as the engine stores it, a float.
pub fn compute_height(rooms: &impl Rooms, point: Vec3, use_found_face: bool, hint: Option<i32>) -> Checked<(f32, FoundRoom)> {
    let found = get_room(rooms, point, hint)?;
    let Some(room) = found.room else { return Ok((0.0, found)) };
    let Some(mesh) = rooms.mesh(room) else { return Ok((0.0, found)) };
    let height = if use_found_face {
        mesh.height_on_face(usize::try_from(found.face).map_err(|_| Bad)?, point[0], point[1])?
    } else {
        mesh.compute_height(point, false)?
    };
    Ok((height, found))
}

/// CSWSArea::PositionWalkable: whether the topmost walk-check face under (x, y)
/// in the point's room (z from 1000 to -1000) has a material whose surfacemat.2da "Walk" is
/// nonzero; `walk` reads that cell (None where the engine's read would fail).
pub fn position_walkable(rooms: &impl Rooms, point: Vec3, walk: impl Fn(u32) -> Option<i32>) -> Checked<bool> {
    let found = get_room(rooms, point, None)?;
    let Some(room) = found.room else { return Ok(false) };
    let material = match rooms.mesh(room) {
        Some(mesh) => mesh.walk_check_material(point)?,
        None => 0,
    };
    Ok(walk(material).ok_or(Bad)? != 0)
}

/// The parts of TestDirectLine beyond the room meshes' walkable faces, for each room's part of
/// the walk (its start and end, and the height range it passes, already widened by the slack).
pub trait DirectLineObjects {
    /// CSWSRoom::NoNonWalkPolysOnRoom: no non-walkable face of the room in the way. The engine
    /// passes TestDirectLine's hit report on to it.
    fn walls(&mut self, mesh: &RoomMesh, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32) -> Checked<bool> {
        crate::collision::no_non_walk_polys(mesh, start, end, min_z, max_z, radius)
    }
    /// CSWSArea::NoNonWalkPolysDetailed: no door or placeable in the way (asked only when no
    /// wall is).
    fn objects(&mut self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<bool>;
    /// The creature test (asked only when no object is in the way): the walking creature's
    /// skip flag, or CSWSArea::NoCreaturesOnLine.
    fn creatures(&mut self, start: Vec3, end: Vec3) -> Checked<bool>;
}

/// Doors, placeables and creatures all out of the way.
pub struct NoObjects;

impl DirectLineObjects for NoObjects {
    fn objects(&mut self, _: Vec3, _: Vec3, _: f32, _: f32) -> Checked<bool> {
        Ok(true)
    }

    fn creatures(&mut self, _: Vec3, _: Vec3) -> Checked<bool> {
        Ok(true)
    }
}

/// CSWSArea::TestDirectLine, which CServerExoApp::TestDirectLine
/// wraps: whether a creature of `radius` and `height` can walk straight from `start` to
/// `end`, room by room.
///
/// Starting in `start`'s room: clip the walk to the room and follow its walkable faces
/// (`RoomMesh::walk_segment`), then check that no non-walkable face is in the way between
/// the walkmesh heights it passes, widened by 0.1 below and `height` + 0.1 above
/// (`DirectLineObjects::walls`, by default `no_non_walk_polys`), then ask about doors and
/// placeables and then creatures. If the room's part ends within 0.0001 of
/// `end` (x and y, the bounds rounded to float) the walk is clear; otherwise it continues
/// from there in the room beyond the perimeter edge it left by.
///
/// An edge naming a room past the layout's end or a negative transition is treated as an
/// unlinked boundary (`DirectLine::OffWalkmesh`), matching placeholder/open edges safely
/// (e.g., TSLRCM's `wk_904male.wok` transition 8 in 4-room `904mal`/`907mal`).
pub fn test_direct_line(
    rooms: &impl Rooms,
    start: Vec3,
    end: Vec3,
    radius: f32,
    height: f32,
    objects: &mut impl DirectLineObjects,
) -> Checked<DirectLine> {
    let reached = |p: Vec3| {
        let near = |target: f32, v: f32| v >= r(w(target) - w(REACHED)) && v <= r(w(target) + w(REACHED));
        near(end[0], p[0]) && near(end[1], p[1])
    };
    let mut room = get_room(rooms, start, None)?.room;
    let mut position = start;
    let (mut min_z, mut max_z) = (0.0f32, 0.0f32);
    let mut rooms_crossed = 0;
    let mut retried_start_room = false;
    loop {
        let Some(current) = room else { return Ok(DirectLine::OffWalkmesh) };
        let mesh = rooms.mesh(current);
        let walk = match &mesh {
            Some(mesh) => mesh.walk_segment(position, end, min_z, max_z)?,
            None => Walk { placed: false, start: position, end, min_z, max_z, exit_edge: None },
        };
        // `get_room(start)` scans rooms in layout order and retries misses with a fixed `(+0.001, +0.001)`
        // nudge. When `start` sits millimeters across a diagonal room seam on the opposite side of that nudge
        // (e.g. `001ebo` garage `sealed_door1` crossing from `001ebo4` room 2 into `001ebo7` room 11),
        // `get_room` can pick the neighbor room whose `clip_segment` then sees `start -> end` pointing away
        // (`inside = false`). Fall back once to the room whose walkmesh actually places `start -> end`.
        if rooms_crossed == 0 && !walk.placed && !retried_start_room {
            retried_start_room = true;
            let mut alt_room = None;
            let finite_seg = position[0].is_finite() && position[1].is_finite() && end[0].is_finite() && end[1].is_finite();
            let seg_min_x = position[0].min(end[0]);
            let seg_max_x = position[0].max(end[0]);
            let seg_min_y = position[1].min(end[1]);
            let seg_max_y = position[1].max(end[1]);
            for r_idx in 0..rooms.count() {
                if r_idx == current || rooms.is_placeholder(r_idx) {
                    continue;
                }
                if let Some(alt_mesh) = rooms.mesh(r_idx) {
                    if alt_mesh.mesh.aabbs.is_empty() {
                        continue;
                    }
                    if finite_seg
                        && let Ok(root) = alt_mesh.mesh.node(alt_mesh.mesh.aabb_root as i32)
                        && (seg_max_x < root.min[0] - 0.01
                            || seg_min_x > root.max[0] + 0.01
                            || seg_max_y < root.min[1] - 0.01
                            || seg_min_y > root.max[1] + 0.01)
                    {
                        continue;
                    }
                    if alt_mesh.walk_segment(position, end, min_z, max_z)?.placed {
                        alt_room = Some(r_idx);
                        break;
                    }
                }
            }
            if let Some(alt) = alt_room {
                room = Some(alt);
                continue;
            }
        }
        let mut verdict = None;
        if walk.placed {
            min_z = r(w(walk.min_z) - w(HEIGHT_SLACK));
            max_z = r(w(height) + w(HEIGHT_SLACK) + w(walk.max_z));
            let mesh = mesh.as_ref().ok_or(Bad)?;
            let no_walls = objects.walls(mesh, walk.start, walk.end, min_z, max_z, radius)?;
            let no_objects = no_walls && objects.objects(walk.start, walk.end, min_z, max_z)?;
            let no_creatures = no_objects && objects.creatures(walk.start, walk.end)?;
            if !no_walls {
                verdict = Some(DirectLine::Blocked);
            } else if !no_objects {
                verdict = Some(DirectLine::Object);
            } else if !no_creatures {
                verdict = Some(DirectLine::Creature);
            } else if reached(walk.end) {
                verdict = Some(DirectLine::Clear);
            } else {
                let edge = walk.exit_edge.ok_or(Bad)?;
                let beyond = mesh.adjacent_room(edge)?;
                let next = usize::try_from(beyond).ok().filter(|&n| n < rooms.count() && n != current);
                match next {
                    Some(next) if !rooms.is_placeholder(next) => {
                        room = Some(next);
                        position = walk.end;
                    }
                    _ => verdict = Some(DirectLine::OffWalkmesh),
                }
            }
        } else {
            verdict = Some(DirectLine::Blocked);
        }
        // The engine counts rooms after each one, and its limit overrides any verdict.
        if rooms_crossed < MAX_ROOMS_CROSSED {
            rooms_crossed += 1;
        } else {
            return Ok(DirectLine::OffWalkmesh);
        }
        if let Some(verdict) = verdict {
            return Ok(verdict);
        }
    }
}

/// CSWSArea::ClearLineOfSight, the walkmesh part: whether no room has a face that
/// blocks line of sight between `from` and `to`, and the blocking point nearest `from`
/// (rooms tested in layout order; a nearer point from a later room replaces an earlier one).
/// A face only blocks a line passing through it from its front, the side its normal faces.
/// `clear` and `point` are where the objects' test left the engine's verdict and blocking
/// point; the rooms only make it less clear.
pub fn clear_line_of_sight(rooms: &impl Rooms, from: Vec3, to: Vec3, clear: bool, point: Option<Vec3>) -> Checked<(bool, Option<Vec3>)> {
    let mut clear = clear;
    let mut point = point;
    let mut nearest = f32::MAX;
    // writes its out-parameter only when it finds something; the engine passes
    // the same variable for every room.
    let mut last: Vec3 = [0.0; 3];
    for room in 0..rooms.count() {
        if rooms.is_placeholder(room) {
            continue;
        }
        let Some(mesh) = rooms.mesh(room) else { continue };
        let mut report = HitReport::new();
        if mesh.trace_line_of_sight(from, to, &mut report)? == 0 {
            continue;
        }
        last = report.point;
        let d = sub(last, from);
        let (x, y, z) = (w(d[0]), w(d[1]), w(d[2]));
        let distance = r(z * z + (y * y + x * x));
        if distance < nearest {
            nearest = distance;
            point = Some(last);
            clear = false;
        }
    }
    let _ = last;
    Ok((clear, point))
}

impl Area {
    /// The area as CSWSArea loads it: one room per layout room, with the
    /// walkmesh `walkmesh` finds for its model (placeholder rooms are not looked up).
    pub fn new(
        layout: &Layout,
        materials: SurfaceMaterials,
        mut walkmesh: impl FnMut(&ResRef) -> tsl_formats::Result<Option<Walkmesh>>,
    ) -> tsl_formats::Result<Area> {
        let mut rooms = Vec::with_capacity(layout.rooms.len());
        for placement in &layout.rooms {
            let mut room = Room { model: placement.model.clone(), position: placement.position, walkmesh: None };
            if !room.is_placeholder() {
                room.walkmesh = walkmesh(&room.model)?;
            }
            rooms.push(room);
        }
        Ok(Area { rooms, materials })
    }

    /// A room's walkmesh, with the area's material masks.
    pub fn room_mesh(&self, room: usize) -> Option<RoomMesh<'_>> {
        let walkmesh = self.rooms.get(room)?.walkmesh.as_ref()?;
        Some(RoomMesh::new(walkmesh, self.materials.masks))
    }

    pub fn room_at(&self, point: Vec3, hint: Option<i32>) -> Checked<FoundRoom> {
        get_room(self, point, hint)
    }

    pub fn compute_height(&self, point: Vec3, use_found_face: bool, hint: Option<i32>) -> Checked<(f32, FoundRoom)> {
        compute_height(self, point, use_found_face, hint)
    }

    pub fn position_walkable(&self, point: Vec3) -> Checked<bool> {
        position_walkable(self, point, |material| Some(self.materials.walk(material)))
    }

    /// TestDirectLine with every door, placeable and creature out of the way.
    pub fn test_direct_line(&self, start: Vec3, end: Vec3, radius: f32, height: f32) -> Checked<DirectLine> {
        test_direct_line(self, start, end, radius, height, &mut NoObjects)
    }

    /// The rooms' part of ClearLineOfSight, as if no object blocked: Ok() when clear, else
    /// the nearest blocking point.
    pub fn clear_line_of_sight(&self, from: Vec3, to: Vec3) -> Checked<Result<(), Vec3>> {
        let (clear, point) = clear_line_of_sight(self, from, to, true, None)?;
        Ok(if clear { Ok(()) } else { Err(point.ok_or(Bad)?) })
    }
}

#[cfg(test)]
mod tests {
    use super::DirectLine;
    use crate::geometry::tests::close;
    use crate::test_mesh::two_rooms;

    #[test]
    fn rooms_and_heights() {
        let area = two_rooms();
        let room = |p, hint| area.room_at(p, hint).unwrap().room;
        assert_eq!(room([0.5, 0.5, 0.0], None), Some(0));
        assert_eq!(room([6.0, 1.0, 1.0], None), Some(1));
        assert_eq!(room([6.0, 1.0, 1.0], Some(1)), Some(1));
        assert_eq!(room([20.0, 1.0, 0.0], Some(0)), None);
        let (height, found) = area.compute_height([6.0, 1.0, 5.0], true, None).unwrap();
        assert!((height - 1.0).abs() < 1e-6 && found.room == Some(1));
        let (height, _) = area.compute_height([6.0, 1.0, 5.0], false, None).unwrap();
        assert!((height - 1.0).abs() < 1e-6);
        // GetRoom only reaches 1000 above and below the point.
        assert_eq!(area.compute_height([6.0, 1.0, 2000.0], true, None).unwrap().0, 0.0);
        assert_eq!(area.position_walkable([0.5, 0.5, 0.0]), Ok(true));
        assert_eq!(area.position_walkable([2.5, 2.5, 0.0]), Ok(false));
        assert_eq!(area.position_walkable([20.0, 20.0, 0.0]), Ok(false));
    }

    #[test]
    fn direct_lines() {
        let area = two_rooms();
        let test = |start, end| area.test_direct_line(start, end, 0.3, 2.0).unwrap();
        assert_eq!(test([0.5, 0.5, 0.0], [3.5, 0.5, 0.0]), DirectLine::Clear);
        // Into the non-walkable square.
        assert_eq!(test([0.5, 2.5, 0.0], [3.5, 2.5, 0.0]), DirectLine::Blocked);
        // Across into the next room and up the ramp, and back.
        assert_eq!(test([1.0, 0.5, 0.0], [6.0, 0.5, 1.0]), DirectLine::Clear);
        assert_eq!(test([6.5, 1.5, 1.25], [0.5, 0.5, 0.0]), DirectLine::Clear);
        // Back, but cutting the corner of the non-walkable square (at x = 2.5, y = 2.83).
        assert_eq!(test([6.5, 1.5, 1.25], [0.5, 3.5, 0.0]), DirectLine::Blocked);
        // Through the wall.
        assert_eq!(test([5.0, 3.0, 0.5], [7.5, 3.0, 1.75]), DirectLine::Blocked);
        // Off the edge of the room with no room beyond, and from nowhere.
        assert_eq!(test([1.0, 0.5, 0.0], [1.0, -3.0, 0.0]), DirectLine::OffWalkmesh);
        assert_eq!(test([-5.0, -5.0, 0.0], [1.0, 1.0, 0.0]), DirectLine::OffWalkmesh);
        // Through the ramp room and off its far end (x = 8, adjacent_room = -1): OffWalkmesh.
        assert_eq!(test([1.0, 0.5, 0.0], [10.0, 0.5, 0.0]), DirectLine::OffWalkmesh);
        assert_eq!(DirectLine::Blocked.engine_code(), -1);
    }

    #[test]
    fn out_of_range_transition_is_off_walkmesh() {
        use crate::test_mesh::{STONE, materials, room, square};
        use tsl_formats::bwm::{Vec3, Walkmesh};

        let mut tris = Vec::new();
        for x in 0..4 {
            for y in 0..4 {
                tris.extend(square(x as f32, y as f32, |_, _| 0.0, STONE));
            }
        }
        // Emulate TSLRCM wk_904male.wok (transition == 8 in a 1-room layout) and negative < -1.
        let wok = room(&tris, |a: Vec3, b: Vec3| {
            if a[0] == 4.0 && b[0] == 4.0 {
                8
            } else if a[0] == 0.0 && b[0] == 0.0 {
                -5
            } else {
                -1
            }
        });
        let wok = Walkmesh::parse(&wok.write()).unwrap();
        let area = crate::Area {
            rooms: vec![crate::Room { model: tsl_formats::ResRef::new("wk_904male"), position: [0.0; 3], walkmesh: Some(wok) }],
            materials: materials(),
        };
        assert_eq!(area.test_direct_line([2.0, 2.0, 0.0], [6.0, 2.0, 0.0], 0.3, 2.0), Ok(DirectLine::OffWalkmesh));
        assert_eq!(area.test_direct_line([2.0, 2.0, 0.0], [-2.0, 2.0, 0.0], 0.3, 2.0), Ok(DirectLine::OffWalkmesh));
    }

    #[test]
    fn three_room_direct_line_is_clear() {
        use crate::test_mesh::{STONE, materials, room, square};
        use tsl_formats::bwm::{Vec3, Walkmesh};

        let make = |x0: i32, left: i32, right: i32| {
            let mut tris = Vec::new();
            for x in x0..x0 + 4 {
                for y in 0..4 {
                    tris.extend(square(x as f32, y as f32, |_, _| 0.0, STONE));
                }
            }
            let lx = x0 as f32;
            let rx = (x0 + 4) as f32;
            let wok = room(&tris, move |a: Vec3, b: Vec3| {
                if a[0] == lx && b[0] == lx {
                    left
                } else if a[0] == rx && b[0] == rx {
                    right
                } else {
                    -1
                }
            });
            crate::Room {
                model: tsl_formats::ResRef::new("r"),
                position: [0.0; 3],
                walkmesh: Some(Walkmesh::parse(&wok.write()).unwrap()),
            }
        };
        let area = crate::Area {
            rooms: vec![make(0, -1, 1), make(4, 0, 2), make(8, 1, -1)],
            materials: materials(),
        };
        assert_eq!(area.test_direct_line([1.0, 2.0, 0.0], [11.0, 2.0, 0.0], 0.3, 2.0), Ok(DirectLine::Clear));
        assert_eq!(area.test_direct_line([11.0, 2.0, 0.0], [1.0, 2.0, 0.0], 0.3, 2.0), Ok(DirectLine::Clear));
        assert_eq!(area.test_direct_line([1.0, 2.0, 0.0], [14.0, 2.0, 0.0], 0.3, 2.0), Ok(DirectLine::OffWalkmesh));
    }

    #[test]
    fn zero_length_direct_line_on_nonwalk_overhang_is_blocked() {
        use crate::test_mesh::{NONWALK, STONE, materials, room, square};
        use tsl_formats::bwm::Walkmesh;

        let mut tris = Vec::new();
        for x in 0..4 {
            for y in 0..4 {
                tris.extend(square(x as f32, y as f32, |_, _| 0.0, STONE));
            }
        }
        // Place a non-walkable face above the center inside the walkable perimeter.
        tris.extend(square(1.0, 1.0, |_, _| 1.0, NONWALK));
        let wok = Walkmesh::parse(&room(&tris, |_, _| -1).write()).unwrap();
        let area = crate::Area {
            rooms: vec![crate::Room { model: tsl_formats::ResRef::new("overhang"), position: [0.0; 3], walkmesh: Some(wok) }],
            materials: materials(),
        };
        assert_eq!(area.test_direct_line([1.5, 1.5, 1.0], [1.5, 1.5, 1.0], 0.3, 2.0), Ok(DirectLine::Blocked));
    }

    #[test]
    fn lines_of_sight() {
        let area = two_rooms();
        let blocked = area.clear_line_of_sight([5.0, 3.0, 2.5], [7.5, 3.0, 2.5]).unwrap().unwrap_err();
        assert!(close(blocked, [7.0, 3.0, 2.5]), "{blocked:?}");
        assert_eq!(area.clear_line_of_sight([7.5, 3.0, 2.5], [5.0, 3.0, 2.5]), Ok(Ok(())));
        let floor = area.clear_line_of_sight([1.0, 1.0, 5.0], [1.0, 1.0, -5.0]).unwrap().unwrap_err();
        assert!(close(floor, [1.0, 1.0, 0.0]), "{floor:?}");
        assert_eq!(area.clear_line_of_sight([1.0, 1.0, 1.0], [5.5, 3.0, 1.0]), Ok(Ok(())));
        // Ending on the ramp's surface counts as meeting it.
        assert!(area.clear_line_of_sight([1.0, 1.0, 1.0], [6.0, 3.0, 1.0]).unwrap().is_err());
    }
}
