//! These work on `exo_resman::ExoResMan`'s tables, so the CRes they move keep the bookkeeping's
//! state machine (Dump, the cache) as the game runs it.

use crate::exo_resman::{CACHED, ExoResMan, Host, ORPHANED, ResId, Slot, Table};
use crate::keytable;

/// : the names (CResRef::CopyToString, up to 16 characters) of the slots of `restype`
/// in slot order, into a sorted list without duplicates (CExoStringList(0, 1, 5)); None for type
/// 0xffff, a table with no slots, or no such slot.
pub fn names_of_type(slots: &[([u8; 16], u16)], restype: u16) -> Option<Vec<Vec<u8>>> {
    if restype == 0xffff || slots.is_empty() {
        return None;
    }
    let mut list = Vec::new();
    for (resref, t) in slots {
        if *t == restype {
            let end = resref.iter().position(|&c| c == 0).unwrap_or(16);
            crate::exo_resman::add_sorted(&mut list, resref[..end].to_vec());
        }
    }
    (!list.is_empty()).then_some(list)
}

/// Where a table sits in `rm.tables`.
fn find(rm: &ExoResMan, handle: usize) -> Option<(usize, usize)> {
    rm.tables.iter().enumerate().find_map(|(k, l)| l.iter().position(|t| t.handle == handle).map(|i| (k, i)))
}

fn table(rm: &mut ExoResMan, at: (usize, usize)) -> &mut Table {
    &mut rm.tables[at.0][at.1]
}

/// The table GetKeyEntry finds `slot`'s key in (this one is skipped by then) and the entry.
fn other_entry(rm: &ExoResMan, slot: &Slot) -> Option<(usize, usize)> {
    rm.key_entry(&slot.resref, slot.restype)
}

/// Hands a CRes to the entry `entry` now answering its key: the entry takes it (whatever it held),
/// the CRes takes the entry's id and the entry.
fn adopt(rm: &mut ExoResMan, entry: usize, res: ResId) {
    let id = match rm.slot_mut(entry) {
        Some(s) => {
            s.res = res;
            s.id
        }
        None => return,
    };
    let r = rm.res.entry(res).or_default();
    r.id = id;
    r.entry = entry;
}

/// Dumps an undemanded CRes, or marks a demanded one to go at its last release.
fn dump_or_mark(rm: &mut ExoResMan, host: &mut dyn Host, res: ResId) {
    if rm.res.get(&res).is_some_and(|r| r.demands == 0) {
        rm.dump(host, res);
    } else if let Some(r) = rm.res.get_mut(&res) {
        r.flags = (r.flags & !CACHED) | CACHED;
    }
}

/// A CRes whose key no table answers any more: dumped and forgotten (entry 0, id -1) when
/// undemanded, else marked orphaned.
fn orphan(rm: &mut ExoResMan, host: &mut dyn Host, res: ResId) {
    if rm.res.get(&res).is_some_and(|r| r.demands == 0) {
        rm.dump(host, res);
        let r = rm.res.entry(res).or_default();
        r.entry = 0;
        r.id = u32::MAX;
    } else if let Some(r) = rm.res.get_mut(&res) {
        r.flags = (r.flags & !ORPHANED) | ORPHANED;
    }
}

/// CExoKeyTable::DestroyTable: the table is skipped from now on; each slot's CRes goes
/// to the entry GetKeyEntry now finds for its key (a RIM resource never does, its bytes being in
/// this table's image), which takes it, dumped unless demanded; one nobody answers is orphaned.
/// (The message for a demanded orphan is formatted and never shown.)
pub fn destroy_table(rm: &mut ExoResMan, host: &mut dyn Host, handle: usize) {
    let Some(at) = find(rm, handle) else { return };
    table(rm, at).skip = 1;
    for i in 0..table(rm, at).slots.len() {
        let slot = table(rm, at).slots[i].clone();
        if slot.res == 0 {
            continue;
        }
        let entry = if slot.id >> 30 == 1 { None } else { other_entry(rm, &slot).map(|(_, e)| e) };
        match entry {
            None => orphan(rm, host, slot.res),
            Some(e) => {
                adopt(rm, e, slot.res);
                table(rm, at).slots[i].res = 0;
                dump_or_mark(rm, host, slot.res);
            }
        }
    }
}

