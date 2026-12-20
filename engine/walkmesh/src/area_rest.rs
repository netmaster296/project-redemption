use crate::geometry::{add, circle_crossings, normalize, r, scale, sub, w};
use crate::mesh::Checked;
use crate::safe::{AreaObjects, first_object_by_x};
use crate::statics::LineOfSight;
use crate::{NO_OBJECT, Vec3};

/// The keep-out's box either side of the eye and camera.
const KEEP_OUT_BOX: f64 = 3.0;
/// The pull past the circle's crossing, toward the eye.
const KEEP_OUT_STEP: f32 = 0.001;
/// Taken off the interpolated height.
const KEEP_OUT_DROP: f64 = 0.009_999_999_776_482_582;
/// A guard the engine lacks: each pull moves the camera toward the eye, so the passes end; beyond
/// this many the engine would loop forever and the standalone flow returns what it has.
const KEEP_OUT_PASSES: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraCreature {
    pub position: Vec3,
    pub radius: f32,
    pub camera_radius: f32,
}

/// CServerExoApp::GetCreatureByGameObjectID as the keep-out asks it.
pub trait CameraCreatures {
    fn camera_creature(&self, id: u32) -> Option<CameraCreature>;
}

/// `fld a; fld b; fcompp; test ah, 0x41; jne`: b (st0) is not above a (unordered included):
/// the code keeps b.
fn keep_low(a: f32, b: f32) -> f32 {
    if !(b > a) { b } else { a }
}

/// `fld a; fld b; fcompp; test ah, 5; jp`: b is not below a (unordered included): keeps b.
fn keep_high(a: f32, b: f32) -> f32 {
    if !(b < a) { b } else { a }
}

/// `z * z + (y * y + x * x)` stored as a float.
fn squared_inline(v: Vec3) -> f32 {
    r(w(v[2]) * w(v[2]) + (w(v[1]) * w(v[1]) + w(v[0]) * w(v[0])))
}

/// `(x * x + y * y) + z * z` stored as a float.
fn squared(v: Vec3) -> f32 {
    r(w(v[0]) * w(v[0]) + w(v[1]) * w(v[1]) + w(v[2]) * w(v[2]))
}

fn flat(v: Vec3) -> Vec3 {
    [v[0], v[1], 0.0]
}

