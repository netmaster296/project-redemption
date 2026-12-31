//! CSWGlobalVariableTable: the global script variables, standalone
//! function for function over the table's memory, the one implementation every user runs:
//! the builtins (legacy-hook's world.rs over the game's table, tsl-sim over its own), the loaders
//! and the saver (tsl-world's `save::globals`, which the runtime `tables` hooks also run over the
//! game's table) and the accessors' hooks (legacy-hook's globals.rs).
//!
//! The table, 0xefb8 bytes:
//!
//! - +0: 2365 (0x93d) slots of 0x18 bytes: the name strcpy'd at the slot's start (a name of 22
//! characters or more runs over the slot's word and on into the next slots, as the game's
//! strcpy does), then a word: the type in the top two bits (0 boolean, 1 number
//! 2 location, 3 string) and the value's index below.
//! - : the booleans, a bit each, most significant first (0x71 bytes).
//! - : the numbers, a byte each (1000).
//! - : the locations, CScriptLocations of six words, the position then the orientation (100).
//! - : the strings, five CExoStrings.
//! - : how many of each type the table holds (four ints).
//! - : the CRC-32 table Hash uses, built by the constructor (256 words).
//! - : collision statistics (three ints: names that found their hash's
//! slot taken, the slots probed for them in all, the longest probe).
//!
//! Nothing bounds a value's index but the word's 14 bits: a name the loader could not fit (a type
//! past its room) is written through slot -1, whose word is the two bytes before the table
//! so
//! its value lands wherever that index points, inside the table or past it. `Table::before`
//! carries those two bytes; writes past the table are counted (`Image::outside`), not modelled.
//!
//! `Table` / `TableMut` are the table's memory as the functions read and write it: `Image` is a
//! table of its own (tsl-sim's, tsl-world's `GlobalTable`), legacy-hook's adapters the game's.
//! The names are the CExoStrings' texts (up to their NUL): a null CExoString is the empty text
//! for the loaders, which skip empty names; the builtins decline empty names (`name_arg`).

/// Slots, their size, and where in a slot the type-and-index word is (also the name's room).
pub const ENTRIES: usize = 0x93d;
pub const ENTRY_SIZE: usize = 0x18;
pub const ENTRY_WORD: usize = 0x16;
/// Booleans, a bit each, most significant first: the array and its bytes.
pub const BOOLEANS: usize = 0xddb8;
pub const BOOLEAN_BYTES: usize = 0x71;
/// Numbers, a byte each (the getter's callers sign-extend it).
pub const NUMBERS: usize = 0xde29;
pub const NUMBER_BYTES: usize = 1000;
/// Location globals (CScriptLocations: six words, the position then the orientation): a hundred,
/// between the numbers and the strings.
pub const LOCATIONS: usize = 0xe214;
pub const LOCATION_SIZE: usize = 0x18;
pub const LOCATION_SLOTS: usize = 100;
/// String globals: five CExoStrings (text pointer, buffer size), then the counts.
pub const STRINGS: usize = 0xeb74;
pub const STRING_SIZE: usize = 8;
pub const STRING_SLOTS: usize = 5;
/// How many of each type the table holds (ints: booleans, numbers, locations, strings).
pub const COUNTS: usize = 0xeb9c;
/// The CRC-32 table Hash reads, built by the constructor.
pub const CRC_TABLE_AT: usize = 0xebac;
/// collision statistics (three ints).
pub const PROBES: usize = 0xefac;
/// The table's size.
pub const SIZE: usize = PROBES + 12;
/// From the booleans up to the CRC table: the values (what a global's setter may change).
pub const VALUES_SIZE: usize = CRC_TABLE_AT - BOOLEANS;
/// Each type's room (the four add functions' limits: 900, 1000, 100, 5).
pub const LIMITS: [i32; 4] = [900, 1000, 100, 5];

/// Virtual slot base for Project Redemption extended `PR_*` globals (strictly disjoint from the
/// vanilla table's `0..ENTRIES` hash slots so `find`, `kind_and_index`, and `slot_name` work
/// seamlessly without consuming any of KOTOR II's fixed 1,000-slot vanilla table).
pub const EXTENDED_SLOT_BASE: usize = ENTRIES;
/// Virtual value-index base for extended `PR_*` globals (strictly outside the 14-bit vanilla
/// `0..=0x3fff` word index range).
pub const EXTENDED_INDEX_BASE: usize = 0x4000;

/// Single entry in the unlimited Project Redemption extended globals store (`KIND_BOOLEAN` or
/// `KIND_NUMBER`, persisted in `GLOBALVARS.res` via `PrCat*`/`PrVal*` fields).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExtendedEntry {
    pub name: Vec<u8>,
    pub kind: u16,
    pub value: u8,
}

/// Returns `true` when `name` uses Project Redemption's `PR_*` prefix (ASCII case-insensitive).
/// `PR_*` boolean and number globals are routed to the unlimited extended store so vanilla and
/// TSLRCM retain 100% of the retail `GLOBALVARS.res` `LIMITS = [900, 1000, 100, 5]` budget.
pub fn is_extended_name(name: &[u8]) -> bool {
    let clean = text(name);
    clean.len() >= 3 && clean[..3].eq_ignore_ascii_case(b"pr_")
}

/// The word's types.
pub const KIND_BOOLEAN: u16 = 0;
pub const KIND_NUMBER: u16 = 1;
pub const KIND_LOCATION: u16 = 2;
pub const KIND_STRING: u16 = 3;

/// Which values a getter or setter means (the builtins' two kinds).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Boolean,
    Number,
}

/// The reflected CRC-32 table (polynomial 0xedb88320) the constructor builds.
pub const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// The table's memory as the functions read it, from its start.
pub trait Table {
    fn byte(&self, at: usize) -> u8;

    fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.byte(at), self.byte(at + 1)])
    }

    fn dword(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.byte(at), self.byte(at + 1), self.byte(at + 2), self.byte(at + 3)])
    }

    /// The word slot -1 reads: the two bytes before the table.
    fn before(&self) -> u16 {
        0
    }

    /// The text of string `index`'s CExoString (index < STRING_SLOTS; empty for a null one).
    fn string(&self, index: usize) -> Vec<u8> {
        let _ = index;
        Vec::new()
    }

    /// Whether this table supports Project Redemption's unlimited extended `PR_*` store.
    fn supports_extended(&self) -> bool {
        false
    }

    /// Number of entries currently stored in the extended `PR_*` table.
    fn ext_len(&self) -> usize {
        0
    }

    /// Case-insensitive lookup of `name` inside the extended `PR_*` table.
    fn ext_find(&self, name: &[u8]) -> Option<usize> {
        let _ = name;
        None
    }

    /// Returns `(name, kind, value)` for extended entry `index`.
    fn ext_entry(&self, index: usize) -> Option<(&[u8], u16, u8)> {
        let _ = index;
        None
    }
}

