//! Bink 1 video (revisions 'c' to 'k'; KOTOR II's movies are all 'i').
//!
//! A frame is three planes (Y, then Cr, then Cb from revision 'h'; an alpha plane first when
//! the header says so), each 8x8 blocks in rows. A plane starts with the Huffman trees of its
//! nine bundles; each block row then tops up every bundle that has run dry (a count, then the
//! values, Huffman-coded or one repeated value), and each block takes what its type needs from
//! them. The block types: skip (the last frame's block), a 16x16 block (one of run, intra,
//! fill, pattern or raw at half resolution, doubled), motion (the last frame's block moved),
//! run (runs of colours along one of 16 scan patterns), residue (motion plus a coded
//! difference), intra (a DCT block), fill (one colour), inter (motion plus a DCT difference),
//! pattern (two colours and an 8x8 bit mask) and raw (64 colours). Planes end on a 32-bit
//! boundary; from revision 'i' a 32-bit word comes before the first plane.
//!
//! The frame is decoded into a fresh buffer while the last frame is read for the skip, motion,
//! residue and inter blocks (the first frame reads itself, as open decoders do). The sums of
//! the IDCT and the residue wrap at 8 bits, as the reference decoders' byte arithmetic does.

use crate::bits::Bits;
use crate::container::{Error, Header};
use crate::huffman::Tree;
use crate::tables::{INTER_QUANT, INTRA_QUANT, PATTERNS, SCAN};

const BLOCK_TYPES: usize = 0;
const SUB_BLOCK_TYPES: usize = 1;
const COLORS: usize = 2;
const PATTERN: usize = 3;
const X_OFF: usize = 4;
const Y_OFF: usize = 5;
const INTRA_DC: usize = 6;
const INTER_DC: usize = 7;
const RUN: usize = 8;
const BUNDLES: usize = 9;

const SKIP_BLOCK: u8 = 0;
const SCALED_BLOCK: u8 = 1;
const MOTION_BLOCK: u8 = 2;
const RUN_BLOCK: u8 = 3;
const RESIDUE_BLOCK: u8 = 4;
const INTRA_BLOCK: u8 = 5;
const FILL_BLOCK: u8 = 6;
const INTER_BLOCK: u8 = 7;
const PATTERN_BLOCK: u8 = 8;
const RAW_BLOCK: u8 = 9;

/// The block-type bundle's run lengths (Huffman values 12 to 15 repeat the last type).
const RLE_LENS: [usize; 4] = [4, 8, 12, 32];

/// Bits in the first DC value of a bundle's chunk.
const DC_START_BITS: u32 = 11;

fn corrupt(what: impl Into<String>) -> Error {
    Error::Corrupt(what.into())
}

/// floor(log2(x)) for x >= 1.
fn log2(x: u32) -> u32 {
    31 - x.max(1).leading_zeros()
}

/// One kind of value the blocks draw on, decoded a chunk at a time.
#[derive(Clone, Debug)]
struct Bundle {
    /// Bits in a chunk's count.
    len: u32,
    tree: Tree,
    /// The values as the reference decoders store them: bytes (the motion values as signed
    /// bytes) for most, 16-bit for the two DC bundles. Grown lazily up to `max_len` so a tiny
    /// corrupt header with huge dimensions cannot trigger a multi-hundred-MB allocation.
    data: Vec<i16>,
    max_len: usize,
    /// Where the next chunk goes; None once a zero count ended the bundle for this plane.
    dec: Option<usize>,
    /// The next value a block takes.
    ptr: usize,
}

impl Bundle {
    fn new(max_len: usize) -> Bundle {
        Bundle { len: 0, tree: Tree::default(), data: Vec::new(), max_len, dec: Some(0), ptr: 0 }
    }

    fn ensure_len(&mut self, end: usize) -> bool {
        if end > self.max_len {
            return false;
        }
        if end > self.data.len() {
            self.data.resize(end, 0);
        }
        true
    }

    /// The next chunk's count, when the bundle needs one (it is empty and hasn't ended).
    fn count(&mut self, b: &mut Bits) -> Option<usize> {
        let dec = self.dec?;
        if dec > self.ptr {
            return None;
        }
        let t = b.read(self.len) as usize;
        if t == 0 {
            self.dec = None;
            return None;
        }
        Some(t)
    }

    #[inline]
    fn take(&mut self) -> i16 {
        // Past what was decoded the buffer's old contents come out, as in the reference
        // decoders (a corrupt stream); past the buffer, zero.
        let v = self.data.get(self.ptr).copied().unwrap_or(0);
        self.ptr += 1;
        v
    }

    #[inline]
    fn byte(&mut self) -> u8 {
        self.take() as u8
    }

    #[inline]
    fn signed_byte(&mut self) -> i32 {
        self.take() as u8 as i8 as i32
    }
}

/// One plane of a frame: `width` x `height` pixels inside a buffer of whole blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plane {
    pub width: usize,
    pub height: usize,
    /// Bytes from one row to the next.
    pub stride: usize,
    /// Rows in the buffer (whole 16-pixel blocks).
    pub rows: usize,
    pub data: Vec<u8>,
}

impl Plane {
    fn new(width: usize, height: usize, block_cols: usize, block_rows: usize) -> Plane {
        // Whole 16x16 blocks fit: a scaled block in the last column or row of an odd count
        // writes past the 8x8 grid (into the padding, as the reference decoders' frames have).
        let stride = (block_cols * 8).next_multiple_of(16);
        let rows = (block_rows * 8).next_multiple_of(16);
        Plane { width, height, stride, rows, data: vec![0; stride * rows] }
    }

    /// Row `y`'s visible pixels.
    pub fn row(&self, y: usize) -> &[u8] {
        &self.data[y * self.stride..y * self.stride + self.width]
    }

    /// The visible pixels, rows packed.
    pub fn packed(&self) -> Vec<u8> {
        (0..self.height).flat_map(|y| self.row(y).iter().copied()).collect()
    }
}

