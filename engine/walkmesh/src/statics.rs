use crate::collision::WalkHitInfo;
use crate::geometry::{r, w};
use crate::mesh::Checked;
use crate::Vec3;

/// One of the area's static bounding boxes: a door's (around its three walkmeshes) or a
/// placeable's, in area coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticBox {
    pub min: Vec3,
    pub max: Vec3,
    pub id: u32,
}

/// What the tests read of the area's doors and placeables.
pub trait Statics {
    /// The static boxes, in the order AddStaticBoundingBox appended them.
    fn box_count(&self) -> usize;
    fn static_box(&self, index: usize) -> StaticBox;
    /// CGameObjectArray::GetGameObject and the object's AsSWSDoor: None when no object has the
    /// id, Some(None) for one that isn't a door, Some(Some(open state)) for a door (its
    /// which of its walkmeshes it uses).
    fn door(&self, id: u32) -> Option<Option<u8>>;
    /// : whether the object's own walkmesh leaves the walk clear, NoNonWalkPolys on
    /// a placeable's or on a door's for its open state, filling the report when it doesn't. A
    /// missing object, one that is neither, and a door without that walkmesh are in the way.
    #[allow(clippy::too_many_arguments)]
    fn walkmesh_clear(&self, id: u32, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, report: Option<&mut WalkHitInfo>) -> Checked<bool>;
}

/// The walk's extent seen from above, widened by the radius: (low x, low y), (high x, high y),
/// each stored as a float.
fn walk_bounds(start: Vec3, end: Vec3, radius: f32) -> ([f32; 2], [f32; 2]) {
    let low = |a: f32, b: f32| if b > a { a } else { b };
    let high = |a: f32, b: f32| if b > a { b } else { a };
    let lo = [low(start[0], end[0]), low(start[1], end[1])].map(|v| r(w(v) - w(radius)));
    let hi = [high(start[0], end[0]), high(start[1], end[1])].map(|v| r(w(v) + w(radius)));
    (lo, hi)
}

/// Whether a static box lies wholly to one side of the walk's bounds or its heights (the
/// heights not widened). Every comparison is strict and fails on NaN, so a NaN tests the
/// object.
fn outside(b: &StaticBox, lo: [f32; 2], hi: [f32; 2], min_z: f32, max_z: f32) -> bool {
    let beyond = |low: f32, high: f32, b_min: f32, b_max: f32| (b_min > low && b_min > high) || (b_max < high && b_max < low);
    beyond(lo[0], hi[0], b.min[0], b.max[0]) || beyond(lo[1], hi[1], b.min[1], b.max[1]) || beyond(min_z, max_z, b.min[2], b.max[2])
}

/// CSWSArea::NoNonWalkPolysDetailed without its list mode: whether no door or
/// placeable is in the way of a walk from `start` to `end` of `radius`, between the heights.
/// Every static box the walk's bounds touch is tested in order (with `closed_doors_only`, only
/// closed doors and ids with no object), passing over the ids in `ignore`, by the object's own
/// walkmesh; each object in the way is named in the report and the last one is
/// returned. The report is the one each object's NoNonWalkPolys fills.
#[allow(clippy::too_many_arguments)]
pub fn no_non_walk_polys_detailed(
    statics: &impl Statics,
    start: Vec3,
    end: Vec3,
    min_z: f32,
    max_z: f32,
    radius: f32,
    ignore: &[u32],
    mut report: Option<&mut WalkHitInfo>,
    closed_doors_only: bool,
) -> Checked<(bool, Option<u32>)> {
    let (mut clear, mut blocker) = (true, None);
    let count = statics.box_count();
    if count == 0 {
        return Ok((clear, blocker));
    }
    let (lo, hi) = walk_bounds(start, end, radius);
    for index in 0..count {
        let b = statics.static_box(index);
        if closed_doors_only {
            match statics.door(b.id) {
                Some(None) => continue,
                Some(Some(state)) if state != 0 => continue,
                _ => {}
            }
        }
        if outside(&b, lo, hi, min_z, max_z) || ignore.contains(&b.id) {
            continue;
        }
        if !statics.walkmesh_clear(b.id, start, end, min_z, max_z, radius, report.as_deref_mut())? {
            blocker = Some(b.id);
            if let Some(report) = report.as_deref_mut() {
                report.object = b.id;
            }
            clear = false;
        }
    }
    Ok((clear, blocker))
}

