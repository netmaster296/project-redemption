//! An object's script variable tables, as the game keeps, loads and saves them.
//!
//! - CSWVarTable: 160 booleans as five
//! words, then 32 numbers (tsl-nwscript's `commands::locals` image: the scripts' local
//! booleans and numbers). Saved as the struct "SWVarTable" (BitArray of five DWORD Variables
//! ByteArray of 32 BYTE Variables). `load_var_table` and `save_var_table` are its two.
//!
//! `lifted_vars` lists the game's functions this module holds.

use crate::gff::{Reader, Reads, ResList};
use crate::save::gff::Out;

/// The types a CSWSScriptVar holds.
pub const INT: u32 = 1;
pub const FLOAT: u32 = 2;
pub const STRING: u32 = 3;
pub const OBJECT: u32 = 4;
pub const LOCATION: u32 = 5;
/// GetObject's answer for no such variable (OBJECT_INVALID).
pub const NO_OBJECT: u32 = 0x7f00_0000;
/// CExoArrayList<CSWSScriptVar>::Add's first allocation (then doubled each time it's full).
pub const FIRST_ALLOCATION: u32 = 0x10;

/// A CSWSScriptVar's value, by its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Int(i32),
    /// The float's bits.
    Float(u32),
    /// The CExoString the value points to (empty: null).
    String(Vec<u8>),
    Object(u32),
    /// The CScriptLocation the value points to: the position, then the orientation.
    Location([u32; 6]),
    /// A type MatchIndex was given that none of the setters use: the value's dword.
    Other(u32),
}

impl Value {
    /// What MatchIndex's new variable holds: 0, or a new empty CExoString / zeroed CScriptLocation.
    pub fn new(kind: u32) -> Value {
        match kind {
            INT => Value::Int(0),
            FLOAT => Value::Float(0),
            STRING => Value::String(Vec::new()),
            OBJECT => Value::Object(0),
            LOCATION => Value::Location([0; 6]),
            _ => Value::Other(0),
        }
    }
}

/// One CSWSScriptVar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptVar {
    pub name: Vec<u8>,
    pub kind: u32,
    pub value: Value,
}

/// SetInt's journal variables: the character after "NW_JOURNAL_" and the tag after the prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JournalVar {
    /// "NW_JOURNAL_ENTRY<tag>": CSWSJournal::SetState(tag, value, flag).
    Entry,
    /// "NW_JOURNAL_DATE<tag>":, the entry's day.
    Date,
    /// "NW_JOURNAL_TIME<tag>":, the entry's time.
    Time,
    /// "NW_JOURNAL_PICTURE<tag>": the creature's journal is fetched, nothing called.
    Picture,
}

/// The table's owner as SetInt reaches it.
pub trait Owner {
    fn has_journal(&mut self) -> bool;
    /// The journal call a NW_JOURNAL_* variable makes, with SetInt's value and flag.
    fn journal(&mut self, var: JournalVar, tag: &[u8], value: i32, flag: u32);
}

/// No owner (an area's, the module's, or a creature-less object's table).
pub struct NoOwner;

impl Owner for NoOwner {
    fn has_journal(&mut self) -> bool {
        false
    }
    fn journal(&mut self, _: JournalVar, _: &[u8], _: i32, _: u32) {}
}

/// CSWSScriptVarTable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptVarTable {
    /// The array's elements, in order.
    pub vars: Vec<ScriptVar>,
    /// The array's allocated size (CExoArrayList +8).
    pub allocated: u32,
    /// : the owning creature (0: none).
    pub owner: u32,
}

/// TypeMatch: strcmp, a null and an empty
/// text equal.
fn same(a: &[u8], b: &[u8]) -> bool {
    a == b
}

/// A name's text up to its NUL.
fn text(name: &[u8]) -> &[u8] {
    &name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]
}

