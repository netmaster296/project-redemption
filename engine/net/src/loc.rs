//! CSWSMessage::WriteCExoLocStringServer: which form of a CExoLocString goes on the
//! wire.
//!
//! The string's internal part holds a list of { DWORD key = language * 2 + gender (0 for
//! English whatever the gender); CExoString } with a count. The writer looks for the player's
//! language (the writers set to 0xffffffff in
//! CreateWriteMessage, so in practice no player matches and it is 0), then English (skipped
//! when it is the same key), then a third language that is always 0 (so always skipped), then
//! the list's first entry (when the count says there is one). A found string goes as BOOL 0 and
//! the text (to its first NUL: the copy and the length are strlen's). With none, strref -1
//! goes as BOOL 0 and "", any other strref as BOOL 1, the gender argument's BYTE and the strref.

/// A CExoLocString as the writer sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocString {
    /// The internal list's count field.
    pub count: u32,
    /// The list's entries in order: key, text.
    pub entries: Vec<(u32, Vec<u8>)>,
    pub strref: u32,
}

/// What goes on the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocWire {
    Text(Vec<u8>),
    StrRef { gender: u8, strref: u32 },
}

/// An empty string (what a fresh CExoLocString sends: strref -1).
impl Default for LocWire {
    fn default() -> Self {
        LocWire::Text(Vec::new())
    }
}

/// key: English is always 0.
pub fn key(language: u32, gender: u8) -> u32 {
    if language == 0 { 0 } else { language.wrapping_mul(2).wrapping_add(gender as u32) }
}

/// WriteCExoLocStringServer's choice for `loc`, with the player's language and the gender
/// argument.
pub fn choose(loc: &LocString, language: u32, gender: u8) -> LocWire {
    let find = |k: u32| loc.entries.iter().find(|(key, _)| *key == k).map(|(_, t)| crate::write::c_str(t).to_vec());
    if let Some(t) = find(key(language, gender)) {
        return LocWire::Text(t);
    }
    if language != 0
        && let Some(t) = find(key(0, gender))
    {
        return LocWire::Text(t);
    }
    if loc.count > 0
        && let Some((_, t)) = loc.entries.first()
    {
        return LocWire::Text(crate::write::c_str(t).to_vec());
    }
    if loc.strref == u32::MAX {
        LocWire::Text(Vec::new())
    } else {
        LocWire::StrRef { gender, strref: loc.strref }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_order() {
        let none = LocString { count: 0, entries: vec![], strref: 1234 };
        assert_eq!(choose(&none, 0, 1), LocWire::StrRef { gender: 1, strref: 1234 });
        let empty = LocString { strref: u32::MAX, ..none.clone() };
        assert_eq!(choose(&empty, 0, 0), LocWire::Text(vec![]));
        let french = LocString { count: 2, entries: vec![(5, b"Pieces".to_vec()), (0, b"Parts".to_vec())], strref: 9 };
        assert_eq!(choose(&french, 0, 0), LocWire::Text(b"Parts".to_vec()));
        assert_eq!(choose(&french, 2, 1), LocWire::Text(b"Pieces".to_vec()));
        let only_french = LocString { count: 1, entries: vec![(5, b"Pieces\0x".to_vec())], strref: 9 };
        assert_eq!(choose(&only_french, 0, 0), LocWire::Text(b"Pieces".to_vec()));
        // A list the count says is empty isn't asked for its first entry.
        let stale = LocString { count: 0, ..only_french.clone() };
        assert_eq!(choose(&stale, 0, 0), LocWire::StrRef { gender: 0, strref: 9 });
    }
}
