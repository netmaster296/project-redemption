//! CExoResMan's bookkeeping offset for offset: the CRes it hands out, their
//! demand and request counts, the cache of released resources, the request queue the service
//! thread works through, the memory budget, and the tables a resource id names. The key table
//! builds, GetKeyEntry's precedence and the four loaders are standalone elsewhere (keytable.rs
//! `ResMan`, legacy-hook's resread.rs); here they are the `Host`'s, so the state machine the runtime
//! relies on (Demand, Request, CancelRequest, Release, Dump, FreeChunk, the allocation of a
//! resource's bytes, the service step) runs the same over game memory, tsl-sim or a test.

use std::collections::BTreeMap;

/// A CRes: its address in the game, any unique non-zero handle elsewhere.
pub type ResId = usize;

/// flags.
pub const LOADED: u32 = 4;
/// Kept for its object: ReleaseResObject marks it orphaned instead of forgetting it.
pub const KEPT: u32 = 8;
/// A background load is in flight.
pub const LOADING: u32 = 0x10;
/// In the cache list (or, with demands, to be dumped at the last Release).
pub const CACHED: u32 = 0x100;
/// Its table went away while it was demanded.
pub const ORPHANED: u32 = 0x200;

/// FreeChunk stops once it has freed this much.
pub const CHUNK: u32 = 0x10_0000;
/// The smallest budget (and the budget when half the memory doesn't exceed it).
pub const MIN_BUDGET: u32 = 0x100_0000;

/// One CRes as the bookkeeping sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Res {
    pub demands: u16,
    pub requests: u16,
    pub id: u32,
    pub flags: u32,
    /// : 0 or the bytes (inside a RIM image for RIM resources).
    pub data: usize,
    /// : the CKeyTableEntry, 0 for none.
    pub entry: usize,
    pub size: u32,
    pub objects: u32,
    pub prefixed: u32,
    pub padded: u32,
}

impl Default for Res {
    fn default() -> Res {
        Res::new()
    }
}

impl Res {
    /// CRes::CRes: everything 0 but the id (-1); flags 4 and 8 cleared last.
    pub fn new() -> Res {
        Res { demands: 0, requests: 0, id: u32::MAX, flags: 0, data: 0, entry: 0, size: 0, objects: 0, prefixed: 0, padded: 0 }
    }

    /// Bits 30-31 of the id: 0 BIF, 1 RIM, 2 ERF, 3 folder.
    pub fn loader(&self) -> u32 {
        self.id >> 30
    }

    /// Bits 14-19: the table number GetTable matches.
    pub fn table_number(&self) -> u32 {
        (self.id & 0xfc000) >> 14
    }

    /// Bits 20-29: which BIF of chitin.key.
    pub fn file_index(&self) -> u32 {
        (self.id & 0x3ff0_0000) >> 20
    }
}

/// One CKeyTableEntry as the bookkeeping sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub resref: [u8; 16],
    pub res: ResId,
    pub id: u32,
    /// (0xffff: empty).
    pub restype: u16,
}

/// One CExoKeyTable as the bookkeeping sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// Its address in the game (non-zero).
    pub handle: usize,
    /// : skipped by lookups.
    pub skip: u32,
    /// : search class.
    pub class: u32,
    /// : where slot 0 is; slot i's CKeyTableEntry is at `slots_at + 0x24 * i`.
    pub slots_at: usize,
    pub slots: Vec<Slot>,
    /// : 1 key file, 2 folder, 3 ERF, 4 RIM.
    pub kind: u32,
    /// : the name it was registered under.
    pub name: Vec<u8>,
    pub id: u32,
}

impl Table {
    /// The CKeyTableEntry address of slot `i`.
    pub fn entry_at(&self, i: usize) -> usize {
        self.slots_at + 0x24 * i
    }

    /// CExoKeyTable::FindKey on the slots: the entry's address.
    pub fn find_key(&self, resref: &[u8; 16], restype: u16) -> Option<usize> {
        let at = crate::keytable::find_slot(self.slots.len() as u32, resref, restype, |i| {
            let s = &self.slots[i as usize];
            (s.resref, s.restype)
        })?;
        Some(self.entry_at(at as usize))
    }
}

/// The file object calls the bookkeeping makes (dispatch table offsets of CExoResFile
/// CExoEncapsulatedFile and CExoResourceImageFile).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileCall {
    /// : open (reference) the file.
    AddRef,
    /// : close (release) it.
    Release,
    /// : a background read has finished.
    EndAsync,
    /// : drop a RIM's image (RebuildTable).
    Unload,
    /// : the size of the resource with this id.
    Size(u32),
    /// : read the resource with this id into `buffer` (`size` bytes): the bytes read.
    Read { id: u32, buffer: usize, size: u32 },
}

