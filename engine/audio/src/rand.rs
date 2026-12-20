//! The two random number generators the sound code draws from.
//!
//! - **The C runtime's rand** (`CrtRand`): the sound objects' shuffles and volume variation
//! the pitch variance in CExoSoundSourceInternal::Play, the stingers, footsteps and thunder.
//! The game shares one stream between all of them and everything else that calls rand (the
//! particles, the AI), so a live session's sequence can't be reproduced in isolation; the
//! order of the calls within the sound code is what is reproduced.
//! - **CExoRandInternal::Rand**: a combined Tausworthe generator, which
//! draws the sound objects' interval variation. The game
//! seeds it from the clock (GenSeed, QueryPerformanceCounter); tests seed it themselves.

/// The Microsoft C runtime's rand: a 32-bit LCG returning bits 16..30. The CRT starts as if
/// srand(1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrtRand(pub u32);

impl Default for CrtRand {
    fn default() -> Self {
        CrtRand(1)
    }
}

impl CrtRand {
    pub fn seed(seed: u32) -> CrtRand {
        CrtRand(seed)
    }

    pub fn rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214013).wrapping_add(2531011);
        ((self.0 >> 16) & 0x7fff) as i32
    }

    /// `rand % 2`, as the parity tests compile (`and 0x80000001` and the sign fix-up, which
    /// can't trigger for rand's non-negative results).
    pub fn parity(&mut self) -> i32 {
        self.rand() & 1
    }
}

/// CExoRandInternal's generator, the object's first 0x64 bytes as the engine lays them out: four Tausworthe components
/// (k = 31, 29, 28, 25; q = 6, 2, 13, 3; s = 20, 12, 7, 15) XORed, every step read off the object's own tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExoRand {
    /// : the components.
    pub z: [u32; 4],
    /// : ReSeed's masks, `0xffffffff << (32 - k)`.
    pub mask: [u32; 4],
    /// : ReSeed's shifts, `k - s`.
    pub shift: [u32; 4],
    pub k: [u32; 4],
    pub q: [u32; 4],
    pub s: [u32; 4],
    /// : 0 from the constructor, 1 once ReSeed ran.
    pub seeded: u32,
}

const K: [u32; 4] = [31, 29, 28, 25];
const Q: [u32; 4] = [6, 2, 13, 3];
const S: [u32; 4] = [20, 12, 7, 15];
/// The constructor's components.
const Z: [u32; 4] = [0x1745d12d, 0x249248ed, 0x333332f9, 0x383ef9fa];
/// the all-ones word ReSeed shifts into the masks.
const ALL_ONES: u32 = 0xffff_ffff;

impl Default for ExoRand {
    /// The constructor's components and tables with ReSeed's masks and shifts, no seed taken (the sound code's
    /// generator when nothing reseeds it: the game seeds it from the clock).
    fn default() -> Self {
        let mut r = ExoRand { z: Z, mask: [0; 4], shift: [0; 4], k: K, q: Q, s: S, seeded: 0 };
        r.tables();
        r
    }
}

impl ExoRand {
    /// ReSeed's shifts (`k - s`) and masks (`0xffffffff << ((32 - k) & 0x1f)`, the x86 shift taking five bits).
    fn tables(&mut self) {
        for i in 0..4 {
            self.shift[i] = self.k[i].wrapping_sub(self.s[i]);
        }
        for i in 0..4 {
            self.mask[i] = ALL_ONES.wrapping_shl(32u32.wrapping_sub(self.k[i]) & 0x1f);
        }
    }

    /// CExoRandInternal::ReSeed up to its call of Rand: = 1, the shifts and the masks from the
    /// object's own tables, and each seed replaces its component only when it is above `1 << (shift & 0x1f)`.
    pub fn reseed_fields(&mut self, seeds: [u32; 4]) {
        self.seeded = 1;
        self.tables();
        for i in 0..4 {
            if 1u32.wrapping_shl(self.shift[i] & 0x1f) < seeds[i] {
                self.z[i] = seeds[i];
            }
        }
    }

