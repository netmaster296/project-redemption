//! The codecs: round trips, every truncation, garbage, hostile counts. The agreement of the digests is
//! tests/conform_agree.rs.

use super::globals::{self, Counts, Digest, Full};
use super::group::{self, G1_VITALS, G2_COMBAT, G3_PARTY, GROUP_BITS, POSITION, RESERVED};
use super::sync::{self, Frame, Level, Mark, MarkObject, Report, ReportEntry, Want, Wanted, What, Why};
use crate::bnx::{BnxKind, Delivery, FrameClass, classify, latest_wins_key};

/// A small deterministic generator (xorshift64*).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn mark() -> Mark {
    let mut objects = vec![
        MarkObject { id: 0x0000_0001, object_type: 5, party: true, far: false, mask: G2_COMBAT | 0x10 | 0x20, digest: 0xbeef, position: None },
        MarkObject { id: 0x0000_0081, object_type: 5, party: false, far: true, mask: GROUP_BITS | POSITION, digest: 0, position: Some([1.5, -2.0, f32::from_bits(0x7fc0_0001)]) },
        MarkObject { id: 0x0000_4000, object_type: 6, party: false, far: false, mask: G1_VITALS | G3_PARTY, digest: 0xffff, position: None },
        MarkObject { id: 0x7fff_fffe, object_type: 11, party: true, far: true, mask: POSITION, digest: 7, position: Some([0.0; 3]) },
    ];
    objects.sort_by_key(|o| o.id);
    Mark { seq: 0xdead_beef, salt: group::salt(0xdead_beef), area_hash: 0x1234_5678, flags: sync::FLAG_FULL_SWEEP, objects }
}

fn report() -> Report {
    let entry = |id, what, g: u8| ReportEntry { id, what, groups: [g, g + 1, 0, 0, 0, 0, 0, 0xff] };
    Report {
        seq: 9,
        entries: vec![entry(2, What::Differs, 1), entry(0x7fff_0000, What::MissingClient, 2), entry(5, What::Position, 3), entry(6, What::MissingReplica, 4)],
        unseen: 3,
    }
}

fn frames() -> Vec<Frame> {
    vec![
        Frame::Mark(mark()),
        Frame::Mark(Mark { seq: 0, salt: 0, area_hash: 0, flags: 0, objects: Vec::new() }),
        Frame::Report(report()),
        Frame::Report(Report { seq: 0, entries: Vec::new(), unseen: 0 }),
        Frame::Want(Want { what: Wanted::Globals, reason: "the globals differ".into() }),
        Frame::Want(Want { what: Wanted::Reload, reason: String::new() }),
        Frame::Why(Why { level: Level::View, count: 12, reason: "the view was sent again".into() }),
        Frame::Why(Why { level: Level::Reload, count: 0, reason: "\u{e9}\u{4e16}".into() }),
    ]
}

#[test]
fn sync_frames_round_trip() {
    for f in frames() {
        let bytes = sync::encode(&f);
        assert_eq!(&bytes[..4], b"BNXG");
        assert_eq!(classify(&bytes), FrameClass::Bnx(BnxKind::Sync));
        let back = sync::decode(&bytes).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        // A NaN position compares unequal as a float: compare the encodings.
        assert_eq!(sync::encode(&back), bytes, "{f:?}");
        if !matches!(f, Frame::Mark(_)) {
            assert_eq!(back, f);
        }
    }
    let Frame::Mark(m) = sync::decode(&sync::encode_mark(&mark())).unwrap() else { panic!() };
    assert_eq!(m.objects[1].position.unwrap()[0..2], [1.5, -2.0]);
    assert_eq!(m.objects[1].position.unwrap()[2].to_bits(), 0x7fc0_0001);
    assert_eq!(m.objects.len(), 4);
}