impl ScriptVarTable {
    /// CSWSScriptVarTable::MatchIndex: the first variable of `kind` whose name matches
    /// in the array's order; none found and `create`: a new one added (CExoArrayList::Add: the
    /// array grows to 16, then doubles), its value `Value::new(kind)`.
    pub fn match_index(&mut self, name: &[u8], kind: u32, create: bool) -> Option<usize> {
        let name = text(name);
        if let Some(i) = self.find(name, kind) {
            return Some(i);
        }
        if !create {
            return None;
        }
        self.add(ScriptVar { name: name.to_vec(), kind, value: Value::new(kind) });
        Some(self.vars.len() - 1)
    }

    /// MatchIndex's search alone.
    pub fn find(&self, name: &[u8], kind: u32) -> Option<usize> {
        let name = text(name);
        self.vars.iter().position(|v| v.kind == kind && same(&v.name, name))
    }

    /// CExoArrayList<CSWSScriptVar>::Add: a full array is reallocated first, to 16
    /// elements or twice its size.
    pub fn add(&mut self, var: ScriptVar) {
        if self.vars.len() as u32 == self.allocated {
            self.allocated = if self.allocated == 0 { FIRST_ALLOCATION } else { self.allocated << 1 };
        }
        self.vars.push(var);
    }

    /// CSWSScriptVarTable::DeleteIndex: the first variable of `kind` with the name
    /// taken out (internal_deleteIndex : the later ones moved down one; the array keeps
    /// its allocation, and the value's CExoString or CScriptLocation is not freed).
    pub fn delete_index(&mut self, name: &[u8], kind: u32) -> bool {
        match self.find(name, kind) {
            Some(i) => {
                self.vars.remove(i);
                true
            }
            None => false,
        }
    }

    fn value(&self, name: &[u8], kind: u32) -> Option<&Value> {
        self.find(name, kind).map(|i| &self.vars[i].value)
    }

    /// CSWSScriptVarTable::GetInt: 0 for none.
    pub fn get_int(&self, name: &[u8]) -> i32 {
        match self.value(name, INT) {
            Some(Value::Int(v)) => *v,
            _ => 0,
        }
    }

    /// CSWSScriptVarTable::GetFloat: the bits, 0.0 for none.
    pub fn get_float(&self, name: &[u8]) -> u32 {
        match self.value(name, FLOAT) {
            Some(Value::Float(v)) => *v,
            _ => 0,
        }
    }

    /// CSWSScriptVarTable::GetString: empty for none.
    pub fn get_string(&self, name: &[u8]) -> Vec<u8> {
        match self.value(name, STRING) {
            Some(Value::String(v)) => v.clone(),
            _ => Vec::new(),
        }
    }

    /// (GetObject): OBJECT_INVALID for none.
    pub fn get_object(&self, name: &[u8]) -> u32 {
        match self.value(name, OBJECT) {
            Some(Value::Object(v)) => *v,
            _ => NO_OBJECT,
        }
    }

    /// (GetLocation): CScriptLocation's zeros for none.
    pub fn get_location(&self, name: &[u8]) -> [u32; 6] {
        match self.value(name, LOCATION) {
            Some(Value::Location(v)) => *v,
            _ => [0; 6],
        }
    }

    fn set(&mut self, name: &[u8], kind: u32, value: Value) {
        if let Some(i) = self.match_index(name, kind, true) {
            self.vars[i].value = value;
        }
    }

    pub fn set_int(&mut self, name: &[u8], value: i32, flag: u32, owner: &mut dyn Owner) {
        let name = text(name);
        self.set(name, INT, Value::Int(value));
        if self.owner == 0 || name.len() <= 10 || !owner.has_journal() || &name[..10] != b"NW_JOURNAL" {
            return;
        }
        // CExoString::operator: 0 at or past the length.
        let (var, from) = match name.get(0xb).copied().unwrap_or(0) {
            b'E' => (JournalVar::Entry, 0x10),
            b'D' => (JournalVar::Date, 0xf),
            b'T' => (JournalVar::Time, 0xf),
            b'P' => (JournalVar::Picture, 0x12),
            _ => return,
        };
        let tag: Vec<u8> = name.get(from..).map(|t| t.iter().copied().take(0x80).collect()).unwrap_or_default();
        owner.journal(var, &tag, value, flag);
    }

