//! Quirks kept: sub-kinds 2, 3, 8 and many more fetch GUI string 0 and resolve string reference 0 (left from NWN with
//! their numbers zeroed); 0x22 sets no token when the object has no name, and 0x48 none when the player's creature has
//! none; 0x45 and 0x46 set their number tokens on the CSWTlkTable, whose tokens GetGUIString's ParseStr
//! never reads ([`TokenTable::SwTlk`]); 0x44 asks for the spell's name text without testing that the spell exists (the
//! exe reads through a null spell: a crash; the Rust asks the host anyway); 0x8e's float goes through `_ftol2_sse`

use tsl_gui::fpu::ftol;

/// The GUI string an object without a name shows (`GetGUIString(0x289)`).
pub const UNKNOWN_OBJECT: u32 = 0x289;
/// What the switch's default leaves: sub-kinds above this one take it whatever their index byte.
pub const LAST_SUB: u16 = 0xeb;
/// The DWORD at that sub-kind 0xb8 fetches as its GUI string number.
pub const SUB_B8_GUI: u32 = 0x7e28;
/// : the height case 0xd adds to a door's position for its sound.
pub const DOOR_SOUND_HEIGHT: f32 = 1.5;
/// The byte case 0xd passes Play3DOneShotSound after the height.
pub const LOCKED_SOUND_KIND: u8 = 0x16;

/// `CSWCCMessageData` (0x34 bytes: a byte at +0, then four CExoArrayLists): what its getters read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageData {
    /// +4 (the data) and +8 (the size).
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub strings: Vec<Vec<u8>>,
    pub objects: Vec<u32>,
}

impl MessageData {
    pub fn integer(&self, i: i32) -> i32 {
        usize::try_from(i).ok().and_then(|i| self.ints.get(i)).copied().unwrap_or(0)
    }

    /// GetObjectID: else OBJECT_INVALID (0x7f000000).
    pub fn object(&self, i: i32) -> u32 {
        usize::try_from(i).ok().and_then(|i| self.objects.get(i)).copied().unwrap_or(0x7f00_0000)
    }

    pub fn string(&self, i: i32) -> Vec<u8> {
        usize::try_from(i).ok().and_then(|i| self.strings.get(i)).cloned().unwrap_or_default()
    }

    /// (or `fldz` past the size).
    pub fn float(&self, i: i32) -> f32 {
        usize::try_from(i).ok().and_then(|i| self.floats.get(i)).copied().unwrap_or(0.0)
    }

    pub fn from_setters(calls: &[Setter]) -> MessageData {
        fn put<T: Clone + Default>(list: &mut Vec<T>, index: u32, value: T) {
            let i = index as usize;
            if list.len() <= i {
                list.resize(i + 1, T::default());
            }
            list[i] = value;
        }
        let mut d = MessageData::default();
        for c in calls {
            match c {
                Setter::Int(i, v) => put(&mut d.ints, *i, *v),
                Setter::Object(i, v) => put(&mut d.objects, *i, *v),
                Setter::String(i, v) => put(&mut d.strings, *i, v.clone()),
                Setter::Float(i, v) => put(&mut d.floats, *i, *v),
            }
        }
        d
    }
}

/// One setter call on a fresh `CSWCCMessageData`: the index, then the value.
#[derive(Clone, Debug, PartialEq)]
pub enum Setter {
    Int(u32, i32),
    Object(u32, u32),
    String(u32, Vec<u8>),
    Float(u32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenTable {
    Tlk,
    SwTlk,
}

/// Which of the in-game GUI's buffers the message goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buffer {
    Feedback,
    Combat,
}

/// What case 0xd reads of a door.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Door {
    /// : its row in DoorTypes.2da (0: none).
    pub door_type: u8,
    pub generic_type: u8,
    pub position: [f32; 3],
}

/// What case 0xd reads of a placeable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placeable {
    /// : its row in Placeables.2da.
    pub appearance: i32,
    pub position: [f32; 3],
}

/// A 2DA column case 0xd reads by index (CTwoDimArrays' tables, the column globals Load2DArrays fills).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    DoorTypesSoundAppType,
    GenericDoorsSoundAppType,
    PlaceablesSoundAppType,
    Locked,
}

/// Which object `SetFeedbackInfo` is called on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedbackObject {
    Door,
    Placeable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneShot {
    /// `CResRef(CExoString)`: up to 16 bytes, lower-cased, zero-padded.
    pub resref: [u8; 16],
    pub position: [f32; 3],
    pub height: f32,
    pub kind: u8,
}

/// The calls AddFeedbackMessage makes outside itself, in the game's order.
pub trait FeedbackHost {
    /// `CClientExoAppInternal::GetPlayerCreature`: the client creature's id (+4)
    /// None without one.
    fn player_creature(&mut self) -> Option<u32>;
    fn gui_string(&mut self, number: u32) -> Vec<u8>;
    fn resolve(&mut self, strref: u32) -> Vec<u8>;
    fn set_custom_token(&mut self, table: TokenTable, slot: u32, text: &[u8]);
    fn object_name(&mut self, id: u32) -> Option<Vec<u8>>;
    fn spell(&mut self, spell: i32) -> bool;
    fn spell_name_text(&mut self, spell: i32) -> Vec<u8>;
    /// (CClientExoApp's door by id).
    fn door(&mut self, id: u32) -> Option<Door>;
    /// `CClientExoApp::GetPlaceableByGameObjectID(id)`.
    fn placeable(&mut self, id: u32) -> Option<Placeable>;
    fn two_da_int(&mut self, column: Column, row: i32) -> i32;
    fn two_da_string(&mut self, column: Column, row: i32) -> Vec<u8>;
    /// `CExoSound::Play3DOneShotSound`.
    fn play_one_shot(&mut self, sound: &OneShot);
    fn set_feedback_info(&mut self, object: FeedbackObject, id: u32, text: &[u8]);
    fn show(&mut self, buffer: Buffer, text: &[u8], channel: u32, flag: u8);
}

/// `CResRef::operator=(CExoString)`: zeroed, the first 16 bytes copied, each `_tolower`ed.
pub fn resref(text: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (o, b) in out.iter_mut().zip(text) {
        *o = b.to_ascii_lowercase();
    }
    out
}

/// One argument of the game's `CExoString::Format` calls (a DWORD or a `CStr` pointer).
enum Arg<'a> {
    Int(u32),
    Text(&'a [u8]),
}

/// `CExoString::Format` for the game's formats in
/// this function: `%s`, `%d`, `%i`, `%08x` and `%02x`.
fn format(f: &str, args: &[Arg]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut next = args.iter();
    let b = f.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let spec = &f[i + 1..];
        let (len, text) = if spec.starts_with("08x") {
            (3, next.next().map(|a| if let Arg::Int(v) = a { format!("{v:08x}").into_bytes() } else { Vec::new() }))
        } else if spec.starts_with("02x") {
            (3, next.next().map(|a| if let Arg::Int(v) = a { format!("{v:02x}").into_bytes() } else { Vec::new() }))
        } else if spec.starts_with('d') || spec.starts_with('i') {
            (1, next.next().map(|a| if let Arg::Int(v) = a { (*v as i32).to_string().into_bytes() } else { Vec::new() }))
        } else if spec.starts_with('s') {
            (1, next.next().map(|a| if let Arg::Text(t) = a { t.to_vec() } else { Vec::new() }))
        } else {
            (0, None)
        };
        out.extend(text.unwrap_or_default());
        i += 1 + len;
    }
    out
}

/// The text `CExoString::CExoString(int)` makes.
fn number(v: i32) -> Vec<u8> {
    v.to_string().into_bytes()
}

/// The strref sub-kind 0x8e resolves for its first integer.
fn sub_8e_strref(v: i32) -> u32 {
    match v {
        0 => 0xd3,
        1 => 0xd4,
        2 => 0xd5,
        3 => 0xd7,
        4 => 0xd6,
        5 => 0xd8,
        _ => 0,
    }
}

/// The sub-kinds whose case is `message = GetGUIString(n)` and nothing else (0xdf also sets the combat flag), with n.
pub fn gui_case(sub: u16) -> Option<u32> {
    Some(match sub {
        0 => 0x59b,
        6 => 0x594,
        7 => 0x595,
        0xb => 0x59e,
        0xe => 0x596,
        0xf => 0x597,
        0x10 => 0x598,
        0x15 => 0x599,
        0x17 => 0x59a,
        0x3a => 0x5ab,
        0x3b => 0x593,
        0x3c => 0x5ac,
        0x52 => 0x5b5,
        0x60 => 0x5bc,
        0x62 => 0x5be,
        0x75 => 0x5c1,
        0x77 => 0x5c3,
        0x79 => 0x5c5,
        0x7a => 0x5c4,
        0x7b => 0x5c6,
        0xbd => 0x5de,
        0xbe => 0x5df,
        0xbf => 0x5e0,
        0xc0 => 0x5e1,
        0xc1 => 0x5e2,
        0xc2 => 0x5e3,
        0xc7 => 0x5e6,
        0xcf => 0x5e8,
        0xd0 => 0x5e9,
        0xd1 => 0x5ea,
        0xd4 => 0x5eb,
        0xda => 0x5ec,
        0xe5 => 0xbb79,
        0xe8 => 0x1cb56,
        0xeb => 0x1fe1f,
        2 | 3 | 8 | 9 | 0xc | 0x11..=0x14 | 0x16 | 0x21 | 0x2d | 0x34 | 0x36..=0x39 | 0x3d | 0x41 | 0x4a..=0x51 | 0x61 | 0x63..=0x67
        | 0x6a | 0x6b | 0x76 | 0x78 | 0x7c | 0x93 | 0x96 | 0x98 | 0xba..=0xbc | 0xc4 | 0xc5 | 0xc8 | 0xd2 | 0xd3 | 0xd5
        | 0xdb..=0xdd | 0xdf | 0xe0 => 0,
        _ => return None,
    })
}

