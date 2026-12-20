//! [`crate::ResRef`] is the reader's view (lowercase text); [`ExoResRef`] is the game's object
//! the 16 bytes as each constructor and operator leaves them (not always lowercase, not always
//! NUL padded: `CResRef(char const *, n)` copies bytes as they are). `ExoResRef::to_resref`
//! gives the reader's view.
//!
//! `_tolower` is the CRT's in the "C" locale (see string.rs): 'A'..'Z' only. Some operators
//! pass it a sign-extended `char` and others an unsigned byte; for bytes >= 0x80 those differ
//! so the comparisons below never match a high byte against itself where the engine doesn't.
//!
//! The operators that return a CResRef by value (`operator=`, `operator+=`) also write the
//! result into a caller's block; here they return it.

use super::string::ExoString;

/// The game's CResRef: 16 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExoResRef(pub [u8; 16]);

/// `_tolower(int)` in the "C" locale: 'A'..'Z' + 0x20, everything else (negative values too) as is.
fn tolower(c: i32) -> i32 {
    if (c - 0x41) as u32 <= 0x19 { c + 0x20 } else { c }
}

#[derive(Clone, Debug, Default)]
pub struct ResRefStrRing {
    pub index: u32,
    pub bufs: [[u8; 17]; 4],
}

impl ExoResRef {
    /// CResRef::CResRef: 16 zeros.
    pub fn new() -> ExoResRef {
        ExoResRef([0; 16])
    }

    /// CResRef(CExoString const &): `operator=(CExoString const &)` into it.
    pub fn from_exo(text: &ExoString) -> ExoResRef {
        let mut r = ExoResRef::new();
        r.assign_exo(text);
        r
    }

    /// CResRef::CResRef(char const *): `operator=(char const *)` into it.
    pub fn from_cstr(text: Option<&[u8]>) -> ExoResRef {
        let mut r = ExoResRef::new();
        r.assign_cstr(text);
        r
    }

    pub fn from_array(src: &[u8; 16]) -> ExoResRef {
        let mut r = ExoResRef::new();
        r.assign_array(src);
        r
    }

    /// CResRef::CResRef(char const *, unsigned char n): a null pointer makes 16
    /// zeros; else n (16 when above 15) bytes copied as they are (`memcpy`, NULs and case
    /// included) and the rest zeroed. `src` must hold at least n bytes.
    pub fn from_bytes(src: Option<&[u8]>, n: u8) -> ExoResRef {
        let mut r = [0u8; 16];
        if let Some(s) = src {
            let n = if n > 15 { 16 } else { n as usize };
            r[..n].copy_from_slice(&s[..n]);
        }
        ExoResRef(r)
    }

    /// CResRef::CopyToString(CExoString &): the 16 bytes and a NUL, assigned with
    /// `operator=(char const *)`.
    pub fn copy_to_exo(&self, out: &mut ExoString) {
        let mut t = [0u8; 17];
        t[..16].copy_from_slice(&self.0);
        out.assign_cstr(Some(&t));
    }

    /// CResRef::CopyToString(char *): the 16 bytes and a NUL (17 bytes written).
    pub fn copy_to_bytes(&self) -> [u8; 17] {
        let mut t = [0u8; 17];
        t[..16].copy_from_slice(&self.0);
        t
    }

    /// CResRef::GetResRefStr: the next of four static buffers (index + 1, mod 4)
    /// the 16 bytes and a NUL; returns the index used.
    pub fn get_res_ref_str(&self, ring: &mut ResRefStrRing) -> usize {
        ring.index = ring.index.wrapping_add(1) & 3;
        let i = ring.index as usize;
        ring.bufs[i][..16].copy_from_slice(&self.0);
        ring.bufs[i][16] = 0;
        i
    }

    /// CResRef::IsValid: the first byte isn't NUL.
    pub fn is_valid(&self) -> bool {
        self.0[0] != 0
    }

    /// CResRef::GetLength: bytes before the first NUL, at most 16.
    pub fn get_length(&self) -> u8 {
        self.0.iter().position(|&b| b == 0).unwrap_or(16) as u8
    }

    /// CResRef::operator==(CResRef const &): `memcmp` of the 16 bytes.
    pub fn eq_ref(&self, other: &ExoResRef) -> bool {
        self.0 == other.0
    }

    /// CResRef::operator!=(CResRef const &): not `eq_ref`.
    pub fn ne_ref(&self, other: &ExoResRef) -> bool {
        !self.eq_ref(other)
    }

    /// (operator==(CExoString const &)): `memcmp(CStr, this, min(strlen + 1, 16))`:
    /// the text and its NUL when shorter than 16, else only the first 16 bytes; case matters.
    pub fn eq_exo(&self, text: &ExoString) -> bool {
        let t = text.cstr();
        let n = (t.len() + 1).min(16);
        let mut s = t.to_vec();
        s.push(0);
        s[..n] == self.0[..n]
    }

    /// CResRef::operator!=(CExoString const &): not `eq_exo`.
    pub fn ne_exo(&self, text: &ExoString) -> bool {
        !self.eq_exo(text)
    }

