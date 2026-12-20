//! The module's tag table: CSWSTagNode entries of 0x28 bytes
//! {char tag[0x24], id}, kept sorted by strcmp, objects with the same tag in the order they were
//! added.
//!
//! Tags are compared as C strings (CExoString::operator== against a char *: strcmp, an empty or
//! null string equal to an empty one), so a host answers an entry's tag as the bytes up to the
//! first NUL from its start - reading on past its 0x24 bytes for an unterminated one.

use super::Unknown;
use crate::layout::INVALID;
use crate::area_runtime::kind;

/// The tag bytes of a node and its size.
pub const TAG_BYTES: usize = 0x24;
pub const NODE_BYTES: usize = 0x28;

/// A node as makes it: the tag strcpy'd into its 0x24 bytes (the bytes after the
/// NUL are the stack's: `tag` holds the bytes written), the id (with a long tag's tail
/// over it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub tag: Vec<u8>,
    pub id: u32,
}

/// The table as these functions use it.
pub trait Tags {
    fn count(&self) -> i32;
    /// Entry i's tag as a C string (None: unknowable, e.g. it runs past the table).
    fn tag(&self, i: i32) -> Option<Vec<u8>>;
    /// Entry i's id.
    fn id(&self, i: i32) -> u32;
    fn insert(&mut self, i: i32, node: Node);
    /// CExoArrayList<CSWSTagNode>::RemoveAt(i).
    fn remove_at(&mut self, i: i32);
    /// CGameObjectArray::GetGameObject(id) answering OK: the object's type (+8).
    fn object_type(&self, id: u32) -> Option<u8>;
}

/// CSWSModule::FindTagPositionInTable(tag).
pub fn find_tag_position<H: Tags + ?Sized>(h: &H, tag: &[u8]) -> Result<i32, Unknown> {
    let count = h.count();
    let (mut low, mut high) = (0i32, count.wrapping_sub(1));
    while low < high || low == count.wrapping_sub(1) {
        let middle = low.wrapping_add(high) >> 1;
        let at = h.tag(middle).ok_or(Unknown("a tag entry that can't be read"))?;
        if at.as_slice() < tag {
            low = middle.wrapping_add(1);
        } else {
            let last = middle == high;
            high = middle;
            if last {
                return Ok(middle);
            }
        }
    }
    Ok(low)
}

/// The node strcpy leaves for `tag` and `id` (Err: the copy runs into the stack cookie).
pub fn node(tag: &[u8], id: u32) -> Result<Node, Unknown> {
    let mut written = tag.to_vec();
    written.push(0);
    if written.len() > NODE_BYTES {
        return Err(Unknown("a tag of 40 or more characters: strcpy runs over the stack cookie and the game ends"));
    }
    let mut id_bytes = id.to_le_bytes();
    for (k, &b) in written.iter().enumerate().skip(TAG_BYTES) {
        id_bytes[k - TAG_BYTES] = b;
    }
    written.truncate(TAG_BYTES);
    Ok(Node { tag: written, id: u32::from_le_bytes(id_bytes) })
}

/// : 1.
pub fn add_object_to_lookup_table<H: Tags + ?Sized>(h: &mut H, tag: &[u8], id: u32) -> Result<u32, Unknown> {
    let mut at = find_tag_position(h, tag)?;
    let node = node(tag, id)?;
    while at < h.count() && h.tag(at).ok_or(Unknown("a tag entry that can't be read"))? == tag {
        at += 1;
    }
    h.insert(at, node);
    Ok(1)
}

/// CSWSModule::RemoveObjectFromLookupTable(tag, id): 1 when it was there.
pub fn remove_object_from_lookup_table<H: Tags + ?Sized>(h: &mut H, tag: &[u8], id: u32) -> Result<u32, Unknown> {
    let mut at = find_tag_position(h, tag)?;
    while at < h.count() && h.id(at) != id {
        at += 1;
    }
    if at < h.count() && h.tag(at).ok_or(Unknown("a tag entry that can't be read"))? == tag {
        h.remove_at(at);
        return Ok(1);
    }
    Ok(0)
}

/// : the id, or OBJECT_INVALID.
pub fn object_by_tag<H: Tags + ?Sized>(h: &H, tag: &[u8], nth: i32) -> Result<u32, Unknown> {
    let at = find_tag_position(h, tag)?.wrapping_add(nth);
    if at >= h.count() {
        return Ok(INVALID);
    }
    if at < 0 {
        return Err(Unknown("GetObjectByTag's nth below the table's start"));
    }
    Ok(if h.tag(at).ok_or(Unknown("a tag entry that can't be read"))? == tag { h.id(at) } else { INVALID })
}

/// CExoString::LowerCase: A-Z only.
pub fn lower(tag: &[u8]) -> Vec<u8> {
    tag.iter().map(|b| if b.is_ascii_uppercase() { b + 0x20 } else { *b }).collect()
}

