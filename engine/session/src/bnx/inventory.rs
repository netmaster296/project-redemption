//! BNXI frames: the host's view of the party's items, gold and a guest's character sheet, sent to
//! guests so their replica (what their inventory, equip and character screens read) keeps up.
//! Pure data: encoding, decoding with caps on every count, and nothing that touches the game.
//! (Moved from legacy-hook's coop_inventory/wire.rs, which re-exports it.)
//!
//! **Ids**: every object id in the body (an item's id and possessor, the party's item ids, the
//! equip slots' items and creatures, the sheet's creature) is a **server** id: the host builds the
//! frame from its server objects and the guest keys its replica by them. An empty slot or no
//! possessor is the server's invalid id, 0x7f000000.
//!
//! A frame is `BNXI`, a kind byte, then the body (little-endian throughout):
//! - kind 1, inventory: party gold, components, chemicals (i32 each), the party repository's
//! new-item count (i32), its ids in order (u16 count, u32 each), the item records (u16
//! count, below), and each party creature's 20 equip slots (u8 count; u32 creature id, 20 x
//! u32 item ids).
//! - kind 2, sheet: creature id, XP (u32), the six abilities and their modifiers (12 bytes from
//! CSWSCreatureStats ), the classes (u8 count; class id, level, then the powers known:
//! u16 count, i32 each), feats and bonus feats (u16 count, u16 each), skill ranks (u8 count
//! bytes).
//!
//! An item record: id, possessor (u32), base item (i32), stack (u16), charges, max charges
//! (u8), flags, Upgrades bits (u32), upgrade level (u8), the six upgrade slots (i32), model
//! body and texture variations (u8), AddCost (u32), plot (u8), the strrefs of LocalizedName
//! Description and DescIdentified (u32), the tag (u8 length, bytes), then the active and
//! passive property counts (u16) and their 0x1c-byte properties as the item holds them.

use super::codec::DecodeError;

pub const TAG: &[u8; 4] = b"BNXI";
pub const KIND_INVENTORY: u8 = 1;
pub const KIND_SHEET: u8 = 2;

/// An item property's size in CSWSItem's arrays.
pub const PROPERTY_SIZE: usize = 0x1c;
/// CSWInventory's slots.
pub const SLOTS: usize = 20;

