//! The fixed fields are given as values in the order of the tables below (CSWSArea offsets and
//! widths, as the writer reads them), so the standalone engine fills the same slots.

use crate::loc::LocWire;
use crate::write::Writer;

pub const MAJOR: u8 = 4;
pub const CLIENT_AREA: u8 = 1;

/// A field's width on the wire. Values are handed as u32 (a BYTE's low 8 bits, a FLOAT's bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum W {
    Byte,
    Dword,
    Bool,
    Float,
}

use W::{Bool, Byte, Dword, Float};

/// After the resref at + 0xbc: the lighting and fog block.
pub const AREA_FIELDS_1: &[(usize, W)] = &[
    (0x258, Byte),
    (0x68, Dword),
    (0x6c, Dword),
    (0x7c, Byte),
    (0x70, Dword),
    (0x74, Float),
    (0x78, Float),
    (0x80, Bool),
    (0x84, Dword),
    (0x88, Dword),
    (0x98, Byte),
    (0x8c, Dword),
    (0x90, Float),
    (0x94, Float),
    (0x9c, Bool),
    (0xa0, Byte),
    (0xa4, Byte),
    (0xac, Dword),
    (0xb0, Byte),
    (0xb4, Byte),
];

/// CSWSAmbientSound::PackIntoMessage, of the area's + 0x22c.
pub const AMBIENT_FIELDS: &[(usize, W)] = &[
    (0x4, Bool),
    (0x14, Bool),
    (0x1c, Bool),
    (0x8, Dword),
    (0xc, Dword),
    (0x10, Dword),
    (0x18, Dword),
    (0x20, Dword),
    (0x24, Dword),
    (0x28, Byte),
    (0x29, Byte),
];

/// The module's time, CSWSModule offsets.
pub const MODULE_TIME_FIELDS: &[(usize, W)] = &[
    (0x1dc, Byte),
    (0x1d8, Dword),
    (0x1d4, Byte),
    (0x1d0, Byte),
    (0x1cc, Byte),
    (0x1c8, Dword),
    (0x1c1, Byte),
    (0x1c2, Byte),
];

/// After the resref at + 0xf0.
pub const AREA_FIELDS_2: &[(usize, W)] = &[
    (0xd8, Float),
    (0xdc, Float),
    (0xd0, Dword),
    (0xcc, Dword),
    (0xd4, Dword),
    (0xe0, Float),
    (0xe4, Float),
    (0xe8, Float),
    (0xec, Float),
    (0xaa, Byte),
    (0xab, Byte),
];

/// CSWSSoundObject::PackIntoMessage after the object id; then its position (three FLOATs at
/// + 0x94), WORD the resref count (+ 0x2a0) and the resrefs (+ 0x29c, 16 bytes each).
pub const SOUND_FIELDS: &[(usize, W)] = &[
    (0x268, Bool),
    (0x26c, Bool),
    (0x270, Bool),
    (0x274, Byte),
    (0x278, Byte),
    (0x27c, Byte),
    (0x280, Float),
    (0x288, Float),
    (0x284, Dword),
    (0x28c, Byte),
    (0x2a8, Dword),
    (0x2ac, Dword),
    (0x2b0, Float),
    (0x2b4, Float),
    (0x2b8, Bool),
    (0x2bc, Bool),
    (0x290, Bool),
    (0x294, Float),
    (0x298, Float),
];

/// One of the area's + 0x290 list: three strings, a BOOL and a resref.
pub type Entry2a0 = (Vec<u8>, u32, Vec<u8>, Vec<u8>, [u8; 16]);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sound {
    pub id: u32,
    /// SOUND_FIELDS' values.
    pub fields: Vec<u32>,
    pub position: [u32; 3],
    pub resrefs: Vec<[u8; 16]>,
}

/// A waypoint with a map note (+ 0x268 set): id, position, BOOL + 0x26c, the note (+ 0x270).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapNote {
    pub id: u32,
    pub position: [u32; 3],
    pub enabled: u32,
    pub text: LocWire,
}

/// A map pin from the player creature's NW_MAP_PIN_* script variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapPin {
    pub index: u32,
    pub text: Vec<u8>,
    pub position: [u32; 3],
}

/// A placeable: id, DWORD + 0x270, position, and for the second list its + 0xa0 vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeable {
    pub id: u32,
    pub appearance: u32,
    pub position: [u32; 3],
    pub orientation: [u32; 3],
}

