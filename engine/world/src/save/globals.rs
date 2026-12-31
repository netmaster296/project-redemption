//! CSWGlobalVariableTable's loaders and saver: GLOBALVARS.res ("GVT ") and globalcat.2da, as
//! the game reads and writes them.
//!
//! The table itself, its layout and its own functions (the constructor, Hash, FindIdentifierIndex
//! the identifier's add with its collision statistics and its strcpy, the getters and setters)
//! are tsl-nwscript's `commands::globals`, the one implementation the builtins, tsl-sim and the
//! DLL all run; `GlobalTable` is its owned table (`Image`). The functions here are the table's
//! file side, each over `TableMut` so the runtime `tables` hooks run them over the game's own
//! table too:
//!
//! - `read_catalogue`: ReadCatalogue over globalcat.2da's rows (Name, Type; a name of
//! 22 characters or more, a duplicate or an unknown type skipped; a type past its room left out).
//! - `read_table_with_catalogue`: ReadTableWithCatalogue: the values cleared
//! then each type's Cat list read by name into the values its Val field holds
//! (a name the table lacks added; one its type has no room for written through slot -1).
//! - `read_table`:, the reader for a file without the Cat lists (the values in slot
//! order).
//! - `load`: (GLOBALVARS through CResGFF: the Cat lists' reader if CatBoolean is
//! there, else ).
//! - `write_table`: WriteTable(name, 1): the slots walked in order, the four Cat lists
//! (each name its struct, in slot order), ValBoolean (bits, most significant first, count / 8 + 1
//! bytes), ValNumber (a byte each, the count's), ValLocation (all 100 CScriptLocations) and
//! ValString.
//!
//! What the game does past the model, a loader reports (`Report`): a value through slot -1 (its
//! index is the two bytes before the table), list entries past a loader's local buffers (the game
//! reads its own stack), a string past the five CExoStrings, a stale list or element. The DLL's
//! replacements leave such a call to the game.

use crate::gff::{Reader, Reads, ResList};

use super::gff::Builder;

pub use tsl_nwscript::commands::globals::{
    BOOLEAN_BYTES, BOOLEANS, COUNTS, CRC_TABLE_AT, ENTRIES, ENTRY_SIZE, ENTRY_WORD,
    EXTENDED_INDEX_BASE, EXTENDED_SLOT_BASE, ExtendedEntry, Found, Image as GlobalTable,
    KIND_BOOLEAN, KIND_LOCATION, KIND_NUMBER, KIND_STRING, LIMITS, LOCATION_SIZE, LOCATION_SLOTS,
    LOCATIONS, NUMBER_BYTES, NUMBERS, PROBES, SIZE, STRING_SIZE, STRING_SLOTS, STRINGS, Table,
    TableMut, is_extended_name,
};
use tsl_nwscript::commands::globals as table;

/// Optional GFF fields inside `GLOBALVARS.res` storing Project Redemption's unlimited extended
/// `PR_*` boolean and number variables without touching KOTOR II's 1,000-slot vanilla buffers.
pub const EXT_CAT_BOOLEAN: &str = "PrCatBoolean";
pub const EXT_VAL_BOOLEAN: &str = "PrValBoolean";
pub const EXT_CAT_NUMBER: &str = "PrCatNumber";
pub const EXT_VAL_NUMBER: &str = "PrValNumber";

pub const SLOTS: usize = ENTRIES;
pub const MAX_BOOLEANS: usize = 900;
pub const MAX_NUMBERS: usize = 1000;
pub const MAX_LOCATIONS: usize = 100;
pub const MAX_STRINGS: usize = 5;
/// The catalogue's longest name (ReadCatalogue refuses 22 characters and more).
pub const MAX_NAME: usize = 21;

/// The four types, as the word's top two bits number them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Boolean = 0,
    Number = 1,
    Location = 2,
    String = 3,
}

impl Kind {
    pub fn of(bits: u16) -> Kind {
        match bits & 3 {
            0 => Kind::Boolean,
            1 => Kind::Number,
            2 => Kind::Location,
            _ => Kind::String,
        }
    }

    /// The catalogue's name of the type (globalcat.2da's Type column).
    pub fn name(self) -> &'static str {
        ["BOOLEAN", "NUMBER", "LOCATION", "STRING"][self as usize]
    }
}

/// A variable's value (`put`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Boolean(bool),
    Number(u8),
    Location([u8; 24]),
    Text(Vec<u8>),
}

/// What a loader or the saver did that the model can't follow the game into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Values written through slot -1 (a name its type had no room for; the game logs
    /// "ReadTableWithCat: <TYPE> '%s' won't fit!"): the index is the word before the table.
    pub through_slot_minus_one: u32,
    /// List entries past a loader's or the saver's local buffers (booleans past 904, numbers past
    /// 1000, locations past 100, strings past 5): the game reads or writes its own stack there.
    pub past_buffers: u32,
    /// String values whose index is past the five CExoStrings (operator= on what's there).
    pub past_strings: u32,
    /// A list GetList didn't find, whose CResList the game reads anyway (the previous list's,
    /// or stack garbage for the first: then counted here and skipped).
    pub stale_lists: u32,
    /// An element GetListElement didn't hand out before any was (stack garbage: skipped).
    pub stale_elements: u32,
}

impl Report {
    /// Whether the call stayed inside the model (with the table's own `outside` count).
    pub fn clean(&self) -> bool {
        *self == Report::default()
    }

    /// The first thing the model couldn't follow, for a log line.
    pub fn why(&self) -> Option<&'static str> {
        if self.through_slot_minus_one > 0 {
            Some("a name its type has no room for (written through slot -1)")
        } else if self.past_buffers > 0 {
            Some("a list longer than the function's local buffer")
        } else if self.past_strings > 0 {
            Some("a string past the five CExoStrings")
        } else if self.stale_lists > 0 {
            Some("a Cat list missing before any was read")
        } else if self.stale_elements > 0 {
            Some("a list element not handed out")
        } else {
            None
        }
    }
}