/// Caps: a frame claiming more is refused whole.
pub const MAX_ITEMS: usize = 4096;
pub const MAX_PROPERTIES: usize = 256;
pub const MAX_TAG: usize = 64;
pub const MAX_CREATURES: usize = 16;
pub const MAX_CLASSES: usize = 2;
pub const MAX_SPELLS: usize = 512;
pub const MAX_FEATS: usize = 2048;
pub const MAX_SKILLS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ItemRecord {
    pub id: u32,
    pub possessor: u32,
    pub base: i32,
    pub stack: u16,
    pub charges: u8,
    pub max_charges: u8,
    pub flags: u32,
    pub upgrades: u32,
    pub upgrade_level: u8,
    pub upgrade_slots: [i32; 6],
    pub variations: [u8; 3],
    pub add_cost: u32,
    pub plot: u8,
    /// LocalizedName, Description, DescIdentified.
    pub strrefs: [u32; 3],
    pub tag: Vec<u8>,
    pub active: u16,
    pub passive: u16,
    /// `(active + passive) * PROPERTY_SIZE` bytes.
    pub properties: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Inventory {
    pub gold: i32,
    pub components: i32,
    pub chemicals: i32,
    pub new_count: i32,
    pub party: Vec<u32>,
    pub items: Vec<ItemRecord>,
    pub slots: Vec<(u32, [u32; SLOTS])>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Class {
    pub id: u8,
    pub level: u8,
    pub spells: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sheet {
    pub creature: u32,
    pub xp: u32,
    pub abilities: [u8; 12],
    pub classes: Vec<Class>,
    pub feats: Vec<u16>,
    pub bonus_feats: Vec<u16>,
    pub skills: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    Inventory(Inventory),
    Sheet(Sheet),
}

struct Out(Vec<u8>);

impl Out {
    fn new(kind: u8) -> Out {
        let mut v = TAG.to_vec();
        v.push(kind);
        Out(v)
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn bytes(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
}

struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Some(head)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn count16(&mut self, cap: usize) -> Option<usize> {
        let n = self.u16()? as usize;
        (n <= cap).then_some(n)
    }
    fn count8(&mut self, cap: usize) -> Option<usize> {
        let n = self.u8()? as usize;
        (n <= cap).then_some(n)
    }
}

/// The frames are built from game memory the encoder has already capped; anything longer than
/// a count's width is cut rather than wrapped.
fn put_count16(out: &mut Out, n: usize) -> usize {
    let n = n.min(u16::MAX as usize);
    out.u16(n as u16);
    n
}

pub fn encode_inventory(inv: &Inventory) -> Vec<u8> {
    let mut out = Out::new(KIND_INVENTORY);
    out.i32(inv.gold);
    out.i32(inv.components);
    out.i32(inv.chemicals);
    out.i32(inv.new_count);
    let n = put_count16(&mut out, inv.party.len().min(MAX_ITEMS));
    inv.party[..n].iter().for_each(|&id| out.u32(id));
    let n = put_count16(&mut out, inv.items.len().min(MAX_ITEMS));
    for r in &inv.items[..n] {
        encode_item(&mut out, r);
    }
    let n = inv.slots.len().min(MAX_CREATURES);
    out.u8(n as u8);
    for (creature, slots) in &inv.slots[..n] {
        out.u32(*creature);
        slots.iter().for_each(|&id| out.u32(id));
    }
    out.0
}

fn encode_item(out: &mut Out, r: &ItemRecord) {
    out.u32(r.id);
    out.u32(r.possessor);
    out.i32(r.base);
    out.u16(r.stack);
    out.u8(r.charges);
    out.u8(r.max_charges);
    out.u32(r.flags);
    out.u32(r.upgrades);
    out.u8(r.upgrade_level);
    r.upgrade_slots.iter().for_each(|&s| out.i32(s));
    out.bytes(&r.variations);
    out.u32(r.add_cost);
    out.u8(r.plot);
    r.strrefs.iter().for_each(|&s| out.u32(s));
    let tag = &r.tag[..r.tag.len().min(MAX_TAG)];
    out.u8(tag.len() as u8);
    out.bytes(tag);
    // Counts and bytes must agree; a record that doesn't goes out with no properties.
    let (active, passive) = (r.active as usize, r.passive as usize);
    if active + passive <= MAX_PROPERTIES && r.properties.len() == (active + passive) * PROPERTY_SIZE {
        out.u16(r.active);
        out.u16(r.passive);
        out.bytes(&r.properties);
    } else {
        out.u16(0);
        out.u16(0);
    }
}

/// Appends `items` as a u16 count and the records (a store's contents in BNXW, coop_store/wire.rs).
pub fn append_items(out: &mut Vec<u8>, items: &[ItemRecord]) {
    let mut o = Out(std::mem::take(out));
    let n = put_count16(&mut o, items.len().min(MAX_ITEMS));
    for r in &items[..n] {
        encode_item(&mut o, r);
    }
    *out = o.0;
}

/// Reads what [`append_items`] wrote from the front of `bytes`, advancing it; None when it is cut
/// short or a count is over its cap.
pub fn take_items(bytes: &mut &[u8]) -> Option<Vec<ItemRecord>> {
    let mut i = In(bytes);
    let n = i.count16(MAX_ITEMS)?;
    let items = (0..n).map(|_| decode_item(&mut i)).collect::<Option<Vec<_>>>()?;
    *bytes = i.0;
    Some(items)
}

pub fn encode_sheet(s: &Sheet) -> Vec<u8> {
    let mut out = Out::new(KIND_SHEET);
    out.u32(s.creature);
    out.u32(s.xp);
    out.bytes(&s.abilities);
    let classes = &s.classes[..s.classes.len().min(MAX_CLASSES)];
    out.u8(classes.len() as u8);
    for c in classes {
        out.u8(c.id);
        out.u8(c.level);
        let n = put_count16(&mut out, c.spells.len().min(MAX_SPELLS));
        c.spells[..n].iter().for_each(|&id| out.i32(id));
    }
    for feats in [&s.feats, &s.bonus_feats] {
        let n = put_count16(&mut out, feats.len().min(MAX_FEATS));
        feats[..n].iter().for_each(|&f| out.u16(f));
    }
    let skills = &s.skills[..s.skills.len().min(MAX_SKILLS)];
    out.u8(skills.len() as u8);
    out.bytes(skills);
    out.0
}

/// A BNXI frame, or an error for anything malformed (wrong tag, kind, a count over its cap, short
/// or trailing bytes).
pub fn decode(frame: &[u8]) -> Result<Frame, DecodeError> {
    if !frame.starts_with(TAG) {
        return Err(DecodeError::NotOurs);
    }
    decode_option(frame).ok_or(DecodeError::Invalid("a malformed BNXI"))
}

fn decode_option(frame: &[u8]) -> Option<Frame> {
    let mut i = In(frame);
    if i.take(4)? != TAG {
        return None;
    }
    let decoded = match i.u8()? {
        KIND_INVENTORY => Frame::Inventory(decode_inventory(&mut i)?),
        KIND_SHEET => Frame::Sheet(decode_sheet(&mut i)?),
        _ => return None,
    };
    i.0.is_empty().then_some(decoded)
}

fn decode_inventory(i: &mut In) -> Option<Inventory> {
    let (gold, components, chemicals, new_count) = (i.i32()?, i.i32()?, i.i32()?, i.i32()?);
    let n = i.count16(MAX_ITEMS)?;
    let party = (0..n).map(|_| i.u32()).collect::<Option<Vec<_>>>()?;
    let n = i.count16(MAX_ITEMS)?;
    let items = (0..n).map(|_| decode_item(i)).collect::<Option<Vec<_>>>()?;
    let n = i.count8(MAX_CREATURES)?;
    let mut slots = Vec::with_capacity(n);
    for _ in 0..n {
        let creature = i.u32()?;
        let mut ids = [0u32; SLOTS];
        for id in &mut ids {
            *id = i.u32()?;
        }
        slots.push((creature, ids));
    }
    Some(Inventory { gold, components, chemicals, new_count, party, items, slots })
}

fn decode_item(i: &mut In) -> Option<ItemRecord> {
    let mut r = ItemRecord { id: i.u32()?, possessor: i.u32()?, base: i.i32()?, stack: i.u16()?, charges: i.u8()?, max_charges: i.u8()?, ..Default::default() };
    r.flags = i.u32()?;
    r.upgrades = i.u32()?;
    r.upgrade_level = i.u8()?;
    for s in &mut r.upgrade_slots {
        *s = i.i32()?;
    }
    r.variations = i.take(3)?.try_into().ok()?;
    r.add_cost = i.u32()?;
    r.plot = i.u8()?;
    for s in &mut r.strrefs {
        *s = i.u32()?;
    }
    let n = i.count8(MAX_TAG)?;
    r.tag = i.take(n)?.to_vec();
    r.active = i.u16()?;
    r.passive = i.u16()?;
    let total = r.active as usize + r.passive as usize;
    if total > MAX_PROPERTIES {
        return None;
    }
    r.properties = i.take(total * PROPERTY_SIZE)?.to_vec();
    Some(r)
}

fn decode_sheet(i: &mut In) -> Option<Sheet> {
    let mut s = Sheet { creature: i.u32()?, xp: i.u32()?, ..Default::default() };
    s.abilities = i.take(12)?.try_into().ok()?;
    let n = i.count8(MAX_CLASSES)?;
    for _ in 0..n {
        let (id, level) = (i.u8()?, i.u8()?);
        let count = i.count16(MAX_SPELLS)?;
        let spells = (0..count).map(|_| i.i32()).collect::<Option<Vec<_>>>()?;
        s.classes.push(Class { id, level, spells });
    }
    let n = i.count16(MAX_FEATS)?;
    s.feats = (0..n).map(|_| i.u16()).collect::<Option<Vec<_>>>()?;
    let n = i.count16(MAX_FEATS)?;
    s.bonus_feats = (0..n).map(|_| i.u16()).collect::<Option<Vec<_>>>()?;
    let n = i.count8(MAX_SKILLS)?;
    s.skills = i.take(n)?.to_vec();
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u32, properties: u16) -> ItemRecord {
        ItemRecord {
            id,
            possessor: 0x7f00_0000,
            base: 12,
            stack: 3,
            charges: 1,
            max_charges: 2,
            flags: 0x18,
            upgrades: 0b101,
            upgrade_level: 1,
            upgrade_slots: [0, 4, 0, 0, 0, 7],
            variations: [1, 2, 3],
            add_cost: 50,
            plot: 0,
            strrefs: [100, 101, 102],
            tag: b"g_w_blstrpstl001".to_vec(),
            active: 1,
            passive: properties - 1,
            properties: (0..properties as usize * PROPERTY_SIZE).map(|b| b as u8).collect(),
        }
    }

    #[test]
    fn inventory_round_trips() {
        let inv = Inventory {
            gold: 1234,
            components: 5,
            chemicals: 6,
            new_count: 2,
            party: vec![0x90, 0x91, 0x1b5],
            items: vec![item(0x90, 3), item(0x91, 1)],
            slots: vec![(0x10, std::array::from_fn(|i| i as u32)), (0x11, [0x7f00_0000; SLOTS])],
        };
        let bytes = encode_inventory(&inv);
        assert_eq!(&bytes[..5], b"BNXI\x01");
        assert_eq!(decode(&bytes), Ok(Frame::Inventory(inv)));
    }

    #[test]
    fn counted_item_lists_round_trip_and_advance_the_slice() {
        let items = vec![item(0x90, 3), item(0x91, 1)];
        let mut bytes = Vec::new();
        append_items(&mut bytes, &items);
        bytes.extend_from_slice(b"tail");
        let mut rest = &bytes[..];
        assert_eq!(take_items(&mut rest), Some(items));
        assert_eq!(rest, b"tail");
        let mut cut = &bytes[..10];
        assert_eq!(take_items(&mut cut), None);
    }

    #[test]
    fn sheet_round_trips() {
        let sheet = Sheet {
            creature: 0x12,
            xp: 9999,
            abilities: [14, 2, 12, 1, 10, 0, 16, 3, 8, 255, 11, 0],
            classes: vec![Class { id: 3, level: 6, spells: vec![1, 2, 0x5a] }, Class { id: 0xc, level: 2, spells: vec![] }],
            feats: vec![1, 2, 300],
            bonus_feats: vec![7],
            skills: vec![4, 0, 1, 2, 3, 4, 5, 6],
        };
        let bytes = encode_sheet(&sheet);
        assert_eq!(decode(&bytes), Ok(Frame::Sheet(sheet)));
    }

    #[test]
    fn malformed_frames_are_refused() {
        let inv = Inventory { items: vec![item(1, 2)], party: vec![1], ..Default::default() };
        let bytes = encode_inventory(&inv);
        for cut in 0..bytes.len() {
            assert!(decode(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode(&trailing).is_err());
        let mut kind = bytes.clone();
        kind[4] = 9;
        assert!(decode(&kind).is_err());
        // A count over its cap: the party list claims 0xffff ids.
        let mut huge = bytes;
        huge[21] = 0xff;
        huge[22] = 0xff;
        assert!(decode(&huge).is_err());
    }

    #[test]
    fn inconsistent_property_bytes_go_out_as_none() {
        let mut r = item(5, 2);
        r.properties.pop();
        let inv = Inventory { items: vec![r.clone()], ..Default::default() };
        let Ok(Frame::Inventory(back)) = decode(&encode_inventory(&inv)) else { panic!() };
        assert_eq!((back.items[0].active, back.items[0].passive, back.items[0].properties.len()), (0, 0, 0));
    }
}
