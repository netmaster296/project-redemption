//! The list loaders (tsl-module's `lists`, the lifts of CSWSArea::LoadCreatures ... LoadAreaEffects)
//! over tsl-world's loaders: one `Listed<T>` per list, whose `Host` is the GIT's struct and the
//! constructor counter, and whose per-kind trait is the kind's own loaders. Not modelled (the
//! host's methods do nothing or answer what the lift needs): a saved object's LoadObjectState
//! (its effects, variables and actions), ComputeSafeLocation (the creature stays at the GIT's
//! position), ComputeHeight (a waypoint keeps its Z), the door's registration in the module's tag
//! tables and a door's and a placeable's entry in the area's trap list.

use tsl_module::lists::{self, Vector};

use super::{Kind, Load, restype};
use crate::area_objects_life;
use crate::aoe::AreaOfEffect;
use crate::creature::Creature;
use crate::door::Door;
use crate::encounter::Encounter;
use crate::gff::{Reader, Reads};
use crate::item::Item;
use crate::object::{self, ORIENTATION_LABELS, ObjectId, POSITION_LABELS};
use crate::placeable::Placeable;
use crate::sound::Sound;
use crate::store::Store;
use crate::waypoint::Waypoint;

/// An object a list loader makes.
pub(super) trait Made {
    const KIND: Kind;
    fn make(id: ObjectId, rules: &dyn crate::rules::Rules) -> Self;
    /// The constructor handed `asked` (the GIT entry's ObjectId, or OBJECT_INVALID), which took
    /// `id`: most classes' constructors don't look at what they were handed.
    fn make_asked(id: ObjectId, _asked: u32, rules: &dyn crate::rules::Rules) -> Self
    where
        Self: Sized,
    {
        Self::make(id, rules)
    }
    fn base(&mut self) -> &mut object::Object;
}

/// The constructors' calls over the GIT loader: the id the constructor counter gave.
struct Built(u32);

impl crate::object_life::placeable::Construct for Built {
    fn object(&mut self, _: u8, _: u32) -> u32 {
        self.0
    }
    fn ai_add(&mut self, _: u32) {}
    fn new_repository(&mut self, _: u32) -> Option<u32> {
        Some(1)
    }
}

/// A template the GIT's loaders open (`Load::with_template`) as object_life's LoadFromTemplate
/// asks for it: `open` runs the class's loader on the template's top struct when it is there,
/// `load` answers what the loader answered.
pub(super) struct GitTemplate<'x, 'a, F> {
    load: &'x mut Load<'a>,
    restype: u16,
    loader: F,
    answer: u32,
}

impl<'x, 'a, F: FnMut(&mut Load<'a>, &dyn Reader, u32) -> u32> GitTemplate<'x, 'a, F> {
    pub(super) fn new(load: &'x mut Load<'a>, restype: u16, loader: F) -> Self {
        GitTemplate { load, restype, loader, answer: 0 }
    }
}

impl<'a, F: FnMut(&mut Load<'a>, &dyn Reader, u32) -> u32> crate::object_life::Template for GitTemplate<'_, 'a, F> {
    fn open(&mut self, _: u16, _: &[u8; 4], resref: &[u8; 16]) -> Option<bool> {
        let GitTemplate { load, restype, loader, answer } = self;
        let mut got = 0;
        let there = load.with_template(resref, *restype, &mut |l, r, top| got = loader(l, r, top));
        *answer = got;
        Some(there)
    }
    fn load(&mut self) -> u32 {
        self.answer
    }
    fn close(&mut self) {}
}

macro_rules! made {
    ($t:ty, $kind:expr) => {
        impl Made for $t {
            const KIND: Kind = $kind;
            fn make(id: ObjectId, _: &dyn crate::rules::Rules) -> Self {
                <$t>::new(id)
            }
            fn base(&mut self) -> &mut object::Object {
                &mut self.object
            }
        }
    };
}
made!(Creature, Kind::Creature);
made!(Item, Kind::Item);
made!(Door, Kind::Door);
made!(Waypoint, Kind::Waypoint);
made!(Sound, Kind::Sound);

impl Made for Placeable {
    const KIND: Kind = Kind::Placeable;
    fn make(id: ObjectId, _: &dyn crate::rules::Rules) -> Self {
        Placeable::new(id)
    }
    /// CSWSPlaceable::CSWSPlaceable(asked): object_life's lift; a placeable handed OBJECT_INVALID (a
    /// module GIT's entry, which has no ObjectId) is never static, whatever id it takes.
    fn make_asked(id: ObjectId, asked: u32, _: &dyn crate::rules::Rules) -> Self {
        crate::object_life::placeable::construct(&mut Built(id.0), asked).0
    }
    fn base(&mut self) -> &mut object::Object {
        &mut self.object
    }
}
made!(AreaOfEffect, Kind::AreaOfEffect);

