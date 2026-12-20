/// The picture's side.
pub const SIDE: usize = 256;

/// A frame (RGBA, rows top first) as the 256 x 256 Screen.tga, through the game's own steps
/// (`save_game_snapshot` with the size 0x100 and the square flag, as DoSaveGameScreenShot calls
/// it): the frame read back as GL_RGB rows bottom first, the width rounded up to a multiple of 4
/// (the columns past the frame are the zeros the game's memset leaves: GL leaves pixels outside
/// the window undefined), turned top first, stretched by box filter, and written
/// by (BGR, rows bottom first, the 18-byte header of type 2). A frame no wider than
/// it is tall leaves the game's stretch sizes unset (stack leftovers): it is squeezed to the square
/// here too.
pub fn screen_tga(rgba: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (width, height) = (width.max(1), height.max(1));
    let viewport = [0, 0, width as i32, height as i32];
    let read = |pw: i32, h: i32| gl_rgb_rows(rgba, width, height, pw as usize, h as usize);
    match save_game_snapshot(Some(b"Screen"), &mut 0, SIDE as i32, true, viewport, || {}, read) {
        Some(s) => s.tga,
        None => {
            let pw = padded_width(width as i32) as usize;
            let mut buffer = gl_rgb_rows(rgba, width, height, pw, height);
            flip_rows(&mut buffer, pw as i32, height as i32, 3);
            let small = resample(&buffer, pw as i32, height as i32, 3, SIDE as i32, SIDE as i32).unwrap_or_default();
            tga_bytes(SIDE as i32, SIDE as i32, 3, &small, true)
        }
    }
}

/// What glReadPixels(0, 0, pw, h, GL_RGB, GL_UNSIGNED_BYTE) gives of an RGBA frame (rows top
/// first): rows bottom first, three bytes a pixel, the columns past the frame 0.
fn gl_rgb_rows(rgba: &[u8], width: usize, height: usize, pw: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; pw * h * 3];
    for y in 0..h.min(height) {
        let row = height - 1 - y;
        for x in 0..pw.min(width) {
            if let Some(p) = rgba.get((row * width + x) * 4..(row * width + x) * 4 + 3) {
                out[(y * pw + x) * 3..][..3].copy_from_slice(p);
            }
        }
    }
    out
}

/// The viewport width the snapshots read: rounded up to a multiple of 4 (the signed remainder:
/// `w + 4 - w % 4` when `w % 4` is not 0).
pub fn padded_width(width: i32) -> i32 {
    let rem = width % 4;
    if rem != 0 { (4 - rem).wrapping_add(width) } else { width }
}

/// : the rows turned over in place
/// through a copy (row y goes to row `height - 1 - y`, a pixel at a time).
pub fn flip_rows(pixels: &mut [u8], width: i32, height: i32, bytes_per_pixel: i32) {
    let (w, h, b) = (width.max(0) as usize, height.max(0) as usize, bytes_per_pixel.max(0) as usize);
    let size = w * h * b;
    if size == 0 || pixels.len() < size {
        return;
    }
    let mut copy = vec![0u8; size];
    for y in 0..h {
        let (from, to) = (y * w * b, (h - 1 - y) * w * b);
        copy[to..to + w * b].copy_from_slice(&pixels[from..from + w * b]);
    }
    pixels[..size].copy_from_slice(&copy);
}

/// : with more than two bytes a pixel
/// the first and third byte of each pixel swapped (RGB to BGR), over `width * height * bpp` bytes
/// in steps of `bpp`.
pub fn swap_red_blue(pixels: &mut [u8], width: i32, height: i32, bytes_per_pixel: i32) {
    if bytes_per_pixel <= 2 {
        return;
    }
    let end = width.wrapping_mul(height).wrapping_mul(bytes_per_pixel);
    let mut i = 0i32;
    while i < end {
        let k = i as usize;
        if k + 2 >= pixels.len() {
            break;
        }
        pixels.swap(k, k + 2);
        i = i.wrapping_add(bytes_per_pixel);
    }
}

/// ImageGetS3TCSize: the bytes of a DXT1 (8 a block) or DXT5 (bpp 4: 16 a block) mip
/// chain down to 1 x 1.
pub fn s3tc_size(mut width: i32, mut height: i32, bytes_per_pixel: i32) -> i32 {
    let mut size = 0i32;
    while width != 0 || height != 0 {
        if width == 0 {
            width = 1;
        }
        if height == 0 {
            height = 1;
        }
        let blocks = ((width + 3) / 4).wrapping_mul((height + 3) / 4);
        size = blocks.wrapping_mul(if bytes_per_pixel == 4 { 16 } else { 8 }).wrapping_add(size);
        width >>= 1;
        height >>= 1;
    }
    size
}

/// : a new block holding a
/// copy of `width * height * bpp` bytes, or of the S3TC chain's size when `compressed`.
pub fn copy_image(pixels: &[u8], width: i32, height: i32, bytes_per_pixel: i32, compressed: bool) -> Vec<u8> {
    let size = if compressed { s3tc_size(width, height, bytes_per_pixel) } else { width.wrapping_mul(height).wrapping_mul(bytes_per_pixel) };
    let size = size.max(0) as usize;
    let mut out = pixels[..size.min(pixels.len())].to_vec();
    out.resize(size, 0);
    out
}

