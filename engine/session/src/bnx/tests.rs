use super::*;

/// No wildcard: a new variant is a compile error here until `ALL` and the tests know it.
fn index(k: BnxKind) -> usize {
    match k {
        BnxKind::Sources => 0,
        BnxKind::Move => 1,
        BnxKind::RequestGame => 2,
        BnxKind::SaveChunk => 3,
        BnxKind::SaveDone => 4,
        BnxKind::Subareas => 5,
        BnxKind::ModuleHold => 6,
        BnxKind::ClearActions => 7,
        BnxKind::AssignControl => 8,
        BnxKind::Inventory => 9,
        BnxKind::Talk => 10,
        BnxKind::TalkSkip => 11,
        BnxKind::ReplicaValues => 12,
        BnxKind::Ping => 13,
        BnxKind::Hello => 14,
        BnxKind::Pause => 15,
        BnxKind::Correct => 16,
        BnxKind::Store => 17,
        BnxKind::Switch => 18,
        BnxKind::Note => 19,
        BnxKind::Map => 20,
        BnxKind::Mirror => 21,
        BnxKind::Sync => 22,
        BnxKind::Globals => 23,
        BnxKind::Envelope => 24,
    }
}

#[test]
fn all_holds_every_variant_once() {
    let mut seen = [false; 25];
    for k in BnxKind::ALL {
        assert!(!seen[index(k)], "{k:?} twice");
        seen[index(k)] = true;
    }
    assert!(seen.iter().all(|&s| s));
}

#[test]
fn letters_are_unique_upper_case_and_not_retired() {
    let mut seen = std::collections::HashSet::new();
    for k in BnxKind::ALL {
        assert!(k.letter().is_ascii_uppercase(), "{k:?}");
        assert!(seen.insert(k.letter()), "{k:?} repeats a letter");
        assert!(!BnxKind::RETIRED.contains(&k.letter()));
        assert_eq!(BnxKind::from_letter(k.letter()), Some(k));
        assert_eq!(classify(&k.tag()), FrameClass::Bnx(k));
        assert_eq!(&k.tag()[..3], PREFIX);
    }
    // The documented table of letters.
    let letters: String = BnxKind::ALL.iter().map(|k| k.letter() as char).collect();
    assert_eq!(letters, "KPRFDSMCAITVULHZQWJNYEGOX");
}

#[test]
fn classes_of_the_other_frames() {
    assert_eq!(classify(b"BNCS\x00"), FrameClass::NetLayer);
    assert_eq!(classify(b"BNCRAC"), FrameClass::NetLayer);
    assert_eq!(classify(b"BN"), FrameClass::NetLayer);
    assert_eq!(classify(b"BNX"), FrameClass::NetLayer);
    assert_eq!(classify(b"BNXz"), FrameClass::UnknownBnx(b'z'));
    assert_eq!(classify(b"BNXB"), FrameClass::UnknownBnx(b'B'));
    assert_eq!(classify(b"p\x06\x01"), FrameClass::GameToServer);
    assert_eq!(classify(b"P\x01"), FrameClass::GameToPlayer);
    assert_eq!(classify(b"PRCM\x01"), FrameClass::Coop(b'M'));
    assert_eq!(classify(b"PRCR\x01"), FrameClass::Coop(b'R'));
    assert_eq!(coalesce_key(b"PRCM\x01"), Some(CoalesceKey::Coop(b'M')));
    assert_eq!(coalesce_key(b"PRCR\x01"), Some(CoalesceKey::Coop(b'R')));
    assert_eq!(coalesce_key(b"PRCNhi"), None);
    assert_eq!(classify(b"s\x01"), FrameClass::Admin);
    assert_eq!(classify(b"S\x01"), FrameClass::Admin);
    assert_eq!(classify(b""), FrameClass::Unknown);
    assert_eq!(classify(b"B"), FrameClass::Unknown);
    assert_eq!(classify(b"x"), FrameClass::Unknown);
    assert_eq!(classify(b"bnxp"), FrameClass::Unknown);
}

#[test]
fn delivery_and_direction() {
    for k in BnxKind::ALL {
        match k {
            BnxKind::SaveChunk => assert_eq!(k.delivery(), Delivery::Bulk),
            BnxKind::Move => assert_eq!(k.delivery(), Delivery::LatestWins { start: 4, len: 4 }),
            BnxKind::Map | BnxKind::Sync => assert_eq!(k.delivery(), Delivery::LatestWins { start: 4, len: 1 }),
            BnxKind::Envelope => assert_eq!(k.delivery(), Delivery::LatestWins { start: 4, len: 5 }),
            _ => assert_eq!(k.delivery(), Delivery::Reliable, "{k:?}"),
        }
        assert_eq!(k.allowed(true), k.direction() != Direction::ToGuest);
        assert_eq!(k.allowed(false), k.direction() != Direction::ToHost);
    }
    let count = |d| BnxKind::ALL.iter().filter(|k| k.direction() == d).count();
    assert_eq!((count(Direction::ToHost), count(Direction::ToGuest), count(Direction::Both)), (6, 13, 6));
    assert_eq!(PROTOCOL, 6);
}

