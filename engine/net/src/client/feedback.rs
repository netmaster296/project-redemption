//! Major 0x12, ClientSideMessage: the guest's decoder of the CC messages, the mirror of
//! `cc::build`. No text rendering: the decoded value says what the host sent and nothing about
//! how the guest shows it.
//!
//! - **Kinds 5 and 6** read a long layout (two ids, bytes, five or three flags, two optional
//! BYTEs and an optional string). The writer sends them with whatever its buffer holds from
//! before (`cc.rs` calls that a header-only frame; the game's table sends both straight from
//! without `CreateWriteMessage`, like kind 0x18). So the layout is the client's own
//! and `encode` writes it directly.
//! - **The feedback kind (0xb)** reads by sub-kind alone. The writer sends an object id when the
//! data's first id is valid; the client reads one only for the sub-kinds listed in
//! [`read_feedback`]. A sub-kind not listed reads nothing past the WORD.
//! - **Sub-kinds 0x32, 0x33, 4 and 0x2f** (an item's name): the client reads a BOOL, then the
//! name if it is 1 and a class BYTE otherwise. The writer only has the first form.
//! - **Reads past the end** answer 0 and still move the position; the handler asks the overflow
//! test after most groups and gives up, which `consumed` reports as `Short`. [`read`] never
//! fails: the caller asks the reader.
//! - The handler never reads a kind 0, 0x18 or above 0x1b (the position stays 0).
//!
//! Flags are the BOOL's first byte (ReadBOOL consumes four and returns the first). Object ids are
//! as sent (bit 31 kept). Where the client sign-extends a BYTE the value is still
//! kept as the byte.

use super::read::ClientReader;
use crate::cc::{self, Cc, CcData, CcWorld};
use crate::ids::ClientId;
use crate::loc::LocWire;
use crate::write::{INVALID_OBJECT, Writer};

pub use crate::cc::MAJOR;

/// An item's name in a feedback message: the name itself, or the class BYTE the client looks the
/// name up from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemRef {
    Named(LocWire),
    Class(u8),
}

/// Kind 0xb's fields, in `CcData` terms: the sub-kind decides which slots are present.
/// `object` and `object2` are the data's first and second ids (sub-kinds 0xa0 to 0xa5 send the
/// second only), `ints[i]` its integer i, `strings[i]` its string i.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feedback {
    pub sub: u16,
    pub object: Option<ClientId>,
    pub object2: Option<ClientId>,
    pub ints: [Option<i32>; 4],
    pub float: Option<f32>,
    pub strings: [Option<Vec<u8>>; 3],
    /// Sub-kinds 0x32 and 0x33 (the item is the data's first id) and 4 and 0x2f (its second).
    pub item: Option<ItemRef>,
}

/// Kind 5: two ids, four BYTEs, five flags, then a BYTE if the fifth flag is 1, a BYTE if the
/// third BYTE is 0x10 or 0x11, a flag and a string if it is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind5 {
    pub objects: [ClientId; 2],
    pub bytes: [u8; 4],
    pub flags: [u8; 5],
    pub extra_a: Option<u8>,
    pub extra_b: Option<u8>,
    /// The string after its flag (None: the flag was 0).
    pub text: Option<Vec<u8>>,
}

/// Kind 6: two ids, three BYTEs, a WORD, a BYTE, three flags, then a BYTE if the third flag is 1,
/// a BYTE if the second BYTE is 0x10 or 0x11, a flag and a string if it is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kind6 {
    pub objects: [ClientId; 2],
    pub bytes: [u8; 3],
    pub word: u16,
    pub byte: u8,
    pub flags: [u8; 3],
    pub extra_a: Option<u8>,
    pub extra_b: Option<u8>,
    pub text: Option<Vec<u8>>,
}