/// What ReadCatalogue skipped (each message it formats and drops).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatalogueReport {
    /// "Script var '%s' longer than %d letters!"
    pub too_long: u32,
    /// "Script var '%s' duplicated in catalogue!"
    pub duplicated: u32,
    /// "Script var '%s' has bad type in catalogue!"
    pub bad_type: u32,
    /// "Script var '%s' '%s' won't fit in table!"
    pub wont_fit: u32,
}

/// A table as the server's constructor leaves it: no names, the CRC table built.
pub fn new_table() -> GlobalTable {
    GlobalTable::default()
}

/// `CExoString::CompareNoCase(type, literal)`: equal ignoring ASCII case, up to the NUL.
fn type_is(kind: &[u8], literal: &[u8]) -> bool {
    let text = &kind[..kind.iter().position(|&c| c == 0).unwrap_or(kind.len())];
    text.eq_ignore_ascii_case(literal)
}

/// CSWGlobalVariableTable::ReadCatalogue over globalcat.2da's rows: each row's Name and
/// Type where both are found (GetCExoStringEntry: there and not empty), in row order. A name of
/// 22 characters or more, one the table already finds, or a type that isn't BOOLEAN, NUMBER
/// LOCATION or STRING (any case) is skipped; otherwise the name is added with the next value of
/// its type, if the type has room. The table isn't cleared first.
pub fn read_catalogue<'a, T: TableMut + ?Sized>(t: &mut T, rows: impl IntoIterator<Item = (&'a [u8], &'a [u8])>) -> CatalogueReport {
    let mut report = CatalogueReport::default();
    for (name, kind) in rows {
        let length = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        if length >= 0x16 {
            report.too_long += 1;
            continue;
        }
        if table::find(t, name).is_some() {
            report.duplicated += 1;
            continue;
        }
        let kind = if type_is(kind, b"BOOLEAN") {
            KIND_BOOLEAN
        } else if type_is(kind, b"NUMBER") {
            KIND_NUMBER
        } else if type_is(kind, b"LOCATION") {
            KIND_LOCATION
        } else if type_is(kind, b"STRING") {
            KIND_STRING
        } else {
            report.bad_type += 1;
            continue;
        };
        if table::add(t, name, kind).is_none() {
            report.wont_fit += 1;
        }
    }
    report
}

/// globalcat.2da's rows ReadCatalogue takes: (Name, Type) of the rows where both are found.
pub fn globalcat_rows(file: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let table = crate::c2da::C2da::load(file).ok()?;
    Some(
        (0..table.rows())
            .filter_map(|row| {
                let (name, found) = table.string_entry(row, b"Name");
                let (kind, kind_found) = table.string_entry(row, b"Type");
                (found && kind_found).then_some((name, kind))
            })
            .collect(),
    )
}

/// A new table with globalcat.2da read into it (the constructor, then ReadCatalogue).
pub fn from_globalcat(file: &[u8]) -> Option<GlobalTable> {
    let rows = globalcat_rows(file)?;
    let mut t = new_table();
    read_catalogue(&mut t, rows.iter().map(|(n, k)| (&n[..], &k[..])));
    Some(t)
}

/// The loaders' list walk: the CResList GetList last filled (a missing list leaves it as it
/// was), each element as GetListElement leaves it (a failed one keeps the previous), and each
/// element's Name with its found flag.
struct Walk {
    list: Option<ResList>,
    element: Option<u32>,
}

impl Walk {
    fn get_list<R: Reader + ?Sized>(&mut self, r: &R, s: u32, label: &[u8]) {
        if let Some(list) = r.list(s, label) {
            self.list = Some(list);
        }
    }

    /// (index, found, name) of each element of the current list; None for the list when no
    /// GetList has filled it yet (counted, then nothing walked).
    fn names<R: Reader + ?Sized>(&mut self, r: &R, report: &mut Report) -> Vec<(usize, bool, Vec<u8>)> {
        let Some(list) = self.list else {
            report.stale_lists += 1;
            return Vec::new();
        };
        let mut out = Vec::new();
        for i in 0..r.list_count(&list) {
            if let Some(e) = r.list_element(&list, i) {
                self.element = Some(e);
            }
            let Some(e) = self.element else {
                report.stale_elements += 1;
                continue;
            };
            let (found, name) = r.text(e, "Name", b"");
            out.push((i as usize, found, name));
        }
        out
    }
}

/// A saved name's slot: FindIdentifierIndex, else the add of its type; None is slot -1.
fn slot_for<T: TableMut + ?Sized>(t: &mut T, name: &[u8], kind: u16, report: &mut Report) -> Option<usize> {
    let slot = table::find(t, name).or_else(|| table::add(t, name, kind));
    if slot.is_none() {
        report.through_slot_minus_one += 1;
    }
    slot
}

/// The value index the slot's word gives (slot -1: the word before the table).
fn index_of<T: Table + ?Sized>(t: &T, slot: Option<usize>) -> usize {
    (table::slot_word(t, slot) & 0x3fff) as usize
}

