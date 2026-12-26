//! DDS textures (resource type 2033), as the game reads them (ImageReadS3TC, and
//! the resource-system reader ): BioWare's own 20-byte header (width, height
//! bytes per pixel, the largest level's data size, and a float), then S3TC levels down to
//! 1x1: DXT1 for 3 bytes per pixel, DXT5 for 4.
//!
//! Standard Microsoft DDS files ("DDS " magic, DXT1/DXT3/DXT5) are read too, for textures
//! modders add; the game itself doesn't read those.

use crate::texture::{PixelFormat, Texture};
use crate::{Result, bad};

pub fn parse(data: &[u8]) -> Result<Texture> {
    if data.starts_with(b"DDS ") {
        return parse_microsoft(data);
    }
    if data.len() < 20 {
        return Err(bad("DDS: shorter than its header"));
    }
    let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let (width, height, bpp, size) = (word(0), word(4), word(8), word(12) as usize);
    let alpha_test = f32::from_bits(word(16));
    let format = match bpp {
        3 => PixelFormat::Dxt1Rgb,
        4 => PixelFormat::Dxt5,
        other => return Err(bad(format!("DDS: {other} bytes per pixel"))),
    };
    if size == 0 {
        return Err(bad("DDS: zero level-0 data size"));
    }
    let mut texture = levels(&data[20..], format, width, height, Some(size), u32::MAX)?;
    texture.alpha_test = alpha_test;
    Ok(texture)
}

/// Levels from `width` x `height` down to 1x1 (or `max_levels`); the first level's size
/// from `first_size` when given.
fn levels(data: &[u8], format: PixelFormat, width: u32, height: u32, first_size: Option<usize>, max_levels: u32) -> Result<Texture> {
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(bad(format!("DDS: bad size {width}x{height}")));
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    let (mut w, mut h) = (width, height);
    loop {
        let size = match first_size {
            Some(first) if out.is_empty() => first,
            _ => format
                .checked_level_size(w, h)
                .ok_or_else(|| bad(format!("DDS: level {} size overflow", out.len())))?,
        };
        let end = at.checked_add(size).ok_or_else(|| bad(format!("DDS: level {} offset overflow", out.len())))?;
        let level = data.get(at..end).ok_or_else(|| bad(format!("DDS: level {} runs past the end", out.len())))?;
        out.push(level.to_vec());
        at = end;
        if (w == 1 && h == 1) || out.len() as u32 >= max_levels {
            break;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    Ok(Texture { width, height, format, layers: vec![out], cube: false, txi: None, alpha_test: 0.0 })
}

fn parse_microsoft(data: &[u8]) -> Result<Texture> {
    if data.len() < 128 {
        return Err(bad("DDS: shorter than its header"));
    }
    let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let (height, width) = (word(12), word(16));
    let mips = word(28).max(1);
    let four_cc = &data[84..88];
    let format = match four_cc {
        b"DXT1" => PixelFormat::Dxt1,
        b"DXT3" => PixelFormat::Dxt3,
        b"DXT5" => PixelFormat::Dxt5,
        _ => return Err(bad(format!("DDS: unsupported format {:?}", String::from_utf8_lossy(four_cc)))),
    };
    levels(&data[128..], format, width, height, None, mips)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bioware_header() {
        let mut d = Vec::new();
        for w in [8u32, 4, 3, 32] {
            d.extend(w.to_le_bytes());
        }
        d.extend(0.5f32.to_le_bytes());
        d.extend(vec![1u8; 32 + 8 + 8 + 8]);
        let t = parse(&d).unwrap();
        assert_eq!((t.width, t.height, t.format, t.levels()), (8, 4, PixelFormat::Dxt1Rgb, 4));
        assert_eq!(t.alpha_test, 0.5);
        d.truncate(d.len() - 1);
        assert!(parse(&d).is_err());

        // BioWare DDS with size == 0 must be rejected.
        let mut zero = Vec::new();
        for w in [4u32, 4, 3, 0, 0] {
            zero.extend(w.to_le_bytes());
        }
        zero.extend(vec![0u8; 32]);
        assert!(parse(&zero).is_err());
    }
}