/// The table's memory as the functions write it.
pub trait TableMut: Table {
    fn set_byte(&mut self, at: usize, value: u8);

    fn set_word(&mut self, at: usize, value: u16) {
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.set_byte(at + i, b);
        }
    }

    fn set_dword(&mut self, at: usize, value: u32) {
        for (i, b) in value.to_le_bytes().into_iter().enumerate() {
            self.set_byte(at + i, b);
        }
    }

    /// CExoString::operator= on string `index`'s CExoString (index < STRING_SLOTS):
    /// the text copied (an empty one leaves it null).
    fn assign_string(&mut self, index: usize, text: &[u8]);

    /// memset of the five CExoStrings: each pointer and size zeroed (the texts
    /// leak, as the game's do).
    fn zero_strings(&mut self);

    /// Registers `name` (`KIND_BOOLEAN` or `KIND_NUMBER`) in the unlimited extended `PR_*` store.
    /// Idempotent when `name` already exists with the same kind; returns `None` on kind mismatch.
    fn ext_add(&mut self, name: &[u8], kind: u16) -> Option<usize> {
        let _ = (name, kind);
        None
    }

    /// Updates the raw value byte (`0`/`1` for boolean, `u8` for number) of extended entry `index`.
    fn ext_set_value(&mut self, index: usize, value: u8) {
        let _ = (index, value);
    }

    /// Zeroes all values in the extended `PR_*` store while retaining registered names and kinds.
    fn ext_clear_values(&mut self) {}

    /// Removes all entries from the extended `PR_*` store.
    fn ext_reset(&mut self) {}
}

/// A name's text as the game's CExoString functions see it: up to its first NUL.
fn text(name: &[u8]) -> &[u8] {
    &name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]
}

/// CSWGlobalVariableTable::Hash with the constructor's CRC table: the name's
/// toupper'd characters (C locale: a-z only), no initial or final inversion, mod 0x93d.
pub fn hash(name: &[u8]) -> usize {
    let mut crc = 0u32;
    for &c in text(name) {
        crc = (crc >> 8) ^ CRC_TABLE[((crc ^ c.to_ascii_uppercase() as u32) & 0xff) as usize];
    }
    (crc % ENTRIES as u32) as usize
}

/// Hash as the game runs it: over the table's own CRC table. `toupper` sign-extends
/// a char of 0x80 or more and leaves it be, so its low byte is the character's.
pub fn hash_in<T: Table + ?Sized>(t: &T, name: &[u8]) -> usize {
    let mut crc = 0u32;
    for &c in text(name) {
        crc = (crc >> 8) ^ t.dword(CRC_TABLE_AT + 4 * (((crc ^ c.to_ascii_uppercase() as u32) & 0xff) as usize));
    }
    (crc % ENTRIES as u32) as usize
}

/// CExoString::CompareNoCase(slot): `_stricmp(slot, name) == 0` in the C locale, the
/// slot read up to its NUL or the first difference (into the word and the next slots, for a name
/// strcpy'd long).
fn same_name<T: Table + ?Sized>(t: &T, name: &[u8], entry: usize) -> bool {
    let name = text(name);
    let mut i = 0;
    loop {
        let a = name.get(i).copied().unwrap_or(0);
        let b = t.byte(entry + i);
        if !a.eq_ignore_ascii_case(&b) {
            return false;
        }
        if a == 0 {
            return true;
        }
        i += 1;
    }
}

/// CSWGlobalVariableTable::FindIdentifierIndex: from the hash's slot, on past taken
/// slots of other names up to an empty slot, a match, or all the way round; the slot where it
/// stops if its name matches (None for -1). Falls back to the extended `PR_*` store when not
/// present in the vanilla table.
pub fn find<T: Table + ?Sized>(t: &T, name: &[u8]) -> Option<usize> {
    let entry = |i: usize| i * ENTRY_SIZE;
    let start = hash_in(t, name);
    let mut i = start;
    if t.byte(entry(i)) != 0 && !same_name(t, name, entry(i)) {
        let mut probe = start;
        loop {
            probe = (probe + 1) % ENTRIES;
            if probe == start || t.byte(entry(probe)) == 0 || same_name(t, name, entry(probe)) {
                break;
            }
        }
        i = probe;
    }
    if same_name(t, name, entry(i)) {
        return Some(i);
    }
    t.ext_find(name).map(|idx| EXTENDED_SLOT_BASE + idx)
}

/// Slot `slot`'s word (slot -1: the two bytes before the table).
pub fn slot_word<T: Table + ?Sized>(t: &T, slot: Option<usize>) -> u16 {
    match slot {
        Some(i) if i < ENTRIES => t.word(i * ENTRY_SIZE + ENTRY_WORD),
        _ => t.before(),
    }
}

/// Entry `i`'s kind (the word's top two bits) and value index.
pub fn kind_and_index<T: Table + ?Sized>(t: &T, i: usize) -> (u16, usize) {
    if i >= EXTENDED_SLOT_BASE
        && let Some((_, kind, _)) = t.ext_entry(i - EXTENDED_SLOT_BASE)
    {
        return (kind, EXTENDED_INDEX_BASE + (i - EXTENDED_SLOT_BASE));
    }
    let word = t.word(i * ENTRY_SIZE + ENTRY_WORD);
    (word >> 14, (word & 0x3fff) as usize)
}

/// The count of type `kind`.
pub fn count<T: Table + ?Sized>(t: &T, kind: u16) -> i32 {
    t.dword(COUNTS + 4 * kind as usize) as i32
}

/// (the constructor): the hundred CScriptLocations and five CExoStrings zeroed, the
/// CRC table written, then.
pub fn construct<T: TableMut + ?Sized>(t: &mut T) {
    for at in LOCATIONS..STRINGS {
        t.set_byte(at, 0);
    }
    t.zero_strings();
    for (i, c) in CRC_TABLE.iter().enumerate() {
        t.set_dword(CRC_TABLE_AT + 4 * i, *c);
    }
    reset(t);
}

