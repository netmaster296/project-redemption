//! GFF V3.2, BioWare's generic tree of labelled fields. Creatures (.utc), items (.uti),
//! dialogues (.dlg), areas (.are/.git), module info (.ifo), GUIs and saved games all use it.

use crate::bytes::{Reader, slice};
use crate::{ResRef, Result, bad, text};

/// Deeper nesting than this is treated as a malformed (cyclic) file.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Gff {
    /// The four-character file type, such as "UTC " or "DLG ".
    pub file_type: String,
    pub root: Struct,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Struct {
    pub id: u32,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub label: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Byte(u8),
    Char(i8),
    Word(u16),
    Short(i16),
    Dword(u32),
    Int(i32),
    Dword64(u64),
    Int64(i64),
    Float(f32),
    Double(f64),
    String(String),
    ResRef(ResRef),
    LocString(LocString),
    Void(Vec<u8>),
    Struct(Box<Struct>),
    List(Vec<Struct>),
    /// Quaternion, as stored.
    Orientation([f32; 4]),
    Vector([f32; 3]),
    StrRef(u32),
}

/// A string that is either a talk-table reference, inline translations, or both.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocString {
    pub strref: Option<u32>,
    /// (language * 2 + gender, text)
    pub strings: Vec<(u32, String)>,
}

impl Gff {
    pub fn parse(data: &[u8]) -> Result<Gff> {
        let mut r = Reader::new(data);
        let file_type = text::decode(r.take(4)?);
        if r.take(4)? != b"V3.2" {
            return Err(bad("not a GFF V3.2 file"));
        }
        let mut section = || -> Result<(usize, usize)> { Ok((r.usize()?, r.usize()?)) };
        let sections = Sections {
            structs: section()?,
            fields: section()?,
            labels: section()?,
            field_data: section()?,
            field_indices: section()?,
            list_indices: section()?,
        };
        // Cap total expanded structs+fields proportionally to input size so a depth-64 DAG
        // cannot amplify a tiny file into 2^64 nodes.
        let budget = (data.len() / 12).max(1).saturating_mul(16).clamp(1024, 16_000_000);
        let tree = Tree { data, s: sections, remaining_nodes: std::cell::Cell::new(budget) };
        Ok(Gff { file_type, root: tree.read_struct(0, 0)? })
    }
}

impl Gff {
    /// The file's bytes, laid out as BioWare's writer does: depth first. Each struct gets its
    /// index and field-index block when it's reached, and a struct or list field's children
    /// are written, fields and all, before the parent's next field. Labels are shared, in order
    /// of first use.
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.write_struct(&self.root);

        let words = |rows: &[[u32; 3]]| -> Vec<u8> { rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect() };
        let sections = [
            (words(&w.structs), w.structs.len()),
            (words(&w.fields), w.fields.len()),
            (w.labels.concat(), w.labels.len()),
            (w.field_data.clone(), w.field_data.len()),
            (w.field_indices.clone(), w.field_indices.len()),
            (w.list_indices.clone(), w.list_indices.len()),
        ];
        let mut type_tag = text::encode(&self.file_type);
        type_tag.resize(4, b' ');
        let mut out = [&type_tag[..], b"V3.2"].concat();
        let mut offset = 8 + 6 * 8;
        for (bytes, count) in &sections {
            out.extend((offset as u32).to_le_bytes());
            out.extend((*count as u32).to_le_bytes());
            offset += bytes.len();
        }
        for (bytes, _) in sections {
            out.extend(bytes);
        }
        out
    }
}

#[derive(Default)]
struct Writer {
    structs: Vec<[u32; 3]>,
    fields: Vec<[u32; 3]>,
    labels: Vec<[u8; 16]>,
    label_index: std::collections::HashMap<String, u32>,
    field_data: Vec<u8>,
    field_indices: Vec<u8>,
    list_indices: Vec<u8>,
}

impl Writer {
    /// Writes `s` and everything under it; returns its index.
    fn write_struct(&mut self, s: &Struct) -> u32 {
        let index = self.structs.len();
        let count = s.fields.len();
        let indices_at = self.field_indices.len();
        if count > 1 {
            self.field_indices.resize(indices_at + count * 4, 0);
        }
        self.structs.push([s.id, if count > 1 { indices_at as u32 } else { u32::MAX }, count as u32]);
        for (k, field) in s.fields.iter().enumerate() {
            let id = self.fields.len();
            let label = self.label(&field.label);
            self.fields.push([field.value.kind(), label, 0]);
            self.fields[id][2] = self.value(&field.value);
            if count == 1 {
                self.structs[index][1] = id as u32;
            } else {
                self.field_indices[indices_at + k * 4..][..4].copy_from_slice(&(id as u32).to_le_bytes());
            }
        }
        index as u32
    }

