//! BNXU (host to guest): the host's values for the creatures around a guest, for its replica.
//! "BNXU", a u16 count, then that many 36-byte entries. Moved from legacy-hook's coop_replica.rs
//! which re-exports it as `wire`.
//!
//! **Ids**: `Entry::id` is a **server** object id: the replica is keyed by the host's object ids.

use super::codec::DecodeError;

pub const TAG: &[u8; 4] = b"BNXU";
pub const ENTRY_SIZE: usize = 36;
/// An entry of the second layout: the first's 36 bytes, the maximum hit points, the maximum Force points.
pub const ENTRY_SIZE_WITH_MAXIMA: usize = 40;
/// The count's top bit: the entries carry the host's maxima.
pub const WITH_MAXIMA: u16 = 0x8000;
/// A maximum the host could not read (the entry's `maxima` is then `None` for that value).
pub const NO_MAXIMUM: i16 = i16::MIN;
/// The most entries in one frame.
pub const MAX_ENTRIES: usize = 255;

/// The host's maxima as the HUD and the rules read them (not a field of the object: computed by the game's
/// CSWSCreature::GetMaxHitPoints(1) and GetMaxForcePoints from the base, the levels, the
/// feats and the ability modifiers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Maxima {
    pub hp: Option<i16>,
    pub fp: Option<i16>,
}

/// One creature as the host's server holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Entry {
    /// The server object id.
    pub id: u32,
    pub hp: i32,
    pub base_max_hp: u16,
    pub bonus_hp: i32,
    pub fp: i16,
    pub base_max_fp: i16,
    pub bonus_fp: i16,
    pub faction: i32,
    pub appearance: u16,
    pub in_combat: u32,
    pub state_flags: u16,
    pub party_member: u32,
    /// The second layout's maxima; `None` in a frame of the first layout (and never written by `encode`).
    pub maxima: Option<Maxima>,
}

/// A whole BNXU: its entries and which layout it came in.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Frame {
    pub entries: Vec<Entry>,
    /// The second layout (each entry's `maxima` is `Some`).
    pub with_maxima: bool,
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        if self.with_maxima { encode_with_maxima(&self.entries) } else { encode(&self.entries) }
    }
}

fn put_entry(out: &mut Vec<u8>, e: &Entry) {
    out.extend_from_slice(&e.id.to_le_bytes());
    out.extend_from_slice(&e.hp.to_le_bytes());
    out.extend_from_slice(&e.base_max_hp.to_le_bytes());
    out.extend_from_slice(&e.bonus_hp.to_le_bytes());
    out.extend_from_slice(&e.fp.to_le_bytes());
    out.extend_from_slice(&e.base_max_fp.to_le_bytes());
    out.extend_from_slice(&e.bonus_fp.to_le_bytes());
    out.extend_from_slice(&e.faction.to_le_bytes());
    out.extend_from_slice(&e.appearance.to_le_bytes());
    out.extend_from_slice(&e.in_combat.to_le_bytes());
    out.extend_from_slice(&e.state_flags.to_le_bytes());
    out.extend_from_slice(&e.party_member.to_le_bytes());
}

/// The first layout (every guest decodes it); an entry's `maxima` is left out.
pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let entries = &entries[..entries.len().min(MAX_ENTRIES)];
    let mut out = Vec::with_capacity(6 + entries.len() * ENTRY_SIZE);
    out.extend_from_slice(TAG);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for e in entries {
        put_entry(&mut out, e);
    }
    out
}

