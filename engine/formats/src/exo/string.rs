//! The game's string is two words: a heap pointer and, at +4, the size of the block the
//! constructors allocated for it (strlen + 1), not the text's length. `operator=` keeps an old
//! buffer that is big enough, so a string's block can hold leftovers after its NUL and its +4
//! can be larger than its text needs. [`ExoString`] keeps both exactly: `buf` is the block as
//! allocated (None: the null pointer), `size` the +4 word, and every function below writes the
//! same bytes into it that the engine writes into its block. Text is read up to the first NUL, as
//! the game's `strlen` reads it.
//!
//! Characters are the game's `char`: signed. The case functions (UpperCase, LowerCase
//! CompareNoCase) fold only 'A'..'Z' / 'a'..'z' by their own comparisons; the CRT ones
//! (`_stricmp`, `_strnicmp`, `_tolower` in CResRef) run in the "C" locale, as the game leaves it
//! for every language but Polish (CClientExoApp::StartServices calls setlocale(LC_CTYPE
//! "Polish_Poland.1250") only for language 5), so they fold ASCII only as well.

use super::printf::{self, Arg};

/// A CExoString: the heap block (None: a null pointer) and the +4 word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExoString {
    /// The block as allocated: its length is the allocation's size.
    pub buf: Option<Vec<u8>>,
    /// +4: the size the constructors and `operator=` record (strlen + 1 when they allocate).
    pub size: u32,
}

/// `strlen` of a block (a block without a NUL reads to its end).
fn strlen(buf: &[u8]) -> usize {
    buf.iter().position(|&b| b == 0).unwrap_or(buf.len())
}

/// A block holding `text` and its NUL, the way `new char[len + 1]` + `strcpy` leave it.
fn block(text: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(text.len() + 1);
    b.extend_from_slice(text);
    b.push(0);
    b
}

/// `strcpy(dst, src)` into an existing block (the text and its NUL; the rest is left).
fn strcpy_into(dst: &mut Vec<u8>, src: &[u8]) {
    if dst.len() < src.len() + 1 {
        // the engine would write past its block; the model grows instead (never on the paths
        // the functions take: they allocate or check +4 first).
        dst.resize(src.len() + 1, 0);
    }
    dst[..src.len()].copy_from_slice(src);
    dst[src.len()] = 0;
}

/// `strncpy(dst, src, n)`: `src` up to its NUL, then NULs up to `n`.
fn strncpy_into(dst: &mut [u8], src: &[u8], n: usize) {
    let take = strlen(src).min(n);
    dst[..take].copy_from_slice(&src[..take]);
    for b in &mut dst[take..n] {
        *b = 0;
    }
}

/// Signed `char` comparison helpers.
fn is_upper(c: u8) -> bool {
    (c as i8) >= b'A' as i8 && (c as i8) <= b'Z' as i8
}
fn is_lower(c: u8) -> bool {
    (c as i8) >= b'a' as i8 && (c as i8) <= b'z' as i8
}

/// `__ascii_tolower` on an unsigned byte (the "C" locale's `_stricmp`/`_strnicmp`).
fn ascii_lower(c: u8) -> u8 {
    if c.is_ascii_uppercase() { c + 0x20 } else { c }
}

/// `__ascii_stricmp(a, b)` (the "C" locale): bytes compared after folding 'A'..'Z', unsigned.
pub fn ascii_stricmp(a: &[u8], b: &[u8]) -> i32 {
    let (mut i, mut f, mut l);
    i = 0;
    loop {
        f = ascii_lower(*a.get(i).unwrap_or(&0)) as i32;
        l = ascii_lower(*b.get(i).unwrap_or(&0)) as i32;
        i += 1;
        if f == 0 || f != l {
            break;
        }
    }
    f - l
}

/// `__ascii_strnicmp(a, b, n)`.
pub fn ascii_strnicmp(a: &[u8], b: &[u8], n: usize) -> i32 {
    if n == 0 {
        return 0;
    }
    let (mut f, mut l);
    let mut i = 0;
    loop {
        f = ascii_lower(*a.get(i).unwrap_or(&0)) as i32;
        l = ascii_lower(*b.get(i).unwrap_or(&0)) as i32;
        i += 1;
        if i >= n || f == 0 || f != l {
            break;
        }
    }
    f - l
}