/// The sub-kinds whose case is the object's name in token 0 (GUI string 0x289 when it has none) and a resolved string
/// reference, with the reference and whether the case sets the combat flag (before anything else).
pub fn name_case(sub: u16) -> Option<(u32, bool)> {
    Some(match sub {
        0x1f => (0x592, false),
        0x26 => (0x591, false),
        0x2c => (0x590, false),
        0x20 | 0x22..=0x25 | 0x27..=0x2b | 0x2e | 0x30 | 0xca => (0, false),
        0x7d => (0x5c7, true),
        0x7e => (0x5c8, true),
        0x80 => (0x5c9, true),
        0x81 => (0x5ca, true),
        0x82 => (0x5cb, true),
        0x83 => (0x5cc, true),
        0x84 => (0x5cd, true),
        0x85 => (0x5ce, true),
        0x86 => (0x5cf, true),
        0x87 => (0x5d0, true),
        0x89 => (0x5d1, true),
        0x8a => (0x5d2, true),
        0x90 => (0x5d3, true),
        0x92 => (0x5d4, true),
        0xe3 => (0xa623, true),
        0x7f | 0x88 | 0x8b..=0x8d | 0x91 => (0, true),
        _ => return None,
    })
}

/// The sub-kinds whose case is a number (the data's integer 0) in token 0 and a resolved string reference.
pub fn number_case(sub: u16) -> Option<u32> {
    Some(match sub {
        1 => 0x59c,
        0x8f => 0xa5c6,
        0x94 => 0x5d5,
        0x95 => 0x5d6,
        0xe9 => 0x1f475,
        0xea => 0x1f476,
        _ => return None,
    })
}

/// The sub-kinds whose case is only a resolved string reference.
pub fn resolve_case(sub: u16) -> Option<u32> {
    Some(match sub {
        0xcd => 0x5e4,
        0xce => 0x5e5,
        0xc9 | 0xd6..=0xd9 | 0xe1 | 0xe2 => 0,
        _ => return None,
    })
}

/// Whether the switch has a case for the sub-kind (the others take the default and leave the message empty).
pub fn has_case(sub: u16) -> bool {
    gui_case(sub).is_some()
        || name_case(sub).is_some()
        || number_case(sub).is_some()
        || resolve_case(sub).is_some()
        || matches!(
            sub,
            4 | 5 | 0xd | 0x2f | 0x32 | 0x33 | 0x3e..=0x40 | 0x42..=0x48 | 0x5d | 0x5e | 0x6c | 0x8e | 0x97 | 0xa0..=0xa5 | 0xb6..=0xb8 | 0xcc | 0xde | 0xe4
        )
}

/// One case's state: the host, the data and the function's locals.
struct Case<'a, H: FeedbackHost + ?Sized> {
    host: &'a mut H,
    d: &'a MessageData,
    message: Vec<u8>,
    combat: bool,
    hidden: bool,
}

