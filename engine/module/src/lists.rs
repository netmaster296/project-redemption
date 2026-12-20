//! - the creature's template path doesn't read ObjectId (OBJECT_INVALID), and its position goes
//! through ComputeSafeLocation (20 m) before, which takes from_save as it is
//! there is no LoadObjectState (LoadCreature does that)
//! - items, waypoints, stores and areas of effect call LoadObjectState before AddToArea
//! doors, placeables and the triggers' sibling set the orientation from a bearing before it
//! - a placeable's AddToArea takes from_save as it is where the others take!from_save
//! - a door and a placeable with a trap append their id to the area's list at
//! the one LoadTriggers appends its traps to
//! - a sound has no LoadObjectState, and a non-template sound isn't positioned by LoadSounds
//! - an encounter whose Geometry fails is deleted, and its SpawnPointList is still handed to
//! LoadEncounterSpawnPoints with the deleted pointer cleared (a null `this`: a crash in the
//! exe, never reached by the install's GITs; `spawn_points` gets `None` there).
//!
//! "The list loaders" has the addresses and what checks each.

use crate::layout::INVALID;
use crate::triggers::Elements;

/// GetElementType's struct id for each list's elements.
pub mod struct_id {
    pub const CREATURE: u32 = 4;
    pub const ITEM: u32 = 0;
    pub const DOOR: u32 = 8;
    pub const ENCOUNTER: u32 = 7;
    pub const WAYPOINT: u32 = 5;
    pub const SOUND: u32 = 6;
    pub const PLACEABLE: u32 = 9;
    pub const STORE: u32 = 0xb;
    pub const AREA_EFFECT: u32 = 0xd;
}

/// The list labels GetList is given.
pub mod label {
    pub const CREATURES: &str = "Creature List";
    pub const ITEMS: &str = "List";
    pub const DOORS: &str = "Door List";
    pub const ENCOUNTERS: &str = "Encounter List";
    pub const WAYPOINTS: &str = "WaypointList";
    pub const SOUNDS: &str = "SoundList";
    pub const PLACEABLES: &str = "Placeable List";
    pub const STORES: &str = "StoreList";
    pub const AREA_EFFECTS: &str = "AreaEffectList";
}

/// The distance ComputeSafeLocation may move a creature.
pub const SAFE_LOCATION_RANGE: u32 = 0x41a0_0000;
/// The area's list of ids LoadDoors and LoadPlaceables append to (as LoadTriggers does its traps).
pub const AREA_TRAPS: usize = crate::triggers::AREA_TRAPS;
/// A door's trap flag and a placeable's.
pub const DOOR_TRAP: usize = 0x338;
pub const PLACEABLE_TRAP: usize = 0x2c8;
pub const DOOR_BEARING: usize = 0x2f4;
pub const PLACEABLE_BEARING: usize = 0x29c;
/// The threshold under which a store's orientation (1e-5) and an area of effect's (1e-4) is
/// replaced by (0, 1, 0), as float constants widened to doubles.
pub const STORE_LEAST: f32 = 1e-5;
pub const AREA_EFFECT_LEAST: f32 = 1e-4;

/// The three floats an element is asked for, with the labels ReadFieldFLOAT gets (each read's
/// default is 0.0; the bits come back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vector {
    /// XPosition, YPosition, ZPosition (items and waypoints read Z first, then Y, then X: the
    /// reads don't depend on each other).
    Position,
    /// "X", "Y", "Z" (doors and placeables).
    Short,
    /// XOrientation, YOrientation, ZOrientation.
    Orientation,
    /// OrientationX, OrientationY, OrientationZ (areas of effect).
    AreaEffectOrientation,
    /// PositionX, PositionY, PositionZ (areas of effect).
    AreaEffectPosition,
}

/// What every list loader asks of the GIT and the objects it makes.
pub trait Host {
    /// A list element (a CResStruct).
    type Element: Copy;
    /// An object under construction.
    type Object;
    /// GetList(top, label) (None: no list), then per index GetListElement (None where it
    /// fails) and GetElementType.
    fn elements(&mut self, list: &str) -> Option<Elements<Self::Element>>;
    /// ReadFieldDWORD(e, "ObjectId", OBJECT_INVALID).
    fn object_id(&mut self, e: Self::Element) -> u32;
    /// operator new and the kind's constructor (None: new failed).
    fn new_object(&mut self, id: u32) -> Option<Self::Object>;
    /// ReadFieldCResRef(e, label, ""): the resref when the field is there.
    fn template(&mut self, e: Self::Element, label: &str) -> Option<[u8; 16]>;
    /// The object's deleting destructor.
    fn delete(&mut self, o: Self::Object);
    /// CSWSObject::LoadObjectState(gff, e).
    fn load_object_state(&mut self, o: &mut Self::Object, e: Self::Element);
    /// Three ReadFieldFLOATs of the element.
    fn vector(&mut self, e: Self::Element, v: Vector) -> [u32; 3];
    /// The object is the area's now (the host keeps it).
    fn keep(&mut self, o: Self::Object);
}