/// `strcmp` (unsigned bytes).
fn strcmp(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0;
    loop {
        let (x, y) = (*a.get(i).unwrap_or(&0), *b.get(i).unwrap_or(&0));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            return 0;
        }
        i += 1;
    }
}

impl ExoString {
    /// CExoString::CExoString: null pointer, +4 = 0.
    pub fn new() -> ExoString {
        ExoString { buf: None, size: 0 }
    }

    /// CExoString::CExoString(char const *): a null or empty text makes a null
    /// string; else a strlen + 1 block.
    pub fn from_cstr(text: Option<&[u8]>) -> ExoString {
        match text {
            Some(t) if strlen(t) != 0 => {
                let t = &t[..strlen(t)];
                ExoString { buf: Some(block(t)), size: t.len() as u32 + 1 }
            }
            _ => ExoString::new(),
        }
    }

    /// CExoString::CExoString(CExoString const &): the other's text in a new
    /// strlen + 1 block (its leftovers and +4 are not copied); empty or null makes null.
    pub fn from_exo(other: &ExoString) -> ExoString {
        if other.buf.is_none() {
            return ExoString::new();
        }
        ExoString::from_cstr(Some(other.text()))
    }

    pub fn string_copy(&self) -> ExoString {
        ExoString::from_exo(&ExoString::from_exo(self))
    }

    /// CExoString::CExoString(char const *, int n): n < 1 makes a null string; else
    /// an n + 1 block: `strncpy(block, text, n)` (NUL padded up to n) and a NUL at n. `text` is
    /// the source as `strncpy` reads it (up to its NUL).
    pub fn from_counted(text: &[u8], n: i32) -> ExoString {
        if n < 1 {
            return ExoString::new();
        }
        let n = n as usize;
        let mut b = vec![0u8; n + 1];
        strncpy_into(&mut b, text, n);
        b[n] = 0;
        ExoString { buf: Some(b), size: n as u32 + 1 }
    }

    /// CExoString::CExoString(int): `sprintf("%i")` into a block of strlen + 1.
    pub fn from_int(value: i32) -> ExoString {
        let t = value.to_string().into_bytes();
        ExoString { size: t.len() as u32 + 1, buf: Some(block(&t)) }
    }

    /// CExoString::~CExoString: a held block is freed (+4 set to 0 first, then the
    /// pointer nulled); a null string is left as it is (its +4 too).
    pub fn destroy(&mut self) {
        if self.buf.is_some() {
            self.size = 0;
            self.buf = None;
        }
    }

    /// The text up to its NUL (empty for a null pointer).
    pub fn text(&self) -> &[u8] {
        match &self.buf {
            Some(b) => &b[..strlen(b)],
            None => &[],
        }
    }

