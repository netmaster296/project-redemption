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
    /// the next character id, counting down).
    pub fn allocate(&mut self, player: bool) -> ObjectId {
        if player {
            let id = self.next_char[0];
            self.next_char[0] = id.wrapping_sub(1);
            ObjectId(id)
        } else {
            let id = self.next_object[0];
            self.next_object[0] = id.wrapping_add(1);
            ObjectId(id)
        }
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
            if id < 0x7f00_0001 {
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
}
