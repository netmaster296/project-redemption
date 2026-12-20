//! A font texture's TXI as the renderer reads it into its CAurFontInfo (sweep package
//! ren-gui-draw-objects): CAurFontInfo::ParseField and, the coordinate
//! lists, step by step over a `World`.

use crate::world::{Mem, Res, World};

use super::a;

/// What ParseField and call.
pub const F_FIRSTWORD: u32 = 0x0048_4d10;
pub const F_STRICMP: u32 = 0x0093_70c7;
pub const F_STRLEN: u32 = 0x0091_9f10;
pub const F_STRNCMP: u32 = 0x0091_cf23;
pub const F_MEMCPY: u32 = 0x0091_dba0;
pub const F_SSCANF: u32 = 0x0091_c7ad;
pub const F_PARSE_INT: u32 = 0x0048_4e20;
pub const F_PARSE_FLOAT: u32 = 0x0048_4e00;
/// Parse_Vector: `%f %f %f`.
pub const F_PARSE_VECTOR: u32 = 0x0048_4d90;
/// advanceStringToWhitespace: past spaces and tabs (null stays null).
pub const F_SKIP_BLANKS: u32 = 0x0048_4cd0;
pub const F_NEXT_LINE: u32 = 0x0047_5f70;
pub const F_READ_RAW: u32 = 0x0047_6160;
/// CExoArrayList<Vector>::allocate: the capacity and the count set.
pub const F_VECTORS_ALLOCATE: u32 = 0x0042_92d0;
pub const F_VECTORS_ADD: u32 = 0x0042_9330;

/// The keys in ParseField's order: the field's offset and how it's read.
#[derive(Clone, Copy)]
enum Kind {
    Int,
    Float,
    List,
}

const KEYS: [(&str, u32, Kind); 8] = [
    ("numchars", 0x00, Kind::Int),
    ("fontheight", 0x04, Kind::Float),
    ("baselineheight", 0x08, Kind::Float),
    ("texturewidth", 0x0c, Kind::Float),
    ("spacingR", 0x10, Kind::Float),
    ("spacingB", 0x14, Kind::Float),
    ("upperleftcoords", 0x18, Kind::List),
    ("lowerrightcoords", 0x24, Kind::List),
];

/// A C string in the world's scratch memory.
fn c_str(w: &mut dyn World, text: &str) -> Res<u32> {
    let at = w.scratch(text.len() as u32 + 1)?;
    w.write(at, text.as_bytes())?;
    Ok(at)
}

pub fn parse_field(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let line = a(args, 0);
    for (key, off, kind) in KEYS {
        let word = w.ccall(F_FIRSTWORD, &[line])?;
        let k = c_str(w, key)?;
        if w.ccall(F_STRICMP, &[k, word])? != 0 {
            continue;
        }
        let n = w.ccall(F_STRLEN, &[k])?;
        let at = line.wrapping_add(n);
        match kind {
            Kind::Int => w.ccall(F_PARSE_INT, &[at, this + off])?,
            Kind::Float => w.ccall(F_PARSE_FLOAT, &[at, this + off])?,
            Kind::List => parse_vectors(w, 0, &[at, this + off])?,
        };
    }
    Ok(0)
}

pub fn parse_vectors(w: &mut dyn World, _: u32, args: &[u32]) -> Res<u32> {
    let (text, list) = (a(args, 0), a(args, 1));
    let count = w.scratch(4)?;
    let ch = w.scratch(4)?;
    let fmt = c_str(w, "%d %c")?;
    let got = w.ccall(F_SSCANF, &[text, fmt, count, ch])? as i32;
    if got > 0 {
        let c = w.r32(count)?;
        w.tcall(F_VECTORS_ALLOCATE, list, &[c])?;
        if got == 1 {
            let mut i = 0i32;
            while i < w.ri32(list + 4)? {
                let l = w.ccall(F_NEXT_LINE, &[])?;
                if l == 0 {
                    break;
                }
                let data = w.r32(list)?;
                w.ccall(F_PARSE_VECTOR, &[l, data.wrapping_add((i as u32).wrapping_mul(12))])?;
                i += 1;
            }
        } else {
            let size = w.r32(count)?.wrapping_mul(12);
            let raw = w.ccall(F_READ_RAW, &[size])?;
            let data = w.r32(list)?;
            w.ccall(F_MEMCPY, &[data, raw, size])?;
            w.w8(text, 0)?;
        }
        return Ok(0);
    }
    let endlist = c_str(w, "endlist")?;
    let mut l;
    loop {
        l = w.ccall(F_NEXT_LINE, &[])?;
        if l == 0 {
            break;
        }
        let n = w.ccall(F_STRLEN, &[endlist])?;
        let p = w.ccall(F_SKIP_BLANKS, &[l])?;
        if w.ccall(F_STRNCMP, &[p, endlist, n])? == 0 {
            break;
        }
        let c = w.r32(count)?;
        if w.r32(list + 4)? == 0 {
            w.tcall(F_VECTORS_ALLOCATE, list, &[1])?;
        } else if w.r32(list + 4)? == c {
            let last = w.r32(list)?.wrapping_add(c.wrapping_sub(1).wrapping_mul(12));
            let v = [w.r32(last)?, w.r32(last + 4)?, w.r32(last + 8)?];
            w.tcall(F_VECTORS_ADD, list, &v)?;
        }
        let data = w.r32(list)?;
        let c = w.r32(count)?;
        w.ccall(F_PARSE_VECTOR, &[l, data.wrapping_add(c.wrapping_mul(12))])?;
        w.w32(count, c.wrapping_add(1))?;
    }
    let p = w.ccall(F_SKIP_BLANKS, &[l])?;
    let n = w.ccall(F_STRLEN, &[endlist])?;
    w.ccall(F_SKIP_BLANKS, &[p.wrapping_add(n)])?;
    Ok(0)
}

