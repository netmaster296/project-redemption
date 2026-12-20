//! CResGFF's reading API as the game's loaders call it: GetList
//! GetListElement, ReadFieldBYTE and the rest, each returning a found flag and the caller's
//! default when the field isn't there. The loaders are written against `Reader`. `File`
//! answers it from a GFF file's bytes with the game's lookups and checks; legacy-hook's
//! gffview answers it from a live CResGFF's tables (the same layout: a loaded CResGFF points its
//! tables straight into the file).
//!
//! A struct is named by its index (what a CResStruct holds); a list by `ResList`.

/// Field types the readers check for.
pub const BYTE: u32 = 0;
pub const CHAR: u32 = 1;
pub const WORD: u32 = 2;
pub const SHORT: u32 = 3;
pub const DWORD: u32 = 4;
pub const INT: u32 = 5;
pub const DWORD64: u32 = 6;
pub const FLOAT: u32 = 8;
pub const STRING: u32 = 10;
pub const RESREF: u32 = 11;
pub const LOC_STRING: u32 = 12;
pub const VOID: u32 = 13;
pub const STRUCT: u32 = 14;
pub const LIST: u32 = 15;
pub const ORIENTATION: u32 = 16;
pub const VECTOR: u32 = 17;

/// GetFieldByLabel's "no such field"; GetElementType's, GetFieldCount's and GetFieldType's
/// "no such struct or field".
pub const NONE: u32 = u32::MAX;

/// A CResList: the index of the struct holding the list field, and the field's label
/// (strncpy'd, 16 bytes).
pub type ResList = [u8; 20];

/// The game's GFF reading API, with the outputs each call produces (values masked to their
/// width).
pub trait Reader {
    fn top_level(&self) -> Option<u32>;
    fn element_type(&self, s: u32) -> u32;
    fn field_count(&self, s: u32) -> u32;
    fn field_by_label(&self, s: u32, label: &[u8]) -> u32;
    fn field_type(&self, s: u32, label: Option<&[u8]>, index: u32) -> u32;
    fn struct_from_struct(&self, s: u32, label: &[u8]) -> Option<u32>;
    fn list(&self, s: u32, label: &[u8]) -> Option<ResList>;
    fn list_count(&self, list: &ResList) -> u32;
    fn list_element(&self, list: &ResList, index: u32) -> Option<u32>;
    /// (found, value) of ReadFieldBYTE ... ReadFieldINT for `kind`; FLOAT gives the bits.
    fn scalar(&self, kind: u32, s: u32, label: &[u8], default: u32) -> (u32, u32);
    fn dword64(&self, s: u32, label: &[u8], default: u64) -> (u32, u64);
    fn resref(&self, s: u32, label: &[u8], default: [u8; 16]) -> (u32, [u8; 16]);
    /// The text up to its NUL.
    fn string(&self, s: u32, label: &[u8], default: &[u8]) -> (u32, Vec<u8>);
    /// (found, strref, (language * 2 + gender, text)); not found gives an empty default.
    fn loc_string(&self, s: u32, label: &[u8]) -> (u32, u32, Vec<(u32, Vec<u8>)>);
    fn orientation(&self, s: u32, label: &[u8], default: [u8; 16]) -> (u32, [u8; 16]);
    fn vector(&self, s: u32, label: &[u8], default: [u8; 12]) -> (u32, [u8; 12]);
    /// (found, a zeroed `size`-byte buffer after the read copied into it).
    fn void(&self, s: u32, label: &[u8], size: u32) -> (u32, Vec<u8>);
}

/// A label as the game's callers pass one: NUL-terminated.
pub fn c_label(label: &[u8]) -> Vec<u8> {
    [label, &[0]].concat()
}

/// The value bits a reader of `kind` returns: the stored 4 bytes cut to the type's width.
pub fn width_mask(kind: u32) -> u32 {
    match kind {
        BYTE | CHAR => 0xff,
        WORD | SHORT => 0xffff,
        _ => u32::MAX,
    }
}

/// What an x87 load and store of a float does to it: a signalling NaN comes back quiet.
pub fn quiet(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

/// strncpy(key, label, 16) into a zeroed key, as GetFieldByLabel and GetList copy labels.
fn label_key(label: &[u8]) -> [u8; 16] {
    let mut key = [0u8; 16];
    for (k, &b) in key.iter_mut().zip(label.iter().take_while(|&&b| b != 0)) {
        *k = b;
    }
    key
}

/// The bytes CExoString's constructor (char*, len) keeps of a stored string: strncpy
/// of `len`, so up to a NUL, and nothing for a length below 1.
fn exo_text(bytes: &[u8]) -> Vec<u8> {
    bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())].to_vec()
}

