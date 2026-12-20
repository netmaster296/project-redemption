//! The client's side of the player-to-server messages: the writers of `CSWCMessage`'s
//! `SendPlayerToServer*` family as pure functions, the inverse of the handlers' reads in this
//! module's siblings.
//!
//! - An **object id** goes out as the client holds it ( stores the dword as it is
//! the server's `ReadOBJECTIDServer` takes the client bit off). A server id from the client's
//! own replica (an inventory item) therefore goes out without the bit; the writers here take
//! the id as the client has it.
//! - A **BOOL** is four bytes (WriteBOOL, the argument as given); an object's "none" is
//! `OBJECT_INVALID` (0x7f000000), which the writers test the way the senders do.
//!
//! [`Message`] is the wire layout, a value per (major, minor); [`Message::write`] and
//! [`Message::read`] are inverses on every frame the senders can make (a frame whose BOOL isn't
//! 0 or 1, say, isn't one). The free functions below it take the senders' own arguments
//! compute what the sender computes from them (the cast's flags, the location's `+ 0.3`), and
//! call [`Message::write`]. net-reference's `senders` module runs the game's senders against them.
//!
//! Not here: the character upload's *content* (2/1 and 2/0x13 carry a BIC; the caller builds it
//! from the creature, `tsl_formats::gff` can write one but the builder is not standalone), and the
//! level-up message's content (levelup.rs has its writer and reader; [`level_up`] wraps it).

use super::{INVALID, PLAYER_TO_SERVER, ReadKind};
use crate::write::Writer;

/// A float's bits (the messages are compared and round-tripped as bits: a NaN is not equal to
/// itself as an `f32`).
pub type Bits = u32;

fn bits(v: [f32; 3]) -> [Bits; 3] {
    v.map(f32::to_bits)
}

/// One message of the client, as it is on the wire after the three header bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// 1/0, : ask for the server status. No body.
    ServerStatus,
    /// 2/1 or 2/0x13, : a character (a BIC) uploaded. DWORD length, the bytes.
    /// `minor` is 1, or 0x13 (the sender's third argument non-zero).
    Upload { minor: u8, data: Vec<u8> },
    /// 2/0xf,. No body.
    LoginReady,
    /// 3/2, : the client is ready for the module. No body.
    ModuleReady,
    /// 3/4, : DWORD, string, string. The recordings have the save's name twice
    /// ("QUICKSAVE") or a name and a description.
    ModuleSave { number: u32, name: Vec<u8>, other: Vec<u8> },
    /// 3/5, : DWORD, string, string (the recordings: "quicksave", then a module
    /// "001EBO").
    ModuleLoad { number: u32, name: Vec<u8>, module: Vec<u8> },
    /// 4/3, : the area has loaded. No body.
    AreaLoaded,
    /// 6/2, : an attack. The object, a WORD (the feat; 0 for a plain attack).
    Attack { target: u32, feat: u16 },
    /// 6/3, : open or close a door. The object, a WORD ([`DOOR_OPEN`] or
    /// [`DOOR_CLOSE`]).
    OpenDoor { door: u32, kind: u16 },
    /// 6/7, : use a skill. BYTE skill, BYTE sub, the object, three floats.
    UseSkill { skill: u8, sub: u8, target: u32, location: [Bits; 3] },
    /// 6/8, : talk to an object.
    Talk { target: u32 },
    /// 6/9, : use an item. The item, BYTE property, then BOOL (and a BYTE sub when
    /// 1), BOOL (and the object when 1), BOOL (and three floats when 1).
    UseItem { item: u32, property: u8, sub: Option<u8>, target: Option<u32>, location: Option<[Bits; 3]> },
    /// 6/0xb, : use an object (a placeable, a door's default).
    Use { target: u32 },
    /// 6/0xc, : two objects (the handler queues an unlock of a locked door or
    /// placeable with the second, the key item).
    Unlock { target: u32, item: u32 },
    /// 6/0x12, : cast a spell. DWORD spell, three BYTEs (the class slot and two the
    /// handler passes to CanCast), the flags BYTE (1 an object follows, 2 three floats follow
    /// 4 `last`), the object, the floats.
    Cast { spell: u32, a: u8, b: u8, c: u8, last: bool, target: Option<u32>, location: Option<[Bits; 3]> },
    /// 6/0x21, : abort the drive control. No body.
    AbortDrive,
    /// 6/0x24, : give an item to a placeable (the container's window takes an
    /// item out). Three objects (the creature, the item, the placeable), an INT count.
    GiveItem { from: u32, item: u32, to: u32, count: u32 },
    Input25 { target: u32 },
    /// 6/0x26, : an object (not used by the handler) and a BOOL ( on
    /// the player's creature).
    Input26 { object: u32, flag: u32 },
    /// 12/1, CSWCMessage::SendPlayerToServerInventory_Equip: equip an item. The object, a
    /// DWORD (the slot bit).
    Equip { item: u32, slot: u32 },
    /// 12/7: unequip an item. Two objects (the item, where it goes). The client has no sender
    /// for it; the layout is the handler's.
    Unequip { item: u32, to: u32 },
    /// 13/1, CSWCMessage::SendPlayerToServerGuiInventory_Status: the inventory screen is open
    /// (BYTE 1) or closed (0).
    InventoryOpen { open: u8 },
    /// 14/2, : ask for the party list. No body.
    PartyList,
    /// 15/2, (a cheat: the "HEAL_PLAYER" sound plays too). No body.
    Cheat2,
    /// 15/4,. No body.
    Cheat4,
    /// 20/3: a dialogue reply. The conversation's object, a DWORD (the link), a BYTE (abort), a
    /// DWORD (the entry). The client has no sender (it answers through the GUI); the layout is
    /// the handler's (coop_talk.rs's `reply_payload` has the same).
    DialogReply { owner: u32, link: u32, abort: u8, entry: u32 },
    /// 25/2, : a container's window closed. The object, a BOOL.
    ContainerClose { container: u32, flag: u32 },
    /// 28/10, : ask for the journal. No body.
    JournalRequest,
}