    /// CExoRandInternal::ReSeed: `reseed_fields`, then one Rand.
    pub fn reseed_in_place(&mut self, seeds: [u32; 4]) {
        self.reseed_fields(seeds);
        self.rand();
    }

    /// The constructor's generator reseeded (`reseed_in_place`).
    pub fn reseed(seeds: [u32; 4]) -> ExoRand {
        let mut r = ExoRand::default();
        r.reseed_in_place(seeds);
        r
    }

    /// CExoRandInternal::Rand on the object's tables: each component
    /// `((z & mask) << s) ^ (((z << q) ^ z) >> shift)`, every shift count taking five bits; the four XORed.
    pub fn rand(&mut self) -> u32 {
        for i in 0..4 {
            let z = self.z[i];
            let b = (z.wrapping_shl(self.q[i] & 0x1f) ^ z).wrapping_shr(self.shift[i] & 0x1f);
            self.z[i] = (z & self.mask[i]).wrapping_shl(self.s[i] & 0x1f) ^ b;
        }
        self.z[0] ^ self.z[1] ^ self.z[2] ^ self.z[3]
    }
}

/// What CExoRandInternal's constructor calls out of the object.
pub trait RandCalls {
    fn new_buffer(&mut self, size: u32) -> u32;
    /// CExoRandInternal::GenSeed on the object.
    fn gen_seed(&mut self, o: &mut ExoRandInternal);
    /// CExoRandInternal::GetString on the object, `len` characters: its text. the game's never holds a NUL (a 0
    /// is replaced by `Rand % 250 + 1`), so the constructor's SubStrings and memcpys see `len` bytes.
    fn get_string(&mut self, o: &mut ExoRandInternal, len: u32) -> Vec<u8>;
    /// QueryPerformanceCounter's value.
    fn performance_counter(&mut self) -> u64;
    /// GetTickCount.
    fn tick_count(&mut self) -> u32;
}

/// CExoRandInternal as its constructor leaves it, field for field at the game's offsets (the object is 0x24
/// dwords; and are not written).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExoRandInternal {
    pub rand: ExoRand,
    /// : the 0x80-byte buffer the constructor allocates.
    pub buffer: u32,
    /// : a 16-bit zero.
    pub word_0x68: u16,
    pub counter: [(u32, u32); 4],
    /// : GetTickCount.
    pub tick: u32,
}