/// A decoded frame: Y, Cb (U), Cr (V) and, with an alpha plane, A; the chroma planes are half
/// size (4:2:0).
#[derive(Clone, Debug)]
pub struct Frame {
    pub planes: Vec<Plane>,
}

impl Frame {
    fn new(width: usize, height: usize, alpha: bool) -> Frame {
        let (bw, bh) = (width.div_ceil(8), height.div_ceil(8));
        let (cw, ch) = (width.div_ceil(16), height.div_ceil(16));
        let mut planes = vec![
            Plane::new(width, height, bw, bh),
            Plane::new(width.div_ceil(2), height.div_ceil(2), cw, ch),
            Plane::new(width.div_ceil(2), height.div_ceil(2), cw, ch),
        ];
        if alpha {
            planes.push(Plane::new(width, height, bw, bh));
        }
        Frame { planes }
    }

    pub fn y(&self) -> &Plane {
        &self.planes[0]
    }

    pub fn u(&self) -> &Plane {
        &self.planes[1]
    }

    pub fn v(&self) -> &Plane {
        &self.planes[2]
    }

    pub fn alpha(&self) -> Option<&Plane> {
        self.planes.get(3)
    }

    /// Allocates an empty frame buffer matching `header` dimensions and alpha layout.
    pub fn empty_for(header: &Header) -> Frame {
        Frame::new(header.width as usize, header.height as usize, header.has_alpha())
    }

    /// Copies all visible plane rows from `self` into `dst`, reusing `dst`'s plane
    /// allocations when dimensions and plane count already match.
    pub fn copy_into(&self, dst: &mut Frame) {
        if dst.planes.len() != self.planes.len()
            || dst
                .planes
                .iter()
                .zip(&self.planes)
                .any(|(d, s)| d.width != s.width || d.height != s.height || d.stride != s.stride || d.data.len() != s.data.len())
        {
            dst.planes = self.planes.clone();
            return;
        }
        for (d, s) in dst.planes.iter_mut().zip(&self.planes) {
            let bytes = s.stride * s.height;
            d.data[..bytes].copy_from_slice(&s.data[..bytes]);
        }
    }
}

/// What a decoder has seen, for the commands and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub frames: u32,
    /// Frames that failed (the last good frame stays up).
    pub errors: u32,
    /// Frames whose packet ran out before the last plane (the planes not coded keep the
    /// last frame's).
    pub short: u32,
    /// Blocks by type (0..10).
    pub blocks: [u64; 10],
}

pub struct VideoDecoder {
    width: usize,
    height: usize,
    revision: u8,
    swap_planes: bool,
    /// The frame being decoded and the last one.
    cur: Frame,
    last: Frame,
    /// Whether `last` holds a frame yet (the first frame reads itself).
    has_last: bool,
    bundles: [Bundle; BUNDLES],
    col_high: [Tree; 16],
    col_last: u8,
    pub stats: Stats,
}

impl VideoDecoder {
    pub fn new(header: &Header) -> Result<VideoDecoder, Error> {
        VideoDecoder::with(header.width as usize, header.height as usize, header.revision, header.has_alpha())
    }

    pub fn with(width: usize, height: usize, revision: u8, alpha: bool) -> Result<VideoDecoder, Error> {
        if !(b'c'..=b'k').contains(&revision) {
            return Err(Error::Unsupported(format!("video revision '{}'", revision as char)));
        }
        if width == 0 || height == 0 || width > 7680 || height > 4800 {
            return Err(corrupt(format!("invalid frame dimensions {width}x{height}")));
        }
        let blocks = width.div_ceil(8).checked_mul(height.div_ceil(8)).ok_or_else(|| corrupt("dimensions overflow"))?;
        let bundles = std::array::from_fn(|i| {
            let cap = blocks.saturating_mul(if i == INTRA_DC || i == INTER_DC { 32 } else { 64 });
            Bundle::new(cap)
        });
        Ok(VideoDecoder {
            width,
            height,
            revision,
            swap_planes: revision >= b'h',
            cur: Frame::new(width, height, alpha),
            last: Frame::new(width, height, alpha),
            has_last: false,
            bundles,
            col_high: [Tree::default(); 16],
            col_last: 0,
            stats: Stats::default(),
        })
    }

    /// The last frame decoded (black before the first).
    pub fn frame(&self) -> &Frame {
        &self.last
    }

    /// Back to before the first frame (to play from the start again).
    pub fn reset(&mut self) {
        let alpha = self.last.planes.len() == 4;
        self.cur = Frame::new(self.width, self.height, alpha);
        self.last = Frame::new(self.width, self.height, alpha);
        self.has_last = false;
    }

    /// Decodes one frame's video packet. On an error the last frame stays the frame.
    pub fn decode(&mut self, packet: &[u8]) -> Result<(), Error> {
        let mut b = Bits::new(packet);
        let total = packet.len().saturating_mul(8);
        let alpha = self.cur.planes.len() == 4;
        let result = (|| {
            if alpha {
                if self.revision >= b'i' {
                    b.skip(32);
                }
                self.decode_plane(&mut b, 3, false)?;
            }
            if self.revision >= b'i' {
                b.skip(32);
            }
            for plane in 0..3 {
                let index = if plane == 0 || !self.swap_planes { plane } else { plane ^ 3 };
                self.decode_plane(&mut b, index, plane != 0)?;
                if b.position() >= total && plane < 2 {
                    // Nothing left for the other planes: they keep the last frame's.
                    self.stats.short += 1;
                    for rest in plane + 1..3 {
                        let index = if !self.swap_planes { rest } else { rest ^ 3 };
                        self.cur.planes[index].data.copy_from_slice(&self.last.planes[index].data);
                    }
                    break;
                }
            }
            Ok(())
        })();
        self.stats.frames += 1;
        match result {
            Ok(()) => {
                std::mem::swap(&mut self.cur, &mut self.last);
                self.has_last = true;
                Ok(())
            }
            Err(e) => {
                self.stats.errors += 1;
                Err(e)
            }
        }
    }

