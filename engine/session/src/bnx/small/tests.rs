use super::*;
use crate::bnx::{Delivery, latest_wins_key};

/// Every proper prefix of a frame whose body is fixed-size is an error, and so is one byte more.
fn only_whole(frame: &[u8], decode: impl Fn(&[u8]) -> bool) {
    assert!(decode(frame), "the frame itself");
    for cut in 0..frame.len() {
        assert!(!decode(&frame[..cut]), "cut at {cut} of {}", frame.len());
    }
    let mut longer = frame.to_vec();
    longer.push(0);
    assert!(!decode(&longer), "one byte more");
}

#[test]
fn ping_is_twelve_bytes_asking_and_sixteen_answering() {
    let ask = encode_ping_request(7, 123_456);
    assert_eq!(&ask[..4], b"BNXL");
    assert_eq!(ask.len(), 12);
    assert_eq!(decode_ping(&ask), Ok(Ping::Request { seq: 7, clock_ms: 123_456 }));
    let echo = encode_ping_echo(7, 123_456, 200);
    assert_eq!(echo.len(), 16);
    assert_eq!(&echo[..12], &ask[..], "the host echoes the request and appends its interval");
    assert_eq!(decode_ping(&echo), Ok(Ping::Echo { seq: 7, clock_ms: 123_456, host_ms: 200 }));
    for cut in 0..ask.len() {
        assert!(decode_ping(&ask[..cut]).is_err(), "request cut at {cut}");
    }
    for cut in 12 + 1..echo.len() {
        assert_eq!(decode_ping(&echo[..cut]), Err(DecodeError::Short), "echo cut at {cut}");
    }
    let mut longer = echo.clone();
    longer.push(0);
    assert_eq!(decode_ping(&longer), Err(DecodeError::Trailing));
    assert_eq!(decode_ping(b"BNXP12345678"), Err(DecodeError::NotOurs));
}

/// `Accepts`: a request with the magic word and the guest's bits (20 bytes). A host from before it decoded the first
/// 16 bytes as an echo and refused the rest (`Trailing`), so its `ping` answered nothing; an echo four bytes longer
/// without the magic is still `Trailing`.
#[test]
fn accepts_is_a_twenty_byte_request_an_older_host_ignores() {
    let frame = encode_ping_accepts(9, 4242, ACCEPTS_REPLICA_MAXIMA);
    assert_eq!(frame.len(), 20);
    assert_eq!(&frame[..12], &encode_ping_request(9, 4242)[..], "it starts as the request does");
    assert_eq!(&frame[12..16], b"ACPT");
    assert_eq!(decode_ping(&frame), Ok(Ping::Accepts { seq: 9, clock_ms: 4242, bits: ACCEPTS_REPLICA_MAXIMA }));
    for cut in 0..frame.len() {
        assert_ne!(decode_ping(&frame[..cut]).ok().map(|p| matches!(p, Ping::Accepts { .. })), Some(true), "cut at {cut}");
    }
    let mut longer = frame.clone();
    longer.push(0);
    assert_eq!(decode_ping(&longer), Err(DecodeError::Trailing));
    // The decoder before it: twelve bytes a request, else an echo of exactly sixteen.
    fn old_decode(frame: &[u8]) -> Result<Ping, DecodeError> {
        let mut r = Reader(body(frame, BnxKind::Ping)?);
        let (seq, clock_ms) = (r.u32()?, r.u32()?);
        if r.0.is_empty() {
            return Ok(Ping::Request { seq, clock_ms });
        }
        let host_ms = r.u32()?;
        r.finish()?;
        Ok(Ping::Echo { seq, clock_ms, host_ms })
    }
    assert_eq!(old_decode(&frame), Err(DecodeError::Trailing));
    let mut not_magic = encode_ping_echo(1, 2, 3);
    not_magic.extend_from_slice(&1u32.to_le_bytes());
    assert_eq!(decode_ping(&not_magic), Err(DecodeError::Trailing));
}