    /// (SetFloat): the float's bits.
    pub fn set_float(&mut self, name: &[u8], bits: u32) {
        self.set(name, FLOAT, Value::Float(bits));
    }

    /// (SetString): the value's CExoString assigned.
    pub fn set_string(&mut self, name: &[u8], value: &[u8]) {
        self.set(name, STRING, Value::String(text(value).to_vec()));
    }

    /// (SetObject).
    pub fn set_object(&mut self, name: &[u8], id: u32) {
        self.set(name, OBJECT, Value::Object(id));
    }

    pub fn set_location(&mut self, name: &[u8], words: [u32; 6]) {
        self.set(name, LOCATION, Value::Location(words));
    }

    /// CSWSScriptVarTable::DestroyFloat: DeleteIndex of type 2.
    pub fn destroy_float(&mut self, name: &[u8]) -> bool {
        self.delete_index(name, FLOAT)
    }

    /// CSWSScriptVarTable::DestroyString: DeleteIndex of type 3.
    pub fn destroy_string(&mut self, name: &[u8]) -> bool {
        self.delete_index(name, STRING)
    }

    /// CSWSScriptVarTable::DestroyObject: DeleteIndex of type 4.
    pub fn destroy_object(&mut self, name: &[u8]) -> bool {
        self.delete_index(name, OBJECT)
    }

    /// CSWSScriptVarTable::LoadVarTable of struct `s`: each element of its "VarTable"
    /// list in order, its Name and Type read (a missing element read again from the one before)
    /// then by the type its Value through the setter: 1 ReadFieldINT into SetInt (flag 1), 2
    /// ReadFieldFLOAT (through the x87) into SetFloat, 3 ReadFieldCExoString into SetString, 4
    /// ReadFieldDWORD into SetObject, 5 the "Value" struct's CScriptLocation::LoadLocation
    /// (OrientationX..Z, PositionX..Z) into SetLocation; any other type is skipped. Without the
    /// list nothing is read. The table isn't cleared first. Returns the elements read.
    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, owner: &mut dyn Owner) -> usize {
        let Some(list) = r.list(s, b"VarTable") else { return 0 };
        let mut element: Option<u32> = None;
        let mut location: Option<u32> = None;
        let mut read = 0;
        for i in 0..r.list_count(&list) {
            if let Some(e) = r.list_element(&list, i) {
                element = Some(e);
            }
            let Some(e) = element else { continue };
            read += 1;
            let name = r.text(e, "Name", b"").1;
            match r.dword(e, "Type", 0).1 {
                INT => {
                    let v = r.int(e, "Value", 0).1 as i32;
                    self.set_int(&name, v, 1, owner);
                }
                FLOAT => {
                    let v = r.float(e, "Value", 0).1;
                    self.set_float(&name, v);
                }
                STRING => {
                    let v = r.text(e, "Value", b"").1;
                    self.set_string(&name, &v);
                }
                OBJECT => {
                    let v = r.dword(e, "Value", 0).1;
                    self.set_object(&name, v);
                }
                LOCATION => {
                    if let Some(v) = r.struct_from_struct(e, b"Value") {
                        location = Some(v);
                    }
                    let words = match location {
                        Some(v) => load_location(r, v),
                        None => [0; 6],
                    };
                    self.set_location(&name, words);
                }
                _ => {}
            }
        }
        read
    }

    /// (the save) into `w`: the "VarTable" list, an element (struct 0) per variable
    /// in the array's order: Name, Type (DWORD), then by type the Value: 1 INT (GetInt), 2 FLOAT
    /// 3 CExoString, 4 DWORD, 5 a struct (id 1) with CScriptLocation::SaveLocation's six floats
    /// (OrientationX..Z, PositionX..Z); another type writes no Value.
    pub fn save(&self, w: &mut Out) {
        let elements = self
            .vars
            .iter()
            .map(|v| {
                let mut e = Out::new(0);
                e.string("Name", &v.name);
                e.dword("Type", v.kind);
                match v.kind {
                    INT => e.int("Value", self.get_int(&v.name) as u32),
                    FLOAT => e.float("Value", crate::gff::quiet(self.get_float(&v.name))),
                    STRING => e.string("Value", &self.get_string(&v.name)),
                    OBJECT => e.dword("Value", self.get_object(&v.name)),
                    LOCATION => {
                        let mut l = Out::new(1);
                        save_location(&mut l, self.get_location(&v.name));
                        e.structure("Value", l);
                    }
                    _ => {}
                }
                e
            })
            .collect();
        w.list("VarTable", elements);
    }
}