/// CSWSStore::CSWSStore (area_objects_life's lift; its AI master call isn't the loader's).
impl Made for Store {
    const KIND: Kind = Kind::Store;
    fn make(id: ObjectId, _: &dyn crate::rules::Rules) -> Self {
        area_objects_life::construct_store(&mut area_objects_life::Record::default(), id)
    }
    fn base(&mut self) -> &mut object::Object {
        &mut self.object
    }
}

/// CSWSEncounter::CSWSEncounter (area_objects_life's lift: SpawnIfAppropriate(1) on an encounter
/// with no area makes it active and nothing else).
impl Made for Encounter {
    const KIND: Kind = Kind::Encounter;
    fn make(id: ObjectId, rules: &dyn crate::rules::Rules) -> Self {
        area_objects_life::construct_encounter(&mut area_objects_life::Record::default(), id, rules).0
    }
    fn base(&mut self) -> &mut object::Object {
        &mut self.object
    }
}

/// One list being loaded: the GIT's struct, the objects kept so far.
pub(super) struct Listed<'l, 'a, 'g, T> {
    pub load: &'l mut Load<'a>,
    pub git: &'g dyn Reader,
    pub top: u32,
    pub out: &'l mut Vec<T>,
}

impl<T: Made> lists::Host for Listed<'_, '_, '_, T> {
    type Element = u32;
    type Object = T;

    fn elements(&mut self, list: &str) -> Option<Vec<Option<(u32, u32)>>> {
        let r = self.git;
        let list = r.list(self.top, list.as_bytes())?;
        Some((0..r.list_count(&list)).map(|i| r.list_element(&list, i).map(|e| (e, r.element_type(e)))).collect())
    }

    fn object_id(&mut self, e: u32) -> u32 {
        super::object_id(self.git, e).0
    }

    fn new_object(&mut self, id: u32) -> Option<T> {
        let taken = self.load.construct(ObjectId(id), T::KIND);
        Some(T::make_asked(taken, id, self.load.rules))
    }

    fn template(&mut self, e: u32, label: &str) -> Option<[u8; 16]> {
        let (found, name) = self.git.resref(e, label.as_bytes(), [0; 16]);
        (found != 0).then_some(name)
    }

    fn delete(&mut self, mut o: T) {
        let id = o.base().id;
        self.load.discard(id);
    }

    fn load_object_state(&mut self, _: &mut T, _: u32) {}

    fn vector(&mut self, e: u32, v: Vector) -> [u32; 3] {
        let labels = match v {
            Vector::Position => POSITION_LABELS,
            Vector::Short => ["X", "Y", "Z"],
            Vector::Orientation => ORIENTATION_LABELS,
            Vector::AreaEffectOrientation => ["OrientationX", "OrientationY", "OrientationZ"],
            Vector::AreaEffectPosition => ["PositionX", "PositionY", "PositionZ"],
        };
        object::read_vector(self.git, e, labels)
    }

    fn keep(&mut self, o: T) {
        self.out.push(o);
    }
}

impl lists::Creatures for Listed<'_, '_, '_, Creature> {
    /// LoadCreature in the game's order (its ReadItemsFromGff after the scripts
    /// then the spells, PostProcess and LoadObjectState with the effect handlers: git.rs's
    /// `saved_creature_load`).
    fn load(&mut self, c: &mut Creature, e: u32, from_save: bool) -> bool {
        self.load.saved_creature_load(c, self.git, e, from_save)
    }

    fn load_from_template(&mut self, c: &mut Creature, resref: &[u8; 16]) -> bool {
        self.load.creature_template(c, resref)
    }

    fn safe_location(&mut self, _: &Creature, _: [u32; 3]) -> Option<[u32; 3]> {
        None
    }

    fn add_to_area(&mut self, c: &mut Creature, p: [u32; 3], _from_save: bool) {
        self.load.add(&mut c.object, p);
    }

    fn set_orientation(&mut self, c: &mut Creature, v: [u32; 3]) {
        c.object.set_orientation(v);
    }
}

impl lists::Items for Listed<'_, '_, '_, Item> {
    fn load(&mut self, item: &mut Item, e: u32) -> bool {
        self.load.load_item(item, self.git, e) != 0
    }

    fn load_from_template(&mut self, item: &mut Item, resref: &[u8; 16]) -> bool {
        self.load.item_template(item, resref)
    }

    fn add_to_area(&mut self, item: &mut Item, p: [u32; 3], _: bool) {
        self.load.add(&mut item.object, p);
    }

    fn set_orientation(&mut self, item: &mut Item, v: [u32; 3]) {
        item.object.set_orientation(v);
    }
}