#[test]
fn every_truncation_of_a_sync_frame_is_an_error() {
    for f in frames() {
        let bytes = sync::encode(&f);
        for n in 0..bytes.len() {
            assert!(sync::decode(&bytes[..n]).is_err(), "{f:?} cut at {n}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(sync::decode(&longer), Err(crate::bnx::DecodeError::Trailing), "{f:?}");
    }
}

#[test]
fn sync_garbage_never_panics_and_what_decodes_encodes_back() {
    let mut rng = Rng(0x5eed_1234);
    let valid: Vec<Vec<u8>> = frames().iter().map(sync::encode).collect();
    let (mut decoded, mut total) = (0, 0);
    for round in 0..60_000 {
        let mut f = if round % 3 == 0 {
            // Pure noise after a valid tag and a sub-kind.
            let mut v = b"BNXG".to_vec();
            v.push(1 + rng.below(5) as u8);
            (0..rng.below(80)).for_each(|_| v.push(rng.next() as u8));
            v
        } else {
            // A valid frame with a few bytes changed.
            let mut v = valid[rng.below(valid.len() as u64) as usize].clone();
            for _ in 0..1 + rng.below(3) {
                let i = rng.below(v.len() as u64) as usize;
                v[i] = rng.next() as u8;
            }
            v
        };
        if round % 7 == 0 {
            f.truncate(rng.below(f.len() as u64 + 1) as usize);
        }
        total += 1;
        if let Ok(frame) = sync::decode(&f) {
            decoded += 1;
            assert_eq!(sync::encode(&frame), f, "decoded but not canonical: {f:02x?}");
        }
    }
    // The mutations of valid frames mostly stay valid in places (a digest byte, a position float): the test sees both outcomes.
    assert!(decoded > 100 && decoded < total, "{decoded} of {total}");
}

fn mark_frame(count: u16, body: &[u8]) -> Vec<u8> {
    let mut f = b"BNXG".to_vec();
    f.push(sync::KIND_MARK);
    f.extend_from_slice(&1u32.to_le_bytes());
    f.extend_from_slice(&2u16.to_le_bytes());
    f.extend_from_slice(&3u32.to_le_bytes());
    f.push(0);
    f.extend_from_slice(&count.to_le_bytes());
    f.extend_from_slice(body);
    f
}

#[test]
fn hostile_marks_are_refused_before_anything_is_allocated() {
    use crate::bnx::DecodeError::{Invalid, Short};
    // A count past the cap, and a count the bytes cannot hold.
    assert!(matches!(sync::decode(&mark_frame(0xffff, &[])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(sync::MAX_MARK_OBJECTS as u16 + 1, &[])), Err(Invalid(_))));
    assert_eq!(sync::decode(&mark_frame(sync::MAX_MARK_OBJECTS as u16, &[0; 100])), Err(Short));
    assert_eq!(sync::decode(&mark_frame(1000, &[1, 5, 0, 0, 0])), Err(Short));
    // One good object: delta 1, creature, mask 0, digest 0.
    let good = [1u8, 5, 0, 0, 0];
    assert!(sync::decode(&mark_frame(1, &good)).is_ok());
    // Reserved flags and bits, an unknown type, the reserved group bit.
    assert!(matches!(sync::decode(&mark_frame(1, &[1, 5 | 0x10, 0, 0, 0])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(1, &[1, 5 | 0x80, 0, 0, 0])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(1, &[1, 4, 0, 0, 0])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(1, &[1, 5, RESERVED, 0, 0])), Err(Invalid(_))));
    // A position flag with no floats behind it is short.
    assert_eq!(sync::decode(&mark_frame(1, &[1, 5, POSITION, 0, 0, 0, 0, 0, 0])), Err(Short));
    // Ids must ascend: a zero delta after the first, and a delta that leaves 31 bits.
    assert!(matches!(sync::decode(&mark_frame(2, &[1, 5, 0, 0, 0, 0, 5, 0, 0, 0])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(1, &[0xff, 0xff, 0xff, 0xff, 0x0f, 5, 0, 0, 0])), Err(Invalid(_))));
    // Varints: too long, past 32 bits, not shortest.
    assert!(matches!(sync::decode(&mark_frame(1, &[0x80, 0x80, 0x80, 0x80, 0x80, 0x01, 5, 0, 0, 0])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(1, &[0xff, 0xff, 0xff, 0xff, 0x1f, 5, 0, 0, 0])), Err(Invalid(_))));
    assert!(matches!(sync::decode(&mark_frame(1, &[0x81, 0x00, 5, 0, 0, 0])), Err(Invalid(_))));
    // A reserved flag in the Mark.
    let mut f = mark_frame(0, &[]);
    f[4 + 1 + 4 + 2 + 4] = 2;
    assert!(matches!(sync::decode(&f), Err(Invalid(_))));
    // Reports: a count past 32, ids with bit 31, an unknown kind.
    let report_frame = |n: u16, entry: &[u8]| {
        let mut f = b"BNXG\x02".to_vec();
        f.extend_from_slice(&1u32.to_le_bytes());
        f.extend_from_slice(&n.to_le_bytes());
        f.extend_from_slice(entry);
        f.extend_from_slice(&[0, 0]);
        f
    };
    assert!(matches!(sync::decode(&report_frame(33, &[])), Err(Invalid(_))));
    assert_eq!(sync::decode(&report_frame(32, &[0; 12])), Err(Short));
    let entry = |id: u32, what: u8| {
        let mut e = id.to_le_bytes().to_vec();
        e.push(what);
        e.extend_from_slice(&[0; 8]);
        e
    };
    assert!(sync::decode(&report_frame(1, &entry(7, 3))).is_ok());
    assert!(matches!(sync::decode(&report_frame(1, &entry(0x8000_0007, 0))), Err(Invalid(_))));
    assert!(matches!(sync::decode(&report_frame(1, &entry(7, 4))), Err(Invalid(_))));
    // Want and Why: unknown kinds, a text past 200 bytes, a text that is not UTF-8.
    let want = |what: u8, len: u16, text: &[u8]| {
        let mut f = vec![b'B', b'N', b'X', b'G', sync::KIND_WANT, what];
        f.extend_from_slice(&len.to_le_bytes());
        f.extend_from_slice(text);
        f
    };
    assert!(sync::decode(&want(1, 2, b"ok")).is_ok());
    assert!(matches!(sync::decode(&want(0, 0, b"")), Err(Invalid(_))));
    assert!(matches!(sync::decode(&want(6, 0, b"")), Err(Invalid(_))));
    assert!(matches!(sync::decode(&want(1, 201, &[b'a'; 201])), Err(Invalid(_))));
    assert!(sync::decode(&want(1, 200, &[b'a'; 200])).is_ok());
    assert_eq!(sync::decode(&want(1, 0xffff, b"ab")), Err(Invalid("a BNXG text past 200 bytes")));
    assert!(matches!(sync::decode(&want(1, 2, &[0xc3, 0x28])), Err(Invalid(_))));
    assert!(matches!(sync::decode(b"BNXG\x04\x00\x00\x00\x00\x00"), Err(Invalid(_))));
    assert!(matches!(sync::decode(b"BNXG\x09"), Err(crate::bnx::DecodeError::Kind(9))));
    assert_eq!(sync::decode(b"BNXO\x01"), Err(crate::bnx::DecodeError::NotOurs));
    assert_eq!(sync::decode(b"BNXG"), Err(Short));
}

#[test]
fn the_encoders_cut_what_would_not_decode() {
    // Too many objects, a repeated id, an id out of order, a position the mask does not announce, and a long text.
    let obj = |id: u32| MarkObject { id, object_type: 5, party: false, far: false, mask: 0, digest: 0, position: None };
    let m = Mark { seq: 1, salt: 2, area_hash: 3, flags: 0xff, objects: (1..3000).map(obj).collect() };
    let Frame::Mark(back) = sync::decode(&sync::encode_mark(&m)).unwrap() else { panic!() };
    assert_eq!(back.objects.len(), sync::MAX_MARK_OBJECTS);
    assert_eq!(back.flags, sync::FLAG_FULL_SWEEP);
    let m = Mark {
        objects: vec![obj(5), obj(5), obj(4), MarkObject { position: Some([0.0; 3]), ..obj(9) }, MarkObject { mask: POSITION, ..obj(10) }, obj(11)],
        ..m
    };
    let Frame::Mark(back) = sync::decode(&sync::encode_mark(&m)).unwrap() else { panic!() };
    assert_eq!(back.objects.iter().map(|o| o.id).collect::<Vec<_>>(), vec![5, 11]);
    let long = Want { what: Wanted::Reload, reason: "\u{e9}".repeat(150) };
    let Frame::Want(back) = sync::decode(&sync::encode_want(&long)).unwrap() else { panic!() };
    assert_eq!(back.reason.len(), 200);
    let many = Report { seq: 0, entries: (0..50).map(|i| ReportEntry { id: i, what: What::Differs, groups: [0; 8] }).collect(), unseen: 0 };
    let Frame::Report(back) = sync::decode(&sync::encode_report(&many)).unwrap() else { panic!() };
    assert_eq!(back.entries.len(), sync::MAX_REPORT);
}

#[test]
fn a_mark_is_superseded_by_the_next_mark_only() {
    assert_eq!(BnxKind::Sync.delivery(), Delivery::LatestWins { start: 4, len: 1 });
    let a = sync::encode_mark(&mark());
    let b = sync::encode_report(&report());
    assert_eq!(latest_wins_key(&a), Some((BnxKind::Sync, &[1u8][..])));
    assert_eq!(latest_wins_key(&b), Some((BnxKind::Sync, &[2u8][..])));
    let mut batch = vec![a.clone(), b.clone(), sync::encode_mark(&Mark { seq: 2, ..mark() })];
    crate::bnx::coalesce(&mut batch);
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0], b);
    assert_eq!(BnxKind::Globals.delivery(), Delivery::Reliable);
}

