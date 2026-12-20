//! The game's object is two words: a pointer to a CExoLocStringInternal (a CExoLinkedList of
//! 0xc-byte nodes {int id, CExoString text}, +4 the node count, +8 the flag GetString sets when it
//! cached a talk-table text) and, at +4, the strref. A node's id is `language * 2 + gender`, the
//! gender forced to 0 for language 0. The linked list and its nodes are a `Vec` here, in list
//! order; the texts are [`ExoString`]s so that their blocks and +4 follow the game's `operator=`.
//!
//! tsl-world's `loc::Loc` is the text-level view of the same class (what a loaded object keeps)
//! its tests pin it to this one.
//!
//! The talk table is the global CTlkTable: None when it is null, which makes the
//! fallbacks find nothing.

use super::string::ExoString;

/// CTlkTable::Fetch as CExoLocString calls it: `strref`'s text from the normal (0)
/// or alternate (1) file into `out` (with `operator=`), true when found.
pub trait TalkFetch {
    fn fetch(&self, strref: u32, out: &mut ExoString, gender: u8) -> bool;
}

/// CExoLocStringInternal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExoLocStringInternal {
    /// The nodes, head first.
    pub list: Vec<(i32, ExoString)>,
    /// +4.
    pub count: u32,
    /// +8: a talk-table text was cached by GetString.
    pub fetched: u32,
}

/// CExoLocString.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExoLocString {
    /// +0.
    pub internal: ExoLocStringInternal,
    /// +4.
    pub strref: u32,
}

/// The node id the engine computes: `(language == 0? 0 : gender) + language * 2`.
pub fn key(language: i32, gender: u8) -> i32 {
    let g = if language == 0 { 0 } else { gender as i32 };
    g.wrapping_add(language.wrapping_mul(2))
}

impl ExoLocStringInternal {
    /// CExoLocStringInternal::CExoLocStringInternal: an empty list, count 0, flag 0.
    pub fn new() -> ExoLocStringInternal {
        ExoLocStringInternal::default()
    }

    pub fn add_string(&mut self, id: i32, text: &ExoString) -> bool {
        if let Some((_, t)) = self.list.iter_mut().find(|(k, _)| *k == id) {
            t.assign(text);
            return true;
        }
        let mut t = ExoString::new();
        t.assign(text);
        self.list.push((id, t));
        self.count = self.count.wrapping_add(1);
        true
    }

    /// CExoLocStringInternal::Assign: cleared, every node of `other` copied in order
    /// (new nodes assigned the texts), then the flag copied.
    pub fn assign(&mut self, other: &ExoLocStringInternal) {
        self.clear();
        for (id, text) in &other.list {
            let mut t = ExoString::new();
            t.assign(text);
            self.count = self.count.wrapping_add(1);
            self.list.push((*id, t));
        }
        self.fetched = other.fetched;
    }

    /// CExoLocStringInternal::ClearLocString: every node removed, count 0 (the flag
    /// stays).
    pub fn clear(&mut self) {
        self.list.clear();
        self.count = 0;
    }

    pub fn get_at(&self, index: u32, id: &mut i32, out: &mut ExoString) -> bool {
        if index >= self.count {
            return false;
        }
        match self.list.get(index as usize) {
            Some((k, t)) => {
                *id = *k;
                out.assign(t);
                true
            }
            None => false,
        }
    }

    pub fn get(&self, id: i32, out: &mut ExoString) -> bool {
        match self.list.iter().find(|(k, _)| *k == id) {
            Some((_, t)) => {
                out.assign(t);
                true
            }
            None => false,
        }
    }

    pub fn length_at(&self, index: u32) -> usize {
        if index >= self.count {
            return 0;
        }
        self.list.get(index as usize).map_or(0, |(_, t)| t.len())
    }

    pub fn remove(&mut self, id: i32) {
        if let Some(i) = self.list.iter().position(|(k, _)| *k == id) {
            self.list.remove(i);
            self.count = self.count.wrapping_sub(1);
        }
    }

    pub fn lists_equal(&self, other: &ExoLocString, talk: Option<&dyn TalkFetch>) -> bool {
        if self.count != other.internal.count {
            return false;
        }
        let mut mine = ExoString::new();
        let mut theirs = ExoString::new();
        for (id, text) in &self.list {
            mine.assign(text);
            other.get_string_no_cache(*id, &mut theirs, 0, talk);
            if mine.ne_exo(&theirs) {
                return false;
            }
        }
        true
    }
}

