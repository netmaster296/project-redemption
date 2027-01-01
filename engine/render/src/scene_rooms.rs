//! Which rooms and Gobs the game's per-frame scene update keeps for the frame (
//! section 14, "The frame's room set"). Scene::virtual method runs before
//! every draw; in an area with rooms it
//!
//! A Gob in none of the listed rooms is never drawn (its visible byte, Gob, is set to 1
//! and it stays in no list), and neither are the static parts and emitters of an unlisted room:
//! that is the.vis doing its work. redemption applies the room set (`Scene::instance_culled`); the
//! frustum planes it leaves to the GPU's clipping (a plane test can only drop what the picture
//! clips anyway), but the plane tests are here, bit for bit.

use glam::{Quat, Vec3};

use crate::gob_lights::{RoomBox, filed_rooms};
use crate::room_gob::{V, add, rotate};

/// A frustum plane (normal x, y, z, then d), the camera's list.
pub type Plane = [f32; 4];

/// Model class word bits the update reads.
pub const CLASS_TILE: u16 = 0x2;
pub const CLASS_CHARACTER: u16 = 0x4;
pub const CLASS_LIGHTSABER: u16 = 0x10;
pub const CLASS_FLYER: u16 = 0x40;
/// files a Gob with this bit set in every room (the box test is skipped).
pub const CLASS_FILE_EVERYWHERE: u16 = 0x100;

/// : the signed distance of the box corner nearest the inside of the plane, which is
/// positive only when the whole box is outside (planes face out). The box's min corner is taken
/// where the normal component is positive (`param_3[i] <= 0` picks the max), `dotProd` rounds
/// its sum to a float and the plane's d is added to that and rounded again. x87 sums are f64
/// here.
pub fn box_plane_distance(min: [f32; 3], max: [f32; 3], plane: Plane) -> f32 {
    let pick = |n: f32, lo: f32, hi: f32| if n <= 0.0 { hi } else { lo };
    let c = [pick(plane[0], min[0], max[0]), pick(plane[1], min[1], max[1]), pick(plane[2], min[2], max[2])];
    // dotProd: x·x + y·y + z·z in extended precision, stored as a float.
    let dot = (plane[0] as f64 * c[0] as f64 + plane[1] as f64 * c[1] as f64 + plane[2] as f64 * c[2] as f64) as f32;
    (dot as f64 + plane[3] as f64) as f32
}

/// : the plane's signed distance of a sphere's centre less its radius
/// (`n.z*c.z + n.y*c.y + n.x*c.x + d - r`, the x87 order: x first), positive when the whole
/// sphere is outside; stored as a float.
pub fn sphere_plane_distance(centre: [f32; 3], radius: f32, plane: Plane) -> f32 {
    let s = plane[0] as f64 * centre[0] as f64 + plane[3] as f64;
    let s = s + plane[1] as f64 * centre[1] as f64;
    let s = s + plane[2] as f64 * centre[2] as f64;
    (s - radius as f64) as f32
}