#[test]
fn the_mark_stays_within_the_design_sizes() {
    // B.2: about 6 bytes an object and 12 more for a stationary creature's position, 16 for the header (plus the tag
    // and kind, 5): 400 objects, all stationary with ids a few apart, are under 7.5 KB.
    let objects: Vec<MarkObject> =
        (1..=400).map(|i| MarkObject { id: 0x1000 + i * 3, object_type: 5, party: false, far: false, mask: group::group_mask(&Default::default()) | POSITION, digest: 1, position: Some([0.0; 3]) }).collect();
    let n = sync::encode_mark(&Mark { seq: 1, salt: 1, area_hash: 1, flags: 0, objects }).len();
    assert!(n < 7_500, "{n}");
}

// --- BNXO ---------------------------------------------------------------------------------------------

fn full() -> Full {
    let mut f = Full::empty(0x0123_4567_89ab_cdef);
    f.counts = Counts { booleans: 900, numbers: 1000, locations: 2, strings: 2 };
    f.booleans.iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
    f.numbers.iter_mut().enumerate().for_each(|(i, b)| *b = (i * 7) as u8);
    f.locations = vec![[1; 24], [255; 24]];
    f.strings = vec![b"hello".to_vec(), Vec::new()];
    f
}

#[test]
fn globals_round_trip_and_every_truncation_fails() {
    let frames = [globals::Frame::Full(full()), globals::Frame::Full(Full::empty(0)), globals::Frame::Digest(Digest { digest: u64::MAX, counts: Counts { booleans: 1, numbers: 2, locations: 3, strings: 4 } })];
    for f in frames {
        let bytes = globals::encode(&f);
        assert_eq!(&bytes[..4], b"BNXO");
        assert_eq!(classify(&bytes), FrameClass::Bnx(BnxKind::Globals));
        assert_eq!(globals::decode(&bytes).unwrap(), f);
        for n in 0..bytes.len() {
            assert!(globals::decode(&bytes[..n]).is_err(), "cut at {n} of {}", bytes.len());
        }
        let mut longer = bytes;
        longer.push(0);
        assert_eq!(globals::decode(&longer), Err(crate::bnx::DecodeError::Trailing));
    }
    // A Full frame is about 5 KB (B.5: "about 3.6 KB" of values, the fixed arrays included here).
    assert!(globals::encode(&globals::Frame::Full(full())).len() < 4_000);
}