#[test]
fn handled_kinds_face_the_right_way() {
    // A host only handles what guests may send, a guest what hosts may send.
    for k in HOST_HANDLES {
        assert!(k.allowed(true), "{k:?}");
    }
    for k in GUEST_HANDLES {
        assert!(k.allowed(false), "{k:?}");
    }
}

#[test]
fn move_key_is_the_creature_id_net_rs_reads() {
    // net.rs movement_frame: tag, client id u32, 6 x f32.
    let mut f = BnxKind::Move.tag().to_vec();
    f.extend_from_slice(&0xffff_fff1u32.to_le_bytes());
    f.extend_from_slice(&[0; 24]);
    assert_eq!(latest_wins_key(&f), Some((BnxKind::Move, &0xffff_fff1u32.to_le_bytes()[..])));
    assert_eq!(latest_wins_key(&f[..7]), None);
    assert_eq!(latest_wins_key(&BnxKind::Subareas.tag()), None);
    assert_eq!(latest_wins_key(b"p\x01\x02\x03\x04\x05\x06\x07\x08"), None);
}

/// The old host chain of net.rs, as it was (starts_with on each tag in turn), and BNXW when it joined.
fn legacy_host(frame: &[u8]) -> HostRoute {
    let k = |t: &[u8; 4], kind| frame.starts_with(t).then_some(HostRoute::Handle(kind));
    if frame.starts_with(b"BNCS") {
        HostRoute::Join
    } else if let Some(r) = k(b"BNXP", BnxKind::Move)
        .or(k(b"BNXS", BnxKind::Subareas))
        .or(k(b"BNXR", BnxKind::RequestGame))
        .or(k(b"BNXC", BnxKind::ClearActions))
        .or(k(b"BNXV", BnxKind::TalkSkip))
        .or(k(b"BNXL", BnxKind::Ping))
        .or(k(b"BNXZ", BnxKind::Pause))
        .or(k(b"BNXW", BnxKind::Store))
        .or(k(b"BNXJ", BnxKind::Switch))
        .or(k(b"BNXE", BnxKind::Mirror))
        .or(k(b"BNXG", BnxKind::Sync))
    {
        r
    } else if frame.starts_with(b"BN") {
        HostRoute::Unexpected
    } else {
        HostRoute::Game
    }
}

/// The old guest chain of net.rs (and BNXY and BNXX when they joined).
fn legacy_guest(frame: &[u8]) -> GuestRoute {
    let k = |t: &[u8; 4], kind| frame.starts_with(t).then_some(GuestRoute::Handle(kind));
    if let Some(r) = k(b"BNXK", BnxKind::Sources)
        .or(k(b"BNXA", BnxKind::AssignControl))
        .or(k(b"BNXI", BnxKind::Inventory))
        .or(k(b"BNXT", BnxKind::Talk))
        .or(k(b"BNXU", BnxKind::ReplicaValues))
        .or(k(b"BNXL", BnxKind::Ping))
        .or(k(b"BNXZ", BnxKind::Pause))
        .or(k(b"BNXQ", BnxKind::Correct))
        .or(k(b"BNXW", BnxKind::Store))
        .or(k(b"BNXN", BnxKind::Note))
        .or(k(b"BNXY", BnxKind::Map))
        .or(k(b"BNXE", BnxKind::Mirror))
        .or(k(b"BNXG", BnxKind::Sync))
        .or(k(b"BNXO", BnxKind::Globals))
        .or(k(b"BNXX", BnxKind::Envelope))
    {
        r
    } else if frame.starts_with(b"BN") {
        GuestRoute::NetLayer
    } else {
        GuestRoute::Game
    }
}

/// Frames that stress the prefix rules: every fourth byte after BNX at several lengths, neighbours.
fn synthetic() -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = [&b""[..], b"B", b"BN", b"BNC", b"BNCS", b"BNCSx", b"BNCRAC", b"BNCRACxyz", b"BNX", b"bnxp"]
        .iter()
        .map(|f| f.to_vec())
        .collect();
    for letter in 0u8..=255 {
        for len in 0..=6 {
            let mut f = b"BNX".to_vec();
            f.push(letter);
            f.extend_from_slice(&[7; 6][..len]);
            out.push(f);
        }
    }
    for first in [b'p', b'P', b's', b'S', b'x', 0, 0xff] {
        out.push(vec![first]);
        out.push(vec![first, 1, 2, 3]);
    }
    out
}

