use super::image::{DIRT, Image};
use super::*;
use crate::schedule::compare::{TYPE_AREA_OF_EFFECT, TYPE_CREATURE, TYPE_DOOR, TYPE_ITEM, TYPE_PLACEABLE, TYPE_TRIGGER};

/// A LUO with every modelled field set to a value of its own.
fn rich(kind: u8) -> CreatureLuo {
    CreatureLuo {
        object_type: kind,
        position: [1.5, -2.25, 3.0],
        area: 0x7f00_0000,
        orientation: [0.0, 1.0, 0.5],
        anim: 0x2712,
        speed: 1.75,
        path_end: [9.0, 8.0, 0.0],
        b60: 7,
        w62: 0x1234,
        b64: 2,
        w66: 0x4321,
        d68: 0xdead_0001,
        b6c: 9,
        d70: 0xdead_0002,
        d74: 0xdead_0003,
        d78: 0xdead_0004,
        portrait_resref: *b"po_pfemlig\0\0\0\0\0\0",
        portrait: 0xfffe,
        floats: [100.0, 105.5],
        effects: vec![(0x10, 5, 1), (0x7f5, 0xabcd, 0), (0x11, 0, 255)],
        detect: 3,
        damage_level: 4,
        hp: [-13, 224, 0, 252],
        flag_40: 1,
        leader: 1,
        singleton: 0x7f00_0001,
        d1038: 1,
        list: vec![1, 2, 0xffff_ffff],
        d_e0: 11,
        d_e4: 12,
        d_e8: 13,
        d_ec: 14,
        d_f0: 15,
        reputation: 2,
        visible_bit_0: 1,
        visible_bit_1: 0,
        visible_bit_4: 1,
        w104: 0x0102,
        text_108: b"Exile".to_vec(),
        b110: 5,
        b111: 6,
        class_bytes: [3, 4, 7, 8, 0, 0],
        w118: -2,
        w11a: 300,
        d11c: 0x1100,
        text_120: b"player".to_vec(),
        d128: 0x2800,
        d12c: 0x2c00,
        force: [10, -1, 12, 99],
        d154: 21,
        d158: 22,
        d15c: 23,
    }
}

fn head() -> [u8; HEAD] {
    let mut h = [0u8; HEAD];
    for (i, b) in h.iter_mut().enumerate() {
        *b = i as u8 + 1;
    }
    h
}

fn debug(r: &Result<LuoRecord, LuoError>) -> String {
    format!("{r:?}")
}

#[test]
fn every_type_round_trips() {
    for kind in [TYPE_CREATURE, TYPE_ITEM, TYPE_TRIGGER, TYPE_PLACEABLE, TYPE_DOOR, TYPE_AREA_OF_EFFECT, 0x77] {
        let mut img = Image::new();
        let l = rich(kind);
        let at = img.luo(0x7f00_1234, 1, head(), &l);
        let r = read_luo(&img, at).unwrap();
        assert_eq!((r.addr, r.id, r.visited, r.head), (at, 0x7f00_1234, 1, head()));
        assert_eq!(r.luo, l, "type {kind}");
    }
}

#[test]
fn a_large_address_reads_and_the_top_of_user_space_does_not() {
    let mut img = Image::with_base(0xb000_0000);
    let l = rich(5);
    let at = img.luo(1, 1, head(), &l);
    assert!(at >= 0xb000_0000);
    assert_eq!(read_luo(&img, at).unwrap().luo, l);
    for bad in [0u32, 8, 0xffff, 0xffff_0000 - 0x15f, 0xffff_fff0, u32::MAX] {
        assert!(matches!(read_luo(&img, bad), Err(LuoError::Unreadable { .. })), "{bad:#x}");
    }
    // The last place a whole block fits is still asked of the memory (and refused here: no block).
    assert!(matches!(read_luo(&img, 0xffff_0000 - 0x160), Err(LuoError::Unreadable { .. })));
}