    fn init_lengths(&mut self, width: usize, bw: usize) {
        let width = width.next_multiple_of(8) as u32;
        let bw = bw as u32;
        let per_row = log2((width >> 3) + 511) + 1;
        self.bundles[BLOCK_TYPES].len = per_row;
        self.bundles[SUB_BLOCK_TYPES].len = log2((width >> 4) + 511) + 1;
        self.bundles[COLORS].len = log2(bw * 64 + 511) + 1;
        self.bundles[INTRA_DC].len = per_row;
        self.bundles[INTER_DC].len = per_row;
        self.bundles[X_OFF].len = per_row;
        self.bundles[Y_OFF].len = per_row;
        self.bundles[PATTERN].len = log2((bw << 3) + 511) + 1;
        self.bundles[RUN].len = log2(bw * 48 + 511) + 1;
    }

    fn read_bundle_trees(&mut self, b: &mut Bits) -> Result<(), Error> {
        for i in 0..BUNDLES {
            if i == COLORS {
                for t in 0..16 {
                    self.col_high[t] = Tree::read(b).ok_or_else(|| corrupt("colour trees past the packet"))?;
                }
                self.col_last = 0;
            }
            if i != INTRA_DC && i != INTER_DC {
                self.bundles[i].tree = Tree::read(b).ok_or_else(|| corrupt("bundle trees past the packet"))?;
            }
            self.bundles[i].dec = Some(0);
            self.bundles[i].ptr = 0;
        }
        Ok(())
    }

    fn read_runs(&mut self, b: &mut Bits) -> Result<(), Error> {
        let bundle = &mut self.bundles[RUN];
        let Some(t) = bundle.count(b) else { return Ok(()) };
        let dec = bundle.dec.unwrap_or(0);
        let end = dec.saturating_add(t);
        if b.left() < 1 {
            return Err(corrupt("run values past the packet"));
        }
        if !bundle.ensure_len(end) {
            return Err(corrupt("run values past the bundle"));
        }
        if b.bit() {
            let v = b.read(4) as i16;
            bundle.data[dec..end].fill(v);
        } else {
            for i in dec..end {
                bundle.data[i] = bundle.tree.get(b) as i16;
            }
        }
        bundle.dec = Some(end);
        Ok(())
    }

    fn read_motion_values(&mut self, b: &mut Bits, which: usize) -> Result<(), Error> {
        let bundle = &mut self.bundles[which];
        let Some(t) = bundle.count(b) else { return Ok(()) };
        let dec = bundle.dec.unwrap_or(0);
        let end = dec.saturating_add(t);
        if b.left() < 1 {
            return Err(corrupt("motion values past the packet"));
        }
        if !bundle.ensure_len(end) {
            return Err(corrupt("motion values past the bundle"));
        }
        let signed = |b: &mut Bits, v: i32| if v != 0 && b.bit() { -v } else { v };
        if b.bit() {
            let v = b.read(4) as i32;
            let v = signed(b, v);
            bundle.data[dec..end].fill(v as i8 as u8 as i16);
        } else {
            for i in dec..end {
                let v = bundle.tree.get(b) as i32;
                let v = signed(b, v);
                bundle.data[i] = v as i8 as u8 as i16;
            }
        }
        bundle.dec = Some(end);
        Ok(())
    }

    fn read_block_types(&mut self, b: &mut Bits, which: usize) -> Result<(), Error> {
        let revision = self.revision;
        let bundle = &mut self.bundles[which];
        let Some(mut t) = bundle.count(b) else { return Ok(()) };
        if revision == b'k' {
            t ^= 0xbb;
            if t == 0 {
                bundle.dec = None;
                return Ok(());
            }
        }
        let dec = bundle.dec.unwrap_or(0);
        let end = dec.saturating_add(t);
        if b.left() < 1 {
            return Err(corrupt("block types past the packet"));
        }
        if !bundle.ensure_len(end) {
            return Err(corrupt("block types past the bundle"));
        }
        if b.bit() {
            let v = b.read(4) as i16;
            bundle.data[dec..end].fill(v);
            bundle.dec = Some(end);
        } else {
            let (mut at, mut last) = (dec, 0i16);
            while at < end {
                let v = bundle.tree.get(b);
                if v < 12 {
                    last = v as i16;
                    bundle.data[at] = last;
                    at += 1;
                } else {
                    let run = RLE_LENS[v as usize - 12];
                    if end - at < run {
                        return Err(corrupt("a block type run past the chunk"));
                    }
                    bundle.data[at..at + run].fill(last);
                    at += run;
                }
            }
            bundle.dec = Some(at);
        }
        Ok(())
    }

    fn read_patterns(&mut self, b: &mut Bits) -> Result<(), Error> {
        let bundle = &mut self.bundles[PATTERN];
        let Some(t) = bundle.count(b) else { return Ok(()) };
        let dec = bundle.dec.unwrap_or(0);
        let end = dec.saturating_add(t);
        if end > bundle.max_len {
            return Err(corrupt("patterns past the bundle"));
        }
        if b.left() < 2 {
            return Err(corrupt("patterns past the packet"));
        }
        bundle.ensure_len(end);
        for i in dec..end {
            if b.left() < 2 {
                return Err(corrupt("patterns past the packet"));
            }
            let lo = bundle.tree.get(b) as i16;
            let hi = bundle.tree.get(b) as i16;
            bundle.data[i] = lo | hi << 4;
        }
        bundle.dec = Some(end);
        Ok(())
    }