/// : the slots memset to 0, the four counts and the three statistics 0, then the
/// values cleared (along with the extended `PR_*` store).
pub fn reset<T: TableMut + ?Sized>(t: &mut T) {
    for at in 0..BOOLEANS {
        t.set_byte(at, 0);
    }
    for k in 0..4 {
        t.set_dword(COUNTS + 4 * k, 0);
    }
    for k in 0..3 {
        t.set_dword(PROBES + 4 * k, 0);
    }
    t.ext_reset();
    clear_values(t);
}

/// : memset of the booleans (0x71 bytes), the numbers (1000), the locations (0x960)
/// and the five CExoStrings (0x28: their texts leak), plus zeroing extended `PR_*` values.
pub fn clear_values<T: TableMut + ?Sized>(t: &mut T) {
    for at in (BOOLEANS..BOOLEANS + BOOLEAN_BYTES).chain(NUMBERS..NUMBERS + NUMBER_BYTES).chain(LOCATIONS..LOCATIONS + LOCATION_SLOTS * LOCATION_SIZE) {
        t.set_byte(at, 0);
    }
    t.zero_strings();
    t.ext_clear_values();
}

pub fn add_identifier<T: TableMut + ?Sized>(t: &mut T, name: &[u8], kind: u16, index: u16) -> usize {
    let start = hash_in(t, name);
    let mut at = start;
    if t.byte(start * ENTRY_SIZE) != 0 {
        t.set_dword(PROBES, t.dword(PROBES).wrapping_add(1));
        let mut steps = 1u32;
        let mut probe = start;
        loop {
            probe = (probe + 1) % ENTRIES;
            if probe == start || t.byte(probe * ENTRY_SIZE) == 0 {
                break;
            }
            steps += 1;
        }
        if probe != start {
            at = probe;
        }
        t.set_dword(PROBES + 4, t.dword(PROBES + 4).wrapping_add(steps));
        if (t.dword(PROBES + 8) as i32) < steps as i32 {
            t.set_dword(PROBES + 8, steps);
        }
    }
    let slot = at * ENTRY_SIZE;
    let name = text(name);
    for (i, &c) in name.iter().enumerate() {
        t.set_byte(slot + i, c);
    }
    t.set_byte(slot + name.len(), 0);
    let word = t.word(slot + ENTRY_WORD);
    let word = (word & 0x3fff) | (kind << 14);
    t.set_word(slot + ENTRY_WORD, word);
    let word = (word & 0xc000) | (index & 0x3fff);
    t.set_word(slot + ENTRY_WORD, word);
    at
}

pub fn add<T: TableMut + ?Sized>(t: &mut T, name: &[u8], kind: u16) -> Option<usize> {
    if t.supports_extended() && matches!(kind, KIND_BOOLEAN | KIND_NUMBER) && is_extended_name(name) {
        if let Some(existing) = find(t, name) {
            let (k, _) = kind_and_index(t, existing);
            return (k == kind).then_some(existing);
        }
        return t.ext_add(name, kind).map(|idx| EXTENDED_SLOT_BASE + idx);
    }
    let n = count(t, kind);
    if n >= LIMITS[kind as usize & 3] {
        return None;
    }
    let slot = add_identifier(t, name, kind, n as u16);
    t.set_dword(COUNTS + 4 * kind as usize, (n + 1) as u32);
    Some(slot)
}

/// : bit `i` of the bit array at `array` (most significant first).
pub fn get_bit<T: Table + ?Sized>(t: &T, array: usize, i: usize) -> bool {
    (t.byte(array + i / 8) >> (7 - i % 8)) & 1 != 0
}

/// CSWGlobalVariableTable::SetBit: bit `i` of the array at `array` set or cleared.
pub fn set_bit<T: TableMut + ?Sized>(t: &mut T, array: usize, i: usize, on: bool) {
    let mask = 1u8 << (7 - i % 8);
    let b = t.byte(array + i / 8);
    t.set_byte(array + i / 8, if on { b | mask } else { b & !mask });
}

/// What a getter's or setter's name finds (FindIdentifierIndex, then the word's type bits).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Found {
    /// "Script var <TYPE> '%s' not in catalogue!" (formatted and dropped): nothing read or written.
    Missing,
    /// "Script var '%s' not a <TYPE>!" (likewise).
    OtherKind,
    /// The value's index (the word's low 14 bits: not bounded by the type's room).
    Index(usize),
}

/// The lookup every getter and setter starts with.
pub fn lookup<T: Table + ?Sized>(t: &T, name: &[u8], kind: u16) -> Found {
    let Some(i) = find(t, name) else { return Found::Missing };
    let (k, index) = kind_and_index(t, i);
    if k == kind { Found::Index(index) } else { Found::OtherKind }
}

/// CSWGlobalVariableTable::GetValueBoolean: `*out` set to 0, then to the boolean's
/// bit (0 or 1) when the name is a boolean.
pub fn get_value_boolean<T: Table + ?Sized>(t: &T, name: &[u8]) -> (Found, i32) {
    let found = lookup(t, name, KIND_BOOLEAN);
    let value = match found {
        Found::Index(i) if i >= EXTENDED_INDEX_BASE => {
            t.ext_entry(i - EXTENDED_INDEX_BASE).is_some_and(|(_, _, v)| v != 0) as i32
        }
        Found::Index(i) => get_bit(t, BOOLEANS, i) as i32,
        _ => 0,
    };
    (found, value)
}

/// (GetValueNumber): `*out` (a byte) set to 0, then to the number's byte.
pub fn get_value_number<T: Table + ?Sized>(t: &T, name: &[u8]) -> (Found, u8) {
    let found = lookup(t, name, KIND_NUMBER);
    let value = match found {
        Found::Index(i) if i >= EXTENDED_INDEX_BASE => {
            t.ext_entry(i - EXTENDED_INDEX_BASE).map_or(0, |(_, _, v)| v)
        }
        Found::Index(i) => t.byte(NUMBERS + i),
        _ => 0,
    };
    (found, value)
}

/// (GetValueLocation): the six words copied out for a location; `*out` untouched
/// (None) otherwise.
pub fn get_value_location<T: Table + ?Sized>(t: &T, name: &[u8]) -> (Found, Option<[u32; 6]>) {
    let found = lookup(t, name, KIND_LOCATION);
    let words = match found {
        Found::Index(i) => Some(std::array::from_fn(|k| t.dword(LOCATIONS + i * LOCATION_SIZE + 4 * k))),
        _ => None,
    };
    (found, words)
}

