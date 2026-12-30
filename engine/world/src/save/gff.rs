//! What a saver writes, and the GFF file the game makes of it.
//!
//! A saver writes fields into a CResStruct through CResGFF's writers (WriteFieldBYTE...
//! AddList, AddListElement, AddStructToStruct). `Out` is that in order: each field with the
//! exact bytes the writer stores (a value in the field entry, already widened as the writer
//! widens it, or the field data), lists and structs in place. The DLL turns an `Out` into its
//! prediction of what the game's saver writes (areas/write.rs's Ws) and compares it with the
//! game's write, field by field.
//!
//! `Builder` is CResGFF's writer itself, over vectors: every table grows as
//! the game's does, a struct's field-index block and a list's index block move to the end of
//! their table when they can't grow in place (leaving the bytes behind counted as moved), and
//! Pack squeezes those out. legacy-hook's gffwrite checks the same model against the game's
//! writer live; this copy is the engine-agnostic one. `write_gff` replays an `Out` through it
//! depth first, the order every object saver writes in, then Pack(0, 0) and WriteGFFData, as
//! the save path does, so the bytes
//! come out as the game's.
//!
//! `read_raw` is the other way: a struct of a GFF file exactly as stored (field entries' values
//! data bytes, labels), for what the world carries without modelling it.

use crate::gff::{BYTE, CHAR, DWORD, DWORD64, FLOAT, INT, LIST, LOC_STRING, ORIENTATION, RESREF, SHORT, STRING, STRUCT, VECTOR, VOID, WORD};
use crate::loc::Loc;

pub const INT64: u32 = 7;
pub const DOUBLE: u32 = 9;
pub const STRREF: u32 = 18;

/// A field as a saver writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum F {
    /// BYTE ... INT and FLOAT: the 4 bytes in the field entry, as the writer widened them.
    Value(u32, u32),
    /// The types kept in the field data (DWORD64, CResRef, CExoString, CExoLocString, VOID,
    /// Orientation, Vector): those bytes.
    Data(u32, Vec<u8>),
    List(Vec<Out>),
    Struct(Out),
    /// A field of this type whose value the world doesn't know (what the rules work out, or a
    /// state it doesn't model and nothing carried): named for the reports.
    Unknown(u32, &'static str),
    /// Fields a game function writes here that the world doesn't model (any number of them).
    Opaque(&'static str),
}

/// A struct as a saver writes it: its id and its fields in write order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Out {
    pub id: u32,
    pub fields: Vec<(String, F)>,
}

/// WriteFieldCResRef's data: the length up to the first NUL (at most 16), then the
/// name with A-Z lowercased.
pub fn resref_data(name: &[u8; 16]) -> Vec<u8> {
    let len = name.iter().position(|&b| b == 0).unwrap_or(16);
    [&[len as u8][..], &name[..len].to_ascii_lowercase()].concat()
}

/// WriteFieldCExoString's data: the length, then the text (up to its NUL, as strlen sees it).
pub fn string_data(text: &[u8]) -> Vec<u8> {
    let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
    [&(text.len() as u32).to_le_bytes()[..], text].concat()
}

/// WriteFieldCExoLocString's data: the size of the rest, the strref, the count, then
/// per string its language * 2 + gender
/// length and text.
pub fn loc_data(loc: &Loc) -> Vec<u8> {
    // Cached talk-table text (`fetched == true`) is transient and must not be persisted as an
    // inline GFF override; otherwise reloads without identical talk-table state split item stacks.
    let strings: &[(u32, Vec<u8>)] = if loc.fetched { &[] } else { &loc.strings };
    let total = strings.iter().map(|(_, t)| 8 + t.len() as u32).fold(8u32, u32::wrapping_add);
    let mut data = Vec::with_capacity(total as usize + 4);
    for word in [total, loc.strref, strings.len() as u32] {
        data.extend(word.to_le_bytes());
    }
    for (id, text) in strings {
        let (language, gender) = ((*id as i32) / 2, ((*id as i32) % 2) as u8);
        data.extend((gender as u32).wrapping_add((language as u32).wrapping_mul(2)).to_le_bytes());
        data.extend((text.len() as u32).to_le_bytes());
        data.extend_from_slice(text);
    }
    data
}

/// A label as the writers key it: strncpy'd to 16 bytes. (Labels are kept one char per byte,
/// as `Raw` reads them.)
pub fn label16(label: &str) -> [u8; 16] {
    let mut key = [0u8; 16];
    if label.is_ascii() {
        let bytes = label.as_bytes();
        let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len()).min(16);
        key[..n].copy_from_slice(&bytes[..n]);
        return key;
    }
    for (k, b) in key.iter_mut().zip(label.chars().map(|c| c as u32 as u8).take_while(|&b| b != 0)) {
        *k = b;
    }
    key
}

/// Fast equality check matching `label16(a) == label16(b)` without building two 16-byte arrays
/// on the common ASCII <= 16-byte label path.
#[inline]
pub fn eq_label16(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() && a.len() <= 16 && b.len() <= 16 {
        let ab = a.as_bytes();
        let bb = b.as_bytes();
        if !ab.contains(&0) && !bb.contains(&0) {
            return ab == bb;
        }
    }
    label16(a) == label16(b)
}