#[test]
fn hostile_globals_are_refused() {
    use crate::bnx::DecodeError::{Invalid, Short};
    let bytes = globals::encode(&globals::Frame::Full(full()));
    // Counts past the capacities (offsets: tag 4, kind 1, catalogue 8, then four u16).
    for (at, cap) in [(13, globals::MAX_BOOLEANS), (15, globals::MAX_NUMBERS), (17, globals::MAX_LOCATIONS), (19, globals::MAX_STRINGS)] {
        let mut f = bytes.clone();
        f[at..at + 2].copy_from_slice(&(cap + 1).to_le_bytes());
        assert!(matches!(globals::decode(&f), Err(Invalid(_))), "count at {at}");
        f[at..at + 2].copy_from_slice(&0xffffu16.to_le_bytes());
        assert!(matches!(globals::decode(&f), Err(Invalid(_))), "count at {at}");
    }
    // A location count the bytes cannot hold.
    let mut f = bytes[..21 + 0x71 + 1000].to_vec();
    f[17..19].copy_from_slice(&100u16.to_le_bytes());
    assert_eq!(globals::decode(&f), Err(Short));
    // A string past its cap, with a NUL, and a string count with no strings behind it.
    let mut f = globals::encode(&globals::Frame::Full(Full { strings: vec![b"ab".to_vec()], counts: Counts { strings: 1, ..Counts::default() }, ..full() }));
    let at = f.len() - 4;
    f[at..at + 2].copy_from_slice(&0xffffu16.to_le_bytes());
    assert_eq!(globals::decode(&f), Err(Invalid("a BNXO string past its cap")));
    let last = f.len() - 1;
    f[at..at + 2].copy_from_slice(&2u16.to_le_bytes());
    f[last] = 0;
    assert!(matches!(globals::decode(&f), Err(Invalid(_))));
    assert!(matches!(globals::decode(b"BNXO\x03"), Err(crate::bnx::DecodeError::Kind(3))));
    assert_eq!(globals::decode(b"BNXO"), Err(Short));
    assert_eq!(globals::decode(b"BNXG\x01"), Err(crate::bnx::DecodeError::NotOurs));
}