/// What the bookkeeping needs from the rest of the engine.
pub trait Host {
    /// The loader the id's bits 30-31 pick (ServiceFromResFile, ServiceFromImage,
    /// ServiceFromEncapsulated, ServiceFromDirectory), `background` 0 from Demand, 1 from the
    /// service step.
    fn load(&mut self, rm: &mut ExoResMan, res: ResId, background: bool) -> bool;
    /// CRes dispatch table, before its bytes are freed.
    fn on_freed(&mut self, rm: &mut ExoResMan, res: ResId);
    /// CRes dispatch table, once its bytes are in.
    fn on_serviced(&mut self, rm: &mut ExoResMan, res: ResId) -> u32;
    /// allocator: 0 when it fails.
    fn alloc(&mut self, bytes: u32) -> usize;
    /// allocator.
    fn free(&mut self, block: usize);
    /// A file object's virtual on `table`'s file `index` (a BIF's index, else 0): Size's and
    /// Read's answer, else anything.
    fn file(&mut self, table: usize, index: u32, call: FileCall) -> u32;
    /// CExoFile(name, type, "rb") and Read(buffer, size, 1): None when it doesn't open, else the
    /// items read.
    fn read_file(&mut self, _name: &[u8], _restype: u16, _buffer: usize, _size: u32) -> Option<u32> {
        None
    }
    /// Deletes the service's open folder file (CExoEncapsulatedFile's destructor + delete).
    fn delete_service_file(&mut self, file: usize);
    /// : whether the service file's background read has finished.
    fn read_done(&mut self, file: usize) -> bool;
    /// Sleep(1) while Demand waits on a background read.
    fn sleep(&mut self) {}
}

/// CExoResMan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExoResMan {
    pub total_physical: u32,
    pub budget: u32,
    pub available: i32,
    pub tables: [Vec<Table>; 4],
    /// head first.
    pub cached: Vec<ResId>,
    /// head first.
    pub requests: Vec<ResId>,
    pub servicing: ResId,
    pub service_file: usize,
    pub blocked: u32,
    pub table_request: u8,
    pub stop: u32,
    pub request_name: Vec<u8>,
    pub request_kind: u32,
    pub request_class: u32,
    pub request_done: u8,
    /// The CRes by handle.
    pub res: BTreeMap<ResId, Res>,
}

/// The budget CExoResMan's constructor sets from GlobalMemoryStatus's dwTotalPhys: half of it as
/// a signed number (`sar`), at least MIN_BUDGET (so 2 GB and more, negative, give MIN_BUDGET).
pub fn budget_for(total_physical: u32) -> u32 {
    let half = (total_physical as i32) >> 1;
    if half <= MIN_BUDGET as i32 { MIN_BUDGET } else { half as u32 }
}

/// The list of tables GetTable searches for a resource of `loader` (bits 30-31 of its id).
pub fn kind_for_loader(loader: u32) -> u32 {
    match loader & 3 {
        0 => 1,
        1 => 4,
        2 => 3,
        _ => 2,
    }
}

impl ExoResMan {
    pub fn new(total_physical: u32) -> ExoResMan {
        let budget = budget_for(total_physical);
        ExoResMan { total_physical, budget, available: budget as i32, ..ExoResMan::default() }
    }

    /// CExoResMan::~CExoResMan: sets "stop" and resumes the thread so it exits.
    pub fn shut_down(&mut self) {
        self.stop = 1;
    }

    fn r(&self, res: ResId) -> &Res {
        &self.res[&res]
    }

    fn m(&mut self, res: ResId) -> &mut Res {
        self.res.entry(res).or_default()
    }

    fn list(&self, kind: u32) -> &[Table] {
        &self.tables[(kind.clamp(1, 4) - 1) as usize]
    }

    /// CExoResMan::GetTable: the table of the resource's kind whose number
    /// (`id & 0x0fffffff`) is bits 14-19 of the resource id.
    pub fn get_table(&self, res: ResId) -> Option<&Table> {
        let r = self.r(res);
        let number = r.table_number();
        self.list(kind_for_loader(r.loader())).iter().find(|t| t.handle != 0 && t.id & 0x0fff_ffff == number)
    }

    fn table_handle(&self, res: ResId) -> usize {
        self.get_table(res).map_or(0, |t| t.handle)
    }

    /// The table and slot an entry address belongs to.
    pub fn slot_of(&self, entry: usize) -> Option<(usize, usize, usize)> {
        for (k, list) in self.tables.iter().enumerate() {
            for (t, table) in list.iter().enumerate() {
                if entry >= table.slots_at && entry < table.slots_at + 0x24 * table.slots.len() && (entry - table.slots_at).is_multiple_of(0x24) {
                    return Some((k, t, (entry - table.slots_at) / 0x24));
                }
            }
        }
        None
    }

    pub fn slot(&self, entry: usize) -> Option<&Slot> {
        let (k, t, i) = self.slot_of(entry)?;
        Some(&self.tables[k][t].slots[i])
    }

    pub fn slot_mut(&mut self, entry: usize) -> Option<&mut Slot> {
        let (k, t, i) = self.slot_of(entry)?;
        Some(&mut self.tables[k][t].slots[i])
    }

    /// CExoResMan::GetKeyEntryFromTable: the first table of `kind`'s list, head
    /// first, of class `class` (0: any) not skipped whose FindKey has the key: (table, entry).
    pub fn key_entry_from_table(&self, kind: u32, resref: &[u8; 16], restype: u16, class: u32) -> Option<(usize, usize)> {
        self.list(kind).iter().find_map(|t| {
            if (class != 0 && t.class != class) || t.handle == 0 || t.skip != 0 {
                return None;
            }
            t.find_key(resref, restype).map(|e| (t.handle, e))
        })
    }

    /// CExoResMan::GetKeyEntry: folders, ERFs of class 1, RIMs, ERFs of class 2
    /// then the key file.
    pub fn key_entry(&self, resref: &[u8; 16], restype: u16) -> Option<(usize, usize)> {
        self.key_entry_from_table(2, resref, restype, 0)
            .or_else(|| self.key_entry_from_table(3, resref, restype, 1))
            .or_else(|| self.key_entry_from_table(4, resref, restype, 0))
            .or_else(|| self.key_entry_from_table(3, resref, restype, 2))
            .or_else(|| self.key_entry_from_table(1, resref, restype, 0))
    }