    fn read_colors(&mut self, b: &mut Bits) -> Result<(), Error> {
        let old = self.revision < b'i';
        let bundle = &mut self.bundles[COLORS];
        let Some(t) = bundle.count(b) else { return Ok(()) };
        let dec = bundle.dec.unwrap_or(0);
        let end = dec.saturating_add(t);
        if b.left() < 1 {
            return Err(corrupt("colours past the packet"));
        }
        if !bundle.ensure_len(end) {
            return Err(corrupt("colours past the bundle"));
        }
        let col_high = &self.col_high;
        let col_last = &mut self.col_last;
        let mut color = |b: &mut Bits| {
            *col_last = col_high[*col_last as usize].get(b);
            let mut v = (*col_last as i32) << 4 | bundle.tree.get(b) as i32;
            if old {
                // Before 'i' a colour is a sign and magnitude around 128.
                let sign = (v as u8 as i8 as i32) >> 7;
                v = (((v & 0x7f) ^ sign) - sign) + 0x80;
            }
            v as u8 as i16
        };
        if b.bit() {
            let v = color(b);
            bundle.data[dec..end].fill(v);
        } else {
            for i in dec..end {
                if b.left() < 2 {
                    return Err(corrupt("colours past the packet"));
                }
                bundle.data[i] = color(b);
            }
        }
        bundle.dec = Some(end);
        Ok(())
    }

    fn read_dcs(&mut self, b: &mut Bits, which: usize, signed: bool) -> Result<(), Error> {
        let bundle = &mut self.bundles[which];
        let Some(len) = bundle.count(b) else { return Ok(()) };
        let first_bits = DC_START_BITS - signed as u32;
        if b.left() < first_bits as isize {
            return Err(corrupt("DC values past the packet"));
        }
        let mut at = bundle.dec.unwrap_or(0);
        let needed = at.saturating_add(len);
        if !bundle.ensure_len(needed) {
            return Err(corrupt("DC values past the bundle"));
        }
        let end = bundle.max_len;
        let mut v = b.read(first_bits) as i32;
        if v != 0 && signed && b.bit() {
            v = -v;
        }
        if at >= end {
            return Err(corrupt("DC values past the bundle"));
        }
        bundle.data[at] = v as i16;
        at += 1;
        let len = len - 1;
        let mut i = 0;
        while i < len {
            let len2 = (len - i).min(8);
            if end - at < len2 {
                return Err(corrupt("DC values past the bundle"));
            }
            let bsize = b.read(4);
            if bsize != 0 {
                for _ in 0..len2 {
                    let mut v2 = b.read(bsize) as i32;
                    if v2 != 0 && b.bit() {
                        v2 = -v2;
                    }
                    v += v2;
                    bundle.data[at] = v as i16;
                    at += 1;
                    if !(-32768..=32767).contains(&v) {
                        return Err(corrupt(format!("DC value {v} out of range")));
                    }
                }
            } else {
                bundle.data[at..at + len2].fill(v as i16);
                at += len2;
            }
            i += 8;
        }
        bundle.dec = Some(at);
        Ok(())
    }

