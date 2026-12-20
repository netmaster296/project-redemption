//! The registry's columns are BNXX's, so every sub-kind shares them until a protocol bump changes them:
//! host to guest, [`super::Delivery::LatestWins`] keyed on bytes 4..9 (the sub-kind byte and the u32 after
//! it, which each sub-kind makes the key of its state: a newer frame with the same five bytes supersedes
//! an older one still queued), and **server** ids. A sub-kind that needs another direction or a reliable
//! delivery is a reason to bump the protocol and widen BNXX's columns, not to bend them.
//!
//! | sub | name | fields |
//! | 1 | [`Frame::ActionQueue`] | creature server id u32, flags u8 (bit 0: [`Strip::has`]), count u8 (0 to 4), count x a 16-byte picture name (lower case, NUL padded) |

use super::BnxKind;
use super::codec::{DecodeError, Reader, Writer, body};

/// The sub-kind byte of the action queue strip.
pub const ACTION_QUEUE: u8 = 1;
/// The queue labels a HUD has (LBL_QUEUE0..3).
pub const MAX_PICTURES: usize = 4;
/// A picture is a CResRef: 16 bytes, NUL padded.
pub const RESREF: usize = 16;
/// `flags` bit 0: [`Strip::has`]. The other bits are reserved and must be 0.
pub const FLAG_HAS: u8 = 1;
const SERVER_ID_MASK: u32 = 0x7fff_ffff;

/// What a guest's queue labels show for one creature.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Strip {
    /// The creature's **server** id (the host's; the guest's replica and its HUD know it by the same).
    pub creature: u32,
    /// The round is on with a taken action: every picture full bright. Without it
    /// dims the first to a quarter.
    pub has: bool,
    /// The labels' pictures in order, at most [`MAX_PICTURES`]: each a resource name of 1 to 16 bytes from
    /// [`picture_byte`]'s set (lower case, no NUL inside). The labels after the last are hidden.
    pub pictures: Vec<String>,
}

/// Every frame of the envelope, by sub-kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    ActionQueue(Strip),
}

/// Whether a byte may be in a picture's name: printable ASCII other than a space and upper case (CResRef
/// names are compared without case; the wire keeps them lower case, as CResRef::operator= is given them).
pub fn picture_byte(b: u8) -> bool {
    (0x21..=0x7e).contains(&b) && !b.is_ascii_uppercase()
}

/// The 16-byte CResRef a name is carried as: lower case, NUL padded. None for a name the frame cannot carry
/// (empty, longer than 16 bytes, or a byte outside [`picture_byte`] after lowering).
pub fn picture(name: &str) -> Option<[u8; RESREF]> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > RESREF {
        return None;
    }
    let mut out = [0u8; RESREF];
    for (slot, &b) in out.iter_mut().zip(bytes) {
        let b = b.to_ascii_lowercase();
        if !picture_byte(b) {
            return None;
        }
        *slot = b;
    }
    Some(out)
}

/// The name in a 16-byte CResRef: the bytes before the first NUL. None when they are not a name [`picture`]
/// would write (empty, a byte outside the set, or anything but NULs after the first NUL).
pub fn picture_name(raw: &[u8; RESREF]) -> Option<String> {
    let len = raw.iter().position(|&b| b == 0).unwrap_or(RESREF);
    if len == 0 || raw[len..].iter().any(|&b| b != 0) || !raw[..len].iter().all(|&b| picture_byte(b)) {
        return None;
    }
    Some(raw[..len].iter().map(|&b| b as char).collect())
}

/// The whole frame. The id is written as a server id (the top bit cleared); pictures past the fourth and
/// names the frame cannot carry are left out, so a frame this writes always decodes.
pub fn encode(frame: &Frame) -> Vec<u8> {
    match frame {
        Frame::ActionQueue(strip) => {
            let pictures: Vec<[u8; RESREF]> = strip.pictures.iter().filter_map(|p| picture(p)).take(MAX_PICTURES).collect();
            let mut w = Writer::new(BnxKind::Envelope);
            w.u8(ACTION_QUEUE).u32(strip.creature & SERVER_ID_MASK).u8(if strip.has { FLAG_HAS } else { 0 }).u8(pictures.len() as u8);
            for p in &pictures {
                w.bytes(p);
            }
            w.finish()
        }
    }
}