/// 6/3's `kind` for "open".
pub const DOOR_OPEN: u16 = 0x2725;
/// 6/3's `kind` for "close".
pub const DOOR_CLOSE: u16 = 0x2726;

/// `(major, minor)` of every message the client sends (the senders' constants).
pub const SENT: &[(u8, u8)] = &[
    (1, 0),
    (2, 1),
    (2, 0x13),
    (2, 0xf),
    (3, 2),
    (3, 4),
    (3, 5),
    (4, 3),
    (6, 2),
    (6, 3),
    (6, 7),
    (6, 8),
    (6, 9),
    (6, 0xb),
    (6, 0xc),
    (6, 0x12),
    (6, 0x21),
    (6, 0x24),
    (6, 0x25),
    (6, 0x26),
    (12, 1),
    (13, 1),
    (14, 2),
    (15, 2),
    (15, 4),
    (25, 2),
    (28, 10),
    (29, 0),
];

impl Message {
    /// The message's major and minor.
    pub fn kind(&self) -> (u8, u8) {
        match self {
            Message::ServerStatus => (1, 0),
            Message::Upload { minor, .. } => (2, *minor),
            Message::LoginReady => (2, 0xf),
            Message::ModuleReady => (3, 2),
            Message::ModuleSave { .. } => (3, 4),
            Message::ModuleLoad { .. } => (3, 5),
            Message::AreaLoaded => (4, 3),
            Message::Attack { .. } => (6, 2),
            Message::OpenDoor { .. } => (6, 3),
            Message::UseSkill { .. } => (6, 7),
            Message::Talk { .. } => (6, 8),
            Message::UseItem { .. } => (6, 9),
            Message::Use { .. } => (6, 0xb),
            Message::Unlock { .. } => (6, 0xc),
            Message::Cast { .. } => (6, 0x12),
            Message::AbortDrive => (6, 0x21),
            Message::GiveItem { .. } => (6, 0x24),
            Message::Input25 { .. } => (6, 0x25),
            Message::Input26 { .. } => (6, 0x26),
            Message::Equip { .. } => (12, 1),
            Message::Unequip { .. } => (12, 7),
            Message::InventoryOpen { .. } => (13, 1),
            Message::PartyList => (14, 2),
            Message::Cheat2 => (15, 2),
            Message::Cheat4 => (15, 4),
            Message::DialogReply { .. } => (20, 3),
            Message::ContainerClose { .. } => (25, 2),
            Message::JournalRequest => (28, 10),
        }
    }

