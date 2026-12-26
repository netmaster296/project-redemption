//! Decoded textures: what TPC, TGA and DDS files hold once read, and the S3TC (DXT) block
//! decoding the renderer needs to turn them into RGBA.
//!
//! Rows are kept in the order the game uploads them (glTexImage2D's first row is texture
//! coordinate v = 0): as stored for TPC and DDS, and bottom row first for TGA, which is the
//! TGA default. A renderer that samples at the model's (u, v) with row 0 at v = 0 (wgpu,
//! Direct3D and OpenGL all do) sees what the game sees without flipping anything.

use crate::{Result, bad};

/// How a texture's pixels are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// One byte per pixel: luminance.
    Grey,
    /// Three bytes per pixel, R G B.
    Rgb,
    /// Four bytes per pixel, R G B A.
    Rgba,
    /// Four bytes per pixel, B G R A (TGA's order; converted to RGBA on decode).
    Bgra,
    /// S3TC DXT1 (BC1): 8 bytes per 4x4 block, 1-bit alpha.
    Dxt1,
    /// S3TC DXT1 without alpha (TPC encoding 2, GL_COMPRESSED_RGB_S3TC_DXT1_EXT): 8 bytes per 4x4 block, opaque.
    Dxt1Rgb,
    /// S3TC DXT3 (BC2): 16 bytes per 4x4 block, explicit 4-bit alpha.
    Dxt3,
    /// S3TC DXT5 (BC3): 16 bytes per 4x4 block, interpolated alpha.
    Dxt5,
}

impl PixelFormat {
    pub fn is_compressed(self) -> bool {
        matches!(self, PixelFormat::Dxt1 | PixelFormat::Dxt1Rgb | PixelFormat::Dxt3 | PixelFormat::Dxt5)
    }

    /// Checked byte size for one `width` x `height` image, returning `None` on overflow.
    pub fn checked_level_size(self, width: u32, height: u32) -> Option<usize> {
        let (w, h) = (width.max(1) as usize, height.max(1) as usize);
        match self {
            PixelFormat::Grey => w.checked_mul(h),
            PixelFormat::Rgb => w.checked_mul(h)?.checked_mul(3),
            PixelFormat::Rgba | PixelFormat::Bgra => w.checked_mul(h)?.checked_mul(4),
            PixelFormat::Dxt1 | PixelFormat::Dxt1Rgb => w.div_ceil(4).checked_mul(h.div_ceil(4))?.checked_mul(8),
            PixelFormat::Dxt3 | PixelFormat::Dxt5 => w.div_ceil(4).checked_mul(h.div_ceil(4))?.checked_mul(16),
        }
    }

    /// Bytes for one `width` x `height` image (whole blocks for the compressed formats; a
    /// 1x1 DXT level still takes a block).
    pub fn level_size(self, width: u32, height: u32) -> usize {
        self.checked_level_size(width, height).unwrap_or(usize::MAX)
    }

    /// Whether the format can carry anything but full alpha.
    pub fn has_alpha(self) -> bool {
        !matches!(self, PixelFormat::Grey | PixelFormat::Rgb | PixelFormat::Dxt1Rgb)
    }
}

/// A texture: one or more layers (the six faces of a cube map, or the frames of a flipbook
/// texture), each with its mip chain, largest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// Of one layer's largest level.
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// `layers[layer][level]`: the bytes of that level, in `format`.
    pub layers: Vec<Vec<Vec<u8>>>,
    /// Whether the layers are the faces of a cube map (+x, -x, +y, -y, +z, -z as stored).
    pub cube: bool,
    /// The TXI text stored with the texture (TPC files carry it after the pixels).
    pub txi: Option<String>,
    /// TPC only: the header's float after the data size (0.0 elsewhere). Community tools
    /// call it the alpha test value; the game's files have 0, 0.5 and values like 0.749.
    pub alpha_test: f32,
}

