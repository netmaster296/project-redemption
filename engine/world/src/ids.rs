//! How the server numbers its objects: CGameObjectArray's counters. A new object asks for
//! OBJECT_INVALID and gets the next id; one
//! loaded from a save keeps its id, which pushes the counters past it (AddObjectAtPos
//! ). A saved game stores the counters in module.ifo (Mod_NextObjId0/1
//! Mod_NextCharId0/1), so ids carry on where they left off.

use crate::gff::{Reader, Reads};
use crate::object::ObjectId;

/// CGameObjectArray's counters: the next object id, counting up from 0, and the
/// next player-character id, counting down, each a pair (the second for ids
/// with the top bit set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectIds {
    pub next_object: [u32; 2],
    pub next_char: [u32; 2],
}

impl Default for ObjectIds {
    /// CGameObjectArray's constructor.
    fn default() -> ObjectIds {
        ObjectIds { next_object: [0; 2], next_char: [0x7fff_ffff; 2] }
    }
}

/// Highest valid non-player server object id (24-bit space; `id & 0x7f00_0000 == 0`).
pub const MAX_OBJECT_ID: u32 = 0x00ff_ffff;
/// Lowest valid player-character server object id (just above `OBJECT_INVALID = 0x7f00_0000`).
pub const MIN_CHAR_ID: u32 = 0x7f00_0001;
/// Highest valid player-character server object id.
pub const MAX_CHAR_ID: u32 = 0x7fff_ffff;

impl ObjectIds {
    /// The counters a saved module.ifo holds (CSWSModule's loader reads them with 0 for
    /// missing fields).
    pub fn from_ifo<R: Reader + ?Sized>(r: &R, s: u32) -> ObjectIds {
        let read = |label: &str| r.dword(s, label, 0).1;
        ObjectIds {
            next_object: [read("Mod_NextObjId0"), read("Mod_NextObjId1")],
            next_char: [read("Mod_NextCharId0"), read("Mod_NextCharId1")],
        }
    }

    /// AddInternalObject: a new object's id, the next object id (or, for a player character,
    /// the next character id, counting down), bounded strictly within the valid registerable
    /// ranges so it never returns `OBJECT_INVALID` or an un-registerable `0x0100_0000..=0x7f00_0000` id.
    pub fn allocate(&mut self, player: bool) -> ObjectId {
        if player {
            if self.next_char[0] < MIN_CHAR_ID || self.next_char[0] > MAX_CHAR_ID {
                self.next_char[0] = MAX_CHAR_ID;
            }
            let id = self.next_char[0];
            self.next_char[0] = if id > MIN_CHAR_ID { id - 1 } else { MAX_CHAR_ID };
            ObjectId(id)
        } else {
            if self.next_object[0] > MAX_OBJECT_ID {
                self.next_object[0] = 0;
            }
            let id = self.next_object[0];
            self.next_object[0] = if id < MAX_OBJECT_ID { id + 1 } else { 0 };
            ObjectId(id)
        }
    }

    /// Checked allocation that returns `None` instead of wrapping once the counter has reached
    /// the end of its valid non-overlapping range.
    pub fn try_allocate(&mut self, player: bool) -> Option<ObjectId> {
        if player {
            if self.next_char[0] < MIN_CHAR_ID || self.next_char[0] > MAX_CHAR_ID {
                return None;
            }
            let id = self.next_char[0];
            self.next_char[0] = id - 1;
            Some(ObjectId(id))
        } else {
            if self.next_object[0] > MAX_OBJECT_ID {
                return None;
            }
            let id = self.next_object[0];
            self.next_object[0] = id + 1;
            Some(ObjectId(id))
        }
    }

    /// Allocates an id not currently held by any live object (`in_use(id) == false`), wrapping
    /// cleanly within the valid range when reclaiming transient ids in long sessions.
    pub fn allocate_unused(&mut self, player: bool, mut in_use: impl FnMut(ObjectId) -> bool) -> Option<ObjectId> {
        let span = if player { MAX_CHAR_ID - MIN_CHAR_ID + 1 } else { MAX_OBJECT_ID + 1 };
        for _ in 0..span {
            let id = self.allocate(player);
            if !in_use(id) {
                return Some(id);
            }
        }
        None
    }

    /// AddObjectAtPos: an object that keeps its id. The top bit picks the pair; an object id
    /// (none of 0x7f000000's bits) pushes the next object id past it, a character id
    /// the next character id below it. False for an id it refuses.
    pub fn register(&mut self, id: ObjectId) -> bool {
        let pair = (id.0 >> 31) as usize;
        let id = id.0 & 0x7fff_ffff;
        if id & 0x7f00_0000 == 0 {
            if self.next_object[pair] <= id {
                self.next_object[pair] = id + 1;
            }
        } else {
            if id < MIN_CHAR_ID {
                return false;
            }
            if id <= self.next_char[pair] {
                self.next_char[pair] = id - 1;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbering() {
        let mut ids = ObjectIds::default();
        assert_eq!((ids.allocate(false), ids.allocate(false), ids.allocate(true)), (ObjectId(0), ObjectId(1), ObjectId(0x7fff_ffff)));
        assert!(ids.register(ObjectId(0x40)));
        assert_eq!(ids.allocate(false), ObjectId(0x41));
        assert!(ids.register(ObjectId(5)), "an id below the counter leaves it");
        assert_eq!(ids.next_object[0], 0x42);
        assert!(ids.register(ObjectId(0x7fff_fff0)));
        assert_eq!(ids.allocate(true), ObjectId(0x7fff_ffef));
        assert!(!ids.register(ObjectId(0x7f00_0000)), "OBJECT_INVALID isn't an id");
    }

    #[test]
    fn allocate_never_crosses_register_cliff_or_invalid() {
        let mut ids = ObjectIds { next_object: [MAX_OBJECT_ID, 0], next_char: [MIN_CHAR_ID, MAX_CHAR_ID] };
        let last_obj = ids.allocate(false);
        assert_eq!(last_obj, ObjectId(MAX_OBJECT_ID));
        assert!(ObjectIds::default().register(last_obj));
        // Next non-player allocation wraps cleanly to 0 instead of 0x0100_0000 (which register() rejects).
        let wrapped_obj = ids.allocate(false);
        assert_eq!(wrapped_obj, ObjectId(0));
        assert!(ObjectIds::default().register(wrapped_obj));

        let last_char = ids.allocate(true);
        assert_eq!(last_char, ObjectId(MIN_CHAR_ID));
        assert!(ObjectIds::default().register(last_char));
        // Next player allocation wraps cleanly to MAX_CHAR_ID instead of INVALID (0x7f00_0000).
        let wrapped_char = ids.allocate(true);
        assert_eq!(wrapped_char, ObjectId(MAX_CHAR_ID));
        assert_ne!(wrapped_char, crate::object::INVALID);
        assert!(ObjectIds::default().register(wrapped_char));

        // Checked allocation returns None at the cliff, and allocate_unused skips live ids.
        let mut bounded = ObjectIds { next_object: [MAX_OBJECT_ID + 1, 0], next_char: [0x7f00_0000, MAX_CHAR_ID] };
        assert_eq!(bounded.try_allocate(false), None);
        assert_eq!(bounded.try_allocate(true), None);
        let reclaimed = bounded.allocate_unused(false, |id| id.0 < 3);
        assert_eq!(reclaimed, Some(ObjectId(3)));
    }
}