/// A decoded CC message, one variant per kind the handler reads (named by kind: what each is
/// for is the callers' to find).
#[derive(Clone, Debug, PartialEq)]
pub enum ClientFeedback {
    /// Kind 0, 0x18 and above 0x1b: the handler reads nothing.
    Nothing { kind: u8 },
    K01 { object: ClientId, value: u32 },
    /// 15 optional WORDs (a flag, then the WORD if it is set).
    K02 { object: ClientId, words: [Option<u16>; 15] },
    /// As kind 2 with a second id, then the debug flag and its string.
    K03 { objects: [ClientId; 2], words: [Option<u16>; 15], log: Option<Vec<u8>> },
    K04 { objects: [ClientId; 2], value: u32 },
    K05(Kind5),
    K06(Kind6),
    K07 { bytes: [u8; 6], object: ClientId },
    /// `item`: the name, when the flag is set.
    K08 { objects: [ClientId; 2], value: u32, item: Option<LocWire>, values: [u32; 5] },
    K09 { objects: [ClientId; 2], value: u32, bytes: [u8; 3], flag: u8, byte: u8, last: u32 },
    K0a { object: ClientId, byte: u8 },
    /// The feedback message.
    K0b(Feedback),
    K0c { text: Vec<u8>, values: [u32; 3] },
    /// `extra`: the BYTE after the second flag, when it is 1.
    K0d { objects: [ClientId; 2], bytes: [u8; 3], flag: u8, extra: Option<u8> },
    K0e { object: ClientId, bytes: [u8; 2] },
    K0f { object: ClientId, words: Vec<u16> },
    K10 { objects: [ClientId; 2], flag: u8, words: [u16; 10] },
    K11 { objects: [ClientId; 2], bytes: [u8; 3] },
    K12 { objects: [ClientId; 2], value: u32, word: u16, values: [u32; 7], flags: [u8; 3] },
    K13 { objects: [ClientId; 2], words: [u16; 3] },
    K14 { values: [u32; 31] },
    K15 { values: [u32; 7] },
    K16 { values: [u32; 9] },
    /// Fourteen DWORDs in a loop, then seventeen.
    K17 { values: [u32; 31] },
    K19 { object: ClientId, values: [u32; 9] },
    K1a { object: ClientId, values: [u32; 17] },
    K1b { object: ClientId, value: u32 },
}

fn obj(r: &mut ClientReader) -> ClientId {
    ClientId(r.client_object())
}

fn objs(r: &mut ClientReader) -> [ClientId; 2] {
    [obj(r), obj(r)]
}

fn dwords<const N: usize>(r: &mut ClientReader) -> [u32; N] {
    std::array::from_fn(|_| r.dword())
}

fn bytes<const N: usize>(r: &mut ClientReader) -> [u8; N] {
    std::array::from_fn(|_| r.byte())
}

fn flag_string(r: &mut ClientReader) -> Option<Vec<u8>> {
    if r.boolean() != 0 { Some(r.exo_string()) } else { None }
}

fn optional_words(r: &mut ClientReader) -> [Option<u16>; 15] {
    std::array::from_fn(|_| if r.boolean() != 0 { Some(r.word()) } else { None })
}

