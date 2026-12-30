//! Where LoadGIT's AddToArea puts what it loads (CSWSArea::LoadCreatures and the other list
//! loaders, on): each object at the GIT's position and into the area's list, in the
//! GIT's order, except that a creature goes where ComputeSafeLocation finds room for it and a
//! waypoint then drops onto the walkmesh.

use tsl_formats::ResType;
use tsl_formats::bwm::Walkmesh as Bwm;
use tsl_walkmesh::{StaticBox, Walker};
use tsl_world::area_objects_life::add_static_bounding_box_to;
use tsl_world::git::Git;
use tsl_world::rules::{Rules, Table};
use tsl_world::object_life::{Freed, Life, door, trigger};
use tsl_world::{Door, ObjectId, Placeable, object};

use crate::area::{Area, Creature, ObjectWalkmesh, Thing, Walkmesh, placed};

/// How far ComputeSafeLocation looks for room for a creature a GIT places (LoadCreatures).
const CREATURE_SEARCH: f32 = 20.0;
/// Degrees to radians as CSWSPlaceable::AddToArea multiplies (pi / 180 as a float, widened).
pub(crate) const DEGREES: f64 = 0.01745329238474369;
/// defaults: the radius (PERSPACE, also where its value starts) and height.
const DEFAULT_RADIUS: f32 = 0.6;
const DEFAULT_HEIGHT: f32 = 1.0;

/// An object whose place couldn't be worked out (a query declined: a door or placeable in the
/// way, whose walkmesh isn't loaded, or a walkmesh the queries can't read). It stays at the
/// GIT's position.
#[derive(Clone, Debug, PartialEq)]
pub struct Declined {
    pub id: ObjectId,
    pub what: &'static str,
}

/// The creature's CPathfindInformation as CSWSCreature::PostProcess leaves it (
/// reads appearance.2da's row for its appearance, by column index): the radius from
/// PERSPACE (0.6 when the cell isn't found), the personal space from CREPERSPACE (whatever
/// GetFLOATEntry stores, found or not), the height from HEIGHT (1 when not found); its id at
/// and the rest as the constructor leaves them.
pub fn walker(c: &tsl_world::Creature, rules: &dyn Rules) -> Walker {
    let row = c.appearance.appearance_type as i32;
    let mut stored = DEFAULT_RADIUS;
    let mut read = |column: &str| match rules.float(Table::Appearance, row, column) {
        Some((value, found)) => {
            stored = value;
            (value, found)
        }
        None => (stored, false),
    };
    let (radius, found) = read("PERSPACE");
    let radius = if found { radius } else { DEFAULT_RADIUS };
    let (personal_space, _) = read("CREPERSPACE");
    let (height, found) = read("HEIGHT");
    let height = if found { height } else { DEFAULT_HEIGHT };
    Walker::new(c.object.id.0, radius, personal_space, height)
}

