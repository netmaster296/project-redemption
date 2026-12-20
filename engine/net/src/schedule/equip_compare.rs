//! The equipment compare of one object's visit and its store: (the appearance
//! mask the 'U' record's equipment part is written for) and (the copy into the
//! last-update object after the record went out). Only a creature (type 5) has one.
//!
//! | bit | LUO | creature |
//! | 0x1 | WORD + 0x10 | WORD + 0x1184 |
//! | 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80 | BYTEs + 0x12.. + 0x18 | BYTEs + 0x1186.. + 0x118c |
//! | 0x800, 0x1000 | BYTEs + 0x19, + 0x1a | BYTEs + 0x118d, + 0x118e |
//! | 0x4000 | DWORD + 0x1c | DWORD + 0x1190 |
//! | 0x8000 | BYTE + 0x20 | BYTE + 0x1194 |
//! | 0x200 | DWORDs + 0, + 4, + 8, + 0xc | the four item ids |
//! | 0x2000 | WORD + 0x2a | WORD + 0x10ec |

/// The four inventory slots asks, in its order.
pub const ITEM_SLOTS: [u32; 4] = [0x20, 0x10, 2, 1];
/// An empty slot's id.
pub const NO_ITEM: u32 = 0x7f00_0000;

/// The appearance block, on the creature (+ 0x1174 .. + 0x1194, + 0x10ec) or in the LUO's head
/// (+ 0 .. + 0x20, + 0x2a).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Equipment {
    /// The item ids of the slots 0x20, 0x10, 2 and 1.
    pub items: [u32; 4],
    /// + 0x10 (+ 0x1184).
    pub w10: u16,
    /// + 0x12 .. + 0x1a (+ 0x1186 .. + 0x118e).
    pub bytes: [u8; 9],
    /// + 0x1c (+ 0x1190).
    pub d1c: u32,
    /// + 0x20 (+ 0x1194).
    pub b20: u8,
    /// + 0x2a (+ 0x10ec).
    pub w2a: u16,
}

/// The mask bit of each of [`Equipment::bytes`].
const BYTE_BITS: [u32; 9] = [2, 4, 8, 0x10, 0x20, 0x40, 0x80, 0x800, 0x1000];

/// : the creature's four item ids after it runs (the slots' items' + 0x14, `NO_ITEM`
/// for an empty slot), and whether it wrote them (it writes all four when any differs).
pub fn refresh_items(current: [u32; 4], in_slots: [Option<u32>; 4]) -> ([u32; 4], bool) {
    let now = in_slots.map(|s| s.unwrap_or(NO_ITEM));
    (now, now != current)
}

/// for a creature whose block already went through [`refresh_items`]; 0 for
/// anything that is not a creature (`kind` is the object's type byte + 8).
pub fn mask(kind: u8, creature: &Equipment, luo: &Equipment) -> u32 {
    if kind != super::compare::TYPE_CREATURE {
        return 0;
    }
    let mut m = u32::from(luo.w10 != creature.w10);
    for (i, bit) in BYTE_BITS.iter().enumerate() {
        if luo.bytes[i] != creature.bytes[i] {
            m |= bit;
        }
    }
    // the engine tests 0x4000 and 0x8000 before 0x800 and 0x1000; the bits do not interact.
    if luo.d1c != creature.d1c {
        m |= 0x4000;
    }
    if luo.b20 != creature.b20 {
        m |= 0x8000;
    }
    if luo.items != creature.items {
        m |= 0x200;
    }
    if luo.w2a != creature.w2a {
        m |= 0x2000;
    }
    m
}

/// What leaves to the game's own functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipStoreOp {
    /// CExoLocString::operator=(luo + 0x90, stats + 0x34).
    LocString90,
    /// CExoLocString::operator=(luo + 0x98, stats + 0x3c).
    LocString98,
}

/// : the LUO's head after the store (+ 0x2a is kept), and the
/// string assignments the mask asks for. Nothing for an object that is not a creature.
pub fn store(kind: u8, creature: &Equipment, luo: &mut Equipment, mask: u32) -> Vec<EquipStoreOp> {
    if kind != super::compare::TYPE_CREATURE {
        return Vec::new();
    }
    let ops = if mask & 0x400 != 0 { vec![EquipStoreOp::LocString90, EquipStoreOp::LocString98] } else { Vec::new() };
    let w2a = luo.w2a;
    *luo = Equipment { w2a, ..*creature };
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_has_its_bit_and_only_creatures_compare() {
        let base = Equipment { items: [1, 2, 3, 4], w10: 5, bytes: [1, 2, 3, 4, 5, 6, 7, 8, 9], d1c: 7, b20: 8, w2a: 9 };
        assert_eq!(mask(5, &base, &base), 0);
        assert_eq!(mask(6, &base, &Equipment::default()), 0);
        let cases: [(fn(&mut Equipment), u32); 6] = [
            (|e| e.w10 ^= 1, 1),
            (|e| e.bytes[7] ^= 1, 0x800),
            (|e| e.d1c ^= 1, 0x4000),
            (|e| e.b20 ^= 1, 0x8000),
            (|e| e.items[3] ^= 1, 0x200),
            (|e| e.w2a ^= 1, 0x2000),
        ];
        for (change, bit) in cases {
            let mut other = base;
            change(&mut other);
            assert_eq!(mask(5, &base, &other), bit);
        }
    }

    #[test]
    fn the_store_keeps_the_word_the_creation_wrote() {
        let now = Equipment { items: [1, 2, 3, 4], w10: 5, w2a: 0x33, ..Default::default() };
        let mut luo = Equipment { w2a: 0x44, ..Default::default() };
        assert!(store(5, &now, &mut luo, 0x2000).is_empty());
        assert_eq!(luo, Equipment { w2a: 0x44, ..now });
        // So 0x2000 comes back on the next compare.
        assert_eq!(mask(5, &now, &luo), 0x2000);
        assert_eq!(store(5, &now, &mut luo, 0x400), [EquipStoreOp::LocString90, EquipStoreOp::LocString98]);
        assert_eq!(refresh_items([1, 2, 3, 4], [Some(1), None, Some(3), Some(4)]), ([1, NO_ITEM, 3, 4], true));
        assert_eq!(refresh_items([1, 2, 3, 4], [Some(1), Some(2), Some(3), Some(4)]).1, false);
    }
}