/// Reads the body of a CC message of `kind` as does (the reader starts after the
/// three header bytes). A read past the end gives zeros and leaves the reader overflowed.
pub fn read(kind: u8, r: &mut ClientReader) -> ClientFeedback {
    use ClientFeedback::*;
    match kind {
        1 => K01 { object: obj(r), value: r.dword() },
        2 => K02 { object: obj(r), words: optional_words(r) },
        3 => {
            let objects = objs(r);
            let words = optional_words(r);
            K03 { objects, words, log: flag_string(r) }
        }
        4 => K04 { objects: objs(r), value: r.dword() },
        5 => {
            let mut k = Kind5 { objects: objs(r), ..Default::default() };
            k.bytes = bytes(r);
            k.flags = std::array::from_fn(|_| r.boolean() as u8);
            if k.flags[4] == 1 {
                k.extra_a = Some(r.byte());
            }
            if k.bytes[2] == 0x10 || k.bytes[2] == 0x11 {
                k.extra_b = Some(r.byte());
            }
            k.text = flag_string(r);
            K05(k)
        }
        6 => {
            let mut k = Kind6 { objects: objs(r), ..Default::default() };
            k.bytes = bytes(r);
            k.word = r.word();
            k.byte = r.byte();
            k.flags = std::array::from_fn(|_| r.boolean() as u8);
            if k.flags[2] == 1 {
                k.extra_a = Some(r.byte());
            }
            if k.bytes[2] == 0x10 || k.bytes[2] == 0x11 {
                k.extra_b = Some(r.byte());
            }
            k.text = flag_string(r);
            K06(k)
        }
        7 => {
            let b = bytes(r);
            K07 { bytes: b, object: obj(r) }
        }
        8 => {
            let objects = objs(r);
            let value = r.dword();
            let item = if r.boolean() != 0 { Some(r.loc()) } else { None };
            K08 { objects, value, item, values: dwords(r) }
        }
        9 => {
            let objects = objs(r);
            let value = r.dword();
            let b = bytes(r);
            let flag = r.boolean() as u8;
            let byte = r.byte();
            K09 { objects, value, bytes: b, flag, byte, last: r.dword() }
        }
        0xa => K0a { object: obj(r), byte: r.byte() },
        0xb => K0b(read_feedback(r)),
        0xc => {
            let text = r.exo_string();
            K0c { text, values: dwords(r) }
        }
        0xd => {
            let objects = objs(r);
            let b = bytes(r);
            let flag = r.boolean() as u8;
            let extra = if r.boolean() == 1 { Some(r.byte()) } else { None };
            K0d { objects, bytes: b, flag, extra }
        }
        0xe => K0e { object: obj(r), bytes: bytes(r) },
        0xf => {
            let object = obj(r);
            let n = r.byte();
            K0f { object, words: (0..n).map(|_| r.word()).collect() }
        }
        0x10 => {
            let objects = objs(r);
            let flag = r.boolean() as u8;
            K10 { objects, flag, words: std::array::from_fn(|_| r.word()) }
        }
        0x11 => K11 { objects: objs(r), bytes: bytes(r) },
        0x12 => {
            let objects = objs(r);
            let value = r.dword();
            let word = r.word();
            let values = dwords(r);
            K12 { objects, value, word, values, flags: std::array::from_fn(|_| r.boolean() as u8) }
        }
        0x13 => K13 { objects: objs(r), words: std::array::from_fn(|_| r.word()) },
        0x14 => K14 { values: dwords(r) },
        0x15 => K15 { values: dwords(r) },
        0x16 => K16 { values: dwords(r) },
        0x17 => K17 { values: dwords(r) },
        0x19 => K19 { object: obj(r), values: dwords(r) },
        0x1a => K1a { object: obj(r), values: dwords(r) },
        0x1b => K1b { object: obj(r), value: r.dword() },
        _ => Nothing { kind },
    }
}

/// The sub-kinds that read one id and nothing else.
const OBJECT_ONLY: &[u16] = &[
    0xd, 0x1f, 0x20, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2e, 0x30, 0x7d, 0x7e, 0x7f, 0x80,
    0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x90, 0x91, 0x92, 0xca, 0xe3,
];

/// Whether the client reads an object id first for this feedback sub-kind. The writer sends an id
/// whenever the data's first id is valid, so a sender that wants a frame the client reads whole
/// gives a valid id exactly for these.
pub fn feedback_reads_object(sub: u16) -> bool {
    matches!(sub, 0x5 | 0x5d | 0x97 | 0xe4 | 0x3e | 0x3f | 0x40 | 0x42..=0x46 | 0x8e | 0x5e | 0x4 | 0x2f)
        || OBJECT_ONLY.contains(&sub)
}

