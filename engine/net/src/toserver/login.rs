//! The client sends its character for the module to load, or asks for a slot. Every minor
//! hands what it read to the server:
//!
//! - 2, 0xe, 0x11: a 16-byte resref (`ReadCResRef(16)`), then, when nothing overflowed and
//! nothing is left, answers 1.
//! - 0xf (the only one the KOTOR II client sends: 473 times in the recorded sessions, a bare
//! header): nothing to read; with nothing left and no overflow, the player's character slot
//! decides: -1 asks the message layer for the reply (which sends
//! 2/0x10), any other slot starts the load with an empty resref; answers 1.
//! - 1, 0x13: a DWORD length, that many raw bytes (a pointer into the frame or
//! null past it), then; answers 1.
//! - 0xb: a BOOL, answers 1.
//!
//! Everything else answers 0, as do overflow and bytes left (the 0xf minor tests bytes left
//! first, the others overflow first; both end the same). The handler's first act is
//! `CServerExoApp::GetModule`, whose result nothing reads.

use super::input::bad;
use super::{Ask, Call, MessageReader, Res, Server};

/// The empty resref `CResRef` makes ("": all zero).
const EMPTY: [u8; 16] = [0; 16];

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    match minor {
        0x02 | 0x0e | 0x11 => {
            let resref = m.resref(0x10);
            if bad(m) {
                return Ok(0);
            }
            s.act(Call::LoadCharacterStart { minor, player, resref, blob: None })?;
            Ok(1)
        }
        0x0f => {
            if m.left() || m.overflowed() {
                return Ok(0);
            }
            if s.ask(Ask::PlayerDword(player, PLAYER_SLOT))? == u32::MAX {
                s.act(Call::LoginReply { player })?;
            } else {
                s.act(Call::LoadCharacterStart { minor, player, resref: EMPTY, blob: None })?;
            }
            Ok(1)
        }
        0x01 | 0x13 => {
            let len = m.dword();
            let at = m.blob(len);
            if bad(m) {
                return Ok(0);
            }
            // After the checks the chunk lies inside the frame: the game's pointer is the frame
            // plus the position the chunk started at.
            let blob = at.map(|at| (at, len));
            s.act(Call::LoadCharacterStart { minor, player, resref: EMPTY, blob })?;
            Ok(1)
        }
        0x0b => {
            let flag = m.boolean();
            if bad(m) {
                return Ok(0);
            }
            s.act(Call::LoginFlag { player, flag })?;
            Ok(1)
        }
        _ => Ok(0),
    }
}

/// The CSWSPlayer's character slot (-1: none).
pub const PLAYER_SLOT: u32 = 0x80;

#[cfg(test)]
mod tests {
    use super::super::fake::Fake;
    use super::super::{Decline, handle as dispatch};
    use super::*;

    fn run(w: &mut Fake, body: &[u8], minor: u8) -> Res<u32> {
        let mut frame = vec![b'p', 2, minor];
        frame.extend_from_slice(body);
        dispatch(w, 1, &frame).map(|h| h.ret.unwrap())
    }

    /// The recorded client sends 2/0xf; with no slot (-1) the reply goes out through
    #[test]
    fn the_slot_request_without_a_slot_is_answered_by_the_message_layer() {
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_SLOT), u32::MAX);
        assert_eq!(run(&mut w, &[], 0xf), Ok(1));
        assert_eq!(w.calls, vec![Call::LoginReply { player: 1 }]);
    }

    #[test]
    fn the_slot_request_with_a_slot_starts_the_load_with_an_empty_resref() {
        let mut w = Fake::permissive().with(Ask::PlayerDword(1, PLAYER_SLOT), 3);
        assert_eq!(run(&mut w, &[], 0xf), Ok(1));
        assert_eq!(w.calls, vec![Call::LoadCharacterStart { minor: 0xf, player: 1, resref: [0; 16], blob: None }]);
        // Bytes left end it before anything is asked.
        let mut w = Fake::permissive();
        assert_eq!(run(&mut w, &[0], 0xf), Ok(0));
        assert!(w.calls.is_empty());
    }

    #[test]
    fn a_resref_minor_reads_sixteen_bytes() {
        let mut body = b"p_hk47".to_vec();
        body.resize(16, 0);
        for minor in [2u8, 0xe, 0x11] {
            let mut w = Fake::permissive();
            assert_eq!(run(&mut w, &body, minor), Ok(1));
            let Call::LoadCharacterStart { resref, minor: m, blob, .. } = &w.calls[0] else { panic!() };
            assert_eq!((&resref[..6], *m, *blob), (&b"p_hk47"[..], minor, None));
        }
        // 15 bytes: the resref read overflows, nothing happens.
        let mut w = Fake::permissive();
        assert_eq!(run(&mut w, &body[..15], 2), Ok(0));
        assert!(w.calls.is_empty());
        // 17 bytes: a byte is left.
        let mut long = body.clone();
        long.push(1);
        assert_eq!(run(&mut Fake::permissive(), &long, 2), Ok(0));
    }

    #[test]
    fn the_upload_minors_hand_over_the_chunk() {
        let mut body = 3u32.to_le_bytes().to_vec();
        body.extend_from_slice(b"abc");
        for minor in [1u8, 0x13] {
            let mut w = Fake::permissive();
            assert_eq!(run(&mut w, &body, minor), Ok(1));
            assert_eq!(w.calls, vec![Call::LoadCharacterStart { minor, player: 1, resref: [0; 16], blob: Some((4, 3)) }]);
        }
        // A length past the end: the pointer is null and the overflow ends the handler.
        let mut w = Fake::permissive();
        assert_eq!(run(&mut w, &[9, 0, 0, 0, 1], 1), Ok(0));
        assert!(w.calls.is_empty());
        // A length that wraps the position goes outside the frame: Rust refuses.
        let mut w = Fake::permissive();
        let wrapped = [0xfc, 0xff, 0xff, 0xff, 1, 2, 3, 4, 5, 6];
        assert!(matches!(run(&mut w, &wrapped, 1), Err(Decline::Refused(_))));
    }

    #[test]
    fn the_flag_minor_reads_a_bool() {
        let mut w = Fake::permissive();
        assert_eq!(run(&mut w, &[1, 0, 0, 0], 0xb), Ok(1));
        assert_eq!(w.calls, vec![Call::LoginFlag { player: 1, flag: 1 }]);
        assert_eq!(run(&mut Fake::permissive(), &[1, 0, 0], 0xb), Ok(0));
        assert_eq!(run(&mut Fake::permissive(), &[], 9), Ok(0));
    }
}
