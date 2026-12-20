//! BNXE frames: a copy tells the others what its client just did to a creature, so they do the same
//! to their client's object of it ( "Echoes of the client"; coop_mirror.rs holds
//! the rules and the game side and re-exports these). E for echo. Either direction: a guest's
//! flourish goes to the host, which relays it; the rest the host sends to the guests that hold the
//! creature.
//!
//! The body is a sub-kind byte, a **server** id (little-endian; the top bit is masked on both ends)
//! then the sub-kind's fields:

use super::codec::{DecodeError, Reader, Writer, body};
use super::BnxKind;

pub const FLOURISH: u8 = 0;
pub const POWERED: u8 = 1;
pub const RENDER: u8 = 2;
pub const CANCEL_COMBAT: u8 = 3;

/// `Flourish` flags: the sender's player was moving (the overlay animation 0x27ad, not the
/// fire-and-forget 0x27ae), and the creature was alive with hit points (both hands' lightsabers are
/// lit; a dead one only plays the animation), and the creature is the sender's own player creature (the one its
/// client controls: the X key's, not a companion's or a relayed guest's; the receiving test judges only that).
pub const FLAG_MOVING: u8 = 1;
pub const FLAG_ARMED: u8 = 2;
pub const FLAG_PLAYER: u8 = 4;
const FLAGS_KNOWN: u8 = FLAG_MOVING | FLAG_ARMED | FLAG_PLAYER;

const SERVER_ID_MASK: u32 = 0x7fff_ffff;

/// What a copy did to a creature's (or an object's) client object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Echo {
    /// The creature flourished its weapons.
    Flourish { creature: u32, flags: u8 },
    /// SetLightsaberPowered's client call, with its three integers as the script gave them.
    Powered { creature: u32, over: i32, powered: i32, sound: i32 },
    /// EnableRendering: the object's models shown (`enable`) or hidden.
    Render { object: u32, enable: bool },
    /// CancelCombat ended the creature's combat: its client object's combat mode goes to 0.
    CancelCombat { creature: u32 },
}

impl Echo {
    /// The sub-kind byte.
    pub fn sub(&self) -> u8 {
        match self {
            Echo::Flourish { .. } => FLOURISH,
            Echo::Powered { .. } => POWERED,
            Echo::Render { .. } => RENDER,
            Echo::CancelCombat { .. } => CANCEL_COMBAT,
        }
    }

    /// The server id the echo is about.
    pub fn id(&self) -> u32 {
        match *self {
            Echo::Flourish { creature, .. } | Echo::Powered { creature, .. } | Echo::CancelCombat { creature } => creature,
            Echo::Render { object, .. } => object,
        }
    }
}

/// The whole frame, tag included. Ids are written as server ids (the top bit cleared).
pub fn encode(echo: &Echo) -> Vec<u8> {
    let mut w = Writer::new(BnxKind::Mirror);
    w.u8(echo.sub()).u32(echo.id() & SERVER_ID_MASK);
    match *echo {
        Echo::Flourish { flags, .. } => {
            w.u8(flags);
        }
        Echo::Powered { over, powered, sound, .. } => {
            w.u32(over as u32).u32(powered as u32).u32(sound as u32);
        }
        Echo::Render { enable, .. } => {
            w.u8(enable as u8);
        }
        Echo::CancelCombat { .. } => {}
    }
    w.finish()
}

/// The echo a whole frame carries, with the id as a server id. Total: a short frame, trailing bytes,
/// an unknown sub-kind, flags or booleans out of range are errors.
pub fn decode(frame: &[u8]) -> Result<Echo, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::Mirror)?);
    let sub = r.u8()?;
    let id = r.u32()? & SERVER_ID_MASK;
    let echo = match sub {
        FLOURISH => {
            let flags = r.u8()?;
            if flags & !FLAGS_KNOWN != 0 {
                return Err(DecodeError::Invalid("flourish flags beyond moving, armed and player"));
            }
            Echo::Flourish { creature: id, flags }
        }
        POWERED => {
            let (over, powered, sound) = (r.u32()? as i32, r.u32()? as i32, r.u32()? as i32);
            Echo::Powered { creature: id, over, powered, sound }
        }
        RENDER => {
            let enable = match r.u8()? {
                0 => false,
                1 => true,
                _ => return Err(DecodeError::Invalid("render flag is neither 0 nor 1")),
            };
            Echo::Render { object: id, enable }
        }
        CANCEL_COMBAT => Echo::CancelCombat { creature: id },
        other => return Err(DecodeError::Kind(other)),
    };
    r.finish()?;
    Ok(echo)
}