impl<H: FeedbackHost + ?Sized> Case<'_, H> {
    fn token(&mut self, slot: u32, text: &[u8]) {
        self.host.set_custom_token(TokenTable::Tlk, slot, text);
    }

    /// found: token `slot` is the name; else the name becomes GUI string 0x289 and, when
    /// `fallback`, token `slot` is it.
    fn name(&mut self, id: u32, slot: u32, fallback: bool) {
        match self.host.object_name(id) {
            Some(name) => self.token(slot, &name),
            None => {
                let name = self.host.gui_string(UNKNOWN_OBJECT);
                if fallback {
                    self.token(slot, &name);
                }
            }
        }
    }

    /// The data's object 0 named into token 0.
    fn object_name(&mut self, slot: u32) {
        let id = self.d.object(0);
        self.name(id, slot, true);
    }

    fn resolve(&mut self, strref: u32) {
        self.message = self.host.resolve(strref);
    }

    /// Case 0xd: a door's or a placeable's locked sound and its "locked" text over it, then the message.
    fn locked(&mut self) {
        let id = self.d.object(0);
        let door = self.host.door(id);
        let placeable = self.host.placeable(id);
        if let Some(door) = door {
            let row = if door.door_type == 0 {
                self.host.two_da_int(Column::GenericDoorsSoundAppType, door.generic_type as i32)
            } else {
                self.host.two_da_int(Column::DoorTypesSoundAppType, door.door_type as i32)
            };
            let sound = self.host.two_da_string(Column::Locked, row);
            if !sound.is_empty() {
                self.host.play_one_shot(&OneShot { resref: resref(&sound), position: door.position, height: DOOR_SOUND_HEIGHT, kind: LOCKED_SOUND_KIND });
            }
            let text = self.host.gui_string(0x59f);
            self.host.set_feedback_info(FeedbackObject::Door, id, &text);
        } else if let Some(p) = placeable {
            let row = self.host.two_da_int(Column::PlaceablesSoundAppType, p.appearance);
            let sound = self.host.two_da_string(Column::Locked, row);
            if !sound.is_empty() {
                self.host.play_one_shot(&OneShot { resref: resref(&sound), position: p.position, height: 0.0, kind: LOCKED_SOUND_KIND });
            }
            let text = self.host.gui_string(0x59f);
            self.host.set_feedback_info(FeedbackObject::Placeable, id, &text);
        }
        self.message = self.host.gui_string(0x59d);
    }

    /// Case 0x3e: the first set bit of integer 1 picks the piece (bits 0 to 2 together), token 0 emptied
    /// before it is resolved; then the object's name in token 0 and the piece in token 1, string 0x5b2.
    fn sub_3e(&mut self) {
        self.combat = true;
        let id = self.d.object(0);
        let bits = self.d.integer(1);
        let bit = |n: u32| (bits >> n) & 1 != 0;
        let strref = if bit(0) || bit(1) || bit(2) {
            Some(0x58f)
        } else {
            [(3, 0x58e), (4, 0x5a0), (5, 0x5a1), (6, 0x5a2), (7, 0x5a3), (8, 0x5a4), (9, 0x5a5), (10, 0x5a6), (11, 0x5a7), (12, 0x5a8), (13, 0xa3ae)]
                .iter()
                .find(|(n, _)| bit(*n))
                .map(|(_, s)| *s)
        };
        let mut piece = Vec::new();
        if let Some(s) = strref {
            self.token(0, b"");
            piece = self.host.resolve(s);
        }
        self.name(id, 0, true);
        self.token(1, &piece);
        self.resolve(0x5b2);
    }

    /// Case 0x6c: integer 1 picks token 0's GUI string (10 or more 0xa3c1, 5 or more 0xa3c2, else 0xa3c3)
    /// integer 0 token 1's (2: 0xa3c4, else 0xa3c5); string 0x5bf.
    fn sub_6c(&mut self) {
        let level = self.d.integer(1);
        let first = if level >= 10 {
            0xa3c1
        } else if level >= 5 {
            0xa3c2
        } else {
            0xa3c3
        };
        let text = self.host.gui_string(first);
        self.token(0, &text);
        let second = if self.d.integer(0) == 2 { 0xa3c4 } else { 0xa3c5 };
        let text = self.host.gui_string(second);
        self.token(1, &text);
        self.resolve(0x5bf);
    }

    /// Case 0x8e: the name in token 0, the resolved string the first integer picks in token 1, the second
    /// integer in token 2, the float truncated (`_ftol2_sse`) in token 3; string 0xa5a8.
    fn sub_8e(&mut self) {
        let kind = self.d.integer(0);
        let value = self.d.integer(1);
        let float = self.d.float(0);
        self.object_name(0);
        let text = self.host.resolve(sub_8e_strref(kind));
        self.token(1, &text);
        self.token(2, &number(value));
        self.token(3, &number(ftol(float as f64)));
        self.resolve(0xa5a8);
    }

    /// Cases 0xa1, 0xa4 and 0xa2, 0xa5: the debug line "(%d > %d) OID: %08x, Tag: %s" in token 0
    /// one of two string references, and the message hidden.
    fn debug_line(&mut self, strref: u32) {
        let id = self.d.object(0);
        let tag = self.d.string(1);
        let (a, b) = (self.d.integer(0), self.d.integer(1));
        let line = format("(%d > %d) OID: %08x, Tag: %s", &[Arg::Int(a as u32), Arg::Int(b as u32), Arg::Int(id), Arg::Text(&tag)]);
        self.token(0, &line);
        self.resolve(strref);
        self.hidden = true;
    }

    fn run(&mut self, sub: u16, player: Option<u32>) {
        if let Some(n) = gui_case(sub) {
            self.message = self.host.gui_string(n);
            if sub == 0xdf {
                self.combat = true;
            }
            return;
        }
        if let Some((strref, combat)) = name_case(sub) {
            self.combat |= combat;
            let id = self.d.object(0);
            // 0x22 leaves token 0 alone when the object has no name.
            self.name(id, 0, sub != 0x22);
            self.resolve(strref);
            return;
        }
        if let Some(strref) = number_case(sub) {
            let v = self.d.integer(0);
            self.token(0, &number(v));
            self.resolve(strref);
            return;
        }
        if let Some(strref) = resolve_case(sub) {
            self.resolve(strref);
            return;
        }
        match sub {
            4 | 0x2f => {
                self.object_name(0);
                let s = self.d.string(0);
                self.token(1, &s);
                self.resolve(0);
            }
            // : the name in token 1, integer 0 in token 0.
            5 => {
                let v = self.d.integer(0);
                self.object_name(1);
                self.token(0, &number(v));
                self.resolve(0);
            }
            0xd => self.locked(),
            0x32 | 0x33 => {
                let s = self.d.string(0);
                self.token(0, &s);
                self.resolve(if sub == 0x32 { 0x5a9 } else { 0x5aa });
            }
            0x3e => self.sub_3e(),
            0x3f | 0x40 | 0x97 | 0xe4 | 0x45 => {
                if sub == 0xe4 {
                    self.combat = true;
                }
                let v = self.d.integer(0);
                self.object_name(0);
                let table = if sub == 0x45 { TokenTable::SwTlk } else { TokenTable::Tlk };
                self.host.set_custom_token(table, 1, &number(v));
                self.resolve(match sub {
                    0x3f => 0x5ae,
                    0x40 => 0x5af,
                    0x97 => 0x5d7,
                    0xe4 => 0x407,
                    _ => 0,
                });
            }
            // : the name, integers 0 and 1 in tokens 1 and 2 (0x46 on the CSWTlkTable).
            0x42 | 0x43 | 0x46 => {
                let (a, b) = (self.d.integer(0), self.d.integer(1));
                self.object_name(0);
                let table = if sub == 0x46 { TokenTable::SwTlk } else { TokenTable::Tlk };
                self.host.set_custom_token(table, 1, &number(a));
                self.host.set_custom_token(table, 2, &number(b));
                self.resolve(match sub {
                    0x42 => 0x5b0,
                    0x43 => 0x5b1,
                    _ => 0,
                });
            }
            // : the spell (no test that there is one), the name, the spell's name text in token 1.
            0x44 => {
                self.combat = true;
                let spell = self.d.integer(0);
                self.host.spell(spell);
                self.object_name(0);
                let text = self.host.spell_name_text(spell);
                self.token(1, &text);
                self.resolve(0x5b2);
            }
            // : integer 1 in token 0, integer 0 in token 1.
            0x47 => {
                let (a, b) = (self.d.integer(0), self.d.integer(1));
                self.token(0, &number(b));
                self.token(1, &number(a));
                self.resolve(0);
            }
            // : the player creature's name in token 0 (none set when it has no name); without a creature GUI
            // string 0x289.
            0x48 => {
                match player {
                    Some(id) => {
                        if let Some(name) = self.host.object_name(id) {
                            self.token(0, &name);
                        }
                    }
                    None => {
                        let text = self.host.gui_string(UNKNOWN_OBJECT);
                        self.token(0, &text);
                    }
                }
                self.resolve(0);
            }
            // : integer 0 is the string reference.
            0x5d => {
                let strref = self.d.integer(0) as u32;
                self.resolve(strref);
            }
            0x5e | 0xcc => self.message = self.d.string(0),
            0x6c => self.sub_6c(),
            0x8e => self.sub_8e(),
            // : "OID: %08x, Tag: %s, %s" (the object, string 1, GUI string number integer 0) in token 0, string 0
            // in token 1.
            0xa0 => {
                let id = self.d.object(0);
                let first = self.d.string(0);
                let tag = self.d.string(1);
                let n = self.d.integer(0);
                let gui = self.host.gui_string(n as u32);
                let line = format("OID: %08x, Tag: %s, %s", &[Arg::Int(id), Arg::Text(&tag), Arg::Text(&gui)]);
                self.token(0, &line);
                self.token(1, &first);
                self.resolve(0x5d8);
            }
            0xa1 => self.debug_line(0x5d9),
            0xa4 => self.debug_line(0x5dc),
            0xa2 => self.debug_line(0x5da),
            0xa5 => self.debug_line(0x5dd),
            // : "(%d > %d) Scripts: (%s), Action: %d [Flags: %02x], OID: %08x, Tag: %s" in token 0, hidden.
            0xa3 => {
                let id = self.d.object(0);
                let tag = self.d.string(1);
                let scripts = self.d.string(2);
                let v: [i32; 4] = std::array::from_fn(|i| self.d.integer(i as i32));
                let line = format(
                    "(%d > %d) Scripts: (%s), Action: %d [Flags: %02x], OID: %08x, Tag: %s",
                    &[Arg::Int(v[0] as u32), Arg::Int(v[1] as u32), Arg::Text(&scripts), Arg::Int(v[2] as u32), Arg::Int(v[3] as u32), Arg::Int(id), Arg::Text(&tag)],
                );
                self.token(0, &line);
                self.resolve(0x5db);
                self.hidden = true;
            }
            0xb6 | 0xb7 => {
                let v = self.d.integer(0);
                let gui = self.host.gui_string(if sub == 0xb6 { 0x600 } else { 0x601 });
                self.message = format("%s %i", &[Arg::Text(&gui), Arg::Int(v as u32)]);
            }
            // : "%s %s" of the GUI string the DWORD at holds and string 0.
            0xb8 => {
                let s = self.d.string(0);
                let gui = self.host.gui_string(SUB_B8_GUI);
                self.message = format("%s %s", &[Arg::Text(&gui), Arg::Text(&s)]);
            }
            // : the spell's name text in token 0 (empty without the spell).
            0xde => {
                let spell = self.d.integer(0);
                let text = if self.host.spell(spell) { self.host.spell_name_text(spell) } else { Vec::new() };
                self.token(0, &text);
                self.resolve(0);
            }
            _ => {}
        }
    }
}

pub fn add_feedback_message<H: FeedbackHost + ?Sized>(host: &mut H, sub: u16, data: Option<&MessageData>, prefix: &[u8]) {
    let empty = MessageData::default();
    let d = data.unwrap_or(&empty);
    let player = host.player_creature();
    let mut c = Case { host, d, message: Vec::new(), combat: false, hidden: false };
    if sub <= LAST_SUB {
        c.run(sub, player);
    }
    if c.hidden || c.message.is_empty() {
        return;
    }
    let mut text = prefix.to_vec();
    text.extend_from_slice(&c.message);
    let buffer = if c.combat { Buffer::Combat } else { Buffer::Feedback };
    c.host.show(buffer, &text, 0x80, 0);
}

pub fn add_feedback_message_app<H: FeedbackHost + ?Sized>(host: &mut H, sub: u16, data: Option<&MessageData>, text: &[u8]) {
    add_feedback_message(host, sub, data, text);
}

// --- the object name lookup ---------------------------------------------------------------------------

/// What finds for an id in the client's game object array (`CGameObjectArray::GetGameObject` on this
/// ), by the object's type byte (+8).
#[derive(Clone, Debug, PartialEq)]
pub enum ClientObject {
    Creature { name: Vec<u8> },
    /// 9: the placeable's name, and its appearance for Placeables.2da's StrRef.
    Placeable { name: Vec<u8>, appearance: i32 },
    Door { name: Vec<u8> },
    /// 6: `CSWCItem::GetName(1)` of the item.
    Item { name: Vec<u8> },
    Trigger { name: Vec<u8> },
    /// Any other type.
    Other,
}

/// What reads besides the object.
pub trait NameSource {
    /// `CGameObjectArray::GetGameObject(id)` and the object's kind and name.
    fn game_object(&self, id: u32) -> Option<ClientObject>;
    /// The list at this (an object the client knows by name only): the first entry whose is the id, its
    /// name.
    fn listed_name(&self, id: u32) -> Option<Vec<u8>>;
    /// Placeables.2da's StrRef of a row (`C2DA::GetINTEntry`, its value whatever it found).
    fn placeable_strref(&self, appearance: i32) -> i32;
    /// `CTlkTable::Fetch(strref, &text, 0)`.
    fn tlk(&self, strref: u32) -> Vec<u8>;
}

/// The trigger's name when its own is empty (`CTlkTable::Fetch(0x58d)`).
pub const UNNAMED_TRIGGER: u32 = 0x58d;

pub fn object_name<S: NameSource + ?Sized>(s: &S, id: u32) -> Option<Vec<u8>> {
    match s.game_object(id) {
        None => s.listed_name(id),
        Some(ClientObject::Creature { name }) | Some(ClientObject::Door { name }) | Some(ClientObject::Item { name }) => Some(name),
        Some(ClientObject::Placeable { name, appearance }) => {
            if !name.is_empty() {
                Some(name)
            } else {
                Some(s.tlk(s.placeable_strref(appearance) as u32))
            }
        }
        Some(ClientObject::Trigger { name }) => Some(if name.is_empty() { s.tlk(UNNAMED_TRIGGER) } else { name }),
        Some(ClientObject::Other) => None,
    }
}