/// Reads optional Project Redemption extended `PR_*` GFF fields (`PrCatBoolean`/`PrValBoolean`
/// and `PrCatNumber`/`PrValNumber`) into `t`'s extended store. Safe no-op on pure vanilla saves.
fn read_extended_tables<T: TableMut + ?Sized, R: Reader + ?Sized>(t: &mut T, r: &R, s: u32) {
    if !t.supports_extended() {
        return;
    }
    if let Some(list) = r.list(s, EXT_CAT_BOOLEAN.as_bytes()) {
        let count = r.list_count(&list);
        if count > 0 {
            let (found, bits) = r.void(s, EXT_VAL_BOOLEAN.as_bytes(), count.div_ceil(8));
            if found != 0 {
                for i in 0..count {
                    let Some(e) = r.list_element(&list, i) else { continue };
                    let (ok, name) = r.text(e, "Name", b"");
                    if !ok || name.is_empty() {
                        continue;
                    }
                    let idx = i as usize;
                    let on = (bits[idx / 8] >> (7 - idx % 8)) & 1 != 0;
                    if let Some(ext_idx) = t.ext_add(&name, KIND_BOOLEAN) {
                        t.ext_set_value(ext_idx, u8::from(on));
                    }
                }
            }
        }
    }
    if let Some(list) = r.list(s, EXT_CAT_NUMBER.as_bytes()) {
        let count = r.list_count(&list);
        if count > 0 {
            let (found, numbers) = r.void(s, EXT_VAL_NUMBER.as_bytes(), count);
            if found != 0 {
                for i in 0..count {
                    let Some(e) = r.list_element(&list, i) else { continue };
                    let (ok, name) = r.text(e, "Name", b"");
                    if !ok || name.is_empty() {
                        continue;
                    }
                    let value = numbers.get(i as usize).copied().unwrap_or(0);
                    if let Some(ext_idx) = t.ext_add(&name, KIND_NUMBER) {
                        t.ext_set_value(ext_idx, value);
                    }
                }
            }
        }
    }
}

/// CSWGlobalVariableTable::ReadTableWithCatalogue on a saved GLOBALVARS's struct `s`.
///
/// The values are cleared. Then, for the booleans, numbers and locations in turn:
/// the Val field read into a zeroed local buffer (0x71, 1000 and 0x960 bytes) and, if it was
/// found, the Cat list walked: each element whose Name is found and not empty is looked up (or
/// added: a type with no room gives slot -1), and the value at the element's position in the
/// buffer stored at the index the slot's word gives. Legacy `PR_*` entries saved inside vanilla
/// `CatBoolean`/`CatNumber` are automatically migrated into the unlimited extended store without
/// consuming vanilla slots, followed by reading any `PrCat*`/`PrVal*` extended fields.
/// Then, if ValString is there, its first five Strings into five local CExoStrings, and
/// CatString's names likewise, each string slot assigned the local string at the name's position.
/// The CResList GetList fills is one for the four Cat lists: a list the file lacks reads the
/// previous one's elements.
pub fn read_table_with_catalogue<T: TableMut + ?Sized, R: Reader + ?Sized>(t: &mut T, r: &R, s: u32) -> Report {
    let mut report = Report::default();
    let mut walk = Walk { list: None, element: None };
    table::clear_values(t);
    let (found, bits) = r.void(s, b"ValBoolean", BOOLEAN_BYTES as u32);
    if found != 0 {
        walk.get_list(r, s, b"CatBoolean");
        for (i, found, name) in walk.names(r, &mut report) {
            if !found || name.is_empty() {
                continue;
            }
            if t.supports_extended() && table::is_extended_name(&name) {
                if i >= BOOLEAN_BYTES * 8 {
                    report.past_buffers += 1;
                    continue;
                }
                let on = (bits[i / 8] >> (7 - i % 8)) & 1 != 0;
                if let Some(ext_idx) = t.ext_add(&name, KIND_BOOLEAN) {
                    t.ext_set_value(ext_idx, u8::from(on));
                }
                continue;
            }
            let slot = slot_for(t, &name, KIND_BOOLEAN, &mut report);
            if i >= BOOLEAN_BYTES * 8 {
                report.past_buffers += 1;
                continue;
            }
            let on = (bits[i / 8] >> (7 - i % 8)) & 1 != 0;
            let index = index_of(t, slot);
            table::set_bit(t, BOOLEANS, index, on);
        }
    }
    let (found, numbers) = r.void(s, b"ValNumber", NUMBER_BYTES as u32);
    if found != 0 {
        walk.get_list(r, s, b"CatNumber");
        for (i, found, name) in walk.names(r, &mut report) {
            if !found || name.is_empty() {
                continue;
            }
            if t.supports_extended() && table::is_extended_name(&name) {
                let Some(&value) = numbers.get(i) else {
                    report.past_buffers += 1;
                    continue;
                };
                if let Some(ext_idx) = t.ext_add(&name, KIND_NUMBER) {
                    t.ext_set_value(ext_idx, value);
                }
                continue;
            }
            let slot = slot_for(t, &name, KIND_NUMBER, &mut report);
            let Some(&value) = numbers.get(i) else {
                report.past_buffers += 1;
                continue;
            };
            let index = index_of(t, slot);
            t.set_byte(NUMBERS + index, value);
        }
    }
    let (found, locations) = r.void(s, b"ValLocation", (LOCATION_SLOTS * LOCATION_SIZE) as u32);
    if found != 0 {
        walk.get_list(r, s, b"CatLocation");
        for (i, found, name) in walk.names(r, &mut report) {
            if !found || name.is_empty() {
                continue;
            }
            let slot = slot_for(t, &name, KIND_LOCATION, &mut report);
            let Some(words) = locations.get(i * LOCATION_SIZE..i * LOCATION_SIZE + LOCATION_SIZE) else {
                report.past_buffers += 1;
                continue;
            };
            let index = index_of(t, slot);
            for k in 0..6 {
                let w = u32::from_le_bytes([words[4 * k], words[4 * k + 1], words[4 * k + 2], words[4 * k + 3]]);
                t.set_dword(LOCATIONS + index * LOCATION_SIZE + 4 * k, w);
            }
        }
    }
    if let Some(values) = r.list(s, b"ValString") {
        let mut local: Vec<Vec<u8>> = vec![Vec::new(); STRING_SLOTS];
        let mut element: Option<u32> = None;
        for i in 0..r.list_count(&values).min(STRING_SLOTS as u32) {
            if let Some(e) = r.list_element(&values, i) {
                element = Some(e);
            }
            let Some(e) = element else {
                report.stale_elements += 1;
                continue;
            };
            local[i as usize] = r.text(e, "String", b"").1;
        }
        walk.get_list(r, s, b"CatString");
        for (i, found, name) in walk.names(r, &mut report) {
            if !found || name.is_empty() {
                continue;
            }
            let slot = slot_for(t, &name, KIND_STRING, &mut report);
            let Some(text) = local.get(i) else {
                report.past_buffers += 1;
                continue;
            };
            let index = index_of(t, slot);
            if index >= STRING_SLOTS {
                report.past_strings += 1;
                continue;
            }
            let text = text.clone();
            t.assign_string(index, &text);
        }
    }
    read_extended_tables(t, r, s);
    report
}

