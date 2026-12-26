//! CSWSArea::LoadGIT: an area's objects from its GIT, list by list in the game's
//! order (creatures, items, doors, triggers, encounters, waypoints, sounds, placeables, stores
//! areas of effect). Each object is made by its constructor, which takes the next object id for
//! OBJECT_INVALID (a module's GIT) and keeps a saved one (a saved GIT's ObjectId), and loaded
//! either from the GIT's struct (a saved game) or, when the GIT says UseTemplates, from its
//! template with the GIT entry's own fields over it. Inventories (a creature's equipment and
//! items, a placeable's or store's items, a container's contents) are made the same way, so the
//! ids come out as the game's: every constructor call takes one, kept or not.
//!
//! Not modelled: where AddToArea puts an object beyond the GIT's position (ComputeSafeLocation
//! for creatures, ComputeHeight for waypoints), the orientation doors and placeables get from
//! their bearing (a quaternion), a saved object's state (LoadObjectState: effects, variables
//! actions), a saved GIT's variable tables, LoadProperties, LoadMaps and LoadPlaceableCameras
//! (no objects), whether an item can be equipped, a store's cost order, the module's tag tables
//! an encounter's and the field sets from its last creature. An item
//! id that another object already has is known here only among this GIT's.

use crate::aoe::AreaOfEffect;
use crate::area::Area;
use crate::creature::Creature;
use crate::door::Door;
use crate::encounter::Encounter;
use crate::gff::{File, Reader, Reads};
use crate::ids::ObjectIds;
use crate::item::{Item, flags};
use crate::loc::{Loc, Talk};
use crate::object::{self, INVALID, ORIENTATION_LABELS, ObjectId, POSITION_LABELS, resref_of_text, resref_text};
use crate::placeable::Placeable;
use crate::rules::Rules;
use crate::sound::Sound;
use crate::store::Store;
use crate::trigger::Trigger;
use crate::waypoint::Waypoint;

mod lists;

/// The resource types the GIT loader opens.
pub mod restype {
    pub const GIT: u16 = 2023;
    pub const UTI: u16 = 2025;
    pub const UTC: u16 = 2027;
    pub const UTT: u16 = 2032;
    pub const UTS: u16 = 2035;
    pub const UTE: u16 = 2040;
    pub const UTD: u16 = 2042;
    pub const UTP: u16 = 2044;
    pub const UTM: u16 = 2051;
}

/// Where templates come from.
pub trait Resources {
    /// CResGFF::CResGFF(type,..., resref): when the resource is there, `f` runs on
    /// its GFF and this returns true.
    fn with_gff(&self, resref: &[u8; 16], restype: u16, f: &mut dyn FnMut(&dyn Reader)) -> bool;
}

/// The install's resources (with a module's sources added, as the game has them).
impl Resources for tsl_resman::ResMan {
    fn with_gff(&self, resref: &[u8; 16], restype: u16, f: &mut dyn FnMut(&dyn Reader)) -> bool {
        let name = String::from_utf8_lossy(&resref_text(resref)).to_ascii_lowercase();
        let Ok(Some(bytes)) = self.read(&name, tsl_formats::ResType(restype)) else { return false };
        let Some(file) = File::new(&bytes) else { return false };
        f(&file);
        true
    }
}

/// Which constructor made an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Creature,
    Item,
    Door,
    Trigger,
    Encounter,
    Waypoint,
    Sound,
    Placeable,
    Store,
    AreaOfEffect,
}

/// A constructor call while the GIT loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Constructed {
    pub id: ObjectId,
    pub kind: Kind,
    /// False when its load failed and the object was deleted.
    pub kept: bool,
}

/// What LoadGIT made: each list's objects in the order they were added to the area, and every
/// constructor call (inventories' included) in order.
#[derive(Clone, Debug, Default)]
pub struct Git {
    pub use_templates: bool,
    pub creatures: Vec<Creature>,
    pub items: Vec<Item>,
    pub doors: Vec<Door>,
    pub triggers: Vec<Trigger>,
    pub encounters: Vec<Encounter>,
    pub waypoints: Vec<Waypoint>,
    pub sounds: Vec<Sound>,
    pub placeables: Vec<Placeable>,
    pub stores: Vec<Store>,
    pub area_effects: Vec<AreaOfEffect>,
    pub constructed: Vec<Constructed>,
}

struct Load<'a> {
    area: ObjectId,
    from_save: bool,
    use_templates: bool,
    ids: &'a mut ObjectIds,
    res: &'a dyn Resources,
    talk: &'a dyn Talk,
    rules: &'a dyn Rules,
    constructed: Vec<Constructed>,
}

/// An inventory list's elements, in order (their struct ids aren't checked).
/// LoadFromTemplate's steps on the open UTC (creature_template.rs `TemplateSteps`): the world's own
/// readers; SetActivity(1, StealthMode) and LoadObjectState's variables and actions aren't
/// modelled (its effects are, with their handlers).
struct TemplateLoad<'l, 'a> {
    load: &'l mut Load<'a>,
    c: &'l mut Creature,
    r: &'l dyn Reader,
    top: u32,
}

impl crate::creature_template::TemplateSteps for TemplateLoad<'_, '_> {
    fn read_stats(&mut self) -> u32 {
        self.c.stats_error = self.c.read_stats(self.r, self.top, self.load.talk, self.load.rules);
        self.c.stats_error
    }
    fn read_scripts(&mut self) {
        self.c.read_scripts(self.r, self.top);
    }
    fn read_items(&mut self, use_templates: bool) {
        self.load.creature_items(self.c, self.r, self.top, false, use_templates, false);
    }
    fn read_spells(&mut self) {
        self.c.read_spells(self.r, self.top, self.load.rules);
    }
    fn byte(&mut self, label: &str) -> u8 {
        self.r.byte(self.top, label, 0).1
    }
    fn word(&mut self, label: &str) -> u16 {
        self.r.word(self.top, label, 0).1
    }
    fn int(&mut self, label: &str) -> i32 {
        self.r.int(self.top, label, 0).1 as i32
    }
    fn float(&mut self, label: &str) -> u32 {
        self.r.float(self.top, label, 0).1
    }
    fn set_disguised(&mut self, value: u32) {
        self.c.is_disguised = value;
    }
    fn set_disguise_appearance(&mut self, value: u16) {
        self.c.disguise_appearance = value;
    }
    fn set_stealth(&mut self, on: u32) {
        self.c.stealth_mode = u8::from(on != 0);
        self.c.set_field(crate::creature_new::STEALTH_MODE, 1, u32::from(self.c.stealth_mode));
    }
    fn load_object_state(&mut self) {
        self.c.load_effects_handled(self.r, self.top, self.load.rules, false);
    }
    fn set_joining_xp(&mut self, xp: i32) {
        self.c.joining_xp = xp as u32;
    }
    fn set_position(&mut self, position: [u32; 3]) {
        self.c.object.set_position(position, false);
    }
    fn set_orientation(&mut self, orientation: [u32; 3]) {
        self.c.object.set_orientation(orientation);
    }
    fn post_process(&mut self) {
        self.c.post_process(self.load.rules);
    }
}

