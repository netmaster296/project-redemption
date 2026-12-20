//! Bink's bit reader: bits are taken least significant first from little-endian bytes (the
//! video and the audio both read their packets this way). Reading past the end gives zeros,
//! as RAD's reader and open decoders do with their padded buffers; the decoders check
//! `left` where a short packet would otherwise run on.

#[derive(Clone, Debug)]
pub struct Bits<'a> {
    data: &'a [u8],
    /// The next bit, from the start of `data`.
    pos: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Bits<'a> {
        Bits { data, pos: 0 }
    }

    /// Bits read so far (from the start of the packet).
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Bits in the packet.
    pub fn len(&self) -> usize {
        self.data.len() * 8
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Bits not read yet (negative once a read went past the end).
    pub fn left(&self) -> isize {
        self.len() as isize - self.pos as isize
    }

    /// The next `n` bits (at most 32) without moving.
    #[inline]
    pub fn peek(&self, n: u32) -> u32 {
        debug_assert!(n <= 32);
        if n == 0 {
            return 0;
        }
        let byte = self.pos >> 3;
        let mut buf = [0u8; 8];
        if let Some(src) = self.data.get(byte..byte + 8) {
            buf.copy_from_slice(src);
        } else if byte < self.data.len() {
            let tail = &self.data[byte..];
            buf[..tail.len()].copy_from_slice(tail);
        }
        let v = u64::from_le_bytes(buf) >> (self.pos & 7);
        (v & ((1u64 << n) - 1)) as u32
    }

    /// The next `n` bits (at most 32), the first read in bit 0.
    #[inline]
    pub fn read(&mut self, n: u32) -> u32 {
        let v = self.peek(n);
        self.pos += n as usize;
        v
    }

    #[inline]
    pub fn bit(&mut self) -> bool {
        self.read(1) != 0
    }

    pub fn skip(&mut self, n: usize) {
        self.pos += n;
    }

    /// On to the next multiple of 32 bits from the start of the packet.
    pub fn align32(&mut self) {
        let r = self.pos & 31;
        if r != 0 {
            self.pos += 32 - r;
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
}