impl Default for ExoLocString {
    fn default() -> Self {
        ExoLocString::new()
    }
}

impl ExoLocString {
    /// CExoLocString::CExoLocString: a new internal, strref 0xffffffff.
    pub fn new() -> ExoLocString {
        ExoLocString { internal: ExoLocStringInternal::new(), strref: u32::MAX }
    }

    /// CExoLocString::CExoLocString(CExoLocString const &): a new internal, then
    /// `operator=` (the strref comes from it).
    pub fn from_copy(other: &ExoLocString) -> ExoLocString {
        let mut s = ExoLocString::new();
        s.assign(other);
        s
    }

    /// CExoLocString::operator=: Assign on the internals, then the strref.
    pub fn assign(&mut self, other: &ExoLocString) {
        self.internal.assign(&other.internal);
        self.strref = other.strref;
    }

    /// CExoLocString::ClearLocString.
    pub fn clear(&mut self) {
        self.internal.clear();
    }

    pub fn length_at(&self, index: u32) -> usize {
        self.internal.length_at(index)
    }

    pub fn get_by_id(&self, id: i32, out: &mut ExoString) -> bool {
        self.internal.get(id, out)
    }

    pub fn remove_string(&mut self, language: i32, gender: u8) {
        self.internal.remove(key(language, gender));
    }

    pub fn get_string_at(&self, index: u32, id: &mut i32, out: &mut ExoString, gender: &mut u8) -> bool {
        let found = self.internal.get_at(index, id, out);
        *gender = (*id % 2) as u8;
        *id /= 2;
        found
    }

    pub fn get_string_local(&self, language: i32, out: &mut ExoString, gender: u8) -> bool {
        self.internal.get(key(language, gender), out)
    }

    pub fn get_string_no_cache(&self, language: i32, out: &mut ExoString, gender: u8, talk: Option<&dyn TalkFetch>) -> bool {
        let g = if language == 0 { 0 } else { gender };
        if self.internal.get(key(language, gender), out) {
            return true;
        }
        let mut local = ExoString::new();
        match talk {
            Some(t) if t.fetch(self.strref, &mut local, g) => {
                out.assign(&local);
                true
            }
            _ => false,
        }
    }

    pub fn get_string(&mut self, language: i32, out: &mut ExoString, gender: u8, talk: Option<&dyn TalkFetch>) -> bool {
        let g = if language == 0 { 0 } else { gender };
        let id = key(language, gender);
        if self.internal.get(id, out) {
            return true;
        }
        let mut local = ExoString::new();
        match talk {
            Some(t) if t.fetch(self.strref, &mut local, g) => {
                out.assign(&local);
                if out.ne_cstr(Some(b"")) {
                    self.internal.add_string(id, out);
                    self.internal.fetched = 1;
                }
                true
            }
            _ => false,
        }
    }

    pub fn add_string(&mut self, language: i32, text: &ExoString, gender: u8, talk: Option<&dyn TalkFetch>) -> bool {
        let id = key(language, gender);
        self.remove_string(language, gender);
        let mut local = ExoString::new();
        self.get_string(language, &mut local, gender, talk);
        if local.eq_exo(text) {
            return true;
        }
        self.internal.add_string(id, text)
    }

    pub fn compare(&self, other: &ExoLocString, talk: Option<&dyn TalkFetch>) -> bool {
        let (a, b) = (self.internal.fetched != 0, other.internal.fetched != 0);
        if a && b {
            return self.strref == other.strref;
        }
        if a {
            return other.internal.count == 0 && self.strref == other.strref;
        }
        if b {
            return self.internal.count == 0 && self.strref == other.strref;
        }
        self.internal.lists_equal(other, talk) && self.strref == other.strref
    }

    /// CExoLocString::operator!=: not `compare`.
    pub fn ne(&self, other: &ExoLocString, talk: Option<&dyn TalkFetch>) -> bool {
        !self.compare(other, talk)
    }