/// CExoKeyTable::RebuildTable with the slots BuildNewTable gave (`built`, at
/// `slots_at`). A table never built is only built. Otherwise (a RIM's image dropped first, the
/// "#### Rebuild Table" line printed to no console) the table is skipped while each old slot's
/// CRes moves: to the new slot with its key (GetTableIndex, the first in slot order), else to the
/// entry another table answers with, else it is orphaned. Then every new slot without a CRes
/// takes the one an older table (a smaller id) holds for its key, which is dumped or marked. The
/// table is searched again at the end.
pub fn rebuild_table(rm: &mut ExoResMan, host: &mut dyn Host, handle: usize, built: Vec<Slot>, slots_at: usize) {
    let Some(at) = find(rm, handle) else { return };
    if table(rm, at).slots_at == 0 {
        let t = table(rm, at);
        if t.kind != 0 {
            t.slots = built;
            t.slots_at = slots_at;
        }
        return;
    }
    if table(rm, at).kind == 4 {
        host.file(handle, 0, crate::exo_resman::FileCall::Unload);
    }
    let old = std::mem::replace(&mut table(rm, at).slots, built);
    table(rm, at).slots_at = slots_at;
    table(rm, at).skip = 1;
    for slot in &old {
        if slot.res == 0 {
            continue;
        }
        let index = {
            let t = table(rm, at);
            keytable::table_index(t.slots.len() as u32, &slot.resref, slot.restype, |i| {
                let s = &t.slots[i as usize];
                (s.resref, s.restype)
            })
        };
        match index {
            Some(j) => {
                let entry = table(rm, at).entry_at(j as usize);
                adopt(rm, entry, slot.res);
            }
            None => match other_entry(rm, slot).map(|(_, e)| e) {
                None => {
                    // Orphaned in place: the old entry keeps its id, the CRes is forgotten.
                    if rm.res.get(&slot.res).is_some_and(|r| r.demands == 0) {
                        rm.dump(host, slot.res);
                        let r = rm.res.entry(slot.res).or_default();
                        r.entry = 0;
                        r.id = u32::MAX;
                    } else if let Some(r) = rm.res.get_mut(&slot.res) {
                        r.flags = (r.flags & !ORPHANED) | ORPHANED;
                    }
                }
                Some(e) => {
                    adopt(rm, e, slot.res);
                    dump_or_mark(rm, host, slot.res);
                }
            },
        }
    }
    let own_id = table(rm, at).id;
    for j in 0..table(rm, at).slots.len() {
        let slot = table(rm, at).slots[j].clone();
        if slot.res != 0 {
            continue;
        }
        let Some((other, e)) = other_entry(rm, &slot) else { continue };
        let Some(res) = rm.slot(e).map(|s| s.res).filter(|&r| r != 0) else { continue };
        let other_id = rm.tables.iter().flatten().find(|t| t.handle == other).map_or(0, |t| t.id);
        if other_id >= own_id {
            continue;
        }
        dump_or_mark(rm, host, res);
        let entry = table(rm, at).entry_at(j);
        adopt(rm, entry, res);
        if let Some(s) = rm.slot_mut(e) {
            s.res = 0;
        }
    }
    table(rm, at).skip = 0;
}

/// What AddKeyTable and RebuildTable reach besides the bookkeeping's `Host`: the table's block,
/// BuildNewTable and the destructor.
pub trait Tables {
    /// allocator(0x34) and (res2da.rs `new_key_table`): the new table's address.
    fn new_table(&mut self) -> usize;
    /// CExoKeyTable::BuildNewTable(kind, name, id, first) on the table at `handle` (keytable.rs
    /// `build`; `first` is 1 from AddKeyTable and a never-built table's rebuild, 0 from a rebuild):
    /// the slots and the address of slot 0, None when it answers 0.
    fn build(&mut self, handle: usize, kind: u32, name: &[u8], id: u32, first: bool) -> Option<(Vec<Slot>, usize)>;
    /// ~CExoKeyTable and operator delete of the table at `handle`.
    fn delete_table(&mut self, handle: usize);
}