    fn label(&mut self, label: &str) -> u32 {
        if let Some(&i) = self.label_index.get(label) {
            return i;
        }
        let mut raw = [0u8; 16];
        let bytes = text::encode(label);
        raw[..bytes.len().min(16)].copy_from_slice(&bytes[..bytes.len().min(16)]);
        let i = self.labels.len() as u32;
        self.labels.push(raw);
        self.label_index.insert(label.to_string(), i);
        i
    }

    /// The field's 4-byte value: the value itself, or where its data, struct or list went.
    /// CHAR and SHORT are sign-extended to 32 bits, as the game's own writer stores them (a
    /// -1 in a saved .git is ff ff ff ff); readers only look at the low bytes.
    fn value(&mut self, value: &Value) -> u32 {
        let data = |w: &mut Writer, bytes: &[u8]| -> u32 {
            let offset = w.field_data.len() as u32;
            w.field_data.extend_from_slice(bytes);
            offset
        };
        let sized = |bytes: Vec<u8>| [&(bytes.len() as u32).to_le_bytes()[..], &bytes].concat();
        match value {
            Value::Byte(v) => *v as u32,
            Value::Char(v) => *v as i32 as u32,
            Value::Word(v) => *v as u32,
            Value::Short(v) => *v as i32 as u32,
            Value::Dword(v) => *v,
            Value::Int(v) => *v as u32,
            Value::Float(v) => v.to_bits(),
            Value::Dword64(v) => data(self, &v.to_le_bytes()),
            Value::Int64(v) => data(self, &v.to_le_bytes()),
            Value::Double(v) => data(self, &v.to_le_bytes()),
            Value::String(s) => data(self, &sized(text::encode(s))),
            Value::ResRef(r) => {
                let name = text::encode(r.as_str());
                data(self, &[&[name.len() as u8][..], &name].concat())
            }
            Value::LocString(l) => {
                let mut body = Vec::new();
                body.extend(l.strref.unwrap_or(u32::MAX).to_le_bytes());
                body.extend((l.strings.len() as u32).to_le_bytes());
                for (id, s) in &l.strings {
                    body.extend(id.to_le_bytes());
                    body.extend(sized(text::encode(s)));
                }
                data(self, &sized(body))
            }
            Value::Void(bytes) => data(self, &sized(bytes.clone())),
            Value::Struct(s) => self.write_struct(s),
            Value::List(items) => {
                // The list's block is reserved first; nested lists come after it.
                let offset = self.list_indices.len();
                self.list_indices.extend((items.len() as u32).to_le_bytes());
                self.list_indices.resize(offset + 4 + items.len() * 4, 0);
                for (i, item) in items.iter().enumerate() {
                    let index = self.write_struct(item);
                    self.list_indices[offset + 4 + i * 4..][..4].copy_from_slice(&index.to_le_bytes());
                }
                offset as u32
            }
            Value::Orientation(q) => data(self, &q.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>()),
            Value::Vector(v) => data(self, &v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>()),
            Value::StrRef(s) => data(self, &[4u32.to_le_bytes(), s.to_le_bytes()].concat()),
        }
    }
}

impl Value {
    /// Any of the integer types, widened, for readers that want the number whatever width the
    /// field was stored with.
    pub fn as_int(&self) -> Option<i64> {
        match *self {
            Value::Byte(v) => Some(v.into()),
            Value::Char(v) => Some(v.into()),
            Value::Word(v) => Some(v.into()),
            Value::Short(v) => Some(v.into()),
            Value::Dword(v) => Some(v.into()),
            Value::Int(v) => Some(v.into()),
            Value::Dword64(v) => i64::try_from(v).ok(),
            Value::Int64(v) => Some(v),
            _ => None,
        }
    }

    /// The field type number in the file.
    fn kind(&self) -> u32 {
        match self {
            Value::Byte(_) => 0,
            Value::Char(_) => 1,
            Value::Word(_) => 2,
            Value::Short(_) => 3,
            Value::Dword(_) => 4,
            Value::Int(_) => 5,
            Value::Dword64(_) => 6,
            Value::Int64(_) => 7,
            Value::Float(_) => 8,
            Value::Double(_) => 9,
            Value::String(_) => 10,
            Value::ResRef(_) => 11,
            Value::LocString(_) => 12,
            Value::Void(_) => 13,
            Value::Struct(_) => 14,
            Value::List(_) => 15,
            Value::Orientation(_) => 16,
            Value::Vector(_) => 17,
            Value::StrRef(_) => 18,
        }
    }
}