impl Out {
    pub fn new(id: u32) -> Out {
        Out { id, fields: Vec::new() }
    }

    /// A field, its label cut to the 16 characters the file keeps (strncpy'd).
    pub fn push(&mut self, label: &str, f: F) {
        self.fields.push((label.chars().take(16).collect(), f));
    }

    /// WriteFieldBYTE: the low byte, zero-extended.
    pub fn byte(&mut self, label: &str, v: u32) {
        self.push(label, F::Value(BYTE, v & 0xff));
    }

    /// WriteFieldCHAR: the low byte, sign-extended.
    pub fn char(&mut self, label: &str, v: u32) {
        self.push(label, F::Value(CHAR, v as u8 as i8 as i32 as u32));
    }

    pub fn word(&mut self, label: &str, v: u32) {
        self.push(label, F::Value(WORD, v & 0xffff));
    }

    /// WriteFieldSHORT: the low word, sign-extended.
    pub fn short(&mut self, label: &str, v: u32) {
        self.push(label, F::Value(SHORT, v as u16 as i16 as i32 as u32));
    }

    pub fn dword(&mut self, label: &str, v: u32) {
        self.push(label, F::Value(DWORD, v));
    }

    pub fn int(&mut self, label: &str, v: u32) {
        self.push(label, F::Value(INT, v));
    }

    /// WriteFieldFLOAT of float bits.
    pub fn float(&mut self, label: &str, bits: u32) {
        self.push(label, F::Value(FLOAT, bits));
    }

    pub fn dword64(&mut self, label: &str, v: u64) {
        self.push(label, F::Data(DWORD64, v.to_le_bytes().to_vec()));
    }

    /// WriteFieldCResRef of 16 name bytes.
    pub fn resref(&mut self, label: &str, name: &[u8; 16]) {
        self.push(label, F::Data(RESREF, resref_data(name)));
    }

    /// WriteFieldCExoString of text.
    pub fn string(&mut self, label: &str, text: &[u8]) {
        self.push(label, F::Data(STRING, string_data(text)));
    }

    pub fn loc(&mut self, label: &str, loc: &Loc) {
        self.push(label, F::Data(LOC_STRING, loc_data(loc)));
    }

    /// WriteFieldVOID: the size, then the bytes.
    pub fn void(&mut self, label: &str, bytes: &[u8]) {
        self.push(label, F::Data(VOID, [&(bytes.len() as u32).to_le_bytes()[..], bytes].concat()));
    }

    /// WriteFieldVector of float bits.
    pub fn vector(&mut self, label: &str, v: [u32; 3]) {
        self.push(label, F::Data(VECTOR, v.iter().flat_map(|b| b.to_le_bytes()).collect()));
    }

    /// WriteFieldQuaternion of float bits (as stored: w, x, y, z or as the caller holds it).
    pub fn orientation(&mut self, label: &str, q: [u32; 4]) {
        self.push(label, F::Data(ORIENTATION, q.iter().flat_map(|b| b.to_le_bytes()).collect()));
    }

    pub fn list(&mut self, label: &str, elements: Vec<Out>) {
        self.push(label, F::List(elements));
    }

    /// AddStructToStruct, then the struct's fields.
    pub fn structure(&mut self, label: &str, s: Out) {
        self.push(label, F::Struct(s));
    }

    pub fn unknown(&mut self, label: &str, kind: u32, why: &'static str) {
        self.push(label, F::Unknown(kind, why));
    }

    pub fn opaque(&mut self, what: &'static str) {
        self.fields.push((String::new(), F::Opaque(what)));
    }

    /// The first field with this label (compared as the file's 16-character labels).
    pub fn get(&self, label: &str) -> Option<&F> {
        self.fields.iter().find(|(l, _)| eq_label16(l, label)).map(|(_, f)| f)
    }

    /// A value field's 4 bytes.
    pub fn value(&self, label: &str) -> Option<u32> {
        match self.get(label) {
            Some(F::Value(_, v)) => Some(*v),
            _ => None,
        }
    }

    /// The carried field `label` if `carried` has it, else an unknown of `kind`.
    pub fn carry(&mut self, label: &str, carried: Option<&Out>, kind: u32, why: &'static str) {
        match carried.and_then(|c| c.get(label)) {
            Some(f) => self.push(label, f.clone()),
            None => self.unknown(label, kind, why),
        }
    }

    /// Every field from `carried` with one of these labels, in `carried`'s order (a block a game
    /// function writes, kept as it was read). When `carried` isn't a whole saved struct (`whole`
    /// false: a few values an adapter supplies) and has none of them, or when nothing is
    /// carried, an opaque marker instead.
    pub fn carry_block(&mut self, labels: &[&str], carried: Option<&Out>, whole: bool, what: &'static str) {
        let Some(c) = carried else {
            self.opaque(what);
            return;
        };
        let start_len = self.fields.len();
        for (l, f) in &c.fields {
            if labels.iter().any(|&want| eq_label16(l, want)) {
                self.fields.push((l.clone(), f.clone()));
            }
        }
        if !whole && self.fields.len() == start_len {
            self.opaque(what);
        }
    }