/// The high bits AddKeyTable gives a table's id per kind (1 key file, 2 folder, 3 ERF, 4 RIM).
pub fn kind_bits(kind: u32) -> Option<u32> {
    match kind {
        1 => Some(0),
        2 => Some(0x8000_0000),
        3 => Some(0x4000_0000),
        4 => Some(0x2000_0000),
        _ => None,
    }
}

/// The table number AddKeyTable picks: the first of 1..=63 no other table of the list has
/// (`id & 0x0fffffff`, the bits kept in two dwords on its stack), 0 when all are taken. A number
/// of 64 or more would have the engine set a bit past those two dwords (in its own stack frame)
/// AddKeyTable never gives one, so here it marks nothing.
pub fn free_table_number(ids: impl Iterator<Item = u32>) -> u32 {
    let mut used = [0u32; 2];
    for id in ids {
        let n = id & 0x0fff_ffff;
        if n < 64 {
            used[(n >> 5) as usize] |= 1 << (n & 0x1f);
        }
    }
    (1..0x40).find(|&n: &u32| used[(n >> 5) as usize] & (1 << (n & 0x1f)) == 0).unwrap_or(0)
}

pub fn rebuild(rm: &mut ExoResMan, host: &mut dyn Host, tables: &mut dyn Tables, handle: usize) {
    let Some(at) = find(rm, handle) else { return };
    let (kind, name, id, built) = {
        let t = table(rm, at);
        (t.kind, t.name.clone(), t.id, t.slots_at != 0)
    };
    if !built {
        if kind != 0
            && !name.is_empty()
            && let Some((slots, slots_at)) = tables.build(handle, kind, &name, id, true)
        {
            let t = table(rm, at);
            t.slots = slots;
            t.slots_at = slots_at;
        }
        return;
    }
    let (slots, slots_at) = tables.build(handle, kind, &name, id, false).unwrap_or((Vec::new(), 0));
    rebuild_table(rm, host, handle, slots, slots_at);
}

pub fn add_key_table(rm: &mut ExoResMan, host: &mut dyn Host, tables: &mut dyn Tables, name: &[u8], kind: u32, class: u32) -> u32 {
    let Some(bits) = kind_bits(kind) else { return 0 };
    let k = (kind - 1) as usize;
    let exo = tsl_formats::exo::ExoString::from_cstr(Some(name));
    if let Some(handle) = rm.tables[k].iter().find(|t| tsl_formats::exo::ExoString::from_cstr(Some(&t.name)).eq_exo(&exo)).map(|t| t.handle) {
        rebuild(rm, host, tables, handle);
        return 1;
    }
    let id = free_table_number(rm.tables[k].iter().map(|t| t.id)) | bits;
    let handle = tables.new_table();
    rm.tables[k].insert(0, crate::res2da::constructed_table(handle));
    let built = tables.build(handle, kind, name, id, true);
    let t = &mut rm.tables[k][0];
    // BuildNewTable's own writes (with a name): the name, the id and the kind, then the contents.
    if !name.is_empty() {
        t.name = name.to_vec();
        t.id = id;
        t.kind = kind;
    }
    if let Some((slots, slots_at)) = &built {
        t.slots = slots.clone();
        t.slots_at = *slots_at;
    }
    t.class = class;
    if built.is_none() {
        rm.tables[k].remove(0);
        tables.delete_table(handle);
        return 0;
    }
    1
}