/// What the list mode asks of an object in the way:
/// CServerExoApp::GetDoorByGameObjectID and the door's BlockSight. None: no door has the id
/// Some(true): a door whose BlockSight is 0 (doortypes.2da at its appearance, or
/// genericdoors.2da at its generic type when the appearance is 0), seen through.
pub type SeeThrough<'a> = &'a dyn Fn(u32) -> Checked<Option<bool>>;

/// The list mode's look at the object `id` just named in the way: a door seen
/// through joins `ignore` (when there is a list) and the whole test runs again without it, not
/// in list mode, without a report, every object (that verdict, and the last object it names)
/// anything else is in the way. The engine reads the id back from the out-parameter, so
/// OBJECT_INVALID is in the way too.
#[allow(clippy::too_many_arguments)]
fn list_step(
    statics: &impl Statics,
    start: Vec3,
    end: Vec3,
    min_z: f32,
    max_z: f32,
    radius: f32,
    id: u32,
    ignore: Option<&mut Vec<u32>>,
    see_through: SeeThrough,
) -> Checked<(bool, Option<u32>)> {
    if id == crate::NO_OBJECT {
        return Ok((false, None));
    }
    // Without a list the verdict is "in the way" whatever BlockSight says (the engine reads it
    // all the same; nothing comes of it).
    let Some(ignore) = ignore else { return Ok((false, None)) };
    match see_through(id)? {
        Some(true) => {
            ignore.push(id);
            no_non_walk_polys_detailed(statics, start, end, min_z, max_z, radius, ignore, None, false)
        }
        _ => Ok((false, None)),
    }
}

/// CSWSArea::NoNonWalkPolysDetailed whole: without `list` as
/// `no_non_walk_polys_detailed`; with it (the list mode, its argument 1), each object in the
/// way gets the list mode's look (`list_step`) and the walk is clear only if every one is seen
/// through. `ignore` is the caller's list (None: a null one); doors seen through are appended
/// to it as the engine appends them (each door's own pointer, its id at +4). Whether the walk
/// is clear, and the last object named in the out-parameter (the inner tests' too: they share
/// it).
#[allow(clippy::too_many_arguments)]
pub fn no_non_walk_polys_detailed_mode(
    statics: &impl Statics,
    start: Vec3,
    end: Vec3,
    min_z: f32,
    max_z: f32,
    radius: f32,
    mut ignore: Option<&mut Vec<u32>>,
    mut report: Option<&mut WalkHitInfo>,
    closed_doors_only: bool,
    list: Option<SeeThrough>,
) -> Checked<(bool, Option<u32>)> {
    let Some(see_through) = list else {
        let ignore: &[u32] = ignore.as_deref().map_or(&[], |v| v.as_slice());
        return no_non_walk_polys_detailed(statics, start, end, min_z, max_z, radius, ignore, report, closed_doors_only);
    };
    let (mut clear, mut blocker) = (true, None);
    let count = statics.box_count();
    if count == 0 {
        return Ok((clear, blocker));
    }
    let (lo, hi) = walk_bounds(start, end, radius);
    for index in 0..count {
        let b = statics.static_box(index);
        if closed_doors_only {
            match statics.door(b.id) {
                Some(None) => continue,
                Some(Some(state)) if state != 0 => continue,
                _ => {}
            }
        }
        if outside(&b, lo, hi, min_z, max_z) || ignore.as_deref().is_some_and(|v| v.contains(&b.id)) {
            continue;
        }
        if statics.walkmesh_clear(b.id, start, end, min_z, max_z, radius, report.as_deref_mut())? {
            continue;
        }
        blocker = Some(b.id);
        if let Some(report) = report.as_deref_mut() {
            report.object = b.id;
        }
        let (verdict, last) = list_step(statics, start, end, min_z, max_z, radius, b.id, ignore.as_deref_mut(), see_through)?;
        if last.is_some() {
            blocker = last;
        }
        clear &= verdict;
    }
    Ok((clear, blocker))
}

/// NoNonWalkPolysDetailed in its list mode, as ClearLineOfSight runs it (every
/// object, not only closed doors, with a list): see `no_non_walk_polys_detailed_mode`.
#[allow(clippy::too_many_arguments)]
pub fn no_non_walk_polys_listed(
    statics: &impl Statics,
    start: Vec3,
    end: Vec3,
    min_z: f32,
    max_z: f32,
    radius: f32,
    ignore: &mut Vec<u32>,
    report: Option<&mut WalkHitInfo>,
    see_through: SeeThrough,
) -> Checked<(bool, Option<u32>)> {
    no_non_walk_polys_detailed_mode(statics, start, end, min_z, max_z, radius, Some(ignore), report, false, Some(see_through))
}