/// (GetValueString): `*out` assigned the string's CExoString (operator=); untouched
/// (None) otherwise. None too for an index past the five CExoStrings (the game would read
/// whatever is there as one: not modelled).
pub fn get_value_string<T: Table + ?Sized>(t: &T, name: &[u8]) -> (Found, Option<Vec<u8>>) {
    let found = lookup(t, name, KIND_STRING);
    let text = match found {
        Found::Index(i) if i < STRING_SLOTS => Some(t.string(i)),
        _ => None,
    };
    (found, text)
}

/// CSWGlobalVariableTable::SetValueBoolean: SetBit on the boolean's bit (the value
/// is an int: any non-zero sets it).
pub fn set_value_boolean<T: TableMut + ?Sized>(t: &mut T, name: &[u8], value: i32) -> Found {
    let found = lookup(t, name, KIND_BOOLEAN);
    if let Found::Index(i) = found {
        if i >= EXTENDED_INDEX_BASE {
            t.ext_set_value(i - EXTENDED_INDEX_BASE, u8::from(value != 0));
        } else {
            set_bit(t, BOOLEANS, i, value != 0);
        }
    }
    found
}

/// (SetValueNumber): the number's byte.
pub fn set_value_number<T: TableMut + ?Sized>(t: &mut T, name: &[u8], value: u8) -> Found {
    let found = lookup(t, name, KIND_NUMBER);
    if let Found::Index(i) = found {
        if i >= EXTENDED_INDEX_BASE {
            t.ext_set_value(i - EXTENDED_INDEX_BASE, value);
        } else {
            t.set_byte(NUMBERS + i, value);
        }
    }
    found
}

/// (SetValueLocation): the location's six words.
pub fn set_value_location<T: TableMut + ?Sized>(t: &mut T, name: &[u8], words: [u32; 6]) -> Found {
    let found = lookup(t, name, KIND_LOCATION);
    if let Found::Index(i) = found {
        for (k, w) in words.iter().enumerate() {
            t.set_dword(LOCATIONS + i * LOCATION_SIZE + 4 * k, *w);
        }
    }
    found
}

/// (SetValueString): operator= on the string's CExoString. An index past the five
/// is left alone here (the game's operator= would take what's there for a CExoString): the
/// caller sees `Found::Index` with the index and decides.
pub fn set_value_string<T: TableMut + ?Sized>(t: &mut T, name: &[u8], value: &[u8]) -> Found {
    let found = lookup(t, name, KIND_STRING);
    if let Found::Index(i) = found
        && i < STRING_SLOTS
    {
        t.assign_string(i, text(value));
    }
    found
}

/// A global's value as the builtins push it (GetGlobalBoolean / GetGlobalNumber: the getter's
/// out-value, a number's byte sign-extended): 0 for a missing name or another type.
pub fn value<T: Table + ?Sized>(t: &T, name: &[u8], kind: Kind) -> i32 {
    match kind {
        Kind::Boolean => get_value_boolean(t, name).1,
        Kind::Number => get_value_number(t, name).1 as i8 as i32,
    }
}

/// The byte setting the global `name` to `new` writes (its offset in the table and value), if
/// any: none for a missing name or a global of the other kind. A boolean sets or clears its
/// bit; a number takes the low byte (SetValueBoolean / SetValueNumber on a copy of the byte).
pub fn write<T: Table + ?Sized>(t: &T, name: &[u8], kind: Kind, new: i32) -> Option<(usize, u8)> {
    match kind {
        Kind::Boolean => match lookup(t, name, KIND_BOOLEAN) {
            Found::Index(i) if i < EXTENDED_INDEX_BASE => {
                let at = BOOLEANS + i / 8;
                let mask = 0x80u8 >> (i % 8);
                let byte = t.byte(at);
                Some((at, if new != 0 { byte | mask } else { byte & !mask }))
            }
            _ => None,
        },
        Kind::Number => match lookup(t, name, KIND_NUMBER) {
            Found::Index(i) if i < EXTENDED_INDEX_BASE => Some((NUMBERS + i, new as u8)),
            _ => None,
        },
    }
}

/// What a location global's name finds ( and read and write the same
/// slot: both look the name up with FindIdentifierIndex and test the kind in the word's top two
/// bits).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LocationSlot {
    /// No such name ("Script var LOCATION '%s' not in catalogue!" is formatted): nothing is read
    /// or written.
    Missing,
    /// A global of another kind ("Script var '%s' not a LOCATION!").
    OtherKind,
    /// A location global: the offset of its six words in the table.
    At(usize),
    /// A location global whose index is past the hundred the table has room for: the game reads
    /// and writes whatever is there (up to 0x3fff * 0x18 bytes on), which isn't modelled.
    PastTable,
}

/// Where the location global `name` is.
pub fn location_slot<T: Table + ?Sized>(t: &T, name: &[u8]) -> LocationSlot {
    match lookup(t, name, KIND_LOCATION) {
        Found::Index(index) if index < LOCATION_SLOTS => LocationSlot::At(LOCATIONS + index * LOCATION_SIZE),
        Found::Index(_) => LocationSlot::PastTable,
        Found::OtherKind => LocationSlot::OtherKind,
        Found::Missing => LocationSlot::Missing,
    }
}

/// GetGlobalLocation's location: the six words of a location global, or
/// the constructor's zeros for a missing name or another kind. None
/// for an index past the table's room.
pub fn read_location<T: Table + ?Sized>(t: &T, name: &[u8]) -> Option<[u32; 6]> {
    match location_slot(t, name) {
        LocationSlot::At(_) => get_value_location(t, name).1,
        LocationSlot::PastTable => None,
        LocationSlot::Missing | LocationSlot::OtherKind => Some([0; 6]),
    }
}

/// SetGlobalLocation's write: the offset and the 24 bytes the six words
/// make (a location global's slot is overwritten whole); the inner None where nothing is written
/// (a missing name, another kind), the outer for an index past the table's room.
pub fn write_location<T: Table + ?Sized>(t: &T, name: &[u8], words: [u32; 6]) -> Option<Option<(usize, [u8; LOCATION_SIZE])>> {
    match location_slot(t, name) {
        LocationSlot::At(at) => {
            let mut bytes = [0u8; LOCATION_SIZE];
            for (k, w) in words.iter().enumerate() {
                bytes[4 * k..4 * k + 4].copy_from_slice(&w.to_le_bytes());
            }
            Some(Some((at, bytes)))
        }
        LocationSlot::PastTable => None,
        LocationSlot::Missing | LocationSlot::OtherKind => Some(None),
    }
}