impl<W: Walkmesh> Area<W> {
    /// Takes everything tsl-world's LoadGIT loaded into the area and places it as LoadGIT does,
    /// in its order (creatures, items, doors, triggers, encounters, waypoints, sounds,
    /// placeables, stores, areas of effect): each kind's AddToArea sets the position (the GIT's,
    /// where tsl-world's loader left it) and adds the object to the area's list, except that
    ///
    /// - a creature first looks for room with CSWSArea::ComputeSafeLocation (within 20, with
    /// its line check) among the creatures placed before it, and goes there if it finds any;
    /// - a waypoint then drops onto the walkmesh: CSWSArea::ComputeHeight on the face found
    /// under it, set through SetPosition.
    ///
    /// The objects' other fields stay as loaded; `git` keeps what isn't an object (the
    /// constructor calls). Returns the objects whose place couldn't be worked out.
    ///
    /// A door's and a placeable's AddToArea also register their bounding boxes (doors before
    /// placeables, in the GIT's order) from their walkmeshes, which `files` reads (a resref
    /// and a type: the bytes).
    pub fn place(&mut self, git: &mut Git, rules: &dyn Rules, files: &dyn Fn(&str, ResType) -> Option<Vec<u8>>) -> Vec<Declined> {
        let mut declined = Vec::new();
        let area = self.header.id.0;
        // Register door static bounding boxes BEFORE running `compute_safe_location` for creatures
        // so save reloads and narrow doorway spawns (e.g. `203_TSF2` outside closed `adoor_intro`
        // in `203tel`) can never push a creature through or inside a closed door. Placeables stay
        // AFTER creatures (matching vanilla KOTOR II `CSWSArea::LoadGIT` order!) so NPCs intentionally
        // authored tucked inside hollow/curved reception desks (such as the `204tel` Ithorian Greeter
        // `c_ithorian003` at `(-43.644, -27.538)`, `0.22 m` from `plc_desk2`'s origin!) are never
        // shoved off to the side of their desk by the desk's `.pwk` bounding box.
        for mut o in std::mem::take(&mut git.doors) {
            let id = o.object.id;
            // CSWSDoor::AddToArea (object_life's lift) at the GIT's position, the object's area
            // undone first (tsl-world's loader set it): into the area's list and subareas; the box
            // around the three walkmeshes at the door's position (GetMeshBoundingBox), and only
            // when all three have vertices the static box and the outline around the closed one.
            let mut env = Placing::new(area);
            env.meshes = door_walkmeshes(&o, rules, files);
            let mut life = door::DoorLife::default();
            let position = o.object.position();
            o.object.area = tsl_world::INVALID;
            if door::add_to_area(&mut o, &mut life, &mut env, Some(area), position, 0).is_err() {
                declined.push(Declined { id, what: "door: AddToArea" });
            }
            self.insert(Thing::Door(Box::new(o)));
            env.apply(self, id);
            if life.outline_count == 4 {
                self.door_outlines.insert(id, life.outline.map(|c| c.map(f32::from_bits)));
            }
            self.walkmeshes.insert(id, ObjectWalkmesh::Door(Box::new(env.meshes)));
        }
        for c in std::mem::take(&mut git.creatures) {
            let id = c.object.id;
            let pathfind = walker(&c, rules);
            let at = c.object.position();
            match self.compute_safe_location(at, CREATURE_SEARCH, &pathfind, true) {
                Ok(found) => {
                    let mut c = Creature { data: c, pathfind };
                    if let Some(found) = found {
                        c.data.object.set_position(found.map(f32::to_bits), false);
                    }
                    self.insert(Thing::Creature(Box::new(c)));
                }
                Err(_) => {
                    declined.push(Declined { id, what: "creature: ComputeSafeLocation" });
                    self.insert(Thing::Creature(Box::new(Creature { data: c, pathfind })));
                }
            }
        }
        for o in std::mem::take(&mut git.placeables) {
            self.place_placeable(o, rules, files);
        }
        for o in std::mem::take(&mut git.items) {
            self.insert(Thing::Item(Box::new(o)));
        }
        for mut o in std::mem::take(&mut git.triggers) {
            // CSWSTrigger::AddToArea (object_life's lift): the list, the subareas, the box cached.
            let id = o.object.id;
            let mut env = Placing::new(area);
            let mut life = trigger::TriggerLife::default();
            let position = o.object.position();
            o.object.area = tsl_world::INVALID;
            if trigger::add_to_area(&mut o, &mut life, &mut env, Some(area), position, 0).is_err() {
                declined.push(Declined { id, what: "trigger: AddToArea (no points)" });
            }
            self.insert(Thing::Trigger(Box::new(o)));
            env.apply(self, id);
        }
        for o in std::mem::take(&mut git.encounters) {
            self.subareas.push(o.object.id);
            self.insert(Thing::Encounter(Box::new(o)));
        }
        for o in std::mem::take(&mut git.waypoints) {
            let id = o.object.id;
            let mut at = o.object.position();
            self.insert(Thing::Waypoint(Box::new(o)));
            match self.walkmesh_height(at) {
                Some(z) => {
                    at[2] = z;
                    self.set_position(id, at.map(f32::to_bits), true);
                }
                None => declined.push(Declined { id, what: "waypoint: ComputeHeight" }),
            }
        }
        for o in std::mem::take(&mut git.sounds) {
            self.insert(Thing::Sound(Box::new(o)));
        }
        for o in std::mem::take(&mut git.stores) {
            self.insert(Thing::Store(Box::new(o)));
        }
        for o in std::mem::take(&mut git.area_effects) {
            self.subareas.push(o.object.id);
            self.insert(Thing::AreaOfEffect(Box::new(o)));
        }
        declined
    }

    /// CSWSPlaceable::AddToArea at the placeable's position, as the GIT's placeables
    /// and CreateObject's (create.rs) are added: its box around the walkmesh turned by the
    /// facing's yaw (not the quaternion SetOrientation kept); the origin's for a walkmesh without
    /// vertices, as for one without a.pwk (CSWCollisionMesh::LoadMesh then tries the model as
    /// text, which finds no mesh in a binary model and still succeeds, as it does when there is
    /// no model). Then into the area.
    pub fn place_placeable(&mut self, o: Placeable, rules: &dyn Rules, files: &dyn Fn(&str, ResType) -> Option<Vec<u8>>) {
        let id = o.object.id;
        // Loot body bags / corpse placeables must never add solid walkmesh boxes that block doorways.
        let is_corpse_bag = o.is_body_bag != 0
            || o.is_corpse != 0
            || o.object.tag.eq_ignore_ascii_case(b"bodybag")
            || o.template.starts_with(b"plc_corpse")
            || o.template.starts_with(b"invis_corpse");
        let mesh = if is_corpse_bag { None } else { placeable_walkmesh(&o, rules, files) };
        let angle = (object::yaw(o.object.orientation()) as f64 * DEGREES) as f32;
        let turned = mesh.as_ref().map(|mesh| placed(mesh, o.object.position(), object::quaternion([0.0, 0.0, 1.0], angle)));
        let (min, max) = turned.and_then(|t| tsl_walkmesh::mesh_bounding_box(&t.mesh)).unwrap_or(([0.0; 3], [0.0; 3]));
        if !is_corpse_bag {
            add_static_bounding_box_to(&mut self.statics_capacity, &mut self.statics, StaticBox { min, max, id: id.0 });
        }
        self.insert(Thing::Placeable(Box::new(o)));
        self.walkmeshes.insert(id, ObjectWalkmesh::Placeable(mesh));
    }