/// without its list mode: the first door (in box order) in the way of the walk
/// passing over ids with no object, objects that aren't doors and the ids in `ignore`.
#[allow(clippy::too_many_arguments)]
pub fn door_in_the_way(statics: &impl Statics, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, ignore: &[u32]) -> Checked<Option<u32>> {
    let count = statics.box_count();
    if count == 0 {
        return Ok(None);
    }
    let (lo, hi) = walk_bounds(start, end, radius);
    for index in 0..count {
        let b = statics.static_box(index);
        if outside(&b, lo, hi, min_z, max_z) || !matches!(statics.door(b.id), Some(Some(_))) || ignore.contains(&b.id) {
            continue;
        }
        if !statics.walkmesh_clear(b.id, start, end, min_z, max_z, radius, None)? {
            return Ok(Some(b.id));
        }
    }
    Ok(None)
}

/// whole: its answer (1 no door in the way) and the out-parameter's last value.
/// Without `list` the first door in the way answers 0; with it (the list mode) that door gets
/// the list mode's look (`list_step`, with the caller's list, or a list of its own the engine
/// makes and frees when the caller passes none) and its verdict is the answer.
#[allow(clippy::too_many_arguments)]
pub fn door_in_the_way_mode(
    statics: &impl Statics,
    start: Vec3,
    end: Vec3,
    min_z: f32,
    max_z: f32,
    radius: f32,
    ignore: Option<&mut Vec<u32>>,
    list: Option<SeeThrough>,
) -> Checked<(bool, Option<u32>)> {
    let door = door_in_the_way(statics, start, end, min_z, max_z, radius, ignore.as_deref().map_or(&[], |v| v.as_slice()))?;
    let Some(id) = door else { return Ok((true, None)) };
    let Some(see_through) = list else { return Ok((false, Some(id))) };
    let mut own = Vec::new();
    let ignore = ignore.unwrap_or(&mut own);
    let (verdict, last) = list_step(statics, start, end, min_z, max_z, radius, id, Some(ignore), see_through)?;
    Ok((verdict, last.or(Some(id))))
}

/// The radius ClearLineOfSight tests the objects with.
pub const LINE_OF_SIGHT_RADIUS: f32 = f32::from_bits(0x3a83_126f);

/// What CSWSArea::ClearLineOfSight leaves: its answer, the blocking point it wrote
/// (None: left as it was) and the object last named in its out-parameter (None: left alone).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineOfSight {
    pub clear: bool,
    pub point: Option<Vec3>,
    pub blocker: Option<u32>,
}

/// CSWSArea::ClearLineOfSight whole: the doors and placeables first
/// (NoNonWalkPolysDetailed between the ends' heights, 0.001 wide, with a report, ignoring
/// `ignore`: the two ids the caller names that are objects, in its list mode when `list` is
/// given); in the way, the report's stop point is the blocking point, and unless `rooms_always`
/// that is the answer. Then every room's line of sight (tsl-walkmesh's `clear_line_of_sight`:
/// the nearest room hit replaces the point, whatever the objects' point was).
#[allow(clippy::too_many_arguments)]
pub fn clear_line_of_sight_whole(
    rooms: &impl crate::Rooms,
    statics: &impl Statics,
    from: Vec3,
    to: Vec3,
    mut ignore: Vec<u32>,
    list: Option<SeeThrough>,
    rooms_always: bool,
) -> Checked<LineOfSight> {
    // `fcompp; test ah, 0x41; jne`: the end's height is the lower unless it is above.
    let (min_z, max_z) = if to[2] > from[2] { (from[2], to[2]) } else { (to[2], from[2]) };
    let mut report = WalkHitInfo::new();
    let (clear, blocker) =
        no_non_walk_polys_detailed_mode(statics, from, to, min_z, max_z, LINE_OF_SIGHT_RADIUS, Some(&mut ignore), Some(&mut report), false, list)?;
    let mut point = None;
    if !clear {
        point = Some(report.stop);
        if !rooms_always {
            return Ok(LineOfSight { clear, point, blocker });
        }
    }
    let (clear, point) = crate::clear_line_of_sight(rooms, from, to, clear, point)?;
    Ok(LineOfSight { clear, point, blocker })
}