/// Kind 0xb: the WORD sub-kind, then by sub-kind (the byte table at, the jump table at
/// a sub-kind above 0xea, or one not listed, reads nothing more).
fn read_feedback(r: &mut ClientReader) -> Feedback {
    let sub = r.word();
    let mut f = Feedback { sub, ..Default::default() };
    let int = |r: &mut ClientReader| Some(r.dword() as i32);
    match sub {
        1 | 0x8f | 0x94 | 0x95 | 0xe9 | 0xea | 0xb6 | 0xb7 | 0xde => f.ints[0] = int(r),
        0x47 | 0x6c => {
            f.ints[0] = int(r);
            f.ints[1] = int(r);
        }
        0x5 | 0x5d | 0x97 | 0xe4 => {
            f.object = Some(obj(r));
            f.ints[0] = int(r);
        }
        0x3e | 0x42 | 0x43 | 0x46 => {
            f.object = Some(obj(r));
            f.ints[1] = int(r);
            f.ints[2] = int(r);
        }
        0x3f | 0x40 | 0x44 | 0x45 => {
            f.object = Some(obj(r));
            f.ints[1] = int(r);
        }
        0x8e => {
            f.object = Some(obj(r));
            f.ints[1] = int(r);
            f.ints[2] = int(r);
            f.float = Some(r.float());
        }
        0x5e => {
            f.object = Some(obj(r));
            f.strings[0] = Some(r.exo_string());
        }
        0xcc => f.strings[0] = Some(r.exo_string()),
        0xa0 => {
            f.object2 = Some(obj(r));
            f.strings[0] = Some(r.exo_string());
            f.strings[1] = Some(r.exo_string());
            f.ints[0] = int(r);
        }
        0xa1..=0xa5 => {
            f.object2 = Some(obj(r));
            f.strings[1] = Some(r.exo_string());
            f.ints[0] = int(r);
            f.ints[1] = int(r);
            if sub == 0xa3 {
                f.strings[2] = Some(r.exo_string());
                f.ints[2] = int(r);
                f.ints[3] = int(r);
            }
        }
        0x32 | 0x33 => f.item = Some(item(r)),
        0x4 | 0x2f => {
            f.object = Some(obj(r));
            f.item = Some(item(r));
        }
        _ if OBJECT_ONLY.contains(&sub) => f.object = Some(obj(r)),
        _ => {}
    }
    f
}

fn item(r: &mut ClientReader) -> ItemRef {
    if r.boolean() == 1 { ItemRef::Named(r.loc()) } else { ItemRef::Class(r.byte()) }
}

/// What a message decoded to and how far the reader went (the position after the handler).
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub message: ClientFeedback,
    pub consumed: u32,
}

/// A frame body the handler reads past the end of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Short;

/// Decodes the body of a CC message (the bytes after 'P', 0x12 and the kind).
pub fn decode(kind: u8, body: &[u8]) -> Result<Decoded, Short> {
    let mut r = ClientReader::new(body);
    let message = read(kind, &mut r);
    if r.overflowed() || r.wild() {
        return Err(Short);
    }
    Ok(Decoded { message, consumed: r.position() })
}

/// Decodes a whole frame ('P', 0x12, the kind, the body); None for another frame.
pub fn decode_frame(frame: &[u8]) -> Option<Result<Decoded, Short>> {
    (frame.len() >= 3 && frame[0] == b'P' && frame[1] == MAJOR).then(|| decode(frame[2], &frame[3..]))
}

// --- encoding: the other way, through the writer ---------------------------------------------

/// Item ids the encoding makes up for the names that have no id on the wire.
const ITEM_A: u32 = 0x0001_0001;
const ITEM_B: u32 = 0x0001_0002;

/// The world `cc::build` needs for a decoded message: the debug flag and the made-up items.
#[derive(Default)]
pub struct EncodeWorld {
    pub log: u32,
    pub items: Vec<(u32, LocWire)>,
}

impl CcWorld for EncodeWorld {
    fn combat_debug_log(&self) -> u32 {
        self.log
    }
    fn item_name(&self, id: u32) -> Option<LocWire> {
        self.items.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone())
    }
}

fn server(id: ClientId) -> u32 {
    id.server().raw()
}

fn set_int(v: &mut Vec<i32>, i: usize, x: i32) {
    if v.len() <= i {
        v.resize(i + 1, 0);
    }
    v[i] = x;
}

fn set_string(v: &mut Vec<Vec<u8>>, i: usize, x: &[u8]) {
    if v.len() <= i {
        v.resize(i + 1, Vec::new());
    }
    v[i] = x.to_vec();
}

fn optional(v: &mut Vec<i32>, words: &[Option<u16>]) {
    for (i, w) in words.iter().enumerate() {
        set_int(v, i, w.map_or(-1, i32::from));
    }
}

