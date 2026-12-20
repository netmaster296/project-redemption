//! standalone here: GetEquippedBy, SetNumActiveProperties, GetActiveProperty
//! (a property's subtype word, for properties of type 10) and SetStackSize. Not here (see the
//! map): the constructor, the virtual methods to 36, GetName, PlayDropSound's table (tsl-audio's item_drop.rs)
//! PowerItem and the effect hang.

/// The modelled size of the item block.
pub const SIZE: usize = 0x1a0;
/// The base item id.
pub const BASE_ITEM: usize = 0xc;
/// The number of active properties and the array of them (0x1c bytes each).
pub const NUM_PROPERTIES: usize = 0x120;
pub const PROPERTIES: usize = 0x124;
/// The id of the creature holding the item (0x7f000000: none).
pub const EQUIPPED_BY: usize = 0x160;
pub const STACK_SIZE: usize = 0x184;
/// One active property's size and the type that carries a subtype word (+2).
pub const PROPERTY_SIZE: u32 = 0x1c;
pub const PROPERTY_WITH_SUBTYPE: u16 = 10;
/// OBJECT_INVALID as the client keeps it.
pub const INVALID_ID: u32 = 0x7f00_0000;

/// What the item's functions need from outside its block.
pub trait ItemHost {
    /// CClientExoApp::GetCreatureByGameObjectID.
    fn creature(&mut self, id: u32) -> u32;
    /// CSWBaseItemArray::GetBaseItem on CSWRules' base items with the item's base item id (the answer's
    /// is read into a local nobody uses).
    fn base_item(&mut self, id: u32);
    /// `allocator` of the properties array.
    fn free(&mut self, pointer: u32);
    /// `allocator` of `size` bytes: the array.
    fn alloc(&mut self, size: u32) -> u32;
    /// The word at `pointer + offset` of an active property.
    fn property_word(&mut self, pointer: u32, offset: u32) -> u16;
}

/// The item's block.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientItem(pub [u8; SIZE]);

impl ClientItem {
    pub fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap())
    }

    pub fn set_word(&mut self, at: usize, value: u32) {
        self.0[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// CSWCItem::GetEquippedBy: 0 for nobody, else the client creature with that id.
    pub fn equipped_by(&self, h: &mut impl ItemHost) -> u32 {
        let id = self.word(EQUIPPED_BY);
        if id == INVALID_ID { 0 } else { h.creature(id) }
    }

    pub fn set_num_active_properties(&mut self, h: &mut impl ItemHost, count: u32) {
        self.set_word(NUM_PROPERTIES, count);
        let old = self.word(PROPERTIES);
        if old != 0 {
            h.free(old);
        }
        let size = count.saturating_mul(PROPERTY_SIZE);
        let new = h.alloc(size);
        self.set_word(PROPERTIES, new);
    }

    pub fn active_property(&self, index: i32) -> u32 {
        if index < 0 || (self.word(NUM_PROPERTIES) as i32) <= index {
            0
        } else {
            (index as u32).wrapping_mul(PROPERTY_SIZE).wrapping_add(self.word(PROPERTIES))
        }
    }

    pub fn property_subtype(&self, h: &mut impl ItemHost, index: i32) -> u32 {
        if index < self.word(NUM_PROPERTIES) as i32 {
            let at = (index as u32).wrapping_mul(PROPERTY_SIZE).wrapping_add(self.word(PROPERTIES));
            if h.property_word(at, 0) == PROPERTY_WITH_SUBTYPE {
                return u32::from(h.property_word(at, 2));
            }
        }
        0xffff_ffff
    }

    pub fn set_stack_size(&mut self, h: &mut impl ItemHost, size: u32) {
        self.set_word(STACK_SIZE, size);
        let base = self.word(BASE_ITEM);
        h.base_item(base);
    }
}

// --- the items on the ground (wave 3: rc-client-objects-update) -----------------------------------------------------
//
// The item is one object of the client's array, whoever holds it: an item a creature's 'P' record equipped
// (client_appearance.rs, `RenderClient::items`) is the same item an 'A' later puts on the ground, so the object an 'A'
// makes over an item `items` holds is that item's.
//
// The item's position, orientation and area go through the item's own virtual functions (CSWCItem virtual methods
// and 36: 0x7fdf20, 0x7fdbc0, 0x7fe2d0), which client_item_more.rs lifts over an [`Env`]: [`ItemEnv`] answers that
// lift's calls from the object's block and the server's walkmesh.

use tsl_net::client::world::{Applied, Deletion};
use tsl_net::ids::ClientId;
use tsl_net::toserver::Decline;
use tsl_net::update::{CreateBody, ItemDetails};

use crate::appearance::OBJECT_INVALID;
use crate::client_appearance::{ClientItem as Held, HANDS, SLOT_HEAD, SLOT_LEFT, SLOT_RIGHT, look_of};
use crate::client_item_more::{self as more, GROUND_GLOBAL, HIT_GLOBAL, callee as k};
use crate::client_object::ClientObject as Block;
use crate::client_object_more::{APP_MANAGER, Answer, Arg, Env, RULES, SLOT};
use crate::render_client::{AREA, ClientIo, ClientObject as ClientEntry, FadeHost, ID_MASK, Kind, RenderClient};
use crate::server_peek::ServerPeek;

/// What the items on the ground did, for the tallies.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    /// 'A' records that made an item, found one nobody holds, and found one a creature wears.
    pub made: u64,
    pub shown_again: u64,
    pub held_found: u64,
    /// Items made over a base item the rules have no row for (CreateItem makes them all the same).
    pub no_base_item: u64,
    /// 'U' records that placed an item (position, orientation) and that joined it to the area again, 'D' records that
    /// deleted an item and that took it out of the area, and calls the lift made that [`ItemEnv`] does not answer.
    pub placed: u64,
    pub joined: u64,
    pub deleted: u64,
    pub left_area: u64,
    pub unmodelled: u64,
}

