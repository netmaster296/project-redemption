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
    /// The doors, triggers, encounters and areas of effect, in the order their AddToArea
    /// appended them.
    pub subareas: Vec<ObjectId>,
    /// The doors' outlines, for the doors
    /// whose AddToArea registered a box.
    pub door_outlines: HashMap<ObjectId, [Vec3; 4]>,
}

impl<W: Walkmesh> Area<W> {
    pub fn new(header: tsl_world::Area, walkmesh: W) -> Area<W> {
        Area { header, walkmesh, list: Vec::new(), objects: HashMap::new(), statics: Vec::new(), statics_capacity: 0, walkmeshes: HashMap::new(), subareas: Vec::new(), door_outlines: HashMap::new() }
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

    /// : moves an object whose x changed along the list, swapping it with each
    /// neighbour it has passed. If it is now at or before its next one, it moves towards the
    /// front while the one before is past it; otherwise towards the end while the next one is
    /// before it. A neighbour with no object stops the move (the one before it, when found
    /// first, starts it).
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
}

impl<W> Statics for Area<W> {
    fn box_count(&self) -> usize {
        self.statics.len()
    }

    fn static_box(&self, index: usize) -> StaticBox {
        self.statics[index]
    }

    fn door(&self, id: u32) -> Option<Option<u8>> {
        match self.objects.get(&ObjectId(id))? {
            Thing::Door(d) => Some(Some(d.open_state)),
            _ => Some(None),
        }
    }

    /// (a placeable: its walkmesh at its position, turned by the quaternion its
    /// SetOrientation kept) and (a door: the walkmesh for its open state, the same).
    fn walkmesh_clear(&self, id: u32, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32, report: Option<&mut WalkHitInfo>) -> Checked<bool> {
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
                        None => return Ok(false),
                    },
                    _ => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let mesh = placed(mesh, object.position(), quaternion.map(f32::from_bits));
        tsl_walkmesh::no_non_walk_polys_report(&mesh, start, end, min_z, max_z, radius, report)
    }
}