/// A string global's slot: None for a missing name, another kind, or an index past the five
/// CExoStrings.
pub fn string_slot<T: Table + ?Sized>(t: &T, name: &[u8]) -> Option<usize> {
    match lookup(t, name, KIND_STRING) {
        Found::Index(i) if i < STRING_SLOTS => Some(i),
        _ => None,
    }
}

/// Slot `i`'s name as the game reads it (CExoString(char*) of the slot: up to its NUL, through
/// the word and on for a name strcpy'd long); empty for a free slot.
pub fn slot_name<T: Table + ?Sized>(t: &T, i: usize) -> Vec<u8> {
    if i >= EXTENDED_SLOT_BASE {
        return t.ext_entry(i - EXTENDED_SLOT_BASE).map(|(n, _, _)| n.to_vec()).unwrap_or_default();
    }
    let at = i * ENTRY_SIZE;
    let mut name = Vec::new();
    while at + name.len() < SIZE {
        let b = t.byte(at + name.len());
        if b == 0 {
            break;
        }
        name.push(b);
    }
    name
}

/// A script's global name as the lookups take it: one byte per char. Empty names (a null
/// CExoString matches nothing, but "" matches the first empty entry, and the two can't be
/// told apart from a script value) and names with a NUL in them are None.
pub fn name_arg(name: &str) -> Option<Vec<u8>> {
    let name: Vec<u8> = name.chars().map(|c| c as u32 as u8).collect();
    (!name.is_empty() && !name.contains(&0)).then_some(name)
}

/// A table of its own, laid out as the game's (tsl-sim's, and tsl-world's `GlobalTable`): the
/// table's bytes, the two before it, and the five strings' texts beside it (their CExoStrings'
/// bytes in `bytes` are whatever the copy held: a captured table keeps the game's pointers), plus
/// an unlimited extended key-value store for Project Redemption's `PR_*` globals so they never
/// consume KOTOR II's fixed 1,000-slot vanilla `GLOBALVARS.res` budget.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub bytes: Vec<u8>,
    /// CServerExoAppInternal : what slot -1's word reads. 0 for a table of its own (the
    /// server's constructor clears; it later holds the player list's position).
    pub before: u16,
    /// The five CExoStrings' texts (empty for null).
    pub strings: Vec<Vec<u8>>,
    /// Writes the game would make past the table (an index a full type's slot -1 gave, a name
    /// strcpy'd past the end): not modelled, counted.
    pub outside: u32,
    /// Unlimited Project Redemption extended `PR_*` globals (`KIND_BOOLEAN` and `KIND_NUMBER`).
    pub extended: Vec<ExtendedEntry>,
}

impl Default for Image {
    /// A table as the server's constructor leaves it.
    fn default() -> Image {
        let mut image = Image {
            bytes: vec![0; SIZE],
            before: 0,
            strings: vec![Vec::new(); STRING_SLOTS],
            outside: 0,
            extended: Vec::new(),
        };
        construct(&mut image);
        image
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = (0..ENTRIES).filter(|&i| self.bytes[i * ENTRY_SIZE] != 0).count();
        if self.extended.is_empty() {
            write!(f, "globals::Image({names} names, counts {:?})", self.counts())
        } else {
            write!(
                f,
                "globals::Image({names} names, counts {:?}, {} extended)",
                self.counts(),
                self.extended.len()
            )
        }
    }
}

impl Table for Image {
    fn byte(&self, at: usize) -> u8 {
        self.bytes.get(at).copied().unwrap_or(0)
    }

    fn before(&self) -> u16 {
        self.before
    }

    fn string(&self, index: usize) -> Vec<u8> {
        self.strings.get(index).cloned().unwrap_or_default()
    }

    fn supports_extended(&self) -> bool {
        true
    }

    fn ext_len(&self) -> usize {
        self.extended.len()
    }

    fn ext_find(&self, name: &[u8]) -> Option<usize> {
        let clean = text(name);
        if clean.is_empty() {
            return None;
        }
        self.extended.iter().position(|e| e.name.eq_ignore_ascii_case(clean))
    }

    fn ext_entry(&self, index: usize) -> Option<(&[u8], u16, u8)> {
        self.extended.get(index).map(|e| (e.name.as_slice(), e.kind, e.value))
    }
}

impl TableMut for Image {
    fn set_byte(&mut self, at: usize, value: u8) {
        match self.bytes.get_mut(at) {
            Some(b) => *b = value,
            None => self.outside += 1,
        }
    }

    fn assign_string(&mut self, index: usize, text: &[u8]) {
        if let Some(s) = self.strings.get_mut(index) {
            *s = text.to_vec();
        }
    }

    fn zero_strings(&mut self) {
        self.strings.iter_mut().for_each(Vec::clear);
        for at in STRINGS..STRINGS + STRING_SLOTS * STRING_SIZE {
            self.bytes[at] = 0;
        }
    }

    fn ext_add(&mut self, name: &[u8], kind: u16) -> Option<usize> {
        if !matches!(kind, KIND_BOOLEAN | KIND_NUMBER) {
            return None;
        }
        let clean = text(name);
        if clean.is_empty() {
            return None;
        }
        if let Some(idx) = self.extended.iter().position(|e| e.name.eq_ignore_ascii_case(clean)) {
            return (self.extended[idx].kind == kind).then_some(idx);
        }
        let idx = self.extended.len();
        self.extended.push(ExtendedEntry { name: clean.to_vec(), kind, value: 0 });
        Some(idx)
    }

    fn ext_set_value(&mut self, index: usize, value: u8) {
        if let Some(entry) = self.extended.get_mut(index) {
            entry.value = value;
        }
    }

    fn ext_clear_values(&mut self) {
        for entry in &mut self.extended {
            entry.value = 0;
        }
    }

    fn ext_reset(&mut self) {
        self.extended.clear();
    }
}

impl Image {
    /// Adds a name as does, with the kind and value index given (the counts are the
    /// add functions' business: `add_new`). Returns the slot, None if the table is full (the
    /// game would write over the hash's own slot).
    pub fn add(&mut self, name: &[u8], kind: u16, index: u16) -> Option<usize> {
        let full = (0..ENTRIES).all(|i| self.bytes[i * ENTRY_SIZE] != 0);
        (!full).then(|| add_identifier(self, name, kind, index))
    }

