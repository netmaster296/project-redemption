//! BNXY (host to guest): the party's explored map (coop_guest_map.rs; "The guest's
//! minimap"). The module's CSWSAreaMap keeps one bit per cell of a (MapResX + 1) x (rows + 1) grid
//! the frame carries the host's whole block, so the newest frame is the
//! whole state and an older queued one can be dropped ([`super::Delivery::LatestWins`] keyed by the
//! version byte). Bits are only ever set in the game (UpdateMapData and RevealMap set them
//! only a reload of the area clears), so the guest ORs the frame into its replica's block and
//! never contradicts the host's next frame.
//!
//! Body: a version byte ([`VERSION`]), the module's resource name (a length byte then that many
//! bytes), MapResX and the grid's rows (a byte each), the block's size in dwords (u16), then
//! that many little-endian dwords. No object ids ([`super::IdForm::None`]).

use super::codec::{DecodeError, Reader, Writer, body};
use super::BnxKind;

/// The first body byte: the layout below. Constant, so every frame has one `LatestWins` key.
pub const VERSION: u8 = 1;
/// The longest module name carried (the game's resource names are 16 bytes).
pub const MAX_NAME: usize = 32;
/// The most dwords in a block: caps MapResX at 0x58, so a block is at most
/// (0x58 + 1) x (0x2c + 1) / 32 + 1 = 126 dwords; the cap leaves room.
pub const MAX_DWORDS: usize = 256;
/// The largest MapResX and row count a frame may name.
pub const MAX_RES: u8 = 0x58;

/// The explored block of a module's area map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    /// The module's resource name, as the host's game spells it.
    pub module: Vec<u8>,
    /// MapResX (CSWSAreaMap +8) and the grid's rows.
    pub res_x: u8,
    pub res_y: u8,
    /// The block (CSWSAreaMap +0 points at it, +4 is its size in dwords).
    pub bits: Vec<u32>,
}

impl Grid {
    /// Cells set.
    pub fn explored(&self) -> u32 {
        self.bits.iter().map(|w| w.count_ones()).sum()
    }
}

/// Bits of `incoming` that `block` lacks, and the OR of the two written into `block`: the new
/// bits. The shorter of the two bounds the walk; the caller has already checked the sizes agree.
pub fn merge(block: &mut [u32], incoming: &[u32]) -> u32 {
    let mut added = 0;
    for (have, new) in block.iter_mut().zip(incoming) {
        added += (*new & !*have).count_ones();
        *have |= *new;
    }
    added
}

/// The whole frame. A grid past the caps (name, resolution, block) is cut to them, so a frame
/// this writes always decodes.
pub fn encode(grid: &Grid) -> Vec<u8> {
    let name = &grid.module[..grid.module.len().min(MAX_NAME)];
    let bits = &grid.bits[..grid.bits.len().min(MAX_DWORDS)];
    let mut w = Writer::new(BnxKind::Map);
    w.u8(VERSION).u8(name.len() as u8).bytes(name);
    w.u8(grid.res_x.min(MAX_RES)).u8(grid.res_y.min(MAX_RES)).u16(bits.len() as u16);
    for word in bits {
        w.u32(*word);
    }
    w.finish()
}