/// : the image
/// stretched to the new size by an area-weighted box filter in whole numbers, the game's loop step
/// for step. Each source pixel counts `new width` units across and each new pixel `width`; down
/// the rows likewise with the heights. A row of sums (`new width * bpp` dwords, zeroed) gathers
/// `byte * share across * share down` while the source and new pixels' shares run down; a
/// finished row of new pixels is `(sum + (width * height) / 2) / (width * height)` (the half a
/// signed division, the sum and the quotient unsigned), its low byte stored. `None`
/// when `new width * new height * bpp` is 0.
pub fn resample(pixels: &[u8], width: i32, height: i32, bytes_per_pixel: i32, new_width: i32, new_height: i32) -> Option<Vec<u8>> {
    let total = new_width.wrapping_mul(new_height).wrapping_mul(bytes_per_pixel);
    if total == 0 {
        return None;
    }
    let bpp = bytes_per_pixel.max(0) as usize;
    let mut out = vec![0u8; total.max(0) as usize];
    let mut sums = vec![0u32; (new_width.max(0) as usize) * bpp];
    let src = |row: i32, col: i32, c: usize| -> u32 {
        let at = (row as i64 * width as i64 + col as i64) * bytes_per_pixel as i64 + c as i64;
        if at < 0 { 0 } else { pixels.get(at as usize).copied().map_or(0, u32::from) }
    };
    let area = width.wrapping_mul(height);
    let (mut row, mut row_left, mut y, mut dest_left) = (0i32, new_height, 0i32, height);
    while y < new_height {
        let share_down = if row_left < dest_left { row_left } else { dest_left };
        let (mut col, mut col_left, mut x, mut across_left) = (0i32, new_width, 0i32, width);
        while x < new_width {
            let take = if col_left < across_left { col_left } else { across_left };
            for c in 0..bpp {
                let s = &mut sums[x as usize * bpp + c];
                *s = src(row, col, c).wrapping_mul(take as u32).wrapping_mul(share_down as u32).wrapping_add(*s);
            }
            if col_left < across_left {
                across_left -= col_left;
                col_left = new_width;
                col += 1;
            } else {
                col_left -= across_left;
                if col_left == 0 {
                    col_left = new_width;
                    col += 1;
                }
                x += 1;
                across_left = width;
            }
        }
        if row_left < dest_left {
            dest_left -= row_left;
            row_left = new_height;
            row += 1;
        } else {
            let half = (area / 2) as u32;
            for x in 0..new_width.max(0) as usize {
                for c in 0..bpp {
                    let q = half.wrapping_add(sums[x * bpp + c]).checked_div(area as u32).unwrap_or(0);
                    let at = (y as usize * new_width as usize + x) * bpp + c;
                    if let Some(o) = out.get_mut(at) {
                        *o = q as u8;
                    }
                }
            }
            row_left -= dest_left;
            if row_left == 0 {
                row_left = new_height;
                row += 1;
            }
            y += 1;
            dest_left = height;
            sums.fill(0);
        }
    }
    Some(out)
}

pub fn tga_bytes(width: i32, height: i32, bytes_per_pixel: i32, pixels: &[u8], flip: bool) -> Vec<u8> {
    let mut out = vec![0u8; 18];
    out[2] = 2;
    out[12..14].copy_from_slice(&(width as u16).to_le_bytes());
    out[14..16].copy_from_slice(&(height as u16).to_le_bytes());
    out[16] = (bytes_per_pixel << 3) as u8;
    let mut copy = copy_image(pixels, width, height, bytes_per_pixel, false);
    if flip {
        flip_rows(&mut copy, width, height, bytes_per_pixel);
    }
    swap_red_blue(&mut copy, width, height, bytes_per_pixel);
    out.extend_from_slice(&copy);
    out
}

/// A snapshot as the engine would write it: the file's name and its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub name: Vec<u8>,
    pub tga: Vec<u8>,
}

/// The file name AurSnapshot and AurSaveGameSnapshot write: the name given, with ".tga" added
/// unless its last four characters are that (any case); with no name or "NULL" (case matters:
/// strcmp), the counter goes up and the name is "snap<counter>.tga".
pub fn snapshot_name(name: Option<&[u8]>, counter: &mut i32) -> Vec<u8> {
    match name {
        Some(n) if n != b"NULL" => {
            let mut out = n.to_vec();
            if !(n.len() > 3 && n[n.len() - 4..].eq_ignore_ascii_case(b".tga")) {
                out.extend_from_slice(b".tga");
            }
            out
        }
        _ => {
            *counter = counter.wrapping_add(1);
            format!("snap{counter}.tga").into_bytes()
        }
    }
}