impl Struct {
    pub fn get(&self, label: &str) -> Option<&Value> {
        self.fields.iter().find(|f| f.label == label).map(|f| &f.value)
    }

    pub fn get_mut(&mut self, label: &str) -> Option<&mut Value> {
        self.fields.iter_mut().find(|f| f.label == label).map(|f| &mut f.value)
    }

    /// Replaces the field's value, or adds the field at the end.
    pub fn set(&mut self, label: &str, value: Value) {
        match self.get_mut(label) {
            Some(slot) => *slot = value,
            None => self.fields.push(Field { label: label.to_string(), value }),
        }
    }
}

/// (offset, count) of each table; counts of the last three are byte sizes.
struct Sections {
    structs: (usize, usize),
    fields: (usize, usize),
    labels: (usize, usize),
    field_data: (usize, usize),
    field_indices: (usize, usize),
    list_indices: (usize, usize),
}

struct Tree<'a> {
    data: &'a [u8],
    s: Sections,
    remaining_nodes: std::cell::Cell<usize>,
}

impl Tree<'_> {
    fn consume_budget(&self) -> Result<()> {
        let rem = self.remaining_nodes.get();
        if rem == 0 {
            return Err(bad("GFF: too many expanded structs/fields (DAG blowup?)"));
        }
        self.remaining_nodes.set(rem - 1);
        Ok(())
    }

    fn read_struct(&self, index: usize, depth: usize) -> Result<Struct> {
        if depth > MAX_DEPTH {
            return Err(bad("GFF: structs nest too deeply (cycle?)"));
        }
        self.consume_budget()?;
        if index >= self.s.structs.1 {
            return Err(bad(format!("GFF: struct {index} of {}", self.s.structs.1)));
        }
        let struct_off = index
            .checked_mul(12)
            .and_then(|o| self.s.structs.0.checked_add(o))
            .ok_or_else(|| bad("GFF: struct offset overflow"))?;
        let mut r = Reader::at(self.data, struct_off);
        let id = r.u32()?;
        let data_or_offset = r.usize()?;
        let field_count = r.usize()?;
        let field_indices: Vec<usize> = match field_count {
            0 => Vec::new(),
            1 => vec![data_or_offset],
            n => {
                let bytes = n.checked_mul(4).ok_or_else(|| bad("GFF: field index count overflow"))?;
                let indices = self.section(self.s.field_indices, data_or_offset, bytes, "field indices")?;
                indices.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c) as usize).collect()
            }
        };
        let fields = field_indices.into_iter().map(|i| self.read_field(i, depth)).collect::<Result<_>>()?;
        Ok(Struct { id, fields })
    }

    fn read_field(&self, index: usize, depth: usize) -> Result<Field> {
        self.consume_budget()?;
        if index >= self.s.fields.1 {
            return Err(bad(format!("GFF: field {index} of {}", self.s.fields.1)));
        }
        let field_off = index
            .checked_mul(12)
            .and_then(|o| self.s.fields.0.checked_add(o))
            .ok_or_else(|| bad("GFF: field offset overflow"))?;
        let mut r = Reader::at(self.data, field_off);
        let kind = r.u32()?;
        let label_index = r.usize()?;
        let raw = r.array::<4>()?;
        let inline = u32::from_le_bytes(raw);

        if label_index >= self.s.labels.1 {
            return Err(bad(format!("GFF: label {label_index} of {}", self.s.labels.1)));
        }
        let label_off = label_index
            .checked_mul(16)
            .and_then(|o| self.s.labels.0.checked_add(o))
            .ok_or_else(|| bad("GFF: label offset overflow"))?;
        let label = slice(self.data, label_off, 16, "GFF label")?;
        let label = text::decode(&label[..label.iter().position(|&b| b == 0).unwrap_or(16)]);

        // Complex values live in the field-data block at `inline`.
        let at = |len: usize| self.section(self.s.field_data, inline as usize, len, "field data");
        let value = match kind {
            0 => Value::Byte(raw[0]),
            1 => Value::Char(raw[0] as i8),
            2 => Value::Word(u16::from_le_bytes([raw[0], raw[1]])),
            3 => Value::Short(i16::from_le_bytes([raw[0], raw[1]])),
            4 => Value::Dword(inline),
            5 => Value::Int(inline as i32),
            6 => Value::Dword64(Reader::new(at(8)?).u64()?),
            7 => Value::Int64(Reader::new(at(8)?).i64()?),
            8 => Value::Float(f32::from_le_bytes(raw)),
            9 => Value::Double(Reader::new(at(8)?).f64()?),
            10 => {
                let len = Reader::new(at(4)?).usize()?;
                let total = len.checked_add(4).ok_or_else(|| bad("GFF: string length overflow"))?;
                Value::String(text::decode(&at(total)?[4..]))
            }
            11 => {
                let len = at(1)?[0] as usize;
                Value::ResRef(ResRef::from_bytes(&at(1 + len)?[1..]))
            }
            12 => Value::LocString(self.read_loc_string(inline as usize)?),
            13 => {
                let len = Reader::new(at(4)?).usize()?;
                let total = len.checked_add(4).ok_or_else(|| bad("GFF: void length overflow"))?;
                Value::Void(at(total)?[4..].to_vec())
            }
            14 => Value::Struct(Box::new(self.read_struct(inline as usize, depth + 1)?)),
            15 => Value::List(self.read_list(inline as usize, depth + 1)?),
            16 => {
                let mut f = Reader::new(at(16)?);
                Value::Orientation([f.f32()?, f.f32()?, f.f32()?, f.f32()?])
            }
            17 => {
                let mut f = Reader::new(at(12)?);
                Value::Vector([f.f32()?, f.f32()?, f.f32()?])
            }
            18 => {
                let mut f = Reader::new(at(8)?);
                let _size = f.u32()?;
                Value::StrRef(f.u32()?)
            }
            other => return Err(bad(format!("GFF: field {label:?} has unknown type {other}"))),
        };
        Ok(Field { label, value })
    }

    fn read_loc_string(&self, offset: usize) -> Result<LocString> {
        let header = self.section(self.s.field_data, offset, 12, "CExoLocString")?;
        let mut h = Reader::new(header);
        let total = h.usize()?;
        let strref = h.u32()?;
        let count = h.usize()?;
        let body_off = offset.checked_add(4).ok_or_else(|| bad("GFF: CExoLocString offset overflow"))?;
        let body = self.section(self.s.field_data, body_off, total, "CExoLocString")?;
        let mut r = Reader::at(body, 8);
        let mut strings = Vec::with_capacity(count.min(body.len() / 8));
        for _ in 0..count {
            let id = r.u32()?;
            let len = r.usize()?;
            strings.push((id, text::decode(r.take(len)?)));
        }
        Ok(LocString { strref: (strref != u32::MAX).then_some(strref), strings })
    }

    fn read_list(&self, offset: usize, depth: usize) -> Result<Vec<Struct>> {
        let count = Reader::new(self.section(self.s.list_indices, offset, 4, "list")?).usize()?;
        let items_off = offset.checked_add(4).ok_or_else(|| bad("GFF: list offset overflow"))?;
        let bytes = count.checked_mul(4).ok_or_else(|| bad("GFF: list count overflow"))?;
        let indices = self.section(self.s.list_indices, items_off, bytes, "list")?;
        indices
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| self.read_struct(u32::from_le_bytes(*c) as usize, depth))
            .collect()
    }

    /// `len` bytes at `offset` within one of the byte-sized sections.
    fn section(&self, (start, size): (usize, usize), offset: usize, len: usize, what: &str) -> Result<&[u8]> {
        let in_section = offset.checked_add(len).is_some_and(|end| end <= size);
        if !in_section {
            return Err(bad(format!("GFF {what}: {len} bytes at {offset:#x} outside its {size:#x}-byte section")));
        }
        let abs = start.checked_add(offset).ok_or_else(|| bad(format!("GFF {what}: offset overflow")))?;
        slice(self.data, abs, len, what)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a GFF with a root struct holding a BYTE, a CExoString and a list of one struct.
    fn sample() -> Vec<u8> {
        let structs: Vec<[u32; 3]> = vec![[u32::MAX, 0, 3], [7, 3, 1]];
        let fields: Vec<[u32; 3]> = vec![[0, 0, 42], [10, 1, 0], [15, 2, 0], [5, 3, -5i32 as u32]];
        let labels = ["Gold", "Tag", "ItemList", "Count"];
        let field_data = [&3u32.to_le_bytes()[..], b"bob"].concat();
        let field_indices: Vec<u32> = vec![0, 1, 2];
        let list_indices: Vec<u32> = vec![1, 1];

        let mut sections: Vec<Vec<u8>> = vec![
            structs.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
            fields.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
            labels.iter().flat_map(|l| { let mut b = l.as_bytes().to_vec(); b.resize(16, 0); b }).collect(),
            field_data,
            field_indices.iter().flat_map(|v| v.to_le_bytes()).collect(),
            list_indices.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ];
        let counts = [structs.len(), fields.len(), labels.len(), sections[3].len(), sections[4].len(), sections[5].len()];
        let mut out = b"UTC V3.2".to_vec();
        let mut offset = 8 + 6 * 8;
        for (section, count) in sections.iter().zip(counts) {
            out.extend((offset as u32).to_le_bytes());
            out.extend((count as u32).to_le_bytes());
            offset += section.len();
        }
        for section in sections.iter_mut() {
            out.append(section);
        }
        out
    }

    #[test]
    fn parses_nested_tree() {
        let gff = Gff::parse(&sample()).unwrap();
        assert_eq!(gff.file_type, "UTC ");
        assert!(matches!(gff.root.get("Gold"), Some(Value::Byte(42))));
        assert!(matches!(gff.root.get("Tag"), Some(Value::String(s)) if s == "bob"));
        let Some(Value::List(items)) = gff.root.get("ItemList") else { panic!("no list") };
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 7);
        assert!(matches!(items[0].get("Count"), Some(Value::Int(-5))));
    }

    #[test]
    fn write_round_trips() {
        let gff = Gff::parse(&sample()).unwrap();
        let written = gff.write();
        assert_eq!(Gff::parse(&written).unwrap(), gff);
        // The sample is laid out as the writer lays files out.
        assert_eq!(written, sample());
    }

    #[test]
    fn small_signed_values_are_sign_extended() {
        let fields = vec![
            Field { label: "FuryDamageBonus".into(), value: Value::Char(-1) },
            Field { label: "Offset".into(), value: Value::Short(-2) },
        ];
        let gff = Gff { file_type: "UTC ".into(), root: Struct { id: u32::MAX, fields } };
        let written = gff.write();
        // Field records follow the 56-byte header and the one 12-byte struct; the value is
        // the third word of each.
        let value = |i: usize| u32::from_le_bytes(written[56 + 12 + i * 12 + 8..][..4].try_into().unwrap());
        assert_eq!((value(0), value(1)), (0xffff_ffff, 0xffff_fffe));
        assert_eq!(Gff::parse(&written).unwrap(), gff);
    }

    #[test]
    fn rejects_out_of_range_struct() {
        let mut data = sample();
        // Point the list at struct 9, which doesn't exist.
        let list_offset = data.len() - 4;
        data[list_offset..].copy_from_slice(&9u32.to_le_bytes());
        assert!(Gff::parse(&data).is_err());
    }

    #[test]
    fn rejects_dag_exponential_blowup() {
        // 32 structs where struct i has a list containing [i+1, i+1] -> 2^31 expansion despite depth <= 32.
        const LEVELS: usize = 32;
        let mut structs: Vec<[u32; 3]> = Vec::with_capacity(LEVELS);
        let mut fields: Vec<[u32; 3]> = Vec::with_capacity(LEVELS - 1);
        let mut list_indices: Vec<u32> = Vec::new();
        for i in 0..LEVELS - 1 {
            let list_off = (list_indices.len() * 4) as u32;
            list_indices.extend([2u32, (i + 1) as u32, (i + 1) as u32]);
            structs.push([i as u32, i as u32, 1]);
            fields.push([15, 0, list_off]);
        }
        structs.push([(LEVELS - 1) as u32, u32::MAX, 0]);
        let mut label = b"Children".to_vec();
        label.resize(16, 0);
        let sections: [Vec<u8>; 6] = [
            structs.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
            fields.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(),
            label,
            Vec::new(),
            Vec::new(),
            list_indices.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ];
        let counts = [structs.len(), fields.len(), 1, 0, 0, sections[5].len()];
        let mut out = b"GFF V3.2".to_vec();
        let mut offset = 8 + 6 * 8;
        for (sec, cnt) in sections.iter().zip(counts) {
            out.extend((offset as u32).to_le_bytes());
            out.extend((cnt as u32).to_le_bytes());
            offset += sec.len();
        }
        for sec in sections {
            out.extend(sec);
        }
        let err = Gff::parse(&out).unwrap_err().to_string();
        assert!(err.contains("DAG") || err.contains("too many"), "{err}");
    }

    #[test]
    fn rejects_string_length_overflow_without_panicking() {
        let mut data = sample();
        // Overwrite the CExoString length in field_data (starts right after 56 + 24 + 48 + 64 = 192)
        // with u32::MAX - 3 (would wrap 4 + len to 0 on 32-bit and panic on [4..]).
        let field_data_off = u32::from_le_bytes(data[8 + 3 * 8..][..4].try_into().unwrap()) as usize;
        data[field_data_off..field_data_off + 4].copy_from_slice(&(u32::MAX - 3).to_le_bytes());
        assert!(Gff::parse(&data).is_err());
    }
}