pub fn remove_key_table(rm: &mut ExoResMan, host: &mut dyn Host, tables: &mut dyn Tables, name: &[u8], kind: u32) -> u32 {
    if kind_bits(kind).is_none() {
        return 0;
    }
    let k = (kind - 1) as usize;
    let exo = tsl_formats::exo::ExoString::from_cstr(Some(name));
    let Some(i) = rm.tables[k].iter().position(|t| tsl_formats::exo::ExoString::from_cstr(Some(&t.name)).eq_exo(&exo)) else { return 0 };
    let handle = rm.tables[k][i].handle;
    destroy_table(rm, host, handle);
    if let Some(i) = rm.tables[k].iter().position(|t| t.handle == handle) {
        rm.tables[k].remove(i);
    }
    tables.delete_table(handle);
    1
}

pub fn update_key_table(rm: &mut ExoResMan, host: &mut dyn Host, tables: &mut dyn Tables, name: &[u8], kind: u32) -> u32 {
    if kind_bits(kind).is_none() {
        return 0;
    }
    let k = (kind - 1) as usize;
    let exo = tsl_formats::exo::ExoString::from_cstr(Some(name));
    let Some(handle) = rm.tables[k].iter().find(|t| tsl_formats::exo::ExoString::from_cstr(Some(&t.name)).compare_no_case(&exo)).map(|t| t.handle) else { return 0 };
    rebuild(rm, host, tables, handle);
    1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destroyed {
    pub flag: u32,
    pub skip: u32,
    pub capacity: u32,
    pub slots: u32,
    pub probes: u32,
    pub minus_one: u32,
    pub kind: u32,
    pub file_count: u32,
    pub files: u32,
}

/// What the destructor writes.
pub const DESTROYED: Destroyed =
    Destroyed { flag: 0, skip: 1, capacity: 0, slots: 0, probes: 0, minus_one: u32::MAX, kind: 0, file_count: 0, files: 0 };

/// ~CExoKeyTable on the model: the slots and files go, the fields as DESTROYED.
pub fn destroy(t: &mut Table) {
    t.slots.clear();
    t.slots_at = 0;
    t.skip = DESTROYED.skip;
    t.kind = DESTROYED.kind;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exo_resman::{FileCall, LOADED, Res};

    #[derive(Default)]
    struct H {
        next: usize,
        files: Vec<FileCall>,
    }

    impl Host for H {
        fn load(&mut self, rm: &mut ExoResMan, res: ResId, _b: bool) -> bool {
            rm.res.get_mut(&res).unwrap().size = 10;
            rm.alloc_data(self, res) && {
                rm.res.get_mut(&res).unwrap().flags |= LOADED;
                true
            }
        }
        fn on_freed(&mut self, _: &mut ExoResMan, _: ResId) {}
        fn on_serviced(&mut self, _: &mut ExoResMan, _: ResId) -> u32 {
            1
        }
        fn alloc(&mut self, _: u32) -> usize {
            self.next += 0x100;
            self.next
        }
        fn free(&mut self, _: usize) {}
        fn file(&mut self, _: usize, _: u32, call: FileCall) -> u32 {
            self.files.push(call);
            0
        }
        fn delete_service_file(&mut self, _: usize) {}
        fn read_done(&mut self, _: usize) -> bool {
            true
        }
    }

    fn rr(s: &str) -> [u8; 16] {
        keytable::resref_from_name(s.as_bytes())
    }

    /// A table of `names` (type 1) laid out as AddKey would in `capacity` slots.
    fn slots(names: &[&str], table_id: u32, capacity: u32) -> Vec<Slot> {
        let mut t = keytable::KeyTable::new(table_id, capacity);
        for n in names {
            t.add_key(&rr(n), 1, 0xc000_0000, &[]).unwrap();
        }
        t.entries.iter().map(|e| Slot { resref: e.resref, res: 0, id: e.id, restype: e.restype }).collect()
    }

    fn table(handle: usize, id: u32, names: &[&str], at: usize) -> Table {
        Table { handle, skip: 0, class: 0, slots_at: at, slots: slots(names, id, 7), kind: 2, name: Vec::new(), id }
    }

    #[test]
    fn names_sorted_unique_per_type() {
        let s = vec![(rr("b"), 1), (rr("a"), 1), (rr("c"), 2), (rr("a"), 1), ([0; 16], 0xffff)];
        assert_eq!(names_of_type(&s, 1), Some(vec![b"a".to_vec(), b"b".to_vec()]));
        assert_eq!(names_of_type(&s, 3), None);
        assert_eq!(names_of_type(&s, 0xffff), None);
        assert_eq!(names_of_type(&[], 1), None);
    }

    #[test]
    fn destroy_hands_resources_to_the_next_table() {
        let mut rm = ExoResMan::new(0x4000_0000);
        // Newer table 2 (front) shadows older table 1 for "x"; "y" is only in 2.
        rm.tables[1].push(table(0x200, 0x8000_0002, &["x", "y"], 0x2000));
        rm.tables[1].push(table(0x100, 0x8000_0001, &["x"], 0x1000));
        let mut h = H::default();
        let (_, ex) = rm.key_entry(&rr("x"), 1).unwrap();
        let (_, ey) = rm.key_entry(&rr("y"), 1).unwrap();
        let id_x = rm.slot(ex).unwrap().id;
        rm.res.insert(1, Res { id: id_x, entry: ex, ..Res::new() });
        rm.slot_mut(ex).unwrap().res = 1;
        rm.res.insert(2, Res { id: rm.slot(ey).unwrap().id, entry: ey, ..Res::new() });
        rm.slot_mut(ey).unwrap().res = 2;
        rm.demand(&mut h, 2);
        destroy_table(&mut rm, &mut h, 0x200);
        // x moved to table 1's entry; y, demanded and answered by nobody, is orphaned.
        let (t, e) = rm.key_entry(&rr("x"), 1).unwrap();
        assert_eq!(t, 0x100);
        assert_eq!(rm.slot(e).unwrap().res, 1);
        assert_eq!(rm.res[&1].entry, e);
        assert_eq!(rm.res[&2].flags & ORPHANED, ORPHANED);
    }

    /// A Tables host building from a name -> keys map; "bad" fails.
    #[derive(Default)]
    struct Builds {
        next: usize,
        deleted: Vec<usize>,
        calls: Vec<(usize, u32, Vec<u8>, u32, bool)>,
        keys: Vec<(&'static str, Vec<&'static str>)>,
    }

    impl Tables for Builds {
        fn new_table(&mut self) -> usize {
            self.next += 0x1000;
            self.next
        }
        fn build(&mut self, handle: usize, kind: u32, name: &[u8], id: u32, first: bool) -> Option<(Vec<Slot>, usize)> {
            self.calls.push((handle, kind, name.to_vec(), id, first));
            let names = self.keys.iter().find(|(n, _)| n.as_bytes() == name).map(|(_, k)| k.clone())?;
            Some((slots(&names, id, 7), handle + 0x100))
        }
        fn delete_table(&mut self, handle: usize) {
            self.deleted.push(handle);
        }
    }

    #[test]
    fn the_free_number_is_the_first_unused_below_64() {
        assert_eq!(free_table_number([].into_iter()), 1);
        assert_eq!(free_table_number([0x8000_0001, 0x8000_0003].into_iter()), 2);
        assert_eq!(free_table_number((1..0x40).map(|n| n | 0x2000_0000)), 0, "all taken: 0");
        assert_eq!(free_table_number([0x8000_0001, 0x8000_0041, 0x0fff_ffff].into_iter()), 2, "64 and up mark nothing");
        assert_eq!(free_table_number([0x8000_0000].into_iter()), 1, "0 is never picked");
    }

    #[test]
    fn add_key_table_builds_rebuilds_and_drops_a_failed_build() {
        let mut rm = ExoResMan::new(0x4000_0000);
        let mut h = H::default();
        let mut b = Builds { keys: vec![("A:", vec!["x", "y"]), ("B:", vec!["z"])], ..Builds::default() };
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"A:", 0, 1), 0);
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"A:", 5, 1), 0);
        assert!(b.calls.is_empty());
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"A:", 2, 1), 1);
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"B:", 2, 2), 1);
        // B at the head with number 2; the class set after the build.
        let l = &rm.tables[1];
        assert_eq!(l.iter().map(|t| (t.handle, t.id, t.class, t.name.clone())).collect::<Vec<_>>(), [(0x2000, 0x8000_0002, 2, b"B:".to_vec()), (0x1000, 0x8000_0001, 1, b"A:".to_vec())]);
        assert_eq!(b.calls[0], (0x1000, 2, b"A:".to_vec(), 0x8000_0001, true));
        assert!(rm.key_entry(&rr("x"), 1).is_some());
        // A failed build: added, built, taken off and deleted; the list as it was.
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"bad", 3, 1), 0);
        assert_eq!((rm.tables[2].len(), b.deleted.clone()), (0, vec![0x3000]));
        assert_eq!(b.calls.last().unwrap().3, 0x4000_0001);
        // The same name again (case sensitive): rebuilt in place, no new table.
        b.keys[0].1 = vec!["w"];
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"A:", 2, 9), 1);
        assert_eq!(rm.tables[1].len(), 2);
        assert_eq!(b.calls.last().unwrap(), &(0x1000, 2, b"A:".to_vec(), 0x8000_0001, false));
        assert_eq!(rm.tables[1][1].class, 1, "a rebuild keeps the class");
        assert!(rm.key_entry(&rr("w"), 1).is_some() && rm.key_entry(&rr("x"), 1).is_none());
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"a:", 2, 1), 0, "another case is another name: a new table that fails");
        // UpdateKeyTable ignores case; RemoveKeyTable doesn't.
        assert_eq!(update_key_table(&mut rm, &mut h, &mut b, b"b:", 2), 1);
        assert_eq!(update_key_table(&mut rm, &mut h, &mut b, b"c:", 2), 0);
        assert_eq!(update_key_table(&mut rm, &mut h, &mut b, b"B:", 3), 0);
        assert_eq!(remove_key_table(&mut rm, &mut h, &mut b, b"b:", 2), 0);
        assert_eq!(remove_key_table(&mut rm, &mut h, &mut b, b"B:", 2), 1);
        assert_eq!(rm.tables[1].iter().map(|t| t.handle).collect::<Vec<_>>(), [0x1000]);
        assert_eq!(b.deleted.last(), Some(&0x2000));
        // Number 2 is free again.
        assert_eq!(add_key_table(&mut rm, &mut h, &mut b, b"B:", 2, 0), 1);
        assert_eq!(rm.tables[1][0].id, 0x8000_0002);
    }


    #[test]
    fn rebuild_moves_resources_to_their_new_slots() {
        let mut rm = ExoResMan::new(0x4000_0000);
        rm.tables[1].push(table(0x200, 0x8000_0002, &["x", "y"], 0x2000));
        rm.tables[1].push(table(0x100, 0x8000_0001, &["z"], 0x1000));
        let mut h = H::default();
        let (_, ex) = rm.key_entry(&rr("x"), 1).unwrap();
        rm.res.insert(1, Res { entry: ex, ..Res::new() });
        rm.slot_mut(ex).unwrap().res = 1;
        let (_, ez) = rm.key_entry(&rr("z"), 1).unwrap();
        rm.res.insert(3, Res { entry: ez, ..Res::new() });
        rm.slot_mut(ez).unwrap().res = 3;
        // Rebuilt with x and z (y deleted from the folder, z added).
        let built = slots(&["z", "x"], 0x8000_0002, 9);
        rebuild_table(&mut rm, &mut h, 0x200, built, 0x3000);
        let (t, e) = rm.key_entry(&rr("x"), 1).unwrap();
        assert_eq!((t, rm.slot(e).unwrap().res), (0x200, 1));
        assert_eq!(rm.res[&1].entry, e);
        // z's CRes came over from the older table.
        let (t, e) = rm.key_entry(&rr("z"), 1).unwrap();
        assert_eq!((t, rm.slot(e).unwrap().res), (0x200, 3));
        assert_eq!(rm.slot(ez).unwrap().res, 0);
        assert_eq!(rm.tables[1][0].skip, 0);
    }
}