    /// CExoResMan::Exists: whether GetKeyEntry finds it, and its table's kind.
    pub fn exists(&self, resref: &[u8; 16], restype: u16) -> Option<u32> {
        let (table, _) = self.key_entry(resref, restype)?;
        self.tables.iter().flatten().find(|t| t.handle == table).map(|t| t.kind)
    }

    /// CExoResMan::Exists: in a table of one kind (1..=4; else not found), any class.
    pub fn exists_in(&self, resref: &[u8; 16], restype: u16, kind: u32) -> bool {
        (1..=4).contains(&kind) && self.key_entry_from_table(kind, resref, restype, 0).is_some()
    }

    /// CExoResMan::GetTableCount: the resource's table's GetEntryCount, -1 without one.
    pub fn table_count(&self, res: ResId, all: bool) -> i32 {
        self.get_table(res).map_or(-1, |t| entry_count(&t.slots, all) as i32)
    }

    /// : CExoKeyTable (the sorted resrefs of a type) on the resource's
    /// table, unless it is skipped.
    pub fn res_of_type_in_table(&self, res: ResId, restype: u16) -> Option<Vec<Vec<u8>>> {
        let t = self.get_table(res)?;
        if t.skip != 0 {
            return None;
        }
        crate::exo_keytable::names_of_type(&t.slots.iter().map(|s| (s.resref, s.restype)).collect::<Vec<_>>(), restype)
    }

    /// CExoResMan::GetResOfTypeFromTable: on each table of a list not
    /// skipped, head first, each merged into what came before (CExoStringList::Merge(.., 0, 1):
    /// sorted, without duplicates).
    pub fn res_of_type_from_list(&self, kind: u32, restype: u16) -> Option<Vec<Vec<u8>>> {
        let mut out: Option<Vec<Vec<u8>>> = None;
        for t in self.list(kind) {
            if t.handle == 0 || t.skip != 0 {
                continue;
            }
            let found = crate::exo_keytable::names_of_type(&t.slots.iter().map(|s| (s.resref, s.restype)).collect::<Vec<_>>(), restype);
            out = match out {
                None => found,
                Some(list) => Some(merge(&list, found.as_deref())),
            };
        }
        out
    }

    /// CExoResMan::GetResOfType: the ERFs' names; with `erf_only` 0 merged with the
    /// RIMs', the folders' and the key file's, in that order.
    pub fn res_of_type(&self, restype: u16, erf_only: bool) -> Option<Vec<Vec<u8>>> {
        let mut out = self.res_of_type_from_list(3, restype);
        if erf_only {
            return out;
        }
        for kind in [4, 2, 1] {
            let next = self.res_of_type_from_list(kind, restype);
            out = match out {
                None => next,
                Some(list) => Some(merge(&list, next.as_deref())),
            };
        }
        out
    }

    // --- The cache and the budget --------------------------------------------------------------

    /// : frees a resource's bytes (not a RIM's, which point into its image) and gives
    /// their size back to the budget; size and data become 0.
    pub fn free_data(&mut self, host: &mut dyn Host, res: ResId) {
        let r = self.r(res).clone();
        if r.data == 0 {
            return;
        }
        if r.loader() != 1 {
            host.free(if r.prefixed == 0 { r.data } else { r.data.wrapping_sub(6) });
            self.available = self.available.wrapping_add(r.size as i32);
        }
        let m = self.m(res);
        m.size = 0;
        m.data = 0;
    }

    /// (AllocateResData): FreeChunk until the size fits, then the bytes from
    /// allocator (6 more with the prefix, the data after it; 10 more padded); the budget
    /// loses the size, and gets it back when the allocation fails.
    pub fn alloc_data(&mut self, host: &mut dyn Host, res: ResId) -> bool {
        loop {
            if self.r(res).size as i32 <= self.available {
                break;
            }
            if !self.free_chunk(host) {
                break;
            }
        }
        let r = self.r(res).clone();
        self.available = self.available.wrapping_sub(r.size as i32);
        let data = if r.prefixed != 0 {
            host.alloc(r.size.wrapping_add(6)).wrapping_add(6)
        } else if r.padded != 0 {
            host.alloc(r.size.wrapping_add(10))
        } else {
            host.alloc(r.size)
        };
        self.m(res).data = data;
        if data == 0 {
            self.available = self.available.wrapping_add(r.size as i32);
        }
        data != 0
    }

    /// CExoResMan::FreeChunk: walks the cache from its head while it isn't empty and
    /// less than CHUNK was freed: an undemanded resource not loading is told, freed
    /// and taken out (flags 4, 0x10 and 0x100 cleared); a demanded one only leaves the cache.
    /// Whether anything was freed.
    pub fn free_chunk(&mut self, host: &mut dyn Host) -> bool {
        let mut freed: u32 = 0;
        let mut at = 0;
        while at < self.cached.len() && !self.cached.is_empty() && freed < CHUNK {
            let res = self.cached[at];
            let r = self.r(res).clone();
            if r.flags & LOADING != 0 {
                at += 1;
                continue;
            }
            if r.demands == 0 {
                host.on_freed(self, res);
                freed = freed.wrapping_sub(self.available as u32);
                self.free_data(host, res);
                freed = freed.wrapping_add(self.available as u32);
                let m = self.m(res);
                m.flags &= !LOADED;
                m.flags &= !LOADING;
                m.flags &= !CACHED;
            } else {
                self.m(res).flags &= !CACHED;
            }
            if let Some(i) = self.cached.iter().position(|&c| c == res) {
                self.cached.remove(i);
                if i < at {
                    at -= 1;
                }
            }
        }
        freed != 0
    }