/// ReadItemsFromGff's steps (creature_template.rs `ItemsLoad`) on a creature being loaded: the
/// world's item loaders and repository. An id an object of this GIT has already is answered as
/// another's (the world keeps no possessor for it: the item isn't added again); SetPossessor
/// isn't modelled; the party's repository is the creature's own (the party table's items aren't
/// the world's).
struct CreatureItems<'l, 'a> {
    load: &'l mut Load<'a>,
    c: &'l mut Creature,
    r: &'l dyn Reader,
    s: u32,
    player: bool,
    /// Each list's elements, read once.
    lists: Vec<(String, Vec<u32>)>,
}

impl CreatureItems<'_, '_> {
    fn element(&mut self, label: &str, index: u32) -> u32 {
        self.lists.iter().find(|(l, _)| l == label).and_then(|(_, e)| e.get(index as usize).copied()).unwrap_or(0)
    }
}

impl crate::creature_template::ItemsLoad for CreatureItems<'_, '_> {
    type Item = Item;
    fn size(&mut self) -> u32 {
        self.c.creature_size
    }
    fn appearance_size(&mut self) -> Option<i32> {
        // A missing cell (no rules' tables) is the game's stack leftover: the size stays 0.
        let size = crate::rules::int_value(self.load.rules, crate::rules::Table::Appearance, self.c.appearance.appearance_type as i32, "SIZECATEGORY");
        Some(size.unwrap_or(0))
    }
    fn set_size(&mut self, size: u32) {
        self.c.creature_size = size;
    }
    fn party_holds(&mut self) -> bool {
        false
    }
    fn set_unfit(&mut self, _value: u32) {}
    fn list(&mut self, label: &str) -> Option<u32> {
        self.r.list(self.s, label.as_bytes())?;
        let e = entries(self.r, self.s, label);
        let n = e.len() as u32;
        self.lists.push((label.to_string(), e));
        Some(n)
    }
    fn object_id(&mut self, label: &str, index: u32) -> u32 {
        let e = self.element(label, index);
        object_id(self.r, e).0
    }
    fn element_type(&mut self, label: &str, index: u32) -> u32 {
        let e = self.element(label, index);
        self.r.element_type(e)
    }
    fn object_exists(&mut self, id: u32) -> bool {
        self.load.exists(ObjectId(id))
    }
    fn new_item(&mut self, id: u32) -> Item {
        let id = self.load.construct(ObjectId(id), Kind::Item);
        Item::new(id)
    }
    fn load_item(&mut self, item: &mut Item, label: &str, index: u32) -> bool {
        let e = self.element(label, index);
        self.load.load_item(item, self.r, e) != 0
    }
    fn template_name(&mut self, label: &str, index: u32, field: &str) -> Option<[u8; 16]> {
        let e = self.element(label, index);
        let (found, name) = self.r.resref(e, field.as_bytes(), [0; 16]);
        (found != 0).then_some(name)
    }
    fn load_item_template(&mut self, item: &mut Item, name: &[u8; 16]) -> bool {
        self.load.item_template(item, name)
    }
    fn read_dropable(&mut self, item: &mut Item, label: &str, index: u32) {
        let e = self.element(label, index);
        let v = self.r.byte(e, "Dropable", 0).1;
        item.flags = item.flags & !flags::DROPABLE | if v & 1 != 0 { flags::DROPABLE } else { 0 };
    }
    fn delete_item(&mut self, item: Item) {
        self.load.discard(item.object.id);
    }
    fn existing_item(&mut self, id: u32) -> Option<(Item, u32)> {
        Some((Item::new(ObjectId(id)), INVALID.0))
    }
    fn set_possessor(&mut self, _item: &mut Item, _flag: u32) {}
    fn can_equip(&mut self, item: &mut Item, slot: &mut u32) -> bool {
        !self.load.rules.runs_load_handlers() || self.c.can_equip_at_load(item, slot, self.load.rules)
    }
    fn equip(&mut self, slot: u32, mut item: Item) {
        if self.load.rules.runs_load_handlers() {
            self.c.equip_checked_at_load(slot, &mut item, self.load.rules, self.player);
        }
        self.c.equipment.push((slot, item));
        if self.load.rules.runs_load_handlers()
            && let Some(tables) = self.load.rules.rule_tables()
        {
            crate::creature_load::update_armor_ac(self.c, tables);
        }
    }
    fn add_item(&mut self, item: Item, _repository: u32, a: u32, _b: u32, c: u32) -> (u32, Option<Item>) {
        match self.load.add_item(&mut self.c.inventory, item, a != 0, c != 0) {
            Added::Kept(item) => {
                // The lift only sets the possessor on it (not modelled): a handle of its id.
                let handle = Item::new(item.object.id);
                self.c.inventory.insert(0, *item);
                (1, Some(handle))
            }
            Added::Counted(GOLD, n) => {
                count_into(&mut self.c.gold, n);
                (1, None)
            }
            Added::Counted(COMPONENTS, n) => {
                count_into(&mut self.c.item_component, n);
                (1, None)
            }
            Added::Counted(CHEMICALS, n) => {
                count_into(&mut self.c.chemicals, n);
                (1, None)
            }
            // A pazaak card goes into the creature's side deck (not modelled).
            Added::Counted(..) | Added::Merged(_) => (1, None),
        }
    }
    fn creature_id(&mut self) -> u32 {
        self.c.object.id.0
    }
}

fn entries(r: &dyn Reader, s: u32, label: &str) -> Vec<u32> {
    let Some(list) = r.list(s, label.as_bytes()) else { return Vec::new() };
    (0..r.list_count(&list)).filter_map(|i| r.list_element(&list, i)).collect()
}

fn object_id(r: &dyn Reader, s: u32) -> ObjectId {
    ObjectId(r.dword(s, "ObjectId", INVALID.0).1)
}

/// A base item's cost multiplier as CSWBaseItemArray::Load leaves it.
const COST_MULTIPLIER: f32 = 1.0;

/// baseitems.2da ItemType values a creature counts rather than keeps.
const GOLD: u8 = 23;
const CHEMICALS: u8 = 50;
const COMPONENTS: u8 = 51;
const PAZAAK_CARD: u8 = 42;

/// What CItemRepository::AddItem did with a new item.
enum Added {
    Kept(Box<Item>),
    /// A creature's gold, components, chemicals or pazaak card: (ItemType, the stack size).
    Counted(u8, u32),
    /// Stacked onto an earlier item (its id).
    Merged(ObjectId),
}

/// CSWSItem::CompareItem: upgrades, plot, charges, base item, stolen, the three
/// variations, tag and name, and the properties (here the PropertiesList entries as read, not
/// the game's property structs).
fn same_item(a: &Item, b: &Item) -> bool {
    a.upgrades == b.upgrades
        && a.property_entries == b.property_entries
        && a.object.plot == b.object.plot
        && a.charges == b.charges
        && a.base_item == b.base_item
        && a.flags & flags::STOLEN == b.flags & flags::STOLEN
        && (a.model_variation, a.body_variation, a.texture_variation) == (b.model_variation, b.body_variation, b.texture_variation)
        && a.object.tag == b.object.tag
        && crate::item::loc_equal(&a.localized_name, &b.localized_name).unwrap_or_else(|| (a.localized_name.strref, &a.localized_name.strings) == (b.localized_name.strref, &b.localized_name.strings))
}

/// A counter a creature keeps instead of an item: at most 999999999.
fn count_into(counter: &mut u32, amount: u32) {
    *counter = (*counter as i32).wrapping_add(amount as i32).min(999_999_999) as u32;
}