/// The creatures gathered: those of the area's x-sorted list from GetFirstObjectIndiceByX(the
/// box's low x) (else the first) to GetFirstObjectIndiceByX(the box's high x) (else the last)
/// that index included even when its x is past the box; the box is the two points' x and y
/// ±3.0; a creature counts with its y in the box and its flat distance from the eye (squared
/// `(x² + y²) + z²` with z 0) strictly above its pathfinding radius squared.
///
/// Then passes over them in that order until a pass moves nothing: a camera whose flat
/// distance to a creature (squared, `z² + (y² + x²)`) is below its camera radius squared is
/// pulled to the crossing of the flattened eye-to-camera segment with the
/// circle: with two crossings, the one whose squared distance from the (unflattened) eye is not
/// above the other's (the second when they tie), with one, that one unless the camera is
/// already there; less 0.001 of the flattened direction. Its height becomes (high - low) ×
/// share - 0.01 + low (low and high the eye's and the camera's heights, share the squared flat
/// distance left over the squared flat distance before the pull), skipped when that distance
/// before was 0 (the pulled camera keeps the crossing's height, 0). With one crossing the height
/// is recomputed whenever this pass has moved the camera, by this creature or an earlier one.
pub fn keep_out_of_creatures<O: AreaObjects + CameraCreatures>(objects: &O, eye: Vec3, camera: Vec3) -> (bool, Vec3) {
    let lo_x = r(w(keep_low(eye[0], camera[0])) - KEEP_OUT_BOX);
    let hi_x = r(w(keep_high(eye[0], camera[0])) + KEEP_OUT_BOX);
    let lo_y = r(w(keep_low(eye[1], camera[1])) - KEEP_OUT_BOX);
    let hi_y = r(w(keep_high(eye[1], camera[1])) + KEEP_OUT_BOX);
    let mut last = objects.count() as i64 - 1;
    if let Some(i) = first_object_by_x(objects, hi_x) {
        last = i as i64;
    }
    let mut first = 0i64;
    if let Some(i) = first_object_by_x(objects, lo_x) {
        first = i as i64;
    }
    let mut near = Vec::new();
    let mut i = first;
    while i <= last {
        if let Some(c) = objects.camera_creature(objects.id(i as usize)) {
            let d = sub(flat(c.position), flat(eye));
            let y = c.position[1];
            // `fld lo; fcompp; test ah, 0x41; jp` and `fld hi; test ah, 1; jne`.
            if lo_y <= y && hi_y >= y && w(squared(d)) > w(c.radius) * w(c.radius) {
                near.push(c);
            }
        }
        i += 1;
    }
    let mut out = camera;
    if near.is_empty() {
        return (false, out);
    }
    let (low_z, high_z) = (keep_low(eye[2], camera[2]), keep_high(eye[2], camera[2]));
    let mut moved = false;
    for _ in 0..KEEP_OUT_PASSES {
        let mut again = false;
        for c in &near {
            let d = sub(flat(c.position), flat(out));
            let radius = c.camera_radius;
            // `fcompp; test ah, 5; jp`: on only when the distance is below.
            if !(w(squared_inline(d)) < w(radius) * w(radius)) {
                continue;
            }
            let (e, o) = (flat(eye), flat(out));
            let step = scale(normalize(sub(o, e)), KEEP_OUT_STEP);
            let (count, points) = circle_crossings(flat(c.position), radius, e, o);
            let (first, second) = (points[0].unwrap_or([0.0; 3]), points[1].unwrap_or([0.0; 3]));
            match count {
                2 => {
                    let to_first = squared(sub(eye, first));
                    let to_second = squared_inline(sub(eye, second));
                    out = if !(to_second > to_first) { sub(second, step) } else { sub(first, step) };
                    moved = true;
                    again = true;
                }
                1 => {
                    if out[0] != first[0] || out[1] != first[1] {
                        out = sub(first, step);
                        moved = true;
                        again = true;
                    }
                }
                _ => continue,
            }
            let whole = squared_inline(sub(e, o));
            // `fcomp 0.0; test ah, 0x44; jnp`: skipped only when equal (NaN goes on).
            if again && whole != 0.0 {
                let left = squared_inline(sub(e, out));
                let share = r(w(left) / w(whole));
                out[2] = r((w(high_z) - w(low_z)) * w(share) - KEEP_OUT_DROP + w(low_z));
            }
        }
        if !again {
            break;
        }
    }
    (moved, out)
}

/// What reads of the area's objects (the x-sorted list /, the server's
/// object array, the triggers', doors' and areas' fields), in the order it reads them.
pub trait LinkedAreaObjects {
    fn count(&self) -> usize;
    /// [index].
    fn id(&self, index: usize) -> u32;
    /// CGameObjectArray::GetGameObject: the object's type byte (+8; 7 trigger, 10 door), None
    /// when no object has the id.
    fn object_type(&mut self, id: u32) -> Option<u8>;
    fn trigger_is_transition(&mut self, id: u32) -> bool;
    /// : the area id the trigger's transition waypoint stands in (0x7f000000 when
    /// it has none).
    fn trigger_target_area_id(&mut self, id: u32) -> u32;
    /// GetGameObject and AsSWSArea of an id: the area's handle, if it is one.
    fn area_by_id(&mut self, id: u32) -> Option<usize>;
    /// The door's CSWSDoor::GetIsLinked.
    fn door_is_linked(&mut self, id: u32) -> bool;
    /// then CSWSObject::GetArea: the area of the object the door leads to.
    fn door_target_area(&mut self, id: u32) -> Option<usize>;
    /// The area's (the module's walk marks the areas it has listed).
    fn area_listed(&mut self, area: usize) -> u32;
    fn set_area_listed(&mut self, area: usize);
}

