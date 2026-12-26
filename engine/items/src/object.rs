//! `CSWSItem` as an object ("CSWSItem (0x30c bytes)"): the
//! constructor and destructor, the area and repository functions, the template loader and the
//! container's GFF list, CopyItem, the item's own AI update and charge bookkeeping, the bag
//! window (OpenInventory / CloseInventory), the icon. Each function here is one of the game's
//! named after it, making its reads, writes and calls in the game's order.
//!
//! The item's own fields are an [`Image`]: every field these functions read or write, at the
//! game's width, so an implementation can lay a live item into one, run a function, and compare
//! every field with what the game's own function left (the runtime `items_object` shadow), or
//! build one for an item it models itself (tsl-world's `Item`). What leaves the item - the AI
//! master's lists, the module's tag table, the area, the base item table, the template's GFF
//! the client's messages, the world clock - is [`Env`]; the container list a GFF holds is
//! [`ContainerLoad`] and [`ContainerSave`], the property list a save writes [`PropertySave`].
//! The bag window works on items in repositories, so it is written over the crate's [`World`]
//! like the rest of the inventory code.
//!
//! `Answer` is `Err(Left)` where the game would read through null (a base item the table
//! doesn't have, an item without the repository the function reads) or where the
//! implementation can't answer; nothing has been written to the image or the env when a
//! function declines before its first write, and the functions say where they decline later.

use crate::acquire::{add_item, item_repository, remove_from_repository};
use crate::examine;
use crate::{Answer, INVALID, Kind, Left, RawProperty, World};

/// A CItemRepository (0x18 bytes): +0 the holder's id, +4 the count of new items, +8 flags (bit
/// 0 sorted; the constructor writes only that bit), // the id list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repository {
    pub holder: u32,
    pub new_count: i32,
    pub sorted: bool,
    pub ids: Vec<u32>,
}

pub fn new_repository(holder: u32, flags: u32) -> Repository {
    Repository { holder, new_count: 0, sorted: flags & 1 != 0, ids: Vec::new() }
}

/// `CItemRepository::~CItemRepository`: the id list's Free. In Rust the repository
/// is dropped; this names the step where a standalone function frees one.
pub fn free_repository(repository: Repository) {
    drop(repository);
}

/// The CSWSItem fields the object functions read and write (offsets in the CSWSItem; its
/// CSWSObject part starts ). `L` is a CExoLocString as the implementation keeps one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image<L> {
    /// : the object id (CSWSObject +4).
    pub id: u32,
    pub item_bytes: [u8; 6],
    /// : the baseitems.2da row (CSWItem's constructor: 30).
    pub base_item: u32,
    /// : the tag (a CExoString; its text).
    pub tag: Vec<u8>,
    pub animation: u32,
    pub uses_shown: u8,
    pub uses: [u8; 8],
    /// : the armour class LoadDataFromGff stores (ComputeArmorClass).
    pub armor_class: u32,
    pub active: Vec<RawProperty>,
    pub passive: Vec<RawProperty>,
    pub charges: u32,
    pub max_charges: u32,
    pub add_cost: u32,
    pub model_variation: u8,
    pub body_variation: u8,
    pub texture_variation: u8,
    pub possessor: u32,
    /// : a container's repository (None: a null pointer).
    pub repository: Option<Repository>,
    pub desc_identified: L,
    pub description: L,
    pub name: L,
    /// (bit 0 identified, 1 open, 2 infinite, 3 droppable, 4 pickpocketable, 5 stolen, 6
    /// not equippable, 7 new, 8 being deleted; the rest left as the heap had them).
    pub flags: u32,
    pub stack: u32,
    /// : the weight LoadDataFromGff stores (TenthLBS).
    pub weight: u32,
    /// : the upgrade slots filled, a bit each.
    pub upgrades: u32,
    pub door_cutting: u32,
    pub door_sabering: u32,
    pub rapid_shot: u32,
    pub sniper: u32,
    pub dex_bonus: u32,
    pub upgrade_level: u32,
    pub upgrade_slots: [u32; 6],
}