    /// and its siblings: a new name of `kind` with the next value of its type.
    pub fn add_new(&mut self, name: &[u8], kind: u16) -> Option<usize> {
        add(self, name, kind)
    }

    pub fn get(&self, name: &[u8], kind: Kind) -> i32 {
        value(self, name, kind)
    }

    /// Sets a boolean or number as the setters do (nothing for a missing name or another kind).
    pub fn set(&mut self, name: &[u8], kind: Kind, new: i32) -> bool {
        let found = match kind {
            Kind::Boolean => set_value_boolean(self, name, new),
            Kind::Number => set_value_number(self, name, new as u8),
        };
        matches!(found, Found::Index(_))
    }

    /// GetGlobalLocation's six words (None for an index past the table's room).
    pub fn location(&self, name: &[u8]) -> Option<[u32; 6]> {
        read_location(self, name)
    }

    /// SetGlobalLocation: whether a location global took the words (a missing name or another
    /// kind is left alone: the game only formats a message).
    pub fn set_location(&mut self, name: &[u8], words: [u32; 6]) -> bool {
        match location_slot(self, name) {
            LocationSlot::At(_) => {
                set_value_location(self, name, words);
                true
            }
            _ => false,
        }
    }

    pub fn string(&self, name: &[u8]) -> Option<&[u8]> {
        Some(&self.strings[string_slot(self, name)?])
    }

    pub fn set_string(&mut self, name: &[u8], value: &[u8]) -> bool {
        match string_slot(self, name) {
            Some(_) => {
                set_value_string(self, name, value);
                true
            }
            None => false,
        }
    }

    /// The four counts.
    pub fn counts(&self) -> [i32; 4] {
        std::array::from_fn(|k| count(self, k as u16))
    }

    /// The collision statistics.
    pub fn probes(&self) -> [u32; 3] {
        std::array::from_fn(|k| self.dword(PROBES + 4 * k))
    }

    /// Count of extended `PR_*` entries of `kind` (`KIND_BOOLEAN` or `KIND_NUMBER`).
    pub fn extended_count(&self, kind: u16) -> usize {
        self.extended.iter().filter(|e| e.kind == kind).count()
    }