    /// Whether every field is known (no unknown values, no opaque blocks).
    pub fn complete(&self) -> bool {
        self.fields.iter().all(|(_, f)| match f {
            F::Unknown(..) | F::Opaque(_) => false,
            F::List(items) => items.iter().all(Out::complete),
            F::Struct(s) => s.complete(),
            _ => true,
        })
    }

    /// The unknown values and opaque blocks, with where they are.
    pub fn gaps(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.gaps_into("", &mut out);
        out
    }

    fn gaps_into(&self, path: &str, out: &mut Vec<String>) {
        for (l, f) in &self.fields {
            let here = if path.is_empty() { l.clone() } else { format!("{path}/{l}") };
            match f {
                F::Unknown(_, why) => out.push(format!("{here}: {why}")),
                F::Opaque(what) => out.push(format!("{path}: {what}")),
                F::List(items) => {
                    for (i, item) in items.iter().enumerate() {
                        item.gaps_into(&format!("{here}[{i}]"), out);
                    }
                }
                F::Struct(s) => s.gaps_into(&here, out),
                _ => {}
            }
        }
    }

    /// Fields, lists and structs included.
    pub fn count(&self) -> usize {
        self.fields
            .iter()
            .map(|(_, f)| match f {
                F::List(items) => 1 + items.iter().map(Out::count).sum::<usize>(),
                F::Struct(s) => 1 + s.count(),
                F::Opaque(_) => 0,
                _ => 1,
            })
            .sum()
    }
}

// --- CResGFF's writer ---------------------------------------------------------------------------

const STRUCTS: usize = 0;
const FIELDS: usize = 1;
const LABELS: usize = 2;
const FIELD_DATA: usize = 3;
const FIELD_INDICES: usize = 4;
const LIST_INDICES: usize = 5;
/// Per table: the size of an entry (the last three are byte tables).
const ENTRY: [usize; 6] = [12, 12, 16, 1, 1, 1];
const HEADER_SIZE: u32 = 0x38;

/// A GFF being written, as CResGFF's writer keeps it (minus the spare capacity, which never
/// shows in the file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Builder {
    file_type: [u8; 4],
    version: [u8; 4],
    tables: [Vec<u8>; 6],
    moved: [u32; 2],
    /// O(1) index from 16-byte label to its slot in `tables[LABELS]` (strictly 1:1 with `tables[LABELS]`).
    label_map: std::collections::HashMap<[u8; 16], u32>,
}

/// A list being written: the struct holding it and its label (a CResList), which
/// AddListElement looks the field up by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListRef {
    pub s: u32,
    pub label: [u8; 16],
}

impl Builder {
    /// CreateGFFFile on a new CResGFF: the header and the top-level struct (index 0
    /// id 0xffffffff).
    pub fn create(file_type: &[u8; 4]) -> Builder {
        let mut b = Builder {
            file_type: *file_type,
            version: *b"V3.2",
            tables: Default::default(),
            moved: [0; 2],
            label_map: std::collections::HashMap::with_capacity(64),
        };
        b.add_struct(u32::MAX);
        b
    }