impl Texture {
    /// The texture types the game reads, in the order it prefers them within one source
    /// : TPC, DDS, 4PC (16-bit, unused by the game's files), TGA.
    pub const TYPES: [&'static str; 3] = ["tpc", "dds", "tga"];

    /// Reads a TPC, DDS or TGA by its extension.
    pub fn parse(extension: &str, data: &[u8]) -> Result<Texture> {
        match extension.to_ascii_lowercase().as_str() {
            "tpc" => crate::tpc::parse(data),
            "dds" => crate::dds::parse(data),
            "tga" => crate::tga::parse(data),
            other => Err(bad(format!("not a texture type: .{other}"))),
        }
    }

    pub fn levels(&self) -> usize {
        self.layers.first().map_or(0, Vec::len)
    }

    /// The size of mip `level`.
    pub fn level_dimensions(&self, level: usize) -> (u32, u32) {
        let shift = u32::try_from(level).unwrap_or(u32::MAX);
        (self.width.checked_shr(shift).unwrap_or(0).max(1), self.height.checked_shr(shift).unwrap_or(0).max(1))
    }

    /// One level of one layer as RGBA bytes (4 per pixel, rows in the stored order).
    pub fn rgba(&self, layer: usize, level: usize) -> Result<Vec<u8>> {
        let data = self
            .layers
            .get(layer)
            .and_then(|l| l.get(level))
            .ok_or_else(|| bad(format!("texture has no layer {layer} level {level}")))?;
        let (w, h) = self.level_dimensions(level);
        decode(self.format, w, h, data)
    }

    /// Whether any pixel of the largest level of layer 0 is less than fully opaque.
    pub fn uses_alpha(&self) -> bool {
        if !self.format.has_alpha() {
            return false;
        }
        self.rgba(0, 0).map(|p| p.as_chunks::<4>().0.iter().any(|px| px[3] < 255)).unwrap_or(false)
    }
}

/// Decodes `width` x `height` pixels of `format` to RGBA.
pub fn decode(format: PixelFormat, width: u32, height: u32, data: &[u8]) -> Result<Vec<u8>> {
    let need = format
        .checked_level_size(width, height)
        .ok_or_else(|| bad(format!("{format:?} {width}x{height} size overflows")))?;
    if data.len() < need {
        return Err(bad(format!("{format:?} {width}x{height} needs {need} bytes, has {}", data.len())));
    }
    let (w, h) = (width as usize, height as usize);
    let out_len = w
        .checked_mul(h)
        .and_then(|p| p.checked_mul(4))
        .ok_or_else(|| bad(format!("{format:?} {width}x{height} RGBA buffer overflows")))?;
    let mut out = vec![0u8; out_len];
    match format {
        PixelFormat::Grey => {
            for (px, &g) in out.as_chunks_mut::<4>().0.iter_mut().zip(data) {
                px.copy_from_slice(&[g, g, g, 255]);
            }
        }
        PixelFormat::Rgb => {
            for (px, c) in out.as_chunks_mut::<4>().0.iter_mut().zip(data.as_chunks::<3>().0) {
                px.copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        PixelFormat::Rgba => out.copy_from_slice(&data[..need]),
        PixelFormat::Bgra => {
            for (px, c) in out.as_chunks_mut::<4>().0.iter_mut().zip(data.as_chunks::<4>().0) {
                px.copy_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
        }
        PixelFormat::Dxt1 | PixelFormat::Dxt1Rgb | PixelFormat::Dxt3 | PixelFormat::Dxt5 => {
            let block_size = if matches!(format, PixelFormat::Dxt1 | PixelFormat::Dxt1Rgb) { 8 } else { 16 };
            let blocks_x = w.div_ceil(4);
            for (i, block) in data[..need].chunks_exact(block_size).enumerate() {
                let (bx, by) = (i % blocks_x * 4, i / blocks_x * 4);
                let texels = match format {
                    PixelFormat::Dxt1 => decode_bc1_mode(block, Some(0)),
                    PixelFormat::Dxt1Rgb => decode_bc1_mode(block, Some(255)),
                    PixelFormat::Dxt3 => decode_bc2(block),
                    _ => decode_bc3(block),
                };
                for (t, texel) in texels.iter().enumerate() {
                    let (x, y) = (bx + t % 4, by + t / 4);
                    if x < w && y < h {
                        out[(y * w + x) * 4..][..4].copy_from_slice(texel);
                    }
                }
            }
        }
    }
    Ok(out)
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = ((c >> 11) & 0x1f) as u32;
    let g = ((c >> 5) & 0x3f) as u32;
    let b = (c & 0x1f) as u32;
    [((r * 527 + 23) >> 6) as u8, ((g * 259 + 33) >> 6) as u8, ((b * 527 + 23) >> 6) as u8]
}

/// A BC1 colour block's 16 texels. With `three_color_alpha = Some(a)`, c0 <= c1 selects the
/// three-colour mode whose fourth index is `[0, 0, 0, a]` (`Some(0)` for DXT1 RGBA punch-through,
/// `Some(255)` for GL_COMPRESSED_RGB_S3TC_DXT1_EXT opaque black); `None` always uses four colours
/// (BC2 / BC3 colour blocks).
fn decode_bc1_mode(block: &[u8], three_color_alpha: Option<u8>) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |wa: u32, wb: u32, d: u32| -> [u8; 4] {
        let m = |i: usize| ((a[i] as u32 * wa + b[i] as u32 * wb) / d) as u8;
        [m(0), m(1), m(2), 255]
    };
    let palette = match three_color_alpha {
        Some(alpha) if c0 <= c1 => [[a[0], a[1], a[2], 255], [b[0], b[1], b[2], 255], mix(1, 1, 2), [0, 0, 0, alpha]],
        _ => [[a[0], a[1], a[2], 255], [b[0], b[1], b[2], 255], mix(2, 1, 3), mix(1, 2, 3)],
    };
    let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|t| palette[((bits >> (2 * t)) & 3) as usize])
}

#[cfg(test)]
fn decode_bc1(block: &[u8], punch_through: bool) -> [[u8; 4]; 16] {
    decode_bc1_mode(block, punch_through.then_some(0))
}

fn decode_bc2(block: &[u8]) -> [[u8; 4]; 16] {
    let mut texels = decode_bc1_mode(&block[8..16], None);
    let alpha = u64::from_le_bytes(block[0..8].try_into().unwrap());
    for (t, texel) in texels.iter_mut().enumerate() {
        texel[3] = ((alpha >> (4 * t)) & 0xf) as u8 * 17;
    }
    texels
}

fn decode_bc3(block: &[u8]) -> [[u8; 4]; 16] {
    let mut texels = decode_bc1_mode(&block[8..16], None);
    let (a0, a1) = (block[0] as u32, block[1] as u32);
    let palette: [u8; 8] = std::array::from_fn(|i| {
        let i = i as u32;
        match i {
            0 => a0 as u8,
            1 => a1 as u8,
            _ if a0 > a1 => ((a0 * (8 - i) + a1 * (i - 1)) / 7) as u8,
            2..=5 => ((a0 * (6 - i) + a1 * (i - 1)) / 5) as u8,
            6 => 0,
            _ => 255,
        }
    });
    let mut bits = 0u64;
    for (i, &b) in block[2..8].iter().enumerate() {
        bits |= (b as u64) << (8 * i);
    }
    for (t, texel) in texels.iter_mut().enumerate() {
        texel[3] = palette[((bits >> (3 * t)) & 7) as usize];
    }
    texels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_sizes() {
        assert_eq!(PixelFormat::Dxt1.level_size(256, 256), 32768);
        assert_eq!(PixelFormat::Dxt5.level_size(1, 1), 16);
        assert_eq!(PixelFormat::Dxt1.level_size(2, 8), 16);
        assert_eq!(PixelFormat::Rgb.level_size(3, 3), 27);
    }

    #[test]
    fn bc1_blocks() {
        // c0 = pure red, c1 = pure blue; indices 0,1,2,3 across the first row.
        let block = [0x00, 0xf8, 0x1f, 0x00, 0b1110_0100, 0, 0, 0];
        let t = decode_bc1(&block, true);
        assert_eq!(t[0], [255, 0, 0, 255]);
        assert_eq!(t[1], [0, 0, 255, 255]);
        assert_eq!(t[2], [170, 0, 85, 255]);
        assert_eq!(t[3], [85, 0, 170, 255]);
        assert_eq!(t[4], [255, 0, 0, 255]);
        // c0 <= c1: three colours and transparent black.
        let block = [0x1f, 0x00, 0x00, 0xf8, 0b1110_0100, 0, 0, 0];
        let t = decode_bc1(&block, true);
        assert_eq!(t[2], [127, 0, 127, 255]);
        assert_eq!(t[3], [0, 0, 0, 0]);
    }

    #[test]
    fn bc3_alpha() {
        let mut block = [0u8; 16];
        block[0] = 255;
        block[1] = 0;
        // texel 0 index 0 (255), texel 1 index 1 (0), texel 2 index 2 (6/7 of 255).
        block[2] = 0b10_001_000;
        let t = decode_bc3(&block);
        assert_eq!((t[0][3], t[1][3], t[2][3]), (255, 0, 218));
    }

    #[test]
    fn decodes_uncompressed() {
        let rgba = decode(PixelFormat::Bgra, 1, 1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(rgba, [3, 2, 1, 4]);
        assert!(decode(PixelFormat::Rgb, 2, 2, &[0; 11]).is_err());
    }

    #[test]
    fn dxt1_rgb_is_opaque_and_decodes_three_color_black_with_full_alpha() {
        assert!(!PixelFormat::Dxt1Rgb.has_alpha());
        assert!(PixelFormat::Dxt1Rgb.is_compressed());
        assert_eq!(PixelFormat::Dxt1Rgb.level_size(256, 256), 32768);
        // c0 <= c1: three-colour mode, index 3 is opaque black [0, 0, 0, 255] (GL_COMPRESSED_RGB_S3TC_DXT1_EXT).
        let block = [0x1f, 0x00, 0x00, 0xf8, 0b1110_0100, 0, 0, 0];
        let rgba = decode(PixelFormat::Dxt1Rgb, 4, 4, &block).unwrap();
        assert_eq!(&rgba[8..12], &[127, 0, 127, 255]);
        assert_eq!(&rgba[12..16], &[0, 0, 0, 255]);
        assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }
}