    /// The taken slots in order: (slot, name, kind, index), as WriteTable walks them (a slot is
    /// taken when its first byte isn't 0), followed by any extended `PR_*` entries.
    pub fn slots(&self) -> Vec<(usize, Vec<u8>, u16, usize)> {
        let mut out: Vec<(usize, Vec<u8>, u16, usize)> = (0..ENTRIES)
            .filter(|&i| self.bytes[i * ENTRY_SIZE] != 0)
            .map(|i| {
                let (kind, index) = kind_and_index(self, i);
                (i, slot_name(self, i), kind, index)
            })
            .collect();
        for (idx, e) in self.extended.iter().enumerate() {
            out.push((EXTENDED_SLOT_BASE + idx, e.name.clone(), e.kind, EXTENDED_INDEX_BASE + idx));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_table_is_crc32() {
        assert_eq!(CRC_TABLE[1], 0x7707_3096);
        assert_eq!(CRC_TABLE[255], 0x2d02_ef8d);
    }

    #[test]
    fn the_layout_is_expected() {
        assert_eq!(ENTRIES * ENTRY_SIZE, BOOLEANS);
        assert_eq!(BOOLEANS + BOOLEAN_BYTES, NUMBERS);
        assert!(NUMBERS + NUMBER_BYTES <= LOCATIONS);
        assert_eq!(LOCATIONS + LOCATION_SLOTS * LOCATION_SIZE, STRINGS);
        assert_eq!(LOCATION_SLOTS * LOCATION_SIZE, 0x960);
        assert_eq!(STRINGS + STRING_SLOTS * STRING_SIZE, COUNTS);
        assert_eq!(COUNTS + 16, CRC_TABLE_AT);
        assert_eq!(CRC_TABLE_AT + 0x400, PROBES);
        assert_eq!(SIZE, 0xefb8);
    }

    #[test]
    fn the_constructor_writes_the_crc_and_clears_the_rest() {
        let g = Image::default();
        assert_eq!(g.dword(CRC_TABLE_AT + 4), 0x7707_3096);
        assert_eq!(g.counts(), [0; 4]);
        assert_eq!(g.probes(), [0; 3]);
        assert!(g.bytes[..CRC_TABLE_AT].iter().all(|&b| b == 0));
        // Hash over the table's own CRC is the constant table's.
        for name in [&b"K_TEST"[..], b"000_Example", b"\xe9t\xe9", b""] {
            assert_eq!(hash_in(&g, name), hash(name));
        }
    }

    #[test]
    fn found_case_insensitively_by_kind() {
        let mut g = Image::default();
        g.add(b"000_Example_Flag", KIND_BOOLEAN, 9);
        g.add(b"K_Number", KIND_NUMBER, 3);
        g.add(b"K_Text", KIND_STRING, 1);
        assert!(g.set(b"000_example_FLAG", Kind::Boolean, 1));
        // Boolean 9: bit 6 of the second byte.
        assert_eq!(g.bytes[BOOLEANS + 1], 0x40);
        assert!(g.set(b"k_number", Kind::Number, -2));
        assert_eq!(g.get(b"000_Example_Flag", Kind::Boolean), 1);
        assert_eq!(g.get(b"000_Example_Flag", Kind::Number), 0);
        assert_eq!(g.get(b"K_NUMBER", Kind::Number), -2);
        assert!(!g.set(b"K_Number", Kind::Boolean, 1), "the other kind is left alone");
        assert!(!g.set(b"Missing", Kind::Number, 1));
        assert!(g.set_string(b"k_text", b"hello"));
        assert_eq!(g.string(b"K_TEXT"), Some(&b"hello"[..]));
        assert_eq!(g.string(b"K_Number"), None);
        // An empty text assigned leaves the CExoString null (operator=).
        assert!(g.set_string(b"K_Text", b""));
        assert_eq!(g.string(b"K_Text"), Some(&b""[..]));
    }

    #[test]
    fn colliding_names_probe_past_each_other_and_are_counted() {
        let first = b"G0".to_vec();
        let second = (0..10_000).map(|n| format!("G{n}").into_bytes()).find(|n| *n != first && hash(n) == hash(&first)).unwrap();
        let third = (0..20_000).map(|n| format!("G{n}").into_bytes()).filter(|n| *n != first && *n != second).find(|n| hash(n) == hash(&first)).unwrap();
        let mut g = Image::default();
        let a = add(&mut g, &first, KIND_NUMBER).unwrap();
        assert_eq!(g.probes(), [0, 0, 0], "the hash's own slot: no probe");
        let b = add(&mut g, &second, KIND_NUMBER).unwrap();
        assert_eq!(b, (a + 1) % ENTRIES);
        assert_eq!(g.probes(), [1, 1, 1]);
        let c = add(&mut g, &third, KIND_NUMBER).unwrap();
        assert_eq!(c, (a + 2) % ENTRIES);
        assert_eq!(g.probes(), [2, 3, 2]);
        g.bytes[NUMBERS + 1] = 7;
        assert_eq!(find(&g, &second), Some(b));
        assert_eq!(value(&g, &second, Kind::Number), 7);
        assert_eq!(g.counts(), [0, 3, 0, 0]);
    }

    /// strcpy writes the whole name: one of 22 characters or more runs over its
    /// slot's word (which the add then sets), and past 23 into the next slot, which then looks
    /// taken. FindIdentifierIndex compares through the word.
    #[test]
    fn a_long_name_runs_over_its_word_and_the_next_slot() {
        let mut g = Image::default();
        let long = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ".to_vec(); // 26 characters
        let at = add(&mut g, &long, KIND_NUMBER).unwrap();
        let slot = at * ENTRY_SIZE;
        assert_eq!(&g.bytes[slot..slot + ENTRY_WORD], &long[..ENTRY_WORD]);
        assert_eq!(g.word(slot + ENTRY_WORD), KIND_NUMBER << 14, "the word is the type and index, over 'WX'");
        assert_eq!(&g.bytes[slot + ENTRY_SIZE..slot + ENTRY_SIZE + 3], b"YZ\0", "the tail and its NUL in the next slot");
        assert_ne!(g.bytes[(at + 1) % ENTRIES * ENTRY_SIZE], 0, "the next slot looks taken");
        // The slot's name now reads the 22 characters, the word's bytes up to its NUL: the long
        // name itself no longer matches, as in the game.
        assert_eq!(find(&g, &long), None);
        assert_eq!(slot_name(&g, at), long[..ENTRY_WORD].to_vec(), "the word's low byte (index 0) ends it");
        // A 21-character name fits with its NUL.
        let mut h = Image::default();
        let fits = b"ABCDEFGHIJKLMNOPQRSTU".to_vec();
        let at = add(&mut h, &fits, KIND_BOOLEAN).unwrap();
        assert_eq!(find(&h, &fits), Some(at));
        assert_eq!(h.bytes[at * ENTRY_SIZE + 21], 0);
    }

    #[test]
    fn a_type_is_full_at_its_room() {
        let mut g = Image::default();
        for i in 0..5 {
            assert!(add(&mut g, format!("S{i}").as_bytes(), KIND_STRING).is_some());
        }
        assert_eq!(add(&mut g, b"S5", KIND_STRING), None, ": five strings");
        assert_eq!(g.counts(), [0, 0, 0, 5]);
        assert_eq!(find(&g, b"S5"), None);
    }

    #[test]
    fn the_getters_out_values() {
        let mut g = Image::default();
        add(&mut g, b"B", KIND_BOOLEAN);
        add(&mut g, b"N", KIND_NUMBER);
        add(&mut g, b"L", KIND_LOCATION);
        add(&mut g, b"S", KIND_STRING);
        set_value_boolean(&mut g, b"B", 7);
        set_value_number(&mut g, b"N", 0xfe);
        set_value_location(&mut g, b"L", [1, 2, 3, 4, 5, 6]);
        set_value_string(&mut g, b"S", b"text");
        assert_eq!(get_value_boolean(&g, b"b"), (Found::Index(0), 1));
        assert_eq!(get_value_boolean(&g, b"N"), (Found::OtherKind, 0));
        assert_eq!(get_value_number(&g, b"n"), (Found::Index(0), 0xfe));
        assert_eq!(value(&g, b"N", Kind::Number), -2, "GetGlobalNumber sign-extends the byte");
        assert_eq!(get_value_number(&g, b"Missing"), (Found::Missing, 0));
        assert_eq!(get_value_location(&g, b"l"), (Found::Index(0), Some([1, 2, 3, 4, 5, 6])));
        assert_eq!(get_value_location(&g, b"B"), (Found::OtherKind, None));
        assert_eq!(get_value_string(&g, b"s"), (Found::Index(0), Some(b"text".to_vec())));
        assert_eq!(get_value_string(&g, b"x"), (Found::Missing, None));
        assert_eq!(set_value_number(&mut g, b"B", 1), Found::OtherKind);
        assert_eq!(g.byte(NUMBERS), 0xfe, "another type's setter writes nothing");
    }

    #[test]
    fn location_globals_sit_between_the_numbers_and_the_strings() {
        // : param_1 + 0xe214 + index * 0x18, a hundred of them (ValLocation's 100
        // CScriptLocations) up to the strings.
        assert_eq!((LOCATIONS, LOCATION_SIZE, LOCATION_SLOTS), (0xe214, 0x18, 100));
        assert_eq!(LOCATIONS + LOCATION_SLOTS * LOCATION_SIZE, STRINGS);
        assert!(NUMBERS + 1000 <= LOCATIONS);
    }

    #[test]
    fn a_location_global_is_read_and_written_whole_by_its_own_slot() {
        let mut g = Image::default();
        g.add(b"K_Place_A", KIND_LOCATION, 0);
        g.add(b"K_Place_B", KIND_LOCATION, 3);
        g.add(b"K_Number", KIND_NUMBER, 3);
        g.add(b"K_Far", KIND_LOCATION, 100);
        let a = [1.5f32.to_bits(), (-2.0f32).to_bits(), 0.25f32.to_bits(), 1.0f32.to_bits(), 0, 0x8000_0000];
        // Nothing set yet: the zeros the save holds.
        assert_eq!(g.location(b"k_place_a"), Some([0; 6]));
        assert!(g.set_location(b"K_PLACE_A", a));
        assert_eq!(g.location(b"K_Place_A"), Some(a));
        assert_eq!(&g.bytes[LOCATIONS..LOCATIONS + 4], &1.5f32.to_le_bytes());
        // The word's own slot: index 3 is 3 * 0x18 on.
        assert!(g.set_location(b"K_Place_B", [7; 6]));
        assert_eq!(g.bytes[LOCATIONS + 3 * LOCATION_SIZE], 7);
        assert_eq!(g.location(b"K_Place_A"), Some(a), "another slot is left alone");
        // A missing name or another kind: the constructor's zeros read, nothing written.
        assert_eq!(g.location(b"Missing"), Some([0; 6]));
        assert_eq!(g.location(b"K_Number"), Some([0; 6]));
        assert!(!g.set_location(b"Missing", [9; 6]));
        assert!(!g.set_location(b"K_Number", [9; 6]));
        assert_eq!(g.bytes[NUMBERS + 3], 0);
        // An index the table has no room for: the game reads on past it; declined.
        assert_eq!(location_slot(&g, b"K_Far"), LocationSlot::PastTable);
        assert_eq!(g.location(b"K_Far"), None);
        assert_eq!(write_location(&g, b"K_Far", [1; 6]), None);
        assert_eq!(location_slot(&g, b"K_Number"), LocationSlot::OtherKind);
        assert_eq!(location_slot(&g, b"Missing"), LocationSlot::Missing);
    }

    /// "" finds the first empty slot from slot 0 (CompareNoCase of "" with an empty slot is
    /// equal): the getters then read that slot's word, 0, a boolean of index 0.
    #[test]
    fn an_empty_name_finds_an_empty_slot() {
        let mut g = Image::default();
        assert_eq!(find(&g, b""), Some(0));
        add(&mut g, b"B", KIND_BOOLEAN);
        set_bit(&mut g, BOOLEANS, 0, true);
        let empty = find(&g, b"").unwrap();
        assert_eq!(g.bytes[empty * ENTRY_SIZE], 0);
        assert_eq!(get_value_boolean(&g, b""), (Found::Index(0), 1));
        assert_eq!(name_arg(""), None, "the builtins decline it");
    }

    #[test]
    fn reset_clears_the_slots_counts_statistics_and_values() {
        let mut g = Image::default();
        add(&mut g, b"N", KIND_NUMBER);
        add(&mut g, b"S", KIND_STRING);
        add(&mut g, b"PR_CUSTOM_TEST", KIND_NUMBER);
        set_value_string(&mut g, b"S", b"x");
        set_value_number(&mut g, b"N", 3);
        set_value_number(&mut g, b"PR_CUSTOM_TEST", 99);
        g.set_dword(PROBES, 9);
        reset(&mut g);
        assert_eq!(g, Image::default());
    }

    #[test]
    fn extended_pr_globals_never_consume_vanilla_slots_even_when_1000_full() {
        let mut g = Image::default();
        // Saturate 100% of KOTOR II's retail KIND_NUMBER (1000) and KIND_BOOLEAN (900) budgets.
        for i in 0..1000 {
            assert!(add(&mut g, format!("V_NUM_{i}").as_bytes(), KIND_NUMBER).is_some());
            set_value_number(&mut g, format!("V_NUM_{i}").as_bytes(), (i % 251) as u8);
        }
        for i in 0..900 {
            assert!(add(&mut g, format!("V_BL_{i}").as_bytes(), KIND_BOOLEAN).is_some());
            set_value_boolean(&mut g, format!("V_BL_{i}").as_bytes(), (i % 2) as i32);
        }
        assert_eq!(g.counts(), [900, 1000, 0, 0]);
        // Non-PR overflow still obeys strict vanilla LIMITS!
        assert_eq!(add(&mut g, b"NON_PR_OVERFLOW", KIND_NUMBER), None);
        assert_eq!(add(&mut g, b"NON_PR_BOOL_OVF", KIND_BOOLEAN), None);

        // Register 300 PR_* KIND_NUMBER and 60 PR_* KIND_BOOLEAN globals past 1000/900!
        let mut seen_slots = std::collections::HashSet::new();
        for i in 0..300usize {
            let name = format!("PR_EXT_NUM_{i}");
            let slot = add(&mut g, name.as_bytes(), KIND_NUMBER).expect("PR_* number must never drop");
            assert!(slot >= EXTENDED_SLOT_BASE);
            assert!(seen_slots.insert(slot));
            let val = ((i as i16 - 100).clamp(-100, 100) as i8) as u8;
            assert!(matches!(set_value_number(&mut g, name.as_bytes(), val), Found::Index(_)));
            // Wrong-kind lookup returns OtherKind without mutating the entry!
            assert_eq!(set_value_boolean(&mut g, name.as_bytes(), 1), Found::OtherKind);
        }
        for i in 0..60usize {
            let name = format!("PR_EXT_BL_{i}");
            let slot = add(&mut g, name.as_bytes(), KIND_BOOLEAN).expect("PR_* bool must never drop");
            assert!(slot >= EXTENDED_SLOT_BASE);
            assert!(seen_slots.insert(slot));
            assert!(matches!(set_value_boolean(&mut g, name.as_bytes(), (i % 2) as i32), Found::Index(_)));
        }

        // Vanilla counts untouched; extended store holds all 360 entries; zero outside writes!
        assert_eq!(g.counts(), [900, 1000, 0, 0]);
        assert_eq!(g.extended_count(KIND_NUMBER), 300);
        assert_eq!(g.extended_count(KIND_BOOLEAN), 60);
        assert_eq!(g.outside, 0);

        // Verify case-insensitive reads, signed i8 sign-extension, and vanilla integrity.
        for i in 0..300usize {
            let lower = format!("pr_ext_num_{i}");
            let expected_i8 = (i as i16 - 100).clamp(-100, 100) as i8;
            assert_eq!(get_value_number(&g, lower.as_bytes()).1, expected_i8 as u8);
            assert_eq!(value(&g, lower.as_bytes(), Kind::Number), i32::from(expected_i8));
        }
        for i in 0..60usize {
            let lower = format!("pr_ext_bl_{i}");
            assert_eq!(get_value_boolean(&g, lower.as_bytes()).1, (i % 2) as i32);
        }
        assert_eq!(get_value_number(&g, b"V_NUM_999").1, (999 % 251) as u8);
        assert_eq!(get_value_boolean(&g, b"V_BL_899").1, 1);

        // clear_values zeroes extended values while preserving names/kinds.
        clear_values(&mut g);
        assert_eq!(get_value_number(&g, b"PR_EXT_NUM_0").1, 0);
        assert_eq!(get_value_boolean(&g, b"PR_EXT_BL_1").1, 0);
        assert!(find(&g, b"PR_EXT_NUM_0").is_some());
    }
}
