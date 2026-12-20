//! client_appearance.rs's handler mapping on its own (no install): order and values.

use super::*;
use tsl_net::update::{EquippedItem, ItemLook};

/// Base items: 35 a robe (ModelType 1: the look carries BodyVariation and TextureVar), 44 a head item, 9 a blade.
fn shape(base: u32) -> Option<BaseItemShape> {
    match base {
        35 => Some(BaseItemShape { variations: true, upgrade_word: false }),
        44 | 9 => Some(BaseItemShape { variations: false, upgrade_word: false }),
        _ => None,
    }
}

fn looping(_: u16) -> Option<String> {
    Some("loop".into())
}

fn model(b: u32, v: u8, g: u8) -> Option<String> {
    Some(format!("m{b}_{v}_{}", g as char))
}

fn facts<'a>(tag: Option<&'a [u8]>, area_not_ready: bool, paused: bool, has_model: bool, base: &'a dyn Fn(u32) -> Option<BaseItemShape>) -> Facts<'a> {
    Facts { has_model, area_not_ready, paused, is_player: true, server_tag: tag, base_item: base, looping: &looping, item_model: &model }
}

fn equip(slot: u32, id: u32, base: u32, variation: u8, colours: Option<(u8, u8)>, instant: u32) -> EquipRecord {
    EquipRecord::Equip { slot, last_instant: instant, item: EquippedItem { id, look: ItemLook { base_item: base, look: Some((variation, colours)) }, details: ItemDetails::default() } }
}

fn unequip(slot: u32, instant: u32) -> EquipRecord {
    EquipRecord::Unequip { slot, last_instant: instant }
}

/// A new creature's full block ( after : the four 'D' entries, then an 'A' per slot with an item
/// in the order 2, 1, 0x20, 0x10).
fn full() -> Record {
    let entries = vec![unequip(2, 0), unequip(1, 0), unequip(0x20, 0), unequip(0x10, 0), equip(2, 0x1a5, 35, 1, Some((9, 8)), 0), equip(1, 0x1a4, 44, 8, None, 0), equip(0x10, 0x1a7, 9, 9, None, 0)];
    Record { id: 0x7fff_ffff, flags: 0xffff, w1184: 546, b1186: 0, b1187: 1, b118c: 1, b1194: 0xff, w10ec: 83, equipment: Some((7, entries)), ..Default::default() }
}

fn delta(entries: Vec<EquipRecord>) -> Record {
    Record { id: 1, flags: 0x200, equipment: Some((entries.len() as u8, entries)), ..Default::default() }
}

/// on a creature the 'A' just made: every look field differs from the constructor's block (flags 0xef and the
/// head's 2), the robe's colour BYTEs become the look's +0 and +1, the armour worn, the head item's id; CreateItem
/// with the look's gender letter ('F' for 1); EquipToInventorySlot for the 'D' entries of the body and head slots and
/// the 'A' entries of slots 2 and 1, in the record's order; the hands after the rebuild, held quietly by a creature
/// without a model (SetEquippedItemID), the right hand's last-instant flag cleared after it.
#[test]
fn a_new_creatures_full_block() {
    let mut look = CreatureLook::new();
    let mut items = HashMap::new();
    let base = shape;
    let f = facts(Some(b"t3m4"), true, false, false, &base);
    let (mut d, hands) = begin(&mut look, &mut items, &full(), &f);
    assert_eq!(d.flags, BODY_FLAGS | 2 | 1);
    assert_eq!(d.rebuild, Rebuild::Now);
    assert_eq!((d.look[0], d.look[1]), (9, 8), "the robe's BodyVariation and TextureVar");
    assert_eq!(dword(&d.look, 0x14), 1, "armour worn");
    assert_eq!(dword(&d.look, 0x10), 0x8000_01a4, "the head item's id as sent");
    assert_eq!(word(&d.look, 0x18), 546);
    assert_eq!(d.created, [(0x8000_01a5, 35, 1, b'F'), (0x8000_01a4, 44, 8, b'F'), (0x8000_01a7, 9, 9, b'F')]);
    assert_eq!(d.equips, [(2, OBJECT_INVALID), (1, OBJECT_INVALID), (2, 0x8000_01a5), (1, 0x8000_01a4)]);
    assert_eq!(d.looping_sound, Some(Some("loop".into())), "a new appearance: the looping sound");
    assert!(items[&0x1a4].model_loaded && items[&0x1a7].model_loaded && !items[&0x1a5].model_loaded, "head and hand items load their models; the armour does not");
    finish(&mut look, &items, &mut d, hands, &f, true);
    assert_eq!(d.equips.len(), 5, "the left hand's 'D' is equipped after the rebuild");
    assert_eq!(d.equips[4], (0x20, OBJECT_INVALID));
    assert_eq!(d.held, [(0x10, 0x8000_01a7)], "no model yet: the right hand held quietly");
    assert_eq!(d.instants, [(0x20, 0), (0x10, 0), (0x10, 0)]);
    assert!(d.draws.is_empty(), "nothing showed in the hands");
    assert_eq!(d.stored_row, Some((0xffff, 546)), "the constructor's row (0xffff) kept");
    assert_eq!(look.sound_set, Some(83));
}