#[test]
fn the_globals_encoder_cuts_to_the_table() {
    let mut f = full();
    f.counts = Counts { booleans: 60_000, numbers: 60_000, locations: 0, strings: 0 };
    f.locations = vec![[7; 24]; 300];
    f.strings = vec![b"abc\0def".to_vec(), vec![b'x'; 1000], b"c".to_vec(), b"d".to_vec(), b"e".to_vec(), b"f".to_vec(), b"g".to_vec()];
    f.numbers = vec![9; 5000];
    let globals::Frame::Full(back) = globals::decode(&globals::encode_full(&f)).unwrap() else { panic!() };
    assert_eq!(back.counts, Counts { booleans: 900, numbers: 1000, locations: 100, strings: 5 });
    assert_eq!(back.locations.len(), 100);
    assert_eq!(back.strings.len(), 5);
    assert_eq!(back.strings[0], b"abc");
    assert_eq!(back.strings[1].len(), globals::MAX_STRING);
    assert_eq!(back.numbers.len(), 1000);
}

#[test]
fn globals_garbage_never_panics_and_what_decodes_encodes_back() {
    let mut rng = Rng(0x0b0e_0b0e);
    let valid = [globals::encode(&globals::Frame::Full(full())), globals::encode(&globals::Frame::Digest(Digest { digest: 5, counts: Counts::default() }))];
    let mut decoded = 0;
    for round in 0..40_000 {
        let mut f = if round % 2 == 0 {
            let mut v = b"BNXO".to_vec();
            v.push(1 + rng.below(2) as u8);
            (0..rng.below(1300)).for_each(|_| v.push(if rng.below(4) == 0 { rng.next() as u8 } else { 0 }));
            v
        } else {
            let mut v = valid[rng.below(2) as usize].clone();
            for _ in 0..1 + rng.below(3) {
                let i = rng.below(v.len() as u64) as usize;
                v[i] = rng.next() as u8;
            }
            v
        };
        if round % 5 == 0 {
            f.truncate(rng.below(f.len() as u64 + 1) as usize);
        }
        if let Ok(frame) = globals::decode(&f) {
            decoded += 1;
            assert_eq!(globals::encode(&frame), f);
        }
    }
    assert!(decoded > 100, "{decoded}");
}