    /// The frame: `'p'`, major, minor, the body.
    pub fn write(&self) -> Vec<u8> {
        let mut w = Writer::new();
        let object = |w: &mut Writer, id: u32| w.dword(id);
        let vector = |w: &mut Writer, v: &[Bits; 3]| v.iter().for_each(|&c| w.float_via_x87(f32::from_bits(c)));
        match self {
            Message::ServerStatus
            | Message::LoginReady
            | Message::ModuleReady
            | Message::AreaLoaded
            | Message::AbortDrive
            | Message::PartyList
            | Message::Cheat2
            | Message::Cheat4
            | Message::JournalRequest => {}
            Message::Upload { data, .. } => {
                w.dword(data.len() as u32);
                w.bytes(data);
            }
            Message::ModuleSave { number, name, other } | Message::ModuleLoad { number, name, module: other } => {
                w.dword(*number);
                w.exo_string(name);
                w.exo_string(other);
            }
            Message::Attack { target, feat } => {
                object(&mut w, *target);
                w.word(*feat);
            }
            Message::OpenDoor { door, kind } => {
                object(&mut w, *door);
                w.word(*kind);
            }
            Message::UseSkill { skill, sub, target, location } => {
                w.byte(*skill);
                w.byte(*sub);
                object(&mut w, *target);
                vector(&mut w, location);
            }
            Message::Talk { target } | Message::Use { target } | Message::Input25 { target } => object(&mut w, *target),
            Message::UseItem { item, property, sub, target, location } => {
                object(&mut w, *item);
                w.byte(*property);
                match sub {
                    Some(s) => {
                        w.boolean(1);
                        w.byte(*s);
                    }
                    None => w.boolean(0),
                }
                match target {
                    Some(t) => {
                        w.boolean(1);
                        object(&mut w, *t);
                    }
                    None => w.boolean(0),
                }
                match location {
                    Some(l) => {
                        w.boolean(1);
                        vector(&mut w, l);
                    }
                    None => w.boolean(0),
                }
            }
            Message::Unlock { target, item } => {
                object(&mut w, *target);
                object(&mut w, *item);
            }
            Message::Cast { spell, a, b, c, last, target, location } => {
                w.dword(*spell);
                w.byte(*a);
                w.byte(*b);
                w.byte(*c);
                w.byte(u8::from(target.is_some()) | u8::from(location.is_some()) << 1 | u8::from(*last) << 2);
                if let Some(t) = target {
                    object(&mut w, *t);
                }
                if let Some(l) = location {
                    vector(&mut w, l);
                }
            }
            Message::GiveItem { from, item, to, count } => {
                object(&mut w, *from);
                object(&mut w, *item);
                object(&mut w, *to);
                w.dword(*count);
            }
            Message::Input26 { object: o, flag } => {
                object(&mut w, *o);
                w.boolean(*flag);
            }
            Message::Equip { item, slot } => {
                object(&mut w, *item);
                w.dword(*slot);
            }
            Message::Unequip { item, to } => {
                object(&mut w, *item);
                object(&mut w, *to);
            }
            Message::InventoryOpen { open } => w.byte(*open),
            Message::DialogReply { owner, link, abort, entry } => {
                object(&mut w, *owner);
                w.dword(*link);
                w.byte(*abort);
                w.dword(*entry);
            }
            Message::ContainerClose { container, flag } => {
                object(&mut w, *container);
                w.boolean(*flag);
            }
        }
        let (major, minor) = self.kind();
        let mut frame = w.finish(major, minor);
        frame[0] = PLAYER_TO_SERVER;
        frame
    }