    fn decode_plane(&mut self, b: &mut Bits, index: usize, chroma: bool) -> Result<(), Error> {
        let shift = chroma as usize;
        let (bw, bh) = if chroma { (self.width.div_ceil(16), self.height.div_ceil(16)) } else { (self.width.div_ceil(8), self.height.div_ceil(8)) };
        let width = self.width >> shift;
        let height = self.height >> shift;
        // The planes are taken out so the bundles can be borrowed alongside.
        let mut dst = std::mem::take(&mut self.cur.planes[index].data);
        let last = std::mem::take(&mut self.last.planes[index].data);
        let stride = self.cur.planes[index].stride;
        let rows = self.cur.planes[index].rows;
        let result = (|| {
            if self.revision == b'k' && b.bit() {
                let fill = b.read(8) as u8;
                for y in 0..height {
                    dst[y * stride..y * stride + width].fill(fill);
                }
                return Ok(());
            }
            self.init_lengths(width.max(8), bw);
            self.read_bundle_trees(b)?;
            let prev: Option<&[u8]> = if self.has_last { Some(&last) } else { None };
            // A move may reach any block's top-left corner of the last frame.
            let ref_end = ((bw - 1) + stride * (bh - 1)) * 8;
            let mut blocks = [0u64; 10];
            for by in 0..bh {
                self.read_block_types(b, BLOCK_TYPES)?;
                self.read_block_types(b, SUB_BLOCK_TYPES)?;
                self.read_colors(b)?;
                self.read_patterns(b)?;
                self.read_motion_values(b, X_OFF)?;
                self.read_motion_values(b, Y_OFF)?;
                self.read_dcs(b, INTRA_DC, false)?;
                self.read_dcs(b, INTER_DC, true)?;
                self.read_runs(b)?;
                let mut bx = 0;
                while bx < bw {
                    let at = by * 8 * stride + bx * 8;
                    let blk = self.bundles[BLOCK_TYPES].byte();
                    // On an odd row a 16x16 block is the lower half of the one above.
                    if by & 1 == 1 && blk == SCALED_BLOCK {
                        bx += 2;
                        continue;
                    }
                    if let Some(n) = blocks.get_mut(blk as usize) {
                        *n += 1;
                    }
                    // The block a move starts from (in the last frame, or this one at first).
                    let moved = |bundles: &mut [Bundle; BUNDLES]| -> Result<usize, Error> {
                        let x = bundles[X_OFF].signed_byte();
                        let y = bundles[Y_OFF].signed_byte();
                        let r = at as isize + x as isize + y as isize * stride as isize;
                        if r < 0 || r as usize > ref_end {
                            return Err(corrupt(format!("a move out of the frame at {}, {}", bx as isize * 8 + x as isize, by as isize * 8 + y as isize)));
                        }
                        Ok(r as usize)
                    };
                    match blk {
                        SKIP_BLOCK => {
                            if let Some(prev) = prev {
                                copy8(&mut dst, at, prev, at, stride);
                            }
                        }
                        SCALED_BLOCK => {
                            if bx * 8 + 16 > stride || by * 8 + 16 > rows {
                                return Err(corrupt(format!("16x16 block out of plane at ({bx}, {by})")));
                            }
                            let mut ublock = [0u8; 64];
                            let sub = self.bundles[SUB_BLOCK_TYPES].byte();
                            match sub {
                                RUN_BLOCK => {
                                    if b.left() < 4 {
                                        return Err(corrupt("a run block past the packet"));
                                    }
                                    let scan = &PATTERNS[b.read(4) as usize];
                                    self.runs(b, scan, |i, v| ublock[i] = v)?;
                                }
                                INTRA_BLOCK => {
                                    let mut coeffs = [0i32; 64];
                                    coeffs[0] = self.bundles[INTRA_DC].take() as i32;
                                    read_dct_coeffs(b, &mut coeffs, &INTRA_QUANT)?;
                                    idct_put(&mut ublock, 0, 8, &mut coeffs);
                                }
                                FILL_BLOCK => {
                                    let v = self.bundles[COLORS].byte();
                                    for y in 0..16 {
                                        dst[at + y * stride..at + y * stride + 16].fill(v);
                                    }
                                }
                                PATTERN_BLOCK => {
                                    let col = [self.bundles[COLORS].byte(), self.bundles[COLORS].byte()];
                                    for j in 0..8 {
                                        let mut v = self.bundles[PATTERN].byte();
                                        for i in 0..8 {
                                            ublock[i + j * 8] = col[(v & 1) as usize];
                                            v >>= 1;
                                        }
                                    }
                                }
                                RAW_BLOCK => {
                                    for p in ublock.iter_mut() {
                                        *p = self.bundles[COLORS].byte();
                                    }
                                }
                                other => return Err(corrupt(format!("16x16 block type {other}"))),
                            }
                            if sub != FILL_BLOCK {
                                for y in 0..8 {
                                    for x in 0..8 {
                                        let v = ublock[y * 8 + x];
                                        let o = at + y * 2 * stride + x * 2;
                                        dst[o] = v;
                                        dst[o + 1] = v;
                                        dst[o + stride] = v;
                                        dst[o + stride + 1] = v;
                                    }
                                }
                            }
                            bx += 1;
                        }
                        MOTION_BLOCK => {
                            let r = moved(&mut self.bundles)?;
                            copy8_from(&mut dst, at, prev, r, stride);
                        }
                        RUN_BLOCK => {
                            let scan = &PATTERNS[b.read(4) as usize];
                            self.runs(b, scan, |i, v| dst[at + (i & 7) + (i >> 3) * stride] = v)?;
                        }
                        RESIDUE_BLOCK => {
                            let r = moved(&mut self.bundles)?;
                            copy8_from(&mut dst, at, prev, r, stride);
                            let mut block = [0i16; 64];
                            let masks = b.read(7) as i32;
                            read_residue(b, &mut block, masks);
                            for y in 0..8 {
                                for x in 0..8 {
                                    let o = at + y * stride + x;
                                    dst[o] = dst[o].wrapping_add(block[y * 8 + x] as u8);
                                }
                            }
                        }
                        INTRA_BLOCK => {
                            let mut coeffs = [0i32; 64];
                            coeffs[0] = self.bundles[INTRA_DC].take() as i32;
                            read_dct_coeffs(b, &mut coeffs, &INTRA_QUANT)?;
                            idct_put(&mut dst, at, stride, &mut coeffs);
                        }
                        FILL_BLOCK => {
                            let v = self.bundles[COLORS].byte();
                            for y in 0..8 {
                                dst[at + y * stride..at + y * stride + 8].fill(v);
                            }
                        }
                        INTER_BLOCK => {
                            let r = moved(&mut self.bundles)?;
                            copy8_from(&mut dst, at, prev, r, stride);
                            let mut coeffs = [0i32; 64];
                            coeffs[0] = self.bundles[INTER_DC].take() as i32;
                            read_dct_coeffs(b, &mut coeffs, &INTER_QUANT)?;
                            idct_add(&mut dst, at, stride, &mut coeffs);
                        }
                        PATTERN_BLOCK => {
                            let col = [self.bundles[COLORS].byte(), self.bundles[COLORS].byte()];
                            for i in 0..8 {
                                let mut v = self.bundles[PATTERN].byte();
                                for j in 0..8 {
                                    dst[at + i * stride + j] = col[(v & 1) as usize];
                                    v >>= 1;
                                }
                            }
                        }
                        RAW_BLOCK => {
                            for y in 0..8 {
                                for x in 0..8 {
                                    dst[at + y * stride + x] = self.bundles[COLORS].byte();
                                }
                            }
                        }
                        other => return Err(corrupt(format!("block type {other}"))),
                    }
                    bx += 1;
                }
            }
            for (n, m) in self.stats.blocks.iter_mut().zip(blocks) {
                *n += m;
            }
            Ok(())
        })();
        self.cur.planes[index].data = dst;
        self.last.planes[index].data = last;
        result?;
        b.align32();
        Ok(())
    }

    /// A run block's runs along `scan`: a run length - 1 from the run bundle, then one bit:
    /// one colour for the whole run, or a colour each.
    fn runs(&mut self, b: &mut Bits, scan: &[u8; 64], mut put: impl FnMut(usize, u8)) -> Result<(), Error> {
        let mut i = 0usize;
        let mut s = 0usize;
        loop {
            let run = self.bundles[RUN].byte() as usize + 1;
            i += run;
            if i > 64 {
                return Err(corrupt("a run past the block"));
            }
            if b.bit() {
                let v = self.bundles[COLORS].byte();
                for _ in 0..run {
                    put(scan[s] as usize, v);
                    s += 1;
                }
            } else {
                for _ in 0..run {
                    let v = self.bundles[COLORS].byte();
                    put(scan[s] as usize, v);
                    s += 1;
                }
            }
            if i >= 63 {
                break;
            }
        }
        if i == 63 {
            let v = self.bundles[COLORS].byte();
            put(scan[s] as usize, v);
        }
        Ok(())
    }
}