impl Ground {
    pub fn lines(&self) -> Vec<String> {
        if self.made + self.shown_again + self.held_found + self.placed + self.joined + self.deleted + self.left_area == 0 {
            return Vec::new();
        }
        vec![format!(
            "ui: client: items on the ground: {} made ({} with no baseitems row), {} found with invalid, {} found worn; {} placed by a 'U', {} joined the area at a 'U', {} deleted, {} left the area; {} calls of the standalone flow left unanswered",
            self.made, self.no_base_item, self.shown_again, self.held_found, self.placed, self.joined, self.deleted, self.left_area, self.unmodelled
        )]
    }
}

// --- the item's own virtual functions over the client's block -----------------------------------------------------------

const ITEM_AT: u32 = 0x0001_0000;
const OBJECT_AT: u32 = ITEM_AT + more::OBJECT;
const VECTOR_AT: u32 = 0x0002_0000;
const MANAGER_AT: u32 = 0x0003_0000;
const SERVER_AT: u32 = 0x0003_1000;
const RULES_AT: u32 = 0x0003_2000;
const ARRAY_AT: u32 = 0x0003_3000;
const ROW_AT: u32 = 0x0003_4000;

/// Which of the three words of the vector starting at `from` the dword at `address` is.
fn vector_word(address: u32, from: u32) -> Option<usize> {
    let offset = address.checked_sub(from)?;
    (offset < 12 && offset.is_multiple_of(4)).then_some((offset / 4) as usize)
}

/// What the item's standalone virtual functions are asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// dispatch table : the position.
    Position([f32; 3]),
    /// dispatch table : the orientation.
    Orientation([f32; 3]),
    /// dispatch table : the area.
    Area(u32),
}

pub(crate) struct ItemEnv<'a, 'h, 'p> {
    block: &'a mut Block,
    h: &'a mut FadeHost<'h>,
    peek: &'p dyn ServerPeek,
    base: u32,
    row: bool,
    rotate: u32,
    vector: [u32; 3],
    hit: u32,
    /// The callees the lift made that this environment does not answer.
    pub unmodelled: Vec<u32>,
}

impl<'a, 'h, 'p> ItemEnv<'a, 'h, 'p> {
    pub(crate) fn new(block: &'a mut Block, h: &'a mut FadeHost<'h>, peek: &'p dyn ServerPeek, base: u32, row: bool, rotate: u32) -> Self {
        ItemEnv { block, h, peek, base, row, rotate, vector: [0; 3], hit: 0, unmodelled: Vec::new() }
    }