/// : the reader for a GLOBALVARS without the Cat lists. The three Val fields into
/// zeroed local buffers, ValString's first five Strings into local CExoStrings, then the slots
/// in order, each type's next value stored at the slot's index. The values aren't cleared
/// first. A string slot is assigned the local string counted on from the number ValString had
/// (the game's index starts there), so the strings the file holds are never the ones taken.
pub fn read_table<T: TableMut + ?Sized, R: Reader + ?Sized>(t: &mut T, r: &R, s: u32) -> Report {
    let mut report = Report::default();
    let bits = r.void(s, b"ValBoolean", BOOLEAN_BYTES as u32).1;
    let numbers = r.void(s, b"ValNumber", NUMBER_BYTES as u32).1;
    let locations = r.void(s, b"ValLocation", (LOCATION_SLOTS * LOCATION_SIZE) as u32).1;
    let mut local: Vec<Vec<u8>> = vec![Vec::new(); STRING_SLOTS];
    let mut strings = 0usize;
    if let Some(values) = r.list(s, b"ValString") {
        let n = r.list_count(&values).min(STRING_SLOTS as u32);
        strings = n as usize;
        let mut element: Option<u32> = None;
        for i in 0..n {
            if let Some(e) = r.list_element(&values, i) {
                element = Some(e);
            }
            let Some(e) = element else {
                report.stale_elements += 1;
                continue;
            };
            local[i as usize] = r.text(e, "String", b"").1;
        }
    }
    let (mut nb, mut nn, mut nl) = (0usize, 0usize, 0usize);
    for slot in 0..ENTRIES {
        if t.byte(slot * ENTRY_SIZE) == 0 {
            continue;
        }
        let (kind, index) = table::kind_and_index(t, slot);
        match kind {
            KIND_BOOLEAN => {
                if nb >= BOOLEAN_BYTES * 8 {
                    report.past_buffers += 1;
                } else {
                    let on = (bits[nb / 8] >> (7 - nb % 8)) & 1 != 0;
                    table::set_bit(t, BOOLEANS, index, on);
                }
                nb += 1;
            }
            KIND_NUMBER => {
                match numbers.get(nn) {
                    Some(&v) => t.set_byte(NUMBERS + index, v),
                    None => report.past_buffers += 1,
                }
                nn += 1;
            }
            KIND_LOCATION => {
                match locations.get(nl * LOCATION_SIZE..nl * LOCATION_SIZE + LOCATION_SIZE) {
                    Some(words) => {
                        for k in 0..6 {
                            let w = u32::from_le_bytes([words[4 * k], words[4 * k + 1], words[4 * k + 2], words[4 * k + 3]]);
                            t.set_dword(LOCATIONS + index * LOCATION_SIZE + 4 * k, w);
                        }
                    }
                    None => report.past_buffers += 1,
                }
                nl += 1;
            }
            _ => {
                match local.get(strings) {
                    Some(text) if index < STRING_SLOTS => {
                        let text = text.clone();
                        t.assign_string(index, &text);
                    }
                    Some(_) => report.past_strings += 1,
                    None => report.past_buffers += 1,
                }
                strings += 1;
            }
        }
    }
    report
}

/// ("GLOBALVARS" through a CResGFF of type "GVT "), as calls it: the
/// top-level struct's CatBoolean decides the reader. None when the file isn't a GFF (the game
/// calls, an empty function, and reads nothing).
pub fn load<T: TableMut + ?Sized>(t: &mut T, file: &[u8]) -> Option<Report> {
    let f = crate::gff::File::new(file)?;
    let top = f.top_level()?;
    Some(if f.list(top, b"CatBoolean").is_some() {
        read_table_with_catalogue(t, &f, top)
    } else {
        let report = read_table(t, &f, top);
        read_extended_tables(t, &f, top);
        report
    })
}

/// What WriteTable writes, in its order: the walk of the slots (each taken slot's name into its
/// type's Cat list), then the local buffers the Val fields take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// (type, name) of each taken slot in order: the Cat lists' elements.
    pub names: Vec<(u16, Vec<u8>)>,
    /// ValBoolean: the bits gathered, count / 8 + 1 bytes of the boolean count.
    pub booleans: Vec<u8>,
    /// ValNumber: the numbers gathered, the number count's bytes.
    pub numbers: Vec<u8>,
    /// ValLocation: the hundred CScriptLocations gathered (zeros past the last).
    pub locations: Vec<u8>,
    /// ValString: the string slots' texts in slot order.
    pub strings: Vec<Vec<u8>>,
}