    /// CResRef::operator==(char const *): up to 16 bytes, `_tolower` of the text's
    /// signed char against `_tolower` of this's unsigned byte; equal at a common NUL or after 16.
    /// `text` is read up to 16 bytes or its NUL (a shorter slice reads as NUL padded).
    pub fn eq_cstr(&self, text: &[u8]) -> bool {
        for i in 0..16 {
            let a = tolower(*text.get(i).unwrap_or(&0) as i8 as i32);
            let b = tolower(self.0[i] as i32);
            if a != b {
                return false;
            }
            if a == 0 {
                return true;
            }
        }
        true
    }

    /// CResRef::operator!=(char const *): the same loop, the answers swapped.
    pub fn ne_cstr(&self, text: &[u8]) -> bool {
        !self.eq_cstr(text)
    }

    pub fn assign_raw16(&mut self, src: &[u8; 16]) -> ExoResRef {
        for (d, &c) in self.0.iter_mut().zip(src) {
            *d = tolower(c as i32) as u8;
        }
        *self
    }

    pub fn assign_array(&mut self, src: &[u8; 16]) -> ExoResRef {
        self.0 = *src;
        for i in 0..16 {
            if self.0[i] == 0 {
                for b in &mut self.0[i + 1..] {
                    *b = 0;
                }
                break;
            }
            self.0[i] = tolower(self.0[i] as i32) as u8;
        }
        *self
    }

    /// CResRef::operator=(CExoString const &): zeroed, then the first min(strlen, 16)
    /// bytes copied and lowered (unsigned `_tolower`).
    pub fn assign_exo(&mut self, text: &ExoString) -> ExoResRef {
        self.0 = [0; 16];
        let t = text.text();
        let n = t.len().min(16);
        for (d, &c) in self.0.iter_mut().zip(&t[..n]) {
            *d = tolower(c as i32) as u8;
        }
        *self
    }

    /// CResRef::operator=(char const *): zeroed, then up to 16 bytes before the NUL
    /// `_tolower` of the signed char (None: a null pointer, all zeros).
    pub fn assign_cstr(&mut self, text: Option<&[u8]>) -> ExoResRef {
        self.0 = [0; 16];
        if let Some(t) = text {
            for i in 0..16 {
                let c = *t.get(i).unwrap_or(&0);
                if c == 0 {
                    break;
                }
                self.0[i] = tolower(c as i8 as i32) as u8;
            }
        }
        *self
    }

    /// CResRef::operator+=(CExoString const &): CopyToString, `operator+`, LowerCase
    /// then zeroed and the first min(strlen, 16) bytes of the result copied.
    pub fn add_assign(&mut self, other: &ExoString) -> ExoResRef {
        let mut s = ExoString::new();
        self.copy_to_exo(&mut s);
        let sum = s.concat(other);
        s.assign(&sum);
        let low = s.lower_case();
        s.assign(&low);
        self.0 = [0; 16];
        let t = s.text();
        let n = t.len().min(16);
        self.0[..n].copy_from_slice(&t[..n]);
        *self
    }

    /// The reader's view: up to the NUL, lowercased.
    pub fn to_resref(&self) -> crate::ResRef {
        crate::ResRef::from_bytes(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(t: &[u8]) -> ExoResRef {
        let mut a = [0u8; 16];
        a[..t.len()].copy_from_slice(t);
        ExoResRef(a)
    }

    #[test]
    fn assignments() {
        let mut x = ExoResRef::new();
        assert_eq!(x.assign_cstr(Some(b"P_HK47_and_more_than_16")), r(b"p_hk47_and_more_"));
        assert_eq!(x.assign_exo(&ExoString::from_cstr(Some(b"AbC"))), r(b"abc"));
        assert_eq!(ExoResRef::from_bytes(Some(b"AB\0x"), 4), r(b"AB\0x"));
        assert_eq!(ExoResRef::from_bytes(None, 4), ExoResRef::new());
        assert_eq!(ExoResRef::from_array(b"AB\0CDEFGHIJKLMNO"), r(b"ab"));
        assert_eq!(x.assign_raw16(b"AB\0CDEFGHIJKLMNO"), r(b"ab\0cdefghijklmno"));
        let mut y = r(b"ABC");
        assert_eq!(y.add_assign(&ExoString::from_cstr(Some(b"_DEF"))), r(b"abc_def"));
        let mut z = r(b"0123456789abcdef");
        assert_eq!(z.add_assign(&ExoString::from_cstr(Some(b"X"))), r(b"0123456789abcdef"));
    }

    #[test]
    fn comparisons() {
        let x = r(b"abc");
        assert!(x.eq_cstr(b"ABC") && !x.eq_cstr(b"abcd") && x.ne_cstr(b"ab"));
        // A high byte: the text's sign-extended char never equals this's unsigned byte.
        let h = r(b"\xe9");
        assert!(!h.eq_cstr(b"\xe9"));
        assert!(x.eq_exo(&ExoString::from_cstr(Some(b"abc"))));
        assert!(!x.eq_exo(&ExoString::from_cstr(Some(b"ABC"))));
        assert!(r(b"0123456789abcdef").eq_exo(&ExoString::from_cstr(Some(b"0123456789abcdefXYZ"))));
        assert!(ExoResRef::new().eq_exo(&ExoString::new()));
        assert_eq!(x.get_length(), 3);
        assert_eq!(r(b"0123456789abcdef").get_length(), 16);
        let mut ring = ResRefStrRing::default();
        assert_eq!(x.get_res_ref_str(&mut ring), 1);
        assert_eq!(&ring.bufs[1][..4], b"abc\0");
    }
}
