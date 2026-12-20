use tsl_world::encounter::EncounterCreature;

use crate::Slot;

/// An entry's size.
pub const SIZE: usize = 0x28;

/// One entry, floats as their bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub resref: [u8; 16],
    pub cr: u32,
    pub pool: u32,
    pub mark_18: u32,
    pub mark_1c: u32,
    pub single_spawn: u32,
    pub guaranteed: u32,
}

/// A float's bits after an x87 `fld` / `fstp` (a signaling NaN comes out quiet).
fn x87(bits: u32) -> u32 {
    tsl_world::area_objects_life::x87(bits)
}

impl Entry {
    pub fn new() -> Entry {
        Entry { resref: [0; 16], cr: 0, pool: 0, mark_18: 0, mark_1c: 0, single_spawn: 0, guaranteed: 0 }
    }

    pub fn assign(&mut self, other: &Entry) -> &mut Entry {
        self.resref = other.resref;
        self.cr = x87(other.cr);
        self.pool = x87(other.pool);
        self.mark_18 = other.mark_18;
        self.mark_1c = other.mark_1c;
        self.single_spawn = other.single_spawn;
        self.guaranteed = other.guaranteed;
        self
    }

    /// A creature list entry as the loader leaves it, with its marks (
    /// `Runtime::marks`).
    pub fn of_creature(c: &EncounterCreature, marks: [u32; 3]) -> Entry {
        Entry { resref: c.resref, cr: c.cr, pool: marks[0], mark_18: marks[1], mark_1c: marks[2], single_spawn: c.single_spawn, guaranteed: c.guaranteed }
    }

    /// What the spawn list keeps of an entry.
    pub fn slot(&self) -> Slot {
        Slot { resref: self.resref, cr: self.cr, pool: self.pool }
    }

    /// The entry's bytes as the engine lays them out.
    pub fn to_bytes(&self) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        b[..16].copy_from_slice(&self.resref);
        for (i, w) in [self.cr, self.pool, self.mark_18, self.mark_1c, self.single_spawn, self.guaranteed].into_iter().enumerate() {
            b[16 + 4 * i..20 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        b
    }

    /// An entry read from the game's bytes.
    pub fn from_bytes(b: &[u8; SIZE]) -> Entry {
        let w = |i: usize| u32::from_le_bytes(b[16 + 4 * i..20 + 4 * i].try_into().unwrap());
        Entry { resref: b[..16].try_into().unwrap(), cr: w(0), pool: w(1), mark_18: w(2), mark_1c: w(3), single_spawn: w(4), guaranteed: w(5) }
    }
}

impl Default for Entry {
    fn default() -> Entry {
        Entry::new()
    }
}

/// The empty function `delete` runs on each entry: an entry owns nothing.
pub fn destroy(_entry: &mut Entry) {
    tsl_world::area_objects_life::void_return();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deleted {
    /// operator delete was called (bit 0).
    pub freed: bool,
    /// The block freed or answered starts 4 bytes before the entries (bit 1: an array with
    /// its count in front).
    pub from_count: bool,
    /// How many element destructors ran.
    pub destroyed: usize,
}

/// : with bit 1, `lifecycle helper` over the count stored 4
/// bytes before the entries (each [`destroy`]), then with bit 0 allocator of the block
/// from that count on, the answer that address; without bit 1, with bit 0 allocator of
/// the entries' own address, the answer it.
pub fn delete_entries(entries: &mut Vec<Entry>, flags: u32) -> Deleted {
    if flags & 2 != 0 {
        for e in entries.iter_mut() {
            destroy(e);
        }
        let destroyed = entries.len();
        if flags & 1 != 0 {
            entries.clear();
        }
        return Deleted { freed: flags & 1 != 0, from_count: true, destroyed };
    }
    if flags & 1 != 0 {
        entries.clear();
    }
    Deleted { freed: flags & 1 != 0, from_count: false, destroyed: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructor_zeroes_everything() {
        let e = Entry::new();
        assert_eq!(e.to_bytes(), [0u8; SIZE]);
    }

    #[test]
    fn the_assignment_copies_in_order_through_x87_for_the_floats() {
        let src = Entry { resref: *b"assspawn\0\0\0\0\0\0\0\0", cr: 0x7f80_0001, pool: 2.5f32.to_bits(), mark_18: 3, mark_1c: 4, single_spawn: 1, guaranteed: 6 };
        let mut dst = Entry::new();
        dst.assign(&src);
        assert_eq!(dst, Entry { cr: 0x7fc0_0001, ..src });
        assert_eq!(dst.slot(), Slot { resref: src.resref, cr: 0x7fc0_0001, pool: 2.5f32.to_bits() });
        assert_eq!(Entry::from_bytes(&dst.to_bytes()), dst);
    }

    #[test]
    fn the_vector_deleting_destructor_follows_its_flags() {
        let mut v = vec![Entry::new(); 3];
        assert_eq!(delete_entries(&mut v, 3), Deleted { freed: true, from_count: true, destroyed: 3 });
        assert!(v.is_empty());
        let mut v = vec![Entry::new(); 2];
        assert_eq!(delete_entries(&mut v, 2), Deleted { freed: false, from_count: true, destroyed: 2 });
        assert_eq!(v.len(), 2);
        assert_eq!(delete_entries(&mut v, 1), Deleted { freed: true, from_count: false, destroyed: 0 });
        assert!(v.is_empty());
        let mut v = vec![Entry::new()];
        assert_eq!(delete_entries(&mut v, 0), Deleted { freed: false, from_count: false, destroyed: 0 });
    }
}