    pub(crate) fn run(&mut self, what: Place) {
        match what {
            Place::Position(p) => {
                self.vector = p.map(f32::to_bits);
                more::set_position(self, OBJECT_AT, VECTOR_AT);
            }
            Place::Orientation(o) => {
                self.vector = o.map(f32::to_bits);
                more::set_orientation(self, OBJECT_AT, VECTOR_AT);
            }
            Place::Area(a) => more::set_area(self, OBJECT_AT, a),
        }
    }
}

impl Env for ItemEnv<'_, '_, '_> {
    fn call(&mut self, callee: u32, this: Arg, args: &[Arg]) -> Answer {
        match callee {
            k::COMPUTE_HEIGHT => {
                let Some(Arg::V3(at)) = args.get(1) else { return Answer::default() };
                Answer { st0: self.peek.ground_height(at.map(f32::from_bits)).unwrap_or(0.0), ..Answer::default() }
            }
            k::SET_POSITION => {
                if let Some(Arg::V3(at)) = args.first() {
                    crate::client_doors::set_position(self.block, &mut *self.h, at.map(f32::from_bits), None);
                }
                Answer::default()
            }
            k::SET_AREA => {
                if let Some(Arg::W(area)) = args.first() {
                    self.block.set_area(&mut *self.h, *area);
                }
                Answer::default()
            }
            k::GET_BASE_ITEM => Answer { eax: if self.row { ROW_AT } else { 0 }, ..Answer::default() },
            c if c == SLOT | 0x8c || c == SLOT | 0x88 => {
                if let (Arg::W(o), Some(Arg::W(p))) = (this, args.first()) {
                    if c == SLOT | 0x8c {
                        more::set_position(self, o, *p);
                    } else {
                        more::set_orientation(self, o, *p);
                    }
                }
                Answer::default()
            }
            other => {
                self.unmodelled.push(other);
                Answer::default()
            }
        }
    }

    fn peek(&self, address: u32) -> u32 {
        let word = |from: u32, w: [f32; 3]| vector_word(address, from).map(|i| w[i].to_bits());
        if address == APP_MANAGER {
            return MANAGER_AT;
        }
        if address == MANAGER_AT + 8 {
            return SERVER_AT;
        }
        if address == RULES {
            return RULES_AT;
        }
        if address == RULES_AT + 0x34 {
            return ARRAY_AT;
        }
        if address == ITEM_AT + 0xc {
            return self.base;
        }
        if address == OBJECT_AT + 0x20 {
            return self.block.area;
        }
        if let Some(w) = word(OBJECT_AT + 0x24, self.block.position) {
            return w;
        }
        if let Some(w) = word(OBJECT_AT + 0x30, self.block.orientation) {
            return w;
        }
        // The static the item's position and orientation test ("follow the ground's slope"): never written by the game's
        // code (its only references are compares), so 0.
        if address == GROUND_GLOBAL {
            return 0;
        }
        if address == HIT_GLOBAL {
            return self.hit;
        }
        if address == ROW_AT + 0x88 {
            return self.rotate;
        }
        if let Some(i) = vector_word(address, VECTOR_AT) {
            return self.vector[i];
        }
        0
    }

    fn poke(&mut self, address: u32, value: u32) {
        if let Some(i) = vector_word(address, OBJECT_AT + 0x30) {
            self.block.orientation[i] = f32::from_bits(value);
        } else if address == HIT_GLOBAL {
            self.hit = value;
        } else if let Some(i) = vector_word(address, VECTOR_AT) {
            self.vector[i] = value;
        } else if let Some(i) = vector_word(address, OBJECT_AT + 0x24) {
            self.block.position[i] = f32::from_bits(value);
        }
    }
}

impl RenderClient {
    /// : the gender letter, the first character of gender.2da's GENDER cell for the row at the player
    /// creature's look block ('M' 0, 'F' 1, 'B' 2, 'O' 3, 'N' 4); 'M' (CreateItem's default, 0x4d) while there is no
    /// player creature or look block yet; 0 for a row the table lacks (the engine reads the
    /// empty string's first byte).
    fn item_gender(&self) -> u8 {
        let Some(look) = self.player_creature().and_then(|p| self.looks.get(&p)) else { return b'M' };
        let row = usize::from(look_of(&look.block)[0x1b]);
        match self.tables.gender.as_deref() {
            Some(t) => t.get(row, "gender").and_then(|c| c.bytes().next()).unwrap_or(0),
            None => if row == 0 { b'M' } else { b'F' },
        }
    }

