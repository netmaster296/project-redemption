//! An area in the simulation: its header (tsl-world's), its rooms' walkmesh, and its objects
//! every one of them in a list sorted by x as CSWSArea keeps it
//! which the object queries search (tsl-walkmesh's `AreaObjects`).

use std::collections::HashMap;

use tsl_formats::bwm::Walkmesh as Bwm;
use tsl_walkmesh::{AreaObjects, Checked, MaterialMasks, MeshRef, Placement, RoomMesh, Rooms, StaticBox, Statics, Vec3, WalkHitInfo, Walker};
use tsl_world::object::Object;
use tsl_world::{AreaOfEffect, Door, Encounter, Item, ObjectId, Placeable, Sound, Store, Trigger, Waypoint};

/// An area's walkmesh: its rooms, and surfacemat.2da's "Walk" for a material (None where the
/// engine's read would fail).
pub trait Walkmesh: Rooms {
    fn walk(&self, material: u32) -> Option<i32>;
}

impl Walkmesh for tsl_walkmesh::Area {
    fn walk(&self, material: u32) -> Option<i32> {
        Some(self.materials.walk(material))
    }
}

/// A creature in the simulation: tsl-world's, and what its CPathfindInformation holds.
#[derive(Clone, Debug)]
pub struct Creature {
    pub data: tsl_world::Creature,
    pub pathfind: Walker,
}

impl Creature {
    /// GetCurrentHitPoints(0) (the virtual at 0x9c): the object's current points and its bonus
    /// points, as the short the callers take. The live points: the save's raw
    /// CurrentHitPoints is only what the loader worked them out from.
    pub fn hit_points(&self) -> i16 {
        (self.data.object.current_hp as u16).wrapping_add(self.data.object.bonus_hp as u16) as i16
    }

    pub fn passed_over(&self) -> bool {
        let hp = self.hit_points();
        let party = self.data.party_member != 0;
        (!party && object_get_dead(hp, self.data.stats.is_pc != 0)) || (party && hp <= 0) || self.data.ignore_cre_path != 0
    }
}

pub fn object_get_dead(hit_points: i16, pc_flag: bool) -> bool {
    hit_points < if pc_flag { -9 } else { 1 }
}

/// An object of an area.
#[derive(Clone, Debug)]
pub enum Thing {
    Creature(Box<Creature>),
    Item(Box<Item>),
    Door(Box<Door>),
    Trigger(Box<Trigger>),
    Encounter(Box<Encounter>),
    Waypoint(Box<Waypoint>),
    Sound(Box<Sound>),
    Placeable(Box<Placeable>),
    Store(Box<Store>),
    AreaOfEffect(Box<AreaOfEffect>),
}

impl Thing {
    pub fn object(&self) -> &Object {
        match self {
            Thing::Creature(c) => &c.data.object,
            Thing::Item(o) => &o.object,
            Thing::Door(o) => &o.object,
            Thing::Trigger(o) => &o.object,
            Thing::Encounter(o) => &o.object,
            Thing::Waypoint(o) => &o.object,
            Thing::Sound(o) => &o.object,
            Thing::Placeable(o) => &o.object,
            Thing::Store(o) => &o.object,
            Thing::AreaOfEffect(o) => &o.object,
        }
    }

    pub fn object_mut(&mut self) -> &mut Object {
        match self {
            Thing::Creature(c) => &mut c.data.object,
            Thing::Item(o) => &mut o.object,
            Thing::Door(o) => &mut o.object,
            Thing::Trigger(o) => &mut o.object,
            Thing::Encounter(o) => &mut o.object,
            Thing::Waypoint(o) => &mut o.object,
            Thing::Sound(o) => &mut o.object,
            Thing::Placeable(o) => &mut o.object,
            Thing::Store(o) => &mut o.object,
            Thing::AreaOfEffect(o) => &mut o.object,
        }
    }
}

