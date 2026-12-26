//! TPC textures: almost every texture in KOTOR II (the texture packs hold nothing else).
//!
//! The game reads them through the resource-system image reader the Aspyr build installs
//! . The
//! layout:
//!
//! - a 128-byte header: the data size (0 for uncompressed pixels, else the byte size of the
//! largest level), a float (`alpha_test`), width and height (u16), the encoding (1 grey
//! 2 RGB, 4 RGBA; compressed, 2 is DXT1 and 4 is DXT5), the mip count, and 114 zero bytes
//! - the pixels: for each layer, its mip chain largest first. A texture whose height is six
//! times its width is a cube map of six square faces
//! - the TXI text, if any, to the end of the file.
//!
//! Flipbook textures (TXI "proceduretype cycle" with numx/numy) say 1 level in the header
//! but hold numx * numy frames, each width/numx by height/numy with its full mip chain; the
//! header's data size covers all of them (96 of the 3,286 TPCs in swpc_tex_tpa.erf). They
//! read here as one layer per frame.

use crate::texture::{PixelFormat, Texture};
use crate::txi::Txi;
use crate::{Result, bad};

const HEADER_SIZE: usize = 128;

pub fn parse(data: &[u8]) -> Result<Texture> {
    if data.len() < HEADER_SIZE {
        return Err(bad(format!("TPC: {} bytes is shorter than the header", data.len())));
    }
    let u16_at = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
    let data_size = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
    let alpha_test = f32::from_le_bytes(data[4..8].try_into().unwrap());
    let width = u16_at(8) as u32;
    let height = u16_at(10) as u32;
    let encoding = data[12];
    let mips = data[13].max(1) as usize;
    let compressed = data_size != 0;
    let format = match (compressed, encoding) {
        (false, 1) => PixelFormat::Grey,
        (false, 2) => PixelFormat::Rgb,
        (false, 4) => PixelFormat::Rgba,
        (false, 12) => PixelFormat::Bgra,
        (true, 2) => PixelFormat::Dxt1Rgb,
        (true, 4) => PixelFormat::Dxt5,
        _ => return Err(bad(format!("TPC: encoding {encoding} ({})", if compressed { "compressed" } else { "raw" }))),
    };
    if width == 0 || height == 0 {
        return Err(bad("TPC: zero width or height"));
    }
    let (cube, layer_height, layer_count) = if height == width * 6 { (true, width, 6) } else { (false, height, 1) };

    let pixels = &data[HEADER_SIZE..];
    // The level sizes as the header gives them: the largest from the data size when
    // compressed, the rest halving. Tiny DXT1 textures (4x4 and 2x2, 14 in the texture
    // packs) say 16 where their one block takes 8; when the header's size doesn't fit the
    // file, the levels take their block sizes.
    let standard = |level: usize| -> Option<usize> {
        let shift = u32::try_from(level).unwrap_or(u32::MAX);
        format.checked_level_size(
            width.checked_shr(shift).unwrap_or(0).max(1),
            layer_height.checked_shr(shift).unwrap_or(0).max(1),
        )
    };
    let header_first = |level: usize| -> Option<usize> {
        if compressed && level == 0 { Some(data_size) } else { standard(level) }
    };
    let header_layer = (0..mips).try_fold(0usize, |acc, l| acc.checked_add(header_first(l)?));
    let header_bytes = header_layer.and_then(|b| b.checked_mul(layer_count));
    let use_header = header_bytes.is_some_and(|b| b <= pixels.len());
    let level_size = |level: usize| -> Result<usize> {
        let size = if use_header { header_first(level) } else { standard(level) };
        size.ok_or_else(|| bad(format!("TPC: level {level} size overflow")))
    };
    let mut layer_bytes = 0usize;
    for level in 0..mips {
        layer_bytes = layer_bytes
            .checked_add(level_size(level)?)
            .ok_or_else(|| bad("TPC: layer size overflow"))?;
    }
    let image_bytes = layer_bytes
        .checked_mul(layer_count)
        .ok_or_else(|| bad("TPC: image size overflow"))?;
    if pixels.len() < image_bytes {
        return Err(bad(format!(
            "TPC: {width}x{height} {format:?} with {mips} levels needs {image_bytes} bytes of pixels, has {}",
            pixels.len()
        )));
    }
    let txi_bytes = &pixels[image_bytes..];
    let txi = Some(crate::text::decode(txi_bytes))
        .map(|t| t.trim_end_matches('\0').to_string())
        .filter(|t| !t.trim().is_empty());

    // A flipbook: one level in the header, the frames' mip chains in the data.
    if let Some((nx, ny)) = txi.as_deref().and_then(flipbook_grid).filter(|_| mips == 1 && !cube) {
        let (fw, fh) = (width / nx, height / ny);
        if fw > 0 && fh > 0 {
            let frame_levels = mip_count(fw, fh);
            let frame_bytes = (0..frame_levels).try_fold(0usize, |acc, l| {
                let shift = u32::try_from(l).unwrap_or(u32::MAX);
                let sz = format.checked_level_size(
                    fw.checked_shr(shift).unwrap_or(0).max(1),
                    fh.checked_shr(shift).unwrap_or(0).max(1),
                )?;
                acc.checked_add(sz)
            });
            let frames = (nx as usize).checked_mul(ny as usize);
            if let (Some(frame_bytes), Some(frames)) = (frame_bytes, frames)
                && frame_bytes.checked_mul(frames) == Some(layer_bytes)
            {
                let layers = (0..frames)
                    .map(|f| split_levels(&pixels[f * frame_bytes..(f + 1) * frame_bytes], format, fw, fh, frame_levels))
                    .collect();
                return Ok(Texture { width: fw, height: fh, format, layers, cube: false, txi, alpha_test });
            }
        }
    }

    let mut layers = Vec::with_capacity(layer_count);
    for layer in 0..layer_count {
        let mut at = layer * layer_bytes;
        let mut levels = Vec::with_capacity(mips);
        for level in 0..mips {
            let size = level_size(level)?;
            levels.push(pixels[at..at + size].to_vec());
            at += size;
        }
        layers.push(levels);
    }
    Ok(Texture { width, height: layer_height, format, layers, cube, txi, alpha_test })
}