/// CSWSModule::FindObjectByTagTypeOrdinal(tag, type, ordinal).
pub fn find_object_by_tag_type_ordinal<H: Tags + ?Sized>(h: &H, tag: &[u8], kind: u8, ordinal: i32) -> Result<u32, Unknown> {
    let tag = lower(tag);
    let mut at = find_tag_position(h, &tag)?;
    let mut left = ordinal;
    while at < h.count() && h.tag(at).ok_or(Unknown("a tag entry that can't be read"))? == tag {
        let id = h.id(at);
        if h.object_type(id) == Some(kind) {
            if left == 0 {
                return Ok(id);
            }
            left = left.wrapping_sub(1);
        }
        at += 1;
    }
    Ok(INVALID)
}

/// CSWSModule::GetWaypoint(tag).
pub fn get_waypoint<H: Tags + ?Sized>(h: &H, tag: &[u8]) -> Result<u32, Unknown> {
    find_object_by_tag_type_ordinal(h, tag, kind::WAYPOINT, 0)
}

/// A table of its own (what tsl-sim and tests keep): nodes in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub nodes: Vec<Node>,
    /// GetGameObject's type for an id, as the host knows them.
    pub types: std::collections::HashMap<u32, u8>,
}

impl Tags for Table {
    fn count(&self) -> i32 {
        self.nodes.len() as i32
    }
    /// The node's bytes up to its NUL; an unterminated one (a 36+ character tag) reads on into
    /// its id and the next nodes, which this table only knows as far as their tags' NULs: None.
    fn tag(&self, i: i32) -> Option<Vec<u8>> {
        let n = self.nodes.get(usize::try_from(i).ok()?)?;
        let end = n.tag.iter().position(|&b| b == 0)?;
        Some(n.tag[..end].to_vec())
    }
    fn id(&self, i: i32) -> u32 {
        usize::try_from(i).ok().and_then(|i| self.nodes.get(i)).map_or(INVALID, |n| n.id)
    }
    fn insert(&mut self, i: i32, node: Node) {
        let i = (i.max(0) as usize).min(self.nodes.len());
        self.nodes.insert(i, node);
    }
    fn remove_at(&mut self, i: i32) {
        if let Ok(i) = usize::try_from(i)
            && i < self.nodes.len()
        {
            self.nodes.remove(i);
        }
    }
    fn object_type(&self, id: u32) -> Option<u8> {
        self.types.get(&id).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(entries: &[(&str, u32)]) -> Table {
        let mut t = Table::default();
        for &(tag, id) in entries {
            add_object_to_lookup_table(&mut t, tag.as_bytes(), id).unwrap();
        }
        t
    }

    #[test]
    fn same_tags_keep_their_order_and_the_lookups_count_from_the_first() {
        let mut t = table(&[("door", 1), ("bin", 2), ("door", 3), ("zed", 4), ("bin", 5)]);
        let ids: Vec<u32> = t.nodes.iter().map(|n| n.id).collect();
        assert_eq!(ids, [2, 5, 1, 3, 4]);
        assert_eq!(object_by_tag(&t, b"door", 0), Ok(1));
        assert_eq!(object_by_tag(&t, b"door", 1), Ok(3));
        assert_eq!(object_by_tag(&t, b"door", 2), Ok(INVALID));
        assert_eq!(object_by_tag(&t, b"aaa", 0), Ok(INVALID));
        assert_eq!(object_by_tag(&t, b"zzz", 0), Ok(INVALID));
        assert!(object_by_tag(&t, b"bin", -1).is_err());
        t.types = [(3, kind::WAYPOINT), (1, 9)].into();
        assert_eq!(get_waypoint(&t, b"DOOR"), Ok(3));
        assert_eq!(find_object_by_tag_type_ordinal(&t, b"door", 9, 0), Ok(1));
        assert_eq!(find_object_by_tag_type_ordinal(&t, b"door", 9, 1), Ok(INVALID));
        // Removal finds the id from the tag's position on; the wrong tag removes nothing.
        assert_eq!(remove_object_from_lookup_table(&mut t, b"door", 4), Ok(0));
        assert_eq!(remove_object_from_lookup_table(&mut t, b"door", 3), Ok(1));
        let ids: Vec<u32> = t.nodes.iter().map(|n| n.id).collect();
        assert_eq!(ids, [2, 5, 1, 4]);
        // nwscript's table (tsl-nwscript commands/tags.rs) agrees on these.
        let empty = Table::default();
        assert_eq!(find_tag_position(&empty, b"x"), Ok(0));
        assert_eq!(object_by_tag(&empty, b"x", 0), Ok(INVALID));
    }

    #[test]
    fn a_long_tag_overwrites_the_id_and_a_longer_one_ends_the_game() {
        let tag35 = [b'a'; 35];
        assert_eq!(node(&tag35, 0x7f00_1234), Ok(Node { tag: [&tag35[..], &[0]].concat(), id: 0x7f00_1234 }));
        // 36 characters: the NUL lands on the id's low byte.
        let tag36 = [b'b'; 36];
        assert_eq!(node(&tag36, 0x7f00_1234).unwrap().id, 0x7f00_1200);
        // 38: two tag bytes and the NUL.
        let tag38 = [b'c'; 38];
        assert_eq!(node(&tag38, 0x7f00_1234).unwrap().id, 0x7f00_6363);
        assert!(node(&[b'd'; 40], 1).is_err());
        assert!(node(&[b'd'; 39], 1).is_ok());
    }
}