    /// `strlen` of the text (0 for a null pointer, as the callers guard it).
    pub fn len(&self) -> usize {
        self.text().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_null(&self) -> bool {
        self.buf.is_none()
    }

    /// CExoString::operator=(CExoString const &). Assigning a string to itself does
    /// nothing in the engine (`this == &other`); Rust's borrows rule that call out.
    /// - a held block goes when `other` is null or +4 < strlen(other) + 1 (+4 zeroed first)
    /// - `other` null or empty: a held block goes and +4 = 0
    /// - else, without a block, a strlen + 1 block (+4 = strlen + 1); then `strcpy` (a bigger old
    /// block keeps its +4 and the bytes after the new NUL).
    pub fn assign(&mut self, other: &ExoString) {
        let src = other.text().to_vec();
        if self.buf.is_some() && (other.buf.is_none() || (self.size as usize) < src.len() + 1) {
            self.size = 0;
            self.buf = None;
        }
        if other.buf.is_none() || (src.len() as i32) < 1 {
            if self.buf.is_some() {
                self.buf = None;
                self.size = 0;
            }
        } else {
            if self.buf.is_none() {
                self.size = src.len() as u32 + 1;
                self.buf = Some(vec![0; src.len() + 1]);
            }
            strcpy_into(self.buf.as_mut().unwrap(), &src);
        }
    }

    /// CExoString::operator=(char const *): as the CExoString one, from a C string
    /// (None: a null pointer).
    pub fn assign_cstr(&mut self, text: Option<&[u8]>) {
        let src = text.map(|t| t[..strlen(t)].to_vec());
        if self.buf.is_some() && (src.is_none() || (self.size as usize) < src.as_ref().unwrap().len() + 1) {
            self.size = 0;
            self.buf = None;
        }
        match src {
            Some(s) if (s.len() as i32) > 0 => {
                if self.buf.is_none() {
                    self.size = s.len() as u32 + 1;
                    self.buf = Some(vec![0; s.len() + 1]);
                }
                strcpy_into(self.buf.as_mut().unwrap(), &s);
            }
            _ => {
                if self.buf.is_some() {
                    self.buf = None;
                    self.size = 0;
                }
            }
        }
    }

    /// "Empty" as the comparison operators test it: null, or a block whose first byte is NUL.
    fn blank(&self) -> bool {
        self.buf.is_none() || self.text().is_empty()
    }

    /// CExoString::operator==(CExoString const &) (named TypeMatch by the CRT
    /// signature match): with either side null, equal when both are null or either side is a
    /// non-null empty block; else `strcmp`.
    pub fn eq_exo(&self, other: &ExoString) -> bool {
        if self.buf.is_none() || other.buf.is_none() {
            (self.buf.is_none() && other.buf.is_none())
                || (self.buf.is_some() && self.text().is_empty())
                || (other.buf.is_some() && other.text().is_empty())
        } else {
            strcmp(self.text(), other.text()) == 0
        }
    }

    /// CExoString::operator==(char const *): as `eq_exo` with a C string.
    pub fn eq_cstr(&self, text: Option<&[u8]>) -> bool {
        match text {
            Some(t) if self.buf.is_some() => strcmp(self.text(), &t[..strlen(t)]) == 0,
            _ => {
                (self.buf.is_none() && text.is_none())
                    || (self.buf.is_some() && self.text().is_empty())
                    || text.is_some_and(|t| strlen(t) == 0)
            }
        }
    }

    /// CExoString::operator!=(CExoString const &): with either side null, different
    /// unless both are blank (null or empty); else `strcmp`.
    pub fn ne_exo(&self, other: &ExoString) -> bool {
        if self.buf.is_none() || other.buf.is_none() {
            !(self.blank() && other.blank())
        } else {
            strcmp(self.text(), other.text()) != 0
        }
    }

    /// CExoString::operator!=(char const *).
    pub fn ne_cstr(&self, text: Option<&[u8]>) -> bool {
        match text {
            Some(t) if self.buf.is_some() => strcmp(self.text(), &t[..strlen(t)]) != 0,
            _ => !(self.blank() && text.is_none_or(|t| strlen(t) == 0)),
        }
    }

    /// CExoString::operator<: with either side null, `other` not blank; else strcmp < 0.
    pub fn lt(&self, other: &ExoString) -> bool {
        if self.buf.is_none() || other.buf.is_none() { !other.blank() } else { strcmp(self.text(), other.text()) < 0 }
    }

    /// CExoString::operator>: with either side null, `self` not blank; else strcmp > 0.
    pub fn gt(&self, other: &ExoString) -> bool {
        if self.buf.is_none() || other.buf.is_none() { !self.blank() } else { strcmp(self.text(), other.text()) > 0 }
    }

    /// CExoString::operator<=: with either side null, true when both are null, `self`
    /// is a non-null empty block, or `other` is non-null (whatever its text); else strcmp < 1.
    pub fn le(&self, other: &ExoString) -> bool {
        if self.buf.is_none() || other.buf.is_none() {
            (self.buf.is_none() && other.buf.is_none()) || (self.buf.is_some() && self.text().is_empty()) || other.buf.is_some()
        } else {
            strcmp(self.text(), other.text()) < 1
        }
    }

    /// CExoString::operator>=: with either side null, true when both are null
    /// `other` is a non-null empty block, or `self` is non-null; else strcmp > -1.
    pub fn ge(&self, other: &ExoString) -> bool {
        if self.buf.is_none() || other.buf.is_none() {
            (self.buf.is_none() && other.buf.is_none()) || (other.buf.is_some() && other.text().is_empty()) || self.buf.is_some()
        } else {
            strcmp(self.text(), other.text()) > -1
        }
    }

    /// CExoString::operator: the byte at a non-negative index below strlen, else 0.
    pub fn at(&self, index: i32) -> u8 {
        if index >= 0 && self.buf.is_some() && (index as usize) < self.len() { self.text()[index as usize] } else { 0 }
    }

    /// CExoString::operator+: both texts in a local block (`strcpy` + `strcat`), returned
    /// through the copy constructor (a strlen + 1 block; null when both are empty).
    pub fn concat(&self, other: &ExoString) -> ExoString {
        let mut t = self.text().to_vec();
        t.extend_from_slice(other.text());
        ExoString::from_cstr(Some(&t))
    }

    pub fn cstr(&self) -> &[u8] {
        self.text()
    }

    /// CExoString::Find(CExoString const &, int start): -1 for a null string, a null
    /// pattern or a negative start, or a start past the text's end; else the naive search from
    /// `start` (a mismatch moves the candidate on by one and restarts the pattern), the offset of
    /// the first match, or -1. An empty (non-null) pattern matches at `start`.
    pub fn find(&self, pattern: &ExoString, start: i32) -> i32 {
        if self.buf.is_none() || pattern.buf.is_none() || start < 0 {
            return -1;
        }
        let s = self.text();
        let p = pattern.text();
        let at = |i: usize| *s.get(i).unwrap_or(&0);
        let pat = |i: usize| *p.get(i).unwrap_or(&0);
        let mut base = 0usize;
        for _ in 0..start {
            if at(base) == 0 {
                return -1;
            }
            base += 1;
        }
        let mut k = 0usize;
        while at(base + k) != 0 {
            if pat(k) == 0 {
                return base as i32;
            }
            if at(base + k) == pat(k) {
                k += 1;
            } else {
                base += 1;
                k = 0;
            }
        }
        if pat(k) == 0 { base as i32 } else { -1 }
    }

    /// CExoString::Find(char, int start): the index of the first `c` at or after
    /// `start` (signed char compare: a byte), -1 when none, the string is null, `start` < 0 or
    /// past the end. `c` = 0 is never found.
    pub fn find_char(&self, c: u8, start: i32) -> i32 {
        if self.buf.is_none() || start < 0 {
            return -1;
        }
        let s = self.text();
        if start as usize > s.len() {
            return -1;
        }
        for (i, &b) in s.iter().enumerate().skip(start as usize) {
            if b == c {
                return i as i32;
            }
        }
        -1
    }

    /// Format (`Format(CExoString *, char const *,...)`): `_vsnprintf` into the
    /// static buffer, then: without a block or
    /// with +4 < n + 1, a new n + 1 block (+4 = n + 1; an old one freed); `strncpy(block, text, n)`
    /// and a NUL at n. A bigger old block keeps its +4 and its bytes after n + 1. None when the
    /// format asks for what `printf` doesn't support here (see printf.rs).
    pub fn format(&mut self, fmt: &[u8], args: &[Arg]) -> Option<()> {
        let text = printf::sprintf(fmt, args)?;
        let n = text.len();
        if self.buf.is_none() || (self.size as usize) < n + 1 {
            self.size = n as u32 + 1;
            self.buf = Some(vec![0; n + 1]);
        }
        let b = self.buf.as_mut().unwrap();
        strncpy_into(b, &text, n);
        b[n] = 0;
        Some(())
    }

    pub fn insert(&mut self, other: &ExoString, at: i32) {
        if other.buf.is_none() {
            return;
        }
        let o = other.text();
        let len = self.len();
        if o.is_empty() || at < 0 || (at as usize) >= len {
            return;
        }
        let at = at as usize;
        let s = self.text().to_vec();
        let mut b = vec![0u8; len + 1 + o.len()];
        b[..at].copy_from_slice(&s[..at]);
        b[at..at + o.len()].copy_from_slice(o);
        b[at + o.len()..at + o.len() + (len - at)].copy_from_slice(&s[at..]);
        b[len + o.len()] = 0;
        self.buf = Some(b);
    }

    /// CExoString::Left: the first `n` bytes (all of them when n > strlen); null for a
    /// null or empty string or n < 0; the result through the copy constructor.
    pub fn left(&self, n: i32) -> ExoString {
        if self.buf.is_none() || n < 0 || self.is_empty() {
            return ExoString::new();
        }
        let take = (n as usize).min(self.len());
        ExoString::from_cstr(Some(&self.text()[..take]))
    }

    /// CExoString::Right: the last `n` bytes, as `left`.
    pub fn right(&self, n: i32) -> ExoString {
        if self.buf.is_none() || n < 0 || self.is_empty() {
            return ExoString::new();
        }
        let len = self.len();
        let take = (n as usize).min(len);
        ExoString::from_cstr(Some(&self.text()[len - take..]))
    }

    /// CExoString::SubString(start, count): null for a null string, start < 0
    /// start at or past strlen, or count = 0; a negative count means "to the end". the engine clamps the count into
    /// a local it never uses and copies with `strncpy(count)`, which stops at the text's NUL: the
    /// result is the same text, through the copy constructor.
    pub fn sub_string(&self, start: i32, count: i32) -> ExoString {
        if self.buf.is_none() {
            return ExoString::new();
        }
        let len = self.len();
        if start < 0 || (start as usize) >= len || count == 0 {
            return ExoString::new();
        }
        let start = start as usize;
        let count = if count < 0 { len - start } else { count as usize };
        let end = start + count.min(len - start);
        ExoString::from_cstr(Some(&self.text()[start..end]))
    }

    /// CExoString::LowerCase: 'A'..'Z' (signed char compare) + 0x20, the rest as is.
    pub fn lower_case(&self) -> ExoString {
        if self.buf.is_none() {
            return ExoString::new();
        }
        let t: Vec<u8> = self.text().iter().map(|&c| if is_upper(c) { c + 0x20 } else { c }).collect();
        ExoString::from_cstr(Some(&t))
    }

    /// CExoString::UpperCase: 'a'..'z' - 0x20.
    pub fn upper_case(&self) -> ExoString {
        if self.buf.is_none() {
            return ExoString::new();
        }
        let t: Vec<u8> = self.text().iter().map(|&c| if is_lower(c) { c - 0x20 } else { c }).collect();
        ExoString::from_cstr(Some(&t))
    }

    /// CExoString::CompareNoCase(CExoString const &): both null equal, one null not
    /// else the same length and, byte for byte, equal or an upper-case letter on one side with
    /// its lower case on the other.
    pub fn compare_no_case(&self, other: &ExoString) -> bool {
        match (&other.buf, &self.buf) {
            (None, None) => true,
            (None, _) | (_, None) => false,
            _ => {
                let (a, b) = (other.text(), self.text());
                if a.len() != b.len() {
                    return false;
                }
                for (&x, &y) in a.iter().zip(b) {
                    if x != y {
                        let ok = if !is_upper(x) {
                            is_upper(y) && (y as i8 as i32 + 0x20) == x as i8 as i32
                        } else {
                            (x as i8 as i32 + 0x20) == y as i8 as i32
                        };
                        if !ok {
                            return false;
                        }
                    }
                }
                true
            }
        }
    }

    /// CExoString::CompareNoCase(char const *): both null equal, one null not; else
    /// `_stricmp(text, self) == 0`.
    pub fn compare_no_case_cstr(&self, text: Option<&[u8]>) -> bool {
        match (text, &self.buf) {
            (None, None) => true,
            (None, _) | (_, None) => false,
            (Some(t), Some(_)) => ascii_stricmp(&t[..strlen(t)], self.text()) == 0,
        }
    }

    pub fn compare_no_case_n(&self, other: &ExoString, n: u32) -> bool {
        if self.buf.is_none() {
            return false;
        }
        ascii_strnicmp(other.cstr(), self.text(), n as usize) == 0
    }

    pub fn strip_non_alpha_numeric(&mut self, lower: bool, at_dot: bool, punctuation: bool) {
        let len0 = self.len();
        if self.buf.is_none() || len0 == 0 {
            return;
        }
        let mut set: Vec<u8> = if lower { STRIP_LOWER.to_vec() } else { STRIP_ALNUM.to_vec() };
        if at_dot {
            set.extend_from_slice(STRIP_AT_DOT);
        }
        if punctuation {
            set.extend_from_slice(STRIP_PUNCTUATION);
        }
        let b = self.buf.as_mut().unwrap();
        let mut len = len0;
        let mut i: usize = 0;
        while i < len {
            if lower && (b[i] as i8) > b'@' as i8 && (b[i] as i8) < b'[' as i8 {
                b[i] += 0x20;
            }
            // strchr(set, c): the set's own NUL matches c = 0 (never here: i < len).
            if !set.contains(&b[i]) {
                for k in i..len {
                    b[k] = b[k + 1];
                }
                len -= 1;
                continue;
            }
            i += 1;
        }
    }
}

pub const STRIP_ALNUM: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
pub const STRIP_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789'\xdf\xe9\xc9\xe8\xc8\xc7\xe7\xf9\xd9\xf1\xd1\xe0\xc0\xc4\xe4\xdc\xfc\xd6\xf6_-";
pub const STRIP_AT_DOT: &[u8] = b"@.";
pub const STRIP_PUNCTUATION: &[u8] = b".',\xdf\xe9\xc9\xe8\xc8\xc7\xe7\xf9\xd9\xf1\xd1\xe0\xc0\xc4\xe4\xdc\xfc\xd6\xf6_- ";

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> ExoString {
        ExoString::from_cstr(Some(t.as_bytes()))
    }