/// The flag bits these functions touch.
pub mod flag {
    pub const IDENTIFIED: u32 = 1 << 0;
    pub const OPEN: u32 = 1 << 1;
    pub const INFINITE: u32 = 1 << 2;
    pub const DROPABLE: u32 = 1 << 3;
    pub const PICKPOCKETABLE: u32 = 1 << 4;
    pub const STOLEN: u32 = 1 << 5;
    pub const NON_EQUIPPABLE: u32 = 1 << 6;
    pub const NEW: u32 = 1 << 7;
    pub const DELETING: u32 = 1 << 8;
}

/// The object's animation the constructor sets.
pub const READY_ANIMATION: u32 = 0x2711;
/// CSWItem's constructor's base item.
pub const FIRST_BASE_ITEM: u32 = 0x1e;
/// The charges the constructor gives.
pub const FIRST_CHARGES: u32 = 0x32;
/// The resource type and file type LoadFromTemplate asks for.
pub const UTI: u16 = 0x7e9;
pub const UTI_TYPE: &[u8; 4] = b"UTI ";
/// An event type: CScriptEvent's 0x16 (a container's OnOpened), 0x17 (OnClosed).
pub const EVENT_OPENED: u16 = 0x16;
pub const EVENT_CLOSED: u16 = 0x17;
/// The AI master's event a used-up item gets: 0xb, DestroyObject.
pub const EVENT_DESTROY: u32 = 0xb;

/// What these functions read of a base item (CSWBaseItem, 200 bytes; CSWBaseItemArray::Load
/// fills it from baseitems.2da).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Base {
    /// ModelType (GetIcon: 0 picks the model variation, else the texture variation).
    pub model_type: u8,
    /// Container.
    pub container: u32,
    /// ItemType.
    pub item_type: u8,
}

/// What the object functions do outside the item.
pub trait Env {
    /// `CSWBaseItemArray::GetBaseItem(base)`: None for the null
    /// entry (a row past the table, or one it doesn't have).
    fn base_item(&self, base: u32) -> Answer<Option<Base>>;

    // --- the AI master, the module, the client ------------------------------------------------

    /// `CServerAIMaster::AddObject(item, 0)`.
    fn ai_master_add(&mut self, _item: u32) {}
    /// `CServerAIMaster::RemoveObject(item)`.
    fn ai_master_remove(&mut self, _item: u32) {}
    /// The client's object for the item (`CClientExoApp::GetItemByGameObjectID(
    /// ServerToClientObjectId(id))`), when there is one: out of the client's object array
    /// (`CGameObjectArray::Delete`) and, where that answers 0 with the object, its deleting
    /// destructor.
    fn delete_client_item(&mut self, _item: u32) {}
    /// `CServerExoApp::GetModule` isn't null.
    fn module_loaded(&self) -> bool {
        true
    }
    /// `CSWSModule::AddObjectToLookupTable(tag, id)`.
    fn lookup_add(&mut self, _tag: &[u8], _item: u32) {}
    /// `CSWSModule::RemoveObjectFromLookupTable(tag, id)`.
    fn lookup_remove(&mut self, _tag: &[u8], _item: u32) {}

    // --- the area -------------------------------------------------------------------------------

    /// `CSWSObject::GetArea`: the area's id, None for no area.
    fn area_of(&self, _item: u32) -> Option<u32> {
        None
    }
    /// `CSWSArea::RemoveObjectFromArea(id)`.
    fn area_remove(&mut self, _area: u32, _item: u32) {}
    /// `CSWSArea::AddObjectToArea(id, flag)`.
    fn area_add(&mut self, _area: u32, _item: u32, _flag: u32) {}
    /// `CSWSObject::SetArea(area)`.
    fn set_area(&mut self, _item: u32, _area: Option<u32>) {}
    /// `CSWSObject::SetPosition(&position, a, b, c)`.
    fn set_position(&mut self, _item: u32, _position: [f32; 3], _a: u32, _b: u32, _c: u32) {}

    // --- the world clock and the client (the charges) -------------------------------------------