impl Feedback {
    fn to_cc(&self, world: &mut EncodeWorld) -> Option<CcData> {
        let mut d = CcData::default();
        set_int(&mut d.ints, 9, self.sub as i16 as i32);
        for (i, v) in self.ints.iter().enumerate() {
            if let Some(v) = v {
                set_int(&mut d.ints, i, *v);
            }
        }
        d.objects = vec![self.object.map_or(INVALID_OBJECT, server), self.object2.map_or(INVALID_OBJECT, server)];
        if let Some(f) = self.float {
            d.floats = vec![f];
        }
        for (i, s) in self.strings.iter().enumerate() {
            if let Some(s) = s {
                set_string(&mut d.strings, i, s);
            }
        }
        match &self.item {
            None => {}
            Some(ItemRef::Class(_)) => return None,
            Some(ItemRef::Named(name)) => {
                // The first id for 0x32 and 0x33, the second for 4 and 0x2f.
                let (slot, id) = if self.sub == 4 || self.sub == 0x2f { (1, ITEM_B) } else { (0, ITEM_A) };
                d.objects[slot] = id;
                world.items.push((id, name.clone()));
            }
        }
        Some(d)
    }
}

impl ClientFeedback {
    /// The kind byte (the frame's minor).
    pub fn kind(&self) -> u8 {
        use ClientFeedback::*;
        match self {
            Nothing { kind } => *kind,
            K01 { .. } => 1,
            K02 { .. } => 2,
            K03 { .. } => 3,
            K04 { .. } => 4,
            K05(_) => 5,
            K06(_) => 6,
            K07 { .. } => 7,
            K08 { .. } => 8,
            K09 { .. } => 9,
            K0a { .. } => 0xa,
            K0b(_) => 0xb,
            K0c { .. } => 0xc,
            K0d { .. } => 0xd,
            K0e { .. } => 0xe,
            K0f { .. } => 0xf,
            K10 { .. } => 0x10,
            K11 { .. } => 0x11,
            K12 { .. } => 0x12,
            K13 { .. } => 0x13,
            K14 { .. } => 0x14,
            K15 { .. } => 0x15,
            K16 { .. } => 0x16,
            K17 { .. } => 0x17,
            K19 { .. } => 0x19,
            K1a { .. } => 0x1a,
            K1b { .. } => 0x1b,
        }
    }