/// The bits both kinds of "make it" share: a failed load deletes the object.
fn made<H: Host>(h: &mut H, e: H::Element, id: u32) -> Option<H::Object> {
    let _ = e;
    h.new_object(id)
}

// --- CSWSArea::LoadCreatures ---------------------------------------------------------

/// LoadCreatures' creature.
pub trait Creatures: Host {
    /// CSWSCreature::LoadCreature(gff, e, from_save).
    fn load(&mut self, o: &mut Self::Object, e: Self::Element, from_save: bool) -> bool;
    /// CSWSCreature::LoadFromTemplate(resref, 1).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
    /// CSWSArea::ComputeSafeLocation: the place it found, when it did.
    fn safe_location(&mut self, o: &Self::Object, p: [u32; 3]) -> Option<[u32; 3]>;
    /// : the creature joins the area (from_save as it is).
    fn add_to_area(&mut self, o: &mut Self::Object, p: [u32; 3], from_save: bool);
    /// CSWSObject::SetOrientation(v).
    fn set_orientation(&mut self, o: &mut Self::Object, v: [u32; 3]);
}

/// CSWSArea::LoadCreatures(gff, top, from_save, use_templates).
pub fn load_creatures<H: Creatures>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::CREATURES) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::CREATURE {
            continue;
        }
        let mut o = if !use_templates {
            let id = h.object_id(e);
            let Some(mut o) = made(h, e, id) else { continue };
            if !h.load(&mut o, e, from_save) {
                h.delete(o);
                continue;
            }
            o
        } else {
            let Some(mut o) = made(h, e, INVALID) else { continue };
            let loaded = match h.template(e, "TemplateResRef") {
                Some(resref) => h.load_from_template(&mut o, &resref),
                None => false,
            };
            if !loaded {
                h.delete(o);
                continue;
            }
            o
        };
        let mut p = h.vector(e, Vector::Position);
        if let Some(safe) = h.safe_location(&o, p) {
            p = safe;
        }
        h.add_to_area(&mut o, p, from_save);
        let v = h.vector(e, Vector::Orientation);
        h.set_orientation(&mut o, v);
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadItems --------------------------------------------------------------

/// LoadItems' item.
pub trait Items: Host {
    /// CSWSItem::LoadItem(gff, e).
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSItem::LoadFromTemplate(resref).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
    /// CSWSItem::AddToArea(area, x, y, z, run_scripts).
    fn add_to_area(&mut self, o: &mut Self::Object, p: [u32; 3], run_scripts: bool);
    /// CSWSObject::SetOrientation(v).
    fn set_orientation(&mut self, o: &mut Self::Object, v: [u32; 3]);
}

/// CSWSArea::LoadItems(gff, top, from_save, use_templates).
pub fn load_items<H: Items>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::ITEMS) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::ITEM {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        let loaded = if !use_templates {
            h.load(&mut o, e)
        } else {
            match h.template(e, "TemplateResRef") {
                Some(resref) => h.load_from_template(&mut o, &resref),
                None => false,
            }
        };
        if !loaded {
            h.delete(o);
            continue;
        }
        if from_save {
            h.load_object_state(&mut o, e);
        }
        let p = h.vector(e, Vector::Position);
        h.add_to_area(&mut o, p, !from_save);
        let v = h.vector(e, Vector::Orientation);
        h.set_orientation(&mut o, v);
        h.keep(o);
    }
    1
}


/// LoadDoors' door.
pub trait Doors: Host {
    /// CSWSDoor::LoadDoor(gff, e, 0).
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSDoor::LoadFromTemplate(resref).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
    /// reads after a template: TransitionDestination (the template's as the
    /// default), LinkedTo, LinkedToFlags, LinkedToModule (CopyToString), UseTweakColor
    /// TweakColor and the Tag when there (lower case).
    fn git_fields(&mut self, o: &mut Self::Object, e: Self::Element);
    fn register_in_module(&mut self, o: &mut Self::Object);
    /// ReadFieldFLOAT(e, "Bearing", 0.0): the bits.
    fn bearing(&mut self, e: Self::Element) -> u32;
    /// The door's = the bearing, and CSWSDoor::SetOrientation(Quaternion(0, 0, 1, bearing)).
    fn set_bearing(&mut self, o: &mut Self::Object, bearing: u32);
    /// CSWSDoor::AddToArea(area, x, y, z, run_scripts).
    fn add_to_area(&mut self, o: &mut Self::Object, p: [u32; 3], run_scripts: bool);
    /// The door's.
    fn has_trap(&mut self, o: &Self::Object) -> bool;
    fn add_trap(&mut self, o: &Self::Object);
}

pub fn load_door_entry<H: Doors>(h: &mut H, o: &mut H::Object, e: H::Element, use_templates: bool) -> bool {
    let loaded = if !use_templates {
        h.load(o, e)
    } else {
        match h.template(e, "TemplateResRef") {
            Some(resref) if h.load_from_template(o, &resref) => {
                h.git_fields(o, e);
                true
            }
            _ => false,
        }
    };
    if loaded {
        h.register_in_module(o);
    }
    loaded
}