pub fn box_culled(min: [f32; 3], max: [f32; 3], planes: &[Plane]) -> bool {
    planes.iter().any(|&p| box_plane_distance(min, max, p) > 0.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartKept {
    /// : `(i + start) % n`, the plane's index.
    Plane,
    Count,
}

pub fn box_culled_from(min: [f32; 3], max: [f32; 3], planes: &[Plane], start: &mut i32, kept: StartKept) -> bool {
    let n = planes.len() as i32;
    for i in 0..n {
        let k = (i + *start) % n;
        if box_plane_distance(min, max, planes[k as usize]) > 0.0 {
            *start = match kept {
                StartKept::Plane => k,
                StartKept::Count => i,
            };
            return true;
        }
    }
    false
}

pub fn sphere_culled(centre: [f32; 3], radius: f32, planes: &[Plane]) -> bool {
    planes.iter().any(|&p| sphere_plane_distance(centre, radius, p) > 0.0)
}

/// for a Gob: 1 ("skip it") when its in-view byte is already set this frame, else
/// whether a plane puts its sphere (centre = position + the sphere's centre turned by the
/// orientation, radius internal field) wholly outside., which would skip the plane
/// tests, is never written (bss).
pub fn gob_skipped(in_view: bool, centre: [f32; 3], radius: f32, planes: &[Plane]) -> bool {
    in_view || planes.iter().any(|&p| sphere_plane_distance(centre, radius, p) > 0.0)
}

pub fn room_list(current: Option<usize>, visible: &[Vec<usize>], background: &[bool], boxes3: &[([f32; 3], [f32; 3])], planes: &[Plane]) -> Vec<usize> {
    let count = boxes3.len();
    let Some(cur) = current.filter(|&c| c < count) else { return (0..count).collect() };
    let mut out = vec![cur];
    for &v in visible.get(cur).into_iter().flatten() {
        if v >= count {
            continue;
        }
        let kept = background.get(v).copied().unwrap_or(false) || !box_culled(boxes3[v].0, boxes3[v].1, planes);
        if kept {
            out.push(v);
        }
    }
    out
}

/// The same list for a scene that tests no planes (redemption): as `room_list` over an empty
/// plane set, as a per-room flag.
pub fn listed_rooms(current: Option<usize>, visible: &[Vec<usize>], count: usize) -> Vec<bool> {
    let boxes = vec![([0.0; 3], [0.0; 3]); count];
    let bg = vec![false; count];
    let mut on = vec![false; count];
    for r in room_list(current, visible, &bg, &boxes, &[]) {
        on[r] = true;
    }
    on
}

pub const DEFAULT_BOX: ([f32; 3], [f32; 3]) = ([0.0; 3], [1.0; 3]);

pub fn gob_filing_point(class: u16, position: Vec3, orientation: Quat, bounds: ([f32; 3], [f32; 3])) -> [f32; 3] {
    if class & CLASS_CHARACTER != 0 {
        return position.to_array();
    }
    let sum = |i: usize| (bounds.0[i] as f64 + bounds.1[i] as f64) as f32;
    let half = (1.0f32 / 2.0f32) as f64;
    let centre: V = [(sum(0) as f64 * half) as f32 as f64, (sum(1) as f64 * half) as f32 as f64, (sum(2) as f64 * half) as f32 as f64];
    let at = add(rotate(orientation, centre), [position.x as f64, position.y as f64, position.z as f64]);
    [at[0] as f32, at[1] as f32, at[2] as f32]
}

/// rooms for a Gob: none when it is filed nowhere (the class bit `CLASS_FILE_EVERYWHERE`
/// files it in every room), else every room whose box holds the point's x and y, else every room.
/// (the engine appends the Gob to each room's list and sets; a Gob in two rooms' lists
/// is walked once, skipping it the second time.)
pub fn gob_rooms(class: u16, point: [f32; 3], boxes: &[RoomBox]) -> Vec<usize> {
    if class & CLASS_FILE_EVERYWHERE != 0 {
        return (0..boxes.len()).collect();
    }
    filed_rooms(boxes, point[0], point[1])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GobList {
    /// Not drawn: Gob is set to 1 and no list gets it.
    None,
    /// drawn by Scene::virtual method right after the main list, sorted the same way:
    /// Gobs whose byte is set.
    Second,
    /// which Scene::virtual method draws into the stencil's bit 1 (colour mask off) at
    /// the end of the frame: a Gob with set or a tile model (class bit 2).
    Stencil,
    /// drawn by Scene::virtual method after the particles: lightsaber models (class
    /// bit 0x10).
    Saber,
    Main,
}

/// The facts the list choice reads for a Gob with a model.
#[derive(Clone, Copy, Debug, Default)]
pub struct GobFacts {
    /// Model.
    pub class: u16,
    /// Gob, set by `EnableInViewVolume` during this frame's walk.
    pub in_view: bool,
    pub kept_out_of_view: bool,
    pub second_pass: bool,
    /// Gob.
    pub stencil: bool,
}

pub fn gob_list(rooms_mode: bool, f: GobFacts) -> GobList {
    if !rooms_mode {
        return GobList::Main;
    }
    if !(f.in_view || f.class & CLASS_FLYER != 0 || f.kept_out_of_view) {
        return GobList::None;
    }
    if f.second_pass {
        GobList::Second
    } else if f.stencil || f.class & CLASS_TILE != 0 {
        GobList::Stencil
    } else if f.class & CLASS_LIGHTSABER != 0 {
        GobList::Saber
    } else {
        GobList::Main
    }
}

/// last-but-one loop: a Gob's emitter that a plane culls still joins the frame's
/// emitter list when the upper-cased name of its Gob's model contains "BAODUR".
pub fn filed_emitter_kept(culled: bool, model_name: &str) -> bool {
    !culled || model_name.to_ascii_uppercase().contains("BAODUR")
}

/// (0x3d23d70a): a Gob whose diameter over its distance is at most this is small
/// enough for the line-of-sight test of.
pub const OCCLUSION_RATIO: f32 = 0.04;
/// (0x3ea8f5c3): seconds between two of those tests.
pub const OCCLUSION_PERIOD: f32 = 0.33;

/// Gob (the timer) and (the visible byte, `Gob::Gob` leaves it for the first test).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Occlusion {
    pub timer: f32,
    pub visible: bool,
}

impl Default for Occlusion {
    /// Gob::Gob's: the visible byte 1, the timer 0.
    fn default() -> Occlusion {
        Occlusion { timer: 0.0, visible: true }
    }
}

/// What reads of a Gob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightGob {
    pub class: Option<u16>,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub centre: [f32; 3],
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rooms_only: u32,
    pub materials: u32,
    pub sweep: u32,
}

#[allow(clippy::too_many_arguments)]
pub fn occlusion_step(
    on: bool,
    state: &mut Occlusion,
    gob: &SightGob,
    camera: [f32; 3],
    dt: f32,
    snap: bool,
    occluded: &mut u32,
    kept_out_of_view: impl FnOnce() -> bool,
    blocked: impl FnOnce(&Sight) -> bool,
) -> bool {
    use crate::aur_math::{add, magnitude, rotate, sub};
    if !on {
        return true;
    }
    let flyer = gob.class.is_some_and(|c| c & CLASS_FLYER != 0);
    if flyer || kept_out_of_view() {
        return true;
    }
    let distance = magnitude(sub(camera, gob.position));
    let ratio = (f64::from(gob.radius) + f64::from(gob.radius)) / f64::from(distance);
    if f64::from(OCCLUSION_RATIO) < ratio {
        state.timer = 0.0;
        state.visible = true;
        return true;
    }
    state.timer = (f64::from(state.timer) + f64::from(dt)) as f32;
    if OCCLUSION_PERIOD < state.timer {
        state.timer = 0.0;
        let to = add(gob.position, rotate(gob.orientation, gob.centre, snap));
        let sight = Sight { from: camera, to, rooms_only: 1, materials: 0xbfff_ffff, sweep: 0 };
        state.visible = !blocked(&sight);
    }
    if !state.visible {
        *occluded = occluded.wrapping_add(1);
    }
    state.visible
}

/// the scene's first draw: every emitter of every room's list
/// and of the scene's emitter list is updated 100 times by 0.1 s, a whole 10 s of
/// particles before the first picture.
pub const WARM_UP_STEPS: u32 = 100;
pub const WARM_UP_STEP: f32 = 0.1;

impl crate::scene::Scene {
    /// The rooms (layout indices) would walk this frame, as per-room flags: all of
    /// them without a.vis, else the current room and the rooms its.vis lists.
    pub fn listed_rooms(&self) -> Vec<bool> {
        let r = &self.light_rooms;
        listed_rooms(self.current_light_room(), &r.visible, r.rooms.len())
    }

    /// Where each instance's room comes in the walk (the order lists the rooms, which
    /// is the order queues their meshes in): the current room first, then its.vis
    /// rooms in the list's order. Other instances, and every instance of a scene with no.vis
    /// keep their own index (the layout order the rooms were added in).
    pub fn walk_ranks(&self) -> Vec<u32> {
        let mut rank: Vec<u32> = (0..self.instances.len() as u32).collect();
        let r = &self.light_rooms;
        let Some(cur) = self.current_light_room().filter(|_| r.has_vis && self.shadow_focus.is_some()) else { return rank };
        let none = vec![false; r.rooms.len()];
        let boxes = vec![([0.0; 3], [0.0; 3]); r.rooms.len()];
        for (place, room) in room_list(Some(cur), &r.visible, &none, &boxes, &[]).into_iter().enumerate() {
            if let Some(slot) = r.rooms.get(room).and_then(|&i| rank.get_mut(i)) {
                *slot = place as u32;
            }
        }
        rank
    }

    /// The instance a Gob's draw belongs to: the top of its attachments.
    pub(crate) fn top_instance(&self, mut i: usize) -> usize {
        for _ in 0..64 {
            match self.instances.get(i).and_then(|inst| inst.attach) {
                Some((parent, _)) => i = parent,
                None => break,
            }
        }
        i
    }

    /// True when `i` or any ancestor along its `attach` chain is `hidden` or `unrendered`.
    /// Prevents an attached child (such as a lightsaber or head) from rendering detached in
    /// mid-air if its owner creature was hidden by `hide_object` / `player_redraw`.
    pub(crate) fn instance_effectively_hidden(&self, mut i: usize) -> bool {
        for _ in 0..64 {
            let Some(inst) = self.instances.get(i) else {
                return true;
            };
            if inst.hidden || inst.unrendered {
                return true;
            }
            match inst.attach {
                Some((parent, _)) => i = parent,
                None => return false,
            }
        }
        false
    }

    /// Whether the frame's update leaves an instance out of every list: a room whose layout
    /// index is not in the listed rooms (its static parts are never queued, its emitters never
    /// reach the emitter list), or any other Gob none of whose filing rooms is listed (an
    /// attached Gob follows the Gob it hangs on). Everything stays when the scene has no.vis, and
    /// when it has no focus creature: the game's current room is the player's, so a free camera
    /// (`redemption MODULE`, no player) would otherwise see only room 0's.vis list.
    pub fn instance_culled(&self, instance: usize) -> bool {
        self.part_culled(instance, false)
    }

    /// Whether a mesh/emitter/light part is left out of the frame's draw lists by `.vis` culling.
    ///
    /// For `ObjectKind::Room`, static room parts (`!is_object`) are queued only when their room is
    /// in the `.vis` list (`on[room]`). Room Gob parts (`is_object == true`, the `<model>a` subtree)
    /// carry `CLASS_FILE_EVERYWHERE (0x100)` set by `Scene::virtual method`, so
    /// files the room Gob into every room's Gob list: isolated `.vis` skybox/backdrop
    /// rooms (such as `003EBOq` stars/hyperspace, `103perq`, `301narn`, etc.) are drawn whenever any
    /// room is listed.
    pub fn part_culled(&self, instance: usize, is_object: bool) -> bool {
        use crate::area::ObjectKind;
        let r = &self.light_rooms;
        if !r.has_vis || r.rooms.is_empty() || self.shadow_focus.is_none() {
            return false;
        }
        let top = self.top_instance(instance);
        let Some(inst) = self.instances.get(top) else { return false };
        let on = self.listed_rooms();
        if inst.placed.kind == ObjectKind::Room {
            if is_object {
                return !on.into_iter().any(|v| v);
            }
            return r.rooms.iter().position(|&i| i == top).is_some_and(|room| !on[room]);
        }
        if inst.force_visible {
            return false;
        }
        let (_, rotation, translation) = inst.base.to_scale_rotation_translation();
        let class = crate::gobhits::class_word(&inst.model);
        if class & CLASS_FLYER != 0 {
            // gob_list: a flyer model (class bit 0x40) is listed whether or not a room put it in view.
            return false;
        }
        let point = gob_filing_point(class, translation, rotation, DEFAULT_BOX);
        let in_filed = gob_rooms(class, point, &r.boxes).into_iter().any(|room| on[room]);
        if in_filed {
            return false;
        }
        // Wall-mounted placeables & flush doors (e.g. `201tel` Hangar 2 `plc_lockerlg` lockers
        // flush against the airlock north wall, or `207tel` `pr_tel_ring_dr` `DOR_TEL14` flush in
        // the north Cantina wall) can have `DEFAULT_BOX`'s (+0.5,+0.5,+0.5) center pushed behind
        // the wall into an adjacent unlisted room; also test their real world position & actual
        // mesh bounding sphere center so room-edge lockers/consoles/doors never vanish!
        if matches!(inst.placed.kind, ObjectKind::Placeable | ObjectKind::Door) {
            let at_pos = gob_rooms(class, translation.to_array(), &r.boxes)
                .into_iter()
                .any(|room| on[room]);
            if at_pos {
                return false;
            }
            let real_center = (translation + rotation * (inst.gob.sphere.0 * inst.scale)).to_array();
            if gob_rooms(class, real_center, &r.boxes).into_iter().any(|room| on[room]) {
                return false;
            }
        }
        true
    }

    /// Whether a specific model node (emitter or light) of `instance` is `.vis`-culled: a room's
    /// `<model>a` Gob subtree follows `CLASS_FILE_EVERYWHERE`, while static room nodes follow
    /// the room's `.vis` entry.
    pub fn node_culled(&self, instance: usize, node: Option<usize>) -> bool {
        use crate::area::ObjectKind;
        let is_room_gob = self.instances.get(instance).is_some_and(|inst| {
            inst.placed.kind == ObjectKind::Room
                && node.is_some_and(|n| inst.gob.tree.get(n).copied().unwrap_or(false))
        });
        self.part_culled(instance, is_room_gob)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(x: f32) -> u32 {
        x.to_bits()
    }

    /// reads the box's min where the normal is positive and its max where it is
    /// not: a plane facing +x only sees
    /// the min x; one facing -x the max x; a zero component counts as "not positive".
    #[test]
    fn the_box_plane_distance_takes_the_inner_corner() {
        let (min, max) = ([-1.0, -2.0, -3.0], [4.0, 5.0, 6.0]);
        // x >= 10 is outside: plane (1,0,0,-10): min.x - 10 = -11 (inside), a box past it is +.
        assert_eq!(box_plane_distance(min, max, [1.0, 0.0, 0.0, -10.0]), -11.0);
        assert_eq!(box_plane_distance([11.0, 0.0, 0.0], [12.0, 1.0, 1.0], [1.0, 0.0, 0.0, -10.0]), 1.0);
        // facing -x: the max x counts: -4 + 3 = -1 (the plane at x = -3 cuts the box)
        assert_eq!(box_plane_distance(min, max, [-1.0, 0.0, 0.0, 3.0]), -1.0);
        // a zero normal component takes the max: with (0, 1, 0, 0) y uses min = -2; (0, 0, 0, 7) is 7 whatever the box
        assert_eq!(box_plane_distance(min, max, [0.0, 1.0, 0.0, 0.0]), -2.0);
        assert_eq!(box_plane_distance(min, max, [0.0, 0.0, 0.0, 7.0]), 7.0);
        // dotProd rounds to a float before d is added: 2^24 + 1 is lost in the product
        let big = box_plane_distance([16777216.0, 0.0, 0.0], [16777216.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(bits(big), bits(16777216.0));
        let sum = box_plane_distance([0.1, 0.0, 0.0], [0.1, 0.0, 0.0], [1.0, 0.0, 0.0, 0.2]);
        assert_eq!(bits(sum), bits((0.1f32 as f64 + 0.2f32 as f64) as f32));
    }

    /// adds x, y, z in that order and
    /// takes the radius off the float-rounded... the whole sum in extended precision.
    #[test]
    fn the_sphere_plane_distance_is_centre_dot_normal_plus_d_less_radius() {
        assert_eq!(sphere_plane_distance([3.0, 4.0, 5.0], 2.0, [0.0, 1.0, 0.0, -1.0]), 1.0);
        assert_eq!(sphere_plane_distance([3.0, 4.0, 5.0], 2.0, [1.0, 0.0, 0.0, -6.0]), -5.0);
        // wholly outside a plane (> 0) against touching (== 0) and straddling (< 0)
        let p = [0.0, 0.0, 1.0, 0.0];
        assert!(sphere_plane_distance([0.0, 0.0, 3.0], 1.0, p) > 0.0);
        assert_eq!(sphere_plane_distance([0.0, 0.0, 1.0], 1.0, p), 0.0);
        assert!(sphere_plane_distance([0.0, 0.0, 0.5], 1.0, p) < 0.0);
        assert!(!gob_skipped(false, [0.0, 0.0, 1.0], 1.0, &[p]), "touching is kept");
        assert!(gob_skipped(false, [0.0, 0.0, 3.0], 1.0, &[p]));
        assert!(gob_skipped(true, [0.0, 0.0, 0.0], 1.0, &[p]), "a Gob already in view this frame is skipped");
    }

    fn rooms3(n: usize) -> Vec<([f32; 3], [f32; 3])> {
        (0..n).map(|i| ([i as f32 * 10.0, 0.0, 0.0], [i as f32 * 10.0 + 9.0, 9.0, 3.0])).collect()
    }

    /// : no current room (or no.vis) walks every room in scene order; otherwise the
    /// current room is first, then its list's rooms in the list's order, a room with its box
    /// wholly outside a plane dropped unless it is background geometry.
    #[test]
    fn the_room_list_is_the_current_room_then_its_vis_list() {
        let visible = vec![vec![2, 1], vec![0], vec![0, 3], vec![2]];
        let bg = vec![false; 4];
        let boxes = rooms3(4);
        assert_eq!(room_list(None, &visible, &bg, &boxes, &[]), [0, 1, 2, 3]);
        assert_eq!(room_list(Some(0), &visible, &bg, &boxes, &[]), [0, 2, 1]);
        assert_eq!(room_list(Some(2), &visible, &bg, &boxes, &[]), [2, 0, 3]);
        assert_eq!(room_list(Some(9), &visible, &bg, &boxes, &[]), [0, 1, 2, 3], "a current room that is not a scene room means all");
        // a plane x >= 15 outside: room 2 (x 20..29) and room 3 are wholly outside, room 1 (10..19) straddles
        let plane = [1.0, 0.0, 0.0, -15.0];
        assert_eq!(room_list(Some(0), &visible, &bg, &boxes, &[plane]), [0, 1]);
        // the current room is never tested, a background room never either
        assert_eq!(room_list(Some(3), &visible, &bg, &boxes, &[plane]), [3]);
        let bg2 = vec![false, false, true, false];
        assert_eq!(room_list(Some(0), &visible, &bg2, &boxes, &[plane]), [0, 2, 1]);
        assert_eq!(listed_rooms(Some(0), &visible, 4), [true, true, true, false]);
        assert_eq!(listed_rooms(None, &visible, 4), [true; 4]);
    }

    /// : a character is filed at its position; any other Gob at its position plus
    /// its box centre turned by its orientation (the box is (0,0,0)..(1,1,1) until
    /// GetBoundingBox grows it); the class bit 0x100 files it everywhere; a point outside every
    /// room box files it in all rooms.
    #[test]
    fn a_gob_is_filed_by_its_centre() {
        let q90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let at = Vec3::new(10.0, 20.0, 1.0);
        assert_eq!(gob_filing_point(CLASS_CHARACTER, at, q90, DEFAULT_BOX), [10.0, 20.0, 1.0]);
        assert_eq!(gob_filing_point(0, at, Quat::IDENTITY, DEFAULT_BOX), [10.5, 20.5, 1.5]);
        let turned = gob_filing_point(0, at, q90, DEFAULT_BOX);
        assert!((turned[0] - 9.5).abs() < 1e-5 && (turned[1] - 20.5).abs() < 1e-5 && (turned[2] - 1.5).abs() < 1e-5, "{turned:?}");
        let boxes = [RoomBox { min: [0.0, 0.0], max: [10.0, 10.0] }, RoomBox { min: [10.0, 0.0], max: [20.0, 10.0] }, RoomBox::EMPTY];
        assert_eq!(gob_rooms(0, [10.0, 5.0, 0.0], &boxes), [0, 1], "both boxes hold x = 10 (min <= p <= max)");
        assert_eq!(gob_rooms(0, [5.0, 5.0, 0.0], &boxes), [0]);
        assert_eq!(gob_rooms(0, [50.0, 5.0, 0.0], &boxes), [0, 1, 2], "in no box: every room");
        assert_eq!(gob_rooms(CLASS_FILE_EVERYWHERE, [5.0, 5.0, 0.0], &boxes), [0, 1, 2]);
    }

    #[test]
    fn the_gob_lists_follow_the_updates_tail() {
        let base = GobFacts::default();
        let in_view = GobFacts { in_view: true, ..base };
        // no rooms: everything is in the main list, whatever the flags
        assert_eq!(gob_list(false, base), GobList::Main);
        assert_eq!(gob_list(false, GobFacts { class: CLASS_LIGHTSABER, ..base }), GobList::Main);
        // rooms: out of view and not a flyer: no list
        assert_eq!(gob_list(true, base), GobList::None);
        assert_eq!(gob_list(true, GobFacts { class: CLASS_CHARACTER, ..base }), GobList::None);
        assert_eq!(gob_list(true, GobFacts { class: CLASS_FLYER, ..base }), GobList::Main);
        assert_eq!(gob_list(true, GobFacts { kept_out_of_view: true, ..base }), GobList::Main);
        assert_eq!(gob_list(true, in_view), GobList::Main);
        assert_eq!(gob_list(true, GobFacts { class: CLASS_LIGHTSABER, ..in_view }), GobList::Saber);
        assert_eq!(gob_list(true, GobFacts { class: CLASS_TILE, ..in_view }), GobList::Stencil);
        assert_eq!(gob_list(true, GobFacts { stencil: true, ..in_view }), GobList::Stencil);
        // first, then the stencil list before the saber list
        assert_eq!(gob_list(true, GobFacts { second_pass: true, stencil: true, ..in_view }), GobList::Second);
        assert_eq!(gob_list(true, GobFacts { class: CLASS_LIGHTSABER | CLASS_TILE, ..in_view }), GobList::Stencil);
    }

    /// : big Gobs are always drawn; a small one is tested once
    /// the timer passes 0.33 s and keeps the answer between tests; each frame it stays hidden
    /// counts.
    #[test]
    fn a_small_gob_is_line_of_sight_tested_every_third_of_a_second() {
        assert_eq!(OCCLUSION_RATIO.to_bits(), 0x3d23d70a);
        assert_eq!(OCCLUSION_PERIOD.to_bits(), 0x3ea8f5c3);
        let mut s = Occlusion::default();
        let gob = |at: f32, class: Option<u16>| SightGob { class, position: [at, 0.0, 0.0], orientation: [1.0, 0.0, 0.0, 0.0], centre: [0.0, 0.0, 1.0], radius: 1.0 };
        let mut n = 0;
        let no = || false;
        // radius 1 at 10 m: 0.2 > 0.04, big: no test even when something is in the way
        assert!(occlusion_step(true, &mut s, &gob(10.0, Some(0)), [0.0; 3], 0.1, true, &mut n, no, |_| panic!("no test")));
        // radius 1 at 100 m: 0.02 <= 0.04, small: the first frames only add to the timer
        assert!(occlusion_step(true, &mut s, &gob(100.0, Some(0)), [0.0; 3], 0.2, true, &mut n, no, |_| panic!("too early")));
        assert_eq!(s.timer, 0.2);
        // 0.2 + 0.2 = 0.4 > 0.33: tested from the camera to the turned centre, blocked -> hidden
        let mut asked = None;
        assert!(!occlusion_step(true, &mut s, &gob(100.0, Some(0)), [0.0; 3], 0.2, true, &mut n, no, |sight| {
            asked = Some(*sight);
            true
        }));
        assert_eq!(asked.map(|a| (a.to, a.rooms_only, a.materials)), Some(([100.0, 0.0, 1.0], 1, 0xbfff_ffff)));
        assert_eq!((s.timer, n), (0.0, 1));
        // between tests the answer stays, and counts again
        assert!(!occlusion_step(true, &mut s, &gob(100.0, None), [0.0; 3], 0.1, true, &mut n, no, |_| panic!("too early")));
        assert_eq!(n, 2);
        // a flyer model or is always drawn, without touching the state; so is everything
        // with the switch off
        assert!(occlusion_step(true, &mut s, &gob(100.0, Some(CLASS_FLYER)), [0.0; 3], 0.1, true, &mut n, || panic!("not asked"), |_| panic!("no test")));
        assert!(occlusion_step(true, &mut s, &gob(100.0, Some(0)), [0.0; 3], 0.1, true, &mut n, || true, |_| panic!("no test")));
        assert!(occlusion_step(false, &mut s, &gob(100.0, Some(0)), [0.0; 3], 0.1, true, &mut n, || panic!("off"), |_| panic!("off")));
        assert!(!s.visible);
        // coming close: visible again at once, the timer reset
        assert!(occlusion_step(true, &mut s, &gob(10.0, Some(0)), [0.0; 3], 0.1, true, &mut n, no, |_| panic!("no test")));
        assert_eq!((s.timer, s.visible), (0.0, true));
        // at the camera's own position the ratio is a NaN-free infinity (big); a zero radius at
        // zero distance is a NaN, which the engine counts as small
        let point = SightGob { radius: 0.0, ..gob(0.0, Some(0)) };
        let mut s = Occlusion::default();
        assert!(occlusion_step(true, &mut s, &point, [0.0; 3], 0.1, true, &mut n, no, |_| panic!("too early")));
        assert_eq!(s.timer, 0.1);
    }

    #[test]
    fn a_culled_emitter_of_baodurs_model_still_joins_the_list() {
        assert!(filed_emitter_kept(false, "p_hk47"));
        assert!(!filed_emitter_kept(true, "p_hk47"));
        assert!(filed_emitter_kept(true, "p_baodur"));
        assert!(filed_emitter_kept(true, "P_BaoDur_h01"));
    }

    #[test]
    fn the_first_draw_steps_every_emitter_a_hundred_times_by_a_tenth() {
        assert_eq!(WARM_UP_STEP.to_bits(), 0x3dcccccd);
        assert_eq!(WARM_UP_STEPS, 100);
    }

    fn real(module: &str) -> Option<(crate::resources::Resources, crate::scene::Scene)> {
        let game = crate::steam_install()?;
        let mut res = crate::resources::Resources::new(&game, Some(module), crate::resources::DEFAULT_TEXTURE_PACK).ok()?;
        let area = crate::area::Area::load(&mut res, module, true).ok()?;
        let scene = crate::scene::Scene::build(&mut res, &area, 0.0);
        Some((res, scene))
    }

    /// The wiring over 101PER (skipped without an install): with each room as the current one,
    /// a room instance is culled exactly when it is not in the current room's .vis list, an
    /// object is culled exactly when none of the rooms it is filed in is listed, and some
    /// current room culls something while keeping the room itself.
    #[test]
    fn the_scene_culls_what_the_current_rooms_vis_leaves_out() {
        let Some((_res, mut scene)) = real("101per") else {
            eprintln!("skipped: no install");
            return;
        };
        assert!(scene.light_rooms.has_vis);
        // Without a focus creature nothing is culled (a free camera sees every room).
        scene.light_rooms.current = Some(0);
        assert!((0..scene.instances.len()).all(|i| !scene.instance_culled(i)), "no focus: no culling");
        // A focus with no room under it (the lookup is pinned to "none"): the current room stays.
        scene.shadow_focus = Some(0);
        let key = scene.instances[0].base.w_axis.truncate().to_array().map(f32::to_bits);
        scene.light_rooms.looked_up.set(Some((key, None)));
        let count = scene.light_rooms.rooms.len();
        let mut culled_something = false;
        for cur in 0..count {
            scene.light_rooms.current = Some(cur);
            let on = scene.listed_rooms();
            for (room, &inst) in scene.light_rooms.rooms.clone().iter().enumerate() {
                if inst < scene.instances.len() {
                    assert_eq!(scene.instance_culled(inst), !on[room], "room {room} with {cur} current");
                    culled_something |= !on[room] && on[cur];
                }
            }
            for i in 0..scene.instances.len() {
                if scene.instances[i].placed.kind == crate::area::ObjectKind::Room || scene.instances[i].attach.is_some() {
                    continue;
                }
                let (_, q, t) = scene.instances[i].base.to_scale_rotation_translation();
                let class = crate::gobhits::class_word(&scene.instances[i].model);
                let point = gob_filing_point(class, t, q, DEFAULT_BOX);
                let mut kept = scene.instances[i].force_visible
                    || gob_rooms(class, point, &scene.light_rooms.boxes).into_iter().any(|r| on[r]);
                if !kept && matches!(scene.instances[i].placed.kind, crate::area::ObjectKind::Placeable | crate::area::ObjectKind::Door) {
                    kept = gob_rooms(class, t.to_array(), &scene.light_rooms.boxes).into_iter().any(|r| on[r]);
                    if !kept {
                        let real_center = (t + q * (scene.instances[i].gob.sphere.0 * scene.instances[i].scale)).to_array();
                        kept = gob_rooms(class, real_center, &scene.light_rooms.boxes).into_iter().any(|r| on[r]);
                    }
                }
                assert_eq!(scene.instance_culled(i), !kept);
            }
        }
        assert!(culled_something);
        // the walk ranks put the current room first and its .vis rooms after it, in list order
        scene.light_rooms.current = Some(0);
        let ranks = scene.walk_ranks();
        assert_eq!(ranks[scene.light_rooms.rooms[0]], 0);
    }

    /// UpdateRoom's position while a conversation's camera is up (MainLoop : is the camera's
    /// position): over 001EBO (skipped without an install), the player in the cockpit sees none of the medical room, and
    /// the placed camera 30 over the medical room makes that room the current one and keeps it in the room set.
    #[test]
    fn a_conversation_camera_makes_the_room_under_it_current() {
        let Some((_res, mut scene)) = real("001ebo") else {
            eprintln!("skipped: no install");
            return;
        };
        assert!(scene.light_rooms.has_vis);
        scene.shadow_focus = Some(0);
        let cockpit = glam::Vec3::new(53.63, 78.26, 1.9);
        let medical = [45.26, 38.74, 4.30];
        scene.instances[0].base = glam::Mat4::from_translation(cockpit);
        scene.locate_light_room();
        let here = scene.light_rooms.current.expect("a room under the cockpit");
        scene.light_rooms.probe = Some(medical);
        scene.locate_light_room();
        let there = scene.light_rooms.current.expect("a room under the camera");
        assert_ne!(here, there);
        let on = scene.listed_rooms();
        assert!(on[there], "the camera's room is listed");
        assert!(!listed_rooms(Some(here), &scene.light_rooms.visible, on.len())[there], "the cockpit's .vis leaves the camera's room out: the stars of the first headless shots");
        let inst = scene.light_rooms.rooms[there];
        assert!(!scene.instance_culled(inst));
        // The probe gone, the room is the player's again.
        scene.light_rooms.probe = None;
        scene.locate_light_room();
        assert_eq!(scene.light_rooms.current, Some(here));
        // Room Gob parts are never
        // `.vis`-culled while any room is listed (e.g. 003EBOq stars/hyperspace skybox).
        assert!(scene.part_culled(inst, false), "unlisted room static parts are culled");
        assert!(!scene.part_culled(inst, true), "room Gob parts follow CLASS_FILE_EVERYWHERE");
    }

    /// Regression: in `201tel` (Citadel Station Docking Module 126, Hangar Bay 2 Airlock),
    /// the 5 `plc_lockerlg` lockers sit flush against the North wall (`Y = 1.85`, `bearing = +PI/2`).
    /// Filing them solely by `DEFAULT_BOX` (`+0.5, +0.5, +0.5`) pushed them across the wall into an
    /// unlisted room and made them vanish! Verify all 5 stay visible when standing in Hangar 2 Airlock.
    #[test]
    fn dock_module_126_hangar_2_lockers_are_never_vis_culled() {
        let Some((_res, mut scene)) = real("201tel") else {
            eprintln!("skipped: no install");
            return;
        };
        assert!(scene.light_rooms.has_vis);
        // Place focus creature right in front of the 5 Hangar 2 Airlock lockers (`201tel09`)
        scene.shadow_focus = Some(0);
        scene.instances[0].base = glam::Mat4::from_translation(glam::Vec3::new(62.75, -1.5, 13.13));
        scene.locate_light_room();
        let cur = scene.light_rooms.current.expect("201tel Hangar 2 Airlock room");
        let mut lockers_checked = 0usize;
        for (i, inst) in scene.instances.iter().enumerate() {
            if inst.placed.kind == crate::area::ObjectKind::Placeable
                && inst.model.name.eq_ignore_ascii_case("plc_lockerlg")
                && inst.base.w_axis.x > 50.0
            {
                let pos = inst.base.w_axis.truncate();
                assert!(
                    !scene.part_culled(i, false),
                    "201tel Hangar 2 locker {i} at {pos:?} must NOT be .vis-culled from room {cur}!"
                );
                lockers_checked += 1;
            }
        }
        assert_eq!(lockers_checked, 5, "expected all 5 Hangar 2 Airlock lockers in 201tel");
    }

    /// Over the real .vis files (skipped without an install): for every module with a .vis and
    /// every room as the current one, the list starts with it, repeats nothing and holds no
    /// room its .vis does not list; and the .vis leaves out rooms somewhere (it culls).
    #[test]
    fn the_real_vis_lists_cull_rooms() {
        let mut culls = 0;
        for module in ["101per", "201tel", "301nar", "501ond", "601dan"] {
            let Some((_res, scene)) = real(module) else {
                eprintln!("skipped: no install");
                return;
            };
            let r = &scene.light_rooms;
            if !r.has_vis {
                continue;
            }
            let count = r.rooms.len();
            for cur in 0..count {
                let on = listed_rooms(Some(cur), &r.visible, count);
                assert!(on[cur], "{module}: room {cur} lists itself");
                let list = room_list(Some(cur), &r.visible, &vec![false; count], &vec![([0.0; 3], [0.0; 3]); count], &[]);
                assert_eq!(list[0], cur);
                assert_eq!(list.len(), on.iter().filter(|&&b| b).count(), "{module}: no room twice");
                for &other in &list[1..] {
                    assert!(r.visible[cur].contains(&other));
                }
                if list.len() < count {
                    culls += 1;
                }
            }
        }
        assert!(culls > 0, "some room's .vis list leaves rooms out");
    }

    #[test]
    fn door_force_visible_and_wall_flush_door_exempt_from_vis_culling() {
        // 1. Over real `101per`, find a genuine `.vis`-culled `ObjectKind::Door` (force_visible == false)
        //    and prove flipping `force_visible = true` exempts it from BOTH `part_culled` and `node_culled`!
        let Some((_res_per, mut per)) = real("101per") else {
            eprintln!("skipped: no install");
            return;
        };
        assert!(per.light_rooms.has_vis);
        per.shadow_focus = Some(0);
        let key = per.instances[0].base.w_axis.truncate().to_array().map(f32::to_bits);
        per.light_rooms.looked_up.set(Some((key, None)));
        let mut tested_culled_door = false;
        let room_count = per.light_rooms.rooms.len();
        'outer: for cur in 0..room_count {
            per.light_rooms.current = Some(cur);
            for i in 0..per.instances.len() {
                if per.instances[i].placed.kind != crate::area::ObjectKind::Door
                    || per.instances[i].attach.is_some()
                {
                    continue;
                }
                per.instances[i].force_visible = false;
                if per.part_culled(i, false) {
                    per.instances[i].force_visible = true;
                    assert!(
                        !per.part_culled(i, false),
                        "ObjectKind::Door with force_visible == true must be exempt from .vis culling"
                    );
                    assert!(
                        !per.node_culled(i, None),
                        "node_culled must honor force_visible on ObjectKind::Door"
                    );
                    tested_culled_door = true;
                    break 'outer;
                }
            }
        }
        assert!(
            tested_culled_door,
            "expected at least one .vis-culled ObjectKind::Door in 101per"
        );

        // 2. Over real `207tel`, standing in the Swoop Lounge facing the north wall ring doorway,
        //    `pr_tel_ring_dr` (`DOR_TEL14`) at `TEL_RING_DOOR_POS` must stay unculled!
        let Some((_res_tel, mut tel)) = real("207tel") else {
            return;
        };
        tel.shadow_focus = Some(0);
        tel.instances[0].base = glam::Mat4::from_translation(glam::Vec3::new(28.80, -21.30, 10.20));
        tel.locate_light_room();
        let ring_door_idx = tel
            .instances
            .iter()
            .position(|inst| {
                inst.placed.kind == crate::area::ObjectKind::Door
                    && inst.placed.template.eq_ignore_ascii_case("pr_tel_ring_dr")
            })
            .expect("expected pr_tel_ring_dr Door instance in 207tel");
        tel.instances[ring_door_idx].force_visible = true;
        assert!(
            !tel.part_culled(ring_door_idx, false),
            "pr_tel_ring_dr at TEL_RING_DOOR_POS must NOT be .vis-culled"
        );
        assert!(
            !tel.node_culled(ring_door_idx, None),
            "pr_tel_ring_dr node_culled must stay false"
        );
    }
}