pub fn linked_areas<O: LinkedAreaObjects + ?Sized>(objects: &mut O, mut out: Option<&mut Vec<u32>>, skip: &[u32]) -> u32 {
    let mut found = 0u32;
    for index in 0..objects.count() {
        let id = objects.id(index);
        let area = match objects.object_type(id) {
            Some(7) => {
                if !objects.trigger_is_transition(id) {
                    continue;
                }
                let target = objects.trigger_target_area_id(id);
                objects.area_by_id(target)
            }
            Some(10) => {
                if !objects.door_is_linked(id) {
                    continue;
                }
                objects.door_target_area(id)
            }
            _ => continue,
        };
        let Some(area) = area else { continue };
        if objects.area_listed(area) != 0 {
            continue;
        }
        if skip.contains(&id) {
            continue;
        }
        if let Some(out) = out.as_deref_mut() {
            if out.len() <= found as usize {
                out.resize(found as usize + 1, 0);
            }
            out[found as usize] = id;
            objects.set_area_listed(area);
        }
        found += 1;
    }
    found
}

/// What GetObstructionFactor asks of the server and the clock.
pub trait ObstructionWorld {
    /// `g_pAppManager->server` is set, it has a module (CServerExoApp::GetModule) and the
    /// module an area (CSWSModule::GetArea): the area the line of sight is asked of.
    fn has_area(&mut self) -> bool;
    /// CSWSArea::ClearLineOfSight(from, to, &point, &id, ignore, ignore2, 0, 0).
    fn clear_line_of_sight(&mut self, from: Vec3, to: Vec3, ignore: u32, ignore2: u32) -> Checked<LineOfSight>;
    /// GetGameObject(id): None when no object has it, else whether it is a
    /// placeable and a door.
    fn blocker(&mut self, id: u32) -> Option<(bool, bool)>;
    /// CExoTimers::GetHighResolutionTimer / 1000 (`__aulldiv`), its low 32 bits: the
    /// wall clock in milliseconds. A slow line of sight changes the answer: the walk stops once
    /// 100 ms have passed since the first reading.
    fn now_ms(&mut self) -> u32;
}

const OBSTRUCTION_UNNAMED: f64 = 0.400_000_005_960_464_5;
const OBSTRUCTION_PLACEABLE: f64 = 0.400_000_005_960_464_5;
const OBSTRUCTION_DOOR: f64 = 0.550_000_011_920_929;
/// The step past each blocker.
const OBSTRUCTION_STEP: f32 = 0.1;
/// The wall-clock budget, ms.
const OBSTRUCTION_BUDGET_MS: u32 = 100;