/// Header fields: where each table is (offset, count or byte size).
const HEADER_SIZE: usize = 0x38;
const STRUCT_COUNT: usize = 0x0c;
const FIELD_COUNT: usize = 0x14;
const LABEL_COUNT: usize = 0x1c;
const FIELD_DATA_SIZE: usize = 0x24;
const FIELD_INDICES_SIZE: usize = 0x2c;
const LIST_INDICES_SIZE: usize = 0x34;

/// A GFF file read as CResGFF reads one: the tables CResGFF::OnResourceServiced
/// points into the file (a table with no entries is null), and every lookup and check of the
/// game's readers, with their 32-bit wrapping arithmetic, and none added. Where the game would
/// read outside the file (a malformed one), this reads zeros.
#[derive(Clone, Copy)]
pub struct File<'a> {
    bytes: &'a [u8],
    structs: Option<usize>,
    fields: Option<usize>,
    labels: Option<usize>,
    field_data: Option<usize>,
    field_indices: Option<usize>,
    list_indices: Option<usize>,
}

impl<'a> File<'a> {
    /// None when the file is shorter than a header.
    pub fn new(bytes: &'a [u8]) -> Option<File<'a>> {
        if bytes.len() < HEADER_SIZE {
            return None;
        }
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let table = |offset: usize| (word(offset + 4) != 0).then(|| word(offset) as usize);
        Some(File {
            bytes,
            structs: table(0x08),
            fields: table(0x10),
            labels: table(0x18),
            field_data: table(0x20),
            field_indices: table(0x28),
            list_indices: table(0x30),
        })
    }

    fn slice(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.bytes.get(at..at.checked_add(len)?)
    }

    fn rd(&self, at: usize) -> u32 {
        self.slice(at, 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
    }

    /// Bytes from `at`, zeros past the file's end.
    fn bytes_at<const N: usize>(&self, at: usize) -> [u8; N] {
        let mut out = [0u8; N];
        for (i, o) in out.iter_mut().enumerate() {
            *o = at.checked_add(i).and_then(|a| self.bytes.get(a)).copied().unwrap_or(0);
        }
        out
    }

    /// CResGFF::GetStruct: the struct's 12-byte entry.
    fn struct_entry(&self, s: u32) -> Option<usize> {
        let structs = self.structs?;
        (s < self.rd(STRUCT_COUNT)).then(|| structs.wrapping_add((s as usize).wrapping_mul(12)))
    }

    /// CResGFF::GetField(CResGFFStruct*, i): a struct of one field holds its
    /// index; of more, an offset into the field indices.
    fn entry_field(&self, entry: Option<usize>, i: u32) -> Option<usize> {
        let (entry, fields) = (entry?, self.fields?);
        let count = self.rd(entry + 8);
        if i >= count {
            return None;
        }
        let at = self.rd(entry + 4);
        let field = |index: u32| fields.wrapping_add((index as usize).wrapping_mul(12));
        if count == 1 {
            return (at < self.rd(FIELD_COUNT)).then(|| field(at));
        }
        let offset = at.wrapping_add(i.wrapping_mul(4));
        let indices = self.field_indices?;
        if offset.wrapping_add(4) > self.rd(FIELD_INDICES_SIZE) {
            return None;
        }
        Some(field(self.rd(indices.wrapping_add(offset as usize))))
    }

    fn entry_field_count(&self, entry: Option<usize>) -> u32 {
        entry.map_or(NONE, |e| self.rd(e + 8))
    }

    fn field(&self, s: u32, i: u32) -> Option<usize> {
        self.entry_field(self.struct_entry(s), i)
    }

    /// CResGFF::GetFieldByLabel: the first field whose 16-byte label equals `key`
    /// a field that can't be fetched, or whose label index is out of range, ends the search.
    fn field_index(&self, s: u32, key: &[u8; 16]) -> u32 {
        let Some(labels) = self.labels else { return NONE };
        let entry = self.struct_entry(s);
        for i in 0..self.entry_field_count(entry) {
            let Some(field) = self.entry_field(entry, i) else { return NONE };
            let label = self.rd(field + 4);
            if label >= self.rd(LABEL_COUNT) {
                return NONE;
            }
            if self.bytes_at::<16>(labels.wrapping_add((label as usize).wrapping_mul(16))) == *key {
                return i;
            }
        }
        NONE
    }

    /// GetDataField / GetDataLayoutList: where the field's data starts in
    /// its table, and the bytes the table has from there.
    fn section(&self, field: usize, table: Option<usize>, size_at: usize) -> Option<(usize, u32)> {
        let table = table?;
        let (size, at) = (self.rd(size_at), self.rd(field + 8));
        (at < size).then(|| (table.wrapping_add(at as usize), size - at))
    }

    /// GetField(s, GetFieldByLabel(s, label)), if it has type `kind`.
    fn typed(&self, s: u32, key: &[u8; 16], kind: u32) -> Option<usize> {
        self.field(s, self.field_index(s, key)).filter(|&field| self.rd(field) == kind)
    }

    /// The field's data, if it has type `kind` and at least `min` bytes of the table follow.
    fn data(&self, s: u32, key: &[u8; 16], kind: u32, min: u32) -> Option<(usize, u32)> {
        self.section(self.typed(s, key, kind)?, self.field_data, FIELD_DATA_SIZE).filter(|&(_, size)| size >= min)
    }

    /// Data stored as a 4-byte length, then the bytes, all within the table.
    fn sized(&self, s: u32, key: &[u8; 16], kind: u32) -> Option<(usize, u32)> {
        let (at, size) = self.data(s, key, kind, 4)?;
        let len = self.rd(at);
        (size >= len.wrapping_add(4)).then_some((at + 4, len))
    }

    /// The bytes of a stored string as CExoString's constructor keeps them.
    fn stored_text(&self, at: usize, len: u32) -> Vec<u8> {
        if (len as i32) < 1 {
            return Vec::new();
        }
        let end = at.saturating_add(len as usize).min(self.bytes.len());
        exo_text(self.bytes.get(at.min(end)..end).unwrap_or(&[]))
    }

    /// ReadFieldVOID's copy: (found, the stored bytes, at most `size`), the bytes it
    /// memcpys into the caller's buffer (Reader::void pads them to `size` with zeros).
    pub fn void_copied(&self, s: u32, label: &[u8], size: u32) -> (u32, Vec<u8>) {
        match self.sized(s, &label_key(label), VOID) {
            Some((at, len)) => (1, (0..len.min(size) as usize).map(|i| self.bytes.get(at.wrapping_add(i)).copied().unwrap_or(0)).collect()),
            None => (0, Vec::new()),
        }
    }

    /// The list field a CResList names, and its place in the list-indices table.
    fn list_block(&self, list: &ResList) -> Option<(usize, u32)> {
        let s = u32::from_le_bytes(list[..4].try_into().unwrap());
        let key: [u8; 16] = list[4..].try_into().unwrap();
        let field = self.typed(s, &label_key(&key), LIST)?;
        self.section(field, self.list_indices, LIST_INDICES_SIZE).filter(|&(_, size)| size >= 4)
    }
}

impl Reader for File<'_> {
    fn top_level(&self) -> Option<u32> {
        Some(0)
    }

    fn element_type(&self, s: u32) -> u32 {
        self.struct_entry(s).map_or(NONE, |e| self.rd(e))
    }

    fn field_count(&self, s: u32) -> u32 {
        self.entry_field_count(self.struct_entry(s))
    }

    fn field_by_label(&self, s: u32, label: &[u8]) -> u32 {
        self.field_index(s, &label_key(label))
    }

    fn field_type(&self, s: u32, label: Option<&[u8]>, index: u32) -> u32 {
        let index = label.map_or(index, |l| self.field_index(s, &label_key(l)));
        self.field(s, index).map_or(NONE, |f| self.rd(f))
    }

    fn struct_from_struct(&self, s: u32, label: &[u8]) -> Option<u32> {
        self.typed(s, &label_key(label), STRUCT).map(|f| self.rd(f + 8))
    }

    fn list(&self, s: u32, label: &[u8]) -> Option<ResList> {
        let key = label_key(label);
        let field = self.typed(s, &key, LIST)?;
        self.section(field, self.list_indices, LIST_INDICES_SIZE).filter(|&(_, size)| size >= 4)?;
        let mut list = [0u8; 20];
        list[..4].copy_from_slice(&s.to_le_bytes());
        list[4..].copy_from_slice(&key);
        Some(list)
    }

    fn list_count(&self, list: &ResList) -> u32 {
        self.list_block(list).map_or(0, |(at, _)| self.rd(at))
    }

    fn list_element(&self, list: &ResList, index: u32) -> Option<u32> {
        let (at, size) = self.list_block(list)?;
        if size < index.wrapping_mul(4).wrapping_add(8) || index >= self.rd(at) {
            return None;
        }
        let element = self.rd(at.wrapping_add((index.wrapping_add(1) as usize).wrapping_mul(4)));
        (element < self.rd(STRUCT_COUNT)).then_some(element)
    }

    fn scalar(&self, kind: u32, s: u32, label: &[u8], default: u32) -> (u32, u32) {
        let read = self.typed(s, &label_key(label), kind).map(|f| self.rd(f + 8));
        let (found, value) = read.map_or((0, default), |v| (1, v));
        (found, value & width_mask(kind))
    }

    fn dword64(&self, s: u32, label: &[u8], default: u64) -> (u32, u64) {
        self.data(s, &label_key(label), DWORD64, 8).map_or((0, default), |(at, _)| (1, u64::from_le_bytes(self.bytes_at::<8>(at))))
    }

    fn resref(&self, s: u32, label: &[u8], default: [u8; 16]) -> (u32, [u8; 16]) {
        let read = self.data(s, &label_key(label), RESREF, 1).and_then(|(at, size)| {
            let len = self.bytes_at::<1>(at)[0];
            (size > len as u32).then_some((at + 1, len))
        });
        match read {
            // CResRef's constructor (char*, BYTE len): the first min(len, 16) bytes.
            Some((at, len)) => {
                let mut name = self.bytes_at::<16>(at);
                name[(len as usize).min(16)..].fill(0);
                (1, name)
            }
            None => (0, default),
        }
    }

    fn string(&self, s: u32, label: &[u8], default: &[u8]) -> (u32, Vec<u8>) {
        match self.sized(s, &label_key(label), STRING) {
            Some((at, len)) => (1, self.stored_text(at, len)),
            None => (0, exo_text(default)),
        }
    }

    /// ReadFieldCExoLocString: a total size, the strref, a count, then per string its
    /// language * 2 + gender, length and text, walked without checks; only if they used up
    /// exactly the total size is the field found.
    fn loc_string(&self, s: u32, label: &[u8]) -> (u32, u32, Vec<(u32, Vec<u8>)>) {
        let read = (|| {
            let (at, size) = self.data(s, &label_key(label), LOC_STRING, 4)?;
            let total = self.rd(at);
            if size < total.wrapping_add(4) {
                return None;
            }
            let (strref, count) = (self.rd(at + 4), self.rd(at + 8));
            let mut p = at.wrapping_add(12);
            let mut left = total.wrapping_sub(8);
            let mut strings = Vec::new();
            for _ in 0..count {
                let (id, len) = (self.rd(p), self.rd(p.wrapping_add(4)));
                p = p.wrapping_add(8);
                strings.push((id, self.stored_text(p, len)));
                p = p.wrapping_add(len as usize);
                left = left.wrapping_sub(8).wrapping_sub(len);
            }
            (left == 0).then_some((strref, strings))
        })();
        match read {
            Some((strref, strings)) => (1, strref, strings),
            None => (0, NONE, Vec::new()),
        }
    }

    fn orientation(&self, s: u32, label: &[u8], default: [u8; 16]) -> (u32, [u8; 16]) {
        self.data(s, &label_key(label), ORIENTATION, 16).map_or((0, default), |(at, _)| (1, self.bytes_at::<16>(at)))
    }

    fn vector(&self, s: u32, label: &[u8], default: [u8; 12]) -> (u32, [u8; 12]) {
        self.data(s, &label_key(label), VECTOR, 12).map_or((0, default), |(at, _)| (1, self.bytes_at::<12>(at)))
    }

    fn void(&self, s: u32, label: &[u8], size: u32) -> (u32, Vec<u8>) {
        let mut buffer = vec![0u8; size as usize];
        match self.sized(s, &label_key(label), VOID) {
            Some((at, len)) => {
                let n = len.min(size) as usize;
                for (i, b) in buffer.iter_mut().take(n).enumerate() {
                    *b = self.bytes.get(at.wrapping_add(i)).copied().unwrap_or(0);
                }
                (1, buffer)
            }
            None => (0, buffer),
        }
    }
}

/// The reads loaders make, with the found flag as a bool and floats through the x87.
pub trait Reads: Reader {
    fn byte(&self, s: u32, label: &str, default: u8) -> (bool, u8) {
        let (f, v) = self.scalar(BYTE, s, label.as_bytes(), default as u32);
        (f != 0, v as u8)
    }
    fn char(&self, s: u32, label: &str, default: u8) -> (bool, u8) {
        let (f, v) = self.scalar(CHAR, s, label.as_bytes(), default as u32);
        (f != 0, v as u8)
    }
    fn word(&self, s: u32, label: &str, default: u16) -> (bool, u16) {
        let (f, v) = self.scalar(WORD, s, label.as_bytes(), default as u32);
        (f != 0, v as u16)
    }
    fn short(&self, s: u32, label: &str, default: u16) -> (bool, u16) {
        let (f, v) = self.scalar(SHORT, s, label.as_bytes(), default as u32);
        (f != 0, v as u16)
    }
    fn dword(&self, s: u32, label: &str, default: u32) -> (bool, u32) {
        let (f, v) = self.scalar(DWORD, s, label.as_bytes(), default);
        (f != 0, v)
    }
    fn int(&self, s: u32, label: &str, default: u32) -> (bool, u32) {
        let (f, v) = self.scalar(INT, s, label.as_bytes(), default);
        (f != 0, v)
    }
    fn float(&self, s: u32, label: &str, default: u32) -> (bool, u32) {
        let (f, v) = self.scalar(FLOAT, s, label.as_bytes(), quiet(default));
        (f != 0, quiet(v))
    }
    fn text(&self, s: u32, label: &str, default: &[u8]) -> (bool, Vec<u8>) {
        let (f, v) = self.string(s, label.as_bytes(), default);
        (f != 0, v)
    }
}

impl<R: Reader + ?Sized> Reads for R {}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_formats::gff::{Field, Gff, LocString, Struct, Value};