    /// Runs the item's own virtual function `what` on the object `key` (CSWCItem 0x7fe2d0, 0x7fdbc0 or 0x7fdf20 through
    /// client_item_more.rs's lift); false when the client has no such object.
    pub(crate) fn item_place(&mut self, key: u32, what: Place, peek: &dyn ServerPeek) -> bool {
        let base = self.items.get(&key).map_or(0, |i| i.base);
        let table = self.tables.baseitems.as_deref().filter(|t| (base as usize) < t.rows());
        let row = table.is_some();
        let rotate = table.and_then(|t| t.get(base as usize, "rotateonground")).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
        let mut unmodelled = 0;
        let found = self.on_block_of(key, peek, |b, h| {
            let mut e = ItemEnv::new(b, h, peek, base, row, rotate);
            e.run(what);
            unmodelled = e.unmodelled.len() as u64;
        });
        self.ground.unmodelled += unmodelled;
        found
    }

    /// The object of an item the client's array holds that this module has no object for yet: an item a creature's 'P'
    /// made (`items`) is in the game's array from the start, and the first 'A', 'U' or 'D' for it reaches that object.
    pub(crate) fn item_object(&mut self, key: u32, id: u32, tag: &str) -> bool {
        if self.objects.contains_key(&key) {
            return true;
        }
        if !self.items.contains_key(&key) {
            return false;
        }
        let mut o = ClientEntry::new(key, Kind::Item);
        o.block.id = id;
        o.tag = tag.to_string();
        self.objects.insert(key, o);
        true
    }

    /// EquipToInventorySlot(slot, 0, 0) on the creature `holder`: the slot's id let go (its
    /// hand's model swapped out and the weapon switch's draw played as `sync_hands` does it for a 'P' record).
    fn item_unequip(&mut self, holder: u32, slot: u32, io: &mut ClientIo) {
        let Some(look) = self.looks.get_mut(&holder) else { return };
        let hand = HANDS.iter().position(|(s, _)| *s == slot);
        // draw: the hand showed an item and GetLastInstant(slot) is 0.
        let shows = hand.is_some_and(|i| look.shown.as_ref().is_some_and(|s| s.hands[i].is_some()));
        let instant = look.last_instant.get(&slot).copied().unwrap_or(0);
        look.equipped.insert(slot, OBJECT_INVALID);
        if hand.is_some() {
            let draws = if shows && instant == 0 { vec![slot] } else { Vec::new() };
            self.sync_hands(holder, &draws, io);
        }
    }

    pub(crate) fn item_add(&mut self, id: ClientId, body: &CreateBody, io: &mut ClientIo) -> Applied {
        let CreateBody::Item { look, details } = body else {
            return Err(Decline::Left("an item 'A' without an item body"));
        };
        let key = id.raw() & ID_MASK;
        let tag = io.peek.log_tag(key).unwrap_or_default();
        if !self.module {
            return Err(Decline::Refused("an item record with no module"));
        }
        let object_kind = self.objects.get(&key).map(|o| o.kind);
        if object_kind.is_some_and(|k| k != Kind::Item) {
            return Err(Decline::Refused("an item record for an object with no item cast"));
        }
        if object_kind.is_some() || self.items.contains_key(&key) {
            self.item_found(key, id.raw(), &tag, details, io);
            return Ok(());
        }
        let Some((variation, _)) = look.look else {
            return Err(Decline::Refused("an item made with a variation the look reader never set"));
        };
        let base = look.base_item;
        let gender = self.item_gender();
        let has_row = self.tables.baseitems.as_deref().is_some_and(|t| (base as usize) < t.rows());
        let mut res = io.scene.own_resources().ok();
        let model = res.as_mut().and_then(|r| crate::dress::item_model_of_letter(r, base, variation, gender));
        if let Some(res) = res.take() {
            io.scene.vfx.res = Some(res);
        }
        self.items.insert(key, Held { id: id.raw(), base, variation, gender, model: model.clone(), model_loaded: false, details: details.clone() });
        let mut o = ClientEntry::new(key, Kind::Item);
        o.block.id = id.raw();
        o.tag = tag.clone();
        o.model = model.clone().unwrap_or_default();
        self.objects.insert(key, o);
        // dispatch table (the attach: nothing without an anim base), (the area), AddObject (the AI list).
        self.item_place(key, Place::Area(AREA), io.peek);
        if !self.ai_list.contains(&key) {
            self.ai_list.push(key);
        }
        self.tally.made += 1;
        self.ground.made += 1;
        if !has_row {
            self.ground.no_base_item += 1;
        }
        let at = self.objects.get(&key).map_or([0.0; 3], |o| o.block.position);
        self.log.push(format!(
            "ui: client: A item {key:#x} \"{tag}\" base {base}{} variation {variation} gender {} model {} -> made, in the area at {:.2},{:.2},{:.2} (no model load: nothing is drawn)",
            if has_row { "" } else { " (no baseitems row)" },
            gender as char,
            model.as_deref().unwrap_or("none"),
            at[0],
            at[1],
            at[2]
        ));
        Ok(())
    }