/// One entry of the in-game GUI's message buffers (0x10 bytes): the text (+0), the channel (+8) and the flag byte
/// the dialogue buffer's entries hold the line (+0) and the speaker (+8).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: Vec<u8>,
    pub channel: u32,
    pub flag: u8,
}

/// How many entries a buffer keeps: AppendToMsgBuffer and shift the oldest out past 63 before they append.
pub const BUFFER: usize = 64;

/// `CGuiInGame::AppendToMsgBuffer` / 's effect on a buffer, as the messages screen reads it: an empty text
/// is not appended; past 63 entries the oldest go. (The in-game GUI's buffers are cli-gui-feedback-messages' to lift
/// this is what the screen's reader needs of them.)
pub fn append(buffer: &mut Vec<Line>, line: Line) {
    if line.text.is_empty() {
        return;
    }
    if buffer.len() > BUFFER - 1 {
        buffer.drain(..buffer.len() - (BUFFER - 1));
    }
    buffer.push(line);
}

/// The feedback and combat lists' text: a text with a '<' or '{' goes
/// through ParseStr (the player character's tokens) and loses its trailing spaces; any other is shown as it is.
pub fn log_text(text: &[u8], parse: impl FnOnce(&[u8]) -> Vec<u8>) -> Vec<u8> {
    if !text.contains(&b'<') && !text.contains(&b'{') {
        return text.to_vec();
    }
    let mut t = parse(text);
    while t.last() == Some(&b' ') {
        t.pop();
    }
    t
}

/// The colour a feedback or combat line is drawn in: flag 1 (0.74, 0.11, 0), else (0.1, 0.7
/// 0.55).
pub fn log_color(flag: u8) -> [u32; 3] {
    if flag == 1 { [0x3f3d_70a4, 0x3de1_47ae, 0] } else { [0x3dcc_cccd, 0x3f33_3333, 0x3f0c_cccd] }
}

/// The dialogue list's text: the speaker (the entry's +8) through ParseStr and trimmed when it holds a
/// token, then "<speaker>: <line>" or, without a speaker, the line alone; the line itself
/// is never parsed. No colour of its own.
pub fn dialog_text(line: &[u8], speaker: &[u8], parse: impl FnOnce(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let speaker = log_text(speaker, parse);
    if speaker.is_empty() {
        return line.to_vec();
    }
    let mut t = speaker;
    t.extend_from_slice(b": ");
    t.extend_from_slice(line);
    t
}

// --- Unique Blue / Red / Purple alignment gain icons & HUD toast routing ------------------------------

/// The three distinct Force alignment gain icon channels in Project Redemption:
/// - [`AlignmentGainKind::Light`] (Blue): Jedi Ascending Winged Starburst Crest (`pr_align_light.png`)
/// - [`AlignmentGainKind::Dark`] (Red): Sith Jagged Fang-Crown & Fractured Crimson Rift (`pr_align_dark.png`)
/// - [`AlignmentGainKind::Purple`] (Purple): Undivided Blade-Pierced Eclipse Fulcrum (`pr_align_purple.png`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlignmentGainKind {
    Light,
    Dark,
    Purple,
}

impl AlignmentGainKind {
    /// Canonical ordered array of all three alignment gain icon channels (`0 = Light`, `1 = Dark`, `2 = Purple`).
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::Purple];

    /// Fixed slot index (`0 = Light`, `1 = Dark`, `2 = Purple`) for GPU icon bind-group arrays.
    pub const fn index(self) -> usize {
        match self {
            Self::Light => 0,
            Self::Dark => 1,
            Self::Purple => 2,
        }
    }

    /// Canonical lowercase icon key (`pr_align_light`, `pr_align_dark`, `pr_align_purple`).
    pub const fn icon_key(self) -> &'static str {
        match self {
            Self::Light => "pr_align_light",
            Self::Dark => "pr_align_dark",
            Self::Purple => "pr_align_purple",
        }
    }

    /// High-res RGBA PNG filename under `pack/ui/`.
    pub const fn icon_png_file(self) -> &'static str {
        match self {
            Self::Light => "pr_align_light.png",
            Self::Dark => "pr_align_dark.png",
            Self::Purple => "pr_align_purple.png",
        }
    }

    /// Matching uncompressed 32-bit BGRA TGA filename under `pack/ui/` for vanilla KOTOR II GUI controls.
    pub const fn icon_tga_file(self) -> &'static str {
        match self {
            Self::Light => "pr_align_light.tga",
            Self::Dark => "pr_align_dark.tga",
            Self::Purple => "pr_align_purple.tga",
        }
    }

    /// Legacy KOTOR II `statussummary_p.gui` / `mipc28x6_p.gui` fill texture resref replaced by this icon.
    pub const fn legacy_gui_resref(self) -> &'static str {
        match self {
            Self::Light => "lbl_ilside",
            Self::Dark => "lbl_idside",
            Self::Purple => "pr_iundiv",
        }
    }

    /// Uppercase HUD toast banner title.
    pub const fn headline(self) -> &'static str {
        match self {
            Self::Light => "LIGHT SIDE POINTS GAINED",
            Self::Dark => "DARK SIDE POINTS GAINED",
            Self::Purple => "UNDIVIDED POINTS GAINED",
        }
    }

    /// Title-case feedback log & status-summary label.
    pub const fn log_label(self) -> &'static str {
        match self {
            Self::Light => "Light Side Points Gained",
            Self::Dark => "Dark Side Points Gained",
            Self::Purple => "Undivided Points Gained",
        }
    }

    /// Default subtle ethos subtitle shown beneath the toast title when no custom detail is supplied.
    pub const fn default_subtitle(self) -> &'static str {
        match self {
            Self::Light => "Jedi Equilibrium",
            Self::Dark => "Ruthless Resolve",
            Self::Purple => "Sovereign Conviction",
        }
    }

    /// Primary HUD toast accent border & text highlight RGBA (sapphire-cyan / blood-crimson / royal-amethyst).
    pub const fn accent_rgba(self) -> [f32; 4] {
        match self {
            Self::Light => [0.34, 0.84, 1.00, 1.0],
            Self::Dark => [0.99, 0.22, 0.25, 1.0],
            Self::Purple => [0.76, 0.38, 1.00, 1.0],
        }
    }

    /// Soft radial HUD toast halo glow RGBA behind the icon.
    pub const fn glow_rgba(self) -> [f32; 4] {
        match self {
            Self::Light => [0.12, 0.58, 1.00, 0.44],
            Self::Dark => [0.92, 0.08, 0.12, 0.48],
            Self::Purple => [0.58, 0.16, 0.96, 0.48],
        }
    }

    /// Deep tinted obsidian toast card backdrop RGBA.
    pub const fn card_bg_rgba(self) -> [f32; 4] {
        match self {
            Self::Light => [0.035, 0.105, 0.175, 0.91],
            Self::Dark => [0.165, 0.028, 0.045, 0.92],
            Self::Purple => [0.110, 0.038, 0.195, 0.92],
        }
    }

    /// Maps a simulation `summary_events` `(kind, value)` pair (`gui_summary::event::{LIGHT_SIDE=4,
    /// DARK_SIDE=5, UNDIVIDED=6}`) to its exact alignment icon kind and point magnitude.
    ///
    /// Matches vanilla `gui_summary::Summary::add_alignment`: for kinds `4` and `5`, positive `i8`
    /// values represent Light Side gains while negative `i8` values represent Dark Side gains;
    /// kind `6` (`SUMMARY_EVENT_UNDIVIDED`) represents Purple / Undivided conviction gains.
    pub fn from_summary_event(kind: u8, value: u32) -> Option<(Self, u8)> {
        match kind {
            4 | 5 => {
                let signed = value as u8 as i8;
                if signed > 0 {
                    Some((Self::Light, signed as u8))
                } else if signed < 0 {
                    Some((Self::Dark, signed.unsigned_abs()))
                } else {
                    None
                }
            }
            6 => {
                let pts = value.min(u32::from(u8::MAX)) as u8;
                (pts > 0).then_some((Self::Purple, pts))
            }
            _ => None,
        }
    }

    /// Maps a legacy KOTOR II GUI fill resref (`lbl_ilside`, `lbl_idside`, `pr_iundiv`) or new
    /// `pr_align_*` key to its alignment icon channel.
    pub fn from_legacy_resref(resref: &str) -> Option<Self> {
        match resref.trim().to_ascii_lowercase().as_str() {
            "lbl_ilside" | "pr_align_light" => Some(Self::Light),
            "lbl_idside" | "pr_align_dark" => Some(Self::Dark),
            "pr_iundiv" | "pr_align_purple" => Some(Self::Purple),
            _ => None,
        }
    }

    /// Infers the alignment gain icon from a HUD banner or choice badge string (e.g., `"LIGHT SIDE"`,
    /// `"DARK SIDE"`, `"UNDIVIDED"`, `"PURPLE"`). Returns `None` for non-alignment banners.
    pub fn infer_from_banner_text(text: &str) -> Option<Self> {
        Self::infer_from_banner_text_with_undivided(text, 0)
    }

    /// Like [`Self::infer_from_banner_text`], respecting active Undivided mastery (`undivided_tier > 0`)
    /// so balanced Undivided characters seeing equilibrium/balance notices route to Purple instead
    /// of Light Side blue.
    pub fn infer_from_banner_text_with_undivided(text: &str, undivided_tier: u8) -> Option<Self> {
        let up = text.to_ascii_uppercase();
        if up.contains("UNDIVIDED")
            || up.contains("PURPLE")
            || up.contains("SOVEREIGN BALANCE")
            || (undivided_tier > 0 && (up.contains("EQUILIBRIUM") || up.contains("BALANCE")))
        {
            Some(Self::Purple)
        } else if up.contains("DARK SIDE") || up.contains("[DARK") {
            Some(Self::Dark)
        } else if up.contains("LIGHT SIDE") || up.contains("[LIGHT") {
            Some(Self::Light)
        } else {
            None
        }
    }
}