    fn field(label: &str, value: Value) -> Field {
        Field { label: label.to_string(), value }
    }

    fn file() -> Vec<u8> {
        let element = |n: u8| Struct { id: 7, fields: vec![field("N", Value::Byte(n))] };
        let root = Struct {
            id: u32::MAX,
            fields: vec![
                field("Tag", Value::String("WP_One".into())),
                field("Byte", Value::Byte(200)),
                field("Float", Value::Float(1.5)),
                field("Ref", Value::ResRef(tsl_formats::ResRef::new("abc"))),
                field("Name", Value::LocString(LocString { strref: Some(42), strings: vec![(0, "Hi".into()), (3, "Ho".into())] })),
                field("List", Value::List(vec![element(1), element(2)])),
                field("LongLabelOverSixt", Value::Int(-5)),
            ],
        };
        Gff { file_type: "UTW ".to_string(), root }.write()
    }

    #[test]
    fn reads_as_the_game() {
        let bytes = file();
        let f = File::new(&bytes).unwrap();
        assert_eq!(f.text(0, "Tag", b"x"), (true, b"WP_One".to_vec()));
        assert_eq!(f.text(0, "tag", b"x"), (false, b"x".to_vec()), "labels match case-sensitively");
        assert_eq!(f.byte(0, "Byte", 0), (true, 200));
        assert_eq!(f.dword(0, "Byte", 9), (false, 9), "a field of another type isn't found");
        assert_eq!(f.float(0, "Float", 0), (true, 1.5f32.to_bits()));
        assert_eq!(f.resref(0, b"Ref", [1; 16]).1[..4], *b"abc\0");
        assert_eq!(f.loc_string(0, b"Name"), (1, 42, vec![(0, b"Hi".to_vec()), (3, b"Ho".to_vec())]));
        let list = f.list(0, b"List").unwrap();
        assert_eq!(f.list_count(&list), 2);
        let second = f.list_element(&list, 1).unwrap();
        assert_eq!((f.element_type(second), f.byte(second, "N", 0)), (7, (true, 2)));
        assert_eq!(f.list_element(&list, 2), None);
        // Labels are cut at 16 characters, as strncpy copies them.
        assert_eq!(f.int(0, "LongLabelOverSixteen", 0), (true, (-5i32) as u32));
        assert_eq!(f.int(0, "LongLabelOverSix", 0), (true, (-5i32) as u32));
    }

    #[test]
    fn signalling_nans_come_back_quiet() {
        assert_eq!(quiet(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(quiet(0x7fc0_0001), 0x7fc0_0001);
        assert_eq!(quiet(0x7f80_0000), 0x7f80_0000);
    }
}
