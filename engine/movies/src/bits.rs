//! Bink's bit reader: bits are taken least significant first from little-endian bytes (the
//! video and the audio both read their packets this way). Reading past the end gives zeros,
//! as RAD's reader and open decoders do with their padded buffers; the decoders check
//! `left` where a short packet would otherwise run on.

#[derive(Clone, Debug)]
pub struct Bits<'a> {
    data: &'a [u8],
    /// The next bit, from the start of `data`.
    pos: usize,
    /// Little-endian sliding bit window starting at `pos`; kept refilled to at least 32 bits.
    buf: u64,
    /// Number of valid bits currently held in `buf` (zero-padded past end of `data`).
    avail: u32,
}

#[inline(always)]
fn load_window(data: &[u8], pos: usize) -> (u64, u32) {
    let byte = pos >> 3;
    let bit = (pos & 7) as u32;
    let raw = if byte + 8 <= data.len() {
        u64::from_le_bytes(data[byte..byte + 8].try_into().unwrap())
    } else if byte < data.len() {
        let mut tmp = [0u8; 8];
        let tail = &data[byte..];
        tmp[..tail.len()].copy_from_slice(tail);
        u64::from_le_bytes(tmp)
    } else {
        0u64
    };
    (raw >> bit, 64 - bit)
}

impl<'a> Bits<'a> {
    #[inline]
    pub fn new(data: &'a [u8]) -> Bits<'a> {
        let (buf, avail) = load_window(data, 0);
        Bits { data, pos: 0, buf, avail }
    }

    #[inline(always)]
    fn refill(&mut self) {
        let (buf, avail) = load_window(self.data, self.pos);
        self.buf = buf;
        self.avail = avail;
    }

    /// Bits read so far (from the start of the packet).
    #[inline(always)]
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Bits in the packet.
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.data.len() * 8
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Bits not read yet (negative once a read went past the end).
    #[inline(always)]
    pub fn left(&self) -> isize {
        self.len() as isize - self.pos as isize
    }

    /// The next 7 bits (for 128-entry Huffman lookup tables) without moving.
    #[inline(always)]
    pub fn peek7(&self) -> usize {
        (self.buf & 0x7f) as usize
    }

    /// Advances by `n` bits where `n <= 32` (fast path for `read` and Huffman codes).
    #[inline(always)]
    pub fn skip_small(&mut self, n: u32) {
        debug_assert!(n <= 32);
        self.pos += n as usize;
        self.buf >>= n;
        self.avail -= n;
        if self.avail < 32 {
            self.refill();
        }
    }

    /// The next `n` bits (at most 32) without moving.
    #[inline(always)]
    pub fn peek(&self, n: u32) -> u32 {
        debug_assert!(n <= 32);
        if n == 0 {
            return 0;
        }
        (self.buf & (u64::MAX >> (64 - n))) as u32
    }

    /// The next `n` bits (at most 32), the first read in bit 0.
    #[inline(always)]
    pub fn read(&mut self, n: u32) -> u32 {
        let v = self.peek(n);
        self.skip_small(n);
        v
    }

    #[inline(always)]
    pub fn bit(&mut self) -> bool {
        let v = (self.buf & 1) != 0;
        self.pos += 1;
        self.buf >>= 1;
        self.avail -= 1;
        if self.avail < 32 {
            self.refill();
        }
        v
    }

    #[inline]
    pub fn skip(&mut self, n: usize) {
        self.pos += n;
        if n < self.avail as usize && self.avail - (n as u32) >= 32 {
            self.buf >>= n as u32;
            self.avail -= n as u32;
        } else {
            self.refill();
        }
    }

    /// On to the next multiple of 32 bits from the start of the packet.
    #[inline]
    pub fn align32(&mut self) {
        let r = self.pos & 31;
        if r != 0 {
            self.skip(32 - r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_least_significant_bit_first() {
        let data = [0b1010_0110u8, 0xff, 0x01, 0x80];
        let mut b = Bits::new(&data);
        assert_eq!(b.read(1), 0);
        assert_eq!(b.read(2), 0b11);
        assert_eq!(b.read(5), 0b10100);
        assert_eq!(b.read(8), 0xff);
        assert_eq!(b.position(), 16);
        assert_eq!(b.read(16), 0x8001);
        assert_eq!(b.left(), 0);
    }

    #[test]
    fn reads_across_bytes_and_whole_words() {
        let data = [0x78, 0x56, 0x34, 0x12, 0xef, 0xcd, 0xab, 0x89, 0x01];
        let mut b = Bits::new(&data);
        assert_eq!(b.read(32), 0x1234_5678);
        b.skip(4);
        assert_eq!(b.read(32), 0x189a_bcde);
        assert_eq!(b.left(), 4);
    }

    #[test]
    fn past_the_end_reads_zero_and_counts_negative() {
        let data = [0xff];
        let mut b = Bits::new(&data);
        assert_eq!(b.read(4), 0xf);
        assert_eq!(b.read(8), 0xf);
        assert_eq!(b.read(32), 0);
        assert_eq!(b.left(), -36);
    }

    #[test]
    fn aligns_to_32_bits_from_the_packet_start() {
        let data = [0u8; 12];
        let mut b = Bits::new(&data);
        b.align32();
        assert_eq!(b.position(), 0);
        b.skip(1);
        b.align32();
        assert_eq!(b.position(), 32);
        b.skip(31);
        b.align32();
        assert_eq!(b.position(), 64);
    }

    #[test]
    fn peek_does_not_move() {
        let data = [0x5a, 0xa5];
        let mut b = Bits::new(&data);
        assert_eq!(b.peek(12), 0x55a);
        assert_eq!(b.peek(12), 0x55a);
        b.skip(3);
        assert_eq!(b.peek(5), 0x0b);
    }

    #[test]
    fn sliding_window_refills_exact_across_long_streams_and_peek7() {
        let data: Vec<u8> = (0..64u8).map(|i| i.wrapping_mul(73).wrapping_add(19)).collect();
        let mut b = Bits::new(&data);
        let mut expected_pos = 0usize;
        for step in 0..40 {
            let n = ((step * 7) % 32) as u32 + 1;
            let got = b.read(n);
            let mut want = 0u32;
            for k in 0..n as usize {
                let p = expected_pos + k;
                let byte = data.get(p >> 3).copied().unwrap_or(0);
                let bit = ((byte >> (p & 7)) & 1) as u32;
                want |= bit << k;
            }
            assert_eq!(got, want, "step {step} n={n} pos={expected_pos}");
            expected_pos += n as usize;
            assert_eq!(b.position(), expected_pos);
            assert_eq!(b.peek7() as u32, b.peek(7));
        }
        b.skip_small(5);
        assert_eq!(b.position(), expected_pos + 5);
    }
}