/// What PackAreaIntoMessage writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    /// + 0x124 (as an object id), + 0x110, + 0x154.
    pub id: u32,
    pub resref: [u8; 16],
    pub name: LocWire,
    /// The three DWORDs ClientArea passes: the module's + 0x58 object's floats at + 0x10,
    /// + 0x14, + 0x18, truncated (`ftol`; see `ftol`).
    pub origin: [u32; 3],
    /// + 4, + 0xb8, then the resref at + 0xbc.
    pub dword_004: u32,
    pub dword_0b8: u32,
    pub resref_0bc: [u8; 16],
    pub fields_1: Vec<u32>,
    pub ambient: Vec<u32>,
    pub module_time: Vec<u32>,
    pub resref_0f0: [u8; 16],
    pub fields_2: Vec<u32>,
    /// + 0x244 when it isn't 0xff (then BOOL 1), else + 0x230 and BOOL + 0x234.
    pub byte_244: u8,
    pub byte_230: u8,
    pub bool_234: u32,
    pub byte_0a8: u8,
    pub float_100: u32,
    /// + 0x28c entries of { CExoString + 0x280[i], DWORD + 0x284[i], FLOAT + 0x288[i] }.
    pub list_280: Vec<(Vec<u8>, u32, u32)>,
    /// The + 0x290 entries of { CExoString at + 0x2a0[i], BOOL at + 0x2ac[i], CExoStrings at
    /// + 0x2b8[i] and at + 0x2c4[i], CResRef at + 0x2d0[i] }.
    pub list_2a0: Vec<Entry2a0>,
    /// The module's *(+ 0x238) + 0x10, the area's + 8 and + 0xc.
    pub dwords_end: [u32; 3],
    pub map_notes: Vec<MapNote>,
    pub map_pins: Vec<MapPin>,
    pub sounds: Vec<Sound>,
    /// The placeables whose light is on (CSWSPlaceable::GetLightIsOn), then those with
    /// + 0x3f0 == 1.
    pub lights: Vec<Placeable>,
    pub placeables_3f0: Vec<Placeable>,
}

fn field(w: &mut Writer, width: W, v: u32) {
    match width {
        Byte => w.byte(v as u8),
        Dword | Bool => w.dword(v),
        Float => w.dword(crate::write::x87_round_trip(v)),
    }
}

fn fields(w: &mut Writer, table: &[(usize, W)], values: &[u32]) {
    for (i, &(_, width)) in table.iter().enumerate() {
        field(w, width, values.get(i).copied().unwrap_or(0));
    }
}

fn x87_vector(w: &mut Writer, v: [u32; 3]) {
    v.iter().for_each(|&b| w.dword(crate::write::x87_round_trip(b)));
}

/// PackAreaIntoMessage's part of the frame.
pub fn pack(w: &mut Writer, a: &Area) {
    w.object_id(a.id);
    w.resref(&a.resref, 16);
    w.loc(&a.name);
    a.origin.iter().for_each(|&v| w.dword(v));
    w.dword(a.dword_004);
    w.dword(a.dword_0b8);
    w.resref(&a.resref_0bc, 16);
    fields(w, AREA_FIELDS_1, &a.fields_1);
    fields(w, AMBIENT_FIELDS, &a.ambient);
    fields(w, MODULE_TIME_FIELDS, &a.module_time);
    w.resref(&a.resref_0f0, 16);
    fields(w, AREA_FIELDS_2, &a.fields_2);
    if a.byte_244 == 0xff {
        w.byte(a.byte_230);
        w.boolean(a.bool_234);
    } else {
        w.byte(a.byte_244);
        w.boolean(1);
    }
    w.byte(a.byte_0a8);
    field(w, Float, a.float_100);
    w.dword(a.list_280.len() as u32);
    for (s, d, f) in &a.list_280 {
        w.exo_string(s);
        w.dword(*d);
        field(w, Float, *f);
    }
    w.dword(a.list_2a0.len() as u32);
    for (s1, b, s2, s3, r) in &a.list_2a0 {
        w.exo_string(s1);
        w.boolean(*b);
        w.exo_string(s2);
        w.exo_string(s3);
        w.resref(r, 16);
    }
    a.dwords_end.iter().for_each(|&v| w.dword(v));
    w.dword(a.map_notes.len() as u32);
    for n in &a.map_notes {
        w.object_id(n.id);
        x87_vector(w, n.position);
        w.boolean(n.enabled);
        w.loc(&n.text);
    }
    w.dword(a.map_pins.len() as u32);
    for p in &a.map_pins {
        w.dword(p.index);
        w.exo_string(&p.text);
        x87_vector(w, p.position);
    }
    w.word(a.sounds.len() as u16);
    for s in &a.sounds {
        w.object_id(s.id);
        fields(w, SOUND_FIELDS, &s.fields);
        x87_vector(w, s.position);
        w.word(s.resrefs.len() as u16);
        s.resrefs.iter().for_each(|r| w.resref(r, 16));
    }
    w.word(a.lights.len() as u16);
    for p in &a.lights {
        w.object_id(p.id);
        w.dword(p.appearance);
        x87_vector(w, p.position);
    }
    w.word(a.placeables_3f0.len() as u16);
    for p in &a.placeables_3f0 {
        w.object_id(p.id);
        w.dword(p.appearance);
        x87_vector(w, p.position);
        x87_vector(w, p.orientation);
    }
}