/// CSWGlobalVariableTable::WriteTable's walk: every slot whose first byte isn't 0
/// in order, by its word's type: a boolean's bit SetBit into the next local bit, a number's
/// byte, a location's six words, a string's text (operator= into the next of five local
/// CExoStrings); its name (CExoString of the slot: up to its NUL) into its type's Cat list.
/// The Val fields' lengths are the counts' (ValBoolean count / 8 + 1, ValNumber the count)
/// ValLocation all 0x960 bytes.
pub fn written<T: Table + ?Sized>(t: &T) -> (Written, Report) {
    let mut report = Report::default();
    let mut bits = [0u8; BOOLEAN_BYTES];
    let mut numbers = [0u8; NUMBER_BYTES];
    let mut locations = vec![0u8; LOCATION_SLOTS * LOCATION_SIZE];
    let mut strings = Vec::new();
    let mut names = Vec::new();
    let (mut nb, mut nn, mut nl) = (0usize, 0usize, 0usize);
    for slot in 0..ENTRIES {
        if t.byte(slot * ENTRY_SIZE) == 0 {
            continue;
        }
        let (kind, index) = table::kind_and_index(t, slot);
        match kind {
            KIND_BOOLEAN => {
                if nb < BOOLEAN_BYTES * 8 {
                    let on = table::get_bit(t, BOOLEANS, index);
                    let mask = 1u8 << (7 - nb % 8);
                    bits[nb / 8] = if on { bits[nb / 8] | mask } else { bits[nb / 8] & !mask };
                } else {
                    report.past_buffers += 1;
                }
                nb += 1;
            }
            KIND_NUMBER => {
                match numbers.get_mut(nn) {
                    Some(v) => *v = t.byte(NUMBERS + index),
                    None => report.past_buffers += 1,
                }
                nn += 1;
            }
            KIND_LOCATION => {
                match locations.get_mut(nl * LOCATION_SIZE..nl * LOCATION_SIZE + LOCATION_SIZE) {
                    Some(out) => {
                        for (k, b) in out.iter_mut().enumerate() {
                            *b = t.byte(LOCATIONS + index * LOCATION_SIZE + k);
                        }
                    }
                    None => report.past_buffers += 1,
                }
                nl += 1;
            }
            _ => {
                if strings.len() >= STRING_SLOTS {
                    report.past_buffers += 1;
                }
                if index >= STRING_SLOTS {
                    report.past_strings += 1;
                    strings.push(Vec::new());
                } else {
                    strings.push(t.string(index));
                }
            }
        }
        names.push((kind, table::slot_name(t, slot)));
    }
    let boolean_count = table::count(t, KIND_BOOLEAN);
    let number_count = table::count(t, KIND_NUMBER);
    let boolean_bytes = (boolean_count / 8 + 1).max(0) as usize;
    if boolean_bytes > BOOLEAN_BYTES || !(0..=NUMBER_BYTES as i32).contains(&number_count) {
        report.past_buffers += 1;
    }
    let written = Written {
        names,
        booleans: bits[..boolean_bytes.min(BOOLEAN_BYTES)].to_vec(),
        numbers: numbers[..(number_count.max(0) as usize).min(NUMBER_BYTES)].to_vec(),
        locations,
        strings,
    };
    (written, report)
}

/// WriteTable(path, 1): GLOBALVARS.res's bytes, through tsl-world's GFF builder in the
/// game's order (the four Cat lists, the slots' elements, ValBoolean, ValNumber, ValLocation
/// ValString), followed by optional `PrCat*`/`PrVal*` fields when extended `PR_*` entries exist.
pub fn write_table<T: Table + ?Sized>(t: &T) -> Vec<u8> {
    let (w, _) = written(t);
    let mut b = Builder::create(b"GVT ");
    let lists = ["CatBoolean", "CatNumber", "CatLocation", "CatString"].map(|l| b.add_list(0, l));
    for (kind, name) in &w.names {
        if let Some(list) = lists[*kind as usize & 3]
            && let Some(e) = b.add_list_element(list, 0)
        {
            b.write_data(e, "Name", crate::gff::STRING, &super::gff::string_data(name));
        }
    }
    let void = |data: &[u8]| [&(data.len() as u32).to_le_bytes()[..], data].concat();
    b.write_data(0, "ValBoolean", crate::gff::VOID, &void(&w.booleans));
    b.write_data(0, "ValNumber", crate::gff::VOID, &void(&w.numbers));
    b.write_data(0, "ValLocation", crate::gff::VOID, &void(&w.locations));
    if let Some(list) = b.add_list(0, "ValString") {
        for s in &w.strings {
            if let Some(e) = b.add_list_element(list, 0) {
                b.write_data(e, "String", crate::gff::STRING, &super::gff::string_data(s));
            }
        }
    }
    let ext_total = t.ext_len();
    if ext_total > 0 {
        let mut ext_bool_names: Vec<Vec<u8>> = Vec::new();
        let mut ext_bool_vals: Vec<bool> = Vec::new();
        let mut ext_num_names: Vec<Vec<u8>> = Vec::new();
        let mut ext_num_vals: Vec<u8> = Vec::new();
        for idx in 0..ext_total {
            let Some((name, kind, val)) = t.ext_entry(idx) else { continue };
            match kind {
                KIND_BOOLEAN => {
                    ext_bool_names.push(name.to_vec());
                    ext_bool_vals.push(val != 0);
                }
                KIND_NUMBER => {
                    ext_num_names.push(name.to_vec());
                    ext_num_vals.push(val);
                }
                _ => {}
            }
        }
        if !ext_bool_names.is_empty() {
            if let Some(list) = b.add_list(0, EXT_CAT_BOOLEAN) {
                for name in &ext_bool_names {
                    if let Some(e) = b.add_list_element(list, 0) {
                        b.write_data(e, "Name", crate::gff::STRING, &super::gff::string_data(name));
                    }
                }
            }
            let mut packed = vec![0u8; ext_bool_vals.len().div_ceil(8)];
            for (i, &on) in ext_bool_vals.iter().enumerate() {
                if on {
                    packed[i / 8] |= 1u8 << (7 - i % 8);
                }
            }
            b.write_data(0, EXT_VAL_BOOLEAN, crate::gff::VOID, &void(&packed));
        }
        if !ext_num_names.is_empty() {
            if let Some(list) = b.add_list(0, EXT_CAT_NUMBER) {
                for name in &ext_num_names {
                    if let Some(e) = b.add_list_element(list, 0) {
                        b.write_data(e, "Name", crate::gff::STRING, &super::gff::string_data(name));
                    }
                }
            }
            b.write_data(0, EXT_VAL_NUMBER, crate::gff::VOID, &void(&ext_num_vals));
        }
    }
    b.pack(0, 0);
    b.image()
}

