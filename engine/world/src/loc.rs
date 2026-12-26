//! CExoLocString: a talk-table strref and a list of strings, one per language and gender, as
//! the game builds one from a GFF field (ReadFieldCExoLocString then AddString for each string).
//! AddString consults the talk table, so what ends up in the list depends on it: see
//! `Loc::add_string`.
//!
//! tsl-formats' `exo::locstring` is the same class at the CExoString level (every function of
//! it, base-reference checks it against the engine); the test below pins the two together.

use crate::gff::Reader;

/// The talk table as CExoLocString::GetString asks it for a strref's text: CTlkTable::Fetch
/// which runs FetchInternal without token parsing. Empty when there is no talk
/// table, no such string, or the entry has no text.
pub trait Talk {
    /// The text for `strref` from the normal (0) or alternate (1, female) files.
    fn fetch(&self, strref: u32, alternate: u8) -> Vec<u8>;
}

/// No talk table: every fetch is empty.
pub struct NoTalk;

impl Talk for NoTalk {
    fn fetch(&self, _: u32, _: u8) -> Vec<u8> {
        Vec::new()
    }
}

/// A CExoLocString's contents: the strref (-1 for none), each string (language * 2 + gender,
/// text up to its NUL) in list order, and the CExoLocStringInternal flag (+8) GetString sets
/// when it cached a string from the talk table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loc {
    pub strref: u32,
    pub strings: Vec<(u32, Vec<u8>)>,
    pub fetched: bool,
}

impl Default for Loc {
    /// CExoLocString: strref -1, no strings.
    fn default() -> Loc {
        Loc { strref: u32::MAX, strings: Vec::new(), fetched: false }
    }
}

/// The list key for a language and gender: language 0 always has gender 0.
fn key(language: i32, gender: u8) -> (u32, u8) {
    let gender = if language == 0 { 0 } else { gender };
    ((language as u32).wrapping_mul(2).wrapping_add(gender as u32), gender)
}

impl Loc {
    pub fn new(strref: u32) -> Loc {
        Loc { strref, ..Loc::default() }
    }

    /// CExoLocStringInternal::AddString: the key's string replaced, or appended.
    fn put(&mut self, key: u32, text: &[u8]) {
        match self.strings.iter_mut().find(|(k, _)| *k == key) {
            Some((_, t)) => *t = text.to_vec(),
            None => self.strings.push((key, text.to_vec())),
        }
    }

    /// CExoLocString::GetString: the string for the language and gender; without
    /// one, the strref's talk-table text, which (if not empty) is added to the list and sets
    /// the fetched flag (unless explicit non-fetched custom inline overrides already exist).
    pub fn get_string(&mut self, language: i32, gender: u8, talk: &dyn Talk) -> Vec<u8> {
        let (key, gender) = key(language, gender);
        if let Some((_, text)) = self.strings.iter().find(|(k, _)| *k == key) {
            return text.clone();
        }
        let text = talk.fetch(self.strref, gender);
        if !text.is_empty() {
            let had_custom = !self.fetched && !self.strings.is_empty();
            self.put(key, &text);
            if !had_custom {
                self.fetched = true;
            }
        }
        text
    }

    /// CExoLocString::AddString: the language's string removed, then GetString for
    /// it (which may add the talk table's text); a string equal to that is left as it is
    /// (keeping `fetched = true` so unmodified talk-table caches are not persisted on save),
    /// while an explicit custom override differing from the talk table replaces it and clears
    /// `fetched = false` so `loc_data` preserves the custom override.
    pub fn add_string(&mut self, language: i32, text: &[u8], gender: u8, talk: &dyn Talk) {
        let (key, gender) = key(language, gender);
        self.strings.retain(|(k, _)| *k != key);
        if self.get_string(language, gender, talk) != text {
            self.put(key, text);
            self.fetched = false;
        }
    }