    /// : when the resource is in the cache: told; unless loading
    /// taken out and freed (flags 4, 0x10, 0x100 cleared), 1. Else 0.
    pub fn unload(&mut self, host: &mut dyn Host, res: ResId) -> bool {
        if res == 0 || self.r(res).data == 0 {
            return false;
        }
        let Some(i) = self.cached.iter().position(|&c| c == res) else { return false };
        host.on_freed(self, res);
        if self.r(res).flags & LOADING != 0 {
            return false;
        }
        self.cached.remove(i);
        self.free_data(host, res);
        let m = self.m(res);
        m.flags &= !LOADED;
        m.flags &= !LOADING;
        m.flags &= !CACHED;
        true
    }

    /// CExoResMan::Dump: an undemanded resource with bytes (loaded or
    /// loading) is unloaded; a demanded one is marked to go at its last Release.
    pub fn dump(&mut self, host: &mut dyn Host, res: ResId) {
        if res == 0 {
            return;
        }
        let r = self.r(res).clone();
        if r.demands == 0 {
            if (r.flags & LOADED != 0 || r.flags & LOADING != 0) && r.data != 0 {
                self.unload(host, res);
            }
        } else {
            self.m(res).flags = (r.flags & !CACHED) | CACHED;
        }
    }

    // --- Demand, request, release ------------------------------------------------------------

    /// CExoResMan::Demand: the resource's bytes, loading them now if needed; one more
    /// demand. 0 when it has no id, the load fails, or a background load fails to finish.
    pub fn demand(&mut self, host: &mut dyn Host, res: ResId) -> usize {
        if res == 0 {
            return 0;
        }
        let r = self.r(res).clone();
        if r.id == u32::MAX {
            return 0;
        }
        if r.flags & LOADED == 0 || r.data == 0 {
            if r.flags & LOADING == 0 {
                if !host.load(self, res, false) {
                    return 0;
                }
                if let Some(i) = self.requests.iter().position(|&q| q == res) {
                    self.requests.remove(i);
                }
            } else if self.service_file == 0 {
                return self.r(res).data;
            } else {
                while !host.read_done(self.service_file) {
                    host.sleep();
                }
                if self.finish_service(host) == 0 {
                    return 0;
                }
            }
        } else if r.demands == 0
            && r.flags & CACHED != 0
            && let Some(i) = self.cached.iter().position(|&c| c == res)
        {
            self.cached.remove(i);
            self.m(res).flags &= !CACHED;
        }
        let m = self.m(res);
        m.demands = m.demands.wrapping_add(1);
        m.data
    }

    /// CRes::Request: queues a background load (at the queue's tail on the first
    /// request); 0 for a loaded resource.
    pub fn request(&mut self, res: ResId) -> bool {
        if res == 0 || self.r(res).flags & LOADED != 0 {
            return false;
        }
        if self.r(res).requests == 0 {
            self.m(res).requests = 0;
            self.requests.push(res);
        }
        let m = self.m(res);
        m.requests = m.requests.wrapping_add(1);
        true
    }

    /// CExoResMan::CancelRequest: one request less; at the last one a background load
    /// in flight is abandoned (its file released or deleted, the service cleared) and the
    /// resource leaves the queue. The requests left.
    pub fn cancel_request(&mut self, host: &mut dyn Host, res: ResId) -> u16 {
        if res == 0 || self.r(res).flags & LOADED != 0 || self.r(res).requests == 0 {
            return 0;
        }
        self.m(res).requests -= 1;
        let r = self.r(res).clone();
        if r.requests == 0 && r.flags & LOADING != 0 {
            let table = self.table_handle(res);
            if table == 0 {
                return 0;
            }
            match r.loader() {
                0 => {
                    host.file(table, r.file_index(), FileCall::Release);
                }
                1 | 2 => {
                    host.file(table, 0, FileCall::Release);
                }
                _ => {
                    if self.service_file != 0 && self.r(res).requests == 0 {
                        host.delete_service_file(self.service_file);
                    }
                }
            }
            self.servicing = 0;
            self.service_file = 0;
        }
        if let Some(i) = self.requests.iter().position(|&q| q == res)
            && self.r(res).requests == 0
        {
            self.requests.remove(i);
        }
        self.r(res).requests
    }

    /// CExoResMan::Release: one demand less. A RIM resource's file is released first.
    /// At the last demand the resource goes to the cache's head (flag 0x100), or, when it was
    /// marked to go, is dumped. -1 for an undemanded resource; else 0, or the demands before.
    pub fn release(&mut self, host: &mut dyn Host, res: ResId) -> i32 {
        if res == 0 {
            return -1;
        }
        if self.r(res).loader() == 1 {
            let table = self.table_handle(res);
            host.file(table, 0, FileCall::Release);
        }
        let demands = self.r(res).demands;
        if demands >= 2 {
            self.m(res).demands -= 1;
            return demands as i32;
        }
        if demands == 0 {
            return -1;
        }
        self.m(res).demands = 0;
        if self.r(res).flags & CACHED == 0 {
            self.cached.insert(0, res);
            let m = self.m(res);
            m.flags = (m.flags & !CACHED) | CACHED;
        } else {
            self.dump(host, res);
            if self.r(res).data != 0 {
                self.cached.insert(0, res);
                self.dump(host, res);
            }
            self.m(res).flags &= !CACHED;
        }
        0
    }