/// A door's or placeable's own walkmeshes: a door's three (closed, open one way, the other), a
/// placeable's one; None where the file wasn't there.
#[derive(Clone, Debug)]
pub enum ObjectWalkmesh {
    Door(Box<[Option<Bwm>; 3]>),
    Placeable(Option<Bwm>),
}

/// Door and placeable walkmeshes check every material (their GetWalkCheckMaterialMask).
pub(crate) const OBJECT_MASKS: MaterialMasks = MaterialMasks { walkable: 0, walk_check: u32::MAX, line_of_sight: 0, all: u32::MAX };

/// A door's or placeable's walkmesh stood where the object stands.
pub(crate) fn placed<'a>(mesh: &'a Bwm, position: Vec3, orientation: [f32; 4]) -> RoomMesh<'a> {
    RoomMesh::new(MeshRef::from(mesh).placed(Placement { position, offset: mesh.position, orientation }), OBJECT_MASKS)
}

/// Reserved synthetic ObjectId base for non-saved declarative `[[room_replacements]]` walkmesh
/// colliders (participates in `Statics` movement & pathfinding collision without polluting
/// `area.objects`, `area.list`, scripts, or save serialization).
pub const EXTRA_COLLIDER_ID_BASE: u32 = 0x7f10_0000;

/// Builds a closed 12-triangle non-walkable world-space oriented box `Bwm` + tight AABB `StaticBox`
/// centered at `center` with half-extents `half` and Z rotation `yaw_rad`.
pub fn build_oriented_box_collider(id: u32, center: Vec3, half: Vec3, yaw_rad: f32) -> (StaticBox, Bwm) {
    let (s, c) = yaw_rad.sin_cos();
    let (cx, cy, cz) = (center[0], center[1], center[2]);
    let (hx, hy, hz) = (half[0].abs().max(0.02), half[1].abs().max(0.02), half[2].abs().max(0.02));
    let mut verts = Vec::with_capacity(8);
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for &sz in &[-hz, hz] {
        for &(lx, ly) in &[(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)] {
            let wx = cx + lx * c - ly * s;
            let wy = cy + lx * s + ly * c;
            let wz = cz + sz;
            verts.push([wx, wy, wz]);
            for k in 0..3 {
                let v = [wx, wy, wz][k];
                bmin[k] = bmin[k].min(v);
                bmax[k] = bmax[k].max(v);
            }
        }
    }
    // 12 outward-wound triangles (bottom 0..3, top 4..7): non-walkable material 7.
    let faces: Vec<[u32; 3]> = vec![
        // Bottom (-Z)
        [0, 3, 2], [0, 2, 1],
        // Top (+Z)
        [4, 5, 6], [4, 6, 7],
        // Front (-Y local)
        [0, 1, 5], [0, 5, 4],
        // Right (+X local)
        [1, 2, 6], [1, 6, 5],
        // Back (+Y local)
        [2, 3, 7], [2, 7, 6],
        // Left (-X local)
        [3, 0, 4], [3, 4, 7],
    ];
    let mut normals = Vec::with_capacity(faces.len());
    let mut distances = Vec::with_capacity(faces.len());
    for &[i0, i1, i2] in &faces {
        let a = verts[i0 as usize];
        let b = verts[i1 as usize];
        let d = verts[i2 as usize];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ad = [d[0] - a[0], d[1] - a[1], d[2] - a[2]];
        let n = [
            ab[1] * ad[2] - ab[2] * ad[1],
            ab[2] * ad[0] - ab[0] * ad[2],
            ab[0] * ad[1] - ab[1] * ad[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let un = [n[0] / len, n[1] / len, n[2] / len];
        let dist = -(un[0] * a[0] + un[1] * a[1] + un[2] * a[2]);
        normals.push(un);
        distances.push(dist);
    }
    let mesh = Bwm {
        mesh_type: 1, // vertices already in world space
        use_positions: [[0.0; 3]; 2],
        world_use_positions: [[0.0; 3]; 2],
        position: [0.0; 3],
        vertices: verts,
        materials: vec![7; faces.len()],
        faces,
        normals,
        distances,
        aabbs: Vec::new(),
        aabb_root: 0,
        adjacency: Vec::new(),
        edges: Vec::new(),
        perimeters: Vec::new(),
    };
    let sbox = StaticBox { min: bmin, max: bmax, id };
    (sbox, mesh)
}

/// An area: its header, its walkmesh, and its objects.
pub struct Area<W> {
    pub header: tsl_world::Area,
    pub walkmesh: W,
    /// Every object in the area, in CSWSArea's list: sorted by x, as AddObjectToArea inserts
    /// and SetPosition keeps it.
    pub list: Vec<ObjectId>,
    pub objects: HashMap<ObjectId, Thing>,
    /// The doors' and placeables' bounding boxes, as their AddToArea registered them.
    pub statics: Vec<StaticBox>,
    /// CSWArea : the static boxes' capacity (AddStaticBoundingBox's growth; area_objects_life).
    pub statics_capacity: u32,
    /// The doors' and placeables' walkmeshes.
    pub walkmeshes: HashMap<ObjectId, ObjectWalkmesh>,
    /// Synthetic non-saved static box colliders for declarative `[[room_replacements]]` props
    /// (e.g. Ithorian Compound terraforming planters, Czerka office cubicles, atrium tree trunks).
    pub extra_colliders: Vec<(StaticBox, Bwm)>,
    /// The doors, triggers, encounters and areas of effect, in the order their AddToArea
    /// appended them.
    pub subareas: Vec<ObjectId>,
    /// The doors' outlines, for the doors
    /// whose AddToArea registered a box.
    pub door_outlines: HashMap<ObjectId, [Vec3; 4]>,
}

impl<W: Walkmesh> Area<W> {
    pub fn new(header: tsl_world::Area, walkmesh: W) -> Area<W> {
        Area { header, walkmesh, list: Vec::new(), objects: HashMap::new(), statics: Vec::new(), statics_capacity: 0, walkmeshes: HashMap::new(), extra_colliders: Vec::new(), subareas: Vec::new(), door_outlines: HashMap::new() }
    }

    /// Replaces the area's non-saved synthetic `[[room_replacements]]` walkmesh colliders from a
    /// list of world-space oriented boxes `(center_xyz, half_extents_xyz, yaw_rad)`.
    pub fn set_extra_colliders(&mut self, boxes: &[([f32; 3], [f32; 3], f32)]) {
        self.extra_colliders.clear();
        self.extra_colliders.reserve(boxes.len());
        for (i, &(center, half, yaw_rad)) in boxes.iter().enumerate() {
            let id = EXTRA_COLLIDER_ID_BASE.wrapping_add(i as u32);
            self.extra_colliders.push(build_oriented_box_collider(id, center, half, yaw_rad));
        }
    }

    pub fn get(&self, id: ObjectId) -> Option<&Thing> {
        self.objects.get(&id)
    }

    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut Thing> {
        self.objects.get_mut(&id)
    }

    pub fn creature(&self, id: ObjectId) -> Option<&Creature> {
        match self.objects.get(&id)? {
            Thing::Creature(c) => Some(c),
            _ => None,
        }
    }

    /// The objects in the list's order.
    pub fn things(&self) -> impl Iterator<Item = &Thing> {
        self.list.iter().filter_map(|id| self.objects.get(id))
    }

    /// CSWSArea::AddObjectToArea for an object of the area: out of the list if it is
    /// in it, then in before the first object at or past its x (GetFirstObjectIndiceByX), or at
    /// the end. (The event it sends a creature isn't modelled.)
    pub fn add_to_list(&mut self, id: ObjectId) {
        if let Some(at) = self.list.iter().position(|&o| o == id) {
            self.list.remove(at);
        }
        let Some(x) = self.objects.get(&id).map(|t| t.object().position()[0]) else { return };
        match tsl_walkmesh::first_object_by_x(&*self, x) {
            Some(at) => self.list.insert(at, id),
            None => self.list.push(id),
        }
    }

    /// The walkmesh with the area's objects, for the queries that need both.
    pub fn compute_safe_location(&self, point: Vec3, range: f32, walker: &Walker, check_line: bool) -> Checked<Option<Vec3>> {
        tsl_walkmesh::compute_safe_location(&self.walkmesh, self, point, range, walker, check_line, |m| self.walkmesh.walk(m))
    }
}

impl<W: Walkmesh> AreaObjects for Area<W> {
    fn count(&self) -> usize {
        self.list.len()
    }

    fn id(&self, index: usize) -> u32 {
        self.list[index].0
    }

    fn x(&self, id: u32) -> Option<f32> {
        self.objects.get(&ObjectId(id)).map(|t| t.object().position()[0])
    }

    fn creature(&self, id: u32) -> Option<tsl_walkmesh::Creature> {
        let c = Area::creature(self, ObjectId(id))?;
        Some(tsl_walkmesh::Creature {
            position: c.data.object.position(),
            personal_space: c.pathfind.personal_space,
            passed_over: c.passed_over(),
        })
    }

    /// NoNonWalkPolysDetailed (no ignore list or report; the object to leave out isn't used).
    fn no_doors_or_placeables(&self, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, _: u32) -> Checked<bool> {
        Ok(tsl_walkmesh::no_non_walk_polys_detailed(self, start, end, min_z, max_z, radius, &[], None, false)?.0)
    }

    /// : doors only.
    fn no_doors_or_placeables_near(&self, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32) -> Checked<bool> {
        Ok(tsl_walkmesh::door_in_the_way(self, start, end, min_z, max_z, radius, &[])?.is_none())
    }
}

impl<W> Area<W> {
    pub fn remove_static_box(&mut self, id: ObjectId) -> bool {
        tsl_world::area_objects_life::remove_static_bounding_box_from(&mut self.statics, id.0, |b| b.id) != 0
    }

    /// CSWSObject::SetPosition(position, update) for an object in the area: nothing
    /// if the position is the same; else the new position, and with `update` the area's list
    /// put back in order around it. (The dirty flags are tsl-world's.)
    pub fn set_position(&mut self, id: ObjectId, position: [u32; 3], update: bool) {
        let Some(thing) = self.objects.get_mut(&id) else { return };
        let object = thing.object_mut();
        if object.position() == position.map(f32::from_bits) {
            return;
        }
        object.set_position(position, false);
        if update {
            self.reorder(id);
        }
    }

    /// Moves an object whose x changed along the list, swapping it with each neighbour it has passed.
    fn reorder(&mut self, id: ObjectId) {
        let Some(mut at) = self.list.iter().position(|&o| o == id) else { return };
        let x = |area: &Area<W>, i: usize| area.objects.get(&area.list[i]).map(|t| t.object().position()[0]);
        let Some(own) = x(self, at) else { return };
        let count = self.list.len();
        let before_next = at + 1 == count || x(self, at + 1).is_some_and(|next| own <= next);
        if before_next {
            let starts = at != 0 && x(self, at - 1).is_none_or(|previous| own < previous);
            if starts {
                while at != 0 && x(self, at - 1).is_some_and(|previous| own < previous) {
                    self.list.swap(at - 1, at);
                    at -= 1;
                }
            }
        } else {
            while at + 1 != count && x(self, at + 1).is_some_and(|next| next < own) {
                self.list.swap(at + 1, at);
                at += 1;
            }
        }
    }
}

impl<W> Statics for Area<W> {
    fn box_count(&self) -> usize {
        self.statics.len() + self.extra_colliders.len()
    }

    fn static_box(&self, index: usize) -> StaticBox {
        if index < self.statics.len() {
            self.statics[index]
        } else {
            self.extra_colliders[index - self.statics.len()].0
        }
    }

    fn door(&self, id: u32) -> Option<Option<u8>> {
        if id >= EXTRA_COLLIDER_ID_BASE {
            let idx = (id - EXTRA_COLLIDER_ID_BASE) as usize;
            return (idx < self.extra_colliders.len()).then_some(None);
        }
        match self.objects.get(&ObjectId(id))? {
            Thing::Door(d) => Some(Some(d.open_state)),
            _ => Some(None),
        }
    }

    /// (a placeable: its walkmesh at its position, turned by the quaternion its
    /// SetOrientation kept) and (a door: the walkmesh for its open state, the same).
    fn walkmesh_clear(&self, id: u32, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, report: Option<&mut WalkHitInfo>) -> Checked<bool> {
        if id >= EXTRA_COLLIDER_ID_BASE {
            let idx = (id - EXTRA_COLLIDER_ID_BASE) as usize;
            let Some((_, mesh)) = self.extra_colliders.get(idx) else {
                return Ok(true);
            };
            let rm = RoomMesh::new(MeshRef::from(mesh), OBJECT_MASKS);
            return tsl_walkmesh::no_non_walk_polys_report(&rm, start, end, min_z, max_z, radius, report);
        }
        let id = ObjectId(id);
        let (mesh, object, quaternion) = match self.objects.get(&id) {
            Some(Thing::Placeable(p)) => match self.walkmeshes.get(&id) {
                Some(ObjectWalkmesh::Placeable(Some(mesh))) => (mesh, &p.object, p.orientation_quaternion),
                // No walkmesh: the game's is empty, so nothing is in the way.
                _ => return Ok(true),
            },
            Some(Thing::Door(d)) => {
                let state = d.open_state as usize;
                // Destroyed doors (open_state >= 3) have no blocking walkmesh.
                if state > 2 {
                    return Ok(true);
                }
                match self.walkmeshes.get(&id) {
                    Some(ObjectWalkmesh::Door(meshes)) => match &meshes[state] {
                        Some(mesh) => (mesh, &d.object, d.orientation_quaternion),
                        // An open door (state 1 or 2) whose open .dwk is missing must never leave
                        // a solid invisible cube blocking the open doorway.
                        None if state != 0 => return Ok(true),
                        None => return Ok(false),
                    },
                    _ => return Ok(state != 0),
                }
            }
            _ => return Ok(false),
        };
        let mesh = placed(mesh, object.position(), quaternion.map(f32::from_bits));
        tsl_walkmesh::no_non_walk_polys_report(&mesh, start, end, min_z, max_z, radius, report)
    }
}

#[cfg(test)]
mod extra_collider_tests {
    use super::*;

    #[test]
    fn extra_colliders_block_walkmesh_without_mutating_objects() {
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        assert_eq!(area.box_count(), 0);
        assert!(area.objects.is_empty());

        // Add a 2m x 2m planter box centered at (10.0, 5.0), Z in [0.0, 1.5].
        area.set_extra_colliders(&[([10.0, 5.0, 0.75], [1.0, 1.0, 0.75], 0.0)]);
        assert_eq!(area.box_count(), 1);
        assert!(area.objects.is_empty(), "extra_colliders must never mutate area.objects or saves");
        let sb = area.static_box(0);
        assert!(sb.id >= EXTRA_COLLIDER_ID_BASE);
        assert_eq!(area.door(sb.id), Some(None));

        // Segment straight through the planter box must be blocked!
        let blocked = area.walkmesh_clear(sb.id, [8.0, 5.0, 0.0], [12.0, 5.0, 0.0], 0.0, 1.5, 0.35, None).unwrap();
        assert!(!blocked, "segment crossing planter collider must be blocked");

        // Segment passing well outside the planter box must be clear!
        let clear = area.walkmesh_clear(sb.id, [8.0, 8.0, 0.0], [12.0, 8.0, 0.0], 0.0, 1.5, 0.35, None).unwrap();
        assert!(clear, "segment clear of planter collider must pass");
    }
}