impl From<tsl_sim::alignment_choices::AlignmentChoicePolarity> for AlignmentGainKind {
    fn from(polarity: tsl_sim::alignment_choices::AlignmentChoicePolarity) -> Self {
        match polarity {
            tsl_sim::alignment_choices::AlignmentChoicePolarity::Light => Self::Light,
            tsl_sim::alignment_choices::AlignmentChoicePolarity::Dark => Self::Dark,
            tsl_sim::alignment_choices::AlignmentChoicePolarity::Purple => Self::Purple,
        }
    }
}

/// Color-matched feedback log RGB (as `f32::to_bits()`, matching [`log_color`]) for alignment entries.
pub fn alignment_log_color(kind: AlignmentGainKind) -> [u32; 3] {
    let c = kind.accent_rgba();
    [c[0].to_bits(), c[1].to_bits(), c[2].to_bits()]
}

/// Resolves the on-disk path for `pack/ui/pr_align_{light,dark,purple}.png` (or `.tga` when `tga`
/// is true), checking `ui_dir_hint` first (e.g. parent of `controller_razer_v3.png`), then
/// `discover_pack_dir()/ui`, then relative `pack/ui`. Returns `None` cleanly if absent so the HUD
/// falls back without panicking or breaking.
pub fn resolve_alignment_icon_path(
    kind: AlignmentGainKind,
    ui_dir_hint: Option<&std::path::Path>,
    tga: bool,
) -> Option<std::path::PathBuf> {
    let fname = if tga { kind.icon_tga_file() } else { kind.icon_png_file() };
    if let Some(hint) = ui_dir_hint {
        let direct = hint.join(fname);
        if direct.is_file() {
            return Some(direct);
        }
        let nested = hint.join("ui").join(fname);
        if nested.is_file() {
            return Some(nested);
        }
    }
    if let Some(pack) = crate::discover_pack_dir() {
        let p = pack.join("ui").join(fname);
        if p.is_file() {
            return Some(p);
        }
    }
    let rel = std::path::PathBuf::from("pack").join("ui").join(fname);
    if rel.is_file() {
        return Some(rel);
    }
    None
}

/// Fade-in, steady hold, and fade-out timing constants for live alignment gain HUD toasts.
pub const ALIGNMENT_TOAST_FADE_IN_S: f32 = 0.22;
pub const ALIGNMENT_TOAST_DURATION_S: f32 = 4.20;
pub const ALIGNMENT_TOAST_FADE_OUT_S: f32 = 0.68;
pub const ALIGNMENT_TOAST_MAX_VISIBLE: usize = 3;

/// One active alignment gain HUD toast carrying its unique Blue / Red / Purple icon routing.
#[derive(Clone, Debug, PartialEq)]
pub struct AlignmentGainToast {
    pub kind: AlignmentGainKind,
    pub points: u8,
    pub headline: String,
    pub detail: String,
    pub age_s: f32,
    pub duration_s: f32,
}

impl AlignmentGainToast {
    pub fn new(kind: AlignmentGainKind, points: u8, detail: Option<&str>) -> Self {
        let pts = points.max(1);
        let subtitle = match detail.map(str::trim).filter(|s| !s.is_empty()) {
            Some(d) => format!("+{pts}  //  {d}"),
            None => format!("+{pts}  //  {}", kind.default_subtitle()),
        };
        Self {
            kind,
            points: pts,
            headline: kind.headline().to_string(),
            detail: subtitle,
            age_s: 0.0,
            duration_s: ALIGNMENT_TOAST_DURATION_S,
        }
    }

    /// Converts a pure-sim [`tsl_sim::alignment_choices::AlignmentChoiceToast`] into a HUD toast
    /// carrying its exact Blue / Red / Purple icon routing.
    pub fn from_sim_choice(choice: &tsl_sim::alignment_choices::AlignmentChoiceToast) -> Self {
        Self::new(AlignmentGainKind::from(choice.polarity), choice.points, Some(choice.detail))
    }

    /// Smooth alpha envelope (`0.0..=1.0`) with crisp ease-in and smooth fade-out.
    pub fn alpha(&self) -> f32 {
        if self.age_s < 0.0 || self.age_s >= self.duration_s {
            return 0.0;
        }
        let fade_in = (self.age_s / ALIGNMENT_TOAST_FADE_IN_S).clamp(0.0, 1.0);
        let rem = (self.duration_s - self.age_s).max(0.0);
        let fade_out = (rem / ALIGNMENT_TOAST_FADE_OUT_S).clamp(0.0, 1.0);
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        ease(fade_in).min(ease(fade_out))
    }

    /// Normalized slide-in progress (`0.0` off-edge -> `1.0` resting position).
    pub fn slide_in_t(&self) -> f32 {
        let t = (self.age_s / ALIGNMENT_TOAST_FADE_IN_S).clamp(0.0, 1.0);
        1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
    }

    pub fn is_expired(&self) -> bool {
        self.age_s >= self.duration_s
    }
}

/// Bounded queue managing stacked Blue / Red / Purple HUD alignment gain toasts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlignmentToastQueue {
    items: Vec<AlignmentGainToast>,
    /// Unconsumed toasts mirrored out when a HUD renderer polls incrementally.
    pending_out: Vec<AlignmentGainToast>,
}

