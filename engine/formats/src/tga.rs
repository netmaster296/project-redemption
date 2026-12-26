//! TGA images: the textures in override/ and some module textures, read when no TPC or DDS of
//! the name is found first.
//!
//! Supports what the game's files use: true-colour (24 and 32 bits) and greyscale (8 bits)
//! uncompressed (types 2, 3) or run-length encoded (types 10, 11). Rows come out bottom row
//! first, the order glTexImage2D takes them, flipping images stored top row first.

use crate::texture::{PixelFormat, Texture};
use crate::{Result, bad};

const MAX_DIM: u32 = 16384;

pub fn parse(data: &[u8]) -> Result<Texture> {
    if data.len() < 18 {
        return Err(bad("TGA: shorter than its header"));
    }
    let id_length = data[0] as usize;
    let colour_map_type = data[1];
    let image_type = data[2];
    let map_length = u16::from_le_bytes([data[5], data[6]]) as usize;
    let map_entry_bits = data[7] as usize;
    let width = u16::from_le_bytes([data[12], data[13]]) as u32;
    let height = u16::from_le_bytes([data[14], data[15]]) as u32;
    let bits = data[16];
    let descriptor = data[17];
    if colour_map_type != 0 {
        return Err(bad("TGA: colour-mapped images are not supported"));
    }
    let (rle, grey) = match image_type {
        2 => (false, false),
        3 => (false, true),
        10 => (true, false),
        11 => (true, true),
        other => return Err(bad(format!("TGA: image type {other}"))),
    };
    let bpp = match (grey, bits) {
        (true, 8) => 1,
        (false, 24) => 3,
        (false, 32) => 4,
        _ => return Err(bad(format!("TGA: {bits} bits per pixel ({})", if grey { "grey" } else { "colour" }))),
    };
    if width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM {
        return Err(bad(format!("TGA: bad size {width}x{height}")));
    }
    let map_bytes = map_length
        .checked_mul(map_entry_bits.div_ceil(8))
        .ok_or_else(|| bad("TGA: colour map size overflow"))?;
    let start = 18usize
        .checked_add(id_length)
        .and_then(|v| v.checked_add(map_bytes))
        .ok_or_else(|| bad("TGA: header size overflow"))?;
    let body = data.get(start..).ok_or_else(|| bad("TGA: header runs past the end"))?;
    let pixels = (width as usize).checked_mul(height as usize).ok_or_else(|| bad("TGA: dimensions overflow"))?;
    let size = pixels.checked_mul(bpp).ok_or_else(|| bad("TGA: image size overflow"))?;
    let mut raw = if rle {
        let mut out = Vec::with_capacity(size.min(body.len().saturating_mul(4)).min(65536));
        let mut at = 0;
        while out.len() < size {
            let header = *body.get(at).ok_or_else(|| bad("TGA: run-length data ends early"))?;
            at += 1;
            let count = (header & 0x7f) as usize + 1;
            if header & 0x80 != 0 {
                let end = at.checked_add(bpp).ok_or_else(|| bad("TGA: run-length data ends early"))?;
                let px = body.get(at..end).ok_or_else(|| bad("TGA: run-length data ends early"))?;
                at = end;
                let remaining_px = (size - out.len()).div_ceil(bpp);
                for _ in 0..count.min(remaining_px) {
                    out.extend_from_slice(px);
                }
            } else {
                let run_bytes = count.checked_mul(bpp).ok_or_else(|| bad("TGA: run-length data ends early"))?;
                let end = at.checked_add(run_bytes).ok_or_else(|| bad("TGA: run-length data ends early"))?;
                let run = body.get(at..end).ok_or_else(|| bad("TGA: run-length data ends early"))?;
                at = end;
                out.extend_from_slice(run);
            }
        }
        out.truncate(size);
        out
    } else {
        body.get(..size).ok_or_else(|| bad(format!("TGA: {width}x{height} needs {size} bytes, has {}", body.len())))?.to_vec()
    };
    // Bit 5 of the descriptor: top row first.
    if descriptor & 0x20 != 0 {
        let row = width as usize * bpp;
        raw = raw.chunks_exact(row).rev().flatten().copied().collect();
    }
    let (format, raw) = match bpp {
        1 => (PixelFormat::Grey, raw),
        // B G R -> R G B.
        3 => (PixelFormat::Rgb, raw.as_chunks::<3>().0.iter().flat_map(|c| [c[2], c[1], c[0]]).collect()),
        _ => (PixelFormat::Bgra, raw),
    };
    Ok(Texture { width, height, format, layers: vec![vec![raw]], cube: false, txi: None, alpha_test: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(image_type: u8, w: u16, h: u16, bits: u8, descriptor: u8) -> Vec<u8> {
        let mut d = vec![0, 0, image_type, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        d.extend(w.to_le_bytes());
        d.extend(h.to_le_bytes());
        d.extend([bits, descriptor]);
        d
    }

    #[test]
    fn uncompressed_and_flipped() {
        let mut d = header(2, 1, 2, 24, 0);
        d.extend([1, 2, 3, 4, 5, 6]);
        let t = parse(&d).unwrap();
        assert_eq!(t.rgba(0, 0).unwrap(), [3, 2, 1, 255, 6, 5, 4, 255]);
        let mut d = header(2, 1, 2, 32, 0x28);
        d.extend([1, 2, 3, 4, 5, 6, 7, 8]);
        // Stored top row first: the bottom row (second stored) comes first.
        assert_eq!(parse(&d).unwrap().rgba(0, 0).unwrap(), [7, 6, 5, 8, 3, 2, 1, 4]);
    }

    #[test]
    fn run_length() {
        let mut d = header(11, 4, 1, 8, 0);
        d.extend([0x82, 9, 0x00, 7]);
        assert_eq!(parse(&d).unwrap().layers[0][0], [9, 9, 9, 7]);
        let mut d = header(10, 2, 1, 24, 0);
        d.extend([0x81, 1, 2]);
        assert!(parse(&d).is_err());
    }

    #[test]
    fn rejects_oom_rle_header() {
        // 18-byte RLE TGA claiming 65535x65535 RGBA (16 GiB) or 16384x16384 (1 GiB) with no body.
        assert!(parse(&header(10, 65535, 65535, 32, 0)).is_err());
        assert!(parse(&header(10, 16384, 16384, 32, 0)).is_err());
    }
}
