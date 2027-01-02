//! Bink 1's Huffman coding: 16 fixed prefix codes of 16 symbols each (tables.rs, the codes read
//! least significant bit first), and per bundle a `Tree` naming one of them plus a permutation
//! of the 16 values its leaves stand for, sent at the start of every plane.

use crate::bits::Bits;
use crate::tables::{TREE_BITS, TREE_LENS};

/// One of the 16 codes as a lookup table: the next `max_len` bits (first bit lowest) give the
/// leaf and its length.
#[derive(Clone, Debug)]
pub struct Code {
    max_len: u32,
    /// (leaf, length) for every `max_len`-bit value.
    lookup: Vec<(u8, u8)>,
}

impl Code {
    pub fn build(bits: &[u8; 16], lens: &[u8; 16]) -> Code {
        let max_len = lens.iter().copied().max().unwrap_or(0) as u32;
        let mut lookup = vec![(0u8, 0u8); 1 << max_len];
        for leaf in 0..16 {
            let (code, len) = (bits[leaf] as usize, lens[leaf] as u32);
            for high in 0..1usize << (max_len - len) {
                lookup[code | (high << len)] = (leaf as u8, len as u8);
            }
        }
        Code { max_len, lookup }
    }

    /// The next leaf (0..16).
    #[inline]
    pub fn read(&self, b: &mut Bits) -> u8 {
        let (leaf, len) = self.lookup[b.peek(self.max_len) as usize];
        b.skip(len as usize);
        leaf
    }
}

/// The 16 codes.
pub fn codes() -> &'static [Code; 16] {
    static CODES: std::sync::OnceLock<[Code; 16]> = std::sync::OnceLock::new();
    CODES.get_or_init(|| std::array::from_fn(|i| Code::build(&TREE_BITS[i], &TREE_LENS[i])))
}

/// Maximum code length across all 16 Bink 1 static Huffman codebooks (`TREE_LENS`).
const LUT_BITS: usize = 7;
const LUT_SIZE: usize = 1 << LUT_BITS;

/// A bundle's tree: which code, the value each leaf stands for, and a flat 128-byte
/// lookup table packing `(bit_len << 4) | symbol` for single-cycle symbol decoding.
#[derive(Clone, Copy)]
pub struct Tree {
    pub code: u8,
    pub symbols: [u8; 16],
    lut: [u8; LUT_SIZE],
}

impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tree")
            .field("code", &self.code)
            .field("symbols", &self.symbols)
            .finish()
    }
}

impl PartialEq for Tree {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code && self.symbols == other.symbols
    }
}

impl Eq for Tree {}

impl Default for Tree {
    fn default() -> Tree {
        let symbols = std::array::from_fn(|i| i as u8);
        let lut = std::array::from_fn(|i| (4u8 << 4) | (i as u8 & 0x0f));
        Tree { code: 0, symbols, lut }
    }
}

impl Tree {
    fn build_lut(code: u8, symbols: &[u8; 16]) -> [u8; LUT_SIZE] {
        let c = &codes()[(code as usize) & 15];
        let mask = (1usize << c.max_len) - 1;
        let mut lut = [0u8; LUT_SIZE];
        for (idx, slot) in lut.iter_mut().enumerate() {
            let (leaf, len) = c.lookup[idx & mask];
            *slot = (len << 4) | (symbols[leaf as usize & 15] & 0x0f);
        }
        lut
    }

    /// A tree as a plane's header sends it: 4 bits naming the code (0: the flat 4-bit code,
    /// leaves standing for themselves); then either an explicit list (a bit set: 3 bits of
    /// count - 1, that many 4-bit values, the values not named following in order) or a merge
    /// sort of 0..16 driven by the stream (2 bits: the number of merge passes - 1, each pass
    /// merging neighbouring runs of 1, 2, 4, 8 by one bit per step).
    pub fn read(b: &mut Bits) -> Option<Tree> {
        if b.left() < 4 {
            return None;
        }
        let code = b.read(4) as u8;
        if code == 0 {
            return Some(Tree::default());
        }
        let mut symbols = [0u8; 16];
        if b.bit() {
            let mut seen = [false; 16];
            let mut len = b.read(3) as usize;
            for slot in symbols.iter_mut().take(len + 1) {
                let v = b.read(4) as u8;
                *slot = v;
                seen[v as usize] = true;
            }
            for (v, &named) in seen.iter().enumerate() {
                if len >= 15 {
                    break;
                }
                if !named {
                    len += 1;
                    symbols[len] = v as u8;
                }
            }
        } else {
            let passes = b.read(2) as usize + 1;
            let mut list: [u8; 16] = std::array::from_fn(|i| i as u8);
            for pass in 0..passes {
                let size = 1usize << pass;
                let mut merged = [0u8; 16];
                for start in (0..16).step_by(size * 2) {
                    merge(b, &mut merged[start..start + size * 2], &list[start..start + size], &list[start + size..start + size * 2]);
                }
                list = merged;
            }
            symbols = list;
        }
        let lut = Tree::build_lut(code, &symbols);
        Some(Tree { code, symbols, lut })
    }