/// The second layout: each entry followed by its maxima (`NO_MAXIMUM` for a missing one). Only for a guest that
/// said it takes it.
pub fn encode_with_maxima(entries: &[Entry]) -> Vec<u8> {
    let entries = &entries[..entries.len().min(MAX_ENTRIES)];
    let mut out = Vec::with_capacity(6 + entries.len() * ENTRY_SIZE_WITH_MAXIMA);
    out.extend_from_slice(TAG);
    out.extend_from_slice(&(entries.len() as u16 | WITH_MAXIMA).to_le_bytes());
    for e in entries {
        put_entry(&mut out, e);
        let m = e.maxima.unwrap_or_default();
        out.extend_from_slice(&m.hp.unwrap_or(NO_MAXIMUM).to_le_bytes());
        out.extend_from_slice(&m.fp.unwrap_or(NO_MAXIMUM).to_le_bytes());
    }
    out
}

/// The entries of a whole BNXU of either layout; an error for a frame that isn't one.
pub fn decode(frame: &[u8]) -> Result<Vec<Entry>, DecodeError> {
    decode_frame(frame).map(|f| f.entries)
}

/// A whole BNXU of either layout, saying which.
pub fn decode_frame(frame: &[u8]) -> Result<Frame, DecodeError> {
    if !frame.starts_with(TAG) {
        return Err(DecodeError::NotOurs);
    }
    decode_option(frame).ok_or(DecodeError::Invalid("a malformed BNXU"))
}