/// The head item stays off Kreia, and off the Handmaiden only on appearance 454.
#[test]
fn the_three_womens_heads() {
    let base = shape;
    for (tag, row, loaded) in [(&b"kreia"[..], 546u16, false), (b"VisasMarr", 546, false), (b"handmaiden", 0x1c6, false), (b"handmaiden", 0x1c5, true), (b"atton", 546, true)] {
        let mut look = CreatureLook::new();
        let mut items = HashMap::new();
        let f = facts(Some(tag), true, false, false, &base);
        let r = Record { id: 1, flags: 0x201, w1184: row, equipment: Some((1, vec![equip(1, 0x44, 44, 8, None, 0)])), ..Default::default() };
        begin(&mut look, &mut items, &r, &f);
        assert_eq!(items[&0x44].model_loaded, loaded, "{}", String::from_utf8_lossy(tag));
    }
}

/// delay once the area is ready: 0x1f4 ms, counted down by the AIUpdate's frame (15 frames of 33 ms leave
/// 5 ms; the 16th runs it); 1 while paused (the next AIUpdate). puts the old row back first.
#[test]
fn the_queued_rebuild_waits_for_its_aiupdate() {
    let base = shape;
    let mut look = CreatureLook::new();
    let mut items = HashMap::new();
    let f = facts(None, true, false, false, &base);
    let (mut d, hands) = begin(&mut look, &mut items, &full(), &f);
    finish(&mut look, &items, &mut d, hands, &f, true);
    // builders leave the record's fields in the block (rebuild_look takes dress_look_block's).
    look.block = Appearance { creature: 1, ..record_of(&d.look) };
    // The armour off, the area ready.
    let f = facts(None, false, false, true, &base);
    let (mut d, hands) = begin(&mut look, &mut items, &delta(vec![unequip(2, 0)]), &f);
    assert_eq!((d.flags, d.rebuild), (1, Rebuild::Queued(QUEUED_MS)));
    assert_eq!(dword(&d.look, 0x14), 0, "armour not worn");
    assert_eq!((d.look[0], d.look[1]), (0, 8), "the 'D' zeroes BodyVariation, not TextureVar");
    finish(&mut look, &items, &mut d, hands, &f, true);
    assert_eq!(d.stored_row, None, "a rebuild queued and the block's row the record's: not stored again");
    for _ in 0..15 {
        assert_eq!(ai_update(&mut look, 33), None);
    }
    assert_eq!(look.timer, 5);
    assert_eq!(ai_update(&mut look, 33), Some(d.look));
    assert_eq!(look.timer, 0);
    assert_eq!(ai_update(&mut look, 33), None);
    // Paused: 1, the next AIUpdate whatever its frame.
    let f = facts(None, false, true, true, &base);
    let (d, _) = begin(&mut look, &mut items, &delta(vec![unequip(2, 0)]), &f);
    assert_eq!(d.rebuild, Rebuild::Queued(1));
    assert!(ai_update(&mut look, 0).is_some());
}

/// The hands with a model: an equip that is not instant plays the draw (the hand showed another item, or none); an
/// instant one does not; taking an item off plays it only when the hand showed one.
#[test]
fn the_weapon_switch_draws() {
    let base = shape;
    let mut look = CreatureLook::new();
    let mut items = HashMap::new();
    let f = facts(None, true, false, false, &base);
    let (mut d, hands) = begin(&mut look, &mut items, &full(), &f);
    finish(&mut look, &items, &mut d, hands, &f, true);
    let f = facts(None, false, false, true, &base);
    let mut run = |r: Record| {
        let (mut d, hands) = begin(&mut look, &mut items, &r, &f);
        finish(&mut look, &items, &mut d, hands, &f, true);
        d
    };
    let d = run(delta(vec![unequip(0x10, 1)]));
    assert_eq!((d.draws.clone(), d.equips.clone()), (vec![], vec![(0x10, OBJECT_INVALID)]), "instant: no draw");
    let d = run(delta(vec![unequip(0x10, 0), equip(0x10, 0x50, 9, 10, None, 0)]));
    assert_eq!(d.draws, [0x10], "a new blade in an empty hand");
    assert_eq!(d.instants, [(0x10, 0), (0x10, 0)]);
    let d = run(delta(vec![unequip(0x10, 0)]));
    assert_eq!(d.draws, [0x10], "the blade put away");
    let d = run(delta(vec![unequip(0x20, 0)]));
    assert!(d.draws.is_empty(), "an empty hand emptied");
}