    /// CRes::GetDemands.
    pub fn demands(&self, res: ResId) -> u16 {
        self.r(res).demands
    }

    /// CRes::~CRes: Dump. (The caller then forgets the CRes.)
    pub fn destroy(&mut self, host: &mut dyn Host, res: ResId) {
        self.dump(host, res);
    }

    // --- The objects' resources --------------------------------------------------------------

    /// CExoResMan::GetResObject: the entry's CRes (0 when GetKeyEntry finds none)
    /// one more object on it. (The debug message it builds for a first use is never shown.)
    pub fn get_res_object(&mut self, resref: &[u8; 16], restype: u16) -> usize {
        let Some((_, entry)) = self.key_entry(resref, restype) else { return 0 };
        let res = self.slot(entry).map_or(0, |s| s.res);
        if res != 0 {
            let m = self.m(res);
            m.objects = m.objects.wrapping_add(1);
        }
        res
    }

    /// CExoResMan::SetResObject: gives an entry without one the CRes, which takes the
    /// entry, one object and the entry's id.
    pub fn set_res_object(&mut self, resref: &[u8; 16], restype: u16, res: ResId) {
        if res == 0 {
            return;
        }
        let Some((_, entry)) = self.key_entry(resref, restype) else { return };
        let Some(slot) = self.slot_mut(entry) else { return };
        if slot.res != 0 {
            return;
        }
        slot.res = res;
        let id = slot.id;
        let m = self.m(res);
        m.entry = entry;
        m.objects = 1;
        m.id = id;
    }

    /// CExoResMan::ReleaseResObject: one object less; at the last one an undemanded
    /// resource leaves its entry, is dumped and, when kept, marked orphaned. The objects left.
    /// (A CRes orphaned while demanded by RebuildTable or DestroyTable keeps an entry the table
    /// freed; the game then writes 0 into that freed memory. Here no slot answers the address
    /// so nothing is written; resman-reference counts those calls apart.)
    pub fn release_res_object(&mut self, host: &mut dyn Host, res: ResId) -> u32 {
        if res == 0 {
            return 0;
        }
        let r = self.r(res).clone();
        if r.objects >= 2 {
            self.m(res).objects -= 1;
            return r.objects - 1;
        }
        self.m(res).objects = 0;
        if r.demands == 0 {
            if r.entry != 0
                && let Some(slot) = self.slot_mut(r.entry)
            {
                slot.res = 0;
            }
            self.dump(host, res);
            if self.r(res).flags & KEPT != 0 {
                let m = self.m(res);
                m.flags = (m.flags & !ORPHANED) | ORPHANED;
            }
        }
        0
    }

    // --- The service thread --------------------------------------------------------------------

    /// : the background load of `servicing` is done: its file's read ended (a BIF's
    /// or the archive's EndAsync, a folder's file deleted), the resource loaded; with bytes, its
    /// requests cleared, told and taken off the queue's head. dispatch table
    /// answer, 0 otherwise.
    pub fn finish_service(&mut self, host: &mut dyn Host) -> u32 {
        let res = self.servicing;
        let table = self.table_handle(res);
        if table == 0 {
            return 0;
        }
        let r = self.r(res).clone();
        match r.loader() {
            0 => {
                host.file(table, r.file_index(), FileCall::EndAsync);
            }
            1 | 2 => {
                host.file(table, 0, FileCall::EndAsync);
            }
            _ => {
                if self.service_file != 0 {
                    host.delete_service_file(self.service_file);
                    self.service_file = 0;
                }
            }
        }
        let m = self.m(res);
        m.flags &= !LOADING;
        m.flags = (m.flags & !LOADED) | LOADED;
        if self.r(res).data == 0 {
            return 0;
        }
        self.m(res).requests = 0;
        let answer = host.on_serviced(self, res);
        if !self.requests.is_empty() {
            self.requests.remove(0);
        }
        self.servicing = 0;
        self.service_file = 0;
        answer
    }

    /// : one step of the service thread over the queue's head: a resource without
    /// an id or already loaded leaves the queue; one not yet loading starts a background load
    /// (flag 0x10 once it is going); one loading is finished once its read is done.
    pub fn service(&mut self, host: &mut dyn Host) {
        if self.blocked != 0 || self.requests.is_empty() {
            return;
        }
        if self.servicing == 0 {
            self.servicing = self.requests[0];
        }
        let res = self.servicing;
        let r = self.r(res).clone();
        if r.id == u32::MAX || r.flags & LOADED != 0 {
            self.requests.remove(0);
            self.servicing = 0;
            self.service_file = 0;
        } else if r.flags & LOADING == 0 {
            if host.load(self, res, true) && self.r(res).flags & LOADED == 0 {
                let m = self.m(res);
                m.flags = (m.flags & !LOADING) | LOADING;
            }
        } else if self.service_file != 0 && host.read_done(self.service_file) {
            self.finish_service(host);
        }
    }

    // --- Reading a resource raw (CRes::ReadRaw) --------------------------------------------

    /// CRes::GetResRef: the entry's CResRef and type.
    pub fn res_ref(&self, res: ResId) -> Option<([u8; 16], u16)> {
        self.slot(self.r(res).entry).map(|s| (s.resref, s.restype))
    }

    /// : `size` bytes of the resource
    /// into `buffer`, by the loader its id names, without keeping them. Whether it worked.
    pub fn read_raw(&mut self, host: &mut dyn Host, res: ResId, size: u32, buffer: usize) -> bool {
        match self.r(res).loader() {
            0 => self.read_raw_bif(host, res, size, buffer),
            1 => self.read_raw_rim(host, res, size, buffer),
            2 => self.read_raw_erf(host, res, size, buffer),
            _ => self.read_raw_folder(host, res, size, buffer),
        }
    }