    pub fn reading_time(&self, language: i32, gender: u8, talk: Option<&dyn TalkFetch>, parse: &mut dyn FnMut(&mut ExoString)) -> f32 {
        let mut s = ExoString::new();
        self.get_string_no_cache(key(language, gender), &mut s, 0, talk);
        if s.find_char(b'<', 0) != -1 || s.find_char(b'{', 0) != -1 {
            parse(&mut s);
        }
        while (s.len() as i32) >= 1 && s.at(0) == b' ' {
            let rest = s.sub_string(1, s.len() as i32 - 1);
            s.assign(&rest);
        }
        while (s.len() as i32) >= 1 && s.at(s.len() as i32 - 1) == b' ' {
            let rest = s.sub_string(0, s.len() as i32 - 1);
            s.assign(&rest);
        }
        if s.is_empty() {
            return 0.0;
        }
        (s.len() as i32 as f64 * 0.11f32 as f64 + 1.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Table;
    impl TalkFetch for Table {
        fn fetch(&self, strref: u32, out: &mut ExoString, _gender: u8) -> bool {
            match strref {
                7 => {
                    out.assign_cstr(Some(b"From the table"));
                    true
                }
                8 => {
                    out.assign_cstr(Some(b""));
                    true
                }
                _ => false,
            }
        }
    }

    fn e(t: &str) -> ExoString {
        ExoString::from_cstr(Some(t.as_bytes()))
    }

    #[test]
    fn get_string_caches_the_table_text() {
        let mut l = ExoLocString::new();
        l.strref = 7;
        let mut out = ExoString::new();
        assert!(l.get_string(0, &mut out, 1, Some(&Table)));
        assert_eq!(out, e("From the table"));
        assert_eq!(l.internal.list, vec![(0, e("From the table"))]);
        assert_eq!((l.internal.count, l.internal.fetched), (1, 1));
        // An empty table text is found but not cached.
        let mut l = ExoLocString::new();
        l.strref = 8;
        assert!(l.get_string(0, &mut out, 0, Some(&Table)));
        assert_eq!(l.internal.count, 0);
        assert!(!ExoLocString::new().get_string(0, &mut out, 0, None));
    }

    #[test]
    fn add_string_keys_and_order() {
        let mut l = ExoLocString::new();
        l.add_string(0, &e(""), 0, None);
        l.add_string(1, &e("Bonjour"), 1, None);
        l.add_string(0, &e("Hello"), 1, None);
        l.add_string(1, &e("Salut"), 1, None);
        let ids: Vec<i32> = l.internal.list.iter().map(|(k, _)| *k).collect();
        assert_eq!(ids, vec![0, 3]);
        assert_eq!(l.internal.count, 2);
        let mut id = 99;
        let mut g = 0;
        let mut out = ExoString::new();
        assert!(l.get_string_at(1, &mut id, &mut out, &mut g));
        assert_eq!((id, g, out.text()), (1, 1, &b"Salut"[..]));
        // Not found: *id is still halved.
        let mut id = 7;
        assert!(!l.get_string_at(5, &mut id, &mut out, &mut g));
        assert_eq!((id, g), (3, 1));
        assert_eq!(l.length_at(1), 5);
    }

    #[test]
    fn compare_looks_the_other_side_up_by_id_times_two() {
        // Node id 1 (language 0? no: an odd id) is looked up as 2 on the other side.
        let mut a = ExoLocString::new();
        a.internal.add_string(1, &e("x"));
        let mut b = ExoLocString::new();
        b.internal.add_string(2, &e("x"));
        assert!(a.compare(&b, None));
        let mut c = ExoLocString::new();
        c.internal.add_string(1, &e("x"));
        // c has no node 2: the local stays null, "x" != null.
        assert!(!a.compare(&c, None));
        // Language 0 nodes compare normally.
        let mut d = ExoLocString::new();
        d.internal.add_string(0, &e("y"));
        assert!(d.compare(&ExoLocString::from_copy(&d), None));
        let mut f = ExoLocString::from_copy(&d);
        f.strref = 3;
        assert!(d.ne(&f, None));
    }

    #[test]
    fn reading_time_trims_spaces() {
        let mut l = ExoLocString::new();
        l.internal.add_string(0, &e("  four  "));
        let mut never = |_: &mut ExoString| panic!("no tokens");
        let t = l.reading_time(0, 0, None, &mut never);
        assert_eq!(t.to_bits(), ((4.0f64 * 0.11f32 as f64 + 1.0) as f32).to_bits());
        let mut l = ExoLocString::new();
        l.internal.add_string(0, &e("   "));
        assert_eq!(l.reading_time(0, 0, None, &mut never), 0.0);
    }
}