    fn with_block(text: &[u8], size: u32, block_len: usize) -> ExoString {
        let mut b = vec![0xcd; block_len];
        b[..text.len()].copy_from_slice(text);
        b[text.len()] = 0;
        ExoString { buf: Some(b), size }
    }

    #[test]
    fn constructors_record_strlen_plus_one() {
        assert_eq!(s("abc"), ExoString { buf: Some(b"abc\0".to_vec()), size: 4 });
        assert_eq!(ExoString::from_cstr(Some(b"")), ExoString::new());
        assert_eq!(ExoString::from_cstr(None), ExoString::new());
        // strncpy pads to n; +4 is n + 1 whatever the text's length.
        assert_eq!(ExoString::from_counted(b"ab", 4), ExoString { buf: Some(b"ab\0\0\0".to_vec()), size: 5 });
        assert_eq!(ExoString::from_counted(b"abcdef", 3), ExoString { buf: Some(b"abc\0".to_vec()), size: 4 });
        assert_eq!(ExoString::from_counted(b"abc", 0), ExoString::new());
        assert_eq!(ExoString::from_int(-42).text(), b"-42");
        assert_eq!(ExoString::from_int(-42).size, 4);
    }

    #[test]
    fn assignment_keeps_a_big_enough_block() {
        // operator=: +4 = 8 >= 3 + 1, so the block, its +4 and its leftovers stay.
        let mut a = with_block(b"seven!!", 8, 8);
        a.assign(&s("abc"));
        assert_eq!(a, ExoString { buf: Some(b"abc\0n!!\0".to_vec()), size: 8 });
        // Too small: a new strlen + 1 block.
        let mut a = with_block(b"ab", 3, 3);
        a.assign(&s("abcd"));
        assert_eq!(a, s("abcd"));
        // Empty or null source: the block goes, +4 = 0.
        let mut a = with_block(b"ab", 3, 3);
        a.assign(&ExoString::from_cstr(None));
        assert_eq!(a, ExoString::new());
        let mut a = with_block(b"ab", 3, 3);
        a.assign_cstr(Some(b""));
        assert_eq!(a, ExoString::new());
        // A null string's +4 survives the destructor; a held one's doesn't.
        let mut n = ExoString { buf: None, size: 9 };
        n.destroy();
        assert_eq!(n.size, 9);
    }