/// An 8x8 block copied within one plane buffer layout.
fn copy8(dst: &mut [u8], at: usize, src: &[u8], from: usize, stride: usize) {
    for y in 0..8 {
        dst[at + y * stride..at + y * stride + 8].copy_from_slice(&src[from + y * stride..from + y * stride + 8]);
    }
}

/// A moved block: from the last frame, or from this frame itself before there is one.
fn copy8_from(dst: &mut [u8], at: usize, prev: Option<&[u8]>, from: usize, stride: usize) {
    match prev {
        Some(prev) => copy8(dst, at, prev, from, stride),
        None => {
            for y in 0..8 {
                dst.copy_within(from + y * stride..from + y * stride + 8, at + y * stride);
            }
        }
    }
}

/// A DCT block's coefficients after the DC: a bit-plane coding over a list of coefficient
/// groups, from the top bit plane down; then the quantiser index; then dequantised.
fn read_dct_coeffs(b: &mut Bits, block: &mut [i32; 64], quant: &[[u32; 64]; 16]) -> Result<(), Error> {
    if b.left() < 4 {
        return Err(corrupt("DCT coefficients past the packet"));
    }
    let mut coef_list = [0i32; 128];
    let mut mode_list = [0u8; 128];
    let mut coef_idx = [0u8; 64];
    let mut coef_count = 0usize;
    let (mut list_start, mut list_end) = (64usize, 64usize);
    for (c, m) in [(4, 0), (24, 0), (44, 0), (1, 3), (2, 3), (3, 3)] {
        coef_list[list_end] = c;
        mode_list[list_end] = m;
        list_end += 1;
    }
    let value = |b: &mut Bits, bits: i32| -> i32 {
        if bits == 0 {
            1 - ((b.read(1) as i32) << 1)
        } else {
            let t = b.read(bits as u32) as i32 | 1 << bits;
            if b.bit() { -t } else { t }
        }
    };
    let mut bits = b.read(4) as i32 - 1;
    while bits >= 0 {
        let mut pos = list_start;
        while pos < list_end {
            if (mode_list[pos] as i32 | coef_list[pos]) == 0 || !b.bit() {
                pos += 1;
                continue;
            }
            let mut ccoef = coef_list[pos];
            let mode = mode_list[pos];
            match mode {
                0 | 2 => {
                    if mode == 0 {
                        coef_list[pos] = ccoef + 4;
                        mode_list[pos] = 1;
                    } else {
                        coef_list[pos] = 0;
                        mode_list[pos] = 0;
                        pos += 1;
                    }
                    for _ in 0..4 {
                        if b.bit() {
                            if list_start == 0 {
                                return Err(corrupt("DCT coefficient lists overflowed"));
                            }
                            list_start -= 1;
                            coef_list[list_start] = ccoef;
                            mode_list[list_start] = 3;
                        } else {
                            let t = value(b, bits);
                            let c = (ccoef & 63) as usize;
                            block[SCAN[c] as usize] = t;
                            coef_idx[coef_count & 63] = c as u8;
                            coef_count += 1;
                        }
                        ccoef += 1;
                    }
                }
                1 => {
                    mode_list[pos] = 2;
                    for _ in 0..3 {
                        ccoef += 4;
                        coef_list[list_end] = ccoef;
                        mode_list[list_end] = 2;
                        list_end += 1;
                    }
                }
                _ => {
                    let t = value(b, bits);
                    let c = (ccoef & 63) as usize;
                    block[SCAN[c] as usize] = t;
                    coef_idx[coef_count & 63] = c as u8;
                    coef_count += 1;
                    coef_list[pos] = 0;
                    mode_list[pos] = 0;
                    pos += 1;
                }
            }
        }
        bits -= 1;
    }
    let q = &quant[b.read(4) as usize];
    let dq = |v: i32, q: u32| ((v as u32).wrapping_mul(q) as i32) >> 11;
    block[0] = dq(block[0], q[0]);
    for &c in &coef_idx[..coef_count.min(64)] {
        let at = SCAN[c as usize] as usize;
        block[at] = dq(block[at], q[c as usize]);
    }
    Ok(())
}

/// A residue block: bit planes from a 3-bit top down to 1, each first refining the
/// coefficients already found (a bit each: grow away from zero by the plane's value), then
/// finding new ones the way the DCT's coefficient lists do; `masks` bounds the values coded.
fn read_residue(b: &mut Bits, block: &mut [i16; 64], mut masks: i32) {
    let mut coef_list = [0i32; 128];
    let mut mode_list = [0u8; 128];
    let mut nz = [0u8; 64];
    let mut nz_count = 0usize;
    let (mut list_start, mut list_end) = (64usize, 64usize);
    for (c, m) in [(4, 0), (24, 0), (44, 0), (0, 2)] {
        coef_list[list_end] = c;
        mode_list[list_end] = m;
        list_end += 1;
    }
    let mut mask = 1i32 << b.read(3);
    while mask != 0 {
        for &at in &nz[..nz_count] {
            if !b.bit() {
                continue;
            }
            let at = at as usize;
            if block[at] < 0 {
                block[at] = block[at].wrapping_sub(mask as i16);
            } else {
                block[at] = block[at].wrapping_add(mask as i16);
            }
            masks -= 1;
            if masks < 0 {
                return;
            }
        }
        let mut pos = list_start;
        while pos < list_end {
            if (coef_list[pos] | mode_list[pos] as i32) == 0 || !b.bit() {
                pos += 1;
                continue;
            }
            let mut ccoef = coef_list[pos];
            let mode = mode_list[pos];
            match mode {
                0 | 2 => {
                    if mode == 0 {
                        coef_list[pos] = ccoef + 4;
                        mode_list[pos] = 1;
                    } else {
                        coef_list[pos] = 0;
                        mode_list[pos] = 0;
                        pos += 1;
                    }
                    for _ in 0..4 {
                        if b.bit() {
                            if list_start == 0 {
                                return;
                            }
                            list_start -= 1;
                            coef_list[list_start] = ccoef;
                            mode_list[list_start] = 3;
                        } else {
                            let at = SCAN[(ccoef & 63) as usize];
                            nz[nz_count & 63] = at;
                            nz_count = (nz_count + 1).min(64);
                            block[at as usize] = if b.bit() { -mask } else { mask } as i16;
                            masks -= 1;
                            if masks < 0 {
                                return;
                            }
                        }
                        ccoef += 1;
                    }
                }
                1 => {
                    mode_list[pos] = 2;
                    for _ in 0..3 {
                        ccoef += 4;
                        coef_list[list_end] = ccoef;
                        mode_list[list_end] = 2;
                        list_end += 1;
                    }
                }
                _ => {
                    let at = SCAN[(ccoef & 63) as usize];
                    nz[nz_count & 63] = at;
                    nz_count = (nz_count + 1).min(64);
                    block[at as usize] = if b.bit() { -mask } else { mask } as i16;
                    coef_list[pos] = 0;
                    mode_list[pos] = 0;
                    pos += 1;
                    masks -= 1;
                    if masks < 0 {
                        return;
                    }
                }
            }
        }
        mask >>= 1;
    }
}