/// CScriptLocation::LoadLocation: the orientation's three floats, then the
/// position's, each through the x87.
pub fn load_location<R: Reader + ?Sized>(r: &R, s: u32) -> [u32; 6] {
    let f = |label: &str| r.float(s, label, 0).1;
    let (ox, oy, oz) = (f("OrientationX"), f("OrientationY"), f("OrientationZ"));
    let (px, py, pz) = (f("PositionX"), f("PositionY"), f("PositionZ"));
    [px, py, pz, ox, oy, oz]
}

/// CScriptLocation::SaveLocation: OrientationX..Z, then PositionX..Z.
pub fn save_location(w: &mut Out, words: [u32; 6]) {
    for (label, i) in [("OrientationX", 3), ("OrientationY", 4), ("OrientationZ", 5), ("PositionX", 0), ("PositionY", 1), ("PositionZ", 2)] {
        w.float(label, words[i]);
    }
}

/// The variables' bytes of a CSWVarTable (tsl-nwscript's `locals::Image`: five words, 32 bytes).
pub const LOCALS_SIZE: usize = 0x34;

/// CSWVarTable::LoadVarTable of struct `s`: the "SWVarTable" struct's BitArray, its
/// first five elements' DWORD Variable into the five words, then ByteArray's first 32 BYTE
/// Variables into the numbers; an element GetListElement doesn't hand out is skipped (its word or
/// byte left as it was). False without the struct (nothing read).
pub fn load_var_table<R: Reader + ?Sized>(image: &mut [u8; LOCALS_SIZE], r: &R, s: u32) -> bool {
    let Some(table) = r.struct_from_struct(s, b"SWVarTable") else { return false };
    let each = |label: &[u8], room: u32, set: &mut dyn FnMut(usize, u32)| {
        let Some(list): Option<ResList> = r.list(table, label) else { return };
        for i in 0..r.list_count(&list).min(room) {
            if let Some(e) = r.list_element(&list, i) {
                set(i as usize, e);
            }
        }
    };
    each(b"BitArray", 5, &mut |i, e| {
        let v = r.dword(e, "Variable", 0).1;
        image[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    });
    each(b"ByteArray", 0x20, &mut |i, e| {
        image[0x14 + i] = r.byte(e, "Variable", 0).1;
    });
    true
}

/// (CSWVarTable's save): the "SWVarTable" struct (id 0): BitArray, five elements
/// of the words (DWORD Variable), ByteArray, 32 of the numbers (BYTE Variable).
pub fn save_var_table(w: &mut Out, image: &[u8]) {
    w.structure("SWVarTable", crate::save::git::sw_var_table(image));
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Journal(Vec<(JournalVar, Vec<u8>, i32, u32)>);

    impl Owner for Journal {
        fn has_journal(&mut self) -> bool {
            true
        }
        fn journal(&mut self, var: JournalVar, tag: &[u8], value: i32, flag: u32) {
            self.0.push((var, tag.to_vec(), value, flag));
        }
    }

    /// MatchIndex: by type and exact name (case counts), the first in the array's order; Add
    /// grows the allocation to 16, then 32.
    #[test]
    fn match_index_searches_in_order_and_grows_the_array() {
        let mut t = ScriptVarTable::default();
        assert_eq!(t.match_index(b"A", INT, false), None);
        assert_eq!(t.match_index(b"A", INT, true), Some(0));
        assert_eq!(t.allocated, 16);
        assert_eq!(t.match_index(b"A", FLOAT, true), Some(1), "another type is another variable");
        assert_eq!(t.match_index(b"a", INT, false), None, "TypeMatch is strcmp");
        for i in 0..14 {
            t.match_index(format!("N{i}").as_bytes(), OBJECT, true);
        }
        assert_eq!((t.vars.len(), t.allocated), (16, 16));
        t.match_index(b"X", OBJECT, true);
        assert_eq!((t.vars.len(), t.allocated), (17, 32));
        assert_eq!(t.vars[16].value, Value::Object(0), "a new object variable holds 0, not OBJECT_INVALID");
        assert_eq!(t.get_object(b"Missing"), NO_OBJECT);
        assert_eq!(t.get_location(b"Missing"), [0; 6]);
    }

    #[test]
    fn deletes_move_the_later_ones_down() {
        let mut t = ScriptVarTable::default();
        t.set_float(b"F", 1.5f32.to_bits());
        t.set_string(b"S", b"x");
        t.set_object(b"O", 7);
        assert!(t.destroy_string(b"S"));
        assert!(!t.destroy_string(b"S"));
        assert!(!t.destroy_object(b"F"), "by type");
        assert_eq!(t.vars.iter().map(|v| v.name.clone()).collect::<Vec<_>>(), [b"F".to_vec(), b"O".to_vec()]);
        assert_eq!(t.allocated, 16, "the array keeps its allocation");
        assert!(t.destroy_float(b"F"));
        assert_eq!(t.get_object(b"O"), 7);
    }

    #[test]
    fn set_int_tells_the_journal() {
        let mut t = ScriptVarTable { owner: 0x1234, ..ScriptVarTable::default() };
        let mut j = Journal(Vec::new());
        t.set_int(b"NW_JOURNAL_ENTRYquest_a", 20, 0, &mut j);
        t.set_int(b"NW_JOURNAL_DATEquest_a", 3, 0, &mut j);
        t.set_int(b"NW_JOURNAL_TIMEquest_a", 4, 1, &mut j);
        t.set_int(b"NW_JOURNAL_PICTUREquest_a", 5, 0, &mut j);
        t.set_int(b"nw_journal_ENTRYquest_a", 6, 0, &mut j);
        t.set_int(b"NW_JOURNAL_", 7, 0, &mut j);
        t.set_int(b"NW_JOURNAL_X", 8, 0, &mut j);
        assert_eq!(
            j.0,
            [
                (JournalVar::Entry, b"quest_a".to_vec(), 20, 0),
                (JournalVar::Date, b"quest_a".to_vec(), 3, 0),
                (JournalVar::Time, b"quest_a".to_vec(), 4, 1),
                (JournalVar::Picture, b"quest_a".to_vec(), 5, 0)
            ]
        );
        assert_eq!(t.get_int(b"NW_JOURNAL_ENTRYquest_a"), 20, "the variable is set as well");
        let mut none = ScriptVarTable::default();
        let mut j = Journal(Vec::new());
        none.set_int(b"NW_JOURNAL_ENTRYquest_a", 20, 0, &mut j);
        assert!(j.0.is_empty(), "no owner: no journal");
    }

    /// The save writes what LoadVarTable reads back, each type through its own field, a float's
    /// bits through the x87 (a signalling NaN comes back quiet).
    #[test]
    fn a_saved_table_loads_back() {
        let mut t = ScriptVarTable::default();
        t.set_int(b"I", -5, 0, &mut NoOwner);
        t.set_float(b"F", 0x7f80_0001);
        t.set_string(b"S", b"text");
        t.set_object(b"O", 0x10);
        t.set_location(b"L", [1, 2, 3, 4, 5, 6].map(|v: u32| (v as f32).to_bits()));
        let mut w = Out::new(u32::MAX);
        t.save(&mut w);
        let bytes = crate::save::gff::write_gff(b"GIT ", &w);
        let f = crate::gff::File::new(&bytes).unwrap();
        let mut back = ScriptVarTable::default();
        assert_eq!(back.load(&f, 0, &mut NoOwner), 5);
        assert_eq!(back.get_int(b"I"), -5);
        assert_eq!(back.get_float(b"F"), 0x7fc0_0001);
        assert_eq!(back.get_string(b"S"), b"text");
        assert_eq!(back.get_object(b"O"), 0x10);
        assert_eq!(back.get_location(b"L"), [1, 2, 3, 4, 5, 6].map(|v: u32| (v as f32).to_bits()));
    }

    /// The map pins as the player-to-server handlers keep them on the player's table (
    /// GetInt NW_TOTAL_MAP_PINS, SetInt it one more, then SetString NTRY_n, SetFloat X/Y/ZPOS_n
    /// SetObject AREA_n; HandlePlayerToServerMapPinDestroyMapPin: DestroyString, three
    /// DestroyFloat, DestroyObject), saved and loaded back in the array's order.
    #[test]
    fn the_map_pin_handlers_sequences() {
        let mut t = ScriptVarTable { owner: 0x99, ..ScriptVarTable::default() };
        let mut j = Journal(Vec::new());
        for (x, area) in [(1.0f32, 0x10u32), (2.0, 0x11)] {
            let n = t.get_int(b"NW_TOTAL_MAP_PINS") + 1;
            t.set_int(b"NW_TOTAL_MAP_PINS", n, 0, &mut j);
            t.set_string(format!("NW_MAP_PIN_NTRY_{n}").as_bytes(), format!("pin {n}").as_bytes());
            for axis in ["XPOS", "YPOS", "ZPOS"] {
                t.set_float(format!("NW_MAP_PIN_{axis}_{n}").as_bytes(), x.to_bits());
            }
            t.set_object(format!("NW_MAP_PIN_AREA_{n}").as_bytes(), area);
        }
        assert!(j.0.is_empty(), "not a journal variable");
        assert_eq!(t.vars.len(), 11);
        assert_eq!(t.vars[0].name, b"NW_TOTAL_MAP_PINS");
        assert_eq!(t.get_int(b"NW_TOTAL_MAP_PINS"), 2);
        // The first pin destroyed: its five variables out, the second's moved down.
        assert!(t.destroy_string(b"NW_MAP_PIN_NTRY_1"));
        for axis in ["XPOS", "YPOS", "ZPOS"] {
            assert!(t.destroy_float(format!("NW_MAP_PIN_{axis}_1").as_bytes()));
        }
        assert!(t.destroy_object(b"NW_MAP_PIN_AREA_1"));
        let names: Vec<String> = t.vars.iter().map(|v| String::from_utf8_lossy(&v.name).into_owned()).collect();
        assert_eq!(names, ["NW_TOTAL_MAP_PINS", "NW_MAP_PIN_NTRY_2", "NW_MAP_PIN_XPOS_2", "NW_MAP_PIN_YPOS_2", "NW_MAP_PIN_ZPOS_2", "NW_MAP_PIN_AREA_2"]);
        let mut w = Out::new(u32::MAX);
        t.save(&mut w);
        let bytes = crate::save::gff::write_gff(b"UTC ", &w);
        let mut back = ScriptVarTable::default();
        back.load(&crate::gff::File::new(&bytes).unwrap(), 0, &mut NoOwner);
        assert_eq!(back.vars, t.vars);
        assert_eq!(back.allocated, 16);
    }

    #[test]
    fn sw_var_tables_load_their_first_elements() {
        let mut image = [0u8; LOCALS_SIZE];
        image[0] = 0x21;
        image[0x14 + 31] = 9;
        let mut w = Out::new(u32::MAX);
        save_var_table(&mut w, &image);
        let bytes = crate::save::gff::write_gff(b"GIT ", &w);
        let f = crate::gff::File::new(&bytes).unwrap();
        let mut back = [0xffu8; LOCALS_SIZE];
        assert!(load_var_table(&mut back, &f, 0));
        assert_eq!(back, image);
        let mut untouched = [7u8; LOCALS_SIZE];
        let empty = crate::save::gff::write_gff(b"GIT ", &Out::new(u32::MAX));
        assert!(!load_var_table(&mut untouched, &crate::gff::File::new(&empty).unwrap(), 0));
        assert_eq!(untouched, [7u8; LOCALS_SIZE]);
    }
}