    fn word(&self, table: usize, at: usize) -> u32 {
        self.tables[table].get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn set_word(&mut self, table: usize, at: usize, value: u32) {
        if let Some(b) = self.tables[table].get_mut(at..at + 4) {
            b.copy_from_slice(&value.to_le_bytes());
        }
    }

    fn count(&self, table: usize) -> u32 {
        (self.tables[table].len() / ENTRY[table]) as u32
    }

    /// AddDataField, (field indices) and AddDataLayoutList: room for `new` bytes for
    /// the `old`-byte block at `offset` (-1 and 0 for a new block). The block stays if it ends
    /// the table, else goes to the end with its bytes copied, and (in the index tables) the bytes
    /// it left count as moved. Returns its offset.
    fn block(&mut self, table: usize, offset: u32, old: u32, new: u32) -> u32 {
        let size = self.tables[table].len() as u32;
        let at = if size == offset.wrapping_add(old) { offset } else { size };
        self.tables[table].resize(at as usize + new as usize, 0);
        if at != offset {
            let (from, len) = (offset as usize, old as usize);
            if len > 0 && from.checked_add(len).is_some_and(|end| end <= size as usize) {
                self.tables[table].copy_within(from..from + len, at as usize);
            }
            match table {
                FIELD_INDICES => self.moved[0] = self.moved[0].wrapping_add(old),
                LIST_INDICES => self.moved[1] = self.moved[1].wrapping_add(old),
                _ => {}
            }
        }
        at
    }

    /// AddStruct: a struct of no fields; its index.
    pub fn add_struct(&mut self, id: u32) -> u32 {
        let index = self.count(STRUCTS);
        for word in [id, u32::MAX, 0] {
            self.tables[STRUCTS].extend(word.to_le_bytes());
        }
        index
    }

    /// : the label's index: the existing one, else a new one.
    fn add_label(&mut self, label: [u8; 16]) -> u32 {
        if let Some(&i) = self.label_map.get(&label) {
            return i;
        }
        let idx = self.count(LABELS);
        self.tables[LABELS].extend(label);
        self.label_map.insert(label, idx);
        idx
    }

    /// AddField: a field of type `kind` in struct `s` (its value -1 for now); its
    /// entry's offset in the field table. A struct's first field is held in its entry; its
    /// second moves both into a new field-indices block.
    fn add_field(&mut self, s: u32, label: [u8; 16], kind: u32) -> Option<usize> {
        if s >= self.count(STRUCTS) {
            return None;
        }
        let field = self.count(FIELDS);
        self.tables[FIELDS].extend([0u8; 12]);
        let entry = s as usize * 12;
        let (data, count) = (self.word(STRUCTS, entry + 4), self.word(STRUCTS, entry + 8));
        if count == 0 {
            self.set_word(STRUCTS, entry + 4, field);
        } else {
            let block = if count == 1 {
                let block = self.block(FIELD_INDICES, u32::MAX, 0, 8);
                self.set_word(FIELD_INDICES, block as usize, data);
                block
            } else {
                self.block(FIELD_INDICES, data, count.wrapping_mul(4), count.wrapping_mul(4).wrapping_add(4))
            };
            self.set_word(FIELD_INDICES, block.wrapping_add(count.wrapping_mul(4)) as usize, field);
            self.set_word(STRUCTS, entry + 4, block);
        }
        self.set_word(STRUCTS, entry + 8, count.wrapping_add(1));
        let label = self.add_label(label);
        let at = field as usize * 12;
        self.set_word(FIELDS, at, kind);
        self.set_word(FIELDS, at + 4, label);
        self.set_word(FIELDS, at + 8, u32::MAX);
        Some(at)
    }

    /// AddList: a list field with an empty block (its count) at the end of the list
    /// indices.
    pub fn add_list(&mut self, s: u32, label: &str) -> Option<ListRef> {
        let key = label16(label);
        let field = self.add_field(s, key, LIST)?;
        let block = self.block(LIST_INDICES, self.word(FIELDS, field + 8), 0, 4);
        self.set_word(FIELDS, field + 8, block);
        self.set_word(LIST_INDICES, block as usize, 0);
        Some(ListRef { s, label: key })
    }

    /// Finds the first field in struct `s` matching `label` without cloning `LABELS` or allocating.
    fn find_field_offset(&self, s: u32, label: [u8; 16]) -> Option<usize> {
        let &target_idx = self.label_map.get(&label)?;
        let entry = s as usize * 12;
        let (data, count) = (self.word(STRUCTS, entry + 4), self.word(STRUCTS, entry + 8));
        match count {
            0 => None,
            1 => {
                let f = data as usize * 12;
                (self.word(FIELDS, f + 4) == target_idx).then_some(f)
            }
            n => {
                for i in 0..n as usize {
                    let f = self.word(FIELD_INDICES, data as usize + 4 * i) as usize * 12;
                    if self.word(FIELDS, f + 4) == target_idx {
                        return Some(f);
                    }
                }
                None
            }
        }
    }

    /// AddListElement: a new struct `id` at the end of the list (the struct's first
    /// field with the list's label, as GetFieldByLabel finds it); its index. The block grows (or
    /// moves) before the struct is added.
    pub fn add_list_element(&mut self, list: ListRef, id: u32) -> Option<u32> {
        let field = self.find_field_offset(list.s, list.label)?;
        if self.word(FIELDS, field) != LIST {
            return None;
        }
        let data = self.word(FIELDS, field + 8);
        let size = self.tables[LIST_INDICES].len() as u32;
        if data >= size || size - data < 4 {
            return None;
        }
        let count = self.word(LIST_INDICES, data as usize);
        if size - data < count.wrapping_mul(4).wrapping_add(4) {
            return None;
        }
        let block = self.block(LIST_INDICES, data, count.wrapping_mul(4).wrapping_add(4), count.wrapping_mul(4).wrapping_add(8));
        self.set_word(FIELDS, field + 8, block);
        let element = self.add_struct(id);
        self.set_word(LIST_INDICES, block as usize, count.wrapping_add(1));
        self.set_word(LIST_INDICES, block.wrapping_add(count.wrapping_add(1).wrapping_mul(4)) as usize, element);
        Some(element)
    }

    /// AddStructToStruct: a struct field holding a new struct `id`; its index.
    pub fn add_struct_to_struct(&mut self, s: u32, label: &str, id: u32) -> Option<u32> {
        let field = self.add_field(s, label16(label), STRUCT)?;
        let index = self.add_struct(id);
        self.set_word(FIELDS, field + 8, index);
        Some(index)
    }

    /// WriteFieldBYTE ... INT and FLOAT: the value (already widened) in the field itself.
    pub fn write_value(&mut self, s: u32, label: &str, kind: u32, value: u32) -> bool {
        let Some(field) = self.add_field(s, label16(label), kind) else { return false };
        self.set_word(FIELDS, field + 8, value);
        true
    }

    /// The writers of the data types: `data` at the end of the field data.
    pub fn write_data(&mut self, s: u32, label: &str, kind: u32, data: &[u8]) -> bool {
        let Some(field) = self.add_field(s, label16(label), kind) else { return false };
        let at = self.block(FIELD_DATA, u32::MAX, 0, data.len() as u32) as usize;
        self.tables[FIELD_DATA][at..at + data.len()].copy_from_slice(data);
        self.set_word(FIELDS, field + 8, at as u32);
        true
    }

    /// : the file's size.
    fn size(&self) -> u32 {
        HEADER_SIZE + self.tables.iter().map(|t| t.len() as u32).fold(0, u32::wrapping_add)
    }

    /// Pack: if more than `min` bytes moved, and more than `percent` of the file
    /// rebuilds the field indices (struct by struct) and the list indices (list field by list
    /// field) with only the blocks in use.
    pub fn pack(&mut self, percent: u8, min: u32) {
        let moved = self.moved[0].wrapping_add(self.moved[1]);
        if self.moved == [0, 0] || min >= moved || percent as u32 >= moved.wrapping_mul(100) / self.size() {
            return;
        }
        if self.moved[0] != 0 {
            let size = self.count(FIELD_INDICES);
            if size == self.moved[0] {
                self.tables[FIELD_INDICES].clear();
            } else {
                let old = std::mem::take(&mut self.tables[FIELD_INDICES]);
                let mut new = Vec::with_capacity(size.wrapping_sub(self.moved[0]) as usize);
                for entry in (0..self.count(STRUCTS) as usize).map(|s| s * 12) {
                    let count = self.word(STRUCTS, entry + 8);
                    if count <= 1 {
                        continue;
                    }
                    let data = self.word(STRUCTS, entry + 4);
                    if data < size && count.wrapping_mul(4) <= size - data {
                        self.set_word(STRUCTS, entry + 4, new.len() as u32);
                        new.extend_from_slice(&old[data as usize..(data + count.wrapping_mul(4)) as usize]);
                    } else {
                        self.set_word(STRUCTS, entry + 4, u32::MAX);
                        self.set_word(STRUCTS, entry + 8, 0);
                    }
                }
                self.tables[FIELD_INDICES] = new;
            }
            self.moved[0] = 0;
        }
        if self.moved[1] != 0 {
            let size = self.count(LIST_INDICES);
            if size == self.moved[1] {
                self.tables[LIST_INDICES].clear();
            } else {
                let old = std::mem::take(&mut self.tables[LIST_INDICES]);
                let mut new = Vec::with_capacity(size.wrapping_sub(self.moved[1]) as usize);
                for field in (0..self.count(FIELDS) as usize).map(|f| f * 12) {
                    if self.word(FIELDS, field) != LIST {
                        continue;
                    }
                    let data = self.word(FIELDS, field + 8);
                    let len = old.get(data as usize..data as usize + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]).wrapping_mul(4).wrapping_add(4));
                    match len {
                        Some(len) if data < size && size - data > 3 && len <= size - data => {
                            self.set_word(FIELDS, field + 8, new.len() as u32);
                            new.extend_from_slice(&old[data as usize..(data + len) as usize]);
                        }
                        _ => self.set_word(FIELDS, field + 8, u32::MAX),
                    }
                }
                self.tables[LIST_INDICES] = new;
            }
            self.moved[1] = 0;
        }
    }

    /// WriteGFFData: the header with each table's offset and count, then the tables.
    pub fn image(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.size() as usize);
        out.extend(self.file_type);
        out.extend(self.version);
        let mut offset = HEADER_SIZE;
        for (table, bytes) in self.tables.iter().enumerate() {
            out.extend(offset.to_le_bytes());
            out.extend(self.count(table).to_le_bytes());
            offset = offset.wrapping_add(bytes.len() as u32);
        }
        for table in &self.tables {
            out.extend_from_slice(table);
        }
        out
    }

    /// The fields of `out` into struct `s`, in order, depth first: a list's elements each get
    /// their struct (AddListElement) and fields before the next element; a struct field its
    /// struct (AddStructToStruct) and fields. Unknown values are written as zero of their type
    /// (an empty string or name for the data types); opaque blocks write nothing.
    pub fn emit(&mut self, s: u32, out: &Out) {
        for (label, f) in &out.fields {
            self.emit_field(s, label, f);
        }
    }

    /// One field of `emit` into struct `s`.
    pub fn emit_field(&mut self, s: u32, label: &str, f: &F) {
        {
            match f {
                F::Value(kind, v) => {
                    self.write_value(s, label, *kind, *v);
                }
                F::Data(kind, data) => {
                    self.write_data(s, label, *kind, data);
                }
                F::List(items) => {
                    if let Some(list) = self.add_list(s, label) {
                        for item in items {
                            if let Some(e) = self.add_list_element(list, item.id) {
                                self.emit(e, item);
                            }
                        }
                    }
                }
                F::Struct(inner) => {
                    if let Some(e) = self.add_struct_to_struct(s, label, inner.id) {
                        self.emit(e, inner);
                    }
                }
                F::Unknown(kind, _) => match *kind {
                    LIST => {
                        self.add_list(s, label);
                    }
                    STRUCT => {
                        self.add_struct_to_struct(s, label, 0);
                    }
                    kind => match zero_data(kind) {
                        Some(data) => {
                            self.write_data(s, label, kind, &data);
                        }
                        None => {
                            self.write_value(s, label, kind, 0);
                        }
                    },
                },
                F::Opaque(_) => {}
            }
        }
    }
}