/// The host replaces a player's bits with each `Accepts`, so the set carries every key the guest has on, whichever
/// module sends it; and the host's log names each bit.
#[test]
fn the_accepts_set_carries_every_wanted_bit_and_the_host_names_them() {
    assert_eq!(accepts_set(false, false), 0);
    assert_eq!(accepts_set(true, false), ACCEPTS_REPLICA_MAXIMA);
    assert_eq!(accepts_set(false, true), ACCEPTS_ACTION_QUEUE);
    assert_eq!(accepts_set(true, true), ACCEPTS_REPLICA_MAXIMA | ACCEPTS_ACTION_QUEUE);
    assert_eq!(ACCEPTS_REPLICA_MAXIMA & ACCEPTS_ACTION_QUEUE, 0, "one bit each");
    assert_eq!(accepts_names(0), "[]");
    assert_eq!(accepts_names(3), "[BNXU maxima, BNXX action queue]");
    assert_eq!(accepts_names(ACCEPTS_ACTION_QUEUE | 0x10), "[BNXX action queue, bit 0x10]");
    let frame = encode_ping_accepts(1, 2, accepts_set(true, true));
    assert_eq!(decode_ping(&frame), Ok(Ping::Accepts { seq: 1, clock_ms: 2, bits: 3 }));
}

#[test]
fn the_three_movements_round_trip_bit_for_bit() {
    let m = Movement { id: 0x8000_0455, a: [1.5, -2.25, f32::from_bits(0x7fc0_1234)], b: [0.0, -0.0, f32::INFINITY] };
    for kind in [BnxKind::Move, BnxKind::Subareas, BnxKind::Correct] {
        let frame = encode_movement(kind, &m);
        assert_eq!(frame.len(), MOVEMENT_LEN);
        assert_eq!(&frame[..4], &kind.tag());
        let back = decode_movement(kind, &frame).unwrap();
        assert_eq!(back.id, m.id);
        // Bits, not values: a NaN payload and a signed zero survive.
        let bits = |v: &[f32; 3]| v.map(f32::to_bits);
        assert_eq!((bits(&back.a), bits(&back.b)), (bits(&m.a), bits(&m.b)));
        only_whole(&frame, |f| decode_movement(kind, f).is_ok());
    }
    // A frame is its own kind's only.
    let p = encode_movement(BnxKind::Move, &m);
    assert_eq!(decode_movement(BnxKind::Subareas, &p), Err(DecodeError::NotOurs));
    assert_eq!(decode_movement(BnxKind::Ping, &p), Err(DecodeError::Invalid("not a movement kind")));
}

#[test]
fn a_move_is_keyed_by_its_creature() {
    // The registry's LatestWins key for BNXP (bytes 4..8) is the id decode_movement reads.
    let m = Movement { id: 0x8000_0042, a: [1.0; 3], b: [2.0; 3] };
    let frame = encode_movement(BnxKind::Move, &m);
    assert_eq!(BnxKind::Move.delivery(), Delivery::LatestWins { start: 4, len: 4 });
    assert_eq!(latest_wins_key(&frame).map(|k| k.1), Some(&m.id.to_le_bytes()[..]));
    // BNXS and BNXQ carry the same id and are never superseded.
    assert!(latest_wins_key(&encode_movement(BnxKind::Subareas, &m)).is_none());
    assert!(latest_wins_key(&encode_movement(BnxKind::Correct, &m)).is_none());
}

#[test]
fn sources_round_trip_and_a_cut_gives_the_whole_entries_before_it() {
    let list = vec![
        Source { kind: 2, class: 1, name: b"MODULES:".to_vec() },
        Source { kind: 3, class: 0, name: Vec::new() },
        Source { kind: 4, class: 2, name: b"OVERRIDE:".to_vec() },
    ];
    let frame = encode_sources(&list);
    assert_eq!(decode_sources(&frame), Ok(Sources { sources: list.clone(), truncated: false }));
    assert_eq!(decode_sources(b"BNXK"), Ok(Sources { sources: Vec::new(), truncated: false }));
    for cut in 4..frame.len() {
        let got = decode_sources(&frame[..cut]).unwrap();
        // The entries that came whole, and a flag when something was left over.
        let whole: usize = list.iter().scan(4, |at, s| {
            *at += 3 + s.name.len();
            Some(*at)
        }).filter(|&end| end <= cut).count();
        assert_eq!(got.sources, list[..whole].to_vec(), "cut at {cut}");
        let ends: Vec<usize> = std::iter::once(4).chain(list.iter().scan(4, |at, s| {
            *at += 3 + s.name.len();
            Some(*at)
        })).collect();
        assert_eq!(got.truncated, !ends.contains(&cut), "cut at {cut}");
    }
    assert_eq!(decode_sources(b"BNXI"), Err(DecodeError::NotOurs));
    // A name over 255 bytes is cut on the way out.
    let long = encode_sources(&[Source { kind: 1, class: 1, name: vec![b'x'; 300] }]);
    assert_eq!(long.len(), 4 + 3 + 255);
    assert_eq!(decode_sources(&long).unwrap().sources[0].name.len(), 255);
}