/// Total: a frame that is not whole, names no module, has a resolution of 0 or past the cap, or
/// holds no block or one past the cap is an error; so is any byte after the block.
pub fn decode(frame: &[u8]) -> Result<Grid, DecodeError> {
    let mut r = Reader(body(frame, BnxKind::Map)?);
    if r.u8()? != VERSION {
        return Err(DecodeError::Invalid("a BNXY of another version"));
    }
    let name_len = r.u8()? as usize;
    if name_len == 0 || name_len > MAX_NAME {
        return Err(DecodeError::Invalid("a BNXY with no module name or a long one"));
    }
    let module = r.take(name_len)?.to_vec();
    let (res_x, res_y) = (r.u8()?, r.u8()?);
    if res_x == 0 || res_y == 0 || res_x > MAX_RES || res_y > MAX_RES {
        return Err(DecodeError::Invalid("a BNXY with a resolution out of range"));
    }
    let count = r.u16()? as usize;
    if count == 0 || count > MAX_DWORDS {
        return Err(DecodeError::Invalid("a BNXY with no block or a block past the cap"));
    }
    let raw = r.take(count * 4)?;
    r.finish()?;
    let bits = raw.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
    Ok(Grid { module, res_x, res_y, bits })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Grid {
        // 201TEL's map: MapResX 24, 12 rows, (24 + 1) x (12 + 1) / 32 + 1 = 11 dwords.
        Grid { module: b"201TEL".to_vec(), res_x: 24, res_y: 12, bits: vec![0x8000_0001, 0, u32::MAX, 0x55aa_55aa, 7, 0, 0, 0, 0, 0, 1] }
    }

    #[test]
    fn round_trips_and_counts_its_cells() {
        let grid = sample();
        let frame = encode(&grid);
        assert_eq!(&frame[..5], b"BNXY\x01");
        assert_eq!(frame.len(), 4 + 1 + 1 + 6 + 2 + 2 + 11 * 4);
        assert_eq!(decode(&frame), Ok(grid.clone()));
        assert_eq!(grid.explored(), 2 + 32 + 16 + 3 + 1);
        assert_eq!(crate::bnx::classify(&frame), crate::bnx::FrameClass::Bnx(BnxKind::Map));
        assert_eq!(crate::bnx::latest_wins_key(&frame), Some((BnxKind::Map, &[VERSION][..])));
    }

    #[test]
    fn every_cut_and_every_trailing_byte_is_refused() {
        let frame = encode(&sample());
        for cut in 0..frame.len() {
            assert!(decode(&frame[..cut]).is_err(), "cut at {cut}");
        }
        let mut longer = frame.clone();
        longer.push(0);
        assert_eq!(decode(&longer), Err(DecodeError::Trailing));
        assert_eq!(decode(b"BNXU\x01\x01a\x01\x01\x01\x00\x00\x00\x00\x00"), Err(DecodeError::NotOurs));
    }

    #[test]
    fn the_wire_cannot_make_it_allocate_or_lie() {
        let mut other = encode(&sample());
        other[4] = 2;
        assert!(decode(&other).is_err(), "another version");
        // A block count over the cap, with the bytes missing: refused before anything is read.
        let mut huge = BnxKind::Map.tag().to_vec();
        huge.extend_from_slice(&[VERSION, 1, b'a', 24, 12]);
        huge.extend_from_slice(&((MAX_DWORDS as u16) + 1).to_le_bytes());
        assert!(decode(&huge).is_err());
        huge.truncate(huge.len() - 2);
        huge.extend_from_slice(&u16::MAX.to_le_bytes());
        assert!(decode(&huge).is_err());
        // No name, a long name, a zero or huge resolution, an empty block.
        let make = |name: &[u8], rx: u8, ry: u8, dwords: u16| {
            let mut f = BnxKind::Map.tag().to_vec();
            f.extend_from_slice(&[VERSION, name.len() as u8]);
            f.extend_from_slice(name);
            f.extend_from_slice(&[rx, ry]);
            f.extend_from_slice(&dwords.to_le_bytes());
            f.extend(std::iter::repeat_n(0u8, dwords as usize * 4));
            f
        };
        assert!(decode(&make(b"a", 24, 12, 11)).is_ok());
        assert!(decode(&make(b"", 24, 12, 11)).is_err());
        assert!(decode(&make(&[b'a'; MAX_NAME + 1], 24, 12, 11)).is_err());
        assert!(decode(&make(&[b'a'; MAX_NAME], 24, 12, 11)).is_ok());
        assert!(decode(&make(b"a", 0, 12, 11)).is_err());
        assert!(decode(&make(b"a", 24, 0, 11)).is_err());
        assert!(decode(&make(b"a", MAX_RES + 1, 12, 11)).is_err());
        assert!(decode(&make(b"a", MAX_RES, MAX_RES, 11)).is_ok());
        assert!(decode(&make(b"a", 24, 12, 0)).is_err());
        assert!(decode(&make(b"a", 24, 12, MAX_DWORDS as u16)).is_ok());
    }

    #[test]
    fn encode_cuts_to_the_caps_so_its_frame_always_decodes() {
        let big = Grid { module: vec![b'm'; 100], res_x: 255, res_y: 200, bits: vec![1; 1000] };
        let back = decode(&encode(&big)).expect("a cut grid decodes");
        assert_eq!((back.module.len(), back.res_x, back.res_y, back.bits.len()), (MAX_NAME, MAX_RES, MAX_RES, MAX_DWORDS));
    }

    #[test]
    fn merge_ors_and_counts_what_was_new() {
        let mut block = vec![0b0011, 0, u32::MAX];
        assert_eq!(merge(&mut block, &[0b0110, 0b1000, 0]), 2);
        assert_eq!(block, vec![0b0111, 0b1000, u32::MAX]);
        // The same frame again adds nothing; bits the host lacks stay (only a reload clears them).
        assert_eq!(merge(&mut block, &[0b0110, 0b1000, 0]), 0);
        assert_eq!(block, vec![0b0111, 0b1000, u32::MAX]);
        // The shorter bounds the walk.
        assert_eq!(merge(&mut block[..1], &[0xf, 0xffff]), 1);
    }
}