/// The store's and area effect's orientation: (0, 1, 0) when x² + y² + z² (a float) is at most
/// `least` (a float constant widened to a double) or a NaN, else normalized.
fn facing(v: [u32; 3], least: f32) -> [u32; 3] {
    let f = v.map(f32::from_bits);
    let squares = object::sum_of_squares(f) as f64;
    if squares.is_nan() || squares <= least as f64 { [0.0, 1.0, 0.0].map(f32::to_bits) } else { object::normalize(f).map(f32::to_bits) }
}

impl<'a> Load<'a> {
    /// A constructor: OBJECT_INVALID takes the next object id (AddInternalObject), another id
    /// is kept (AddObjectAtPos).
    fn construct(&mut self, id: ObjectId, kind: Kind) -> ObjectId {
        let id = if id == INVALID {
            self.ids.allocate(false)
        } else {
            self.ids.register(id);
            id
        };
        self.constructed.push(Constructed { id, kind, kept: true });
        id
    }

    /// The deleting destructor, after a failed load.
    fn discard(&mut self, id: ObjectId) {
        if let Some(c) = self.constructed.iter_mut().rev().find(|c| c.id == id) {
            c.kept = false;
        }
    }

    /// : whether an object has this id already (among this GIT's).
    fn exists(&self, id: ObjectId) -> bool {
        id != INVALID && self.constructed.iter().any(|c| c.kept && c.id == id)
    }

    /// CItemRepository::AddItem(&item, merge,...) into `inventory`: in a
    /// creature's (`creature`), gold, components, chemicals and pazaak cards are counted and
    /// the item deleted; with `merge`, CSWSItem::MergeItem stacks it onto each
    /// earlier item of the same base item and model variation that CompareItem matches, up to
    /// baseitems.2da's Stacking (the rest stays on it), deleting it once all of it is stacked.
    /// (Where an unstacked item goes in the list isn't modelled: it's added at the end.)
    fn add_item(&mut self, inventory: &mut [Item], mut item: Item, merge: bool, creature: bool) -> Added {
        let base = self.rules.base_item(item.base_item);
        if creature
            && let Some(b) = base
            && matches!(b.item_type, GOLD | COMPONENTS | CHEMICALS | PAZAAK_CARD)
        {
            self.discard(item.object.id);
            return Added::Counted(b.item_type, item.stack_size);
        }
        if merge && let Some(b) = base {
            let limit = b.stacking as i32;
            for existing in inventory.iter_mut() {
                if existing.base_item != item.base_item || existing.model_variation != item.model_variation || !same_item(existing, &item) {
                    continue;
                }
                let sum = (existing.stack_size as i32).wrapping_add(item.stack_size as i32);
                if limit < sum {
                    existing.stack_size = limit as u32;
                    item.stack_size = sum.wrapping_sub(limit) as u32;
                } else {
                    existing.stack_size = sum as u32;
                    self.discard(item.object.id);
                    return Added::Merged(existing.object.id);
                }
            }
        }
        Added::Kept(Box::new(item))
    }