#[test]
fn the_save_stream() {
    assert_eq!(encode_request_game(), b"BNXR".to_vec());
    assert_eq!(decode_request_game(b"BNXR"), Ok(()));
    assert_eq!(decode_request_game(b"BNXR\0"), Err(DecodeError::Trailing));

    let chunk = SaveChunk { name: b"SAVEGAME.sav".to_vec(), offset: 1 << 20, total: 3 << 20, bytes: vec![7; 1000] };
    let frame = encode_save_chunk(&chunk.name, chunk.offset, chunk.total, &chunk.bytes);
    assert_eq!(&frame[..5], b"BNXF\x0c");
    assert_eq!(decode_save_chunk(&frame), Ok(chunk.clone()));
    // A cut inside the header is an error; a cut inside the bytes is a shorter piece (the body runs
    // to the end of the frame).
    let header = 4 + 1 + chunk.name.len() + 8;
    for cut in 0..header {
        assert!(decode_save_chunk(&frame[..cut]).is_err(), "cut at {cut}");
    }
    for cut in header..frame.len() {
        assert_eq!(decode_save_chunk(&frame[..cut]).unwrap().bytes.len(), cut - header);
    }
    // The length cap: an announced total over it is refused before anyone allocates it.
    let big = encode_save_chunk(b"a", 0, MAX_SAVE_FILE + 1, b"x");
    assert_eq!(decode_save_chunk(&big), Err(DecodeError::Invalid("a file bigger than the cap")));
    assert!(decode_save_chunk(&encode_save_chunk(b"a", 0, MAX_SAVE_FILE, b"x")).is_ok());
    let u32_max = encode_save_chunk(b"a", 0, u32::MAX, b"");
    assert!(decode_save_chunk(&u32_max).is_err());
    // A piece past the end of its file; an empty file's empty piece is fine.
    assert!(decode_save_chunk(&encode_save_chunk(b"a", 10, 12, b"abc")).is_err());
    assert!(decode_save_chunk(&encode_save_chunk(b"a", 4_000_000_000, 4_000_000_001, b"abc")).is_err());
    assert!(decode_save_chunk(&encode_save_chunk(b"empty", 0, 0, b"")).is_ok());
    // A name over 255 bytes is cut on the way out.
    let long = encode_save_chunk(&[b'n'; 300], 0, 1, b"x");
    assert_eq!(decode_save_chunk(&long).unwrap().name.len(), MAX_SAVE_NAME);

    let done = encode_save_done(5);
    assert_eq!(done, b"BNXD\x05\0\0\0".to_vec());
    only_whole(&done, |f| decode_save_done(f).is_ok());
    assert_eq!(decode_save_done(&done), Ok(5));
}

#[test]
fn the_module_hold_names_the_module() {
    assert_eq!(encode_module_hold(b"202TEL"), b"BNXM202TEL".to_vec());
    assert_eq!(decode_module_hold(b"BNXM202TEL"), Ok("202TEL".to_string()));
    assert_eq!(decode_module_hold(b"BNXM"), Ok(String::new()));
    assert_eq!(encode_module_hold(&[b'm'; 100]).len(), 4 + MAX_MODULE_NAME);
    // Whatever bytes follow are read as text, as the guest always did.
    assert_eq!(decode_module_hold(b"BNXM\xff"), Ok("\u{fffd}".to_string()));
    assert_eq!(decode_module_hold(b"BNXC"), Err(DecodeError::NotOurs));
}