    /// `CWorldTimer::GetWorldTime(&day, &time)`.
    fn world_time(&mut self) -> (u32, u32) {
        (0, 0)
    }
    /// `CWorldTimer::SubtractWorldTimes(a_day, a_time, b_day, b_time, &days, &ms)`.
    fn subtract_world_times(&mut self, _a: (u32, u32), _b: (u32, u32)) -> (u32, u32) {
        (0, 0)
    }
    fn free_item_uses(&self) -> bool {
        false
    }
    /// `CServerExoApp::GetClientObjectByObjectId(possessor)` isn't null: the possessor is a
    /// player's.
    fn has_client(&self, _object: u32) -> bool {
        false
    }
    /// : the uses message to the possessor's
    /// client.
    fn send_uses(&mut self, _possessor: u32, _item: u32, _shown: u8, _changed: u8, _uses: [u8; 8]) {}
    /// `CSWSMessage::SendServerPlayerItemUpdate_DestroyItem(player, item)` to the user's client.
    fn send_destroy(&mut self, _user: u32, _item: u32) {}
    /// `CServerAIMaster::AddEventDeltaTime(0, 0, caller, object, kind, data = 0)`.
    fn post_event(&mut self, _caller: u32, _object: u32, _kind: u32) {}

    // --- the icon -------------------------------------------------------------------------------

    /// `CSWBaseItem::GetIconResRef(variation, 'm')` (out resref) on the base item.
    fn icon_resref(&mut self, _base: u32, _variation: u8, _kind: u8) -> Answer<[u8; 16]> {
        Err(Left)
    }
}

/// An item that touches nothing outside itself (tsl-world's `Item`, which keeps no AI master,
/// tag table or area lists of its own): every call is a no-op, the base item table unknown.
pub struct Detached;

impl Env for Detached {
    fn base_item(&self, _base: u32) -> Answer<Option<Base>> {
        Err(Left)
    }
}

/// What LoadFromTemplate reads: the UTI as a CResGFF, and LoadDataFromGff on the item.
pub trait Template {
    /// The template's GFF (the CResGFF LoadFromTemplate makes).
    type Gff;
    /// The item the data goes into.
    type Item: ?Sized;
    /// `new CResGFF(0x7e9, "UTI ", resref)`: the resource demanded. Left where operator new
    /// fails (the game then reads through null).
    fn gff_open(&mut self, resref: &[u8; 16]) -> Answer<Self::Gff>;
    /// The CResGFF's : the resource was found and loaded.
    fn gff_loaded(&self, gff: &Self::Gff) -> bool;
    /// `CSWSItem::LoadDataFromGff(gff, GetTopLevelStruct)` on the item.
    fn load_data_from_gff(&mut self, item: &mut Self::Item, gff: &Self::Gff);
    /// The CResGFF's deleting destructor.
    fn gff_close(&mut self, gff: Self::Gff);
}

// --- construction and destruction ------------------------------------------------------------------

pub fn construct<L: Default, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>, id: u32) {
    item.base_item = FIRST_BASE_ITEM;
    item.item_bytes = [0; 6];
    // CSWSObject::CSWSObject(type 6, id, 0): the object's id.
    item.id = id;
    item.desc_identified = L::default();
    item.description = L::default();
    item.name = L::default();
    item.repository = None;
    item.flags &= !flag::OPEN;
    env.ai_master_add(item.id);
    item.animation = READY_ANIMATION;
    item.possessor = INVALID;
    item.active = Vec::new();
    item.passive = Vec::new();
    item.charges = FIRST_CHARGES;
    item.add_cost = 0;
    item.uses_shown = 0;
    item.uses = [0; 8];
    item.flags &= !flag::IDENTIFIED;
    item.flags &= !flag::INFINITE;
    item.armor_class = 0;
    item.stack = 1;
    item.flags &= !flag::STOLEN;
    item.flags |= flag::DROPABLE;
    item.flags |= flag::PICKPOCKETABLE;
    item.model_variation = 1;
    item.flags &= !flag::NON_EQUIPPABLE;
    item.flags &= !flag::NEW;
    item.flags &= !flag::DELETING;
    item.upgrades = 0;
    item.body_variation = 0;
    item.texture_variation = 0;
    item.door_cutting = 0;
    item.door_sabering = 0;
    item.upgrade_level = 0;
    item.sniper = 0;
    item.rapid_shot = 0;
    item.dex_bonus = 0;
    item.upgrade_slots = [0; 6];
}