    /// Ensures an already-spawned (or loaded-from-save) placeable has its `orientation_quaternion`
    /// synced to its facing and its `.pwk` collision walkmesh + rotated `StaticBox` registered.
    pub fn ensure_placeable_collision(
        &mut self,
        id: ObjectId,
        rules: &dyn Rules,
        files: &dyn Fn(&str, ResType) -> Option<Vec<u8>>,
    ) {
        let already = matches!(self.walkmeshes.get(&id), Some(ObjectWalkmesh::Placeable(Some(_))));
        let Some(Thing::Placeable(o)) = self.objects.get_mut(&id) else {
            return;
        };
        let angle = (object::yaw(o.object.orientation()) as f64 * DEGREES) as f32;
        o.set_orientation(object::quaternion([0.0, 0.0, 1.0], angle));
        if already {
            return;
        }
        let is_corpse_bag = o.is_body_bag != 0
            || o.is_corpse != 0
            || o.object.tag.eq_ignore_ascii_case(b"bodybag")
            || o.template.starts_with(b"plc_corpse")
            || o.template.starts_with(b"invis_corpse");
        if is_corpse_bag {
            return;
        }
        let mesh = placeable_walkmesh(o, rules, files);
        let pos = o.object.position();
        let turned = mesh.as_ref().map(|m| placed(m, pos, object::quaternion([0.0, 0.0, 1.0], angle)));
        let (min, max) = turned.and_then(|t| tsl_walkmesh::mesh_bounding_box(&t.mesh)).unwrap_or(([0.0; 3], [0.0; 3]));
        if !self.statics.iter().any(|b| b.id == id.0) {
            add_static_bounding_box_to(&mut self.statics_capacity, &mut self.statics, StaticBox { min, max, id: id.0 });
        }
        self.walkmeshes.insert(id, ObjectWalkmesh::Placeable(mesh));
    }

    /// CSWSAreaOfEffectObject::AddToArea's tail: the area, the object list, the area's subarea list.
    pub fn insert_area_of_effect(&mut self, a: tsl_world::AreaOfEffect) {
        self.subareas.push(a.object.id);
        self.insert(Thing::AreaOfEffect(Box::new(a)));
    }

    /// An object into the area: its area id, then into the list (AddObjectToArea).
    /// (Its position is already the one AddToArea sets.)
    fn insert(&mut self, mut thing: Thing) {
        let id = thing.object().id;
        thing.object_mut().area = self.header.id;
        self.objects.insert(id, thing);
        self.add_to_list(id);
    }

    /// CSWSArea::ComputeHeight(point, use the face found, ...): the walkmesh's height under the
    /// point on the face GetRoom finds.
    fn walkmesh_height(&self, point: tsl_walkmesh::Vec3) -> Option<f32> {
        tsl_walkmesh::compute_height(&self.walkmesh, point, true, None).ok().map(|(z, _)| z)
    }
}

/// What AddToArea's lifts asked of the area while the object wasn't in it yet, applied once it is
/// (`apply`): AddObjectToArea, the subarea list, the static box; and the door's walkmeshes placed
/// where it stands.
struct Placing {
    area: u32,
    added: bool,
    subarea: bool,
    boxes: Vec<([f32; 3], [f32; 3])>,
    meshes: [Option<Bwm>; 3],
    placed: [Option<(tsl_walkmesh::Vec3, [f32; 4])>; 3],
}

impl Placing {
    fn new(area: u32) -> Placing {
        Placing { area, added: false, subarea: false, boxes: Vec::new(), meshes: [None, None, None], placed: [None; 3] }
    }

    /// The object (in the area's objects now) into the list and the subareas, its static boxes.
    fn apply<W: crate::area::Walkmesh>(&self, a: &mut Area<W>, id: ObjectId) {
        if !self.added {
            a.list.retain(|&o| o != id);
        }
        if self.subarea {
            a.subareas.push(id);
        }
        for (min, max) in &self.boxes {
            add_static_bounding_box_to(&mut a.statics_capacity, &mut a.statics, StaticBox { min: *min, max: *max, id: id.0 });
        }
    }
}