    #[test]
    fn comparisons_treat_null_and_empty_as_expected() {
        let null = ExoString::new();
        let empty = ExoString { buf: Some(vec![0]), size: 1 };
        let x = s("x");
        assert!(null.eq_exo(&empty) && empty.eq_exo(&null) && null.eq_exo(&null));
        assert!(!null.eq_exo(&x));
        // operator== with either side null: an empty block on EITHER side makes them equal,
        // even against a non-empty text.
        assert!(empty.eq_exo(&ExoString::new()));
        assert!(!null.ne_exo(&empty));
        assert!(null.ne_exo(&x));
        // operator<= with a null side: true whenever the right side is non-null.
        assert!(null.le(&x) && !x.le(&null) && empty.le(&null));
        assert!(x.ge(&null) && !null.ge(&x) && null.ge(&empty));
        assert!(null.lt(&x) && !null.lt(&empty) && x.gt(&null));
        assert!(s("abc").lt(&s("abd")) && s("b").gt(&s("a")));
        assert!(x.eq_cstr(Some(b"x")) && null.eq_cstr(Some(b"")) && !null.eq_cstr(Some(b"x")));
    }

    #[test]
    fn find_and_index() {
        let t = s("aaab");
        assert_eq!(t.find(&s("aab"), 0), 1);
        assert_eq!(t.find(&s("b"), 3), 3);
        assert_eq!(t.find(&s("b"), 5), -1);
        assert_eq!(t.find(&ExoString { buf: Some(vec![0]), size: 1 }, 2), 2);
        assert_eq!(t.find(&ExoString::new(), 0), -1);
        assert_eq!(t.find_char(b'b', 0), 3);
        assert_eq!(t.find_char(b'a', 4), -1);
        assert_eq!(t.at(1), b'a');
        assert_eq!(t.at(4), 0);
        assert_eq!(t.at(-1), 0);
    }