/// `CSWSItem::~CSWSItem`: the client's copy deleted, the tag out of the module's
/// lookup table (when there is a module), the repository freed, both property arrays freed, out
/// of its area (RemoveFromArea, when it has one), out of the AI master; then the loc strings
/// the CSWSObject part and CSWItem (the caller drops the image).
pub fn destroy<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>) {
    env.delete_client_item(item.id);
    if env.module_loaded() {
        env.lookup_remove(&item.tag, item.id);
    }
    if let Some(r) = item.repository.take() {
        free_repository(r);
    }
    item.active = Vec::new();
    item.passive = Vec::new();
    if env.area_of(item.id).is_some() {
        remove_from_area(env, item);
    }
    env.ai_master_remove(item.id);
}

pub fn delete<L, E: Env + ?Sized>(env: &mut E, mut item: Image<L>, flags: u32) -> Option<Image<L>> {
    destroy(env, &mut item);
    if flags & 1 != 0 { None } else { Some(item) }
}

/// The CSWSObject dispatch table's `AsSWSItem`: the CSWSItem from its CSWSObject part
/// (`this - 0x10`).
pub const AS_ITEM_ADJUST: i32 = -0x10;
/// The CSWSObject dispatch table's `GetFirstName`: the CSWSObject part + 0x2b0, the
/// item's LocalizedName.
pub fn first_name<L>(item: &Image<L>) -> &L {
    &item.name
}

// --- the area --------------------------------------------------------------------------------------

pub fn add_to_area<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>, area: Option<u32>, position: [f32; 3], flag: u32) {
    remove_from_area(env, item);
    if let Some(area) = area {
        env.set_area(item.id, Some(area));
        env.set_position(item.id, position, 0, 1, 0);
        if let Some(now) = env.area_of(item.id) {
            env.area_add(now, item.id, flag);
        }
    }
}

/// `CSWSItem::RemoveFromArea`: the area's RemoveObjectFromArea(id) when it has one
/// then SetArea(null) and SetPosition(&(0, 0, 0), 1, 1, 0) whatever it had.
pub fn remove_from_area<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>) {
    if let Some(area) = env.area_of(item.id) {
        env.area_remove(area, item.id);
    }
    env.set_area(item.id, None);
    env.set_position(item.id, [0.0; 3], 1, 1, 0);
}

// --- the repository --------------------------------------------------------------------------------

pub fn init_repository<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>, holder: u32) -> Answer<()> {
    if let Some(r) = item.repository.take() {
        free_repository(r);
    }
    let base = env.base_item(item.base_item)?.ok_or(Left)?;
    if base.container != 0 {
        item.repository = Some(new_repository(holder, 0));
    }
    Ok(())
}

// --- the template ----------------------------------------------------------------------------------

pub fn load_from_template<T: Template + ?Sized>(t: &mut T, item: &mut T::Item, resref: &[u8; 16]) -> Answer<bool> {
    let gff = t.gff_open(resref)?;
    if !t.gff_loaded(&gff) {
        t.gff_close(gff);
        return Ok(false);
    }
    t.load_data_from_gff(item, &gff);
    t.gff_close(gff);
    Ok(true)
}

/// What ReadContainerItemsFromGff reads and makes: the container's GFF list and the items it
/// holds (each a separate object: `Item` is the implementation's handle for one).
pub trait ContainerLoad {
    type Element: Copy;
    type Item;
    /// The container's repository isn't null.
    fn has_repository(&self) -> bool;
    /// `CResGFF::GetList(&list, struct, "ItemList")` answering 1: the list's elements
    /// (`GetListCount`, `GetListElement`), None for no list.
    fn item_list(&mut self) -> Option<Vec<Self::Element>>;
    /// `ReadFieldDWORD(element, "ObjectId", &found, 0x7f000000)`.
    fn object_id(&mut self, e: Self::Element) -> u32;
    /// `operator new(0x30c)` and `CSWSItem::CSWSItem(id)`: None where operator new answers null
    /// (nothing is made and the entry is passed over).
    fn construct(&mut self, id: u32) -> Option<Self::Item>;
    /// `CSWSItem::LoadItem(gff, element)` on the new item.
    fn load_item(&mut self, item: &mut Self::Item, e: Self::Element) -> u32;
    /// The new item's deleting destructor.
    fn delete(&mut self, item: Self::Item);
    /// `ReadFieldBYTE(element, "Repos_PosX", &found, 0xff)` and "Repos_Posy" (read, unused).
    fn repository_position(&mut self, _e: Self::Element) -> (u8, u8) {
        (0xff, 0xff)
    }
    /// `CItemRepository::AddItem(&item, 1, 0, 1)` on the container's repository: its answer and
    /// the id the item pointer holds afterwards (None: AddItem nulled it; a merged stack's id
    /// when it stacked).
    fn add_item(&mut self, item: Self::Item) -> (u32, Option<u32>);
    /// (SetPossessor) on the item.
    fn set_possessor(&mut self, item: u32, holder: u32);
}