impl Life for Placing {
    fn area(&mut self, o: &object::Object) -> Option<u32> {
        (o.area.0 == self.area).then_some(self.area)
    }
    fn area_adds(&mut self, _: u32, _: u32, _: u32) {
        self.added = true;
    }
    fn area_removes(&mut self, _: u32, _: u32) {}
    fn subareas_append(&mut self, _: u32, _: u32) {
        self.subarea = true;
    }
    fn subareas_remove(&mut self, _: u32, _: u32) {}
    fn traps_count(&mut self, _: u32, _: u32) -> i32 {
        0
    }
    fn traps_remove(&mut self, _: u32, _: u32) {}
    fn ai_remove(&mut self, _: u32) {}
    fn module(&mut self) -> bool {
        false
    }
    fn lookup_remove(&mut self, _: &[u8], _: u32) {}
    fn free(&mut self, _: Freed) {}
}

impl door::Walkmeshes for Placing {
    fn add_static_box(&mut self, _: u32, _: u32, min: [f32; 3], max: [f32; 3]) {
        self.boxes.push((min, max));
    }
    fn remove_static_box(&mut self, _: u32, _: u32) {}
    fn place(&mut self, i: usize, position: [f32; 3], quaternion: [f32; 4]) {
        self.placed[i] = Some((position, quaternion));
    }
    /// CSWCollisionMesh::GetMeshBoundingBox: the placed walkmesh's box (tsl-walkmesh's
    /// `mesh_bounding_box`); a missing walkmesh or one without vertices answers 0 and writes none.
    fn mesh_box(&mut self, i: usize, min: &mut [f32; 3], max: &mut [f32; 3]) -> u32 {
        let (Some(mesh), Some((position, q))) = (self.meshes[i].as_ref(), self.placed[i]) else { return 0 };
        match tsl_walkmesh::mesh_bounding_box(&placed(mesh, position, q).mesh) {
            Some((lo, hi)) => {
                (*min, *max) = (lo, hi);
                1
            }
            None => 0,
        }
    }
    /// CSWCollisionMesh::GetMeshOutline on the closed walkmesh (subarea.rs's `mesh_outline`).
    fn mesh_outline(&mut self, corners: &mut [[f32; 3]; 4]) {
        if let (Some(mesh), Some((position, q))) = (self.meshes[0].as_ref(), self.placed[0])
            && let Some(outline) = crate::subarea::mesh_outline(&placed(mesh, position, q).mesh)
        {
            *corners = outline;
        }
    }
    fn drawing(&mut self) -> bool {
        false
    }
}

/// A model name from a 2DA as CResRef keeps it: lowercased, at most 16 characters.
fn resref(name: &[u8]) -> String {
    String::from_utf8_lossy(&name[..name.len().min(16)]).to_ascii_lowercase()
}

/// A walkmesh file, parsed.
fn load(files: &dyn Fn(&str, ResType) -> Option<Vec<u8>>, name: &str, ext: &str) -> Option<Bwm> {
    let restype = ResType::from_extension(ext)?;
    files(name, restype).and_then(|bytes| Bwm::parse(&bytes).ok())
}

/// CSWSDoor::LoadDoor's three walkmeshes (CSWDoorSurfaceMesh, GetResourceForBinaryWalkMesh:
/// the model and the door type, 0 closed, 1 and 2 open): the model from doortypes.2da's
/// "Model" for a door with an appearance, else genericdoors.2da's "ModelName" for its
/// GenericType.
fn door_walkmeshes(d: &Door, rules: &dyn Rules, files: &dyn Fn(&str, ResType) -> Option<Vec<u8>>) -> [Option<Bwm>; 3] {
    let model = if d.appearance != 0 {
        rules.string(Table::DoorTypes, d.appearance as i32, "Model")
    } else {
        rules.string(Table::GenericDoors, d.generic_type as i32, "ModelName")
    };
    let model = model.map(|(name, _)| resref(&name)).unwrap_or_default();
    std::array::from_fn(|kind| load(files, &resref(format!("{model}{kind}").as_bytes()), "dwk"))
}

/// CSWSPlaceable::AddToArea's walkmesh: placeables.2da's "ModelName" for its appearance.
fn placeable_walkmesh(p: &Placeable, rules: &dyn Rules, files: &dyn Fn(&str, ResType) -> Option<Vec<u8>>) -> Option<Bwm> {
    let (model, _) = rules.string(Table::Placeables, p.appearance as i32, "ModelName")?;
    load(files, &resref(&model), "pwk")
}