/// The strip's frame (`encode(&Frame::ActionQueue(..))`).
pub fn encode_strip(strip: &Strip) -> Vec<u8> {
    encode(&Frame::ActionQueue(strip.clone()))
}

/// Total: a frame that is not whole, of an unknown sub-kind, with a client id, a reserved flag bit, more than
/// four pictures or a picture [`picture_name`] refuses is an error; so is any byte after the body.
pub fn decode(frame: &[u8]) -> Result<Frame, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::Envelope)?);
    match r.u8()? {
        ACTION_QUEUE => {
            let creature = r.u32()?;
            if creature & !SERVER_ID_MASK != 0 {
                return Err(DecodeError::Invalid("a BNXX strip with a client id"));
            }
            let flags = r.u8()?;
            if flags & !FLAG_HAS != 0 {
                return Err(DecodeError::Invalid("a BNXX strip with a reserved flag set"));
            }
            let count = r.u8()? as usize;
            if count > MAX_PICTURES {
                return Err(DecodeError::Invalid("a BNXX strip with more than four pictures"));
            }
            let mut pictures = Vec::with_capacity(count);
            for _ in 0..count {
                let mut raw = [0u8; RESREF];
                raw.copy_from_slice(r.take(RESREF)?);
                pictures.push(picture_name(&raw).ok_or(DecodeError::Invalid("a BNXX strip picture that is not a resource name"))?);
            }
            r.finish()?;
            Ok(Frame::ActionQueue(Strip { creature, has: flags & FLAG_HAS != 0, pictures }))
        }
        other => Err(DecodeError::Kind(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bnx::{FrameClass, GuestRoute, HostRoute, classify, guest_route, host_route, latest_wins_key};

    fn sample() -> Strip {
        Strip { creature: 0x2e6, has: false, pictures: vec!["i_attack".into(), "ip_forcepush".into(), "iw_lghtsbr_003".into()] }
    }

    #[test]
    fn round_trips_with_the_bytes_the_doc_gives() {
        let frame = encode_strip(&sample());
        assert_eq!(&frame[..4], b"BNXX");
        assert_eq!(frame[4], ACTION_QUEUE);
        assert_eq!(frame[5..9], 0x2e6u32.to_le_bytes());
        assert_eq!((frame[9], frame[10]), (0, 3));
        assert_eq!(&frame[11..27], b"i_attack\0\0\0\0\0\0\0\0");
        assert_eq!(frame.len(), 4 + 1 + 4 + 1 + 1 + 3 * RESREF);
        assert_eq!(decode(&frame), Ok(Frame::ActionQueue(sample())));
        // An empty strip (nothing queued) and a full one with the round's taken action.
        for strip in [
            Strip { creature: 7, has: false, pictures: vec![] },
            Strip { creature: 0x7fff_fffe, has: true, pictures: vec!["a".into(), "abcdefghijklmnop".into(), "i_stancedef".into(), "i_swtchwpn".into()] },
        ] {
            assert_eq!(decode(&encode_strip(&strip)), Ok(Frame::ActionQueue(strip.clone())));
        }
        assert_eq!(encode_strip(&Strip { has: true, ..sample() })[9], FLAG_HAS);
        assert_eq!(classify(&frame), FrameClass::Bnx(BnxKind::Envelope));
    }

    #[test]
    fn every_cut_and_every_trailing_byte_is_refused() {
        for strip in [sample(), Strip { creature: 1, has: true, pictures: vec![] }] {
            let frame = encode_strip(&strip);
            for cut in 0..frame.len() {
                assert!(decode(&frame[..cut]).is_err(), "cut at {cut}");
            }
            let mut longer = frame.clone();
            longer.push(0);
            assert_eq!(decode(&longer), Err(DecodeError::Trailing));
        }
        assert_eq!(decode(b"BNXY\x01\x00\x00\x00\x00\x00\x00"), Err(DecodeError::NotOurs));
    }

    #[test]
    fn the_wire_cannot_make_it_allocate_or_lie() {
        let frame = encode_strip(&sample());
        // An unknown sub-kind is named, not guessed at.
        let mut other = frame.clone();
        other[4] = 2;
        assert_eq!(decode(&other), Err(DecodeError::Kind(2)));
        // A client id, a reserved flag bit, more than four pictures (with the bytes missing: refused before
        // anything is read).
        let mut client = frame.clone();
        client[8] |= 0x80;
        assert!(decode(&client).is_err());
        let mut flags = frame.clone();
        flags[9] = 2;
        assert!(decode(&flags).is_err());
        let mut many = frame[..11].to_vec();
        many[10] = 5;
        many.extend(std::iter::repeat_n(b'a', 5 * RESREF));
        assert!(decode(&many).is_err());
        many[10] = 255;
        assert!(decode(&many).is_err());
        // A picture that is empty, has upper case, a space, a control byte, or bytes after its NUL.
        for bad in [&b"\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"[..], b"I_attack\0\0\0\0\0\0\0\0", b"i attack\0\0\0\0\0\0\0\0", b"i_att\x01ck\0\0\0\0\0\0\0\0", b"i_attack\0x\0\0\0\0\0\0"] {
            let mut f = frame[..10].to_vec();
            f.push(1);
            f.extend_from_slice(bad);
            assert!(decode(&f).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn encode_masks_the_id_and_leaves_out_what_the_frame_cannot_carry() {
        let strip = Strip {
            creature: 0x8000_02e6,
            has: true,
            pictures: vec!["I_Attack".into(), "".into(), "a name far too long".into(), "x y".into(), "b".into(), "c".into(), "d".into(), "e".into()],
        };
        let Ok(Frame::ActionQueue(back)) = decode(&encode_strip(&strip)) else { panic!("decodes") };
        assert_eq!(back, Strip { creature: 0x2e6, has: true, pictures: vec!["i_attack".into(), "b".into(), "c".into(), "d".into()] });
        assert_eq!(picture("ip_forcepush"), Some(*b"ip_forcepush\0\0\0\0"));
        assert_eq!(picture_name(b"ip_forcepush\0\0\0\0").as_deref(), Some("ip_forcepush"));
        assert_eq!(picture(""), None);
    }

    /// The registry's columns for BNXX: one frame per creature waits in a queue (the newest), host to guest.
    #[test]
    fn a_newer_strip_of_the_same_creature_supersedes_the_older() {
        let a = encode_strip(&sample());
        let b = encode_strip(&Strip { has: true, ..sample() });
        let other = encode_strip(&Strip { creature: 0x2ef, ..sample() });
        assert_eq!(latest_wins_key(&a), Some((BnxKind::Envelope, &[ACTION_QUEUE, 0xe6, 0x02, 0, 0][..])));
        let mut batch = vec![a.clone(), other.clone(), b.clone()];
        crate::bnx::coalesce(&mut batch);
        assert_eq!(batch, vec![other, b]);
        assert_eq!(guest_route(&a), GuestRoute::Handle(BnxKind::Envelope));
        // A host never takes one from a guest: logged and dropped as an unexpected handshake.
        assert_eq!(host_route(&a), HostRoute::Unexpected);
    }

    /// An older guest (protocol 5, before BNXX) routes the frame to CNetLayer::NonWindowMessages as any `BN` frame
    /// it does not know, and the engine swallows it there: nothing
    /// changes on that guest. The host sends a strip only to a guest that asked for it (BNXL `Accepts`), which an
    /// older guest never does.
    #[test]
    fn an_older_guest_swallows_it() {
        let frame = encode_strip(&sample());
        let first4 = [frame[0], frame[1], frame[2], frame[3]];
        for (server_mode, connecting) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(crate::predict::route(first4, frame.len() as u32, server_mode, connecting), crate::predict::Route::Swallowed);
        }
        // The older registry had no X: its classify gave UnknownBnx, and its guest route the net layer.
        assert!(matches!(classify(b"BNXz"), FrameClass::UnknownBnx(_)));
        assert_eq!(guest_route(b"BNXz"), GuestRoute::NetLayer);
    }
}