pub fn read_container_items<C: ContainerLoad + ?Sized>(c: &mut C, holder: u32) {
    if !c.has_repository() {
        return;
    }
    let Some(elements) = c.item_list() else { return };
    for e in elements {
        let id = c.object_id(e);
        let Some(mut item) = c.construct(id) else { continue };
        if c.load_item(&mut item, e) == 0 {
            c.delete(item);
            continue;
        }
        let _ = c.repository_position(e);
        let (answer, kept) = c.add_item(item);
        if answer != 0
            && let Some(kept) = kept
        {
            c.set_possessor(kept, holder);
        }
    }
}

/// What SaveContainerItems writes: the container's list into the save's GFF.
pub trait ContainerSave {
    /// `CResGFF::AddList(&list, struct, "ItemList")`.
    fn add_list(&mut self);
    /// The repository's count.
    fn count(&self) -> usize;
    /// `CResGFF::AddListElement(&element, &list, index)` then `ItemListGetItem(index)` and
    /// `SaveItem(gff, element)` on it. Left where ItemListGetItem answers null (the game's
    /// SaveItem would read through it).
    fn save_item(&mut self, index: usize) -> Answer<()>;
}

pub fn save_container_items<C: ContainerSave + ?Sized>(c: &mut C) -> Answer<()> {
    c.add_list();
    let mut i = 0;
    while i < c.count() {
        c.save_item(i)?;
        i += 1;
    }
    Ok(())
}