    #[test]
    fn slices_and_case() {
        let t = s("Hello");
        assert_eq!(t.left(2), s("He"));
        assert_eq!(t.left(9), s("Hello"));
        assert_eq!(t.right(3), s("llo"));
        assert_eq!(t.sub_string(1, -1), s("ello"));
        assert_eq!(t.sub_string(1, 99), s("ello"));
        assert_eq!(t.sub_string(5, 1), ExoString::new());
        assert_eq!(t.sub_string(0, 0), ExoString::new());
        assert_eq!(s("aZ\u{e9}").upper_case().text(), "AZ\u{e9}".as_bytes());
        assert_eq!(t.lower_case(), s("hello"));
        assert!(s("ABC").compare_no_case(&s("abc")));
        assert!(!s("A[").compare_no_case(&s("a{")));
        // the game's own fold: '@' and '' differ by 0x20 but '@' isn't upper case.
        assert!(!s("@").compare_no_case(&s("`")));
        assert!(s("Tag").compare_no_case_cstr(Some(b"tAG")));
        assert!(!ExoString::new().compare_no_case_cstr(Some(b"")));
        assert!(s("abcdef").compare_no_case_n(&s("ABCxyz"), 3));
        assert!(!ExoString::new().compare_no_case_n(&ExoString::new(), 3));
    }