    /// branches for an item the client already has.
    fn item_found(&mut self, key: u32, id: u32, tag: &str, details: &ItemDetails, io: &mut ClientIo) {
        self.item_object(key, id, tag);
        if let Some(h) = self.items.get_mut(&key) {
            h.details = details.clone();
        }
        // : the creature that wears it as its head item (what the 'P' record's slot 1 set).
        let wearer = self.looks.iter().find(|(_, l)| l.equipped(SLOT_HEAD) & ID_MASK == key).map(|(&c, _)| c);
        let Some(wearer) = wearer else {
            // invalid: SetObjectVisibilityOnSetArea, the area's attach, AddObject.
            self.on_block_of(key, io.peek, |b, h| b.set_object_visibility_on_set_area(h));
            if !self.ai_list.contains(&key) {
                self.ai_list.push(key);
            }
            self.ground.shown_again += 1;
            self.log.push(format!("ui: client: A item {key:#x} \"{tag}\": known, nobody wears it: SetObjectVisibilityOnSetArea, attach, AI list"));
            return;
        };
        // GetEquippedBy: the creature that holds it in any slot.
        let holder = self.looks.iter().find(|(_, l)| l.equipped.values().any(|&e| e & ID_MASK == key)).map(|(&c, _)| c);
        let mut let_go = Vec::new();
        match holder {
            None => {
                if !self.ai_list.contains(&key) {
                    self.ai_list.push(key);
                }
            }
            Some(c) => {
                for slot in [SLOT_RIGHT, SLOT_LEFT, SLOT_HEAD] {
                    if self.looks.get(&c).is_some_and(|l| l.equipped(slot) & ID_MASK == key) {
                        self.item_unequip(c, slot, io);
                        let_go.push(slot);
                    }
                }
            }
        }
        self.item_place(key, Place::Area(0), io.peek);
        self.ground.held_found += 1;
        self.log.push(format!(
            "ui: client: A item {key:#x} \"{tag}\": known, worn by {wearer:#x}: equipped by {}, slots let go {let_go:x?}, area 0, attach",
            holder.map_or("nobody".to_string(), |c| format!("{c:#x}"))
        ));
    }

    pub(crate) fn item_update(&mut self, key: u32, io: &mut ClientIo) {
        if self.objects.get(&key).is_none_or(|o| o.kind != Kind::Item) {
            return;
        }
        self.item_place(key, Place::Area(AREA), io.peek);
        self.ground.joined += 1;
    }

    /// The common part's position and orientation of an item ( calls the item's own
    /// 0x7fe2d0 and 0x7fdbc0), in that order.
    pub(crate) fn item_u_place(&mut self, key: u32, position: Option<[f32; 3]>, orientation: Option<[f32; 3]>, io: &mut ClientIo) {
        if let Some(p) = position {
            self.item_place(key, Place::Position(p), io.peek);
        }
        if let Some(o) = orientation {
            self.item_place(key, Place::Orientation(o), io.peek);
        }
        self.ground.placed += 1;
    }