impl lists::Doors for Listed<'_, '_, '_, Door> {
    fn load(&mut self, d: &mut Door, e: u32) -> bool {
        d.load(self.git, e, false, self.load.talk, self.load.rules) != 0
    }

    /// CSWSDoor::LoadFromTemplate (object_life's lift): LoadDoor(template, 1)'s answer when the UTD is there.
    fn load_from_template(&mut self, d: &mut Door, resref: &[u8; 16]) -> bool {
        let mut gff = GitTemplate::new(self.load, restype::UTD, |l, r, t| d.load(r, t, true, l.talk, l.rules));
        matches!(crate::object_life::door::load_from_template(&mut gff, resref), Ok(n) if n != 0)
    }

    fn git_fields(&mut self, d: &mut Door, e: u32) {
        d.load_git_fields(self.git, e, self.load.talk);
    }

    fn register_in_module(&mut self, _: &mut Door) {}

    fn bearing(&mut self, e: u32) -> u32 {
        self.git.float(e, "Bearing", 0).1
    }

    fn set_bearing(&mut self, d: &mut Door, bearing: u32) {
        d.bearing = bearing;
        d.set_orientation(object::quaternion([0.0, 0.0, 1.0], f32::from_bits(bearing)));
    }

    fn add_to_area(&mut self, d: &mut Door, p: [u32; 3], _: bool) {
        self.load.add(&mut d.object, p);
    }

    fn has_trap(&mut self, d: &Door) -> bool {
        d.trap_flag != 0
    }

    fn add_trap(&mut self, _: &Door) {}
}

impl lists::Encounters for Listed<'_, '_, '_, Encounter> {
    /// (area_objects_life's lift).
    fn load(&mut self, n: &mut Encounter, e: u32) -> bool {
        area_objects_life::encounter_load_entry(n, self.git, e, self.load.talk, self.load.rules) != 0
    }

    /// CSWSEncounter::LoadFromTemplate(resref, 0, NULL) (area_objects_life's lift).
    fn load_from_template(&mut self, n: &mut Encounter, resref: &[u8; 16]) -> bool {
        area_objects_life::encounter_load_from_template(n, self.load.res, resref, 0, None, self.load.talk, self.load.rules) != 0
    }

    fn set_position(&mut self, n: &mut Encounter, p: [u32; 3]) {
        n.object.set_position(p, false);
    }

    fn geometry(&mut self, n: &mut Encounter, e: u32) -> Option<bool> {
        let list = self.git.list(e, b"Geometry")?;
        Some(n.load_geometry(self.git, &list) != 0)
    }

    fn spawn_points(&mut self, n: Option<&mut Encounter>, e: u32) {
        if let Some(n) = n
            && let Some(list) = self.git.list(e, b"SpawnPointList")
        {
            n.load_spawn_points(self.git, &list);
        }
    }

    fn add_to_area(&mut self, n: &mut Encounter, _: bool) {
        let position = n.object.position;
        self.load.add(&mut n.object, position);
    }
}

impl lists::Waypoints for Listed<'_, '_, '_, Waypoint> {
    fn load(&mut self, w: &mut Waypoint, e: u32) -> bool {
        w.load(self.git, e, self.load.talk) != 0
    }

    fn add_to_area(&mut self, w: &mut Waypoint, p: [u32; 3], _: bool) {
        self.load.add(&mut w.object, p);
    }

    fn position_of(&mut self, w: &Waypoint) -> [u32; 3] {
        w.object.position
    }

    /// ComputeHeight's answer isn't modelled: the waypoint keeps its Z.
    fn compute_height(&mut self, p: [u32; 3]) -> u32 {
        p[2]
    }

    fn set_position(&mut self, w: &mut Waypoint, p: [u32; 3]) {
        w.object.set_position(p, false);
    }
}