    #[test]
    fn concat_insert_and_strip() {
        assert_eq!(s("ab").concat(&s("cd")), s("abcd"));
        assert_eq!(ExoString::new().concat(&ExoString::new()), ExoString::new());
        let mut t = with_block(b"abcd", 9, 9);
        t.insert(&s("XY"), 1);
        assert_eq!(t, ExoString { buf: Some(b"aXYbcd\0".to_vec()), size: 9 });
        let mut u = s("A b-C!");
        u.strip_non_alpha_numeric(false, false, false);
        assert_eq!(u.buf.as_deref(), Some(&b"AbC\0\0\0\0"[..]));
        let mut u = s("A b-C!");
        u.strip_non_alpha_numeric(true, false, true);
        assert_eq!(u.text(), b"a b-c");
    }

    #[test]
    fn format_reuses_a_big_enough_block() {
        let mut t = with_block(b"0123456789", 11, 11);
        t.format(b"%d-%s", &[Arg::Int(7), Arg::Str(Some(b"x"))]).unwrap();
        assert_eq!(t, ExoString { buf: Some([&b"7-x\0"[..], b"456789\0"].concat()), size: 11 });
        let mut t = ExoString::new();
        t.format(b"%05.1f", &[Arg::Double(2.25)]).unwrap();
        assert_eq!(t, s("002.3"));
    }
}