/// A data type's zero value: what its writer stores for an empty or zero one.
fn zero_data(kind: u32) -> Option<Vec<u8>> {
    Some(match kind {
        DWORD64 | INT64 | DOUBLE => vec![0; 8],
        RESREF => vec![0],
        STRING | VOID => vec![0; 4],
        LOC_STRING => loc_data(&Loc::default()),
        ORIENTATION => vec![0; 16],
        VECTOR => vec![0; 12],
        STRREF => [4u32.to_le_bytes(), u32::MAX.to_le_bytes()].concat(),
        _ => return None,
    })
}

/// A GFF file of `file_type` from its top-level struct, as the save path writes one: the
/// writes in order, Pack(0, 0), WriteGFFData.
pub fn write_gff(file_type: &[u8; 4], top: &Out) -> Vec<u8> {
    let mut b = Builder::create(file_type);
    b.emit(0, top);
    b.pack(0, 0);
    b.image()
}

/// WriteGFFData of a GFF loaded from `bytes` ( on a resource the game holds as
/// read, as the save path writes an area's.are): the header with the tables' offsets worked
/// out again, then each table as it is in the file (its count times its entry size from its
/// offset). Pack does nothing to a loaded file (nothing moved). None for a file too short to
/// hold what its header says.
pub fn relay(bytes: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let mut header = bytes.get(..HEADER_SIZE as usize)?.to_vec();
    let mut tables = Vec::new();
    let mut offset = HEADER_SIZE;
    for (table, entry) in ENTRY.iter().enumerate() {
        let (at, count) = (word(8 + table * 8)? as usize, word(12 + table * 8)?);
        let len = (count as usize).checked_mul(*entry)?;
        // A table with no entries is a null pointer to the game: nothing is read from it.
        tables.push(if len == 0 { &[][..] } else { bytes.get(at..at.checked_add(len)?)? });
        header[8 + table * 8..12 + table * 8].copy_from_slice(&offset.to_le_bytes());
        offset = offset.wrapping_add(len as u32);
    }
    let mut out = header;
    for t in tables {
        out.extend_from_slice(t);
    }
    Some(out)
}