    /// The item's 'D' record: a first BOOL of 1 takes the item out of the array and destroys it; any
    /// other value (the single 'D' of an item still in the player's area, out of range) calls dispatch table with 0 and
    /// when nobody holds it (GetEquippedBy 0), with 0: the item stays in the array with area 0.
    pub(crate) fn item_delete(&mut self, d: &Deletion, io: &mut ClientIo) -> Applied {
        let key = d.id.raw() & ID_MASK;
        let tag = self.objects.get(&key).map(|o| o.tag.clone()).filter(|t| !t.is_empty()).or_else(|| io.peek.log_tag(key)).unwrap_or_default();
        if self.objects.get(&key).is_some_and(|o| o.kind != Kind::Item) {
            self.log.push(format!("ui: client: D item {key:#x} \"{tag}\": the object is not an item (the handler answers 0)"));
            return Ok(());
        }
        if !self.item_object(key, d.id.raw(), &tag) {
            self.log.push(format!("ui: client: D item {key:#x} \"{tag}\": the client has no such object (the handler answers 0)"));
            return Ok(());
        }
        let held_by_creature = self.looks.values().any(|l| l.equipped.values().any(|&e| e & ID_MASK == key));
        if d.fields[0] & 0xff == 1 {
            self.remove(key, "its 'D' destroyed it (CGameObjectArray::Delete, the destructor)", io.scene);
            if !held_by_creature {
                self.items.remove(&key);
            }
            self.ground.deleted += 1;
            self.log.push(format!("ui: client: D item {key:#x} \"{tag}\" (deleted from the array{})", if held_by_creature { "; a creature still holds the item its look names" } else { "" }));
        } else {
            self.item_place(key, Place::Area(0), io.peek);
            self.ground.left_area += 1;
            self.log.push(format!("ui: client: D item {key:#x} \"{tag}\" (single: area 0{}; stays in the array)", if held_by_creature { ", still held" } else { "" }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        calls: Vec<String>,
        words: Vec<(u32, u16)>,
    }

    impl ItemHost for Host {
        fn creature(&mut self, id: u32) -> u32 {
            self.calls.push(format!("creature {id:#x}"));
            0x1234
        }
        fn base_item(&mut self, id: u32) {
            self.calls.push(format!("base item {id}"));
        }
        fn free(&mut self, pointer: u32) {
            self.calls.push(format!("free {pointer:#x}"));
        }
        fn alloc(&mut self, size: u32) -> u32 {
            self.calls.push(format!("alloc {size:#x}"));
            0x8000
        }
        fn property_word(&mut self, pointer: u32, offset: u32) -> u16 {
            self.words.iter().find(|w| w.0 == pointer + offset).map_or(0, |w| w.1)
        }
    }

    #[test]
    fn the_properties_array_is_replaced_and_sized_by_the_count() {
        let mut item = ClientItem([0; SIZE]);
        let mut h = Host::default();
        item.set_num_active_properties(&mut h, 3);
        assert_eq!(h.calls, ["alloc 0x54"]);
        assert_eq!((item.word(NUM_PROPERTIES), item.word(PROPERTIES)), (3, 0x8000));
        h.calls.clear();
        // 0x9249250 * 0x1c overflows 32 bits: the request is all ones.
        item.set_num_active_properties(&mut h, 0x0924_9250);
        assert_eq!(h.calls, ["free 0x8000", "alloc 0xffffffff"]);
    }

    #[test]
    fn a_property_is_found_by_index_inside_the_count() {
        let mut item = ClientItem([0; SIZE]);
        item.set_word(NUM_PROPERTIES, 2);
        item.set_word(PROPERTIES, 0x8000);
        assert_eq!((item.active_property(-1), item.active_property(0), item.active_property(1), item.active_property(2)), (0, 0x8000, 0x801c, 0));
        let mut h = Host { words: vec![(0x801c, 10), (0x801e, 0x55), (0x8000, 3), (0x8002, 9)], ..Host::default() };
        assert_eq!((item.property_subtype(&mut h, 1), item.property_subtype(&mut h, 0), item.property_subtype(&mut h, 2)), (0x55, 0xffff_ffff, 0xffff_ffff));
    }

    #[test]
    fn nobody_holds_an_item_whose_holder_is_the_invalid_id() {
        let mut item = ClientItem([0; SIZE]);
        let mut h = Host::default();
        item.set_word(EQUIPPED_BY, INVALID_ID);
        assert_eq!(item.equipped_by(&mut h), 0);
        item.set_word(EQUIPPED_BY, 0x7f00_0005);
        assert_eq!(item.equipped_by(&mut h), 0x1234);
        item.set_word(BASE_ITEM, 77);
        item.set_stack_size(&mut h, 9);
        assert_eq!((item.word(STACK_SIZE), h.calls.last().unwrap().as_str()), (9, "base item 77"));
    }
}