    /// : the folder's file "<table name>\<resref>" with the entry's type, opened
    /// "rb" (the entry's override subfolder is not used); the CRes's size becomes `size`.
    pub fn read_raw_folder(&mut self, host: &mut dyn Host, res: ResId, size: u32, buffer: usize) -> bool {
        if res == 0 || self.r(res).entry == 0 {
            return false;
        }
        let Some(table) = self.get_table(res) else { return false };
        let Some((resref, restype)) = self.res_ref(res) else { return false };
        let end = resref.iter().position(|&c| c == 0).unwrap_or(16);
        let name = [&table.name[..], b"\\", &resref[..end]].concat();
        if host.read_file(&name, restype, buffer, size).is_none() {
            return false;
        }
        self.m(res).size = size;
        true
    }

    /// : through the ERF's file (opened, read; on a whole read the CRes unloaded
    /// and the file released).
    pub fn read_raw_erf(&mut self, host: &mut dyn Host, res: ResId, size: u32, buffer: usize) -> bool {
        if res == 0 {
            return false;
        }
        let table = self.table_handle(res);
        if table == 0 {
            return false;
        }
        host.file(table, 0, FileCall::AddRef);
        self.m(res).size = size;
        let id = self.r(res).id;
        if host.file(table, 0, FileCall::Read { id, buffer, size }) != size {
            return false;
        }
        self.unload(host, res);
        host.file(table, 0, FileCall::Release);
        true
    }

    /// : the RIM's image file asked the size (unused), the CRes's bytes allocated
    /// (AllocateResData), then the image read.
    pub fn read_raw_rim(&mut self, host: &mut dyn Host, res: ResId, size: u32, buffer: usize) -> bool {
        if res == 0 {
            return false;
        }
        let table = self.table_handle(res);
        if table == 0 {
            return false;
        }
        let id = self.r(res).id;
        host.file(table, 0, FileCall::Size(id & 0x3fff));
        self.m(res).size = size;
        if !self.alloc_data(host, res) {
            return false;
        }
        host.file(table, 0, FileCall::Read { id, buffer, size }) == size
    }

    /// : through the BIF's file: opened, at most the resource's size read, released.
    pub fn read_raw_bif(&mut self, host: &mut dyn Host, res: ResId, size: u32, buffer: usize) -> bool {
        if res == 0 {
            return false;
        }
        let table = self.table_handle(res);
        if table == 0 {
            return false;
        }
        let (id, bif) = (self.r(res).id, self.r(res).file_index());
        host.file(table, bif, FileCall::AddRef);
        let have = host.file(table, bif, FileCall::Size(id & 0x3fff));
        let size = if (have as i32) < size as i32 { have } else { size };
        self.m(res).size = size;
        if host.file(table, bif, FileCall::Read { id, buffer, size }) != size {
            return false;
        }
        host.file(table, bif, FileCall::Release);
        true
    }

    /// the service thread: while the manager exists and isn't stopping, a turn of
    /// under the lock, then the thread suspends itself until resumed.
    pub fn thread_turn(&mut self, turn: &mut dyn FnMut(&mut ExoResMan)) -> bool {
        if self.stop != 0 {
            return false;
        }
        turn(self);
        true
    }

    /// : hands the service thread a table to register (spinning while one waits):
    /// the name, kind and class, the flag set, the result cleared, the thread resumed.
    pub fn queue_table(&mut self, name: &[u8], kind: u32, class: u32) {
        self.request_name = name.to_vec();
        self.request_kind = kind;
        self.request_class = class;
        self.table_request = 1;
        self.request_done = 0;
    }
}

/// CExoKeyTable::GetEntryCount: the slots with a type, without the static types
/// (GetIsStaticType) unless `all`.
pub fn entry_count(slots: &[Slot], all: bool) -> u32 {
    slots.iter().filter(|s| s.restype != 0xffff && (all || !is_static_type(s.restype))).count() as u32
}

/// CExoResMan::GetIsStaticType: the types the engine keeps for the whole game
/// (mdl, tex, plt...: 2009..3003 as the switch lists them).
pub fn is_static_type(restype: u16) -> bool {
    matches!(
        restype,
        0x7d9 | 0x7da | 0x7dc | 0x7e9 | 0x7eb | 0x7ed | 0x7ee | 0x7f0 | 0x7f3 | 0x7f8 | 0x7fa | 0x7fc | 0x7fe | 0x803 | 0x808 | 0x80a | 0xbbb
    )
}

pub fn cache_resource(name: &tsl_formats::exo::ExoString, _kind: u16) -> tsl_formats::exo::ExoString {
    name.string_copy()
}

/// The game's AddKeyTable callers by kind: AddFixedKeyTableFile (1), AddResourceDirectory (2),
/// AddEncapsulatedResourceFile (3, with its class), AddResourceImageFile (4); the Remove ones and
/// UpdateDirectoryKeyTable are RemoveKeyTable/UpdateKeyTable with the kind.
pub const ADD_KIND: [(usize, u32); 4] = [(0x0071_1670, 1), (0x0071_1690, 2), (0x0071_15c0, 3), (0x0071_15e0, 4)];

// --- CExoStringList as CExoResMan uses it -------------------------------------------------------