/// CSWSArea::LoadDoors(gff, top, from_save, use_templates).
pub fn load_doors<H: Doors>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::DOORS) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::DOOR {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        if !load_door_entry(h, &mut o, e, use_templates) {
            h.delete(o);
            continue;
        }
        let bearing = h.bearing(e);
        h.set_bearing(&mut o, bearing);
        if from_save {
            h.load_object_state(&mut o, e);
        }
        let p = h.vector(e, Vector::Short);
        h.add_to_area(&mut o, p, !from_save);
        if h.has_trap(&o) {
            h.add_trap(&o);
        }
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadEncounters ---------------------------------------------------------

/// LoadEncounters' encounter.
pub trait Encounters: Host {
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSEncounter::LoadFromTemplate(resref, 0, 0).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
    /// CSWSObject::SetPosition(p, 1, 1, 0).
    fn set_position(&mut self, o: &mut Self::Object, p: [u32; 3]);
    /// GetList(e, "Geometry") and, when there, CSWSEncounter::LoadEncounterGeometry (None: no
    /// list; Some(false): it failed).
    fn geometry(&mut self, o: &mut Self::Object, e: Self::Element) -> Option<bool>;
    /// GetList(e, "SpawnPointList") and, when there, CSWSEncounter::LoadEncounterSpawnPoints
    fn spawn_points(&mut self, o: Option<&mut Self::Object>, e: Self::Element);
    /// CSWSEncounter::AddToArea(area, the encounter's own x, y, z, run_scripts).
    fn add_to_area(&mut self, o: &mut Self::Object, run_scripts: bool);
}

/// CSWSArea::LoadEncounters(gff, top, from_save, use_templates).
pub fn load_encounters<H: Encounters>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::ENCOUNTERS) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::ENCOUNTER {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        if !use_templates {
            if !h.load(&mut o, e) {
                h.delete(o);
                continue;
            }
        } else {
            let loaded = match h.template(e, "TemplateResRef") {
                Some(resref) => h.load_from_template(&mut o, &resref),
                None => false,
            };
            if !loaded {
                h.delete(o);
                continue;
            }
            let p = h.vector(e, Vector::Position);
            h.set_position(&mut o, p);
            if h.geometry(&mut o, e) == Some(false) {
                h.delete(o);
                h.spawn_points(None, e);
                continue;
            }
            h.spawn_points(Some(&mut o), e);
        }
        if from_save {
            h.load_object_state(&mut o, e);
        }
        h.add_to_area(&mut o, !from_save);
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadWaypoints ----------------------------------------------------------

/// LoadWaypoints' waypoint.
pub trait Waypoints: Host {
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSWaypoint::AddToArea(area, x, y, z, run_scripts).
    fn add_to_area(&mut self, o: &mut Self::Object, p: [u32; 3], run_scripts: bool);
    fn position_of(&mut self, o: &Self::Object) -> [u32; 3];
    /// ComputeHeight(&p, 1, 0, 0): a float, in x87's return value (the bits).
    fn compute_height(&mut self, p: [u32; 3]) -> u32;
    /// CSWSObject::SetPosition(p, 1, 1, 0).
    fn set_position(&mut self, o: &mut Self::Object, p: [u32; 3]);
}

/// CSWSArea::LoadWaypoints(gff, top, from_save, <unused>).
pub fn load_waypoints<H: Waypoints>(h: &mut H, from_save: bool) -> u32 {
    let Some(elements) = h.elements(label::WAYPOINTS) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::WAYPOINT {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        if !h.load(&mut o, e) {
            h.delete(o);
            continue;
        }
        if from_save {
            h.load_object_state(&mut o, e);
        }
        let p = h.vector(e, Vector::Position);
        h.add_to_area(&mut o, p, !from_save);
        let mut q = h.position_of(&o);
        q[2] = h.compute_height(q);
        h.set_position(&mut o, q);
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadSounds -------------------------------------------------------------

/// LoadSounds' sound object.
pub trait Sounds: Host {
    /// Load(gff, e).
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSSoundObject::LoadFromTemplate(resref).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
    /// ReadFieldDWORD(e, "GeneratedType", 0) into the sound's (a byte).
    fn generated_type(&mut self, o: &mut Self::Object, e: Self::Element);
    /// CSWSObject::SetPosition(p, 1, 1, 0).
    fn set_position(&mut self, o: &mut Self::Object, p: [u32; 3]);
    /// CSWSSoundObject::AddToArea(area, run_scripts).
    fn add_to_area(&mut self, o: &mut Self::Object, run_scripts: bool);
}

/// CSWSArea::LoadSounds(gff, top, from_save, use_templates).
pub fn load_sounds<H: Sounds>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::SOUNDS) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::SOUND {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        if !use_templates {
            if !h.load(&mut o, e) {
                h.delete(o);
                continue;
            }
        } else {
            let loaded = match h.template(e, "TemplateResRef") {
                Some(resref) => h.load_from_template(&mut o, &resref),
                None => false,
            };
            if !loaded {
                h.delete(o);
                continue;
            }
            h.generated_type(&mut o, e);
            let p = h.vector(e, Vector::Position);
            h.set_position(&mut o, p);
        }
        h.add_to_area(&mut o, !from_save);
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadPlaceables ---------------------------------------------------------

/// LoadPlaceables' placeable.
pub trait Placeables: Host {
    /// CSWSPlaceable::LoadPlaceable(gff, e, 0).
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSPlaceable::LoadFromTemplate(resref, 1).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
    fn tweak_color(&mut self, o: &mut Self::Object, e: Self::Element);
    /// ReadFieldFLOAT(e, "Bearing", 0.0): the bits.
    fn bearing(&mut self, e: Self::Element) -> u32;
    /// The placeable's = the bearing, and CSWSPlaceable::SetOrientation(Quaternion(0, 0
    /// 1, bearing)).
    fn set_bearing(&mut self, o: &mut Self::Object, bearing: u32);
    /// CSWSPlaceable::AddToArea(area, &p, flag): the flag is from_save as it is.
    fn add_to_area(&mut self, o: &mut Self::Object, p: [u32; 3], from_save: bool);
    /// The placeable's.
    fn has_trap(&mut self, o: &Self::Object) -> bool;
    fn add_trap(&mut self, o: &Self::Object);
}

/// CSWSArea::LoadPlaceables(gff, top, from_save, use_templates).
pub fn load_placeables<H: Placeables>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::PLACEABLES) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::PLACEABLE {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        if !use_templates {
            if !h.load(&mut o, e) {
                h.delete(o);
                continue;
            }
        } else {
            let loaded = match h.template(e, "TemplateResRef") {
                Some(resref) => h.load_from_template(&mut o, &resref),
                None => false,
            };
            if !loaded {
                h.delete(o);
                continue;
            }
            h.tweak_color(&mut o, e);
        }
        let bearing = h.bearing(e);
        h.set_bearing(&mut o, bearing);
        if from_save {
            h.load_object_state(&mut o, e);
        }
        let p = h.vector(e, Vector::Short);
        h.add_to_area(&mut o, p, from_save);
        if h.has_trap(&o) {
            h.add_trap(&o);
        }
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadStores -------------------------------------------------------------

/// What LoadStores and LoadAreaEffects do with the three orientation floats they read and
/// where they add the object.
pub trait Faced: Host {
    /// The orientation worked out from the three floats read: (0, 1, 0) when x*x + y*y + z*z is
    /// at most `least` (a float constant compared as a double) or a NaN, else normalize(v). The
    /// arithmetic is x87's.
    fn facing(&mut self, v: [u32; 3], least: f32) -> [u32; 3];
    /// CSWSObject::SetOrientation(v).
    fn set_orientation(&mut self, o: &mut Self::Object, v: [u32; 3]);
    /// The kind's AddToArea(area, x, y, z, run_scripts).
    fn add_to_area(&mut self, o: &mut Self::Object, p: [u32; 3], run_scripts: bool);
}

/// LoadStores' store.
pub trait Stores: Faced {
    /// CSWSStore::LoadStore(gff, e, 0).
    fn load(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
    /// CSWSStore::LoadFromTemplate(resref, 1).
    fn load_from_template(&mut self, o: &mut Self::Object, resref: &[u8; 16]) -> bool;
}

/// CSWSArea::LoadStores(gff, top, from_save, use_templates). The template is named by "ResRef".
pub fn load_stores<H: Stores>(h: &mut H, from_save: bool, use_templates: bool) -> u32 {
    let Some(elements) = h.elements(label::STORES) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::STORE {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        let loaded = if !use_templates {
            h.load(&mut o, e)
        } else {
            match h.template(e, "ResRef") {
                Some(resref) => h.load_from_template(&mut o, &resref),
                None => false,
            }
        };
        if !loaded {
            h.delete(o);
            continue;
        }
        let v = h.vector(e, Vector::Orientation);
        let v = h.facing(v, STORE_LEAST);
        h.set_orientation(&mut o, v);
        if from_save {
            h.load_object_state(&mut o, e);
        }
        let p = h.vector(e, Vector::Position);
        h.add_to_area(&mut o, p, !from_save);
        h.keep(o);
    }
    1
}

// --- CSWSArea::LoadAreaEffects --------------------------------------------------------

/// LoadAreaEffects' area of effect.
pub trait AreaEffects: Faced {
    /// LoadEffect(gff, e).
    fn load_effect(&mut self, o: &mut Self::Object, e: Self::Element) -> bool;
}

/// CSWSArea::LoadAreaEffects(gff, top, from_save, <unused>).
pub fn load_area_effects<H: AreaEffects>(h: &mut H, from_save: bool) -> u32 {
    let Some(elements) = h.elements(label::AREA_EFFECTS) else { return 1 };
    for (e, kind) in elements.into_iter().flatten() {
        if kind != struct_id::AREA_EFFECT {
            continue;
        }
        let id = h.object_id(e);
        let Some(mut o) = made(h, e, id) else { continue };
        if !h.load_effect(&mut o, e) {
            h.delete(o);
            continue;
        }
        let v = h.vector(e, Vector::AreaEffectOrientation);
        let v = h.facing(v, AREA_EFFECT_LEAST);
        h.set_orientation(&mut o, v);
        if from_save {
            h.load_object_state(&mut o, e);
        }
        let p = h.vector(e, Vector::AreaEffectPosition);
        h.add_to_area(&mut o, p, !from_save);
        h.keep(o);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One element of a list: its struct id and what the host answers for it.
    #[derive(Clone, Copy, Default)]
    struct Cfg {
        id: u32,
        loads: bool,
        template: Option<u8>,
        trap: bool,
        geometry: Option<bool>,
        spawn: bool,
        safe: bool,
    }

    struct Mock {
        elements: Vec<Option<(u32, Cfg)>>,
        calls: Vec<String>,
        kept: Vec<u32>,
    }

    /// An object under construction: its element and id.
    struct Obj {
        e: usize,
        id: u32,
    }

    impl Mock {
        fn new(kind: u32, cfgs: &[Cfg]) -> Mock {
            Mock { elements: cfgs.iter().map(|c| Some((kind, *c))).collect(), calls: Vec::new(), kept: Vec::new() }
        }
        fn cfg(&self, e: usize) -> Cfg {
            self.elements[e].unwrap().1
        }
        fn note(&mut self, s: impl Into<String>) {
            self.calls.push(s.into());
        }
    }

    impl Host for Mock {
        type Element = usize;
        type Object = Obj;
        fn elements(&mut self, list: &str) -> Option<Elements<usize>> {
            self.note(format!("list {list}"));
            Some(self.elements.iter().enumerate().map(|(i, e)| e.map(|e| (i, e.0))).collect())
        }
        fn object_id(&mut self, e: usize) -> u32 {
            self.note(format!("id {e}"));
            self.cfg(e).id
        }
        fn new_object(&mut self, id: u32) -> Option<Obj> {
            self.note(format!("new {id:#x}"));
            Some(Obj { e: usize::MAX, id })
        }
        fn template(&mut self, e: usize, label: &str) -> Option<[u8; 16]> {
            self.note(format!("template {e} {label}"));
            self.cfg(e).template.map(|b| [b; 16])
        }
        fn delete(&mut self, o: Obj) {
            self.note(format!("delete {:#x}", o.id));
        }
        fn load_object_state(&mut self, o: &mut Obj, e: usize) {
            let _ = o;
            self.note(format!("state {e}"));
        }
        fn vector(&mut self, e: usize, v: Vector) -> [u32; 3] {
            self.note(format!("vector {v:?} {e}"));
            [e as u32 + 1; 3]
        }
        fn keep(&mut self, o: Obj) {
            self.note("keep");
            self.kept.push(o.id);
        }
    }

    /// The element a resref byte names (the mock's templates are one byte each).
    fn by_template(m: &Mock, r: &[u8; 16]) -> usize {
        m.elements.iter().position(|x| x.and_then(|x| x.1.template) == Some(r[0])).unwrap()
    }

    impl Creatures for Mock {
        fn load(&mut self, o: &mut Obj, e: usize, from_save: bool) -> bool {
            o.e = e;
            self.note(format!("load {e} save {from_save}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("from template {}", r[0]));
            self.cfg(o.e).loads
        }
        fn safe_location(&mut self, o: &Obj, p: [u32; 3]) -> Option<[u32; 3]> {
            self.note(format!("safe {:?}", p[0]));
            self.cfg(o.e).safe.then_some([9; 3])
        }
        fn add_to_area(&mut self, _: &mut Obj, p: [u32; 3], from_save: bool) {
            self.note(format!("add creature {} {from_save}", p[0]));
        }
        fn set_orientation(&mut self, _: &mut Obj, v: [u32; 3]) {
            self.note(format!("orientation {}", v[0]));
        }
    }

    impl Items for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load {e}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("from template {}", r[0]));
            self.cfg(o.e).loads
        }
        fn add_to_area(&mut self, _: &mut Obj, p: [u32; 3], run: bool) {
            self.note(format!("add item {} {run}", p[0]));
        }
        fn set_orientation(&mut self, _: &mut Obj, v: [u32; 3]) {
            self.note(format!("orientation {}", v[0]));
        }
    }

    impl Doors for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load door {e}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("door from template {}", r[0]));
            self.cfg(o.e).loads
        }
        fn git_fields(&mut self, _: &mut Obj, e: usize) {
            self.note(format!("git fields {e}"));
        }
        fn register_in_module(&mut self, o: &mut Obj) {
            self.note(format!("register {:#x}", o.id));
        }
        fn bearing(&mut self, e: usize) -> u32 {
            self.note(format!("bearing {e}"));
            e as u32
        }
        fn set_bearing(&mut self, _: &mut Obj, b: u32) {
            self.note(format!("set bearing {b}"));
        }
        fn add_to_area(&mut self, _: &mut Obj, p: [u32; 3], run: bool) {
            self.note(format!("add door {} {run}", p[0]));
        }
        fn has_trap(&mut self, o: &Obj) -> bool {
            self.cfg(o.e).trap
        }
        fn add_trap(&mut self, o: &Obj) {
            self.note(format!("trap {:#x}", o.id));
        }
    }

    impl Encounters for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load encounter {e}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("encounter from template {}", r[0]));
            self.cfg(o.e).loads
        }
        fn set_position(&mut self, _: &mut Obj, p: [u32; 3]) {
            self.note(format!("set position {}", p[0]));
        }
        fn geometry(&mut self, o: &mut Obj, _: usize) -> Option<bool> {
            self.note("geometry");
            self.cfg(o.e).geometry
        }
        fn spawn_points(&mut self, o: Option<&mut Obj>, e: usize) {
            if self.cfg(e).spawn {
                self.note(format!("spawn points {}", if o.is_some() { "on the encounter" } else { "on null" }));
            }
        }
        fn add_to_area(&mut self, _: &mut Obj, run: bool) {
            self.note(format!("add encounter {run}"));
        }
    }

    impl Waypoints for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load waypoint {e}"));
            self.cfg(e).loads
        }
        fn add_to_area(&mut self, _: &mut Obj, p: [u32; 3], run: bool) {
            self.note(format!("add waypoint {} {run}", p[0]));
        }
        fn position_of(&mut self, _: &Obj) -> [u32; 3] {
            [5, 6, 7]
        }
        fn compute_height(&mut self, p: [u32; 3]) -> u32 {
            self.note(format!("height {p:?}"));
            70
        }
        fn set_position(&mut self, _: &mut Obj, p: [u32; 3]) {
            self.note(format!("set position {p:?}"));
        }
    }

    impl Sounds for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load sound {e}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("sound from template {}", r[0]));
            self.cfg(o.e).loads
        }
        fn generated_type(&mut self, _: &mut Obj, e: usize) {
            self.note(format!("generated type {e}"));
        }
        fn set_position(&mut self, _: &mut Obj, p: [u32; 3]) {
            self.note(format!("set position {}", p[0]));
        }
        fn add_to_area(&mut self, _: &mut Obj, run: bool) {
            self.note(format!("add sound {run}"));
        }
    }

    impl Placeables for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load placeable {e}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("placeable from template {}", r[0]));
            self.cfg(o.e).loads
        }
        fn tweak_color(&mut self, _: &mut Obj, e: usize) {
            self.note(format!("tweak colour {e}"));
        }
        fn bearing(&mut self, e: usize) -> u32 {
            self.note(format!("bearing {e}"));
            e as u32
        }
        fn set_bearing(&mut self, _: &mut Obj, b: u32) {
            self.note(format!("set bearing {b}"));
        }
        fn add_to_area(&mut self, _: &mut Obj, p: [u32; 3], from_save: bool) {
            self.note(format!("add placeable {} {from_save}", p[0]));
        }
        fn has_trap(&mut self, o: &Obj) -> bool {
            self.cfg(o.e).trap
        }
        fn add_trap(&mut self, o: &Obj) {
            self.note(format!("trap {:#x}", o.id));
        }
    }

    impl Faced for Mock {
        fn facing(&mut self, v: [u32; 3], least: f32) -> [u32; 3] {
            self.note(format!("facing {} {least:e}", v[0]));
            [100 + v[0]; 3]
        }
        fn set_orientation(&mut self, _: &mut Obj, v: [u32; 3]) {
            self.note(format!("orientation {}", v[0]));
        }
        fn add_to_area(&mut self, _: &mut Obj, p: [u32; 3], run: bool) {
            self.note(format!("add store {} {run}", p[0]));
        }
    }

    impl Stores for Mock {
        fn load(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load store {e}"));
            self.cfg(e).loads
        }
        fn load_from_template(&mut self, o: &mut Obj, r: &[u8; 16]) -> bool {
            o.e = by_template(self, r);
            self.note(format!("store from template {}", r[0]));
            self.cfg(o.e).loads
        }
    }

    impl AreaEffects for Mock {
        fn load_effect(&mut self, o: &mut Obj, e: usize) -> bool {
            o.e = e;
            self.note(format!("load effect {e}"));
            self.cfg(e).loads
        }
    }

    const OK: Cfg = Cfg { id: 0x10, loads: true, template: None, trap: false, geometry: None, spawn: false, safe: false };

    #[test]
    fn creatures_saved_and_templated() {
        // A saved list: the id is read, LoadCreature fails on the second (deleted), the third has
        // another struct id (skipped), the fourth fails to read (skipped).
        let mut m = Mock::new(struct_id::CREATURE, &[OK, Cfg { id: 0x11, loads: false, ..OK }, OK, OK]);
        m.elements[2] = Some((5, OK));
        m.elements[3] = None;
        assert_eq!(load_creatures(&mut m, true, false), 1);
        assert_eq!(
            m.calls,
            [
                "list Creature List",
                "id 0",
                "new 0x10",
                "load 0 save true",
                "vector Position 0",
                "safe 1",
                "add creature 1 true",
                "vector Orientation 0",
                "orientation 1",
                "keep",
                "id 1",
                "new 0x11",
                "load 1 save true",
                "delete 0x11"
            ]
        );
        // Templates: the id isn't read (OBJECT_INVALID), the resref is; a missing resref deletes;
        // ComputeSafeLocation's answer replaces the position.
        let invalid = INVALID;
        let mut m = Mock::new(struct_id::CREATURE, &[Cfg { template: Some(7), safe: true, ..OK }, Cfg { template: None, ..OK }]);
        load_creatures(&mut m, false, true);
        assert_eq!(
            m.calls,
            [
                "list Creature List",
                &format!("new {invalid:#x}"),
                "template 0 TemplateResRef",
                "from template 7",
                "vector Position 0",
                "safe 1",
                "add creature 9 false",
                "vector Orientation 0",
                "orientation 1",
                "keep",
                &format!("new {invalid:#x}"),
                "template 1 TemplateResRef",
                &format!("delete {invalid:#x}"),
            ]
        );
    }

    #[test]
    fn items_state_comes_before_the_position() {
        let mut m = Mock::new(struct_id::ITEM, &[OK, Cfg { template: Some(3), ..OK }]);
        assert_eq!(load_items(&mut m, true, false), 1);
        assert_eq!(m.calls[..9], ["list List", "id 0", "new 0x10", "load 0", "state 0", "vector Position 0", "add item 1 false", "vector Orientation 0", "orientation 1"]);
        let mut m = Mock::new(struct_id::ITEM, &[Cfg { template: Some(3), ..OK }]);
        load_items(&mut m, false, true);
        assert_eq!(m.calls, ["list List", "id 0", "new 0x10", "template 0 TemplateResRef", "from template 3", "vector Position 0", "add item 1 true", "vector Orientation 0", "orientation 1", "keep"]);
    }

    #[test]
    fn doors_the_entry_registers_and_traps_join_the_area() {
        let mut m = Mock::new(struct_id::DOOR, &[Cfg { template: Some(2), trap: true, ..OK }, Cfg { loads: false, template: Some(3), ..OK }, Cfg { template: None, ..OK }]);
        assert_eq!(load_doors(&mut m, false, true), 1);
        assert_eq!(
            m.calls,
            [
                "list Door List",
                "id 0",
                "new 0x10",
                "template 0 TemplateResRef",
                "door from template 2",
                "git fields 0",
                "register 0x10",
                "bearing 0",
                "set bearing 0",
                "vector Short 0",
                "add door 1 true",
                "trap 0x10",
                "keep",
                "id 1",
                "new 0x10",
                "template 1 TemplateResRef",
                "door from template 3",
                "delete 0x10",
                "id 2",
                "new 0x10",
                "template 2 TemplateResRef",
                "delete 0x10"
            ]
        );
        // A save: LoadDoor on the element, LoadObjectState between the bearing and the position.
        let mut m = Mock::new(struct_id::DOOR, &[OK]);
        load_doors(&mut m, true, false);
        assert_eq!(m.calls, ["list Door List", "id 0", "new 0x10", "load door 0", "register 0x10", "bearing 0", "set bearing 0", "state 0", "vector Short 0", "add door 1 false", "keep"]);
    }

    #[test]
    fn encounters_geometry_failure_leaves_the_spawn_points_on_null() {
        let t = |n: u8| Cfg { template: Some(n), spawn: true, ..OK };
        let mut m = Mock::new(struct_id::ENCOUNTER, &[t(1), Cfg { geometry: Some(false), ..t(2) }, Cfg { geometry: Some(true), ..t(3) }]);
        assert_eq!(load_encounters(&mut m, false, true), 1);
        assert_eq!(
            m.calls,
            [
                "list Encounter List",
                "id 0",
                "new 0x10",
                "template 0 TemplateResRef",
                "encounter from template 1",
                "vector Position 0",
                "set position 1",
                "geometry",
                "spawn points on the encounter",
                "add encounter true",
                "keep",
                "id 1",
                "new 0x10",
                "template 1 TemplateResRef",
                "encounter from template 2",
                "vector Position 1",
                "set position 2",
                "geometry",
                "delete 0x10",
                "spawn points on null",
                "id 2",
                "new 0x10",
                "template 2 TemplateResRef",
                "encounter from template 3",
                "vector Position 2",
                "set position 3",
                "geometry",
                "spawn points on the encounter",
                "add encounter true",
                "keep"
            ]
        );
        // A saved GIT: alone (no position, geometry or spawn points here), the state, AddToArea.
        let mut m = Mock::new(struct_id::ENCOUNTER, &[OK]);
        load_encounters(&mut m, true, false);
        assert_eq!(m.calls, ["list Encounter List", "id 0", "new 0x10", "load encounter 0", "state 0", "add encounter false", "keep"]);
    }

    #[test]
    fn waypoints_get_their_height_after_the_area_has_them() {
        let mut m = Mock::new(struct_id::WAYPOINT, &[OK, Cfg { loads: false, ..OK }]);
        assert_eq!(load_waypoints(&mut m, true), 1);
        assert_eq!(
            m.calls,
            [
                "list WaypointList",
                "id 0",
                "new 0x10",
                "load waypoint 0",
                "state 0",
                "vector Position 0",
                "add waypoint 1 false",
                "height [5, 6, 7]",
                "set position [5, 6, 70]",
                "keep",
                "id 1",
                "new 0x10",
                "load waypoint 1",
                "delete 0x10"
            ]
        );
    }

    #[test]
    fn sounds_have_no_state_and_a_saved_sound_is_not_positioned() {
        let mut m = Mock::new(struct_id::SOUND, &[OK]);
        load_sounds(&mut m, true, false);
        assert_eq!(m.calls, ["list SoundList", "id 0", "new 0x10", "load sound 0", "add sound false", "keep"]);
        let mut m = Mock::new(struct_id::SOUND, &[Cfg { template: Some(4), ..OK }]);
        load_sounds(&mut m, false, true);
        assert_eq!(
            m.calls,
            ["list SoundList", "id 0", "new 0x10", "template 0 TemplateResRef", "sound from template 4", "generated type 0", "vector Position 0", "set position 1", "add sound true", "keep"]
        );
    }

    #[test]
    fn placeables_pass_from_save_as_it_is() {
        let mut m = Mock::new(struct_id::PLACEABLE, &[Cfg { template: Some(5), trap: true, ..OK }]);
        load_placeables(&mut m, false, true);
        assert_eq!(
            m.calls,
            [
                "list Placeable List",
                "id 0",
                "new 0x10",
                "template 0 TemplateResRef",
                "placeable from template 5",
                "tweak colour 0",
                "bearing 0",
                "set bearing 0",
                "vector Short 0",
                "add placeable 1 false",
                "trap 0x10",
                "keep"
            ]
        );
        let mut m = Mock::new(struct_id::PLACEABLE, &[OK]);
        load_placeables(&mut m, true, false);
        assert_eq!(
            m.calls,
            ["list Placeable List", "id 0", "new 0x10", "load placeable 0", "bearing 0", "set bearing 0", "state 0", "vector Short 0", "add placeable 1 true", "keep"]
        );
    }

    #[test]
    fn stores_and_areas_of_effect_face_before_the_state() {
        let mut m = Mock::new(struct_id::STORE, &[Cfg { template: Some(6), ..OK }]);
        load_stores(&mut m, true, true);
        assert_eq!(
            m.calls,
            [
                "list StoreList",
                "id 0",
                "new 0x10",
                "template 0 ResRef",
                "store from template 6",
                "vector Orientation 0",
                "facing 1 1e-5",
                "orientation 101",
                "state 0",
                "vector Position 0",
                "add store 1 false",
                "keep"
            ]
        );
        let mut m = Mock::new(struct_id::AREA_EFFECT, &[OK, Cfg { loads: false, ..OK }]);
        assert_eq!(load_area_effects(&mut m, true), 1);
        assert_eq!(
            m.calls,
            [
                "list AreaEffectList",
                "id 0",
                "new 0x10",
                "load effect 0",
                "vector AreaEffectOrientation 0",
                "facing 1 1e-4",
                "orientation 101",
                "state 0",
                "vector AreaEffectPosition 0",
                "add store 1 false",
                "keep",
                "id 1",
                "new 0x10",
                "load effect 1",
                "delete 0x10"
            ]
        );
    }

    #[test]
    fn a_missing_list_is_nothing() {
        struct None_;
        impl Host for None_ {
            type Element = u32;
            type Object = ();
            fn elements(&mut self, _: &str) -> Option<Elements<u32>> {
                None
            }
            fn object_id(&mut self, _: u32) -> u32 {
                unreachable!()
            }
            fn new_object(&mut self, _: u32) -> Option<()> {
                unreachable!()
            }
            fn template(&mut self, _: u32, _: &str) -> Option<[u8; 16]> {
                unreachable!()
            }
            fn delete(&mut self, _: ()) {}
            fn load_object_state(&mut self, _: &mut (), _: u32) {}
            fn vector(&mut self, _: u32, _: Vector) -> [u32; 3] {
                unreachable!()
            }
            fn keep(&mut self, _: ()) {}
        }
        impl Items for None_ {
            fn load(&mut self, _: &mut (), _: u32) -> bool {
                unreachable!()
            }
            fn load_from_template(&mut self, _: &mut (), _: &[u8; 16]) -> bool {
                unreachable!()
            }
            fn add_to_area(&mut self, _: &mut (), _: [u32; 3], _: bool) {}
            fn set_orientation(&mut self, _: &mut (), _: [u32; 3]) {}
        }
        assert_eq!(load_items(&mut None_, true, true), 1);
    }
}