fn decode_option(frame: &[u8]) -> Option<Frame> {
    let rest = frame.strip_prefix(TAG)?;
    let word = u16::from_le_bytes([*rest.first()?, *rest.get(1)?]);
    let with_maxima = word & WITH_MAXIMA != 0;
    let count = (word & !WITH_MAXIMA) as usize;
    let size = if with_maxima { ENTRY_SIZE_WITH_MAXIMA } else { ENTRY_SIZE };
    let body = rest.get(2..)?;
    if count > MAX_ENTRIES || body.len() != count * size {
        return None;
    }
    let entries = body
        .chunks_exact(size)
        .map(|b| {
            let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
            let maximum = |i: usize| Some(u16_at(i) as i16).filter(|&v| v != NO_MAXIMUM);
            Entry {
                id: u32_at(0),
                hp: u32_at(4) as i32,
                base_max_hp: u16_at(8),
                bonus_hp: u32_at(10) as i32,
                fp: u16_at(14) as i16,
                base_max_fp: u16_at(16) as i16,
                bonus_fp: u16_at(18) as i16,
                faction: u32_at(20) as i32,
                appearance: u16_at(24),
                in_combat: u32_at(26),
                state_flags: u16_at(30),
                party_member: u32_at(32),
                maxima: with_maxima.then(|| Maxima { hp: maximum(36), fp: maximum(38) }),
            }
        })
        .collect();
    Some(Frame { entries, with_maxima })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Entry> {
        vec![
            Entry { id: 0x455, hp: -3, base_max_hp: 306, bonus_hp: 7, fp: 12, base_max_fp: 40, bonus_fp: -1, faction: 1, appearance: 0x1c6, in_combat: 1, state_flags: 0x40, party_member: 0, maxima: None },
            Entry { id: 0x7fff_fffe, hp: i32::MAX, base_max_hp: u16::MAX, bonus_hp: i32::MIN, fp: i16::MIN, base_max_fp: i16::MAX, bonus_fp: 0, faction: -1, appearance: 0, in_combat: u32::MAX, state_flags: 0xffff, party_member: 1, maxima: None },
        ]
    }

    #[test]
    fn round_trips_and_refuses_broken_frames() {
        let entries = sample();
        let frame = encode(&entries);
        assert_eq!(frame.len(), 6 + 2 * ENTRY_SIZE);
        assert_eq!(decode(&frame), Ok(entries.clone()));
        // Every cut, a trailing byte, another tag.
        for cut in 0..frame.len() {
            assert!(decode(&frame[..cut]).is_err(), "cut at {cut}");
        }
        let mut longer = frame.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
        assert_eq!(decode(b"BNXI\x00\x00"), Err(DecodeError::NotOurs));
        assert_eq!(decode(b"BNXU\x00\x00"), Ok(Vec::new()));
        // A count over the cap is refused, and encoding cuts at it.
        let mut huge = b"BNXU".to_vec();
        huge.extend_from_slice(&((MAX_ENTRIES as u16) + 1).to_le_bytes());
        huge.resize(6 + (MAX_ENTRIES + 1) * ENTRY_SIZE, 0);
        assert!(decode(&huge).is_err());
        let many = vec![Entry::default(); 300];
        assert_eq!(decode(&encode(&many)).map(|e| e.len()), Ok(MAX_ENTRIES));
    }

    /// The second layout: the host's maxima after each entry, the count's top bit set; a missing maximum travels as
    /// `NO_MAXIMUM`; the first 36 bytes of each entry are the first layout's.
    #[test]
    fn the_maxima_layout_round_trips_and_keeps_the_first_layouts_bytes() {
        let mut entries = sample();
        entries[0].maxima = Some(Maxima { hp: Some(340), fp: Some(-2) });
        entries[1].maxima = Some(Maxima { hp: None, fp: Some(i16::MAX) });
        let frame = encode_with_maxima(&entries);
        assert_eq!(frame.len(), 6 + 2 * ENTRY_SIZE_WITH_MAXIMA);
        assert_eq!(u16::from_le_bytes([frame[4], frame[5]]), 2 | WITH_MAXIMA);
        let decoded = decode_frame(&frame).unwrap();
        assert!(decoded.with_maxima);
        assert_eq!(decoded.entries, entries);
        assert_eq!(decoded.encode(), frame);
        // Entry by entry, the first 36 bytes are the first layout's.
        let plain = encode(&entries);
        for i in 0..2 {
            assert_eq!(frame[6 + i * ENTRY_SIZE_WITH_MAXIMA..][..ENTRY_SIZE], plain[6 + i * ENTRY_SIZE..][..ENTRY_SIZE], "entry {i}");
        }
        assert_eq!(&frame[6 + ENTRY_SIZE_WITH_MAXIMA + 36..][..2], &NO_MAXIMUM.to_le_bytes());
        // The first layout decodes with no maxima, and an entry without maxima goes out as two NO_MAXIMUMs.
        assert!(decode(&plain).unwrap().iter().all(|e| e.maxima.is_none()));
        let none = encode_with_maxima(&[Entry::default()]);
        assert_eq!(decode(&none).unwrap()[0].maxima, Some(Maxima { hp: None, fp: None }));
        for cut in 0..frame.len() {
            assert!(decode(&frame[..cut]).is_err(), "cut at {cut}");
        }
        let mut longer = frame.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
        // The second layout's count with the first layout's entry size (or the reverse) is refused.
        let mut mixed = plain.clone();
        mixed[5] |= 0x80;
        assert!(decode(&mixed).is_err());
        let many = vec![Entry::default(); 300];
        assert_eq!(decode(&encode_with_maxima(&many)).map(|e| e.len()), Ok(MAX_ENTRIES));
    }

    /// A guest from before the second layout read the count as a plain u16 and refused anything over MAX_ENTRIES, or a
    /// body not 36 bytes an entry: so it refuses every frame of the second layout (it logs "a malformed BNXU" and
    /// applies nothing), which is why the host sends that layout only to a guest that asked for it.
    #[test]
    fn a_decoder_from_before_refuses_the_maxima_layout() {
        fn old_decode(frame: &[u8]) -> bool {
            let Some(rest) = frame.strip_prefix(TAG) else { return false };
            let Some(count) = rest.get(..2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize) else { return false };
            count <= MAX_ENTRIES && rest.len() - 2 == count * ENTRY_SIZE
        }
        for n in [0usize, 1, 2, 9, MAX_ENTRIES] {
            let entries = vec![Entry { maxima: Some(Maxima { hp: Some(1), fp: Some(1) }), ..Entry::default() }; n];
            assert!(old_decode(&encode(&entries)), "{n}: the first layout");
            assert!(!old_decode(&encode_with_maxima(&entries)), "{n}: the second layout");
        }
    }
}