impl ExoRandInternal {
    pub fn construct(calls: &mut dyn RandCalls) -> ExoRandInternal {
        let mut o = ExoRandInternal {
            rand: ExoRand::default(),
            buffer: 0,
            word_0x68: 0,
            counter: [(0, 0); 4],
            tick: 0,
        };
        o.buffer = calls.new_buffer(0x80);
        calls.gen_seed(&mut o);
        let text = calls.get_string(&mut o, 0x10);
        let byte = |i: usize| text.get(i).copied().unwrap_or(0);
        let word = |i: usize| u32::from_le_bytes([byte(i), byte(i + 1), byte(i + 2), byte(i + 3)]);
        o.rand.reseed_in_place([word(0), word(4), word(8), word(12)]);
        let c = calls.performance_counter();
        o.counter = [(c as u32, (c >> 32) as u32); 4];
        o.tick = calls.tick_count();
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crt_rand_from_srand_1() {
        let mut r = CrtRand::default();
        assert_eq!([r.rand(), r.rand(), r.rand()], [41, 18467, 6334]);
    }

    #[test]
    fn exo_rand_is_expected_step() {
        let z0 = 0x1745d12du32;
        let expected0 = ((z0 & 0xffff_fffe) << 20) ^ (((z0 << 6) ^ z0) >> 11);
        let mut r = ExoRand::default();
        r.rand();
        assert_eq!(r.z[0], expected0);
        // Small seeds are refused (kept at the constructor's state).
        assert_eq!(ExoRand::reseed([1, 2, 3, 4]).z, {
            let mut d = ExoRand::default();
            d.rand();
            d.z
        });
    }

    #[test]
    fn reseed_writes_the_flag_the_masks_and_the_shifts_from_the_tables() {
        let mut r = ExoRand { z: [7; 4], mask: [0xdead; 4], shift: [0xbeef; 4], k: [0, 32, 33, 31], q: [0; 4], s: [0, 0, 0, 20], seeded: 0 };
        r.reseed_fields([1, 3, 2, 0x800]);
        assert_eq!(r.seeded, 1);
        assert_eq!(r.shift, [0, 32, 33, 11]);
        assert_eq!(r.mask, [0xffff_ffff, 0xffff_ffff, 0x8000_0000, 0xffff_fffe]);
        // Thresholds 1 << 0, 1 << 0 (32 & 0x1f), 1 << 1, 1 << 11: the seeds above them replace their components.
        assert_eq!(r.z, [7, 3, 7, 7]);
        // The standard tables: the masks and shifts the constructor's generator always had.
        let d = ExoRand::default();
        assert_eq!(d.mask, [0xffff_fffe, 0xffff_fff8, 0xffff_fff0, 0xffff_ff80]);
        assert_eq!(d.shift, [11, 17, 21, 10]);
        assert_eq!(d.seeded, 0);
        assert_eq!(ExoRand::reseed([0; 4]).seeded, 1);
    }

    struct Host {
        log: Vec<String>,
        text: Vec<u8>,
    }

    impl RandCalls for Host {
        fn new_buffer(&mut self, size: u32) -> u32 {
            self.log.push(format!("new {size:#x}"));
            0x5000
        }
        fn gen_seed(&mut self, _: &mut ExoRandInternal) {
            self.log.push("GenSeed".into());
        }
        fn get_string(&mut self, _: &mut ExoRandInternal, len: u32) -> Vec<u8> {
            self.log.push(format!("GetString {len:#x}"));
            self.text.clone()
        }
        fn performance_counter(&mut self) -> u64 {
            self.log.push("QueryPerformanceCounter".into());
            0x1122_3344_5566_7788
        }
        fn tick_count(&mut self) -> u32 {
            self.log.push("GetTickCount".into());
            0xabcd
        }
    }

    #[test]
    fn the_constructor_fills_expected_fields() {
        let bytes = vec![1, 2, 3, 0x7f, 1, 1, 1, 0x7e, 9, 9, 9, 0x40, 0xff, 0xee, 0xdd, 0xcc];
        let mut host = Host { log: Vec::new(), text: bytes };
        let r = ExoRandInternal::construct(&mut host);
        assert_eq!(host.log, ["new 0x80", "GenSeed", "GetString 0x10", "QueryPerformanceCounter", "GetTickCount"]);
        assert_eq!(r.rand.k, [0x1f, 0x1d, 0x1c, 0x19]);
        assert_eq!(r.rand.q, [6, 2, 0xd, 3]);
        assert_eq!(r.rand.s, [0x14, 0xc, 7, 0xf]);
        assert_eq!((r.rand.seeded, r.buffer, r.word_0x68), (1, 0x5000, 0));
        assert_eq!(r.counter, [(0x5566_7788, 0x1122_3344); 4]);
        assert_eq!(r.tick, 0xabcd);
        // The seeds: 0x7f030201, 0x7e010101, 0x40090909, 0xccddeeff, each above 1 << (k - s) of its component (1 << 11
        // 1 << 17, 1 << 21, 1 << 10), so each replaces the constructor's value; then one Rand step.
        let mut by_hand = ExoRand { z: [0x7f03_0201, 0x7e01_0101, 0x4009_0909, 0xccdd_eeff], ..ExoRand::default() };
        by_hand.rand();
        assert_eq!(r.rand.z, by_hand.z);
    }
}