#[test]
fn every_byte_the_store_writes_is_read() {
    // The perturb rule: flip each byte of the modelled block and see whether the reading moves.
    // The bytes that do not move are exactly the game's padding and unused fields.
    let mut img = Image::new();
    let at = img.luo(0x55, 1, head(), &rich(5));
    let base = debug(&read_luo(&img, at));
    let mut still = Vec::new();
    for o in 0..MODELLED as u32 {
        let was = img.read(at + o, 1).unwrap()[0];
        img.put(at + o, &[was ^ 0xff]);
        if debug(&read_luo(&img, at)) == base {
            still.push(o);
        }
        img.put(at + o, &[was]);
    }
    assert_eq!(debug(&read_luo(&img, at)), base);
    // Ranges [from, to): padding and fields the constructor makes that the store never writes
    let unused: &[(u32, u32)] = &[
        (0x29, 0x2c),
        (0x61, 0x62),
        (0x65, 0x66),
        (0x6d, 0x70),
        (0x8e, 0xa0),
        (0xb0, 0xb4),
        (0xb6, 0xba),
        (0xc2, 0xc4),
        (0xdc, 0xe0),
        (0xf5, 0xf8),
        (0x106, 0x108),
        (0x130, 0x13c),
        (0x144, 0x154),
    ];
    let expected: Vec<u32> = (0..MODELLED as u32).filter(|o| unused.iter().any(|&(a, b)| *o >= a && *o < b)).collect();
    assert_eq!(still, expected, "bytes that do not matter, by offset");
}

#[test]
fn a_cexostring_reads_to_its_nul_inside_its_buffer() {
    let mut img = Image::new();
    let mut l = rich(5);
    l.text_108 = b"abc".to_vec();
    let at = img.luo(1, 1, head(), &l);
    // put_text leaves "\0old" after the text: the reading stops at the NUL, not at the size.
    let ptr = img.get32(at + 0x108);
    assert_eq!(img.get32(at + 0x10c), 4);
    img.put32(at + 0x10c, 8);
    assert_eq!(read_luo(&img, at).unwrap().luo.text_108, b"abc");
    // No NUL inside the buffer: the whole buffer.
    img.put(ptr, b"abcdefgh");
    assert_eq!(read_luo(&img, at).unwrap().luo.text_108, b"abcdefgh");
    // A size past the cap, a null text with a dirty size, an unreadable text.
    img.put32(at + 0x10c, MAX_TEXT + 1);
    assert!(matches!(read_luo(&img, at), Err(LuoError::TooLong { .. })));
    img.put32(at + 0x108, 0);
    img.put32(at + 0x10c, 0xdddd_dddd);
    assert_eq!(read_luo(&img, at).unwrap().luo.text_108, b"");
    img.put32(at + 0x108, 0xfeed_0000);
    img.put32(at + 0x10c, 4);
    assert!(matches!(read_luo(&img, at), Err(LuoError::Unreadable { .. })));
}

#[test]
fn counts_are_capped_and_pointers_checked() {
    let mut img = Image::new();
    let at = img.luo(1, 1, head(), &rich(5));
    // Effects: a count past the cap; a negative count is empty; an entry pointer into a freed block.
    img.put32(at + 0xac, MAX_EFFECTS as u32 + 1);
    assert!(matches!(read_luo(&img, at), Err(LuoError::Count { what: "the effect list", .. })));
    img.put32(at + 0xac, (-5i32) as u32);
    assert!(read_luo(&img, at).unwrap().luo.effects.is_empty());
    img.put32(at + 0xac, 3);
    let array = img.get32(at + 0xa8);
    let entry = img.get32(array + 4);
    img.free(entry);
    assert_eq!(read_luo(&img, at).unwrap_err().key(), "an effect entry");
    // The array itself stale.
    img.free(array);
    assert_eq!(read_luo(&img, at).unwrap_err().key(), "the effect list");
    // 0xdddddddd as a count is negative as an i32: empty.
    img.put32(at + 0xa8, 0);
    img.put32(at + 0xac, 0xdddd_dddd);
    assert!(read_luo(&img, at).unwrap().luo.effects.is_empty());
    // The DWORD list.
    img.put32(at + 0xd8, MAX_LIST as u32 + 1);
    assert_eq!(read_luo(&img, at).unwrap_err().key(), "the DWORD list");
    img.put32(at + 0xd8, 2);
    img.put32(at + 0xd4, 0x10);
    assert_eq!(read_luo(&img, at).unwrap_err().key(), "the DWORD list");
}

#[test]
fn a_freed_luo_does_not_read() {
    let mut img = Image::new();
    let at = img.luo(1, 1, head(), &rich(5));
    img.free(at);
    assert!(matches!(read_luo(&img, at), Err(LuoError::Unreadable { .. })));
}

fn player_with(img: &mut Image, ids: &[u32]) -> (u32, Vec<u32>) {
    let luos: Vec<u32> = ids
        .iter()
        .map(|&id| {
            let mut l = rich(5);
            l.hp[0] = id as i16;
            img.luo(id, 1, head(), &l)
        })
        .collect();
    let list = img.linked_list(&luos);
    let party = img.linked_list(&[]);
    (img.player(list, party), luos)
}