    /// The writer's inputs for this message (`cc::build`'s CSWCCMessageData and world); None for
    /// the kinds the writer cannot make (`Nothing`, 5 and 6, a class-form item name).
    pub fn to_cc(&self) -> Option<(u8, CcData, EncodeWorld)> {
        use ClientFeedback::*;
        let mut world = EncodeWorld::default();
        let mut d = CcData::default();
        let ids = |a: ClientId| server(a);
        match self {
            Nothing { .. } | K05(_) | K06(_) => return None,
            K01 { object, value } => {
                d.objects = vec![ids(*object)];
                set_int(&mut d.ints, 0, *value as i32);
            }
            K02 { object, words } => {
                d.objects = vec![ids(*object)];
                optional(&mut d.ints, words);
            }
            K03 { objects, words, log } => {
                d.objects = objects.map(ids).to_vec();
                optional(&mut d.ints, words);
                if let Some(text) = log {
                    world.log = 1;
                    d.strings = vec![text.clone()];
                }
            }
            K04 { objects, value } => {
                d.objects = objects.map(ids).to_vec();
                set_int(&mut d.ints, 0, *value as i32);
            }
            K07 { bytes, object } => {
                for (i, b) in bytes.iter().enumerate() {
                    set_int(&mut d.ints, i, *b as i32);
                }
                set_int(&mut d.ints, 6, ids(*object) as i32);
            }
            K08 { objects, value, item, values } => {
                let item_id = match item {
                    Some(name) => {
                        world.items.push((ITEM_A, name.clone()));
                        ITEM_A
                    }
                    None => INVALID_OBJECT,
                };
                d.objects = vec![ids(objects[0]), item_id, ids(objects[1])];
                set_int(&mut d.ints, 0, *value as i32);
                for (i, v) in values.iter().enumerate() {
                    set_int(&mut d.ints, i + 1, *v as i32);
                }
            }
            K09 { objects, value, bytes, flag, byte, last } => {
                d.objects = objects.map(ids).to_vec();
                set_int(&mut d.ints, 0, *value as i32);
                for (i, b) in bytes.iter().enumerate() {
                    set_int(&mut d.ints, i + 1, *b as i32);
                }
                set_int(&mut d.ints, 4, *flag as i32);
                set_int(&mut d.ints, 5, *byte as i32);
                set_int(&mut d.ints, 6, *last as i32);
            }
            K0a { object, byte } => {
                d.objects = vec![ids(*object)];
                set_int(&mut d.ints, 0, *byte as i32);
            }
            K0b(f) => d = f.to_cc(&mut world)?,
            K0c { text, values } => {
                d.strings = vec![text.clone()];
                for (i, v) in values.iter().enumerate() {
                    set_int(&mut d.ints, i, *v as i32);
                }
            }
            K0d { objects, bytes, flag, extra } => {
                d.objects = objects.map(ids).to_vec();
                for (i, b) in bytes.iter().enumerate() {
                    set_int(&mut d.ints, i, *b as i32);
                }
                set_int(&mut d.ints, 3, *flag as i32);
                set_int(&mut d.ints, 4, extra.map_or(0, i32::from));
            }
            K0e { object, bytes } => {
                d.objects = vec![ids(*object)];
                for (i, b) in bytes.iter().enumerate() {
                    set_int(&mut d.ints, i, *b as i32);
                }
            }
            K0f { object, words } => {
                d.objects = vec![ids(*object)];
                set_int(&mut d.ints, 0, words.len() as i32);
                for (i, w) in words.iter().enumerate() {
                    set_int(&mut d.ints, i + 1, *w as i32);
                }
            }
            K10 { objects, flag, words } => {
                d.objects = objects.map(ids).to_vec();
                set_int(&mut d.ints, 0, *flag as i32);
                for (i, w) in words.iter().enumerate() {
                    set_int(&mut d.ints, i + 1, *w as i32);
                }
            }
            K11 { objects, bytes } => {
                d.objects = objects.map(ids).to_vec();
                for (i, b) in bytes.iter().enumerate() {
                    set_int(&mut d.ints, i, *b as i32);
                }
            }
            K12 { objects, value, word, values, flags } => {
                d.objects = objects.map(ids).to_vec();
                set_int(&mut d.ints, 0, *value as i32);
                set_int(&mut d.ints, 1, *word as i32);
                for (i, v) in values.iter().enumerate() {
                    set_int(&mut d.ints, i + 2, *v as i32);
                }
                for (i, v) in flags.iter().enumerate() {
                    set_int(&mut d.ints, i + 9, *v as i32);
                }
            }
            K13 { objects, words } => {
                d.objects = objects.map(ids).to_vec();
                for (i, w) in words.iter().enumerate() {
                    set_int(&mut d.ints, i, *w as i32);
                }
            }
            K14 { values } | K17 { values } => values.iter().enumerate().for_each(|(i, v)| set_int(&mut d.ints, i, *v as i32)),
            K15 { values } => values.iter().enumerate().for_each(|(i, v)| set_int(&mut d.ints, i, *v as i32)),
            K16 { values } => values.iter().enumerate().for_each(|(i, v)| set_int(&mut d.ints, i, *v as i32)),
            K19 { object, values } => {
                d.objects = vec![ids(*object)];
                values.iter().enumerate().for_each(|(i, v)| set_int(&mut d.ints, i, *v as i32));
            }
            K1a { object, values } => {
                d.objects = vec![ids(*object)];
                values.iter().enumerate().for_each(|(i, v)| set_int(&mut d.ints, i, *v as i32));
            }
            K1b { object, value } => {
                d.objects = vec![ids(*object)];
                set_int(&mut d.ints, 0, *value as i32);
            }
        }
        Some((self.kind(), d, world))
    }

