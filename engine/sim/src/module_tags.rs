//! The module's tag table lookups through tsl-module's lifts (`module_runtime::tags`):
//! (GetObjectByTag's) and CSWSModule::FindObjectByTagTypeOrdinal (GetWaypointByTag's
//! through GetWaypoint), over the table tsl-sim keeps (tsl-nwscript's `tags::Table`: each tag as
//! the node holds it up to its NUL, in the order AddObjectToLookupTable leaves them).

use tsl_module::module_runtime::tags::{self, Node, Tags};
use tsl_module::module_runtime::Unknown;
use tsl_nwscript::commands::tags::Table;

/// The table, read-only, with the server's object types (GetGameObject's type byte).
pub struct View<'a> {
    pub table: &'a Table,
    pub type_of: &'a dyn Fn(u32) -> Option<u8>,
}

impl Tags for View<'_> {
    fn count(&self) -> i32 {
        self.table.entries.len() as i32
    }
    fn tag(&self, i: i32) -> Option<Vec<u8>> {
        Some(self.table.entries.get(usize::try_from(i).ok()?)?.0.clone())
    }
    fn id(&self, i: i32) -> u32 {
        usize::try_from(i).ok().and_then(|i| self.table.entries.get(i)).map_or(tsl_nwscript::commands::INVALID, |e| e.1)
    }
    /// The lookups don't change the table.
    fn insert(&mut self, _: i32, _: Node) {}
    fn remove_at(&mut self, _: i32) {}
    fn object_type(&self, id: u32) -> Option<u8> {
        (self.type_of)(id)
    }
}

/// GetObjectByTag(tag, nth): on the table.
pub fn object_by_tag(table: &Table, tag: &[u8], nth: i32) -> Result<u32, Unknown> {
    tags::object_by_tag(&View { table, type_of: &|_| None }, tag, nth)
}

/// GetObjectByTag(tag, nth) skipping any object ids in `hidden` (used before `load::player_joins`
/// so carried party creatures stay invisible during pre-join `Mod_OnModLoad` / GIT `OnEnter`s,
/// matching vanilla KOTOR II where `CreateParty` has not spawned them yet).
pub fn object_by_tag_excluding(table: &Table, tag: &[u8], nth: i32, hidden: &[u32]) -> Result<u32, Unknown> {
    if hidden.is_empty() {
        return object_by_tag(table, tag, nth);
    }
    let filtered = Table { entries: table.entries.iter().filter(|(_, id)| !hidden.contains(id)).cloned().collect() };
    object_by_tag(&filtered, tag, nth)
}

/// GetWaypointByTag(tag): CSWSModule::GetWaypoint on the table.
pub fn waypoint_by_tag(table: &Table, tag: &[u8], type_of: &dyn Fn(u32) -> Option<u8>) -> Result<u32, Unknown> {
    tags::get_waypoint(&View { table, type_of }, tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tsl-nwscript's table and tsl-module's lifts agree on what the game's table answers.
    #[test]
    fn tag_queries_answer_over_the_sims_table() {
        let mut t = Table::default();
        for (tag, id) in [(&b"door"[..], 1), (b"bin", 2), (b"door", 3), (b"zed", 4), (b"bin", 5)] {
            t.add(tag, id);
        }
        for (tag, nth) in [(&b"door"[..], 0), (b"door", 1), (b"door", 2), (b"zed", 1), (b"aaa", 0), (b"zzz", 0)] {
            assert_eq!(object_by_tag(&t, tag, nth).ok(), tsl_nwscript::commands::tags::object_by_tag(&t, tag, nth), "{tag:?} {nth}");
        }
        assert!(object_by_tag(&t, b"bin", -1).is_err());
        let types = |id: u32| Some(if id == 3 { tsl_nwscript::commands::kind::WAYPOINT } else { 9 });
        assert_eq!(waypoint_by_tag(&t, b"door", &types), Ok(3));
    }

    #[test]
    fn excluding_hides_carried_party_until_player_joins() {
        let mut t = Table::default();
        t.add(b"kreia", 0xa7);
        t.add(b"door", 0x10);
        t.add(b"kreia", 0xb8);
        assert_eq!(object_by_tag_excluding(&t, b"kreia", 0, &[0xa7]), Ok(0xb8));
        assert_eq!(object_by_tag_excluding(&t, b"kreia", 0, &[0xa7, 0xb8]), Ok(tsl_nwscript::commands::INVALID));
        assert_eq!(object_by_tag_excluding(&t, b"kreia", 0, &[]), Ok(0xa7));
    }
}