pub fn aur_snapshot(name: Option<&[u8]>, counter: &mut i32, viewport: [i32; 4], read: impl FnOnce(i32, i32) -> Vec<u8>) -> Snapshot {
    let file = snapshot_name(name, counter);
    let (pw, h) = (padded_width(viewport[2]), viewport[3]);
    let size = pw.wrapping_mul(h).wrapping_mul(3).max(0) as usize;
    let mut buffer = read(pw, h);
    buffer.resize(size, 0);
    flip_rows(&mut buffer, pw, h, 3);
    Snapshot { name: file, tga: tga_bytes(pw, h, 3, &buffer, true) }
}

/// A padded width not over the height leaves the new size unset (the stack's leftovers in the
/// exe): `None`. A stretch to nothing (a new height of 0: `h * size < pw`) gives
/// null block, and the copies after it take 0 bytes from it: the file is the square of 0x7f.
pub fn save_game_snapshot(
    name: Option<&[u8]>,
    counter: &mut i32,
    size: i32,
    square: bool,
    viewport: [i32; 4],
    draw: impl FnOnce(),
    read: impl FnOnce(i32, i32) -> Vec<u8>,
) -> Option<Snapshot> {
    let file = snapshot_name(name, counter);
    let (pw, h) = (padded_width(viewport[2]), viewport[3]);
    let (new_w, new_h) = if pw > h {
        if square { (size, size) } else { (size, (f64::from(h) * f64::from(size) / f64::from(pw)) as i32) }
    } else {
        return None;
    };
    draw();
    let total = pw.wrapping_mul(h).wrapping_mul(3).max(0) as usize;
    let mut buffer = read(pw, h);
    buffer.resize(total, 0);
    flip_rows(&mut buffer, pw, h, 3);
    // A stretch to nothing is the game's null block: the copies after it take 0 bytes from it.
    let small = resample(&buffer, pw, h, 3, new_w, new_h).unwrap_or_default();
    let tga = if square {
        tga_bytes(new_w, new_h, 3, &small, true)
    } else {
        let side = new_w.max(new_h);
        let mut sq = vec![0x7fu8; side.wrapping_mul(side).wrapping_mul(3).max(0) as usize];
        let n = (new_w.wrapping_mul(new_h).wrapping_mul(3).max(0) as usize).min(sq.len()).min(small.len());
        sq[..n].copy_from_slice(&small[..n]);
        tga_bytes(side, side, 3, &sq, true)
    };
    Some(Snapshot { name: file, tga })
}

/// An uncompressed TGA (types 2, 24 or 32 bits) or run-length one (type 10) as RGBA rows top
/// first; None for anything else.
pub fn read_tga(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if data.len() < 18 {
        return None;
    }
    let (id_len, map_type, kind) = (data[0] as usize, data[1], data[2]);
    let (w, h) = (u16::from_le_bytes([data[12], data[13]]) as usize, u16::from_le_bytes([data[14], data[15]]) as usize);
    let (bits, descriptor) = (data[16] as usize, data[17]);
    if map_type != 0 || !(kind == 2 || kind == 10) || !(bits == 24 || bits == 32) || w == 0 || h == 0 {
        return None;
    }
    let bytes = bits / 8;
    let mut at = 18 + id_len;
    let mut pixels = Vec::with_capacity(w * h * bytes);
    if kind == 2 {
        pixels.extend_from_slice(data.get(at..at + w * h * bytes)?);
    } else {
        while pixels.len() < w * h * bytes {
            let head = *data.get(at)?;
            at += 1;
            let count = (head & 0x7f) as usize + 1;
            if head & 0x80 != 0 {
                let px = data.get(at..at + bytes)?;
                at += bytes;
                for _ in 0..count {
                    pixels.extend_from_slice(px);
                }
            } else {
                pixels.extend_from_slice(data.get(at..at + count * bytes)?);
                at += count * bytes;
            }
        }
        pixels.truncate(w * h * bytes);
    }
    let top_first = descriptor & 0x20 != 0;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = if top_first { y } else { h - 1 - y };
        for x in 0..w {
            let p = &pixels[(row * w + x) * bytes..][..bytes];
            rgba.extend_from_slice(&[p[2], p[1], p[0], if bytes == 4 { p[3] } else { 255 }]);
        }
    }
    Some((w as u32, h as u32, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_becomes_the_saves_square_picture_and_reads_back() {
        // 4 x 2 frame: the top row red, the bottom row blue.
        let mut rgba = Vec::new();
        for y in 0..2 {
            for _ in 0..4 {
                rgba.extend_from_slice(if y == 0 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        let tga = screen_tga(&rgba, 4, 2);
        assert_eq!(tga.len(), 18 + 256 * 256 * 3);
        assert_eq!(&tga[..3], &[0, 0, 2]);
        let (w, h, back) = read_tga(&tga).expect("reads");
        assert_eq!((w, h), (256, 256));
        assert_eq!(&back[..4], &[255, 0, 0, 255], "the top-left pixel is red");
        assert_eq!(&back[(255 * 256) * 4..][..4], &[0, 0, 255, 255], "the bottom-left pixel is blue");
    }
}