/// CSWCollisionMesh::GetMeshBoundingBox: the box around a walkmesh's vertices in
/// area coordinates (each through LocalToWorld), None for one without vertices.
pub fn mesh_bounding_box(mesh: &crate::MeshRef) -> Option<(Vec3, Vec3)> {
    let mut vertices = mesh.vertices.iter().map(|&v| if mesh.world_space { v } else { mesh.placement.to_world(v) });
    let first = vertices.next()?;
    let (mut min, mut max) = (first, first);
    for v in vertices {
        for i in 0..3 {
            if max[i] < v[i] {
                max[i] = v[i];
            }
            if v[i] < min[i] {
                min[i] = v[i];
            }
        }
    }
    Some((min, max))
}

/// CSWSDoor::GetMeshBoundingBox: the box around a door's three walkmeshes, each
/// placed where the door stands, and whether all three had vertices. A walkmesh without them
/// leaves the box as the one before it left it (the first's: the origin).
pub fn door_bounding_box(meshes: [Option<&crate::MeshRef>; 3]) -> (Vec3, Vec3, bool) {
    let (mut min, mut max) = ([0.0f32; 3], [0.0f32; 3]);
    let (mut own_min, mut own_max) = ([0.0f32; 3], [0.0f32; 3]);
    let mut all = true;
    for (i, mesh) in meshes.into_iter().enumerate() {
        match mesh.and_then(mesh_bounding_box) {
            Some((lo, hi)) => (own_min, own_max) = (lo, hi),
            None => all = false,
        }
        if i == 0 {
            (min, max) = (own_min, own_max);
        } else {
            for k in 0..3 {
                if own_min[k] < min[k] {
                    min[k] = own_min[k];
                }
                if max[k] < own_max[k] {
                    max[k] = own_max[k];
                }
            }
        }
    }
    (min, max, all)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Boxes over objects whose walkmeshes block (`true`) or don't; a door's open state.
    struct Fake(Vec<(StaticBox, Option<Option<u8>>, bool)>);

    impl Statics for Fake {
        fn box_count(&self) -> usize {
            self.0.len()
        }

        fn static_box(&self, index: usize) -> StaticBox {
            self.0[index].0
        }

        fn door(&self, id: u32) -> Option<Option<u8>> {
            self.0.iter().find(|(b, _, _)| b.id == id).and_then(|(_, door, _)| *door)
        }

        fn walkmesh_clear(&self, id: u32, _: Vec3, _: Vec3, _: f32, _: f32, _: f32, report: Option<&mut WalkHitInfo>) -> Checked<bool> {
            let blocks = self.0.iter().any(|(b, _, blocks)| b.id == id && *blocks);
            if blocks && let Some(report) = report {
                report.kind = 1;
            }
            Ok(!blocks)
        }
    }

    fn unit_box(x: f32, id: u32) -> StaticBox {
        StaticBox { min: [x, 0.0, 0.0], max: [x + 1.0, 1.0, 2.0], id }
    }

    #[test]
    fn boxes_the_walk_touches_are_tested_in_order() {
        let (a, b) = ([0.0, 0.5, 0.5], [5.0, 0.5, 0.5]);
        // A placeable in the way at x 2, a door in the way at x 3, a blocker out of reach at x 9.
        let fake = Fake(vec![(unit_box(2.0, 7), Some(None), true), (unit_box(3.0, 8), Some(Some(0)), true), (unit_box(9.0, 9), Some(None), true)]);
        let mut report = WalkHitInfo::new();
        let (clear, last) = no_non_walk_polys_detailed(&fake, a, b, 0.0, 2.0, 0.3, &[], Some(&mut report), false).unwrap();
        assert_eq!((clear, last, report.object), (false, Some(8), 8), "the last one in the way is named");
        // Ignored, or (closed doors only) not a door: clear.
        assert_eq!(no_non_walk_polys_detailed(&fake, a, b, 0.0, 2.0, 0.3, &[7, 8], None, false).unwrap(), (true, None));
        assert_eq!(no_non_walk_polys_detailed(&fake, a, b, 0.0, 2.0, 0.3, &[8], None, true).unwrap(), (true, None));
        // Above the box: clear.
        assert_eq!(no_non_walk_polys_detailed(&fake, a, b, 3.0, 4.0, 0.3, &[], None, false).unwrap(), (true, None));
        // The doors-only version stops at the first door.
        assert_eq!(door_in_the_way(&fake, a, b, 0.0, 2.0, 0.3, &[]).unwrap(), Some(8));
        let open = Fake(vec![(unit_box(3.0, 8), Some(Some(1)), false), (unit_box(4.0, 6), None, true)]);
        assert_eq!(door_in_the_way(&open, a, b, 0.0, 2.0, 0.3, &[]).unwrap(), None, "an id with no object is passed over");
        assert_eq!(no_non_walk_polys_detailed(&open, a, b, 0.0, 2.0, 0.3, &[], None, true).unwrap(), (false, Some(6)), "but not by the detailed test");
    }

    #[test]
    fn list_mode_sees_through_doors_that_dont_block_sight() {
        let (a, b) = ([0.0, 0.5, 0.5], [5.0, 0.5, 0.5]);
        // A see-through door (8) in the way at x 3; a placeable (7) in the way at x 2.
        let fake = Fake(vec![(unit_box(2.0, 7), Some(None), true), (unit_box(3.0, 8), Some(Some(0)), true)]);
        let through = |id: u32| -> Checked<Option<bool>> { Ok((id == 8).then_some(true)) };
        let mut ignore = vec![];
        assert_eq!(no_non_walk_polys_listed(&fake, a, b, 0.0, 2.0, 0.3, &mut ignore, None, &through).unwrap(), (false, Some(7)), "the placeable blocks, and the inner test names it last");
        assert_eq!(ignore, [8]);
        let mut ignore = vec![7];
        assert_eq!(no_non_walk_polys_listed(&fake, a, b, 0.0, 2.0, 0.3, &mut ignore, None, &through).unwrap(), (true, Some(8)), "the door alone: seen through");
        let solid = |_: u32| -> Checked<Option<bool>> { Ok(Some(false)) };
        let mut ignore = vec![7];
        assert_eq!(no_non_walk_polys_listed(&fake, a, b, 0.0, 2.0, 0.3, &mut ignore, None, &solid).unwrap(), (false, Some(8)));
    }

    #[test]
    fn the_list_modes_need_a_list_and_a_door() {
        let (a, b) = ([0.0, 0.5, 0.5], [5.0, 0.5, 0.5]);
        let fake = Fake(vec![(unit_box(3.0, 8), Some(Some(0)), true), (unit_box(4.0, 9), Some(Some(0)), false)]);
        let through = |id: u32| -> Checked<Option<bool>> { Ok((id == 8).then_some(true)) };
        // No list: the see-through door is in the way.
        assert_eq!(no_non_walk_polys_detailed_mode(&fake, a, b, 0.0, 2.0, 0.3, None, None, false, Some(&through)).unwrap(), (false, Some(8)));
        let mut ignore = vec![];
        assert_eq!(no_non_walk_polys_detailed_mode(&fake, a, b, 0.0, 2.0, 0.3, Some(&mut ignore), None, false, Some(&through)).unwrap(), (true, Some(8)));
        assert_eq!(ignore, [8]);
        // : its own list when the caller has none.
        assert_eq!(door_in_the_way_mode(&fake, a, b, 0.0, 2.0, 0.3, None, Some(&through)).unwrap(), (true, Some(8)));
        assert_eq!(door_in_the_way_mode(&fake, a, b, 0.0, 2.0, 0.3, None, None).unwrap(), (false, Some(8)));
        let solid = |_: u32| -> Checked<Option<bool>> { Ok(Some(false)) };
        let mut ignore = vec![];
        assert_eq!(door_in_the_way_mode(&fake, a, b, 0.0, 2.0, 0.3, Some(&mut ignore), Some(&solid)).unwrap(), (false, Some(8)));
        assert!(ignore.is_empty());
    }

    #[test]
    fn a_door_box_needs_all_three_walkmeshes() {
        let mesh = crate::test_mesh::room(&crate::test_mesh::square(0.0, 0.0, |_, _| 0.0, crate::test_mesh::NONWALK), |_, _| -1);
        // An object's walkmesh (not in area coordinates), stood at x 10.
        let placement = crate::Placement { position: [10.0, 0.0, 0.0], offset: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] };
        let view = crate::MeshRef { world_space: false, ..crate::MeshRef::from(&mesh).placed(placement) };
        assert_eq!(mesh_bounding_box(&view), Some(([10.0, 0.0, 0.0], [11.0, 1.0, 0.0])));
        assert_eq!(door_bounding_box([Some(&view), Some(&view), Some(&view)]), ([10.0, 0.0, 0.0], [11.0, 1.0, 0.0], true));
        assert!(!door_bounding_box([Some(&view), None, Some(&view)]).2);
    }
}