/// The fields the property saver writes, in its order.
pub trait PropertySave {
    /// `CResGFF::AddList(&list, struct, "PropertiesList")`.
    fn add_list(&mut self);
    /// `CResGFF::AddListElement(&element, &list, index)`: the next writes go to it.
    fn add_element(&mut self, index: u32);
    /// `WriteFieldWORD(element, value, label)`.
    fn word(&mut self, label: &'static str, value: u16);
    /// `WriteFieldBYTE(element, value, label)`.
    fn byte(&mut self, label: &'static str, value: u8);
}

/// One property's fields, in the saver's order (PropertyName, Subtype, CostTable, CostValue,
/// Param1, Param1Value, ChanceAppear, UsesPerDay, Useable's low byte, UpgradeType, PropUpgrade).
fn save_property<S: PropertySave + ?Sized>(s: &mut S, p: &RawProperty) {
    let word = |at: usize| u16::from_le_bytes([p[at], p[at + 1]]);
    s.word("PropertyName", word(0));
    s.word("Subtype", word(2));
    s.byte("CostTable", p[4]);
    s.word("CostValue", word(6));
    s.byte("Param1", p[8]);
    s.byte("Param1Value", p[9]);
    s.byte("ChanceAppear", p[0xa]);
    s.byte("UsesPerDay", p[0x10]);
    s.byte("Useable", p[0xc]);
    s.byte("UpgradeType", p[0x11]);
    s.word("PropUpgrade", word(0x12));
}

pub fn save_properties<L, S: PropertySave + ?Sized>(s: &mut S, item: &Image<L>) {
    s.add_list();
    for (i, p) in item.active.iter().enumerate() {
        s.add_element(i as u32);
        save_property(s, p);
    }
    let first = item.active.len() as u32;
    for (i, p) in item.passive.iter().enumerate() {
        s.add_element(i as u32 + first);
        save_property(s, p);
    }
}

// --- CopyItem --------------------------------------------------------------------------------------

/// Not copied: the plot flag, the stolen and new bits, the handlers' fields, the uses shown.
pub fn copy_item<L: Clone, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>, src: Option<&Image<L>>) -> bool {
    let Some(src) = src else { return false };
    if src.repository.as_ref().is_some_and(|r| !r.ids.is_empty()) {
        return false;
    }
    item.desc_identified = src.desc_identified.clone();
    item.description = src.description.clone();
    item.name = src.name.clone();
    item.tag = src.tag.clone();
    item.possessor = src.possessor;
    if src.repository.is_some() {
        item.repository = Some(new_repository(item.id, 0));
    }
    item.model_variation = src.model_variation;
    // The counts, and for a count above 0 a new array with the source's records (the old
    // pointer, the constructor's null, isn't freed; for 0 it stays).
    item.active = src.active.clone();
    item.passive = src.passive.clone();
    item.add_cost = src.add_cost;
    item.charges = src.charges;
    item.max_charges = src.max_charges;
    item.armor_class = src.armor_class;
    item.flags = item.flags & !flag::INFINITE | src.flags & flag::INFINITE;
    item.stack = src.stack;
    item.weight = src.weight;
    item.flags = item.flags & !flag::IDENTIFIED | src.flags & flag::IDENTIFIED;
    item.upgrades = src.upgrades;
    item.upgrade_level = src.upgrade_level;
    item.upgrade_slots = src.upgrade_slots;
    item.body_variation = src.body_variation;
    item.texture_variation = src.texture_variation;
    item.flags = item.flags & !flag::NON_EQUIPPABLE | src.flags & flag::NON_EQUIPPABLE;
    item.base_item = src.base_item;
    item.item_bytes = src.item_bytes;
    env.lookup_add(&item.tag, item.id);
    true
}

// --- the passive list, the usable properties' uses -------------------------------------------------

pub fn set_passive_count<L>(item: &mut Image<L>, count: u32) {
    item.passive = vec![[0; 0x1c]; count as usize];
}

fn kind(p: &RawProperty) -> u16 {
    u16::from_le_bytes([p[0], p[1]])
}

fn cost_value(p: &RawProperty) -> u16 {
    u16::from_le_bytes([p[6], p[7]])
}

/// as the dword some writers store (1, or 0 for "used").
fn set_useable(p: &mut RawProperty, v: u32) {
    p[0xc..0x10].copy_from_slice(&v.to_le_bytes());
}

fn last_used(p: &RawProperty) -> (u32, u32) {
    (u32::from_le_bytes([p[0x14], p[0x15], p[0x16], p[0x17]]), u32::from_le_bytes([p[0x18], p[0x19], p[0x1a], p[0x1b]]))
}

/// The CastSpell (10) cost values that come back after some minutes, and the minutes in ms.
fn recharge_ms(cost: u16) -> Option<u32> {
    match cost {
        0xe => Some(60_000),
        0xf => Some(120_000),
        0x10 => Some(180_000),
        0x11 => Some(240_000),
        0x12 => Some(300_000),
        _ => None,
    }
}

/// `HasProperty(type, subtype)` on the image: a live usable, then passive
/// property of the type (and the subtype unless it is 0).
fn has_property<L>(item: &Image<L>, kind: u16, subtype: u16) -> bool {
    examine::has_property(&examine_item(item), kind, subtype)
}

/// The image as the examine functions read an item.
pub fn examine_item<L>(item: &Image<L>) -> examine::Item {
    let property = |p: &RawProperty| examine::Property {
        kind: kind(p),
        subtype: u16::from_le_bytes([p[2], p[3]]),
        cost_table: p[4],
        cost_value: cost_value(p),
        param: p[8],
        param_value: p[9],
        useable: p[0xc],
        uses_per_day: p[0x10],
        upgrade: p[0x11],
    };
    examine::Item {
        base: item.base_item as i32,
        active: item.active.iter().map(property).collect(),
        passive: item.passive.iter().map(property).collect(),
        upgrades: item.upgrades,
        stack: item.stack,
        charges: item.charges as i32,
        max_charges: item.max_charges as i32,
    }
}

/// The CSWSObject dispatch table's AIUpdate for an item: with a live CastSpell
/// property (HasProperty(10, 0)), the world time is read once, and every usable CastSpell
/// property with a cost value 14-18 (one use per 1-5 minutes) that is used up (Useable's low
/// byte 0) becomes useable again (the dword 1) once SubtractWorldTimes(now, last used)'s
/// millisecond part reaches its minutes (its day part isn't looked at).
pub fn ai_update<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>) {
    if !has_property(item, 10, 0) {
        return;
    }
    let now = env.world_time();
    for i in 0..item.active.len() {
        let p = item.active[i];
        if kind(&p) != 10 {
            continue;
        }
        let Some(wait) = recharge_ms(cost_value(&p)) else { continue };
        if p[0xc] != 0 {
            continue;
        }
        let (days, ms) = env.subtract_world_times(now, last_used(&p));
        if days > 0 || ms >= wait {
            set_useable(&mut item.active[i], 1);
        }
    }
}