#[test]
fn the_routes_equal_the_old_chains() {
    for f in synthetic() {
        assert_eq!(host_route(&f), legacy_host(&f), "host, {f:02x?}");
        assert_eq!(guest_route(&f), legacy_guest(&f), "guest, {f:02x?}");
    }
}

/// `coop_remote::coalesce`, as it was (copied: the runtime stays until the TCP transport moves).
fn legacy_coalesce(batch: &mut Vec<Vec<u8>>) {
    if batch.len() < 2 {
        return;
    }
    let key = |f: &Vec<u8>| -> Option<[u8; 4]> {
        if !f.starts_with(b"BNXP") {
            return None;
        }
        f.get(4..8).map(|b| [b[0], b[1], b[2], b[3]])
    };
    let mut seen: Vec<[u8; 4]> = Vec::new();
    let mut keep = vec![true; batch.len()];
    for (i, f) in batch.iter().enumerate().rev() {
        if let Some(id) = key(f) {
            if seen.contains(&id) {
                keep[i] = false;
            } else {
                seen.push(id);
            }
        }
    }
    let mut i = 0;
    batch.retain(|_| {
        i += 1;
        keep[i - 1]
    });
}

fn mv(id: u8, n: u8) -> Vec<u8> {
    let mut f = b"BNXP".to_vec();
    f.extend_from_slice(&[id, 0, 0, 0, n]);
    f
}

#[test]
fn coalesce_equals_the_dlls() {
    let batches: Vec<Vec<Vec<u8>>> = vec![
        vec![mv(1, 0), b"BNXS\x01\0\0\0".to_vec(), mv(1, 1), mv(2, 0), mv(1, 2)],
        vec![mv(1, 0), b"BNXP".to_vec(), b"BNXP\x01".to_vec(), mv(1, 1), b"p\x01\x02\x03\x04\x05\x06\x07".to_vec(), mv(3, 1)],
        vec![mv(1, 0)],
        vec![],
        vec![mv(1, 0), mv(1, 1), mv(1, 2), mv(1, 3)],
    ];
    for batch in batches {
        let (mut a, mut b) = (batch.clone(), batch);
        coalesce(&mut a);
        legacy_coalesce(&mut b);
        assert_eq!(a, b);
    }
    // BNXY is the one kind the two differ on: this transport keeps the newest per map key, the legacy writer all.
    let map = |n: u8| {
        let mut f = b"BNXY".to_vec();
        f.extend_from_slice(&[1, n]);
        f
    };
    assert!(latest_wins_key(&map(0)).is_some());
    let (mut a, mut b) = (vec![map(0), map(1)], vec![map(0), map(1)]);
    coalesce(&mut a);
    legacy_coalesce(&mut b);
    assert_eq!(a, vec![map(1)]);
    assert_eq!(b.len(), 2);
    // The newer frame keeps its own queue position, after the BNXS.
    let mut b = vec![mv(1, 0), b"BNXS\x01\0\0\0".to_vec(), mv(1, 1)];
    coalesce(&mut b);
    assert_eq!(b, vec![b"BNXS\x01\0\0\0".to_vec(), mv(1, 1)]);
}

// --- the codecs and the id-form column --------------------------------------------------------------

use crate::bnx::{envelope, hello, inventory, map, mirror, replica, small, store, switch, talk};