const A1: i32 = 2896; // cos(pi/4) << 12
const A2: i32 = 2217;
const A3: i32 = 3784;
const A4: i32 = -5352;

#[inline]
fn mul(x: i32, y: i32) -> i32 {
    x.wrapping_mul(y) >> 11
}

/// Bink's 8-point IDCT (an AAN-style butterfly; the scale factors are in the quantisers).
#[inline]
fn transform(s: [i32; 8]) -> [i32; 8] {
    let a0 = s[0].wrapping_add(s[4]);
    let a1 = s[0].wrapping_sub(s[4]);
    let a2 = s[2].wrapping_add(s[6]);
    let a3 = mul(A1, s[2].wrapping_sub(s[6]));
    let a4 = s[5].wrapping_add(s[3]);
    let a5 = s[5].wrapping_sub(s[3]);
    let a6 = s[1].wrapping_add(s[7]);
    let a7 = s[1].wrapping_sub(s[7]);
    let b0 = a4.wrapping_add(a6);
    let b1 = mul(A3, a5.wrapping_add(a7));
    let b2 = mul(A4, a5).wrapping_sub(b0).wrapping_add(b1);
    let b3 = mul(A1, a6.wrapping_sub(a4)).wrapping_sub(b2);
    let b4 = mul(A2, a7).wrapping_add(b3).wrapping_sub(b1);
    [
        a0.wrapping_add(a2).wrapping_add(b0),
        a1.wrapping_add(a3).wrapping_sub(a2).wrapping_add(b2),
        a1.wrapping_sub(a3).wrapping_add(a2).wrapping_add(b3),
        a0.wrapping_sub(a2).wrapping_sub(b4),
        a0.wrapping_sub(a2).wrapping_add(b4),
        a1.wrapping_sub(a3).wrapping_add(a2).wrapping_sub(b3),
        a1.wrapping_add(a3).wrapping_sub(a2).wrapping_sub(b2),
        a0.wrapping_add(a2).wrapping_sub(b0),
    ]
}

/// Column pass of Bink's 8x8 IDCT into `temp`.
#[inline]
fn idct_cols(block: &[i32; 64]) -> [i32; 64] {
    let mut temp = [0i32; 64];
    for i in 0..8 {
        let c0 = block[i];
        let c1 = block[i + 8];
        let c2 = block[i + 16];
        let c3 = block[i + 24];
        let c4 = block[i + 32];
        let c5 = block[i + 40];
        let c6 = block[i + 48];
        let c7 = block[i + 56];
        if (c1 | c2 | c3 | c4 | c5 | c6 | c7) == 0 {
            temp[i] = c0;
            temp[i + 8] = c0;
            temp[i + 16] = c0;
            temp[i + 24] = c0;
            temp[i + 32] = c0;
            temp[i + 40] = c0;
            temp[i + 48] = c0;
            temp[i + 56] = c0;
        } else {
            let out = transform([c0, c1, c2, c3, c4, c5, c6, c7]);
            temp[i] = out[0];
            temp[i + 8] = out[1];
            temp[i + 16] = out[2];
            temp[i + 24] = out[3];
            temp[i + 32] = out[4];
            temp[i + 40] = out[5];
            temp[i + 48] = out[6];
            temp[i + 56] = out[7];
        }
    }
    temp
}

#[cfg(test)]
/// The columns, then the rows rounded down 8 bits.
fn idct(block: &[i32; 64]) -> [i32; 64] {
    let temp = idct_cols(block);
    let mut out = [0i32; 64];
    for r in 0..8 {
        let b = r * 8;
        let row = [temp[b], temp[b + 1], temp[b + 2], temp[b + 3], temp[b + 4], temp[b + 5], temp[b + 6], temp[b + 7]];
        let vals = if (row[1] | row[2] | row[3] | row[4] | row[5] | row[6] | row[7]) == 0 {
            [row[0].wrapping_add(0x7f) >> 8; 8]
        } else {
            let t = transform(row);
            std::array::from_fn(|k| t[k].wrapping_add(0x7f) >> 8)
        };
        out[b..b + 8].copy_from_slice(&vals);
    }
    out
}

fn idct_put(dst: &mut [u8], at: usize, stride: usize, block: &mut [i32; 64]) {
    let temp = idct_cols(block);
    for r in 0..8 {
        let b = r * 8;
        let row = [temp[b], temp[b + 1], temp[b + 2], temp[b + 3], temp[b + 4], temp[b + 5], temp[b + 6], temp[b + 7]];
        let dst_row = &mut dst[at + r * stride..at + r * stride + 8];
        if (row[1] | row[2] | row[3] | row[4] | row[5] | row[6] | row[7]) == 0 {
            dst_row.fill((row[0].wrapping_add(0x7f) >> 8) as u8);
        } else {
            let t = transform(row);
            for k in 0..8 {
                dst_row[k] = (t[k].wrapping_add(0x7f) >> 8) as u8;
            }
        }
    }
}