#[test]
fn a_list_reads_head_to_tail_with_its_nodes() {
    let mut img = Image::new();
    let (player, luos) = player_with(&mut img, &[10, 20, 30]);
    let snap = read_player_luos(&img, player).unwrap();
    assert!(snap.skipped.is_empty());
    assert_eq!(snap.records.iter().map(|r| r.id).collect::<Vec<_>>(), [10, 20, 30]);
    assert_eq!(snap.records.iter().map(|r| r.addr).collect::<Vec<_>>(), luos);
    let list = img.get32(player + PLAYER_LUO_LIST);
    assert_eq!(snap.records.iter().map(|r| r.node).collect::<Vec<_>>(), img.nodes_of(list));
    assert_eq!(snap.records[2].luo.hp[0], 30);
    let c = Census::of(&snap);
    assert_eq!((c.total, c.creatures, c.skipped), (3, 3, 0));
    assert!(c.line().starts_with("3 LUOs: 3 creatures"));
}

#[test]
fn an_empty_list_is_empty_and_a_bad_player_is_an_error() {
    let mut img = Image::new();
    let (player, _) = player_with(&mut img, &[]);
    assert_eq!(read_player_luos(&img, player).unwrap(), Snapshot::default());
    assert!(read_player_luos(&img, 0).is_err());
    assert!(read_player_luos(&img, 0xffff_fff8).is_err());
    // A player whose list pointer is null or stale.
    let mut img2 = Image::new();
    let p = img2.player(0, 0);
    assert!(read_player_luos(&img2, p).is_err());
    let (p2, _) = player_with(&mut img2, &[1]);
    let list = img2.get32(p2 + PLAYER_LUO_LIST);
    img2.free(list);
    assert!(read_player_luos(&img2, p2).is_err());
}

#[test]
fn a_bad_luo_is_skipped_and_the_rest_read() {
    let mut img = Image::new();
    let (player, luos) = player_with(&mut img, &[1, 2, 3]);
    img.free(luos[1]);
    let snap = read_player_luos(&img, player).unwrap();
    assert_eq!(snap.records.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(snap.skipped.len(), 1);
    assert_eq!(snap.skipped[0].0, luos[1]);
    assert_eq!(Census::of(&snap).skipped, 1);
}

#[test]
fn a_torn_list_is_refused() {
    let mut img = Image::new();
    let (player, _) = player_with(&mut img, &[1, 2, 3]);
    let list = img.get32(player + PLAYER_LUO_LIST);
    let internal = img.get32(list);
    let nodes = img.nodes_of(list);
    // The count says more than the chain holds.
    img.put32(internal + 8, 4);
    assert!(matches!(read_player_luos(&img, player), Err(LuoError::Short { counted: 3, expected: 4, .. })));
    // The count says fewer.
    img.put32(internal + 8, 2);
    assert!(matches!(read_player_luos(&img, player), Err(LuoError::Count { .. })));
    // A cycle: the last node points back to the first.
    img.put32(internal + 8, 3);
    img.put32(nodes[2] + 4, nodes[0]);
    assert!(matches!(read_player_luos(&img, player), Err(LuoError::Count { .. })));
    // A node that does not read.
    img.put32(nodes[2] + 4, 0);
    img.free(nodes[1]);
    assert!(matches!(read_player_luos(&img, player), Err(LuoError::Unreadable { .. })));
    // A count past the cap, and a negative one.
    img.put32(internal + 8, MAX_LUOS + 1);
    assert!(matches!(read_player_luos(&img, player), Err(LuoError::Count { .. })));
    img.put32(internal + 8, 0xffff_ffff);
    assert!(matches!(read_player_luos(&img, player), Err(LuoError::Count { .. })));
}

#[test]
fn find_is_getlastupdateobject() {
    let mut img = Image::new();
    let (player, luos) = player_with(&mut img, &[5, 6, 7, 6]);
    let list = img.get32(player + PLAYER_LUO_LIST);
    let nodes = img.nodes_of(list);
    // The first from the head.
    assert_eq!(find(&img, player, 6).unwrap(), Some((nodes[1], luos[1])));
    assert_eq!(find(&img, player, 5).unwrap(), Some((nodes[0], luos[0])));
    assert_eq!(find(&img, player, 99).unwrap(), None);
    // A LUO that does not read ends the search with an error, even before the match.
    img.free(luos[0]);
    assert!(find(&img, player, 7).is_err());
}

#[test]
fn party_luos_read_from_the_second_list() {
    let mut img = Image::new();
    let a = PartyLuo { id: 0x7f00_0010, portrait_resref: *b"po_pmira\0\0\0\0\0\0\0\0", portrait: 3, hp_9c: 0xfff3, hp_e4: 224, position: [1.0, 2.0, 0.0], force_130: 5, max_force: 9, seen: 1, ..Default::default() };
    let b = PartyLuo { id: 0x7f00_0011, ai_reputation: 2, d10f8: 8, ..Default::default() };
    let (pa, pb) = (img.party_luo(&a), img.party_luo(&b));
    let party = img.linked_list(&[pa, pb]);
    let list = img.linked_list(&[]);
    let player = img.player(list, party);
    let (records, skipped) = read_party_luos(&img, player).unwrap();
    assert!(skipped.is_empty());
    assert_eq!(records.iter().map(|r| r.luo).collect::<Vec<_>>(), [a, b]);
    img.free(pb);
    let (records, skipped) = read_party_luos(&img, player).unwrap();
    assert_eq!((records.len(), skipped.len()), (1, 1));
    // The party list is capped at its own, smaller, number.
    let internal = img.get32(party);
    img.put32(internal + 8, MAX_PARTY + 1);
    assert!(read_party_luos(&img, player).is_err());
}

#[test]
fn the_census_counts_each_kind() {
    let mut img = Image::new();
    let kinds = [5u8, 5, 6, 7, 9, 9, 9, 10, 11, 0x33];
    let luos: Vec<u32> = kinds
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let mut l = rich(k);
            l.anim = if i == 0 { 0x2712 } else { 0x2719 };
            img.luo(i as u32, 1, head(), &l)
        })
        .collect();
    let list = img.linked_list(&luos);
    let party = img.linked_list(&[]);
    let player = img.player(list, party);
    let c = Census::of(&read_player_luos(&img, player).unwrap());
    assert_eq!((c.total, c.creatures, c.items, c.triggers, c.placeables, c.doors, c.areas_of_effect, c.other), (10, 2, 1, 1, 3, 1, 1, 1));
    assert_eq!(c.stationary_creatures, crate::update::animation_stationary(0x2712) as u32 + crate::update::animation_stationary(0x2719) as u32);
}

