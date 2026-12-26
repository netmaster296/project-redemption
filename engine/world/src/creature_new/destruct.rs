//! CSWSCreature's destructor: `Creature::destruct`
//! its calls into the world made in its order through [`Destruct`], what it frees dropped.
//!
//! The stats are freed before RemoveObject and the lookup table's removal run (the game's is
//! null by then): an implementation of those must not read them.

use crate::creature::Creature;
use crate::creature_new::NoServer;
use crate::item::Item;
use crate::object::{Object, ObjectId};

/// The inventory's slots the destructor walks (GetItemInSlot(1 << slot) for each).
pub const SLOTS: u32 = 0x14;
/// The PC flag the faction's removal skips.
pub const PC_FLAG: u16 = 0x10e8;
/// The destructor's `ret` (no arguments).
pub const RET: u32 = 0x0056_3c38;

/// What ~CSWSCreature asks of the world, in its order (none of these functions are its own).
pub trait Destruct {
    fn in_area(&mut self, c: &Creature) -> bool;
    /// CSWSCreature::RemoveFromArea(0).
    fn remove_from_area(&mut self, c: &mut Creature);
    /// An item's deleting destructor: CSWSItem's destructor
    /// and the free.
    fn delete_item(&mut self, item: Item);
    /// CSWSCreature::GetFaction: the faction of the stats' faction id, if there is
    /// one (Some: the id it was found by).
    fn faction(&mut self, c: &Creature) -> Option<u32>;
    /// on that faction (CSWSFaction's RemoveMember).
    fn remove_faction_member(&mut self, faction: u32, id: ObjectId);
    /// CServerAIMaster::RemoveObject(creature).
    fn remove_ai_object(&mut self, c: &Creature);
    /// CServerExoApp::GetModule isn't null.
    fn has_module(&mut self) -> bool;
    /// CSWSModule::RemoveObjectFromLookupTable(tag, id).
    fn remove_from_lookup_table(&mut self, tag: &[u8], id: ObjectId);
    /// CSWSObject::~CSWSObject.
    fn destruct_object(&mut self, object: Object);
}

/// A creature dropped without a server: in no area, its items deleted (dropped), no faction or
/// module, CSWSObject's destructor its memory only.
impl Destruct for NoServer {
    fn in_area(&mut self, _: &Creature) -> bool {
        false
    }
    fn remove_from_area(&mut self, _: &mut Creature) {}
    fn delete_item(&mut self, _: Item) {}
    fn faction(&mut self, _: &Creature) -> Option<u32> {
        None
    }
    fn remove_faction_member(&mut self, _: u32, _: ObjectId) {}
    fn remove_ai_object(&mut self, _: &Creature) {}
    fn has_module(&mut self) -> bool {
        false
    }
    fn remove_from_lookup_table(&mut self, _: &[u8], _: ObjectId) {}
    fn destruct_object(&mut self, _: Object) {}
}

impl Creature {
    /// ~CSWSCreature on the world `w`, in its order.
    pub fn destruct(mut self, w: &mut dyn Destruct) {
        if w.in_area(&self) {
            w.remove_from_area(&mut self);
        }
        // The repository's items from the last (`inventory` is in its order).
        while let Some(item) = self.inventory.pop() {
            w.delete_item(item);
        }
        // The slots' items, slot 0 to 19 (an entry's key is its slot's bit), then any duplicates.
        for slot in 0..SLOTS {
            if let Some(i) = self.equipment.iter().position(|e| e.0 == 1 << slot) {
                w.delete_item(self.equipment.remove(i).1);
            }
        }
        while let Some((_, item)) = self.equipment.pop() {
            w.delete_item(item);
        }
        if let Some(faction) = w.faction(&self)
            && self.field(PC_FLAG, 4) == 0
        {
            w.remove_faction_member(faction, self.object.id);
            self.stats.faction = u32::MAX;
        }
        // The stats freed.
        w.remove_ai_object(&self);
        if w.has_module() {
            w.remove_from_lookup_table(&self.object.tag, self.object.id);
        }
        // The CPathfindInformation, the combat round, the repository, the inventory, the lists,
        // the visible list's entries, the follow info, the strings and the records: memory.
        let Creature { object, .. } = self;
        w.destruct_object(object);
    }
}
