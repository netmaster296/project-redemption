//! CSWSModule::~CSWSModule (no arguments, only its scalar deleting
//! destructor calls it, from UnloadModule's module deletion): what taking a module
//! down does, in the destructor's order.

use crate::layout::INVALID;

/// The vtables the destructor writes.
pub const MODULE_VTABLE: u32 = 0x0099_49b0;
pub const MODULE_OBJECT_VTABLE: u32 = 0x0099_493c;
pub const GAME_OBJECT_VTABLE: u32 = 0x0099_2fcc;

/// The module's fields the destructor reads or writes.
pub mod at {
    pub const IFO_RES: usize = 0x8;
    pub const OBJECT_VTABLE: usize = 0x1c;
    pub const ID: usize = 0x20;
    pub const LOC_STRINGS: usize = 0x28;
    pub const BLOCKS: usize = 0x2c;
    pub const AREA_ID: usize = 0x40;
    pub const AREA_ENTRIES: usize = 0x48;
    pub const BUFFER_54: usize = 0x54;
    pub const BUFFER_58: usize = 0x58;
    pub const RESOURCE_NAME: usize = 0x5c;
    pub const IFO_KEPT: usize = 0x1f8;
    pub const HOLDER_238: usize = 0x238;
    pub const TIME_23C: usize = 0x23c;
    pub const TIME_240: usize = 0x240;
    /// The server's internal object's fields sets.
    pub const SERVER_1F324: usize = 0x1_f324;
    pub const SERVER_1F328: usize = 0x1_f328;
}

/// A member's destructor, at its offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Member {
    /// CExoString::~CExoString.
    String(usize),
    /// Free: the pointer at the offset freed and set to 0.
    Free(usize),
    Holder(usize),
    /// `lifecycle helper(at, 8, count, ~CExoString)`.
    Strings(usize, usize),
    /// CSWSScriptVarTable::~CSWSScriptVarTable.
    Variables(usize),
    /// CExoLocString::~CExoLocString.
    LocString(usize),
    /// CExoLinkedList<uint>::~CExoLinkedList.
    List(usize),
}

/// The members' destructors in the order the destructor runs them.
pub const MEMBERS: [Member; 14] = [
    Member::String(0x224),
    Member::String(0x218),
    Member::Free(0x1fc),
    Member::Holder(0x1ec),
    Member::Free(0x15c),
    Member::Free(0x150),
    Member::Strings(0xd0, 15),
    Member::Variables(0x8c),
    Member::LocString(0x64),
    Member::String(0x5c),
    Member::LocString(0x4c),
    Member::List(0x48),
    Member::List(0x2c),
    Member::List(0x28),
];

/// The module as its destructor takes it down.
pub trait Teardown {
    /// A DWORD of the module's.
    fn field(&mut self, at: usize) -> u32;
    fn set_field(&mut self, at: usize, value: u32);
    /// CRes::Release on module.ifo's CRes (+8).
    fn release_ifo(&mut self);
    /// then on the list at `list`: None when it's empty, else the
    /// head's data, taken off.
    fn pop(&mut self, list: usize) -> Option<u32>;
    fn delete_entry(&mut self, list: usize, entry: u32);
    /// CServerExoApp::GetAreaByGameObjectID(id): an area there.
    fn find_area(&mut self, id: u32) -> bool;
    /// on it, then its deleting destructor.
    fn delete_area(&mut self);
    /// The resource name.
    fn resource_name(&mut self) -> String;
    /// CSWSModule::RemoveModuleResources(name).
    fn remove_module_resources(&mut self, name: &str);
    /// CExoString::operator=("") on.
    fn clear_resource_name(&mut self);
    fn free(&mut self, block: u32);
    fn empty_holder(&mut self, holder: u32);
    /// CGameObjectArray::Delete(id).
    fn delete_object(&mut self, id: u32);
    fn set_server_field(&mut self, at: usize, value: u32);
    /// A member's destructor.
    fn destroy(&mut self, member: Member);
}

/// CSWSModule::~CSWSModule.
pub fn destroy_module(h: &mut impl Teardown) {
    h.set_field(0, MODULE_VTABLE);
    h.set_field(at::OBJECT_VTABLE, MODULE_OBJECT_VTABLE);
    if h.field(at::IFO_KEPT) == 0 {
        h.release_ifo();
    }
    while let Some(entry) = h.pop(at::AREA_ENTRIES) {
        if entry != 0 {
            h.delete_entry(at::AREA_ENTRIES, entry);
        }
    }
    let area = h.field(at::AREA_ID);
    if h.find_area(area) {
        h.delete_area();
    }
    while let Some(entry) = h.pop(at::BLOCKS) {
        h.delete_entry(at::BLOCKS, entry);
    }
    while let Some(entry) = h.pop(at::LOC_STRINGS) {
        if entry != 0 {
            h.delete_entry(at::LOC_STRINGS, entry);
        }
    }
    let name = h.resource_name();
    h.remove_module_resources(&name);
    h.clear_resource_name();
    for buffer in [at::BUFFER_58, at::BUFFER_54] {
        let p = h.field(buffer);
        if p != 0 {
            h.free(p);
        }
    }
    let holder = h.field(at::HOLDER_238);
    if holder != 0 {
        h.empty_holder(holder);
        h.free(holder);
        h.set_field(at::HOLDER_238, 0);
    }
    let id = h.field(at::ID);
    h.delete_object(id);
    h.set_server_field(at::SERVER_1F324, INVALID);
    h.set_server_field(at::SERVER_1F328, 0);
    h.set_field(at::TIME_240, 0);
    h.set_field(at::TIME_23C, INVALID);
    for m in MEMBERS {
        h.destroy(m);
    }
    h.set_field(at::OBJECT_VTABLE, GAME_OBJECT_VTABLE);
}