pub mod scan {
    fn skip_ws(s: &[u8], mut i: usize) -> usize {
        while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            i += 1;
        }
        i
    }

    /// `%d`: the value (wrapping as the CRT's accumulator does) and the index after it.
    pub fn int(s: &[u8], i: usize) -> Option<(i32, usize)> {
        let mut i = skip_ws(s, i);
        let neg = match s.get(i) {
            Some(b'-') => {
                i += 1;
                true
            }
            Some(b'+') => {
                i += 1;
                false
            }
            _ => false,
        };
        let start = i;
        let mut v: u32 = 0;
        while let Some(&c) = s.get(i).filter(|c| c.is_ascii_digit()) {
            v = v.wrapping_mul(10).wrapping_add((c - b'0') as u32);
            i += 1;
        }
        if i == start {
            return None;
        }
        Some((if neg { v.wrapping_neg() as i32 } else { v as i32 }, i))
    }

    /// `%f`: the float (the text read as a double, then rounded to a float) and the index after.
    pub fn float(s: &[u8], i: usize) -> Option<(f32, usize)> {
        let i = skip_ws(s, i);
        let mut j = i;
        if matches!(s.get(j), Some(b'-' | b'+')) {
            j += 1;
        }
        let digits = j;
        while s.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        let mut any = j > digits;
        if s.get(j) == Some(&b'.') {
            j += 1;
            let f = j;
            while s.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            any |= j > f;
        }
        if !any {
            return None;
        }
        if matches!(s.get(j), Some(b'e' | b'E')) {
            let mut k = j + 1;
            if matches!(s.get(k), Some(b'-' | b'+')) {
                k += 1;
            }
            let e = k;
            while s.get(k).is_some_and(u8::is_ascii_digit) {
                k += 1;
            }
            if k > e {
                j = k;
            }
        }
        let text = std::str::from_utf8(&s[i..j]).ok()?;
        let text = text.strip_suffix('.').unwrap_or(text);
        let v: f64 = text.parse().ok()?;
        Some((v as f32, j))
    }

    /// `%s`: the next word.
    pub fn word(s: &[u8], i: usize) -> Option<(Vec<u8>, usize)> {
        let i = skip_ws(s, i);
        let mut j = i;
        while j < s.len() && !matches!(s[j], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            j += 1;
        }
        (j > i).then(|| (s[i..j].to_vec(), j))
    }

    /// `%c` after a blank in the format: the next character that isn't white space.
    pub fn char_after_blank(s: &[u8], i: usize) -> Option<(u8, usize)> {
        let i = skip_ws(s, i);
        s.get(i).map(|&c| (c, i + 1))
    }

    /// The fields one of the TXI's formats stores, as sscanf's count: -1 at the end of the input
    /// before anything (EOF), else how many were stored. `out` gets the values as words.
    pub fn scan(text: &[u8], format: &[u8], out: &mut Vec<u32>) -> i32 {
        if super::scan::skip_ws(text, 0) >= text.len() {
            return -1;
        }
        match format {
            b"%d" => match int(text, 0) {
                Some((v, _)) => {
                    out.push(v as u32);
                    1
                }
                None => 0,
            },
            b"%f" => match float(text, 0) {
                Some((v, _)) => {
                    out.push(v.to_bits());
                    1
                }
                None => 0,
            },
            b"%f %f %f" => {
                let mut i = 0;
                let mut n = 0;
                for _ in 0..3 {
                    match float(text, i) {
                        Some((v, j)) => {
                            out.push(v.to_bits());
                            i = j;
                            n += 1;
                        }
                        None => break,
                    }
                }
                n
            }
            b"%d %c" => match int(text, 0) {
                Some((v, j)) => {
                    out.push(v as u32);
                    match char_after_blank(text, j) {
                        Some((c, _)) => {
                            out.push(c as u32);
                            2
                        }
                        None => 1,
                    }
                }
                None => 0,
            },
            _ => 0,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The formats on what the install's font TXIs hold.
        #[test]
        fn the_txi_formats_scan_as_the_crt() {
            let mut out = Vec::new();
            assert_eq!(scan(b" 256\r\n", b"%d %c", &mut out), 1);
            assert_eq!(out, [256]);
            out.clear();
            assert_eq!(scan(b" 3 x\n", b"%d %c", &mut out), 2);
            assert_eq!(out, [3, b'x' as u32]);
            out.clear();
            assert_eq!(scan(b"\n", b"%d %c", &mut out), -1);
            out.clear();
            assert_eq!(scan(b"0.0390625 0.96875 0\r\n", b"%f %f %f", &mut out), 3);
            assert_eq!(out, [0.039_062_5f32.to_bits(), 0.968_75f32.to_bits(), 0]);
            out.clear();
            assert_eq!(scan(b" 0.12\n", b"%f", &mut out), 1);
            assert_eq!(out, [0.12f32.to_bits()]);
            out.clear();
            assert_eq!(scan(b" 1. 2.", b"%f %f %f", &mut out), 2);
            assert_eq!(out, [1.0f32.to_bits(), 2.0f32.to_bits()]);
            out.clear();
            assert_eq!(scan(b" abc", b"%f", &mut out), 0);
            assert_eq!(scan(b"-12x", b"%d", &mut out), 1);
            assert_eq!(out, [(-12i32) as u32]);
        }
    }
}