impl lists::Sounds for Listed<'_, '_, '_, Sound> {
    fn load(&mut self, s: &mut Sound, e: u32) -> bool {
        s.load(self.git, e) != 0
    }

    /// CSWSSoundObject::LoadFromTemplate (area_objects_life's lift).
    fn load_from_template(&mut self, s: &mut Sound, resref: &[u8; 16]) -> bool {
        area_objects_life::sound_load_from_template(s, self.load.res, resref) != 0
    }

    fn generated_type(&mut self, s: &mut Sound, e: u32) {
        s.generated_type = self.git.dword(e, "GeneratedType", 0).1 as u8;
    }

    fn set_position(&mut self, s: &mut Sound, p: [u32; 3]) {
        s.object.set_position(p, false);
    }

    /// CSWSSoundObject::AddToArea(area, flag) (area_objects_life's lift; the area's lists and the
    /// module's tag table aren't the loader's).
    fn add_to_area(&mut self, s: &mut Sound, flag: bool) {
        let mut life = area_objects_life::Record::default();
        let _ = area_objects_life::sound_add_to_area(&mut s.object, &mut life, Some(self.load.area), flag as u32);
    }
}

impl lists::Placeables for Listed<'_, '_, '_, Placeable> {
    fn load(&mut self, p: &mut Placeable, e: u32) -> bool {
        let kept = p.load(self.git, e, self.load.talk, self.load.rules) != 0;
        self.load.placeable_items(p, self.git, e, false);
        kept
    }

    /// CSWSPlaceable::LoadFromTemplate (object_life's lift): 1 when the UTP is there, whatever
    /// LoadPlaceable answered.
    fn load_from_template(&mut self, p: &mut Placeable, resref: &[u8; 16]) -> bool {
        let mut gff = GitTemplate::new(self.load, restype::UTP, |l, r, t| {
            let loaded = p.load(r, t, l.talk, l.rules);
            l.placeable_items(p, r, t, true);
            loaded
        });
        matches!(crate::object_life::placeable::load_from_template(&mut gff, resref), Ok(1))
    }

    fn tweak_color(&mut self, p: &mut Placeable, e: u32) {
        p.use_tweak_color = self.git.byte(e, "UseTweakColor", 0).1;
        p.tweak_color = self.git.dword(e, "TweakColor", 0).1;
    }

    fn bearing(&mut self, e: u32) -> u32 {
        self.git.float(e, "Bearing", 0).1
    }

    fn set_bearing(&mut self, p: &mut Placeable, bearing: u32) {
        p.bearing = bearing;
        p.set_orientation(object::quaternion([0.0, 0.0, 1.0], f32::from_bits(bearing)));
    }

    fn add_to_area(&mut self, p: &mut Placeable, position: [u32; 3], _from_save: bool) {
        self.load.add(&mut p.object, position);
    }

    fn has_trap(&mut self, p: &Placeable) -> bool {
        p.trap_flag != 0
    }

    fn add_trap(&mut self, _: &Placeable) {}
}

impl lists::Faced for Listed<'_, '_, '_, Store> {
    fn facing(&mut self, v: [u32; 3], least: f32) -> [u32; 3] {
        super::facing(v, least)
    }

    fn set_orientation(&mut self, s: &mut Store, v: [u32; 3]) {
        s.object.set_orientation(v);
    }

    /// CSWSStore::AddToArea(area, x, y, z, flag) (area_objects_life's lift).
    fn add_to_area(&mut self, s: &mut Store, p: [u32; 3], flag: bool) {
        let mut life = area_objects_life::Record::default();
        let _ = area_objects_life::store_add_to_area(s, &mut life, Some(self.load.area), p, flag as u32);
    }
}

impl lists::Stores for Listed<'_, '_, '_, Store> {
    fn load(&mut self, st: &mut Store, e: u32) -> bool {
        let kept = st.load(self.git, e, self.load.talk) != 0;
        self.load.store_items(st, self.git, e, false);
        kept
    }

    /// CSWSStore::LoadFromTemplate(resref, 1) (area_objects_life's lift) with LoadStore.
    fn load_from_template(&mut self, st: &mut Store, resref: &[u8; 16]) -> bool {
        let res = self.load.res;
        let load = &mut *self.load;
        area_objects_life::store_load_from_template(res, resref, &mut |r, t| {
            st.load(r, t, load.talk);
            load.store_items(st, r, t, true);
        }) != 0
    }
}

impl lists::Faced for Listed<'_, '_, '_, AreaOfEffect> {
    fn facing(&mut self, v: [u32; 3], least: f32) -> [u32; 3] {
        super::facing(v, least)
    }

    fn set_orientation(&mut self, a: &mut AreaOfEffect, v: [u32; 3]) {
        a.object.set_orientation(v);
    }

    fn add_to_area(&mut self, a: &mut AreaOfEffect, p: [u32; 3], _: bool) {
        self.load.add(&mut a.object, p);
    }
}

impl lists::AreaEffects for Listed<'_, '_, '_, AreaOfEffect> {
    fn load_effect(&mut self, a: &mut AreaOfEffect, e: u32) -> bool {
        a.load(self.git, e) != 0
    }
}