/// numx and numy of a flipbook texture's TXI.
fn flipbook_grid(txi: &str) -> Option<(u32, u32)> {
    let txi = Txi::parse(txi);
    if !txi.get("proceduretype").is_some_and(|p| p.eq_ignore_ascii_case("cycle")) {
        return None;
    }
    let parse_dim = |key: &str| -> Option<u32> {
        let v = txi.number(key).unwrap_or(1.0);
        if !v.is_finite() || v < 1.0 || v > u16::MAX as f32 {
            return None;
        }
        Some(v as u32)
    };
    let nx = parse_dim("numx")?;
    let ny = parse_dim("numy")?;
    nx.checked_mul(ny).filter(|&n| n > 1).map(|_| (nx, ny))
}

/// Levels down to 1x1.
fn mip_count(width: u32, height: u32) -> usize {
    32 - width.max(height).max(1).leading_zeros() as usize
}

fn split_levels(bytes: &[u8], format: PixelFormat, width: u32, height: u32, levels: usize) -> Vec<Vec<u8>> {
    let mut at = 0;
    (0..levels)
        .map(|l| {
            let shift = u32::try_from(l).unwrap_or(u32::MAX);
            let size = format.level_size(
                width.checked_shr(shift).unwrap_or(0).max(1),
                height.checked_shr(shift).unwrap_or(0).max(1),
            );
            let level = bytes[at..at + size].to_vec();
            at += size;
            level
        })
        .collect()
}