pub fn update_uses<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>) {
    let mut shown: u8 = 0;
    let mut uses = [0u8; 8];
    let view = examine_item(item);
    for (i, p) in item.active.iter().enumerate() {
        if kind(p) != 10 {
            continue;
        }
        let show = match cost_value(p) {
            1 => p[0xc] != 0,
            2..=6 => (item.charges as i32) > 0,
            7 | 0xd..=0x12 => {
                shown |= bit(i);
                continue;
            }
            8..=0xc => p[0x10] != 0,
            _ => false,
        };
        if show {
            if i < 8 {
                uses[i] = examine::property_uses(&view, i as u8) as u8;
            }
            shown |= bit(i);
        }
    }
    let mut changed: u8 = 0;
    for (i, &u) in uses.iter().enumerate() {
        if u != item.uses[i] {
            changed |= 1 << i;
        }
    }
    if shown != item.uses_shown || changed != 0 {
        item.uses_shown = shown;
        item.uses = uses;
        if env.has_client(item.possessor) {
            env.send_uses(item.possessor, item.id, item.uses_shown, changed, item.uses);
        }
    }
}

/// `(byte)(1 << (index & 0x1f))`: the bit of a usable property's index (none from 8 up).
fn bit(index: usize) -> u8 {
    (1u32 << (index as u32 & 0x1f)) as u8
}

/// The base item's ItemType that is used up rather than kept at 0 uses: 0x19
/// 0x2d (45) and 0x2f (47).
fn used_up_type(item_type: u8) -> bool {
    matches!(item_type, 0x19 | 0x2d | 0x2f)
}

pub fn use_charge<L, E: Env + ?Sized>(env: &mut E, item: &mut Image<L>, index: usize, user: u32) -> Answer<()> {
    if env.free_item_uses() {
        return Ok(());
    }
    let Some(&p0) = item.active.get(index) else { return Err(Left) };
    let cost = cost_value(&p0);
    let mut goes = false;
    let mut charged = false;
    let mut timed = false;
    let mut take = 0u32;
    // The property the end looks at: `index`'s, or, after the charged scan, the scan's last.
    let mut last = index;
    match cost {
        1 => {
            let used_up = (item.stack as i32) < 2;
            if used_up {
                set_useable(&mut item.active[index], 0);
            } else {
                item.stack = item.stack.wrapping_sub(1);
            }
            goes = used_up;
        }
        2..=6 => {
            charged = true;
            take = 7 - cost as u32;
        }
        8..=0xc => {
            timed = true;
            let p = &mut item.active[index];
            if p[0x10] != 0 {
                p[0x10] -= 1;
            }
            if p[0x10] == 0 {
                set_useable(p, 0);
            }
        }
        0xe..=0x12 => {
            timed = true;
            let (day, time) = env.world_time();
            let p = &mut item.active[index];
            p[0x14..0x18].copy_from_slice(&day.to_le_bytes());
            p[0x18..0x1c].copy_from_slice(&time.to_le_bytes());
            set_useable(p, 0);
        }
        _ => {}
    }
    if charged {
        let charges = item.charges as i32;
        if take as i32 <= charges {
            item.charges = (charges - take as i32) as u32;
        }
        for i in 0..item.active.len() {
            last = i;
            let p = item.active[i];
            if kind(&p) != 10 {
                continue;
            }
            let need = match cost_value(&p) {
                2 => 5,
                3 => 4,
                4 => 3,
                5 => 2,
                6 => 1,
                _ => continue,
            };
            if (item.charges as i32) < need {
                set_useable(&mut item.active[i], 0);
            }
        }
    }
    if item.active.get(last).is_some_and(|p| p[0xc] == 0) {
        let base = env.base_item(item.base_item)?.ok_or(Left)?;
        if used_up_type(base.item_type) {
            goes = true;
        } else if charged {
            let any = item.active.iter().any(|p| kind(p) == 10 && matches!(cost_value(p), 2..=6) && p[0xc] != 0);
            if !any {
                goes = true;
            }
        }
    }
    if !goes || timed {
        update_uses(env, item);
    } else {
        if env.has_client(user) {
            env.send_destroy(user, item.id);
        }
        item.flags |= flag::DELETING;
        env.post_event(user, item.id, EVENT_DESTROY);
    }
    Ok(())
}