pub fn obstruction_factor<W: ObstructionWorld + ?Sized>(world: &mut W, from: Vec3, to: Vec3) -> Checked<f32> {
    let start = world.now_ms();
    let mut factor = 0.0f32;
    if to[0] == 0.0 && to[1] == 0.0 && to[2] == 0.0 {
        return Ok(factor);
    }
    if !world.has_area() {
        return Ok(factor);
    }
    let mut blocker = NO_OBJECT;
    let mut ignore = NO_OBJECT;
    let mut point = [0.0f32; 3];
    let mut elapsed = 0u32;
    let mut at = from;
    loop {
        let sight = world.clear_line_of_sight(at, to, ignore, NO_OBJECT)?;
        if let Some(p) = sight.point {
            point = p;
        }
        if let Some(id) = sight.blocker {
            blocker = id;
        }
        if sight.clear || elapsed >= OBSTRUCTION_BUDGET_MS {
            return Ok(factor);
        }
        if blocker == NO_OBJECT {
            factor = r(w(factor) + OBSTRUCTION_UNNAMED);
        } else if let Some((placeable, door)) = world.blocker(blocker) {
            if placeable {
                factor = r(w(factor) + OBSTRUCTION_PLACEABLE);
            }
            if door {
                factor = r(w(factor) + OBSTRUCTION_DOOR);
            }
        }
        // `fcomp 1.0; test ah, 0x41; jne`: on unless above.
        if w(factor) > 1.0 {
            return Ok(1.0);
        }
        at = add(point, scale(normalize(sub(to, point)), OBSTRUCTION_STEP));
        ignore = blocker;
        blocker = NO_OBJECT;
        elapsed = world.now_ms().wrapping_sub(start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe::Creature;

    /// An x-sorted list of camera creatures (and ids with nothing behind them).
    struct Crowd(Vec<(u32, Option<CameraCreature>)>);

    impl AreaObjects for Crowd {
        fn count(&self) -> usize {
            self.0.len()
        }
        fn id(&self, index: usize) -> u32 {
            self.0[index].0
        }
        fn x(&self, id: u32) -> Option<f32> {
            self.0.iter().find(|e| e.0 == id)?.1.map(|c| c.position[0])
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

    impl CameraCreatures for Crowd {
        fn camera_creature(&self, id: u32) -> Option<CameraCreature> {
            self.0.iter().find(|e| e.0 == id)?.1
        }
    }

    fn crowd(creatures: &[CameraCreature]) -> Crowd {
        Crowd(creatures.iter().enumerate().map(|(i, c)| (1 + i as u32, Some(*c))).collect())
    }

    const EYE: Vec3 = [0.0, 0.0, 1.5];
    const CAMERA: Vec3 = [-3.2, 0.0, 1.95];

    #[test]
    fn no_creatures_leave_the_camera() {
        assert_eq!(keep_out_of_creatures(&crowd(&[]), EYE, CAMERA), (false, CAMERA));
    }

    #[test]
    fn a_creature_behind_pulls_the_camera_to_its_near_crossing() {
        let party = CameraCreature { position: [-3.0, 0.1, 0.0], radius: 0.35, camera_radius: 0.4 };
        let (moved, out) = keep_out_of_creatures(&crowd(&[party]), EYE, CAMERA);
        assert!(moved);
        // The circle's crossing nearer the eye, 0.001 toward it, the height by the squared share
        // less 0.01.
        let x = -3.0 + (0.16f32 - 0.01).sqrt() + 0.001;
        assert!((out[0] - x).abs() < 1e-4 && out[1].abs() < 1e-6, "{out:?}");
        let share = (x / 3.2) * (x / 3.2);
        assert!((out[2] - (1.5 + 0.45 * share - 0.01)).abs() < 1e-4, "{out:?}");
        // A second pass finds it outside: the answer is stable.
        let (_, again) = keep_out_of_creatures(&crowd(&[party]), EYE, out);
        assert_eq!(again[0].to_bits(), out[0].to_bits());
    }

    #[test]
    fn creatures_near_the_eye_or_outside_the_box_are_passed_over() {
        // Within its pathfinding radius of the eye (the followed creature): never gathered.
        let me = CameraCreature { position: [0.0, 0.0, 0.0], radius: 0.35, camera_radius: 4.0 };
        assert_eq!(keep_out_of_creatures(&crowd(&[me]), EYE, CAMERA), (false, CAMERA));
        // Beyond the box in y, however wide its circle.
        let wide = CameraCreature { position: [-3.0, 3.5, 0.0], radius: 0.35, camera_radius: 5.0 };
        assert_eq!(keep_out_of_creatures(&crowd(&[wide]), EYE, CAMERA), (false, CAMERA));
        // Exactly on the radius from the eye: the test is strictly above.
        let edge = CameraCreature { position: [-0.5, 0.0, 0.0], radius: 0.5, camera_radius: 4.0 };
        assert_eq!(keep_out_of_creatures(&crowd(&[edge]), EYE, CAMERA), (false, CAMERA));
    }

    #[test]
    fn the_last_index_is_the_first_past_the_box() {
        // The box's high x is 3.0; GetFirstObjectIndiceByX(3.0) is the creature at 4.5, which is
        // gathered though past the box; the one after it is not.
        let eye = [0.0, 0.0, 1.0];
        let camera = [0.0, 1.0, 1.0];
        let past = CameraCreature { position: [4.5, 1.0, 0.0], radius: 0.2, camera_radius: 4.6 };
        let (moved, _) = keep_out_of_creatures(&crowd(&[past]), eye, camera);
        assert!(moved);
        let gone = CameraCreature { position: [5.0, 1.0, 0.0], ..past };
        let list = crowd(&[CameraCreature { position: [3.5, 9.0, 0.0], ..past }, gone]);
        assert_eq!(keep_out_of_creatures(&list, eye, camera), (false, camera));
    }

    #[test]
    fn a_camera_straight_above_the_eye_is_never_pulled() {
        // The flattened segment has no length: finds no crossing (its t is 0/0).
        let eye = [1.0, 1.0, 2.0];
        let c = CameraCreature { position: [1.2, 1.0, 0.0], radius: 0.1, camera_radius: 0.5 };
        let (moved, out) = keep_out_of_creatures(&crowd(&[c]), eye, [1.0, 1.0, 3.0]);
        // From the eye to itself there is no crossing: nothing moves.
        assert_eq!((moved, out), (false, [1.0, 1.0, 3.0]));
    }

    /// Stand-in transitions: (id, type, linked, target area, the area by id).
    #[derive(Default)]
    struct Links {
        list: Vec<u32>,
        types: Vec<(u32, u8)>,
        transition: Vec<u32>,
        trigger_area: Vec<(u32, u32)>,
        areas: Vec<(u32, usize)>,
        door_area: Vec<(u32, usize)>,
        listed: Vec<usize>,
    }

    impl LinkedAreaObjects for Links {
        fn count(&self) -> usize {
            self.list.len()
        }
        fn id(&self, index: usize) -> u32 {
            self.list[index]
        }
        fn object_type(&mut self, id: u32) -> Option<u8> {
            self.types.iter().find(|t| t.0 == id).map(|t| t.1)
        }
        fn trigger_is_transition(&mut self, id: u32) -> bool {
            self.transition.contains(&id)
        }
        fn trigger_target_area_id(&mut self, id: u32) -> u32 {
            self.trigger_area.iter().find(|t| t.0 == id).map_or(NO_OBJECT, |t| t.1)
        }
        fn area_by_id(&mut self, id: u32) -> Option<usize> {
            self.areas.iter().find(|a| a.0 == id).map(|a| a.1)
        }
        fn door_is_linked(&mut self, id: u32) -> bool {
            self.door_area.iter().any(|d| d.0 == id)
        }
        fn door_target_area(&mut self, id: u32) -> Option<usize> {
            self.door_area.iter().find(|d| d.0 == id).map(|d| d.1)
        }
        fn area_listed(&mut self, area: usize) -> u32 {
            u32::from(self.listed.contains(&area))
        }
        fn set_area_listed(&mut self, area: usize) {
            self.listed.push(area);
        }
    }

    #[test]
    fn transitions_count_then_list_their_areas_once() {
        let mut l = Links {
            list: vec![1, 2, 3, 4, 5, 6],
            types: vec![(1, 7), (2, 7), (3, 10), (4, 10), (5, 5), (6, 7)],
            transition: vec![1, 2, 6],
            trigger_area: vec![(1, 100), (2, 100), (6, 0x7f00_0000)],
            areas: vec![(100, 0xa100)],
            door_area: vec![(3, 0xa200), (4, 0xa100)],
            ..Links::default()
        };
        // Counting marks nothing: both triggers into 100 and the door into it count.
        assert_eq!(linked_areas(&mut l, None, &[]), 4);
        assert!(l.listed.is_empty());
        // Writing marks each area as it lists it: the second way into 100 is not listed.
        let mut out = Vec::new();
        assert_eq!(linked_areas(&mut l, Some(&mut out), &[]), 2);
        assert_eq!(out, [1, 3]);
        assert_eq!(l.listed, [0xa100, 0xa200]);
        // The caller's ids are the transitions' own, not the areas'.
        let mut l2 = Links { listed: Vec::new(), ..l };
        assert_eq!(linked_areas(&mut l2, None, &[1, 3]), 2);
    }

    /// A line of sight that meets `walls` then is clear, at a fixed clock.
    struct Walls {
        hits: Vec<(Vec3, Option<u32>)>,
        kinds: Vec<(u32, (bool, bool))>,
        calls: Vec<(Vec3, u32, u32)>,
        clock: Vec<u32>,
    }

    impl ObstructionWorld for Walls {
        fn has_area(&mut self) -> bool {
            true
        }
        fn clear_line_of_sight(&mut self, from: Vec3, _: Vec3, ignore: u32, ignore2: u32) -> Checked<LineOfSight> {
            self.calls.push((from, ignore, ignore2));
            Ok(if self.hits.is_empty() {
                LineOfSight { clear: true, point: None, blocker: None }
            } else {
                let (p, id) = self.hits.remove(0);
                LineOfSight { clear: false, point: Some(p), blocker: id }
            })
        }
        fn blocker(&mut self, id: u32) -> Option<(bool, bool)> {
            self.kinds.iter().find(|k| k.0 == id).map(|k| k.1)
        }
        fn now_ms(&mut self) -> u32 {
            if self.clock.len() > 1 { self.clock.remove(0) } else { self.clock[0] }
        }
    }

    #[test]
    fn obstruction_adds_by_blocker_and_caps_at_one() {
        let mut walls = Walls { hits: vec![([1.0, 0.0, 0.0], None), ([2.0, 0.0, 0.0], Some(7))], kinds: vec![(7, (false, true))], calls: Vec::new(), clock: vec![5] };
        let f = obstruction_factor(&mut walls, [0.0; 3], [5.0, 0.0, 0.0]).unwrap();
        // 0.4 for the wall, 0.55 for the door: 0.95 as floats.
        assert_eq!(f.to_bits(), r(w(r(w(0.0f32) + OBSTRUCTION_UNNAMED)) + OBSTRUCTION_DOOR).to_bits());
        // Each walk restarts 0.1 past the stop point, ignoring the last blocker.
        assert_eq!(walls.calls.len(), 3);
        assert_eq!(walls.calls[1], ([1.1, 0.0, 0.0], NO_OBJECT, NO_OBJECT));
        assert_eq!(walls.calls[2].1, 7);
        // Three walls: 1.2 is above 1.0, the answer is 1.0.
        let mut walls = Walls { hits: vec![([1.0, 0.0, 0.0], None); 3], kinds: Vec::new(), calls: Vec::new(), clock: vec![0] };
        assert_eq!(obstruction_factor(&mut walls, [0.0; 3], [5.0, 0.0, 0.0]).unwrap(), 1.0);
        // An object that is both adds both (0.95, not above 1.0: the walk goes on, then is clear);
        // an id with no object adds nothing.
        let mut walls = Walls { hits: vec![([1.0, 0.0, 0.0], Some(9)), ([2.0, 0.0, 0.0], Some(11))], kinds: vec![(9, (true, true))], calls: Vec::new(), clock: vec![0] };
        let f = obstruction_factor(&mut walls, [0.0; 3], [5.0, 0.0, 0.0]).unwrap();
        assert_eq!(f.to_bits(), r(w(r(w(0.0f32) + OBSTRUCTION_PLACEABLE)) + OBSTRUCTION_DOOR).to_bits());
        assert_eq!(walls.calls.len(), 3);
    }

    #[test]
    fn obstruction_stops_on_the_clock_and_at_the_origin() {
        // A listener at the origin: 0 without a look.
        let mut walls = Walls { hits: vec![([1.0, 0.0, 0.0], None)], kinds: Vec::new(), calls: Vec::new(), clock: vec![0] };
        assert_eq!(obstruction_factor(&mut walls, [3.0; 3], [0.0; 3]).unwrap(), 0.0);
        assert!(walls.calls.is_empty());
        // 100 ms after the start the next blocked look ends the walk (it is still asked).
        let mut walls = Walls { hits: vec![([1.0, 0.0, 0.0], None), ([2.0, 0.0, 0.0], None)], kinds: Vec::new(), calls: Vec::new(), clock: vec![1000, 1100] };
        let f = obstruction_factor(&mut walls, [0.0; 3], [5.0, 0.0, 0.0]).unwrap();
        assert_eq!(f.to_bits(), r(w(0.0f32) + OBSTRUCTION_UNNAMED).to_bits());
        assert_eq!(walls.calls.len(), 2);
    }
}