/// Writes a texture as a TPC (single layer or cube map, no flipbooks), for tests and tools.
pub fn write(texture: &Texture) -> Vec<u8> {
    let compressed = texture.format.is_compressed();
    let encoding: u8 = match texture.format {
        PixelFormat::Grey => 1,
        PixelFormat::Rgb | PixelFormat::Dxt1 | PixelFormat::Dxt1Rgb => 2,
        PixelFormat::Rgba | PixelFormat::Dxt5 | PixelFormat::Dxt3 => 4,
        PixelFormat::Bgra => 12,
    };
    let height = if texture.cube { texture.width * 6 } else { texture.height };
    let mut out = Vec::with_capacity(HEADER_SIZE);
    let data_size = if compressed { texture.layers[0][0].len() as u32 } else { 0 };
    out.extend(data_size.to_le_bytes());
    out.extend(texture.alpha_test.to_le_bytes());
    out.extend((texture.width as u16).to_le_bytes());
    out.extend((height as u16).to_le_bytes());
    out.push(encoding);
    out.push(texture.levels() as u8);
    out.resize(HEADER_SIZE, 0);
    for layer in &texture.layers {
        for level in layer {
            out.extend(level);
        }
    }
    if let Some(txi) = &texture.txi {
        out.extend(crate::text::encode(txi));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(format: PixelFormat, w: u32, h: u32, levels: usize, layers: usize, txi: Option<&str>) -> Texture {
        let layers = (0..layers)
            .map(|layer| {
                (0..levels)
                    .map(|l| vec![layer as u8 * 16 + l as u8; format.level_size((w >> l).max(1), (h >> l).max(1))])
                    .collect()
            })
            .collect();
        Texture { width: w, height: h, format, layers, cube: false, txi: txi.map(str::to_string), alpha_test: 0.5 }
    }

    #[test]
    fn round_trips() {
        for t in [
            texture(PixelFormat::Dxt1Rgb, 64, 32, 7, 1, None),
            texture(PixelFormat::Dxt5, 16, 16, 5, 1, Some("envmaptexture CM_Baremetal\r\n")),
            texture(PixelFormat::Rgba, 8, 8, 1, 1, None),
            texture(PixelFormat::Grey, 4, 2, 2, 1, None),
            Texture { cube: true, ..texture(PixelFormat::Dxt1Rgb, 8, 8, 4, 6, None) },
        ] {
            assert_eq!(parse(&write(&t)).unwrap(), t);
        }
    }

    #[test]
    fn flipbooks_read_as_frames() {
        // A 2x2 grid of 8x8 DXT5 frames, stored as the game stores them: header 16x16, one
        // level, the data size covering every frame's chain.
        let frame = texture(PixelFormat::Dxt5, 8, 8, 4, 1, None);
        let chain: Vec<u8> = frame.layers[0].concat();
        let mut data = Vec::new();
        data.extend(((chain.len() * 4) as u32).to_le_bytes());
        data.extend(0f32.to_le_bytes());
        data.extend(16u16.to_le_bytes());
        data.extend(16u16.to_le_bytes());
        data.extend([4, 1]);
        data.resize(HEADER_SIZE, 0);
        for _ in 0..4 {
            data.extend(&chain);
        }
        data.extend(b"proceduretype cycle\r\nnumx 2\r\nnumy 2\r\nfps 15\r\n");
        let t = parse(&data).unwrap();
        assert_eq!((t.width, t.height, t.layers.len(), t.levels()), (8, 8, 4, 4));
        assert_eq!(t.layers[3], frame.layers[0]);
        assert!(t.txi.unwrap().contains("numy 2"));
    }

    #[test]
    fn rejects_short_files() {
        let mut t = write(&texture(PixelFormat::Dxt1, 64, 64, 7, 1, None));
        t.truncate(t.len() - 1);
        assert!(parse(&t).is_err());
        assert!(parse(&[0; 100]).is_err());
    }

    #[test]
    fn handles_high_mip_counts_and_extreme_flipbook_txi_without_panicking() {
        // Header with 255 mips (shift >= 32 would panic in debug builds without checked_shr).
        let mut data = vec![0u8; HEADER_SIZE + 16];
        data[8..10].copy_from_slice(&4u16.to_le_bytes());
        data[10..12].copy_from_slice(&4u16.to_le_bytes());
        data[12] = 1; // Grey
        data[13] = 255; // mips = 255
        assert!(parse(&data).is_err());

        // Extreme TXI flipbook grid values must not overflow u32.
        let mut fb = vec![0u8; HEADER_SIZE + 16];
        fb[8..10].copy_from_slice(&4u16.to_le_bytes());
        fb[10..12].copy_from_slice(&4u16.to_le_bytes());
        fb[12] = 1;
        fb[13] = 1;
        fb.extend_from_slice(b"proceduretype cycle\r\nnumx 100000\r\nnumy 100000\r\n");
        let parsed = parse(&fb).unwrap();
        assert_eq!((parsed.width, parsed.height), (4, 4));
    }
}