    /// The message a frame is, or None when it isn't one this module writes (an unknown type, a
    /// body that is short or has bytes left over, a BOOL that isn't 0 or 1, cast flags above 7).
    pub fn read(frame: &[u8]) -> Option<Message> {
        let [kind, major, minor, ..] = *frame else { return None };
        if kind != PLAYER_TO_SERVER {
            return None;
        }
        let mut c = Cursor { data: &frame[3..], at: 0, bad: false };
        let message = match (major, minor) {
            (1, 0) => Message::ServerStatus,
            (2, 1 | 0x13) => {
                let n = c.dword()?;
                Message::Upload { minor, data: c.take(n as usize)?.to_vec() }
            }
            (2, 0xf) => Message::LoginReady,
            (3, 2) => Message::ModuleReady,
            (3, 4) => Message::ModuleSave { number: c.dword()?, name: c.string()?, other: c.string()? },
            (3, 5) => Message::ModuleLoad { number: c.dword()?, name: c.string()?, module: c.string()? },
            (4, 3) => Message::AreaLoaded,
            (6, 2) => Message::Attack { target: c.dword()?, feat: c.word()? },
            (6, 3) => Message::OpenDoor { door: c.dword()?, kind: c.word()? },
            (6, 7) => Message::UseSkill { skill: c.byte()?, sub: c.byte()?, target: c.dword()?, location: c.vector()? },
            (6, 8) => Message::Talk { target: c.dword()? },
            (6, 9) => {
                let item = c.dword()?;
                let property = c.byte()?;
                let sub = if c.flag()? { Some(c.byte()?) } else { None };
                let target = if c.flag()? { Some(c.dword()?) } else { None };
                let location = if c.flag()? { Some(c.vector()?) } else { None };
                Message::UseItem { item, property, sub, target, location }
            }
            (6, 0xb) => Message::Use { target: c.dword()? },
            (6, 0xc) => Message::Unlock { target: c.dword()?, item: c.dword()? },
            (6, 0x12) => {
                let (spell, a, b, cc, flags) = (c.dword()?, c.byte()?, c.byte()?, c.byte()?, c.byte()?);
                if flags > 7 {
                    return None;
                }
                let target = if flags & 1 != 0 { Some(c.dword()?) } else { None };
                let location = if flags & 2 != 0 { Some(c.vector()?) } else { None };
                Message::Cast { spell, a, b, c: cc, last: flags & 4 != 0, target, location }
            }
            (6, 0x21) => Message::AbortDrive,
            (6, 0x24) => Message::GiveItem { from: c.dword()?, item: c.dword()?, to: c.dword()?, count: c.dword()? },
            (6, 0x25) => Message::Input25 { target: c.dword()? },
            (6, 0x26) => Message::Input26 { object: c.dword()?, flag: c.dword()? },
            (12, 1) => Message::Equip { item: c.dword()?, slot: c.dword()? },
            (12, 7) => Message::Unequip { item: c.dword()?, to: c.dword()? },
            (13, 1) => Message::InventoryOpen { open: c.byte()? },
            (14, 2) => Message::PartyList,
            (15, 2) => Message::Cheat2,
            (15, 4) => Message::Cheat4,
            (20, 3) => Message::DialogReply { owner: c.dword()?, link: c.dword()?, abort: c.byte()?, entry: c.dword()? },
            (25, 2) => Message::ContainerClose { container: c.dword()?, flag: c.dword()? },
            (28, 10) => Message::JournalRequest,
            _ => return None,
        };
        (c.at == c.data.len() && !c.bad).then_some(message)
    }