    /// A template, if there: `f` runs on its top-level struct.
    fn with_template(&mut self, name: &[u8; 16], restype: u16, f: &mut dyn FnMut(&mut Load<'a>, &dyn Reader, u32)) -> bool {
        let res: &'a dyn Resources = self.res;
        res.with_gff(name, restype, &mut |r| f(self, r, r.top_level().unwrap_or(0)))
    }

    /// CSWSItem::LoadDataFromGff and, for a container, ReadContainerItemsFromGff (
    /// tsl-items' lift: object::read_container_items): each ItemList entry's ObjectId, the
    /// constructor, LoadItem; a failed one is deleted, a kept one added (AddItem: index 0, or
    /// stacked) and given the bag as its possessor.
    fn item_data(&mut self, item: &mut Item, r: &dyn Reader, s: u32) {
        item.load_data(r, s, self.talk, self.rules);
        if !item.container_pending {
            return;
        }
        item.container_pending = false;
        let holder = item.object.id.0;
        let mut bag = BagLoad { load: self, r, s, contents: &mut item.contents };
        tsl_items::object::read_container_items(&mut bag, holder);
    }

    /// CSWSItem::LoadFromTemplate: the
    /// UTI, if there, with LoadDataFromGff.
    fn item_template(&mut self, item: &mut Item, name: &[u8; 16]) -> bool {
        let res: &'a dyn Resources = self.res;
        let mut answer = false;
        let found = res.with_gff(name, restype::UTI, &mut |r| {
            answer = tsl_items::object::load_from_template(&mut Uti { load: self, reader: Some(r) }, item, name) == Ok(true);
        });
        if !found {
            answer = tsl_items::object::load_from_template(&mut Uti { load: self, reader: None }, item, name) == Ok(true);
        }
        answer
    }

    /// CSWSItem::LoadItem: the template EquippedRes or else InventoryRes names (its
    /// result, then the entry's Dropable and Pickpocketable), or LoadDataFromGff on the entry
    /// (1).
    fn load_item(&mut self, item: &mut Item, r: &dyn Reader, s: u32) -> u32 {
        let (found, name) = r.resref(s, b"EquippedRes", [0; 16]);
        let template = if found != 0 {
            Some(name)
        } else {
            let (found, name) = r.resref(s, b"InventoryRes", [0; 16]);
            (found != 0).then_some(name)
        };
        let Some(name) = template else {
            self.item_data(item, r, s);
            return 1;
        };
        let loaded = self.item_template(item, &name);
        item.load_item_fields(r, s);
        loaded as u32
    }

    /// An inventory entry: the constructor, then LoadItem on it or, from `template` (the
    /// field naming it), its template and (with `dropable`) the entry's Dropable bit. None
    /// when the item was deleted.
    fn inventory_item(&mut self, r: &dyn Reader, e: u32, id: ObjectId, template: Option<&str>, dropable: bool) -> Option<Item> {
        let id = self.construct(id, Kind::Item);
        let mut item = Item::new(id);
        let kept = match template {
            None => self.load_item(&mut item, r, e) != 0,
            Some(label) => {
                let (found, name) = r.resref(e, label.as_bytes(), [0; 16]);
                let kept = found != 0 && self.item_template(&mut item, &name);
                if kept && dropable {
                    let v = r.byte(e, "Dropable", 0).1;
                    item.flags = item.flags & !flags::DROPABLE | if v & 1 != 0 { flags::DROPABLE } else { 0 };
                }
                kept
            }
        };
        if !kept {
            self.discard(id);
            return None;
        }
        Some(item)
    }

    /// CSWSCreature::ReadItemsFromGff(gff, struct, read_ids,..., use_templates):
    /// creature_template.rs's lift over [`CreatureItems`]. With the world's own rules
    /// (`Rules::runs_load_handlers`) an equipped item goes through CanEquipItem and EquipItem as
    /// the game's load does (creature_load.rs: its properties applied, the armour's AC; refused
    /// AddItem(&item, 1, 0, 0) into the inventory); `player`: the creature is the player's (the
    /// player-class effects' handlers ask).
    fn creature_items(&mut self, c: &mut Creature, r: &dyn Reader, s: u32, read_ids: bool, use_templates: bool, player: bool) {
        let mut w = CreatureItems { load: self, c, r, s, player, lists: Vec::new() };
        // Left only for the size cell (answered below) or an id an object has that is no item
        // (CreatureItems answers those as another's): never here.
        let _ = crate::creature_template::read_items_from_gff(&mut w, read_ids, 1, use_templates);
    }

    /// CSWSCreature::LoadFromTemplate(resref, 1) on a UTC: ReadStatsFromGff (a
    /// failure fails it), the scripts, the items (templates), the known Force powers
    /// (ReadSpellsFromGff), LoadObjectState's effects, the disguise, the template's position
    /// JoiningXP and orientation (unless zero); PostProcess makes a player character
    /// raiseable and applies the racial type effect. (The stealth mode and LoadObjectState's
    /// variables aren't modelled.)
    fn creature_from_template(&mut self, c: &mut Creature, r: &dyn Reader, top: u32) -> bool {
        self.creature_from_template_with(c, r, top, true)
    }

    /// LoadFromTemplate(resref, use_templates): its ReadItemsFromGff(0, 1, use_templates) (0
    /// for a party member's availnpcN.utc: GetNPCObject's).
    fn creature_from_template_with(&mut self, c: &mut Creature, r: &dyn Reader, top: u32, use_templates: bool) -> bool {
        let mut w = TemplateLoad { load: self, c, r, top };
        crate::creature_template::load_from_template_body(&mut w, use_templates) == 1
    }

    /// The UTC, or (missing) NW_BADGER's; false when neither is there or the stats fail.
    fn creature_template(&mut self, c: &mut Creature, name: &[u8; 16]) -> bool {
        let mut loaded = false;
        let mut load = |l: &mut Load<'a>, r: &dyn Reader, top: u32| loaded = l.creature_from_template(c, r, top);
        if !self.with_template(name, restype::UTC, &mut load) && !self.with_template(&resref_of_text(b"NW_BADGER"), restype::UTC, &mut load) {
            return false;
        }
        loaded
    }

    /// CSWSArea::LoadCreatures.
    fn creatures(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Creature>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_creatures(&mut h, from_save, use_templates);
    }

    /// A creature entry without templates: the constructor with its ObjectId, then LoadCreature
    /// with its items (`saved_creature_load`).
    fn saved_creature(&mut self, r: &dyn Reader, e: u32) -> Creature {
        let id = self.construct(object_id(r, e), Kind::Creature);
        let mut c = Creature::new(id);
        self.saved_creature_load(&mut c, r, e, self.from_save);
        c
    }

    /// CSWSCreature::LoadCreature(gff, struct, from_save) in its order: AreaId
    /// ReadStatsFromGff (a failure stops it: false) and LoadCreature's own fields, the scripts
    /// ReadItemsFromGff(gff, struct, 1, from_save == 0, 0) (`creature_items`: equipped as the
    /// game's load equips with the world's own rules), then the spells, PostProcess and
    /// LoadObjectState with the effect handlers (`Creature::load_tail`).
    fn saved_creature_load(&mut self, c: &mut Creature, r: &dyn Reader, e: u32, from_save: bool) -> bool {
        if !c.load_head(r, e, from_save, self.talk, self.rules) {
            return false;
        }
        self.creature_items(c, r, e, true, false, false);
        c.load_tail(r, e, self.rules);
        true
    }

    /// AddToArea, as far as it's modelled: the area and the position.
    fn add(&self, o: &mut object::Object, position: [u32; 3]) {
        o.area = self.area;
        o.set_position(position, false);
    }

    /// CSWSArea::LoadItems: "List".
    fn items(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Item>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_items(&mut h, from_save, use_templates);
    }

    /// CSWSArea::LoadDoors, each entry by : LoadDoor on it, or the UTD
    /// and the entry's own
    /// fields; then the bearing and the position (X, Y, Z).
    fn doors(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Door>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_doors(&mut h, from_save, use_templates);
    }

    /// CSWSArea::LoadTriggers: tsl-module's lift (`tsl_module::triggers`) over
    /// `WorldTriggers`: LoadTrigger on the entry, or the UTT (CSWSTrigger::LoadFromTemplate
    /// ) and the entry's link, position and geometry.
    fn triggers(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Trigger>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = WorldTriggers { load: self, git, top, out };
        tsl_module::triggers::load_triggers(&mut h, from_save, use_templates);
    }

    fn encounters(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Encounter>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_encounters(&mut h, from_save, use_templates);
    }

    fn waypoints(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Waypoint>) {
        let from_save = self.from_save;
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_waypoints(&mut h, from_save);
    }

    /// CSWSArea::LoadSounds: Load on the entry, or the UTS
    /// and the entry's
    /// GeneratedType and position.
    fn sounds(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Sound>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_sounds(&mut h, from_save, use_templates);
    }

    /// LoadPlaceable's ItemList (each entry's ObjectId, the constructor, LoadItem or from a
    /// template InventoryRes).
    fn placeable_items(&mut self, p: &mut Placeable, r: &dyn Reader, s: u32, from_template: bool) {
        for e in entries(r, s, "ItemList") {
            let id = object_id(r, e);
            // CSWSPlaceable::AcquireItem: AddItem, stacking.
            if let Some(item) = self.inventory_item(r, e, id, from_template.then_some("InventoryRes"), false)
                && let Added::Kept(item) = self.add_item(&mut p.inventory, item, true, false)
            {
                p.inventory.insert(0, *item);
            }
        }
    }

    /// CSWSArea::LoadPlaceables: LoadPlaceable on the entry, or the UTP
    /// and the entry's tweak colour
    /// then the bearing and the position (X, Y, Z).
    fn placeables(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Placeable>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_placeables(&mut h, from_save, use_templates);
    }

    /// LoadStore's ItemList: each entry's ObjectId (one an object has already isn't made
    /// again), the constructor, LoadItem or from a template InventoryRes, and the entry's
    /// Infinite bit; each made item goes into a list by cost, highest first (before the first
    /// that costs less: equal costs stay in ItemList order), and once all are made each is
    /// added to the repository from that list's end by (`store_add`). The cost is
    /// GetCost with the base item's cost multiplier at its load value, 1.0 (a save's
    /// PT_COST_MULT_LIST isn't read).
    fn store_items(&mut self, st: &mut Store, r: &dyn Reader, s: u32, use_templates: bool) {
        let mut made: Vec<Item> = Vec::new();
        for e in entries(r, s, "ItemList") {
            let id = object_id(r, e);
            if self.exists(id) {
                continue;
            }
            if let Some(mut item) = self.inventory_item(r, e, id, use_templates.then_some("InventoryRes"), false) {
                let infinite = r.byte(e, "Infinite", 0).1;
                item.flags = item.flags & !flags::INFINITE | if infinite & 1 != 0 { flags::INFINITE } else { 0 };
                let cost = item.cost(COST_MULTIPLIER);
                match made.iter().position(|m| m.cost(COST_MULTIPLIER) < cost) {
                    Some(at) => made.insert(at, item),
                    None => made.push(item),
                }
            }
        }
        for item in made.into_iter().rev() {
            self.store_add(&mut st.inventory, item);
        }
    }

    /// (loading): an item that costs at least what the first costs goes
    /// in front through AddItem (stacking where it can); a cheaper one is inserted (no stacking)
    /// before the first item from the end that costs more than it. An item already there (the
    /// same id) isn't added.
    fn store_add(&mut self, inventory: &mut Vec<Item>, item: Item) {
        let cost = item.cost(COST_MULTIPLIER);
        if inventory.first().is_none_or(|first| first.cost(COST_MULTIPLIER) <= cost) {
            if let Added::Kept(item) = self.add_item(inventory, item, true, false) {
                inventory.insert(0, *item);
            }
            return;
        }
        for i in (0..inventory.len()).rev() {
            if inventory[i].object.id == item.object.id {
                return;
            }
            if inventory[i].cost(COST_MULTIPLIER) > cost {
                inventory.insert(i, item);
                return;
            }
        }
    }

    /// CSWSArea::LoadStores: LoadStore on the entry, or the UTM named by ResRef
    /// then the orientation and position.
    fn stores(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<Store>) {
        let (from_save, use_templates) = (self.from_save, self.use_templates);
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_stores(&mut h, from_save, use_templates);
    }

    /// CSWSArea::LoadAreaEffects: LoadEffect on the entry; the orientation and
    /// position (OrientationX..., PositionX...).
    fn area_effects(&mut self, git: &dyn Reader, top: u32, out: &mut Vec<AreaOfEffect>) {
        let from_save = self.from_save;
        let mut h = lists::Listed { load: self, git, top, out };
        tsl_module::lists::load_area_effects(&mut h, from_save);
    }
}

/// A saved creature struct outside a GIT (a module's player in module.ifo's Mod_PlayerList, a
/// party member's availnpcN.utc), loaded as LoadCreatures loads a saved GIT's entry: the
/// constructor with its ObjectId, LoadCreature from a save with its items, and the struct's
/// position and orientation. (The game loads these through other callers, not checked against
/// it.) Returns the creature and the constructor calls.
pub fn load_saved_creature(r: &dyn Reader, s: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (Creature, Vec<Constructed>) {
    let mut l = Load { area: INVALID, from_save: true, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
    let mut c = l.saved_creature(r, s);
    c.object.set_position(object::read_vector(r, s, POSITION_LABELS), false);
    c.object.set_orientation(object::read_vector(r, s, ORIENTATION_LABELS));
    (c, l.constructed)
}

/// What CSWSModule::LoadLimboCreatures made: the creatures kept (in the list's order), the
/// module's limbo list and every constructor call.
#[derive(Clone, Debug, Default)]
pub struct Limbo {
    pub creatures: Vec<Creature>,
    pub ids: Vec<u32>,
    pub constructed: Vec<Constructed>,
}

/// CSWSModule::LoadLimboCreatures on module.ifo's top struct as LoadModuleStart calls
/// it (from a save: 1): tsl-module's lift (`module_runtime::load_limbo_creatures`). Each "Creature
/// List" element of struct id 4 is a creature constructed with its ObjectId and loaded by
/// LoadCreature from a save with its items (a failed load deletes it); a kept one is marked
/// spawned, takes the struct's
/// orientation - its position is read and dropped: it stays where the constructor put it - and
/// its id goes on the limbo list once.
pub fn load_limbo_creatures(r: &dyn Reader, top: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Limbo {
    let mut load = Load { area: INVALID, from_save: true, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
    let mut h = LimboLoad { load: &mut load, r, top, creatures: Vec::new(), list: Vec::new() };
    tsl_module::module_runtime::load_limbo_creatures(&mut h, 1);
    let (creatures, list) = (h.creatures, h.list);
    Limbo { creatures, ids: list, constructed: load.constructed }
}

/// LoadLimboCreatures' host: module.ifo's struct, the constructor counter, the limbo list.
struct LimboLoad<'l, 'a> {
    load: &'l mut Load<'a>,
    r: &'l dyn Reader,
    top: u32,
    creatures: Vec<Creature>,
    list: Vec<u32>,
}

impl tsl_module::module_runtime::Limbo for LimboLoad<'_, '_> {
    fn count(&self) -> i32 {
        self.list.len() as i32
    }
    fn id_at(&self, i: i32) -> u32 {
        usize::try_from(i).ok().and_then(|i| self.list.get(i)).copied().unwrap_or(INVALID.0)
    }
    fn push(&mut self, id: u32) {
        self.list.push(id);
    }
    fn remove_at(&mut self, i: i32) {
        if let Ok(i) = usize::try_from(i)
            && i < self.list.len()
        {
            self.list.remove(i);
        }
    }
}

impl tsl_module::module_runtime::LimboCreatures for LimboLoad<'_, '_> {
    type Element = u32;
    type Creature = Creature;

    fn elements(&mut self) -> Option<tsl_module::triggers::Elements<u32>> {
        let r = self.r;
        let list = r.list(self.top, b"Creature List")?;
        Some((0..r.list_count(&list)).map(|i| r.list_element(&list, i).map(|e| (e, r.element_type(e)))).collect())
    }
    fn object_id(&mut self, e: u32) -> u32 {
        object_id(self.r, e).0
    }
    /// CSWSCreature(id, 0): the id kept, or the next one for OBJECT_INVALID.
    fn new_creature(&mut self, id: u32) -> Option<Creature> {
        let id = self.load.construct(ObjectId(id), Kind::Creature);
        Some(Creature::new(id))
    }
    /// CSWSCreature::LoadCreature(gff, e, from_save) as a saved GIT's creature loads (git/lists.rs
    /// `Creatures::load`): with the world's own rules in the game's order (the items after the
    /// scripts, then the spells, PostProcess and LoadObjectState with the effect handlers).
    fn load_creature(&mut self, c: &mut Creature, e: u32, from_save: u32) -> bool {
        let (r, from_save) = (self.r, from_save != 0);
        if self.load.rules.runs_load_handlers() {
            return self.load.saved_creature_load(c, r, e, from_save);
        }
        c.load(r, e, from_save, self.load.talk, self.load.rules);
        if c.stats_error == 0 {
            self.load.creature_items(c, r, e, true, false, false);
        }
        c.stats_error == 0
    }
    fn delete(&mut self, c: Creature) {
        self.load.discard(c.object.id);
    }
    fn mark_spawned(&mut self, c: &mut Creature) {
        c.creation_script_fired = 1;
    }
    fn read_float(&mut self, e: u32, label: &str) -> u32 {
        self.r.float(e, label, 0).1
    }
    fn set_orientation(&mut self, c: &mut Creature, o: [u32; 3]) {
        c.object.set_orientation(o);
    }
    fn id_of(&self, c: &Creature) -> u32 {
        c.object.id.0
    }
    fn keep(&mut self, c: Creature) {
        self.creatures.push(c);
    }
}

/// The player character a character file makes (the BIC the character generation writes
/// chargen.rs's `Character::bic`; in the game), as CSWSPlayer::LoadLocalCharacter
/// makes it: CSWSCreature(OBJECT_INVALID, 1) takes the next player character id
/// then LoadCreatureData over the file's top struct: ReadStatsFromGff (a failure
/// fails it: the creature is deleted and None comes back), CreatureSize (3), the disguise, the
/// scripts, ReadItemsFromGff(0, 1, 0) (no ids, each entry by LoadItem: its InventoryRes
/// template), ReadSpellsFromGff and PostProcess (a player character is raiseable; the racial
/// type effect). The DetectMode and StealthMode activities aren't modelled. Returns the
/// creature and the constructor calls.
pub fn load_player_character(r: &dyn Reader, top: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<(Creature, Vec<Constructed>)> {
    let mut l = Load { area: INVALID, from_save: false, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
    let id = l.ids.allocate(true);
    l.constructed.push(Constructed { id, kind: Kind::Creature, kept: true });
    let mut c = Creature::new(id);
    c.stats_error = c.read_stats(r, top, talk, rules);
    if c.stats_error != 0 {
        l.discard(id);
        return None;
    }
    c.creature_size = r.int(top, "CreatureSize", 3).1;
    let disguised = r.byte(top, "PM_IsDisguised", 0).1;
    c.is_disguised = disguised as u32;
    if disguised != 0 {
        c.disguise_appearance = r.word(top, "PM_Appearance", 0).1;
    }
    c.read_scripts(r, top);
    // LoadLocalCharacter sets the player's to the creature before LoadCreatureData runs:
    // it is the player's.
    l.creature_items(&mut c, r, top, false, false, true);
    c.read_spells(r, top, rules);
    // LoadCreatureData's last step: CSWSCreature::PostProcess
    // which for a PC joins the PC faction (the character file holds no FactionID), makes it
    // raiseable and applies the racial type effect.
    c.post_process_as(rules, true);
    c.party_member = 1;
    Some((c, l.constructed))
}

/// The player a saved module.ifo's Mod_PlayerList holds, as CSWSPlayer::LoadCharacterFromIFO
/// makes it:
/// CSWSCreature(ObjectId, 1) - the player's set to it at once, so the effects' handlers
/// see the player's creature -, AreaId, SetInParty(1, 1), ReadStatsFromGff (a failure: None)
/// CreatureSize (3), ReadItemsFromGff(1, 1, 0), LoadObjectState (the effects, Commandable)
/// ReadSpellsFromGff, the disguise, ReadScriptsFromGff, the position and orientation, then
/// PostProcess (a player character is raiseable; the racial type effect). LoadCreature's own
/// fields (IsDestroyable... ForceAlwaysUpdate, CreatnScrptFird, the follow info) aren't read:
/// they stay as the constructor leaves them. LoadJournal and the activities aren't modelled.
/// Returns the creature and the constructor calls.
pub fn load_character_from_ifo(r: &dyn Reader, s: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<(Creature, Vec<Constructed>)> {
    load_character(r, s, true, ids, res, talk, rules)
}

pub fn load_character_from_pifo(r: &dyn Reader, s: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<(Creature, Vec<Constructed>)> {
    load_character(r, s, false, ids, res, talk, rules)
}

/// LoadCharacterFromIFO's load, `read_ids` its ReadItemsFromGff's (1 from a module.ifo, 0 from
/// TEMP:pifo).
fn load_character(r: &dyn Reader, s: u32, read_ids: bool, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<(Creature, Vec<Constructed>)> {
    let mut l = Load { area: INVALID, from_save: true, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
    let id = l.construct(object_id(r, s), Kind::Creature);
    let mut c = Creature::new(id);
    c.object.area = ObjectId(r.dword(s, "AreaId", 0).1);
    // SetInParty(1, 1).
    c.party_member = 1;
    c.stats_error = c.read_stats(r, s, talk, rules);
    if c.stats_error != 0 {
        l.discard(id);
        return None;
    }
    c.creature_size = r.int(s, "CreatureSize", 3).1;
    l.creature_items(&mut c, r, s, read_ids, false, true);
    c.load_effects_handled(r, s, rules, true);
    c.commandable = r.byte(s, "Commandable", 1).1 as u32;
    c.read_spells(r, s, rules);
    let disguised = r.byte(s, "PM_IsDisguised", 0).1;
    c.is_disguised = disguised as u32;
    if disguised != 0 {
        c.disguise_appearance = r.word(s, "PM_Appearance", 0).1;
    }
    c.read_scripts(r, s);
    c.object.set_position(object::read_vector(r, s, POSITION_LABELS), false);
    c.object.set_orientation(object::read_vector(r, s, ORIENTATION_LABELS));
    // CSWSCreature::PostProcess: a PC joins the PC faction, is raiseable and gets the
    // racial type effect.
    c.post_process_as(rules, true);
    Some((c, l.constructed))
}

/// A party member from its file as CSWPartyTable::GetNPCObject makes one with
/// creation: CSWSCreature(OBJECT_INVALID, 0) (the next object id), then
/// CSWSCreature::LoadFromTemplate(AVAILNPCn, 0): ReadStatsFromGff, the scripts
/// ReadItemsFromGff(0, 1, 0) (each item from its struct, new ids), the known powers
/// LoadObjectState's effects, the position, JoiningXP, PostProcess. None when the stats fail
/// (the id is gone). (A member at 0 hit points then gets a resurrection effect, and its AI level
/// is 3: the caller's.)
pub fn load_npc_file(r: &dyn Reader, top: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (Option<Creature>, Vec<Constructed>) {
    let mut l = Load { area: INVALID, from_save: false, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
    let id = l.construct(INVALID, Kind::Creature);
    let mut c = Creature::new(id);
    if l.creature_from_template_with(&mut c, r, top, false) {
        (Some(c), l.constructed)
    } else {
        l.discard(id);
        (None, l.constructed)
    }
}

/// A creature from a template's top struct (a UTC), as CSWSCreature::LoadFromTemplate loads one
/// for a GIT entry: the constructor, the template with its items' templates. None when the
/// stats fail. Returns the creature and the constructor calls.
pub fn load_creature_template(r: &dyn Reader, top: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Option<(Creature, Vec<Constructed>)> {
    let mut l = Load { area: INVALID, from_save: false, use_templates: true, ids, res, talk, rules, constructed: Vec::new() };
    let id = l.construct(INVALID, Kind::Creature);
    let mut c = Creature::new(id);
    let loaded = l.creature_from_template(&mut c, r, top);
    loaded.then_some((c, l.constructed))
}

/// A creature made from a template's resref as a script's CreateObject makes one (and a GIT's
/// entry does): the constructor takes the next id, then CSWSCreature::LoadFromTemplate (the
/// UTC, or NW_BADGER when there is none; its items each take an id). On a failed load the
/// creature is deleted and **its id is gone** (the constructor calls say which). Returns the
/// creature and the constructor calls.
pub fn create_creature(resref: &[u8; 16], ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (Option<Creature>, Vec<Constructed>) {
    let mut l = Load { area: INVALID, from_save: false, use_templates: true, ids, res, talk, rules, constructed: Vec::new() };
    let id = l.construct(INVALID, Kind::Creature);
    let mut c = Creature::new(id);
    if l.creature_template(&mut c, resref) {
        (Some(c), l.constructed)
    } else {
        l.discard(id);
        (None, l.constructed)
    }
}

/// CSWSItem::LoadDataFromGff and, for a container, ReadContainerItemsFromGff on a saved item
/// struct `s` (e.g. from `inventory.res`), populating nested `item.contents`.
pub fn load_item_data(item: &mut Item, r: &dyn Reader, s: u32, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) {
    let mut l = Load { area: INVALID, from_save: true, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
    l.item_data(item, r, s);
}

/// CSWSItem::LoadFromTemplate on an item the constructor has just made (its id
/// taken): the UTI `resref` names, loaded as an item's template is (LoadDataFromGff, and for a
/// container its items, each of which takes an id). False when there is no such template.
/// Returns the constructor calls this made (a container's items).
pub fn load_item_template(item: &mut Item, resref: &[u8; 16], ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (bool, Vec<Constructed>) {
    let mut l = Load { area: INVALID, from_save: false, use_templates: true, ids, res, talk, rules, constructed: Vec::new() };
    let loaded = l.item_template(item, resref);
    (loaded, l.constructed)
}

pub fn create_placeable(resref: &[u8; 16], ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (Placeable, bool, Vec<Constructed>) {
    let mut l = Load { area: INVALID, from_save: false, use_templates: true, ids, res, talk, rules, constructed: Vec::new() };
    let id = l.construct(INVALID, Kind::Placeable);
    let mut p = <Placeable as lists::Made>::make_asked(id, INVALID.0, rules);
    let there = {
        let mut gff = lists::GitTemplate::new(&mut l, restype::UTP, |l, r, t| p.load(r, t, l.talk, l.rules));
        matches!(crate::object_life::placeable::load_from_template(&mut gff, resref), Ok(1))
    };
    (p, there, l.constructed)
}

/// LoadFromTemplate's UTI over tsl-world: the template as the resource manager found it (None:
/// not there or not a GFF, the CResGFF's clear).
struct Uti<'l, 'a, 'r> {
    load: &'l mut Load<'a>,
    reader: Option<&'r dyn Reader>,
}

impl tsl_items::object::Template for Uti<'_, '_, '_> {
    type Gff = ();
    type Item = Item;

    fn gff_open(&mut self, _resref: &[u8; 16]) -> tsl_items::Answer<()> {
        Ok(())
    }
    fn gff_loaded(&self, _gff: &()) -> bool {
        self.reader.is_some()
    }
    fn load_data_from_gff(&mut self, item: &mut Item, _gff: &()) {
        if let Some(r) = self.reader {
            self.load.item_data(item, r, r.top_level().unwrap_or(0));
        }
    }
    fn gff_close(&mut self, _gff: ()) {}
}

/// ReadContainerItemsFromGff's GFF and repository over tsl-world: the container's struct and
/// its contents (newest first, as AddItem leaves an unsorted list).
struct BagLoad<'l, 'a, 'r, 'c> {
    load: &'l mut Load<'a>,
    r: &'r dyn Reader,
    s: u32,
    contents: &'c mut Vec<Item>,
}

impl tsl_items::object::ContainerLoad for BagLoad<'_, '_, '_, '_> {
    type Element = u32;
    type Item = Item;

    /// The base item is a container (LoadDataFromGff's InitRepository made the repository).
    fn has_repository(&self) -> bool {
        true
    }
    fn item_list(&mut self) -> Option<Vec<u32>> {
        let list = self.r.list(self.s, b"ItemList")?;
        Some((0..self.r.list_count(&list)).filter_map(|i| self.r.list_element(&list, i)).collect())
    }
    fn object_id(&mut self, e: u32) -> u32 {
        object_id(self.r, e).0
    }
    fn construct(&mut self, id: u32) -> Option<Item> {
        Some(Item::new(self.load.construct(ObjectId(id), Kind::Item)))
    }
    fn load_item(&mut self, item: &mut Item, e: u32) -> u32 {
        self.load.load_item(item, self.r, e)
    }
    fn delete(&mut self, item: Item) {
        self.load.discard(item.object.id);
    }
    /// Repos_PosX and Repos_Posy (the item's place in the bag's window): read, not kept.
    fn repository_position(&mut self, e: u32) -> (u8, u8) {
        (self.r.byte(e, "Repos_PosX", 0xff).1, self.r.byte(e, "Repos_Posy", 0xff).1)
    }
    fn add_item(&mut self, item: Item) -> (u32, Option<u32>) {
        match self.load.add_item(self.contents, item, true, false) {
            Added::Kept(inner) => {
                let id = inner.object.id.0;
                self.contents.insert(0, *inner);
                (1, Some(id))
            }
            Added::Merged(onto) => (1, Some(onto.0)),
            Added::Counted(..) => (1, None),
        }
    }
    /// SetPossessor(bag, 1, 0, OBJECT_INVALID): an item made for a bag being loaded has no
    /// previous holder and the bag no creature yet, so only changes.
    fn set_possessor(&mut self, item: u32, holder: u32) {
        if let Some(i) = self.contents.iter_mut().find(|i| i.object.id.0 == item) {
            i.possessor = ObjectId(holder);
        }
    }
}

/// LoadTriggers' game over tsl-world: the GIT's struct, the trigger loaders and the object
/// counters. Not modelled: a saved trigger's LoadObjectState (its effects, variables and actions)
/// and the area's traps list the trap triggers' ids go into.
struct WorldTriggers<'l, 'a, 'g> {
    load: &'l mut Load<'a>,
    git: &'g dyn Reader,
    top: u32,
    out: &'l mut Vec<Trigger>,
}

impl tsl_module::triggers::TriggerList for WorldTriggers<'_, '_, '_> {
    type Element = u32;
    type Trigger = Trigger;

    fn elements(&mut self) -> Option<Vec<Option<(u32, u32)>>> {
        let r = self.git;
        let list = r.list(self.top, b"TriggerList")?;
        Some((0..r.list_count(&list)).map(|i| r.list_element(&list, i).map(|e| (e, r.element_type(e)))).collect())
    }

    fn object_id(&mut self, e: u32) -> u32 {
        object_id(self.git, e).0
    }

    /// CSWSTrigger::CSWSTrigger(id): object_life's lift (its SetAnimation(0x279f) and the trap
    /// radius from ranges.2da included).
    fn new_trigger(&mut self, id: u32) -> Option<Trigger> {
        let taken = self.load.construct(ObjectId(id), Kind::Trigger);
        Some(crate::object_life::trigger::construct(&mut TriggerBuilt { id: taken.0, rules: self.load.rules }, id).0)
    }

    fn load(&mut self, t: &mut Trigger, e: u32) -> bool {
        t.load(self.git, e, self.load.talk, self.load.rules) != 0
    }

    fn template(&mut self, e: u32) -> Option<[u8; 16]> {
        let (found, name) = self.git.resref(e, b"TemplateResRef", [0; 16]);
        (found != 0).then_some(name)
    }

    /// CSWSTrigger::LoadFromTemplate (object_life's lift): LoadTrigger's answer when the UTT is there.
    fn load_from_template(&mut self, t: &mut Trigger, resref: &[u8; 16]) -> bool {
        let mut gff = lists::GitTemplate::new(self.load, restype::UTT, |l, r, s| t.load(r, s, l.talk, l.rules));
        matches!(crate::object_life::trigger::load_from_template(&mut gff, resref), Ok(n) if n != 0)
    }

    fn git_fields(&mut self, t: &mut Trigger, e: u32) {
        let git = self.git;
        let module = resref_text(&git.resref(e, b"LinkedToModule", [0; 16]).1);
        let current = t.transition_destination.clone();
        t.transition_destination = Loc::read(git, e, "TransitionDestination", &current, self.load.talk).1;
        t.linked_to = git.text(e, "LinkedTo", b"").1;
        t.linked_to_module = module;
        t.linked_to_flags = git.byte(e, "LinkedToFlags", 0).1;
    }

    fn position(&mut self, e: u32) -> [u32; 3] {
        object::read_vector(self.git, e, POSITION_LABELS)
    }

    fn set_position(&mut self, t: &mut Trigger, p: [u32; 3]) {
        t.object.set_position(p, false);
    }

    fn geometry(&mut self, t: &mut Trigger, e: u32) {
        if let Some(list) = self.git.list(e, b"Geometry") {
            t.load_geometry(self.git, &list);
        }
    }

    fn delete(&mut self, t: Trigger) {
        self.load.discard(t.object.id);
    }

    fn load_object_state(&mut self, _: &mut Trigger, _: u32) {}

    fn add_to_area(&mut self, t: &mut Trigger, p: [u32; 3], _run_scripts: bool) {
        self.load.add(&mut t.object, p);
    }

    fn is_trap(&mut self, t: &Trigger) -> bool {
        t.is_trap != 0
    }

    fn add_trap(&mut self, _: &Trigger) {}

    fn keep(&mut self, t: Trigger) {
        self.out.push(t);
    }
}

/// CSWSTrigger's constructor over the GIT loader: the id the constructor counter gave it, the trap
/// radius's ranges.2da read (the global it fills isn't the trigger's).
struct TriggerBuilt<'r> {
    id: u32,
    rules: &'r dyn Rules,
}

impl crate::object_life::trigger::Construct for TriggerBuilt<'_> {
    fn object(&mut self, _: u8, _: u32) -> u32 {
        self.id
    }
    fn ai_add(&mut self, _: u32) {}
    fn primary_range(&mut self, row: i32) -> Option<f32> {
        match self.rules.float(crate::rules::Table::Ranges, row, "PrimaryRange") {
            Some((v, true)) => Some(v),
            _ => None,
        }
    }
    fn set_trap_radius(&mut self, _: f32) {}
}

#[allow(clippy::too_many_arguments)]
pub fn load_triggers(area: ObjectId, git: &dyn Reader, top: u32, from_save: bool, use_templates: bool, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (Vec<Trigger>, Vec<Constructed>) {
    let mut l = Load { area, from_save, use_templates, ids, res, talk, rules, constructed: Vec::new() };
    let mut out = Vec::new();
    l.triggers(git, top, &mut out);
    (out, l.constructed)
}

/// One of LoadGIT's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Creatures,
    Items,
    Doors,
    Encounters,
    Waypoints,
    Sounds,
    Placeables,
    Stores,
    AreaEffects,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: ObjectId,
    pub tag: Vec<u8>,
    pub position: [u32; 3],
    pub orientation: [u32; 3],
    /// A door's or placeable's trap flag: the loader appends its id to the area's list.
    pub trap: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn load_list(list: List, area: ObjectId, git: &dyn Reader, top: u32, from_save: bool, use_templates: bool, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> (Vec<Kept>, Vec<Constructed>) {
    let mut l = Load { area, from_save, use_templates, ids, res, talk, rules, constructed: Vec::new() };
    let kept = |o: &object::Object, trap: bool| Kept { id: o.id, tag: o.tag.clone(), position: o.position, orientation: o.orientation, trap };
    let mut out = Vec::new();
    match list {
        List::Creatures => {
            let mut v = Vec::new();
            l.creatures(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
        List::Items => {
            let mut v = Vec::new();
            l.items(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
        List::Doors => {
            let mut v = Vec::new();
            l.doors(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, o.trap_flag != 0)));
        }
        List::Encounters => {
            let mut v = Vec::new();
            l.encounters(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
        List::Waypoints => {
            let mut v = Vec::new();
            l.waypoints(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
        List::Sounds => {
            let mut v = Vec::new();
            l.sounds(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
        List::Placeables => {
            let mut v = Vec::new();
            l.placeables(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, o.trap_flag != 0)));
        }
        List::Stores => {
            let mut v = Vec::new();
            l.stores(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
        List::AreaEffects => {
            let mut v = Vec::new();
            l.area_effects(git, top, &mut v);
            out.extend(v.iter().map(|o| kept(&o.object, false)));
        }
    }
    (out, l.constructed)
}

impl Area {
    /// CSWSArea::LoadGIT(from_save) on the area's GIT: tsl-module's lift
    /// (`area_runtime::load::load_git`) over `GitRun`: from a save, the weather (an interior's is
    /// 0xff, not started); then each list (see the module docs). `ids` are the server's counters
    /// as LoadGIT finds them. What the standalone flow asks that tsl-world doesn't model here is the
    /// caller's: the GIT's Exists and open (the caller has it), the area's variables, and
    /// LoadProperties / LoadMaps / LoadPlaceableCameras (save/git.rs `load_properties` runs the
    /// first where the caller wants it).
    pub fn load_git(&mut self, git: &dyn Reader, from_save: bool, ids: &mut ObjectIds, res: &dyn Resources, talk: &dyn Talk, rules: &dyn Rules) -> Git {
        let top = git.top_level().unwrap_or(0);
        let l = Load { area: self.id, from_save, use_templates: false, ids, res, talk, rules, constructed: Vec::new() };
        let mut run = GitRun { area: self, git, top, l, out: Git::default() };
        tsl_module::area_runtime::load::load_git(&mut run, from_save as u32);
        let GitRun { l, mut out, .. } = run;
        out.constructed = l.constructed;
        out
    }
}

/// LoadGIT's host: the area's weather fields and flags (+4) by their offsets
/// the GIT's top struct, and the list loaders (`Load`'s, tsl-module's list lifts underneath).
struct GitRun<'a, 'b> {
    area: &'a mut Area,
    git: &'a dyn Reader,
    top: u32,
    l: Load<'b>,
    out: Git,
}

impl tsl_module::area_runtime::update::Fields for GitRun<'_, '_> {
    fn byte(&self, at: usize) -> u8 {
        match at {
            tsl_module::area_runtime::at::WEATHER => self.area.current_weather,
            _ => 0,
        }
    }
    fn set_byte(&mut self, at: usize, value: u8) {
        if at == tsl_module::area_runtime::at::WEATHER {
            self.area.current_weather = value;
        }
    }
    fn field(&self, at: usize) -> u32 {
        match at {
            tsl_module::area_runtime::at::FLAGS => self.area.flags,
            tsl_module::area_runtime::at::WEATHER_STARTED => self.area.weather_started,
            _ => 0,
        }
    }
    fn set_field(&mut self, at: usize, value: u32) {
        if at == tsl_module::area_runtime::at::WEATHER_STARTED {
            self.area.weather_started = value;
        }
    }
}

impl tsl_module::area_runtime::load::Git for GitRun<'_, '_> {
    fn exists(&mut self) -> bool {
        true
    }
    fn open(&mut self) -> bool {
        true
    }
    fn close(&mut self) {}
    fn release_are(&mut self) {}
    fn load_variables(&mut self) {}
    fn top_byte(&mut self, label: &str) -> u8 {
        self.git.byte(self.top, label, 0).1
    }
    fn load_list(&mut self, list: tsl_module::area_runtime::load::ListLoader, _from_save: u32, use_templates: u32) {
        use tsl_module::area_runtime::load::ListLoader as L;
        let (git, top, out) = (self.git, self.top, &mut self.out);
        self.l.use_templates = use_templates != 0;
        out.use_templates = use_templates != 0;
        match list {
            L::Creatures => self.l.creatures(git, top, &mut out.creatures),
            L::Items => self.l.items(git, top, &mut out.items),
            L::Doors => self.l.doors(git, top, &mut out.doors),
            L::Triggers => self.l.triggers(git, top, &mut out.triggers),
            L::Encounters => self.l.encounters(git, top, &mut out.encounters),
            L::Waypoints => self.l.waypoints(git, top, &mut out.waypoints),
            L::Sounds => self.l.sounds(git, top, &mut out.sounds),
            L::Placeables => self.l.placeables(git, top, &mut out.placeables),
            L::Stores => self.l.stores(git, top, &mut out.stores),
            L::AreaEffects => self.l.area_effects(git, top, &mut out.area_effects),
        }
    }
    fn load_properties(&mut self) {}
    fn load_maps(&mut self) {}
    fn load_placeable_cameras(&mut self) {}
}