    /// The frame the host's writer sends for this message: `cc::build`'s, or for kinds 5 and 6
    /// the client's layout written directly. None where there is no such frame (`Nothing`, a
    /// class-form item name, and kind 0x11 with its last BYTE 0, which the writer does not send).
    pub fn encode(&self) -> Option<Vec<u8>> {
        match self {
            ClientFeedback::K05(k) => {
                let mut w = Writer::new();
                k.objects.iter().for_each(|o| w.object_id(server(*o)));
                k.bytes.iter().for_each(|b| w.byte(*b));
                k.flags.iter().for_each(|f| w.boolean(*f as u32));
                if let Some(b) = k.extra_a {
                    w.byte(b);
                }
                if let Some(b) = k.extra_b {
                    w.byte(b);
                }
                write_flag_string(&mut w, &k.text);
                Some(w.finish(MAJOR, 5))
            }
            ClientFeedback::K06(k) => {
                let mut w = Writer::new();
                k.objects.iter().for_each(|o| w.object_id(server(*o)));
                k.bytes.iter().for_each(|b| w.byte(*b));
                w.word(k.word);
                w.byte(k.byte);
                k.flags.iter().for_each(|f| w.boolean(*f as u32));
                if let Some(b) = k.extra_a {
                    w.byte(b);
                }
                if let Some(b) = k.extra_b {
                    w.byte(b);
                }
                write_flag_string(&mut w, &k.text);
                Some(w.finish(MAJOR, 6))
            }
            _ => {
                let (kind, data, world) = self.to_cc()?;
                match cc::build(kind, Some(&data), &world) {
                    Cc::Send(frame) => Some(frame),
                    _ => None,
                }
            }
        }
    }
}

fn write_flag_string(w: &mut Writer, text: &Option<Vec<u8>>) {
    match text {
        Some(t) => {
            w.boolean(1);
            w.exo_string(t);
        }
        None => w.boolean(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut f = vec![b'P', MAJOR, kind];
        f.extend_from_slice(body);
        f
    }

    #[test]
    fn kinds_without_a_case_read_nothing() {
        for kind in [0u8, 0x18, 0x1c, 0xff] {
            let d = decode(kind, &[1, 2, 3]).unwrap();
            assert_eq!(d.message, ClientFeedback::Nothing { kind });
            assert_eq!(d.consumed, 0);
        }
    }

    #[test]
    fn a_header_only_frame_of_kinds_5_and_6_is_short() {
        // A header-only frame (what cc::build used to send for them): the client reads two ids and gives up.
        assert_eq!(decode(5, &[]), Err(Short));
        assert_eq!(decode(6, &[]), Err(Short));
    }

    #[test]
    fn feedback_reads_by_sub_kind_alone() {
        // Sub-kind 1: a DWORD, no id.
        let d = decode(0xb, &[1, 0, 9, 0, 0, 0]).unwrap();
        let ClientFeedback::K0b(f) = d.message else { panic!() };
        assert_eq!((f.sub, f.object, f.ints[0]), (1, None, Some(9)));
        // A sub-kind in the default group: nothing more, even with bytes left.
        let d = decode(0xb, &[0x34, 0, 1, 2, 3, 4]).unwrap();
        assert_eq!(d.consumed, 2);
        // The item name's class form.
        let d = decode(0xb, &[0x32, 0, 0, 0, 0, 0, 7]).unwrap();
        let ClientFeedback::K0b(f) = d.message else { panic!() };
        assert_eq!(f.item, Some(ItemRef::Class(7)));
        assert_eq!(d.consumed, 7);
        assert_eq!(ClientFeedback::K0b(f).encode(), None);
    }

    #[test]
    fn kinds_5_and_6_round_trip_through_their_own_layout() {
        let k5 = ClientFeedback::K05(Kind5 {
            objects: [ClientId(0x8000_0001), ClientId(0x8000_0002)],
            bytes: [1, 2, 0x10, 4],
            flags: [0, 1, 0, 1, 1],
            extra_a: Some(9),
            extra_b: Some(8),
            text: Some(b"abc".to_vec()),
        });
        let f = k5.encode().unwrap();
        assert_eq!(decode_frame(&f).unwrap().unwrap().message, k5);
        let k6 = ClientFeedback::K06(Kind6 {
            objects: [ClientId(0x8000_0001), ClientId::INVALID],
            bytes: [1, 3, 0x11],
            word: 700,
            byte: 5,
            flags: [1, 0, 1],
            extra_a: Some(2),
            extra_b: Some(3),
            text: None,
        });
        let f = k6.encode().unwrap();
        assert_eq!(decode_frame(&f).unwrap().unwrap().message, k6);
        assert_eq!(frame(5, &[]).len(), 3);
    }
}