// --- reading a struct as stored -----------------------------------------------------------------

/// A GFF file's tables, for reading structs back exactly as stored.
pub struct Raw<'a> {
    bytes: &'a [u8],
    tables: [(usize, usize); 6],
}

impl<'a> Raw<'a> {
    /// None when the header doesn't fit or a table runs past the file.
    pub fn new(bytes: &'a [u8]) -> Option<Raw<'a>> {
        let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let mut tables = [(0, 0); 6];
        for (table, t) in tables.iter_mut().enumerate() {
            let (at, count) = (word(8 + table * 8)?, word(12 + table * 8)?);
            let len = count.checked_mul(ENTRY[table])?;
            if len > 0 && at.checked_add(len)? > bytes.len() {
                return None;
            }
            *t = (at, len);
        }
        Some(Raw { bytes, tables })
    }

    /// The file's type ("GIT ", "IFO " ...).
    pub fn file_type(&self) -> [u8; 4] {
        [self.bytes[0], self.bytes[1], self.bytes[2], self.bytes[3]]
    }

    fn word(&self, table: usize, at: usize) -> Option<u32> {
        let (start, len) = self.tables[table];
        if at.checked_add(4)? > len {
            return None;
        }
        let b = &self.bytes[start + at..start + at + 4];
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn data(&self, table: usize, at: usize, len: usize) -> Option<&'a [u8]> {
        let (start, size) = self.tables[table];
        if at.checked_add(len)? > size {
            return None;
        }
        Some(&self.bytes[start + at..start + at + len])
    }

    /// Struct `s` and everything under it, as stored; None if any part of it is malformed.
    pub fn read(&self, s: u32) -> Option<Out> {
        self.read_at(s, 0)
    }

    fn read_at(&self, s: u32, depth: usize) -> Option<Out> {
        if depth > 64 {
            return None;
        }
        let entry = s as usize * 12;
        let (id, data, count) = (self.word(STRUCTS, entry)?, self.word(STRUCTS, entry + 4)?, self.word(STRUCTS, entry + 8)?);
        let indices: Vec<u32> = match count {
            0 => Vec::new(),
            1 => vec![data],
            n => (0..n).map(|i| self.word(FIELD_INDICES, data as usize + 4 * i as usize)).collect::<Option<_>>()?,
        };
        let mut out = Out::new(id);
        for f in indices {
            let at = f as usize * 12;
            let (kind, label, value) = (self.word(FIELDS, at)?, self.word(FIELDS, at + 4)?, self.word(FIELDS, at + 8)?);
            let raw = self.data(LABELS, label as usize * 16, 16)?;
            let label = raw[..raw.iter().position(|&b| b == 0).unwrap_or(16)].iter().map(|&b| b as char).collect::<String>();
            let v = value as usize;
            let field = match kind {
                STRUCT => F::Struct(self.read_at(value, depth + 1)?),
                LIST => {
                    let n = self.word(LIST_INDICES, v)?;
                    let items = (0..n).map(|i| self.word(LIST_INDICES, v + 4 + 4 * i as usize).and_then(|e| self.read_at(e, depth + 1))).collect::<Option<_>>()?;
                    F::List(items)
                }
                DWORD64 | INT64 | DOUBLE | STRREF => F::Data(kind, self.data(FIELD_DATA, v, 8)?.to_vec()),
                ORIENTATION => F::Data(kind, self.data(FIELD_DATA, v, 16)?.to_vec()),
                VECTOR => F::Data(kind, self.data(FIELD_DATA, v, 12)?.to_vec()),
                RESREF => {
                    let len = self.data(FIELD_DATA, v, 1)?[0] as usize;
                    F::Data(kind, self.data(FIELD_DATA, v, 1 + len)?.to_vec())
                }
                STRING | VOID | LOC_STRING => {
                    let len = u32::from_le_bytes(self.data(FIELD_DATA, v, 4)?.try_into().ok()?) as usize;
                    F::Data(kind, self.data(FIELD_DATA, v, 4 + len)?.to_vec())
                }
                _ => F::Value(kind, value),
            };
            out.fields.push((label, field));
        }
        Some(out)
    }
}

/// A GFF file's type and top-level struct, as stored.
pub fn read_raw(bytes: &[u8]) -> Option<([u8; 4], Out)> {
    let raw = Raw::new(bytes)?;
    Some((raw.file_type(), raw.read(0)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_as_the_formats_writer_lays_out() {
        // A struct with a list in the middle: the game's writer, depth first and packed, lays the
        // file out as tsl-formats' depth-first writer does.
        use tsl_formats::gff::{Field, Gff, Struct, Value};
        let element = |n: u8| Struct { id: 7, fields: vec![Field { label: "N".into(), value: Value::Byte(n) }, Field { label: "M".into(), value: Value::Int(-2) }] };
        let root = Struct {
            id: u32::MAX,
            fields: vec![
                Field { label: "Tag".into(), value: Value::String("abc".into()) },
                Field { label: "List".into(), value: Value::List(vec![element(1), element(2)]) },
                Field { label: "After".into(), value: Value::Float(1.5) },
                Field { label: "N".into(), value: Value::Char(-1) },
            ],
        };
        let want = Gff { file_type: "UTC ".into(), root }.write();
        let (kind, top) = read_raw(&want).unwrap();
        assert_eq!(&kind, b"UTC ");
        assert_eq!(top.value("N"), Some(0xffff_ffff));
        assert_eq!(write_gff(&kind, &top), want);
        assert_eq!(relay(&want).unwrap(), want);
    }

    #[test]
    fn a_moved_block_is_packed_away() {
        let mut b = Builder::create(b"GIT ");
        b.write_value(0, "A", BYTE, 1);
        let list = b.add_list(0, "L").unwrap();
        let e = b.add_list_element(list, 3).unwrap();
        b.write_value(e, "X", INT, 5);
        b.write_value(e, "Y", INT, 6);
        // The top struct's block isn't last any more: it moves (8 bytes left behind).
        b.write_value(0, "B", BYTE, 2);
        assert_eq!(b.moved, [8, 0]);
        b.pack(0, 0);
        assert_eq!(b.moved, [0, 0]);
        let (_, top) = read_raw(&b.image()).unwrap();
        assert_eq!(top.fields.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["A", "L", "B"]);
    }

    #[test]
    fn loc_strings_as_the_writer_stores_them() {
        let loc = Loc { strref: 7, strings: vec![(0, b"Hi".to_vec()), (3, b"Ho".to_vec())], fetched: false };
        let d = loc_data(&loc);
        assert_eq!(&d[..12], &[28, 0, 0, 0, 7, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(d.len(), 4 + 28);
        // Cached talk-table text (`fetched: true`) is omitted on save so reloads merge cleanly.
        let cached = Loc { strref: 5974, strings: vec![(0, b"Computer Spike".to_vec())], fetched: true };
        let d2 = loc_data(&cached);
        assert_eq!(&d2[..12], &[8, 0, 0, 0, 5974u32.to_le_bytes()[0], 5974u32.to_le_bytes()[1], 0, 0, 0, 0, 0, 0]);
        assert_eq!(d2.len(), 12);
    }
}

// --- comparing ----------------------------------------------------------------------------------

/// A struct flattened: each field's path ("Label", "List[3]/Label", "Struct/Label") and what it
/// holds, structs' ids as "path#id", in write order.
pub fn flatten(out: &Out) -> Vec<(String, String)> {
    let mut v = Vec::new();
    flatten_into(out, "", &mut v);
    v
}

fn flatten_into(out: &Out, path: &str, v: &mut Vec<(String, String)>) {
    v.push((format!("{path}#id"), out.id.to_string()));
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (label, f) in &out.fields {
        // A label written twice gets its count, so the paths stay apart.
        let n = seen.entry(label.as_str()).or_insert(0);
        *n += 1;
        let name = if *n == 1 { label.clone() } else { format!("{label}~{n}") };
        let here = if path.is_empty() { name } else { format!("{path}/{name}") };
        match f {
            F::Value(kind, value) => v.push((here, format!("{kind}:{value:#x}"))),
            F::Data(kind, data) => v.push((here, format!("{kind}:{}", hex(data)))),
            F::List(items) => {
                v.push((here.clone(), format!("list[{}]", items.len())));
                // Elements with an ObjectId are named by it (their order is its own entry), so
                // an object out of place doesn't make every field after it differ.
                let ids: Vec<Option<u32>> = items.iter().map(|e| e.value("ObjectId")).collect();
                let by_id = ids.iter().all(Option::is_some) && {
                    let mut sorted: Vec<u32> = ids.iter().flatten().copied().collect();
                    sorted.sort_unstable();
                    sorted.windows(2).all(|w| w[0] != w[1])
                };
                if by_id && !items.is_empty() {
                    let order: Vec<String> = ids.iter().flatten().map(|id| format!("{id:#x}")).collect();
                    v.push((format!("{here}(order)"), order.join(" ")));
                }
                for (i, item) in items.iter().enumerate() {
                    let name = match ids[i] {
                        Some(id) if by_id => format!("{here}[id {id:#x}]"),
                        _ => format!("{here}[{i}]"),
                    };
                    flatten_into(item, &name, v);
                }
            }
            F::Struct(s) => flatten_into(s, &here, v),
            F::Unknown(kind, why) => v.push((here, format!("unknown {kind} ({why})"))),
            F::Opaque(what) => v.push((format!("{here}(opaque)"), what.to_string())),
        }
    }
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// The paths whose values differ between two structs (fields only one has included), with
/// each one's value.
pub fn differences(a: &Out, b: &Out) -> Vec<(String, Option<String>, Option<String>)> {
    let (fa, fb) = (flatten(a), flatten(b));
    let ma: std::collections::HashMap<&str, &str> = fa.iter().map(|(p, v)| (p.as_str(), v.as_str())).collect();
    let mb: std::collections::HashMap<&str, &str> = fb.iter().map(|(p, v)| (p.as_str(), v.as_str())).collect();
    let mut out = Vec::new();
    for (p, va) in &fa {
        match mb.get(p.as_str()) {
            Some(vb) if *vb == va => {}
            other => out.push((p.clone(), Some(va.clone()), other.map(|s| s.to_string()))),
        }
    }
    for (p, vb) in &fb {
        if !ma.contains_key(p.as_str()) {
            out.push((p.clone(), None, Some(vb.clone())));
        }
    }
    out
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    #[test]
    fn eq_label16_matches_label16_across_truncation_and_nul() {
        assert!(eq_label16("ObjectId", "ObjectId"));
        assert!(!eq_label16("ObjectId", "ObjectID"));
        assert!(eq_label16("0123456789abcdef_extra", "0123456789abcdef_other"));
        assert!(eq_label16("abc\0def", "abc"));
        assert_eq!(eq_label16("SWVarTable", "SWVarTable"), label16("SWVarTable") == label16("SWVarTable"));
    }

    #[test]
    fn builder_indexed_labels_and_list_elements_roundtrip_cleanly() {
        let mut root = Out::new(u32::MAX);
        root.dword("Count", 3);
        let mut elems = Vec::new();
        for i in 0..32u32 {
            let mut e = Out::new(i);
            e.dword("ObjectId", 0x100 + i);
            e.string("Tag", format!("plc_{i}").as_bytes());
            e.int("Count", i);
            elems.push(e);
        }
        root.list("Placeable List", elems);
        let bytes = write_gff(b"GIT ", &root);
        let (ft, parsed) = read_raw(&bytes).expect("valid GFF roundtrip");
        assert_eq!(&ft, b"GIT ");
        assert_eq!(differences(&root, &parsed), Vec::new());
    }

    #[test]
    fn carry_block_preserves_order_and_opaque_fallback() {
        let mut src = Out::new(0);
        src.dword("Beta", 2);
        src.dword("SkipMe", 99);
        src.dword("Alpha", 1);

        let mut dst = Out::new(0);
        dst.carry_block(&["Alpha", "Beta"], Some(&src), false, "block");
        assert_eq!(dst.fields.len(), 2);
        assert_eq!(dst.fields[0].0, "Beta");
        assert_eq!(dst.fields[1].0, "Alpha");

        let mut empty_dst = Out::new(0);
        empty_dst.carry_block(&["Missing"], Some(&src), false, "missing_block");
        assert!(matches!(empty_dst.fields.as_slice(), [(_, F::Opaque("missing_block"))]));

        let mut whole_dst = Out::new(0);
        whole_dst.carry_block(&["Missing"], Some(&src), true, "missing_block");
        assert!(whole_dst.fields.is_empty());
    }
}