    /// The next value.
    #[inline(always)]
    pub fn get(&self, b: &mut Bits) -> u8 {
        let entry = self.lut[b.peek7()];
        b.skip_small((entry >> 4) as u32);
        entry & 0x0f
    }
}

/// Two runs merged into `out`: while both have values, a 0 bit takes the first's next, a 1 the
/// second's; then the rest of whichever is left.
fn merge(b: &mut Bits, out: &mut [u8], first: &[u8], second: &[u8]) {
    let (mut i, mut j, mut k) = (0, 0, 0);
    while i < first.len() && j < second.len() {
        if !b.bit() {
            out[k] = first[i];
            i += 1;
        } else {
            out[k] = second[j];
            j += 1;
        }
        k += 1;
    }
    for &v in first[i..].iter().chain(&second[j..]) {
        out[k] = v;
        k += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every code is complete (Kraft sum exactly 1) and prefix-free, read lowest bit first.
    #[test]
    fn the_16_codes_are_complete_prefix_codes() {
        for t in 0..16 {
            let lens = &TREE_LENS[t];
            let sum: f64 = lens.iter().map(|&l| 0.5f64.powi(l as i32)).sum();
            assert_eq!(sum, 1.0, "tree {t}");
            for a in 0..16 {
                for b in 0..16 {
                    if a == b {
                        continue;
                    }
                    let (la, lb) = (lens[a] as u32, lens[b] as u32);
                    if la <= lb {
                        let mask = (1u32 << la) - 1;
                        assert_ne!(TREE_BITS[t][b] as u32 & mask, TREE_BITS[t][a] as u32, "tree {t}: {a} is a prefix of {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn decodes_each_leaf_of_each_code() {
        for t in 0..16 {
            for leaf in 0..16 {
                // The code, then all ones after it.
                let (code, len) = (TREE_BITS[t][leaf] as u32, TREE_LENS[t][leaf] as u32);
                let word = code | (!0u32 << len);
                let bytes = word.to_le_bytes();
                let mut b = Bits::new(&bytes);
                assert_eq!(codes()[t].read(&mut b) as usize, leaf);
                assert_eq!(b.position(), len as usize);
            }
        }
    }

    fn pack(fields: &[(u32, u32)]) -> Vec<u8> {
        let (mut word, mut at) = (0u64, 0);
        for &(v, n) in fields {
            word |= (v as u64) << at;
            at += n;
        }
        word.to_le_bytes().to_vec()
    }

    #[test]
    fn reads_an_explicit_symbol_list() {
        // Code 3, explicit, 3 values (count - 1 = 2): 9, 2, 15; the rest in order.
        let data = pack(&[(3, 4), (1, 1), (2, 3), (9, 4), (2, 4), (15, 4)]);
        let tree = Tree::read(&mut Bits::new(&data)).unwrap();
        assert_eq!(tree.code, 3);
        assert_eq!(tree.symbols, [9, 2, 15, 0, 1, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14]);
    }

    #[test]
    fn reads_a_merged_symbol_list() {
        // Code 1, merged, one pass (runs of 1): eight bits, each pair swapped when set.
        let data = pack(&[(1, 4), (0, 1), (0, 2), (0b1010_1010, 8)]);
        let tree = Tree::read(&mut Bits::new(&data)).unwrap();
        assert_eq!(tree.code, 1);
        assert_eq!(tree.symbols, [0, 1, 3, 2, 4, 5, 7, 6, 8, 9, 11, 10, 12, 13, 15, 14]);
        // Code 0 is the flat code with the identity.
        let tree = Tree::read(&mut Bits::new(&[0])).unwrap();
        assert_eq!(tree, Tree::default());
    }

    #[test]
    fn two_passes_merge_runs_of_two() {
        // Pass 1 all zeros (identity); pass 2 merges [0,1]+[2,3]: bits 1,0,1 -> 2,0,3,1.
        let mut fields = vec![(5, 4), (0, 1), (1, 2), (0, 8)];
        fields.extend([(1, 1), (0, 1), (1, 1)]);
        // The other three groups of four: all zeros (identity), three bits each... a 0 takes
        // the first run until it's empty, so two zero bits per group.
        fields.extend([(0, 2), (0, 2), (0, 2)]);
        let data = pack(&fields);
        let tree = Tree::read(&mut Bits::new(&data)).unwrap();
        assert_eq!(tree.symbols, [2, 0, 3, 1, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    }
}
