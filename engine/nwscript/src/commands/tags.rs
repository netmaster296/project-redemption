//! The module's tag table: 0x28-byte entries {char
//! tag[0x24], object id}, sorted by tag (strcmp), objects with the same tag in the order they
//! were added. Each loader adds its object (AddObjectToLookupTable: after the
//! entries with the same tag); GetObjectByTag and GetWaypointByTag search it.

use super::INVALID;

/// The table as the searches read it.
pub trait TagTable {
    fn count(&self) -> i32;
    /// Entry `i`'s tag up to its NUL (None if it has none within the entry: unsure).
    fn tag(&self, i: i32) -> Option<Vec<u8>>;
    fn id(&self, i: i32) -> u32;
}

/// The tag bytes an entry holds.
pub const TAG_BYTES: usize = 0x24;

/// A script's tag argument as the table keeps tags: lowercased, up to a NUL.
pub fn tag_arg(tag: &str) -> Vec<u8> {
    tag.chars().map(|c| (c as u32 as u8).to_ascii_lowercase()).take_while(|&b| b != 0).collect()
}

/// CSWSModule::FindTagPositionInTable: a binary search for where the tag first is
/// (or would be). None: unsure (an entry without a NUL, or a search that runs too long).
pub fn position<T: TagTable + ?Sized>(t: &T, tag: &[u8]) -> Option<i32> {
    let count = t.count();
    let (mut lo, mut hi) = (0i32, count - 1);
    for _ in 0..64 {
        if lo >= hi && lo != count - 1 {
            return Some(lo);
        }
        let mid = (lo + hi) >> 1;
        if t.tag(mid)?.as_slice() < tag {
            lo = mid + 1;
        } else if mid == hi {
            return Some(mid);
        } else {
            hi = mid;
        }
    }
    None
}

/// GetObjectByTag(tag, nth): the tag's first position plus nth, if
/// that entry has the tag; else OBJECT_INVALID. None: unsure (including a negative position
/// where the game reads before the table).
pub fn object_by_tag<T: TagTable + ?Sized>(t: &T, tag: &[u8], nth: i32) -> Option<u32> {
    let index = position(t, tag)?.checked_add(nth)?;
    if index >= t.count() {
        return Some(INVALID);
    }
    if index < 0 {
        return None;
    }
    Some(if t.tag(index)? == tag { t.id(index) } else { INVALID })
}

/// CSWSModule::FindObjectByTagTypeOrdinal: from the tag's first position, the
/// `ordinal`th entry with the tag whose object's type byte is `kind` (`type_of`: inner None
/// for an id naming no object, outer None: unsure). GetWaypointByTag asks for type 12, 0.
pub fn by_tag_type_ordinal<T: TagTable + ?Sized>(
    t: &T,
    tag: &[u8],
    kind: u8,
    ordinal: i32,
    mut type_of: impl FnMut(u32) -> Option<Option<u8>>,
) -> Option<u32> {
    let count = t.count();
    let mut i = position(t, tag)?;
    let mut left = ordinal;
    while i < count {
        if t.tag(i)? != tag {
            break;
        }
        let id = t.id(i);
        if type_of(id)? == Some(kind) {
            if left == 0 {
                return Some(id);
            }
            left -= 1;
        }
        i += 1;
    }
    Some(INVALID)
}

/// Where AddObjectToLookupTable puts a new entry: the tag's first position
/// then past every entry with the same tag (CExoString::operator==).
pub fn insert_position<T: TagTable + ?Sized>(t: &T, tag: &[u8]) -> Option<i32> {
    let mut i = position(t, tag)?;
    while i < t.count() && t.tag(i)? == tag {
        i += 1;
    }
    Some(i)
}

/// A table of its own: what tsl-sim keeps.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub entries: Vec<(Vec<u8>, u32)>,
}

impl TagTable for Table {
    fn count(&self) -> i32 {
        self.entries.len() as i32
    }

    fn tag(&self, i: i32) -> Option<Vec<u8>> {
        Some(self.entries.get(usize::try_from(i).ok()?)?.0.clone())
    }

    fn id(&self, i: i32) -> u32 {
        usize::try_from(i).ok().and_then(|i| self.entries.get(i)).map_or(INVALID, |e| e.1)
    }
}

impl Table {
    /// AddObjectToLookupTable(tag, id): the tag as the entry holds it (cut to 0x23 bytes and a
    /// NUL).
    pub fn add(&mut self, tag: &[u8], id: u32) {
        let tag = tag[..tag.len().min(TAG_BYTES - 1)].to_vec();
        let at = insert_position(self, &tag).unwrap_or(self.count()) as usize;
        self.entries.insert(at.min(self.entries.len()), (tag, id));
    }

    /// RemoveObjectFromLookupTable: the object's entry.
    pub fn remove(&mut self, id: u32) {
        if let Some(at) = self.entries.iter().position(|e| e.1 == id) {
            self.entries.remove(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_tags_keep_their_order_and_nth_counts_from_the_first() {
        let mut t = Table::default();
        for (tag, id) in [(&b"door"[..], 1), (b"bin", 2), (b"door", 3), (b"zed", 4), (b"bin", 5)] {
            t.add(tag, id);
        }
        let ids: Vec<u32> = t.entries.iter().map(|e| e.1).collect();
        assert_eq!(ids, [2, 5, 1, 3, 4]);
        assert_eq!(object_by_tag(&t, b"door", 0), Some(1));
        assert_eq!(object_by_tag(&t, b"door", 1), Some(3));
        assert_eq!(object_by_tag(&t, b"door", 2), Some(INVALID));
        assert_eq!(object_by_tag(&t, b"zed", 1), Some(INVALID));
        assert_eq!(object_by_tag(&t, b"aaa", 0), Some(INVALID));
        assert_eq!(object_by_tag(&t, b"zzz", 0), Some(INVALID));
        assert_eq!(object_by_tag(&t, b"bin", -1), None);
        let types = |id: u32| Some(Some(if id == 3 { 12 } else { 9 }));
        assert_eq!(by_tag_type_ordinal(&t, b"door", 12, 0, types), Some(3));
        assert_eq!(by_tag_type_ordinal(&t, b"bin", 12, 0, types), Some(INVALID));
        assert_eq!(tag_arg("Med_Bin"), b"med_bin");
    }

    #[test]
    fn empty_table() {
        let t = Table::default();
        assert_eq!(object_by_tag(&t, b"x", 0), Some(INVALID));
    }
}