fn idct_add(dst: &mut [u8], at: usize, stride: usize, block: &mut [i32; 64]) {
    let temp = idct_cols(block);
    for r in 0..8 {
        let b = r * 8;
        let row = [temp[b], temp[b + 1], temp[b + 2], temp[b + 3], temp[b + 4], temp[b + 5], temp[b + 6], temp[b + 7]];
        let dst_row = &mut dst[at + r * stride..at + r * stride + 8];
        if (row[1] | row[2] | row[3] | row[4] | row[5] | row[6] | row[7]) == 0 {
            let delta = (row[0].wrapping_add(0x7f) >> 8) as u8;
            if delta != 0 {
                for px in dst_row.iter_mut() {
                    *px = px.wrapping_add(delta);
                }
            }
        } else {
            let t = transform(row);
            for k in 0..8 {
                dst_row[k] = dst_row[k].wrapping_add((t[k].wrapping_add(0x7f) >> 8) as u8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dc_only_block_is_flat() {
        // DC 1024 at quantiser 0 (0x10000): 1024 * 0x10000 >> 11 = 32768; through both
        // passes unscaled, then >> 8: 128.
        let mut block = [0i32; 64];
        block[0] = ((1024u32.wrapping_mul(INTRA_QUANT[0][0])) as i32) >> 11;
        let out = idct(&block);
        assert!(out.iter().all(|&v| v == 128), "{out:?}");
    }

    #[test]
    fn the_transform_of_one_coefficient_is_symmetric() {
        let mut block = [0i32; 64];
        block[1] = 4096;
        let out = idct(&block);
        // An odd cosine across each row: the left half mirrors the right, negated.
        for r in 0..8 {
            for k in 0..4 {
                let (a, b) = (out[r * 8 + k], out[r * 8 + 7 - k]);
                assert!((a + b).abs() <= 1, "row {r}: {a} {b}");
            }
            assert!(out[r * 8] > 0);
        }
    }

    #[test]
    fn bundle_lengths_follow_the_plane_width() {
        let mut d = VideoDecoder::with(1600, 680, b'i', false).unwrap();
        d.init_lengths(1600, 200);
        let lens: Vec<u32> = d.bundles.iter().map(|b| b.len).collect();
        // (1600/8 + 511) = 711 -> 10 bits; (100 + 511) -> 10; 200*64 + 511 = 13311 -> 14;
        // 1600 + 511 -> 12; 200*48 + 511 -> 14.
        assert_eq!(lens, vec![10, 10, 14, 12, 10, 10, 10, 10, 14]);
    }

    #[test]
    fn rejects_zero_dimensions_and_edge_scaled_block_without_panicking() {
        assert!(VideoDecoder::with(0, 16, b'i', false).is_err());
        assert!(VideoDecoder::with(16, 0, b'i', false).is_err());
        assert!(VideoDecoder::with(0, 0, b'i', false).is_err());

        // Craft a minimal 16x16 (bw=2, bh=2, stride=16, rows=16) revision-'i' packet whose Y plane
        // places SKIP_BLOCK at bx=0 and SCALED_BLOCK (FILL_BLOCK) at bx=1 (the last column of an
        // even-width plane). Without the bounds guard this panicked out-of-bounds.
        struct BitWriter {
            bytes: Vec<u8>,
            word: u32,
            bits: u32,
        }
        impl BitWriter {
            fn new() -> Self {
                Self { bytes: Vec::new(), word: 0, bits: 0 }
            }
            fn put(&mut self, val: u32, n: u32) {
                for i in 0..n {
                    let bit = (val >> i) & 1;
                    self.word |= bit << self.bits;
                    self.bits += 1;
                    if self.bits == 32 {
                        self.bytes.extend_from_slice(&self.word.to_le_bytes());
                        self.word = 0;
                        self.bits = 0;
                    }
                }
            }
            fn finish(mut self) -> Vec<u8> {
                if self.bits > 0 {
                    self.bytes.extend_from_slice(&self.word.to_le_bytes());
                }
                self.bytes
            }
        }
        let mut bw = BitWriter::new();
        bw.put(0, 32); // rev 'i' prefix word
        // 23 Huffman trees (7 bundle trees + 16 col_high trees), all code=0 (4-bit flat identity).
        for _ in 0..23 {
            bw.put(0, 4);
        }
        // For 16x16 (bw=2), every bundle count field is 10 bits.
        // BLOCK_TYPES: count=2, non-RLE, [SKIP_BLOCK(0), SCALED_BLOCK(1)].
        bw.put(2, 10);
        bw.put(0, 1);
        bw.put(SKIP_BLOCK as u32, 4);
        bw.put(SCALED_BLOCK as u32, 4);
        // SUB_BLOCK_TYPES: count=1, RLE, FILL_BLOCK(6).
        bw.put(1, 10);
        bw.put(1, 1);
        bw.put(FILL_BLOCK as u32, 4);
        // COLORS: count=1, RLE, color=0x00.
        bw.put(1, 10);
        bw.put(1, 1);
        bw.put(0, 4);
        bw.put(0, 4);
        // Remaining 6 bundles (PATTERN, X_OFF, Y_OFF, INTRA_DC, INTER_DC, RUN): count=0.
        for _ in 0..6 {
            bw.put(0, 10);
        }
        let mut d = VideoDecoder::with(16, 16, b'i', false).unwrap();
        let err = d.decode(&bw.finish()).unwrap_err();
        assert!(matches!(err, Error::Corrupt(ref m) if m.contains("16x16 block out of plane")), "{err:?}");
    }
}