#[test]
fn orders() {
    let clear = Clear { id: 0x8000_0455, op: 3, arg: 9 };
    let frame = encode_clear(clear);
    assert_eq!(frame.len(), 16);
    assert_eq!(decode_clear(&frame), Ok(clear));
    only_whole(&frame, |f| decode_clear(f).is_ok());
    let assigned = encode_assign_control(0x455);
    assert_eq!(assigned, b"BNXA\x55\x04\0\0".to_vec());
    assert_eq!(decode_assign_control(&assigned), Ok(0x455));
    only_whole(&assigned, |f| decode_assign_control(f).is_ok());
    assert_eq!(decode_assign_control(&frame), Err(DecodeError::NotOurs));
}

#[test]
fn pause() {
    let frame = encode_pause(2, true, 4);
    assert_eq!(frame, b"BNXZ\x02\x01\x04".to_vec());
    assert_eq!(decode_pause(&frame), Ok(Pause { kind: 2, on: true, reason: 4 }));
    only_whole(&frame, |f| decode_pause(f).is_ok());
    assert_eq!(decode_pause(b"BNXZ\x03\x01\x04"), Err(DecodeError::Kind(3)));
    assert_eq!(decode_pause(b"BNXZ\x00\x01\x04"), Err(DecodeError::Kind(0)));
    assert!(matches!(decode_pause(b"BNXZ\x02\x02\x04"), Err(DecodeError::Invalid(_))));
    assert_eq!(decode_pause(b"BNXZ\x02\x01"), Err(DecodeError::Short));
    assert_eq!(decode_pause(b"BNXZ\x02\x01\x04\x00"), Err(DecodeError::Trailing));
    assert_eq!(decode_pause(b"BNXP\x02\x01\x04"), Err(DecodeError::NotOurs));
    // A reason the game does not know reads as none.
    assert_eq!(decode_pause(&encode_pause(1, false, MAX_REASON)).unwrap().reason, NO_REASON);
    assert_eq!(decode_pause(&encode_pause(1, false, MAX_REASON - 1)).unwrap().reason, MAX_REASON - 1);
    assert_eq!(decode_pause(&encode_pause(1, false, NO_REASON)).unwrap().reason, NO_REASON);
}

/// No decoder panics on any short or odd input.
#[test]
fn nothing_panics_on_odd_bytes() {
    let mut x = 0x1234_5678u32;
    for _ in 0..3000 {
        let n = {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x % 48) as usize
        };
        let mut frame: Vec<u8> = (0..n).map(|i| (x >> (i % 24)) as u8).collect();
        for kind in BnxKind::ALL {
            let mut f = kind.tag().to_vec();
            f.extend_from_slice(&frame);
            let _ = decode_ping(&f);
            let _ = decode_sources(&f);
            let _ = decode_save_chunk(&f);
            let _ = decode_save_done(&f);
            let _ = decode_module_hold(&f);
            let _ = decode_clear(&f);
            let _ = decode_assign_control(&f);
            let _ = decode_pause(&f);
            let _ = decode_note(&f);
            for k in [BnxKind::Move, BnxKind::Subareas, BnxKind::Correct] {
                let _ = decode_movement(k, &f);
            }
        }
        frame.clear();
    }
}

/// BNXN: the whole frame or nothing, the game's seven kinds, a signed amount, the client id kept as
/// sent.
#[test]
fn a_note_round_trips_and_is_strict() {
    let n = Note { id: 0x8000_0300, kind: NOTE_DAMAGE, amount: 23 };
    let frame = encode_note(&n);
    assert_eq!(&frame[..4], b"BNXN");
    assert_eq!(frame.len(), NOTE_LEN);
    assert_eq!(decode_note(&frame), Ok(n));
    only_whole(&frame, |f| decode_note(f).is_ok());
    // A heal, a miss, and a negative amount (the game's int) survive.
    for note in [Note { id: 0x8000_0042, kind: NOTE_HEAL, amount: 5 }, Note { id: 0x8000_0042, kind: NOTE_MISS, amount: 0 }, Note { id: 1, kind: 6, amount: -7 }] {
        assert_eq!(decode_note(&encode_note(&note)), Ok(note));
    }
    // A kind the game has no note for is refused, another kind's frame is not ours.
    assert_eq!(decode_note(&encode_note(&Note { id: 1, kind: NOTE_KINDS, amount: 0 })), Err(DecodeError::Kind(NOTE_KINDS)));
    assert_eq!(decode_note(&encode_pause(2, true, NO_REASON)), Err(DecodeError::NotOurs));
    assert!(decode_pause(&frame).is_err());
}