    /// ReadFieldCExoLocString into a field: what was read (a new CExoLocString with the strref,
    /// then AddString(id / 2, text, id % 2) for each string in order), or a copy of `default`.
    pub fn read<R: Reader + ?Sized>(r: &R, s: u32, label: &str, default: &Loc, talk: &dyn Talk) -> (bool, Loc) {
        let (found, strref, strings) = r.loc_string(s, label.as_bytes());
        if found == 0 {
            return (false, default.clone());
        }
        let mut loc = Loc::new(strref);
        for (id, text) in strings {
            loc.add_string(id as i32 / 2, &text, (id as i32 % 2) as u8, talk);
        }
        (true, loc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct OneString;

    impl Talk for OneString {
        fn fetch(&self, strref: u32, _: u8) -> Vec<u8> {
            if strref == 7 { b"From the table".to_vec() } else { Vec::new() }
        }
    }

    #[test]
    fn add_string_without_a_talk_table_text() {
        let mut loc = Loc::new(u32::MAX);
        loc.add_string(0, b"", 0, &NoTalk);
        loc.add_string(1, b"Bonjour", 1, &NoTalk);
        loc.add_string(0, b"Hello", 1, &NoTalk);
        loc.add_string(1, b"Salut", 1, &NoTalk);
        // Language 0 drops its gender; a language's string replaces the old one at the end.
        assert_eq!(loc.strings, vec![(0, b"Hello".to_vec()), (3, b"Salut".to_vec())]);
        assert!(!loc.fetched);
    }

    #[test]
    fn add_string_with_a_talk_table_text() {
        // The table's text is cached by GetString; a string equal to it stays as the cache, an
        // empty one replaces it.
        let mut loc = Loc::new(7);
        loc.add_string(0, b"From the table", 0, &OneString);
        assert_eq!((loc.strings.clone(), loc.fetched), (vec![(0, b"From the table".to_vec())], true));
        let mut loc = Loc::new(7);
        loc.add_string(0, b"", 0, &OneString);
        assert_eq!((loc.strings, loc.fetched), (vec![(0, Vec::new())], false));
        let mut loc = Loc::new(7);
        loc.add_string(2, b"Other", 0, &OneString);
        assert_eq!((loc.strings.clone(), loc.fetched), (vec![(4, b"Other".to_vec())], false));
        // Custom override persists through loc_data, while pure talk-table cache is omitted.
        let custom_bytes = crate::save::gff::loc_data(&loc);
        assert_eq!(u32::from_le_bytes(custom_bytes[8..12].try_into().unwrap()), 1);
        let mut unmodified = Loc::new(7);
        assert_eq!(unmodified.get_string(0, 0, &OneString), b"From the table");
        assert!(unmodified.fetched);
        let cached_bytes = crate::save::gff::loc_data(&unmodified);
        assert_eq!(u32::from_le_bytes(cached_bytes[8..12].try_into().unwrap()), 0);
    }

    /// The text view agrees with tsl-formats' byte-level ExoLocString over random sequences of
    /// AddString and GetString, with a talk table that has texts, an empty text and nothing.
    #[test]
    fn agrees_with_the_exo_class() {
        use tsl_formats::exo::{ExoLocString, ExoString, TalkFetch};
        struct Both;
        impl Talk for Both {
            fn fetch(&self, strref: u32, alternate: u8) -> Vec<u8> {
                match strref {
                    7 => format!("table {alternate}").into_bytes(),
                    _ => Vec::new(),
                }
            }
        }
        impl TalkFetch for Both {
            fn fetch(&self, strref: u32, out: &mut ExoString, gender: u8) -> bool {
                if strref == 7 || strref == 8 {
                    out.assign_cstr(Some(&Talk::fetch(self, strref, gender)));
                    true
                } else {
                    false
                }
            }
        }
        let mut seed = 0x2545_f491u32;
        let mut next = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let texts: [&[u8]; 4] = [b"", b"Hello", b"table 0", b"table 1"];
        for _ in 0..500 {
            let strref = [7u32, 8, 9, u32::MAX][next(4) as usize];
            let mut loc = Loc::new(strref);
            let mut exo = ExoLocString::new();
            exo.strref = strref;
            for _ in 0..6 {
                let (language, gender) = (next(3) as i32, next(2) as u8);
                if next(2) == 0 {
                    let text = texts[next(4) as usize];
                    loc.add_string(language, text, gender, &Both);
                    exo.add_string(language, &ExoString::from_cstr(Some(text)), gender, Some(&Both));
                } else {
                    let got = loc.get_string(language, gender, &Both);
                    let mut out = ExoString::new();
                    exo.get_string(language, &mut out, gender, Some(&Both));
                    assert_eq!(got, out.text());
                }
                let exo_strings: Vec<(u32, Vec<u8>)> = exo.internal.list.iter().map(|(k, t)| (*k as u32, t.text().to_vec())).collect();
                assert_eq!(loc.strings, exo_strings);
                if loc.fetched {
                    assert_ne!(exo.internal.fetched, 0);
                }
            }
        }
    }
}