/// CSWGlobalVariableTable::Save: the file's name, the directory, a backslash and
/// "GLOBALVARS" (CExoString::operator+ twice), which WriteTable(name, 1) writes.
pub fn save_name(directory: &str) -> String {
    format!("{directory}\\GLOBALVARS")
}

/// A variable's value set by name, adding the name if the table hasn't it (as the load's
/// ReadTableWithCatalogue does for a saved name the catalogue lacks). False when the name
/// exceeds `MAX_NAME` (21 bytes), an existing entry has a different type, the table has no room,
/// or the value's index is past the vanilla buffer limits.
pub fn put<T: TableMut + ?Sized>(t: &mut T, name: &[u8], value: Value) -> bool {
    if name.len() > MAX_NAME {
        return false;
    }
    let kind = match value {
        Value::Boolean(_) => KIND_BOOLEAN,
        Value::Number(_) => KIND_NUMBER,
        Value::Location(_) => KIND_LOCATION,
        Value::Text(_) => KIND_STRING,
    };
    let slot = match table::find(t, name) {
        Some(slot) => {
            if table::kind_and_index(t, slot).0 != kind {
                return false;
            }
            slot
        }
        None => match table::add(t, name, kind) {
            Some(slot) => slot,
            None => return false,
        },
    };
    let index = table::kind_and_index(t, slot).1;
    match value {
        Value::Boolean(on) if index >= EXTENDED_INDEX_BASE => {
            t.ext_set_value(index - EXTENDED_INDEX_BASE, u8::from(on));
        }
        Value::Boolean(on) if index < MAX_BOOLEANS => table::set_bit(t, BOOLEANS, index, on),
        Value::Number(v) if index >= EXTENDED_INDEX_BASE => {
            t.ext_set_value(index - EXTENDED_INDEX_BASE, v);
        }
        Value::Number(v) if index < MAX_NUMBERS => t.set_byte(NUMBERS + index, v),
        Value::Location(v) if index < LOCATION_SLOTS => {
            for (k, b) in v.iter().enumerate() {
                t.set_byte(LOCATIONS + index * LOCATION_SIZE + k, *b);
            }
        }
        Value::Text(v) if index < STRING_SLOTS => t.assign_string(index, &v),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    use tsl_nwscript::commands::globals::{add, find, get_value_boolean, get_value_number, get_value_string, hash};

    #[test]
    fn crc_hash_of_names() {
        // CRC-32 without inversions: "A" (0x41) is the table's entry 0x41.
        assert_eq!(hash(b"a"), hash(b"A"));
        assert_eq!(hash(b""), 0);
        let mut t = new_table();
        let a = add(&mut t, b"K_TEST", KIND_NUMBER).unwrap();
        assert_eq!(find(&t, b"k_test"), Some(a));
        assert_eq!(find(&t, b"k_other"), None);
        assert!(t.set(b"K_TEST", tsl_nwscript::commands::globals::Kind::Number, -3));
        assert_eq!(t.get(b"k_TEST", tsl_nwscript::commands::globals::Kind::Number), -3);
    }

    #[test]
    fn put_sets_by_name_and_adds_what_the_table_lacks() {
        let mut t = new_table();
        add(&mut t, b"K_FLAG", KIND_BOOLEAN).unwrap();
        assert!(put(&mut t, b"k_flag", Value::Boolean(true)));
        assert!(put(&mut t, b"K_NEW", Value::Number(200)));
        assert!(put(&mut t, b"K_TEXT", Value::Text(b"x".to_vec())));
        assert_eq!((get_value_boolean(&t, b"K_FLAG").1, get_value_number(&t, b"K_NEW").1), (1, 200));
        assert_eq!(t.counts(), [1, 1, 0, 1], "the new names took the next value of their types");
        // WriteTable then ReadTableWithCatalogue's read of the file gives the values back.
        let bytes = write_table(&t);
        let mut back = new_table();
        assert_eq!(load(&mut back, &bytes), Some(Report::default()));
        assert_eq!((get_value_boolean(&back, b"K_FLAG").1, get_value_number(&back, b"K_NEW").1), (1, 200));
        assert_eq!(get_value_string(&back, b"K_TEXT").1, Some(b"x".to_vec()));
        // Type mismatch and over-length (>21 byte) names are rejected cleanly without corruption.
        assert!(!put(&mut t, b"K_FLAG", Value::Number(7)));
        assert!(!put(&mut t, b"K_NEW", Value::Boolean(true)));
        assert!(!put(&mut t, &[b'X'; MAX_NAME + 1], Value::Number(1)));
        assert_eq!(get_value_boolean(&t, b"K_FLAG").1, 1);
        assert_eq!(get_value_number(&t, b"K_NEW").1, 200);
    }

    #[test]
    fn the_catalogue_skips_what_the_game_skips() {
        let long = vec![b'L'; 0x16];
        let fits = vec![b'F'; 0x15];
        let mut rows: Vec<(Vec<u8>, Vec<u8>)> = vec![
            (b"A".to_vec(), b"boolean".to_vec()),
            (b"a".to_vec(), b"NUMBER".to_vec()),
            (long, b"NUMBER".to_vec()),
            (fits.clone(), b"Number".to_vec()),
            (b"B".to_vec(), b"INT".to_vec()),
            (b"C".to_vec(), b"location".to_vec()),
        ];
        for i in 0..6 {
            rows.push((format!("S{i}").into_bytes(), b"STRING".to_vec()));
        }
        let mut t = new_table();
        let r = read_catalogue(&mut t, rows.iter().map(|(n, k)| (&n[..], &k[..])));
        assert_eq!(r, CatalogueReport { too_long: 1, duplicated: 1, bad_type: 1, wont_fit: 1 });
        assert_eq!(t.counts(), [1, 1, 1, 5]);
        assert!(find(&t, &fits).is_some());
        assert_eq!(find(&t, b"S5"), None);
    }

    /// A name its type has no room for is written through slot -1: the index is the word before
    /// the table (here 3), so the saved value lands on number 3.
    #[test]
    fn a_name_past_its_types_room_writes_through_slot_minus_one() {
        let mut t = new_table();
        for i in 0..MAX_NUMBERS {
            add(&mut t, format!("N{i}").as_bytes(), KIND_NUMBER).unwrap();
        }
        t.before = 3;
        let mut b = Builder::create(b"GVT ");
        // CatBoolean picks the catalogue's reader; no ValBoolean, so no booleans.
        b.add_list(0, "CatBoolean").unwrap();
        let list = b.add_list(0, "CatNumber").unwrap();
        let e = b.add_list_element(list, 0).unwrap();
        b.write_data(e, "Name", crate::gff::STRING, &super::super::gff::string_data(b"EXTRA"));
        b.write_data(0, "ValNumber", crate::gff::VOID, &[&1u32.to_le_bytes()[..], &[0x55]].concat());
        b.pack(0, 0);
        let file = b.image();
        let report = load(&mut t, &file).unwrap();
        assert_eq!(report.through_slot_minus_one, 1);
        assert_eq!(t.bytes[NUMBERS + 3], 0x55, "N3's value is the saved one");
        assert_eq!(find(&t, b"EXTRA"), None);
    }

    /// assigns each string slot the local string counted on from ValString's count:
    /// with two strings saved, the first string slot takes local string 2, which nothing filled.
    #[test]
    fn the_old_reader_never_takes_the_saved_strings() {
        let mut t = new_table();
        add(&mut t, b"S_A", KIND_STRING).unwrap();
        add(&mut t, b"N_A", KIND_NUMBER).unwrap();
        t.assign_string(0, b"before");
        let mut b = Builder::create(b"GVT ");
        b.write_data(0, "ValNumber", crate::gff::VOID, &[&1u32.to_le_bytes()[..], &[9]].concat());
        let list = b.add_list(0, "ValString").unwrap();
        for s in [&b"one"[..], b"two"] {
            let e = b.add_list_element(list, 0).unwrap();
            b.write_data(e, "String", crate::gff::STRING, &super::super::gff::string_data(s));
        }
        b.pack(0, 0);
        let file = b.image();
        assert_eq!(load(&mut t, &file), Some(Report::default()));
        assert_eq!(get_value_number(&t, b"N_A").1, 9);
        assert_eq!(get_value_string(&t, b"S_A").1, Some(Vec::new()), "local string 2: null");
    }

    /// A Cat list the file lacks reads the CResList GetList last filled: ValNumber with no
    /// CatNumber walks CatBoolean's names, which are booleans, so the numbers land at the
    /// booleans' indices.
    #[test]
    fn a_missing_cat_list_reads_the_previous_one() {
        let mut t = new_table();
        add(&mut t, b"B0", KIND_BOOLEAN).unwrap();
        add(&mut t, b"B1", KIND_BOOLEAN).unwrap();
        let mut b = Builder::create(b"GVT ");
        let list = b.add_list(0, "CatBoolean").unwrap();
        for n in [&b"B0"[..], b"B1"] {
            let e = b.add_list_element(list, 0).unwrap();
            b.write_data(e, "Name", crate::gff::STRING, &super::super::gff::string_data(n));
        }
        b.write_data(0, "ValBoolean", crate::gff::VOID, &[&1u32.to_le_bytes()[..], &[0x40]].concat());
        b.write_data(0, "ValNumber", crate::gff::VOID, &[&2u32.to_le_bytes()[..], &[7, 8]].concat());
        b.pack(0, 0);
        let file = b.image();
        assert_eq!(load(&mut t, &file), Some(Report::default()));
        assert_eq!((get_value_boolean(&t, b"B0").1, get_value_boolean(&t, b"B1").1), (0, 1));
        assert_eq!((t.bytes[NUMBERS], t.bytes[NUMBERS + 1]), (7, 8), "the booleans' indices 0 and 1");
    }

    #[test]
    fn save_names_the_file_in_its_directory() {
        assert_eq!(save_name("SAVES:000001 - Game0"), "SAVES:000001 - Game0\\GLOBALVARS");
    }

    #[test]
    fn collisions_probe_on() {
        let mut t = new_table();
        // Two names with the same slot: the second goes to the next free one.
        let names: Vec<Vec<u8>> = (0..5000).map(|i| format!("N{i}").into_bytes()).collect();
        let first = &names[0];
        let other = names.iter().skip(1).find(|n| hash(n) == hash(first)).unwrap();
        let a = add(&mut t, first, KIND_BOOLEAN).unwrap();
        let b = add(&mut t, other, KIND_BOOLEAN).unwrap();
        assert_eq!(b, (a + 1) % SLOTS);
        assert_eq!(find(&t, other), Some(b));
    }

    #[test]
    fn extended_pr_globals_roundtrip_past_1000_vanilla_numbers_and_migrate_legacy_saves() {
        // 1. Fill all 1000 vanilla KIND_NUMBER slots + 900 vanilla KIND_BOOLEAN slots, then add
        //    250 PR_* numbers and 40 PR_* booleans (including via `put()`).
        let mut t = new_table();
        for i in 0..MAX_NUMBERS {
            add(&mut t, format!("V_N_{i}").as_bytes(), KIND_NUMBER).unwrap();
            table::set_value_number(&mut t, format!("V_N_{i}").as_bytes(), (i % 251) as u8);
        }
        for i in 0..MAX_BOOLEANS {
            add(&mut t, format!("V_B_{i}").as_bytes(), KIND_BOOLEAN).unwrap();
            table::set_value_boolean(&mut t, format!("V_B_{i}").as_bytes(), (i % 2) as i32);
        }
        for i in 0..250usize {
            let name = format!("PR_SAVE_N_{i}");
            assert!(put(&mut t, name.as_bytes(), Value::Number(((i * 7 + 3) % 255) as u8)));
        }
        for i in 0..40usize {
            let name = format!("PR_SAVE_B_{i}");
            assert!(put(&mut t, name.as_bytes(), Value::Boolean(i % 3 == 0)));
        }
        assert_eq!(t.counts(), [900, 1000, 0, 0]);
        assert_eq!(t.extended_count(KIND_NUMBER), 250);
        assert_eq!(t.extended_count(KIND_BOOLEAN), 40);

        // Serialize to GLOBALVARS.res bytes and reload into a fresh table pre-loaded with the
        // 1000/900 vanilla catalogue (exact SavedGame::load flow).
        let bytes = write_table(&t);
        let mut back = new_table();
        for i in 0..MAX_NUMBERS {
            add(&mut back, format!("V_N_{i}").as_bytes(), KIND_NUMBER).unwrap();
        }
        for i in 0..MAX_BOOLEANS {
            add(&mut back, format!("V_B_{i}").as_bytes(), KIND_BOOLEAN).unwrap();
        }
        assert_eq!(load(&mut back, &bytes), Some(Report::default()));
        assert_eq!(back.outside, 0);
        assert_eq!(back.counts(), [900, 1000, 0, 0]);
        assert_eq!(back.extended_count(KIND_NUMBER), 250);
        assert_eq!(back.extended_count(KIND_BOOLEAN), 40);
        for i in 0..MAX_NUMBERS {
            assert_eq!(get_value_number(&back, format!("V_N_{i}").as_bytes()).1, (i % 251) as u8);
        }
        for i in 0..250usize {
            assert_eq!(
                get_value_number(&back, format!("PR_SAVE_N_{i}").as_bytes()).1,
                ((i * 7 + 3) % 255) as u8
            );
        }
        for i in 0..40usize {
            assert_eq!(
                get_value_boolean(&back, format!("PR_SAVE_B_{i}").as_bytes()).1,
                i32::from(i % 3 == 0)
            );
        }

        // 2. Pure vanilla table writes ZERO PrCat*/PrVal* fields.
        let mut vanilla = new_table();
        add(&mut vanilla, b"K_VANILLA", KIND_NUMBER).unwrap();
        let vbytes = write_table(&vanilla);
        let vf = crate::gff::File::new(&vbytes).unwrap();
        let top = vf.top_level().unwrap();
        assert!(vf.list(top, EXT_CAT_NUMBER.as_bytes()).is_none());
        assert!(vf.list(top, EXT_CAT_BOOLEAN.as_bytes()).is_none());

        // 3. Legacy pre-fix save where PR_* lived inside vanilla CatNumber/CatBoolean migrates
        //    cleanly into the extended store without consuming vanilla slots!
        let mut b = Builder::create(b"GVT ");
        let cb = b.add_list(0, "CatBoolean").unwrap();
        let eb = b.add_list_element(cb, 0).unwrap();
        b.write_data(eb, "Name", crate::gff::STRING, &super::super::gff::string_data(b"PR_OLD_FLAG"));
        let cn = b.add_list(0, "CatNumber").unwrap();
        for n in [&b"V_N_0"[..], b"PR_OLD_REP"] {
            let e = b.add_list_element(cn, 0).unwrap();
            b.write_data(e, "Name", crate::gff::STRING, &super::super::gff::string_data(n));
        }
        b.write_data(0, "ValBoolean", crate::gff::VOID, &[&1u32.to_le_bytes()[..], &[0x80]].concat());
        b.write_data(
            0,
            "ValNumber",
            crate::gff::VOID,
            &[&2u32.to_le_bytes()[..], &[11, (-25i8) as u8]].concat(),
        );
        b.pack(0, 0);
        let legacy_file = b.image();

        let mut migrated = new_table();
        for i in 0..MAX_NUMBERS {
            add(&mut migrated, format!("V_N_{i}").as_bytes(), KIND_NUMBER).unwrap();
        }
        assert_eq!(load(&mut migrated, &legacy_file), Some(Report::default()));
        assert_eq!(migrated.counts(), [0, MAX_NUMBERS as i32, 0, 0]);
        assert_eq!(get_value_number(&migrated, b"V_N_0").1, 11);
        assert_eq!(get_value_number(&migrated, b"PR_OLD_REP").1, (-25i8) as u8);
        assert_eq!(get_value_boolean(&migrated, b"PR_OLD_FLAG").1, 1);
        assert!(find(&migrated, b"PR_OLD_REP").unwrap() >= EXTENDED_SLOT_BASE);
    }
}