#[test]
fn dirt_is_not_mistaken_for_data() {
    // A LUO nobody wrote to: 0xdd everywhere reads as an error or numbers, never a panic.
    let mut img = Image::new();
    let at = img.alloc(LUO_SIZE as usize);
    let r = read_luo(&img, at);
    // 0xdddddddd as the effect count is negative (empty); as a text buffer size it is past the cap.
    assert!(matches!(r, Err(LuoError::TooLong { .. })), "{r:?}");
    assert_eq!(img.read(at, 1).unwrap()[0], DIRT);
}

/// Hostile memory: a player whose blocks are random words (many of them pointing back into the
/// image) must never panic, loop or allocate past the caps, whatever the reader is asked.
#[test]
fn random_memory_never_panics_and_always_ends() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..400 {
        let mut img = Image::new();
        let blocks: Vec<u32> = (0..12).map(|_| img.alloc(0x400)).collect();
        for &b in &blocks {
            let mut bytes = vec![0u8; 0x400];
            for w in bytes.chunks_exact_mut(4) {
                let r = next();
                let v = match r % 5 {
                    0 => blocks[(r >> 8) as usize % blocks.len()] + ((r >> 24) as u32 % 0x100) * 4,
                    1 => (r >> 16) as u32 % 0x30,
                    2 => 0xffff_fff0u32.wrapping_add((r >> 20) as u32 % 0x20),
                    3 => 0,
                    _ => (r >> 8) as u32,
                };
                w.copy_from_slice(&v.to_le_bytes());
            }
            img.put(b, &bytes);
        }
        // Seed a consistent-looking list header so walks go deeper than the first read.
        let player = blocks[round % blocks.len()];
        let _ = read_player_luos(&img, player);
        let _ = read_party_luos(&img, player);
        let _ = find(&img, player, 7);
        for &b in &blocks {
            let _ = read_luo(&img, b);
            let _ = read_party_luo(&img, b);
            let _ = read_luo(&img, b + 0x3f0);
            let _ = list_nodes(&img, b, MAX_LUOS, "x");
        }
        let _ = read_luo(&img, 0xffff_fff0);
        let _ = read_luo(&img, 0xffff_0000 - 0x100);
        let _ = read_luo(&img, u32::MAX);
        let _ = read_player_luos(&img, u32::MAX);
        let _ = read_player_luos(&img, 0xffff_fff8);
    }
}