/// ClientArea's frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientArea {
    pub load_screen: u8,
    /// x, y, z as passed (their bits).
    pub position: [u32; 3],
    /// `facing(orientation)`.
    pub facing: u32,
    pub flag: u32,
    pub area: Area,
}

pub fn client_area(c: &ClientArea) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(c.load_screen);
    x87_vector(&mut w, c.position);
    w.dword(c.facing);
    w.boolean(c.flag);
    pack(&mut w, &c.area);
    w.finish(MAJOR, CLIENT_AREA)
}

/// The facing ClientArea sends: atan2 of the orientation's y and x in double, as a float.
pub fn facing(x: f32, y: f32) -> u32 {
    ((y as f64).atan2(x as f64) as f32).to_bits()
}

/// The CRT's `_ftol2` as the game uses it (the low DWORD of the truncated 64-bit result): out
/// of range and NaN give the integer indefinite 0x8000000000000000, whose low DWORD is 0.
pub fn ftol(v: f32) -> u32 {
    let v = v as f64;
    const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
    if v.is_nan() || v >= LIMIT || v < -LIMIT {
        0
    } else {
        v as i64 as u32
    }
}

/// The load screen BYTE and the player's transition value (CSWSPlayer + 0x14) through
/// ClientArea's SetAreaTransitionBMP calls: -1 or 1 takes the area's load screen (its WORD at
/// 0x24c), a value of the loadscreens 2DA's row count or more becomes 0, and 0 is a random
/// row: `Random`, which is `rand` over the rows from 2 that match a 2DA column, else
/// `rand % (rows - 2) + 2`, or 0 without such rows. The value is -1 afterwards either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadScreen {
    Fixed(u8),
    Random { rows: i32 },
}

pub fn load_screen(current: i32, area_load_screen: u16, rows: i32) -> LoadScreen {
    let mut v = current;
    if v == -1 || v == 1 {
        v = area_load_screen as i32;
    }
    if v >= rows {
        v = 0;
    }
    if v == 0 { LoadScreen::Random { rows } } else { LoadScreen::Fixed(v as u8) }
}

/// Whether a load screen BYTE is one the random choice can give.
pub fn random_load_screen_possible(byte: u8, rows: i32) -> bool {
    if rows > 2 { (2..rows).contains(&(byte as i32)) } else { byte == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_screen_rules() {
        assert_eq!(load_screen(-1, 76, 100), LoadScreen::Fixed(76));
        assert_eq!(load_screen(1, 0, 100), LoadScreen::Random { rows: 100 });
        assert_eq!(load_screen(150, 76, 100), LoadScreen::Random { rows: 100 });
        assert_eq!(load_screen(5, 76, 100), LoadScreen::Fixed(5));
        assert_eq!(load_screen(-5, 76, 100), LoadScreen::Fixed(0xfb));
        assert!(random_load_screen_possible(2, 3) && !random_load_screen_possible(3, 3) && random_load_screen_possible(0, 2));
    }

    #[test]
    fn ftol_truncates_like_the_crt() {
        assert_eq!(ftol(172.9), 172);
        assert_eq!(ftol(-1.5), u32::MAX);
        assert_eq!(ftol(f32::NAN), 0);
        assert_eq!(ftol(3.0e9), 3_000_000_000);
        assert_eq!(ftol(1.0e19), 0);
    }
}
