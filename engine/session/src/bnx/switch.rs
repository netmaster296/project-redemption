//! BNXJ frames: a guest asks the host to switch the character it controls (
//! "Switching characters"; coop_switch.rs holds the rule and the game side and re-exports these).
//! Guest to host only. The body is a kind byte, a **server** id (little-endian; the host masks the
//! top bit), and for the next member the server ids of the guest's client party slots in slot order.

pub const TAG: &[u8; 4] = b"BNXJ";

/// BNXJ kinds: the next living free member, a creature named, and a guest's test report.
pub const KIND_NEXT: u8 = 0;
pub const KIND_CREATURE: u8 = 1;
pub const KIND_REPORT: u8 = 2;/// A guest's test report of where its own screen shows a creature (the switch test's roles check): the old creature
/// it left and the new one it drives. The id is the creature, the two slots its x and y ([`encode_metres`]).
pub const KIND_SEEN_OLD: u8 = 3;
pub const KIND_SEEN_NEW: u8 = 4;

/// The most slots read or carried (party_slots = 4 is the largest).
pub const MAX_SLOTS: usize = 4;

const SERVER_ID_MASK: u32 = 0x7fff_ffff;

/// `BNXJ`, the kind, a server id (little-endian), and for the next member the guest's slots (below).
pub fn request_frame(kind: u8, id: u32) -> Vec<u8> {
    let mut frame = TAG.to_vec();
    frame.push(kind);
    frame.extend_from_slice(&id.to_le_bytes());
    frame
}

/// A request for the next member with the guest's portraits: the kind, id 0, then the server ids
/// of the guest's client party slots in slot order (at most [`MAX_SLOTS`]). The host cycles in
/// that order.
pub fn request_frame_with_slots(kind: u8, id: u32, slots: &[u32]) -> Vec<u8> {
    let mut frame = request_frame(kind, id);
    for slot in slots.iter().take(MAX_SLOTS) {
        frame.extend_from_slice(&slot.to_le_bytes());
    }
    frame
}

/// A coordinate as a slot value (a slot keeps 31 bits): decimetres from an offset, so it survives the id mask.
pub fn encode_metres(m: f32) -> u32 {
    ((m * 10.0).round().clamp(-1.0e8, 1.0e8) as i64 + 0x2000_0000) as u32
}

/// [`encode_metres`] undone (to a tenth of a metre).
pub fn decode_metres(slot: u32) -> f32 {
    ((slot & SERVER_ID_MASK) as i64 - 0x2000_0000) as f32 / 10.0
}

/// A seen-position frame: the kind, the creature, and where the guest's screen shows it.
pub fn seen_frame(kind: u8, id: u32, x: f32, y: f32) -> Vec<u8> {
    request_frame_with_slots(kind, id, &[encode_metres(x), encode_metres(y)])
}

/// The position a seen-position frame carries (None for a frame without two slots).
pub fn parse_seen(frame: &[u8]) -> Option<(f32, f32)> {
    let slots = parse_slots(frame);
    (slots.len() >= 2).then(|| (decode_metres(slots[0]), decode_metres(slots[1])))
}

/// The slots a request carries after its kind and id (none for a short or older frame), as server ids.
pub fn parse_slots(frame: &[u8]) -> Vec<u32> {
    let tail = frame.get(9..).unwrap_or_default();
    tail.as_chunks::<4>().0.iter().take(MAX_SLOTS).map(|c| u32::from_le_bytes(*c) & SERVER_ID_MASK).collect()
}

/// The kind and the id of a BNXJ; None for any other frame or a short one.
pub fn parse_request(frame: &[u8]) -> Option<(u8, u32)> {
    let body = frame.strip_prefix(TAG)?;
    let kind = *body.first()?;
    let id = u32::from_le_bytes(body.get(1..5)?.try_into().ok()?);
    Some((kind, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_with_and_without_slots() {
        let plain = request_frame(KIND_CREATURE, 0x8000_0042);
        assert_eq!(&plain[..5], b"BNXJ\x01");
        assert_eq!(parse_request(&plain), Some((KIND_CREATURE, 0x8000_0042)));
        assert!(parse_slots(&plain).is_empty());
        let with = request_frame_with_slots(KIND_NEXT, 0, &[0x10, 0x8000_0011, 0x12, 0x13, 0x14]);
        assert_eq!(parse_request(&with), Some((KIND_NEXT, 0)));
        assert_eq!(parse_slots(&with), vec![0x10, 0x11, 0x12, 0x13]);
        let seen = seen_frame(KIND_SEEN_NEW, 0x8000_0042, -84.66, 25.47);
        assert_eq!(parse_request(&seen), Some((KIND_SEEN_NEW, 0x8000_0042)));
        let (x, y) = parse_seen(&seen).unwrap();
        assert!((x + 84.7).abs() < 0.01 && (y - 25.5).abs() < 0.01, "{x} {y}");
        assert_eq!(parse_seen(&plain), None);
        assert_eq!(parse_request(b"BNXA\0\0\0\0\0"), None);
        assert_eq!(parse_request(b"BNXJ\0\0"), None);
    }
}