/// Whether a guest may send this sub-kind to the host: only a flourish (the player's own X key);
/// the rest are the host's scripts.
pub fn guest_may_send(sub: u8) -> bool {
    sub == FLOURISH
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> [Echo; 7] {
        [
            Echo::Flourish { creature: 0x1234, flags: 0 },
            Echo::Flourish { creature: 0x7fff_fff9, flags: FLAG_MOVING | FLAG_ARMED },
            Echo::Flourish { creature: 0x7fff_fff8, flags: FLAG_MOVING | FLAG_ARMED | FLAG_PLAYER },
            Echo::Powered { creature: 0x55, over: 1, powered: 0, sound: 1 },
            Echo::Render { object: 0x77, enable: false },
            Echo::Render { object: 0x78, enable: true },
            Echo::CancelCombat { creature: 0x79 },
        ]
    }

    #[test]
    fn every_echo_round_trips() {
        for e in all() {
            let f = encode(&e);
            assert_eq!(&f[..4], b"BNXE");
            assert_eq!(f[4], e.sub());
            assert_eq!(decode(&f), Ok(e), "{e:?}");
        }
    }

    #[test]
    fn the_wire_layout_is_the_documented_one() {
        assert_eq!(encode(&Echo::Flourish { creature: 0x0102_0304, flags: 3 }), b"BNXE\x00\x04\x03\x02\x01\x03".to_vec());
        assert_eq!(
            encode(&Echo::Powered { creature: 1, over: -1, powered: 1, sound: 0 }),
            b"BNXE\x01\x01\x00\x00\x00\xff\xff\xff\xff\x01\x00\x00\x00\x00\x00\x00\x00".to_vec()
        );
        assert_eq!(encode(&Echo::Render { object: 9, enable: true }), b"BNXE\x02\x09\x00\x00\x00\x01".to_vec());
        assert_eq!(encode(&Echo::CancelCombat { creature: 0x0a0b }), b"BNXE\x03\x0b\x0a\x00\x00".to_vec());
    }

    #[test]
    fn a_client_id_is_written_and_read_as_a_server_id() {
        let f = encode(&Echo::Flourish { creature: 0x8000_0042, flags: 0 });
        assert_eq!(decode(&f), Ok(Echo::Flourish { creature: 0x42, flags: 0 }));
        // A hand-made frame with the bit set is masked on the way in too.
        let mut g = f.clone();
        g[8] = 0x80;
        assert_eq!(decode(&g), Ok(Echo::Flourish { creature: 0x8000_0042 & SERVER_ID_MASK, flags: 0 }));
    }

    #[test]
    fn a_truncated_frame_is_short_at_every_length() {
        for e in all() {
            let f = encode(&e);
            for n in 4..f.len() {
                assert_eq!(decode(&f[..n]), Err(DecodeError::Short), "{e:?} cut to {n}");
            }
        }
        assert_eq!(decode(b"BNX"), Err(DecodeError::NotOurs));
        assert_eq!(decode(b""), Err(DecodeError::NotOurs));
    }

    #[test]
    fn trailing_bytes_and_other_kinds_are_refused() {
        for e in all() {
            let mut f = encode(&e);
            f.push(0);
            assert_eq!(decode(&f), Err(DecodeError::Trailing), "{e:?}");
        }
        assert_eq!(decode(b"BNXJ\x00\x01\x00\x00\x00\x00"), Err(DecodeError::NotOurs));
    }

    #[test]
    fn unknown_sub_kinds_and_out_of_range_fields_are_refused() {
        assert_eq!(decode(b"BNXE\x04\x01\x00\x00\x00\x00"), Err(DecodeError::Kind(4)));
        // CancelCombat has no fields: one more byte is trailing.
        assert_eq!(decode(b"BNXE\x03\x01\x00\x00\x00\x00"), Err(DecodeError::Trailing));
        assert_eq!(decode(b"BNXE\xff\x01\x00\x00\x00\x00"), Err(DecodeError::Kind(0xff)));
        assert!(matches!(decode(b"BNXE\x00\x01\x00\x00\x00\x08"), Err(DecodeError::Invalid(_))));
        assert_eq!(decode(b"BNXE\x00\x01\x00\x00\x00\x07"), Ok(Echo::Flourish { creature: 1, flags: FLAG_MOVING | FLAG_ARMED | FLAG_PLAYER }));
        assert!(matches!(decode(b"BNXE\x02\x01\x00\x00\x00\x02"), Err(DecodeError::Invalid(_))));
    }

    #[test]
    fn only_the_flourish_goes_from_a_guest() {
        assert!(guest_may_send(FLOURISH));
        assert!(!guest_may_send(POWERED));
        assert!(!guest_may_send(RENDER));
        assert!(!guest_may_send(CANCEL_COMBAT));
    }

    /// No byte string panics the decoder (the wire is not trusted).
    #[test]
    fn decode_is_total() {
        let mut seed = 0x1234_5678u32;
        for len in 0..24 {
            for _ in 0..200 {
                let mut f = b"BNXE".to_vec();
                for _ in 0..len {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    f.push((seed >> 24) as u8);
                }
                let _ = decode(&f);
            }
        }
    }
}