    /// The reads a server handler makes of this message's body, in order: the helper and the
    /// position (relative to the body) it reads at. Tests compare it with a handler's recorded
    /// reads ([`super::Handled::reads`]) to check the layout against the handler.
    pub fn reads(&self) -> Vec<(ReadKind, u32)> {
        use ReadKind::{Bool, Byte, Dword, Float, Object, String as Str, Word};
        let mut at = 0;
        let mut out = Vec::new();
        let mut push = |kind: ReadKind, width: u32, at: &mut u32| {
            out.push((kind, *at));
            *at += width;
        };
        match self {
            Message::ServerStatus
            | Message::LoginReady
            | Message::ModuleReady
            | Message::AreaLoaded
            | Message::AbortDrive
            | Message::PartyList
            | Message::Cheat2
            | Message::Cheat4
            | Message::JournalRequest => {}
            Message::Upload { .. } => {
                push(Dword, 4, &mut at);
            }
            Message::ModuleSave { name, other, .. } | Message::ModuleLoad { name, module: other, .. } => {
                push(Dword, 4, &mut at);
                push(Str, 4 + crate::write::c_str(name).len() as u32, &mut at);
                push(Str, 4 + crate::write::c_str(other).len() as u32, &mut at);
            }
            Message::Attack { .. } | Message::OpenDoor { .. } => {
                push(Object, 4, &mut at);
                push(Word, 2, &mut at);
            }
            Message::UseSkill { .. } => {
                push(Byte, 1, &mut at);
                push(Byte, 1, &mut at);
                push(Object, 4, &mut at);
                (0..3).for_each(|_| push(Float, 4, &mut at));
            }
            Message::Talk { .. } | Message::Use { .. } | Message::Input25 { .. } => push(Object, 4, &mut at),
            Message::UseItem { sub, target, location, .. } => {
                push(Object, 4, &mut at);
                push(Byte, 1, &mut at);
                push(Bool, 4, &mut at);
                if sub.is_some() {
                    push(Byte, 1, &mut at);
                }
                push(Bool, 4, &mut at);
                if target.is_some() {
                    push(Object, 4, &mut at);
                }
                push(Bool, 4, &mut at);
                if location.is_some() {
                    (0..3).for_each(|_| push(Float, 4, &mut at));
                }
            }
            Message::Unlock { .. } | Message::Unequip { .. } => {
                push(Object, 4, &mut at);
                push(Object, 4, &mut at);
            }
            Message::Cast { target, location, .. } => {
                push(Dword, 4, &mut at);
                (0..4).for_each(|_| push(Byte, 1, &mut at));
                if target.is_some() {
                    push(Object, 4, &mut at);
                }
                if location.is_some() {
                    (0..3).for_each(|_| push(Float, 4, &mut at));
                }
            }
            Message::GiveItem { .. } => {
                (0..3).for_each(|_| push(Object, 4, &mut at));
                push(Dword, 4, &mut at);
            }
            Message::Input26 { .. } | Message::ContainerClose { .. } => {
                push(Object, 4, &mut at);
                push(Bool, 4, &mut at);
            }
            Message::Equip { .. } => {
                push(Object, 4, &mut at);
                push(Dword, 4, &mut at);
            }
            Message::InventoryOpen { .. } => push(Byte, 1, &mut at),
            Message::DialogReply { .. } => {
                push(Object, 4, &mut at);
                push(Dword, 4, &mut at);
                push(Byte, 1, &mut at);
                push(Dword, 4, &mut at);
            }
        }
        out
    }
}