/// CExoStringList::AddSorted with duplicates mode 1 (an equal string is dropped), in
/// its own search: the first and last strings first, then a halving walk whose step is
/// `(hi - lo) / 2` toward the side the comparison picks.
pub fn add_sorted(list: &mut Vec<Vec<u8>>, s: Vec<u8>) {
    let n = list.len() as i32;
    let cmp = |a: &[u8], b: &[u8]| -> i32 {
        match a.cmp(b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    };
    let mut done = false;
    let mut c = 0;
    let mut lo = 0i32;
    let mut hi = 0i32;
    if n > 0 {
        c = cmp(&s, &list[0]);
        if c < 0 {
            list.insert(0, s.clone());
            done = true;
        } else if c == 0 {
            done = true;
        }
    }
    if !done && n > 0 {
        hi = n - 1;
        c = cmp(&s, &list[hi as usize]);
        if c >= 1 {
            list.push(s.clone());
            done = true;
        } else if c == 0 {
            done = true;
        }
    }
    let mut step;
    let mut at = n / 2;
    while !done && 1 < hi - lo {
        c = cmp(&s, &list[at as usize]);
        if c < 0 {
            hi = at;
            step = -1;
        } else if c < 1 {
            done = true;
            break;
        } else {
            lo = at;
            step = 1;
        }
        step *= (hi - lo) / 2;
        at += step;
    }
    if !done {
        let at = if c < 1 { at } else { at + 1 };
        list.insert(at.clamp(0, list.len() as i32) as usize, s);
    }
}

/// CExoStringList::Merge(other, 0, 1): a new sorted list without duplicates holding
/// this list's strings, then the other's, each through Add.
pub fn merge(this: &[Vec<u8>], other: Option<&[Vec<u8>]>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for s in this.iter().chain(other.into_iter().flatten()) {
        add_sorted(&mut out, s.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        next: usize,
        freed: Vec<usize>,
        told: Vec<(&'static str, ResId)>,
        files: Vec<(usize, u32, FileCall)>,
        fail_alloc: bool,
    }

    impl Host for Fake {
        fn load(&mut self, rm: &mut ExoResMan, res: ResId, _background: bool) -> bool {
            rm.res.get_mut(&res).unwrap().size = 100 + res as u32;
            if !rm.alloc_data(self, res) {
                return false;
            }
            let m = rm.res.get_mut(&res).unwrap();
            m.flags = (m.flags & !LOADED) | LOADED;
            self.on_serviced(rm, res) != 0
        }
        fn on_freed(&mut self, _rm: &mut ExoResMan, res: ResId) {
            self.told.push(("freed", res));
        }
        fn on_serviced(&mut self, _rm: &mut ExoResMan, res: ResId) -> u32 {
            self.told.push(("serviced", res));
            1
        }
        fn alloc(&mut self, _bytes: u32) -> usize {
            if self.fail_alloc {
                return 0;
            }
            self.next += 0x1000;
            self.next
        }
        fn free(&mut self, block: usize) {
            self.freed.push(block);
        }
        fn file(&mut self, table: usize, index: u32, call: FileCall) -> u32 {
            self.files.push((table, index, call));
            0
        }
        fn delete_service_file(&mut self, _file: usize) {}
        fn read_done(&mut self, _file: usize) -> bool {
            true
        }
    }

    fn rm_with(res: &[ResId]) -> ExoResMan {
        let mut rm = ExoResMan::new(0x4000_0000);
        rm.tables[1].push(Table { handle: 0x5000, skip: 0, class: 0, slots_at: 0x9000, slots: Vec::new(), kind: 2, name: b"WORK:".to_vec(), id: 0x8000_0001 });
        for &r in res {
            rm.res.insert(r, Res { id: 0xc000_0000 | 1 << 14, ..Res::new() });
        }
        rm
    }

    #[test]
    fn budget_is_half_the_memory_signed() {
        assert_eq!(budget_for(0x4000_0000), 0x2000_0000);
        assert_eq!(budget_for(0x0100_0000), MIN_BUDGET);
        assert_eq!(budget_for(0x0200_0001), MIN_BUDGET);
        assert_eq!(budget_for(0x0200_0002), 0x100_0001);
        // An LAA process sees 4 GB: negative as an int, so the minimum.
        assert_eq!(budget_for(0xffff_ffff), MIN_BUDGET);
        assert_eq!(budget_for(0x8000_0000), MIN_BUDGET);
        assert_eq!(budget_for(0x7fff_ffff), 0x3fff_ffff);
    }

    #[test]
    fn new_res_matches_the_constructor() {
        let r = Res::new();
        assert_eq!((r.id, r.flags, r.demands, r.requests, r.data), (u32::MAX, 0, 0, 0, 0));
    }

    #[test]
    fn demand_release_cache_and_free() {
        let mut rm = rm_with(&[1, 2]);
        let mut h = Fake::default();
        let budget = rm.available;
        let d = rm.demand(&mut h, 1);
        assert_ne!(d, 0);
        assert_eq!(rm.res[&1].demands, 1);
        assert_eq!(rm.available, budget - 101);
        // A second demand of a loaded resource only counts.
        assert_eq!(rm.demand(&mut h, 1), d);
        assert_eq!(rm.release(&mut h, 1), 2);
        assert_eq!(rm.release(&mut h, 1), 0);
        assert_eq!(rm.cached, vec![1]);
        assert_eq!(rm.res[&1].flags, LOADED | CACHED);
        assert_eq!(rm.release(&mut h, 1), -1);
        // Demanded again out of the cache: no load.
        assert_eq!(rm.demand(&mut h, 1), d);
        assert!(rm.cached.is_empty());
        assert_eq!(rm.res[&1].flags, LOADED);
        rm.release(&mut h, 1);
        // FreeChunk frees it.
        assert!(rm.free_chunk(&mut h));
        assert_eq!(rm.res[&1].flags, 0);
        assert_eq!(rm.res[&1].data, 0);
        assert_eq!(rm.available, budget);
        assert_eq!(h.freed, vec![d]);
        assert!(!rm.free_chunk(&mut h));
    }

    #[test]
    fn dump_of_a_demanded_resource_waits_for_its_last_release() {
        let mut rm = rm_with(&[1]);
        let mut h = Fake::default();
        rm.demand(&mut h, 1);
        rm.dump(&mut h, 1);
        assert_eq!(rm.res[&1].flags, LOADED | CACHED);
        assert!(rm.cached.is_empty());
        // The last release dumps it: into the cache, then out and freed.
        assert_eq!(rm.release(&mut h, 1), 0);
        assert!(rm.cached.is_empty());
        assert_eq!(rm.res[&1].flags, 0);
        assert_eq!(rm.res[&1].data, 0);
    }

    #[test]
    fn requests_queue_and_cancel() {
        let mut rm = rm_with(&[1, 2]);
        let mut h = Fake::default();
        assert!(rm.request(1));
        assert!(rm.request(2));
        assert!(rm.request(1));
        assert_eq!(rm.requests, vec![1, 2]);
        assert_eq!(rm.res[&1].requests, 2);
        assert_eq!(rm.cancel_request(&mut h, 1), 1);
        assert_eq!(rm.requests, vec![1, 2]);
        assert_eq!(rm.cancel_request(&mut h, 1), 0);
        assert_eq!(rm.requests, vec![2]);
        // The service thread loads the head in the background.
        rm.service(&mut h);
        assert_eq!(rm.servicing, 2);
        assert_eq!(rm.res[&2].flags & LOADED, LOADED);
        rm.service(&mut h);
        assert!(rm.requests.is_empty());
        assert_eq!(rm.servicing, 0);
        // A loaded resource can't be requested.
        assert!(!rm.request(2));
        // Demand of a queued resource takes it off the queue.
        rm.request(1);
        rm.demand(&mut h, 1);
        assert!(rm.requests.is_empty());
    }

    #[test]
    fn free_chunk_skips_loading_and_unlinks_demanded() {
        let mut rm = rm_with(&[1, 2, 3]);
        let mut h = Fake::default();
        for r in [1, 2, 3] {
            rm.demand(&mut h, r);
            rm.release(&mut h, r);
        }
        assert_eq!(rm.cached, vec![3, 2, 1]);
        rm.res.get_mut(&2).unwrap().flags |= LOADING;
        rm.res.get_mut(&3).unwrap().demands = 1;
        assert!(rm.free_chunk(&mut h));
        assert_eq!(rm.cached, vec![2]);
        assert_eq!(rm.res[&3].flags, LOADED);
        assert_eq!(rm.res[&1].flags, 0);
    }

    #[test]
    fn allocation_failure_gives_the_budget_back() {
        let mut rm = rm_with(&[1]);
        let mut h = Fake { fail_alloc: true, ..Fake::default() };
        let before = rm.available;
        assert_eq!(rm.demand(&mut h, 1), 0);
        assert_eq!(rm.available, before);
        // With a prefix, a failed allocation still leaves data 6 (the game adds 6 to 0).
        rm.res.get_mut(&1).unwrap().prefixed = 1;
        rm.res.get_mut(&1).unwrap().size = 10;
        assert!(rm.alloc_data(&mut h, 1));
        assert_eq!(rm.res[&1].data, 6);
    }

    #[test]
    fn static_types() {
        let types: Vec<u16> = (0..=u16::MAX).filter(|&t| is_static_type(t)).collect();
        assert_eq!(types, vec![2009, 2010, 2012, 2025, 2027, 2029, 2030, 2032, 2035, 2040, 2042, 2044, 2046, 2051, 2056, 2058, 3003]);
    }

    #[test]
    fn sorted_lists_merge_without_duplicates() {
        let v = |s: &[&str]| s.iter().map(|x| x.as_bytes().to_vec()).collect::<Vec<_>>();
        let mut l = Vec::new();
        for s in ["m", "c", "x", "a", "c", "z", "b", "n", "o", "p", "d"] {
            add_sorted(&mut l, s.as_bytes().to_vec());
        }
        assert_eq!(l, v(&["a", "b", "c", "d", "m", "n", "o", "p", "x", "z"]));
        assert_eq!(merge(&v(&["b", "a"]), Some(&v(&["c", "a"]))), v(&["a", "b", "c"]));
    }

    /// AddSorted's halving walk puts every string where a plain sort would, whatever order they arrive in and with repeats (so the order of
    /// GetResOfType's merged list does not depend on the order of the key tables' slots, which the standalone's sources do not keep).
    #[test]
    fn the_sorted_insert_is_a_sort_in_any_arrival_order() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for round in 0..3000 {
            let n = (next() % 40) as usize;
            let items: Vec<Vec<u8>> = (0..n).map(|_| format!("{}{}", ["a", "b", "tsl_", "w_", "g_i_"][(next() % 5) as usize], next() % 25).into_bytes()).collect();
            let mut l = Vec::new();
            for s in &items {
                add_sorted(&mut l, s.clone());
            }
            let mut want = items.clone();
            want.sort();
            want.dedup();
            assert_eq!(l, want, "round {round}: {:?}", items.iter().map(|s| String::from_utf8_lossy(s).into_owned()).collect::<Vec<_>>());
        }
    }
}