/// One well-formed frame of each kind, from its own encoder. No wildcard: a new kind is a compile
/// error here until it has a codec, a sample and an `id_form`.
fn sample(kind: BnxKind) -> Vec<u8> {
    match kind {
        BnxKind::Sources => small::encode_sources(&[small::Source { kind: 2, class: 1, name: b"MODULES:".to_vec() }]),
        BnxKind::Move | BnxKind::Subareas | BnxKind::Correct => {
            small::encode_movement(kind, &small::Movement { id: 0x8000_0042, a: [1.0, 2.0, 3.0], b: [0.0, 0.5, 1.0] })
        }
        BnxKind::RequestGame => small::encode_request_game(),
        BnxKind::SaveChunk => small::encode_save_chunk(b"SAVEGAME.sav", 0, 4, b"abcd"),
        BnxKind::SaveDone => small::encode_save_done(5),
        BnxKind::ModuleHold => small::encode_module_hold(b"202TEL"),
        BnxKind::ClearActions => small::encode_clear(small::Clear { id: 0x8000_0042, op: 3, arg: 1 }),
        BnxKind::AssignControl => small::encode_assign_control(0x42),
        BnxKind::Inventory => inventory::encode_inventory(&inventory::Inventory::default()),
        BnxKind::Talk => talk::Frame::End { owner: 0x42 }.encode(),
        BnxKind::TalkSkip => talk::skip_frame(0x42),
        BnxKind::ReplicaValues => replica::encode(&[replica::Entry::default()]),
        BnxKind::Ping => small::encode_ping_request(1, 2),
        BnxKind::Hello => hello::encode_verdict(true, ""),
        BnxKind::Pause => small::encode_pause(2, true, small::NO_REASON),
        BnxKind::Store => store::encode(&store::Frame::Closed { store: 0x42 }),
        BnxKind::Switch => switch::request_frame_with_slots(switch::KIND_NEXT, 0, &[0x42, 0x43]),
        BnxKind::Note => small::encode_note(&small::Note { id: 0x8000_0042, kind: small::NOTE_DAMAGE, amount: 12 }),
        BnxKind::Map => map::encode(&map::Grid { module: b"201TEL".to_vec(), res_x: 24, res_y: 12, bits: vec![1; 11] }),
        BnxKind::Mirror => mirror::encode(&mirror::Echo::Flourish { creature: 0x42, flags: mirror::FLAG_ARMED }),
        BnxKind::Sync => b"BNXG\0".to_vec(),
        BnxKind::Globals => b"BNXO\0".to_vec(),
        BnxKind::Envelope => envelope::encode_strip(&envelope::Strip { creature: 0x42, has: true, pictures: vec!["i_attack".into()] }),
    }
}

#[test]
fn every_kind_has_a_codec_whose_frames_the_registry_claims() {
    for kind in BnxKind::ALL {
        let frame = sample(kind);
        assert_eq!(classify(&frame), FrameClass::Bnx(kind), "{kind:?}");
        assert_eq!(&frame[..4], &kind.tag());
    }
}

#[test]
fn the_id_form_column() {
    use IdForm::{Client, Mixed, None as NoIds, Server};
    // section 4, read from the code that writes and reads each kind.
    let table = [
        (BnxKind::Sources, NoIds),
        (BnxKind::Move, Client),
        (BnxKind::RequestGame, NoIds),
        (BnxKind::SaveChunk, NoIds),
        (BnxKind::SaveDone, NoIds),
        (BnxKind::Subareas, Client),
        (BnxKind::ModuleHold, NoIds),
        (BnxKind::ClearActions, Client),
        (BnxKind::AssignControl, Server),
        (BnxKind::Inventory, Server),
        (BnxKind::Talk, Mixed),
        (BnxKind::TalkSkip, Server),
        (BnxKind::ReplicaValues, Server),
        (BnxKind::Ping, NoIds),
        (BnxKind::Hello, NoIds),
        (BnxKind::Pause, NoIds),
        (BnxKind::Correct, Server),
        (BnxKind::Store, Server),
        (BnxKind::Switch, Server),
        (BnxKind::Note, Client),
        (BnxKind::Map, NoIds),
        (BnxKind::Mirror, Server),
        (BnxKind::Sync, Server),
        (BnxKind::Globals, NoIds),
        (BnxKind::Envelope, Server),
    ];
    assert_eq!(table.len(), BnxKind::ALL.len());
    for (kind, form) in table {
        assert_eq!(kind.id_form(), form, "{kind:?}");
    }
    // A creature's client id is its server id with bit 31 set, and the movement frames carry it at
    // bytes 4..8, where BNXP's LatestWins key is.
    let m = small::Movement { id: 0x8000_0042, a: [0.0; 3], b: [0.0; 3] };
    assert_eq!(small::encode_movement(BnxKind::Move, &m)[4..8], 0x8000_0042u32.to_le_bytes());
}

/// A kind decodes only its own frames.
#[test]
fn a_codec_refuses_another_kinds_frame() {
    let ping = sample(BnxKind::Ping);
    assert!(small::decode_pause(&ping).is_err());
    assert!(small::decode_clear(&ping).is_err());
    assert!(talk::Frame::decode(&ping).is_err());
    assert!(inventory::decode(&ping).is_err());
    assert!(replica::decode(&ping).is_err());
    assert!(hello::decode(&ping).is_err());
    assert!(mirror::decode(&ping).is_err());
    assert!(envelope::decode(&ping).is_err());
    assert!(small::decode_ping(&sample(BnxKind::Pause)).is_err());
}