/// A module as plain facts, for `Script`.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub fields: Vec<(usize, u32)>,
    pub area_entries: Vec<u32>,
    pub blocks: Vec<u32>,
    pub loc_strings: Vec<u32>,
    pub area: bool,
    pub resource_name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Script {
    pub facts: Facts,
    pub steps: Vec<String>,
    /// Each field written, last write per offset.
    pub written: Vec<(usize, u32)>,
    pub server_written: Vec<(usize, u32)>,
}

impl Script {
    pub fn new(facts: Facts) -> Script {
        Script { facts, ..Script::default() }
    }

    fn note(&mut self, s: String) {
        self.steps.push(s);
    }
}

impl Teardown for Script {
    fn field(&mut self, at: usize) -> u32 {
        if let Some(&(_, v)) = self.written.iter().rev().find(|(a, _)| *a == at) {
            return v;
        }
        self.facts.fields.iter().find(|(a, _)| *a == at).map_or(0, |f| f.1)
    }
    fn set_field(&mut self, at: usize, value: u32) {
        self.written.retain(|(a, _)| *a != at);
        self.written.push((at, value));
        self.note(format!("field({at:#x}) = {value:#x}"));
    }
    fn release_ifo(&mut self) {
        self.note("module.ifo released".into());
    }
    fn pop(&mut self, list: usize) -> Option<u32> {
        let l = match list {
            at::AREA_ENTRIES => &mut self.facts.area_entries,
            at::BLOCKS => &mut self.facts.blocks,
            _ => &mut self.facts.loc_strings,
        };
        (!l.is_empty()).then(|| l.remove(0))
    }
    fn delete_entry(&mut self, _list: usize, entry: u32) {
        self.note(format!("entry {entry:#x} deleted"));
    }
    fn find_area(&mut self, id: u32) -> bool {
        self.note(format!("area {id:#x} looked up"));
        self.facts.area
    }
    fn delete_area(&mut self) {
        self.note("area's objects and area deleted".into());
    }
    fn resource_name(&mut self) -> String {
        self.facts.resource_name.clone()
    }
    fn remove_module_resources(&mut self, name: &str) {
        self.note(format!("RemoveModuleResources({name})"));
    }
    fn clear_resource_name(&mut self) {
        self.note("= \"\"".into());
    }
    fn free(&mut self, block: u32) {
        self.note(format!("{block:#x} freed"));
    }
    fn empty_holder(&mut self, holder: u32) {
        self.note(format!("{holder:#x} emptied"));
    }
    fn delete_object(&mut self, id: u32) {
        self.note(format!("object {id:#x} deleted"));
    }
    fn set_server_field(&mut self, at: usize, value: u32) {
        self.server_written.push((at, value));
        self.note(format!("server = {value:#x}"));
    }
    fn destroy(&mut self, member: Member) {
        match member {
            Member::Free(at) | Member::Holder(at) => {
                self.written.retain(|(a, _)| *a != at);
                self.written.push((at, 0));
            }
            _ => {}
        }
        self.note(format!("{member:?} destroyed"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_destructor_runs_in_the_games_order() {
        let facts = Facts {
            fields: vec![(at::IFO_KEPT, 0), (at::AREA_ID, 0x7f00_0001), (at::ID, 0x7f00_0000), (at::BUFFER_58, 0x1000), (at::BUFFER_54, 0), (at::HOLDER_238, 0x2000)],
            area_entries: vec![0x10, 0],
            blocks: vec![0x20],
            loc_strings: vec![0, 0x30],
            area: true,
            resource_name: "CURRENTGAME:201tel".into(),
        };
        let mut s = Script::new(facts);
        destroy_module(&mut s);
        let want = [
            "field(0x0) = 0x9949b0",
            "field(0x1c) = 0x99493c",
            "module.ifo released",
            "entry 0x10 deleted",
            "area 0x7f000001 looked up",
            "area's objects and area deleted",
            "entry 0x20 deleted",
            "entry 0x30 deleted",
            "RemoveModuleResources(CURRENTGAME:201tel)",
            "= \"\"",
            "0x1000 freed",
            "0x2000 emptied",
            "0x2000 freed",
            "field(0x238) = 0x0",
            "object 0x7f000000 deleted",
            "server = 0x7f000000",
            "server = 0x0",
            "field(0x240) = 0x0",
            "field(0x23c) = 0x7f000000",
            "String(548) destroyed",
            "String(536) destroyed",
            "Free(508) destroyed",
            "Holder(492) destroyed",
            "Free(348) destroyed",
            "Free(336) destroyed",
            "Strings(208, 15) destroyed",
            "Variables(140) destroyed",
            "LocString(100) destroyed",
            "String(92) destroyed",
            "LocString(76) destroyed",
            "List(72) destroyed",
            "List(44) destroyed",
            "List(40) destroyed",
            "field(0x1c) = 0x992fcc",
        ];
        assert_eq!(s.steps, want);
        // A module loaded from a .rsv keeps its module.ifo; no area, no holder.
        let mut s = Script::new(Facts { fields: vec![(at::IFO_KEPT, 1)], ..Facts::default() });
        destroy_module(&mut s);
        assert!(!s.steps.iter().any(|t| t.contains("released") || t.contains("area's") || t.contains("emptied")), "{:?}", s.steps);
    }
}