// --- the icon and the upgrade screens' kind ---------------------------------------------------------

pub fn icon<L, E: Env + ?Sized>(env: &mut E, item: &Image<L>) -> Answer<[u8; 16]> {
    let Some(base) = env.base_item(item.base_item)? else { return Ok([0; 16]) };
    let variation = if base.model_type == 0 { item.model_variation } else { item.texture_variation };
    env.icon_resref(item.base_item, variation, b'm')
}

pub fn upgrade_kind<L, E: Env + ?Sized>(env: &mut E, item: &Image<L>) -> Answer<u8> {
    if (item.upgrade_level as i32) <= 0 {
        return Ok(0);
    }
    let base = env.base_item(item.base_item)?.ok_or(Left)?;
    Ok(match base.item_type {
        0..=2 => 3,
        0x27..=0x29 => 1,
        3..=5 => 2,
        0x1f..=0x26 => 4,
        _ => 0,
    })
}

// --- the bag window (a container item's inventory), over World ---------------------------------------

pub fn open_inventory<W: World + ?Sized>(w: &mut W, item: u32, opener: u32) -> Answer<bool> {
    let flags = w.item_flags(item);
    if flags & flag::OPEN != 0 {
        return Ok(false);
    }
    let base = w.item_base(item)?;
    let facts = w.base_facts(base)?.ok_or(Left)?;
    if facts.container == 0 {
        return Ok(false);
    }
    if w.opener_is_player(opener) {
        let repo = w.bag_repo(item)?.ok_or(Left)?;
        let has_items = !w.repo_ids(repo)?.is_empty();
        w.client_open_bag(opener, item, has_items);
    }
    w.post_event(opener, item, EVENT_OPENED, None, &[]);
    w.set_item_flags(item, w.item_flags(item) | flag::OPEN);
    Ok(true)
}

pub fn close_inventory<W: World + ?Sized>(w: &mut W, item: u32, opener: u32, take_all: bool) -> Answer<()> {
    if w.item_flags(item) & flag::OPEN == 0 {
        return Ok(());
    }
    if take_all && w.opener_is_player(opener) {
        let creature = w.player_game_object(opener).ok_or(Left)?;
        if w.kind(creature) != Some(Kind::Creature) {
            return Err(Left);
        }
        let bag = w.bag_repo(item)?.ok_or(Left)?;
        loop {
            let ids = w.repo_ids(bag)?;
            let Some(&last) = ids.last() else { break };
            if !w.item_exists(last) {
                return Err(Left);
            }
            if !remove_from_repository(w, bag, last)? {
                return Err(Left);
            }
            let repo = item_repository(w, creature, true)?;
            let mut moved = Some(last);
            add_item(w, repo, &mut moved, 1, 0, true)?;
        }
    }
    w.post_event(opener, item, EVENT_CLOSED, None, &[]);
    w.set_item_flags(item, w.item_flags(item) & !flag::OPEN);
    Ok(())
}

/// : a container
/// closes for every player whose open container it is
/// `CloseInventory(the player's creature id, 1)`. Nothing for a base item the table doesn't have
/// or one that isn't a container.
pub fn close_for_players<W: World + ?Sized>(w: &mut W, item: u32) -> Answer<()> {
    let base = w.item_base(item)?;
    let Some(facts) = w.base_facts(base)? else { return Ok(()) };
    if facts.container == 0 {
        return Ok(());
    }
    for (open, creature) in w.open_containers() {
        if open == item {
            close_inventory(w, item, creature, true)?;
        }
    }
    Ok(())
}

pub fn clear_new<W: World + ?Sized>(w: &mut W, repo: W::Repo, list: &mut Vec<u32>) {
    let mut i = list.len();
    while i > 0 {
        i -= 1;
        let id = list[i];
        if !w.item_exists(id) {
            continue;
        }
        w.set_item_flags(id, w.item_flags(id) & !flag::NEW);
        w.repo_new_count_down(repo);
        list.remove(i);
    }
}