impl AlignmentToastQueue {
    /// Pushes an alignment gain toast, coalescing bursts of the same polarity within `0.55 s`
    /// so chained script calls display one crisp summed toast instead of visual spam.
    pub fn push(&mut self, kind: AlignmentGainKind, points: u8, detail: Option<&str>) {
        if points == 0 {
            return;
        }
        if let Some(last) = self.items.iter_mut().rev().find(|t| t.kind == kind && t.age_s < 0.55) {
            last.points = last.points.saturating_add(points);
            last.age_s = last.age_s.min(ALIGNMENT_TOAST_FADE_IN_S);
            let sub_base = detail
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| kind.default_subtitle());
            last.detail = format!("+{}  //  {sub_base}", last.points);
            self.pending_out.push(last.clone());
            return;
        }
        let toast = AlignmentGainToast::new(kind, points, detail);
        self.pending_out.push(toast.clone());
        self.items.push(toast);
        if self.items.len() > ALIGNMENT_TOAST_MAX_VISIBLE {
            let overflow = self.items.len() - ALIGNMENT_TOAST_MAX_VISIBLE;
            self.items.drain(..overflow);
        }
    }

    /// Directly pushes a pre-constructed toast (e.g. forwarded from `feedback_play::Session`),
    /// preserving any custom subtitle while allowing [`Self::push`] to compute summed coalesced
    /// point totals in `detail` without clobbering them.
    pub fn push_toast(&mut self, toast: AlignmentGainToast) {
        let subtitle = match toast.detail.split_once("  //  ") {
            Some((_, sub)) => Some(sub.trim()).filter(|s| !s.is_empty()),
            None => Some(toast.detail.trim()).filter(|s| !s.is_empty()),
        };
        self.push(toast.kind, toast.points, subtitle);
    }

    /// Advances all active toasts by `dt` seconds and removes expired entries.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for t in &mut self.items {
            t.age_s += dt;
        }
        self.items.retain(|t| !t.is_expired());
    }

    /// Currently active toasts (oldest first).
    pub fn active(&self) -> &[AlignmentGainToast] {
        &self.items
    }

    /// Drains newly queued toasts since the last poll (for cross-layer HUD forwarding).
    pub fn drain_pending(&mut self) -> Vec<AlignmentGainToast> {
        std::mem::take(&mut self.pending_out)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        calls: Vec<String>,
        player: Option<u32>,
        spells: bool,
        door: Option<Door>,
        placeable: Option<Placeable>,
    }

    impl FeedbackHost for Log {
        fn player_creature(&mut self) -> Option<u32> {
            self.calls.push("player".into());
            self.player
        }
        fn gui_string(&mut self, n: u32) -> Vec<u8> {
            self.calls.push(format!("gui {n:x}"));
            format!("g{n:x}").into_bytes()
        }
        fn resolve(&mut self, s: u32) -> Vec<u8> {
            self.calls.push(format!("resolve {s:x}"));
            format!("<{s:x}>").into_bytes()
        }
        fn set_custom_token(&mut self, table: TokenTable, slot: u32, text: &[u8]) {
            self.calls.push(format!("token {table:?} {slot} {}", String::from_utf8_lossy(text)));
        }
        fn object_name(&mut self, id: u32) -> Option<Vec<u8>> {
            self.calls.push(format!("name {id:x}"));
            (id % 2 == 0).then(|| format!("n{id:x}").into_bytes())
        }
        fn spell(&mut self, spell: i32) -> bool {
            self.calls.push(format!("spell {spell}"));
            self.spells
        }
        fn spell_name_text(&mut self, spell: i32) -> Vec<u8> {
            self.calls.push(format!("spell text {spell}"));
            format!("s{spell}").into_bytes()
        }
        fn door(&mut self, id: u32) -> Option<Door> {
            self.calls.push(format!("door {id:x}"));
            self.door
        }
        fn placeable(&mut self, id: u32) -> Option<Placeable> {
            self.calls.push(format!("placeable {id:x}"));
            self.placeable
        }
        fn two_da_int(&mut self, column: Column, row: i32) -> i32 {
            self.calls.push(format!("int {column:?} {row}"));
            row + 100
        }
        fn two_da_string(&mut self, column: Column, row: i32) -> Vec<u8> {
            self.calls.push(format!("string {column:?} {row}"));
            if row == 103 { b"GUI_Locked".to_vec() } else { Vec::new() }
        }
        fn play_one_shot(&mut self, s: &OneShot) {
            self.calls.push(format!("sound {} {:?} {} {:x}", String::from_utf8_lossy(&s.resref).trim_end_matches('\0'), s.position, s.height, s.kind));
        }
        fn set_feedback_info(&mut self, o: FeedbackObject, id: u32, text: &[u8]) {
            self.calls.push(format!("feedback info {o:?} {id:x} {}", String::from_utf8_lossy(text)));
        }
        fn show(&mut self, b: Buffer, text: &[u8], channel: u32, flag: u8) {
            self.calls.push(format!("show {b:?} {} {channel:x} {flag}", String::from_utf8_lossy(text)));
        }
    }

    fn run(log: &mut Log, sub: u16, d: &MessageData, prefix: &[u8]) -> Vec<String> {
        log.calls.clear();
        add_feedback_message(log, sub, Some(d), prefix);
        std::mem::take(&mut log.calls)
    }

    #[test]
    fn a_gui_case_shows_its_string_in_the_feedback_log_after_the_prefix() {
        let mut log = Log::default();
        let d = MessageData::default();
        assert_eq!(run(&mut log, 0, &d, b""), ["player", "gui 59b", "show Feedback g59b 80 0"]);
        assert_eq!(run(&mut log, 0xe8, &d, b"P: "), ["player", "gui 1cb56", "show Feedback P: g1cb56 80 0"]);
        // 0xdf sets the combat flag after its GUI string.
        assert_eq!(run(&mut log, 0xdf, &d, b""), ["player", "gui 0", "show Combat g0 80 0"]);
    }

    #[test]
    fn the_default_and_the_sub_kinds_past_0xeb_show_nothing() {
        let mut log = Log::default();
        let d = MessageData { ints: vec![5], objects: vec![2], ..Default::default() };
        for sub in [0xa, 0x18, 0x31, 0x99, 0xe6, 0xe7, 0xec, 0x100, 0xffff] {
            assert_eq!(run(&mut log, sub, &d, b"x"), ["player"], "{sub:#x}");
            assert!(!has_case(sub), "{sub:#x}");
        }
    }

    #[test]
    fn a_name_case_falls_back_to_gui_string_0x289_and_0x22_sets_no_token_then() {
        let mut log = Log::default();
        let named = MessageData { objects: vec![4], ..Default::default() };
        let unnamed = MessageData { objects: vec![5], ..Default::default() };
        assert_eq!(run(&mut log, 0x1f, &named, b""), ["player", "name 4", "token Tlk 0 n4", "resolve 592", "show Feedback <592> 80 0"]);
        assert_eq!(run(&mut log, 0x1f, &unnamed, b""), ["player", "name 5", "gui 289", "token Tlk 0 g289", "resolve 592", "show Feedback <592> 80 0"]);
        assert_eq!(run(&mut log, 0x22, &unnamed, b""), ["player", "name 5", "gui 289", "resolve 0", "show Feedback <0> 80 0"]);
        // 0x7d sets the combat flag; past the data's objects the id is OBJECT_INVALID.
        assert_eq!(run(&mut log, 0x7d, &MessageData::default(), b"")[1], "name 7f000000");
        assert_eq!(run(&mut log, 0x7d, &named, b"").last().unwrap(), "show Combat <5c7> 80 0");
    }

    #[test]
    fn the_token_slots_follow_the_cases() {
        let mut log = Log::default();
        let d = MessageData { ints: vec![-3, 9], objects: vec![6], strings: vec![b"axe".to_vec()], ..Default::default() };
        assert_eq!(run(&mut log, 5, &d, b""), ["player", "name 6", "token Tlk 1 n6", "token Tlk 0 -3", "resolve 0", "show Feedback <0> 80 0"]);
        assert_eq!(run(&mut log, 4, &d, b"")[2..4], ["token Tlk 0 n6", "token Tlk 1 axe"]);
        assert_eq!(run(&mut log, 0x47, &d, b"")[1..4], ["token Tlk 0 9", "token Tlk 1 -3", "resolve 0"]);
        assert_eq!(run(&mut log, 0x46, &d, b"")[3..5], ["token SwTlk 1 -3", "token SwTlk 2 9"]);
        assert_eq!(run(&mut log, 0x45, &d, b"")[3], "token SwTlk 1 -3");
        assert_eq!(run(&mut log, 0x43, &d, b"")[3..6], ["token Tlk 1 -3", "token Tlk 2 9", "resolve 5b1"]);
        assert_eq!(run(&mut log, 0x32, &d, b"")[1..3], ["token Tlk 0 axe", "resolve 5a9"]);
        assert_eq!(run(&mut log, 0xe4, &d, b"").last().unwrap(), "show Combat <407> 80 0");
        assert_eq!(run(&mut log, 0x5e, &d, b"").last().unwrap(), "show Feedback axe 80 0");
    }

    #[test]
    fn case_0x3e_takes_the_first_set_bit() {
        let mut log = Log::default();
        let at = |bits: i32| MessageData { ints: vec![0, bits], objects: vec![2], ..Default::default() };
        assert_eq!(
            run(&mut log, 0x3e, &at(4), b""),
            ["player", "token Tlk 0 ", "resolve 58f", "name 2", "token Tlk 0 n2", "token Tlk 1 <58f>", "resolve 5b2", "show Combat <5b2> 80 0"]
        );
        assert_eq!(run(&mut log, 0x3e, &at(0x30), b"")[2], "resolve 5a0");
        assert_eq!(run(&mut log, 0x3e, &at(0x2000), b"")[2], "resolve a3ae");
        // No bit below 14: token 0 isn't emptied and token 1 is empty.
        assert_eq!(run(&mut log, 0x3e, &at(0x4000), b"")[1..4], ["name 2", "token Tlk 0 n2", "token Tlk 1 "]);
    }

    #[test]
    fn case_0x6c_picks_its_strings_by_the_two_integers() {
        let mut log = Log::default();
        let d = |a: i32, b: i32| MessageData { ints: vec![a, b], ..Default::default() };
        assert_eq!(run(&mut log, 0x6c, &d(2, 10), b"")[1..5], ["gui a3c1", "token Tlk 0 ga3c1", "gui a3c4", "token Tlk 1 ga3c4"]);
        assert_eq!(run(&mut log, 0x6c, &d(1, 9), b"")[1], "gui a3c2");
        assert_eq!(run(&mut log, 0x6c, &d(1, 4), b"")[1..4], ["gui a3c3", "token Tlk 0 ga3c3", "gui a3c5"]);
    }

    #[test]
    fn case_0x8e_resolves_its_kind_and_truncates_its_float() {
        let mut log = Log::default();
        let d = |k: i32, f: f32| MessageData { ints: vec![k, 7], floats: vec![f], objects: vec![2], ..Default::default() };
        assert_eq!(
            run(&mut log, 0x8e, &d(3, -2.75), b"")[1..9],
            ["name 2", "token Tlk 0 n2", "resolve d7", "token Tlk 1 <d7>", "token Tlk 2 7", "token Tlk 3 -2", "resolve a5a8", "show Feedback <a5a8> 80 0"]
        );
        assert_eq!(run(&mut log, 0x8e, &d(4, 1.0), b"")[3], "resolve d6");
        assert_eq!(run(&mut log, 0x8e, &d(-1, 1.0), b"")[3], "resolve 0");
        assert_eq!(run(&mut log, 0x8e, &d(0, 3.0e9), b"")[6], "token Tlk 3 -2147483648");
        assert_eq!(run(&mut log, 0x8e, &d(0, f32::NAN), b"")[6], "token Tlk 3 -2147483648");
    }

    #[test]
    fn the_debug_lines_are_formatted_and_hidden_but_0xa0_shows() {
        let mut log = Log::default();
        let d = MessageData { ints: vec![3, -1, 2, 0x1ab], objects: vec![0x8000_0012], strings: vec![b"A".to_vec(), b"tag".to_vec(), b"k_s".to_vec()], ..Default::default() };
        assert_eq!(run(&mut log, 0xa1, &d, b""), ["player", "token Tlk 0 (3 > -1) OID: 80000012, Tag: tag", "resolve 5d9"]);
        assert_eq!(run(&mut log, 0xa5, &d, b"")[2], "resolve 5dd");
        assert_eq!(run(&mut log, 0xa3, &d, b"")[1], "token Tlk 0 (3 > -1) Scripts: (k_s), Action: 2 [Flags: 1ab], OID: 80000012, Tag: tag");
        assert_eq!(
            run(&mut log, 0xa0, &d, b""),
            ["player", "gui 3", "token Tlk 0 OID: 80000012, Tag: tag, g3", "token Tlk 1 A", "resolve 5d8", "show Feedback <5d8> 80 0"]
        );
        assert_eq!(run(&mut log, 0xb6, &d, b"")[1..3], ["gui 600", "show Feedback g600 3 80 0"]);
        assert_eq!(run(&mut log, 0xb8, &d, b"")[1..3], ["gui 7e28", "show Feedback g7e28 A 80 0"]);
    }

    #[test]
    fn the_spell_cases() {
        let mut log = Log::default();
        let d = MessageData { ints: vec![12], objects: vec![2], ..Default::default() };
        // 0x44 asks for the name text whether or not the spell exists.
        assert_eq!(run(&mut log, 0x44, &d, b"")[1..6], ["spell 12", "name 2", "token Tlk 0 n2", "spell text 12", "token Tlk 1 s12"]);
        assert_eq!(run(&mut log, 0xde, &d, b"")[1..4], ["spell 12", "token Tlk 0 ", "resolve 0"]);
        log.spells = true;
        assert_eq!(run(&mut log, 0xde, &d, b"")[1..4], ["spell 12", "spell text 12", "token Tlk 0 s12"]);
    }

    #[test]
    fn case_0xd_plays_the_locked_sound_of_a_door_or_a_placeable() {
        let mut log = Log { door: Some(Door { door_type: 0, generic_type: 3, position: [1.0, 2.0, 3.0] }), ..Default::default() };
        let d = MessageData { objects: vec![9], ..Default::default() };
        assert_eq!(
            run(&mut log, 0xd, &d, b""),
            [
                "player",
                "door 9",
                "placeable 9",
                "int GenericDoorsSoundAppType 3",
                "string Locked 103",
                "sound gui_locked [1.0, 2.0, 3.0] 1.5 16",
                "gui 59f",
                "feedback info Door 9 g59f",
                "gui 59d",
                "show Feedback g59d 80 0"
            ]
        );
        log.door = Some(Door { door_type: 1, generic_type: 3, position: [0.0; 3] });
        assert_eq!(run(&mut log, 0xd, &d, b"")[3..5], ["int DoorTypesSoundAppType 1", "string Locked 101"]);
        log.door = None;
        log.placeable = Some(Placeable { appearance: 3, position: [4.0, 5.0, 6.0] });
        assert_eq!(run(&mut log, 0xd, &d, b"")[3..6], ["int PlaceablesSoundAppType 3", "string Locked 103", "sound gui_locked [4.0, 5.0, 6.0] 0 16"]);
        log.placeable = None;
        assert_eq!(run(&mut log, 0xd, &d, b"")[3..], ["gui 59d", "show Feedback g59d 80 0"]);
    }

    #[test]
    fn case_0x48_names_the_player_creature() {
        let mut log = Log { player: Some(4), ..Default::default() };
        let d = MessageData::default();
        assert_eq!(run(&mut log, 0x48, &d, b"")[1..4], ["name 4", "token Tlk 0 n4", "resolve 0"]);
        log.player = Some(5);
        assert_eq!(run(&mut log, 0x48, &d, b"")[1..3], ["name 5", "resolve 0"]);
        log.player = None;
        assert_eq!(run(&mut log, 0x48, &d, b"")[1..4], ["gui 289", "token Tlk 0 g289", "resolve 0"]);
    }

    #[test]
    fn an_empty_message_is_not_shown_and_the_prefix_does_not_count() {
        struct Empty(Log);
        impl FeedbackHost for Empty {
            fn player_creature(&mut self) -> Option<u32> {
                None
            }
            fn gui_string(&mut self, _: u32) -> Vec<u8> {
                Vec::new()
            }
            fn resolve(&mut self, _: u32) -> Vec<u8> {
                Vec::new()
            }
            fn set_custom_token(&mut self, _: TokenTable, _: u32, _: &[u8]) {}
            fn object_name(&mut self, _: u32) -> Option<Vec<u8>> {
                None
            }
            fn spell(&mut self, _: i32) -> bool {
                false
            }
            fn spell_name_text(&mut self, _: i32) -> Vec<u8> {
                Vec::new()
            }
            fn door(&mut self, _: u32) -> Option<Door> {
                None
            }
            fn placeable(&mut self, _: u32) -> Option<Placeable> {
                None
            }
            fn two_da_int(&mut self, _: Column, _: i32) -> i32 {
                0
            }
            fn two_da_string(&mut self, _: Column, _: i32) -> Vec<u8> {
                Vec::new()
            }
            fn play_one_shot(&mut self, _: &OneShot) {}
            fn set_feedback_info(&mut self, _: FeedbackObject, _: u32, _: &[u8]) {}
            fn show(&mut self, b: Buffer, t: &[u8], c: u32, f: u8) {
                self.0.show(b, t, c, f);
            }
        }
        let mut e = Empty(Log::default());
        add_feedback_message(&mut e, 0, None, b"prefix");
        assert!(e.0.calls.is_empty());
    }

    #[test]
    fn the_setters_grow_the_lists_as_expected() {
        let d = MessageData::from_setters(&[Setter::Object(0, 7), Setter::Int(1, 5), Setter::String(0, b"x".to_vec()), Setter::Float(0, 2.5)]);
        assert_eq!(d.ints, [0, 5]);
        assert_eq!((d.object(0), d.object(1), d.integer(1), d.integer(-1), d.float(0), d.float(3)), (7, 0x7f00_0000, 5, 0, 2.5, 0.0));
        assert_eq!((d.string(0), d.string(1)), (b"x".to_vec(), Vec::new()));
    }

    #[test]
    fn a_resref_is_sixteen_lower_case_bytes() {
        assert_eq!(&resref(b"GUI_LockedDoorSound01")[..], b"gui_lockeddoorso");
        assert_eq!(&resref(b"Ab")[..3], b"ab\0");
    }

    struct Names(Vec<(u32, ClientObject)>, Vec<(u32, Vec<u8>)>);
    impl NameSource for Names {
        fn game_object(&self, id: u32) -> Option<ClientObject> {
            self.0.iter().find(|o| o.0 == id).map(|o| o.1.clone())
        }
        fn listed_name(&self, id: u32) -> Option<Vec<u8>> {
            self.1.iter().find(|o| o.0 == id).map(|o| o.1.clone())
        }
        fn placeable_strref(&self, appearance: i32) -> i32 {
            1000 + appearance
        }
        fn tlk(&self, strref: u32) -> Vec<u8> {
            format!("t{strref}").into_bytes()
        }
    }

    #[test]
    fn the_name_lookup_by_object_type() {
        let s = Names(
            vec![
                (1, ClientObject::Creature { name: b"Atton".to_vec() }),
                (2, ClientObject::Placeable { name: Vec::new(), appearance: 7 }),
                (3, ClientObject::Placeable { name: b"Footlocker".to_vec(), appearance: 7 }),
                (4, ClientObject::Trigger { name: Vec::new() }),
                (5, ClientObject::Other),
                (6, ClientObject::Creature { name: Vec::new() }),
            ],
            vec![(9, b"Kreia".to_vec()), (9, b"second".to_vec())],
        );
        assert_eq!(object_name(&s, 1), Some(b"Atton".to_vec()));
        assert_eq!(object_name(&s, 2), Some(b"t1007".to_vec()));
        assert_eq!(object_name(&s, 3), Some(b"Footlocker".to_vec()));
        assert_eq!(object_name(&s, 4), Some(b"t1421".to_vec()));
        assert_eq!(object_name(&s, 5), None);
        // A creature without a name is still found.
        assert_eq!(object_name(&s, 6), Some(Vec::new()));
        assert_eq!(object_name(&s, 9), Some(b"Kreia".to_vec()));
        assert_eq!(object_name(&s, 10), None);
    }

    #[test]
    fn the_buffers_keep_the_last_64_and_skip_empty_texts() {
        let mut b = Vec::new();
        for i in 0..70 {
            append(&mut b, Line { text: format!("{i}").into_bytes(), channel: 0x80, flag: 0 });
        }
        append(&mut b, Line { text: Vec::new(), channel: 0x80, flag: 0 });
        assert_eq!(b.len(), 64);
        assert_eq!((b[0].text.clone(), b[63].text.clone()), (b"6".to_vec(), b"69".to_vec()));
    }

    #[test]
    fn the_log_lines_parse_only_texts_with_tokens() {
        let parse = |t: &[u8]| String::from_utf8_lossy(t).replace("<FirstName>", "Meetra").into_bytes();
        assert_eq!(log_text(b"Plain  ", parse), b"Plain  ");
        assert_eq!(log_text(b"<FirstName> gains  ", parse), b"Meetra gains");
        assert_eq!(dialog_text(b"Hello <FirstName>", b"Atton ", parse), b"Atton : Hello <FirstName>");
        assert_eq!(dialog_text(b"Hello", b"<FirstName>  ", parse), b"Meetra: Hello");
        assert_eq!(dialog_text(b"Hello", b"", parse), b"Hello");
        assert_eq!(log_color(1).map(f32::from_bits), [0.74, 0.11, 0.0]);
        assert_eq!(log_color(0).map(f32::from_bits), [0.1, 0.7, 0.55]);
    }

    #[test]
    fn the_switch_s_cases_by_shape() {
        let subs: Vec<u16> = (0..=LAST_SUB).collect();
        let count = |f: &dyn Fn(u16) -> bool| subs.iter().filter(|&&s| f(s)).count();
        assert_eq!(count(&|s| has_case(s)), 175);
        assert_eq!(count(&|s| gui_case(s).is_some()), 90);
        assert_eq!(count(&|s| gui_case(s) == Some(0)), 55);
        assert_eq!(count(&|s| name_case(s).is_some()), 37);
        assert_eq!(count(&|s| name_case(s).is_some_and(|c| c.1)), 21);
        assert_eq!(count(&|s| number_case(s).is_some()), 6);
        assert_eq!(count(&|s| resolve_case(s).is_some()), 9);
        // No sub-kind takes two shapes.
        for s in subs {
            let shapes = [gui_case(s).is_some(), name_case(s).is_some(), number_case(s).is_some(), resolve_case(s).is_some()];
            assert!(shapes.iter().filter(|&&b| b).count() <= 1, "{s:#x}");
        }
    }

    #[test]
    fn alignment_gain_icons_route_uniquely_for_blue_red_and_purple() {
        // Distinct filenames, keys, legacy resrefs, headlines, and color accents for all 3 channels!
        assert_eq!(AlignmentGainKind::Light.icon_png_file(), "pr_align_light.png");
        assert_eq!(AlignmentGainKind::Dark.icon_png_file(), "pr_align_dark.png");
        assert_eq!(AlignmentGainKind::Purple.icon_png_file(), "pr_align_purple.png");

        assert_eq!(AlignmentGainKind::Light.icon_tga_file(), "pr_align_light.tga");
        assert_eq!(AlignmentGainKind::Dark.icon_tga_file(), "pr_align_dark.tga");
        assert_eq!(AlignmentGainKind::Purple.icon_tga_file(), "pr_align_purple.tga");

        assert_eq!(AlignmentGainKind::from_legacy_resref("lbl_ilside"), Some(AlignmentGainKind::Light));
        assert_eq!(AlignmentGainKind::from_legacy_resref("LBL_IDSIDE"), Some(AlignmentGainKind::Dark));
        assert_eq!(AlignmentGainKind::from_legacy_resref("pr_iundiv"), Some(AlignmentGainKind::Purple));
        assert_eq!(AlignmentGainKind::from_legacy_resref("pr_align_purple"), Some(AlignmentGainKind::Purple));
        assert_eq!(AlignmentGainKind::from_legacy_resref("lbl_journal"), None);

        // Summary event routing: +5 Light -> Blue, -8 Dark (i8 wrapped in u32) -> Red, kind 6 -> Purple!
        assert_eq!(AlignmentGainKind::from_summary_event(4, 5), Some((AlignmentGainKind::Light, 5)));
        assert_eq!(AlignmentGainKind::from_summary_event(5, (-8i8) as u8 as u32), Some((AlignmentGainKind::Dark, 8)));
        assert_eq!(AlignmentGainKind::from_summary_event(6, 2), Some((AlignmentGainKind::Purple, 2)));
        assert_eq!(AlignmentGainKind::from_summary_event(6, 0), None);
        assert_eq!(AlignmentGainKind::from_summary_event(2, 500), None); // XP event is not alignment

        // Banner inference picks Blue/Red/Purple cleanly and leaves neutral banners untouched
        assert_eq!(AlignmentGainKind::infer_from_banner_text("LIGHT SIDE POINTS GAINED"), Some(AlignmentGainKind::Light));
        assert_eq!(AlignmentGainKind::infer_from_banner_text("[DARK SIDE] Ruthless Judgment"), Some(AlignmentGainKind::Dark));
        assert_eq!(AlignmentGainKind::infer_from_banner_text("UNDIVIDED POINTS GAINED"), Some(AlignmentGainKind::Purple));
        assert_eq!(AlignmentGainKind::infer_from_banner_text("FORM III // SORESU"), None);

        // Distinct accent color channels (Blue dominant for Light, Red dominant for Dark, R+B violet for Purple)
        let l = AlignmentGainKind::Light.accent_rgba();
        let d = AlignmentGainKind::Dark.accent_rgba();
        let p = AlignmentGainKind::Purple.accent_rgba();
        assert!(l[2] > l[0], "Light accent must be sapphire-blue dominant");
        assert!(d[0] > d[1] && d[0] > d[2], "Dark accent must be crimson-red dominant");
        assert!(p[2] > p[1] && p[0] > p[1], "Purple accent must be amethyst-violet dominant");
    }

    #[test]
    fn alignment_toast_queue_coalesces_stacks_and_fades_cleanly() {
        let mut q = AlignmentToastQueue::default();
        assert!(q.is_empty());

        // Burst of same-kind Purple gains within 0.55 s coalesces smoothly
        q.push(AlignmentGainKind::Purple, 1, Some("Korriban Tomb"));
        q.step(0.15);
        q.push(AlignmentGainKind::Purple, 2, Some("Korriban Tomb"));
        assert_eq!(q.active().len(), 1);
        assert_eq!(q.active()[0].points, 3);
        assert!(q.active()[0].detail.contains("+3"));
        assert!(q.active()[0].alpha() > 0.5);

        // Distinct Light + Dark toasts stack alongside Purple up to max 3
        q.push(AlignmentGainKind::Light, 5, None);
        q.push(AlignmentGainKind::Dark, 10, Some("Ruthless Sentence"));
        assert_eq!(q.active().len(), 3);
        assert_eq!(q.active()[1].kind, AlignmentGainKind::Light);
        assert_eq!(q.active()[2].kind, AlignmentGainKind::Dark);

        // Advancing past full lifetime expires all toasts without panicking
        q.step(ALIGNMENT_TOAST_DURATION_S + 0.5);
        assert!(q.is_empty());
    }

    #[test]
    fn push_toast_coalesces_summed_points_in_displayed_detail() {
        let mut q = AlignmentToastQueue::default();
        q.push_toast(AlignmentGainToast::new(AlignmentGainKind::Purple, 2, Some("Korriban Tomb")));
        q.step(0.10);
        q.push_toast(AlignmentGainToast::new(AlignmentGainKind::Purple, 1, Some("Korriban Tomb")));

        assert_eq!(q.active().len(), 1);
        assert_eq!(q.active()[0].points, 3);
        assert_eq!(q.active()[0].detail, "+3  //  Korriban Tomb");
    }

    #[test]
    fn sim_alignment_choice_toast_maps_cleanly_to_blue_red_and_purple_hud_icons() {
        let kor = tsl_sim::alignment_choices::script_alignment_toast(
            tsl_sim::alignment_choices::SCRIPT_KORRIBAN_KREIA_PURPLE,
        )
        .expect("Korriban Purple spec");
        let hud_toast = AlignmentGainToast::from_sim_choice(&kor);
        assert_eq!(hud_toast.kind, AlignmentGainKind::Purple);
        assert_eq!(hud_toast.kind.icon_png_file(), "pr_align_purple.png");
        assert_eq!(hud_toast.points, tsl_sim::alignment_choices::KORRIBAN_KREIA_PURPLE_POINTS);

        let dm = tsl_sim::alignment_choices::script_alignment_toast(
            tsl_sim::alignment_choices::SCRIPT_DROID_MASTER_DARK_MED,
        )
        .expect("Droid Master Dark spec");
        let dm_toast = AlignmentGainToast::from_sim_choice(&dm);
        assert_eq!(dm_toast.kind, AlignmentGainKind::Dark);
        assert_eq!(dm_toast.kind.icon_png_file(), "pr_align_dark.png");

        // Undivided tier > 0 keeps balanced/equilibrium banners strictly Purple (never Light blue)
        assert_eq!(
            AlignmentGainKind::infer_from_banner_text_with_undivided("FORCE EQUILIBRIUM", 1),
            Some(AlignmentGainKind::Purple)
        );
        assert_eq!(
            AlignmentGainKind::infer_from_banner_text_with_undivided("UNDIVIDED BALANCE (LIGHT/DARK)", 2),
            Some(AlignmentGainKind::Purple)
        );
    }

    #[test]
    fn missing_icon_directory_returns_none_gracefully_without_panicking() {
        // Explicit nonexistent hint falls back safely (either None or discovered pack file if present)
        let missing = std::path::Path::new("__nonexistent_pr_align_dir_12345__");
        let resolved = resolve_alignment_icon_path(AlignmentGainKind::Purple, Some(missing), false);
        if let Some(p) = resolved {
            assert!(p.is_file(), "if fallback pack dir resolved, file must actually exist");
        }
    }
}