/// Raw little-endian reads over a body (an object keeps its client bit, a BOOL its four bytes).
struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
    /// A read went past the end.
    bad: bool,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let out = self.data.get(self.at..end);
        if out.is_some() {
            self.at = end;
        } else {
            self.bad = true;
        }
        out
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn word(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn dword(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A BOOL the senders write: 0 or 1.
    fn flag(&mut self) -> Option<bool> {
        match self.dword()? {
            0 => Some(false),
            1 => Some(true),
            _ => {
                self.bad = true;
                None
            }
        }
    }

    fn vector(&mut self) -> Option<[Bits; 3]> {
        Some([self.dword()?, self.dword()?, self.dword()?])
    }

    /// A CExoString as the writer made it (it stops at the first NUL, so the bytes hold none).
    fn string(&mut self) -> Option<Vec<u8>> {
        let n = self.dword()?;
        let text = self.take(n as usize)?;
        if text.contains(&0) {
            self.bad = true;
            return None;
        }
        Some(text.to_vec())
    }
}

// --- The senders, by their arguments --------------------------------------------------------

/// : 1/0.
pub fn server_status() -> Vec<u8> {
    Message::ServerStatus.write()
}

/// : 2/1, or 2/0x13 when `second` is set. The sender takes the
/// length as an argument and writes it before the bytes; they are the same number here.
pub fn character_upload(data: &[u8], second: bool) -> Vec<u8> {
    Message::Upload { minor: if second { 0x13 } else { 1 }, data: data.to_vec() }.write()
}

/// : 2/0xf.
pub fn login_ready() -> Vec<u8> {
    Message::LoginReady.write()
}

/// : 3/2.
pub fn module_ready() -> Vec<u8> {
    Message::ModuleReady.write()
}

/// : 3/4. The strings are C strings (the length stops at the
/// first NUL).
pub fn module_save(number: u32, name: &[u8], other: &[u8]) -> Vec<u8> {
    Message::ModuleSave { number, name: crate::write::c_str(name).to_vec(), other: crate::write::c_str(other).to_vec() }.write()
}

/// : 3/5.
pub fn module_load(number: u32, name: &[u8], module: &[u8]) -> Vec<u8> {
    Message::ModuleLoad { number, name: crate::write::c_str(name).to_vec(), module: crate::write::c_str(module).to_vec() }.write()
}

/// : 4/3.
pub fn area_loaded() -> Vec<u8> {
    Message::AreaLoaded.write()
}

/// : 6/2. A target-menu feat attack sends its feat; the plain attack
/// and the bashes send 0.
pub fn attack(target: u32, feat: u16) -> Vec<u8> {
    Message::Attack { target, feat }.write()
}

/// : 6/3 ([`DOOR_OPEN`] when the door shows closed, [`DOOR_CLOSE`] when
/// it shows opened1 or opened2).
pub fn open_door(door: u32, kind: u16) -> Vec<u8> {
    Message::OpenDoor { door, kind }.write()
}

/// : 6/7. The default action on a mine sends skill 1
/// (demolitions), sub 0 and a zero location.
pub fn use_skill(skill: u8, sub: u8, target: u32, location: [f32; 3]) -> Vec<u8> {
    Message::UseSkill { skill, sub, target, location: bits(location) }.write()
}

/// : 6/8. The sender sends nothing, and answers 1, while the in-game
/// GUI's is set (`gui_busy`): None.
pub fn talk(target: u32, gui_busy: bool) -> Option<Vec<u8>> {
    (!gui_busy).then(|| Message::Talk { target }.write())
}

/// : 6/9. `sub` is a `char`: -1 sends no sub
/// (the droid branch of the caller), anything else sends BOOL 1 and the byte. `target` is
/// `OBJECT_INVALID` for none; a location equal to (0, 0, 0) (`operator==`, a NaN isn't) is none
/// too.
pub fn use_item(item: u32, property: u8, sub: i8, target: u32, location: [f32; 3]) -> Vec<u8> {
    Message::UseItem {
        item,
        property,
        sub: (sub != -1).then_some(sub as u8),
        target: (target != INVALID).then_some(target),
        location: (location != [0.0; 3]).then(|| bits(location)),
    }
    .write()
}

/// : 6/0xb.
pub fn use_object(target: u32) -> Vec<u8> {
    Message::Use { target }.write()
}

/// : 6/0xc.
pub fn unlock(target: u32, item: u32) -> Vec<u8> {
    Message::Unlock { target, item }.write()
}

/// The smallest squared length of the cast's location that is sent (the double constant at
/// is a float, 1e-5f32 widened).
const CAST_LOCATION_MIN: f64 = 1e-5f32 as f64;
/// the standalone flow added to the location's z (the constant at is 0.3f32 widened; the sum is
/// taken at double precision and stored as a float).
const CAST_LIFT: f64 = 0.3f32 as f64;

/// : 6/0x12. The flags follow from the
/// arguments: 1 when `target` isn't `OBJECT_INVALID`; 2 when the location's `dotProd` with itself
/// (a float) is at least 1e-5, and the location sent is (x, y, z + 0.3); 4 when `last` is not
/// zero.
pub fn cast(spell: u32, a: u8, b: u8, c: u8, last: u32, location: [f32; 3], target: u32) -> Vec<u8> {
    let length = f64::from(super::dot(location, location));
    let sent = (CAST_LOCATION_MIN <= length).then(|| {
        let z = (f64::from(location[2]) + CAST_LIFT) as f32;
        bits([location[0], location[1], z])
    });
    Message::Cast { spell, a, b, c, last: last != 0, target: (target != INVALID).then_some(target), location: sent }.write()
}

/// : 6/0x21.
pub fn abort_drive() -> Vec<u8> {
    Message::AbortDrive.write()
}

/// : 6/0x24.
pub fn give_item(from: u32, item: u32, to: u32, count: u32) -> Vec<u8> {
    Message::GiveItem { from, item, to, count }.write()
}

/// : 6/0x25.
pub fn input_25(target: u32) -> Vec<u8> {
    Message::Input25 { target }.write()
}

/// : 6/0x26. The flag is written as it is (WriteBOOL).
pub fn input_26(object: u32, flag: u32) -> Vec<u8> {
    Message::Input26 { object, flag }.write()
}

/// SendPlayerToServerInventory_Equip(item, slot): 12/1.
pub fn equip(item: u32, slot: u32) -> Vec<u8> {
    Message::Equip { item, slot }.write()
}

/// 12/7 (the handler's layout; no client sender).
pub fn unequip(item: u32, to: u32) -> Vec<u8> {
    Message::Unequip { item, to }.write()
}

/// SendPlayerToServerGuiInventory_Status(state): 13/1, one BYTE, 1 when `state` is 1.
pub fn inventory_open(state: u32) -> Vec<u8> {
    Message::InventoryOpen { open: u8::from(state == 1) }.write()
}

/// (the end of it): 14/2.
pub fn party_list() -> Vec<u8> {
    Message::PartyList.write()
}

/// : 15/2.
pub fn cheat_2() -> Vec<u8> {
    Message::Cheat2.write()
}

/// : 15/4.
pub fn cheat_4() -> Vec<u8> {
    Message::Cheat4.write()
}

/// 20/3 (the handler's layout; no client sender).
pub fn dialog_reply(owner: u32, link: u32, abort: bool, entry: u32) -> Vec<u8> {
    Message::DialogReply { owner, link, abort: u8::from(abort), entry }.write()
}

/// : 25/2.
pub fn container_close(container: u32, flag: u32) -> Vec<u8> {
    Message::ContainerClose { container, flag }.write()
}

/// : 28/10.
pub fn journal_request() -> Vec<u8> {
    Message::JournalRequest.write()
}

/// : 29/0, from levelup.rs's content (see its `write` for the arguments).
pub fn level_up(m: &super::levelup::LevelUp, new_level: u8, skill_count: u8, feat_delta: u8) -> Vec<u8> {
    super::levelup::write(m, new_level, skill_count, feat_delta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_senders_write_expected_bytes() {
        assert_eq!(attack(6, 0), [0x70, 6, 2, 6, 0, 0, 0, 0, 0]);
        assert_eq!(open_door(0x8000_000a, DOOR_OPEN), [0x70, 6, 3, 0x0a, 0, 0, 0x80, 0x25, 0x27]);
        assert_eq!(use_object(6), [0x70, 6, 0xb, 6, 0, 0, 0]);
        assert_eq!(inventory_open(1), [0x70, 13, 1, 1]);
        assert_eq!(inventory_open(2), [0x70, 13, 1, 0]);
        assert_eq!(container_close(0x8000_0001, 1), [0x70, 25, 2, 1, 0, 0, 0x80, 1, 0, 0, 0]);
        assert_eq!(party_list(), [0x70, 14, 2]);
        assert_eq!(talk(6, true), None);
        assert_eq!(talk(6, false).unwrap(), [0x70, 6, 8, 6, 0, 0, 0]);
    }

    #[test]
    fn the_cast_flags_and_the_lift() {
        // An object only; a location only (z + 0.3 at double precision); both and the last
        // argument; a location shorter than 1e-5 is not sent.
        assert_eq!(cast(0x1c, 1, 0, 0, 0, [0.0; 3], 0x46f), vec![0x70, 6, 0x12, 0x1c, 0, 0, 0, 1, 0, 0, 1, 0x6f, 4, 0, 0]);
        let f = cast(0x1c, 0, 0, 0, 0, [1.0, 2.0, 0.5], INVALID);
        assert_eq!(f[10], 2);
        assert_eq!(&f[11..15], &1.0f32.to_le_bytes());
        assert_eq!(&f[19..23], &((0.5f64 + f64::from(0.3f32)) as f32).to_le_bytes());
        let f = cast(0x1c, 0, 0, 0, 7, [1.0, 2.0, 0.5], 9);
        assert_eq!(f[10], 7);
        assert_eq!(f.len(), 3 + 4 + 4 + 4 + 12);
        assert_eq!(cast(1, 0, 0, 0, 0, [0.001, 0.0, 0.0], INVALID)[10], 0);
        assert_eq!(cast(1, 0, 0, 0, 0, [f32::NAN, 0.0, 0.0], INVALID)[10], 0);
    }

    #[test]
    fn the_item_use_branches() {
        let f = use_item(0x55, 0, 0, 0x7f00_0000, [0.0; 3]);
        assert_eq!(f, vec![0x70, 6, 9, 0x55, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // The droid branch: sub -1 sends BOOL 0 and no byte.
        let f = use_item(0x55, 3, -1, 0x7f00_0000, [0.0; 3]);
        assert_eq!(f.len(), 3 + 4 + 1 + 4 + 4 + 4);
        let f = use_item(0x55, 0, 0, 3, [1.0, 2.0, 0.5]);
        assert_eq!(f.len(), 3 + 4 + 1 + 4 + 1 + 4 + 4 + 4 + 12);
    }

    #[test]
    fn every_message_reads_back_as_written() {
        let all = [
            Message::ServerStatus,
            Message::Upload { minor: 0x13, data: vec![1, 2, 3] },
            Message::Upload { minor: 1, data: Vec::new() },
            Message::LoginReady,
            Message::ModuleReady,
            Message::ModuleSave { number: 3, name: b"a".to_vec(), other: Vec::new() },
            Message::ModuleLoad { number: 3, name: b"a".to_vec(), module: b"b".to_vec() },
            Message::AreaLoaded,
            Message::Attack { target: 0x8000_0001, feat: 8 },
            Message::OpenDoor { door: 7, kind: DOOR_CLOSE },
            Message::UseSkill { skill: 1, sub: 2, target: 3, location: [1, 2, 3] },
            Message::Talk { target: 3 },
            Message::UseItem { item: 1, property: 2, sub: Some(3), target: Some(4), location: Some([5, 6, 7]) },
            Message::UseItem { item: 1, property: 2, sub: None, target: None, location: None },
            Message::Use { target: 3 },
            Message::Unlock { target: 3, item: 4 },
            Message::Cast { spell: 9, a: 1, b: 2, c: 3, last: true, target: Some(5), location: Some([1, 2, 3]) },
            Message::Cast { spell: 9, a: 1, b: 2, c: 3, last: false, target: None, location: None },
            Message::AbortDrive,
            Message::GiveItem { from: 1, item: 2, to: 3, count: 4 },
            Message::Input25 { target: 3 },
            Message::Input26 { object: 3, flag: 1 },
            Message::Equip { item: 3, slot: 0x400 },
            Message::Unequip { item: 3, to: 4 },
            Message::InventoryOpen { open: 1 },
            Message::PartyList,
            Message::Cheat2,
            Message::Cheat4,
            Message::DialogReply { owner: 0x8000_0042, link: 2, abort: 0, entry: 5 },
            Message::ContainerClose { container: 3, flag: 1 },
            Message::JournalRequest,
        ];
        for m in &all {
            let frame = m.write();
            assert_eq!(Message::read(&frame).as_ref(), Some(m), "{frame:02x?}");
            // A byte too many or too few is not the message.
            let mut long = frame.clone();
            long.push(0);
            assert_eq!(Message::read(&long), None, "{m:?} long");
            if frame.len() > 3 {
                assert_eq!(Message::read(&frame[..frame.len() - 1]), None, "{m:?} short");
            }
        }
        // Every (major, minor) the senders use is covered, bar the level-up (levelup.rs).
        for &(major, minor) in SENT {
            if major != 29 {
                assert!(all.iter().any(|m| m.kind() == (major, minor)), "{major}/{minor:#x}");
            }
        }
    }

    #[test]
    fn the_dialog_reply_is_what_coop_talk_has() {
        // coop_talk.rs's reply_payload: the object, a DWORD, a BYTE, a DWORD.
        let f = dialog_reply(0x8000_0042, 2, false, 5);
        assert_eq!(&f[..3], &[0x70, 20, 3]);
        assert_eq!(f.len(), 3 + 13);
        assert_eq!(&f[3..7], &0x8000_0042u32.to_le_bytes());
        assert_eq!(&f[7..11], &2u32.to_le_bytes());
        assert_eq!(f[11], 0);
        assert_eq!(&f[12..16], &5u32.to_le_bytes());
    }
}
