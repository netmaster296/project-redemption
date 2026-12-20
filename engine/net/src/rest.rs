//! The linear writers are described by a table, [`PLAIN`]: the frame's major and minor, whether
//! the first stack argument is a player id or a CSWSPlayer (whose id is at +4), the arguments the
//! writes read, and what the function returns. [`plain`] builds the frame from the arguments.
//! The ones with a branch or a loop are functions of their own below.
//!
//! WriteFLOAT callers load every float with fld/fstp first, so a signaling NaN goes out
//! quiet: the float arguments are raw bits (`u32`).

use crate::loc::LocWire;
use crate::write::{INVALID_OBJECT, Writer, header_only, x87_round_trip};

/// What one write takes from the stack argument it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// WriteBOOL: the argument's four bytes.
    Bool,
    Byte,
    /// WriteDWORD and the INT writer: four bytes.
    Dword,
    /// : a server object id as the client knows it.
    Obj,
    /// WriteFLOAT of a float the caller loaded with fld.
    Float,
    /// WriteCExoString of the CExoString the argument points at (the next of `texts`).
    Text,
    Word,
}

/// Who the frame goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The first argument is the player id itself.
    Id,
    /// The first argument is a CSWSPlayer; its id is the DWORD at +4.
    Player,
}

/// What the writer returns after a successful send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ret {
    /// What SendServerToPlayerMessage returned.
    Send,
    /// A constant 1.
    One,
}

/// A linear writer: `Kind`s read from the argument at the index (0 is the first, the player).
#[derive(Clone, Copy, Debug)]
pub struct Plain {
    pub name: &'static str,
    pub address: u32,
    pub major: u8,
    /// The minor, unless `minor_arg` says it is an argument's low byte.
    pub minor: u8,
    pub minor_arg: Option<u8>,
    pub to: To,
    pub ret: Ret,
    pub args: u8,
    pub fields: &'static [(Kind, u8)],
}

#[allow(clippy::too_many_arguments)]
const fn p(name: &'static str, address: u32, major: u8, minor: u8, to: To, ret: Ret, args: u8, fields: &'static [(Kind, u8)]) -> Plain {
    Plain { name, address, major, minor, minor_arg: None, to, ret, args, fields }
}

use Kind::{Bool, Byte, Dword, Float, Obj, Text, Word};
use Ret::{One, Send};
use To::{Id, Player};

/// The linear writers.
pub const PLAIN: &[Plain] = &[
    p("ambient 0x28/1", 0x0064_d1a0, 0x28, 1, Id, Send, 2, &[(Bool, 1)]),
    p("ambient 0x28/2", 0x0064_d200, 0x28, 2, Id, Send, 2, &[(Dword, 1)]),
    p("ambient 0x28/3", 0x0064_d260, 0x28, 3, Id, Send, 4, &[(Bool, 1), (Dword, 2), (Bool, 3)]),
    p("ambient 0x28/4", 0x0064_d2e0, 0x28, 4, Id, Send, 2, &[(Bool, 1)]),
    p("ambient 0x28/5", 0x0064_d340, 0x28, 5, Id, Send, 2, &[(Dword, 1)]),
    p("ambient 0x28/6", 0x0064_d3a0, 0x28, 6, Id, Send, 2, &[(Bool, 1)]),
    p("ambient 0x28/7", 0x0064_d400, 0x28, 7, Id, Send, 3, &[(Bool, 1), (Dword, 2)]),
    p("ambient 0x28/8", 0x0064_d470, 0x28, 8, Id, Send, 3, &[(Bool, 1), (Dword, 2)]),
    // The inventory cancels (major 0xc); EquipCancel (minor 2) also calls after
    // the send and returns 1 (`EQUIP_CANCEL`).
    p("inventory cancel 0xc/3", 0x0064_6d30, 0xc, 3, Id, Send, 2, &[(Obj, 1)]),
    p("SendServerToPlayerInventory_DropCancel", 0x0064_6d90, 0xc, 4, Id, Send, 2, &[(Obj, 1)]),
    p("SendServerToPlayerInventory_EquipCancel", 0x0064_6df0, 0xc, 2, Id, One, 3, &[(Obj, 1), (Dword, 2)]),
    p("inventory cancel 0xc/5", 0x0064_6e80, 0xc, 5, Id, Send, 2, &[(Obj, 1)]),
    p("SendServerToPlayerInventory_PickupCancel", 0x0064_6ee0, 0xc, 6, Id, Send, 2, &[(Obj, 1)]),
    p("inventory cancel 0xc/7", 0x0064_6f40, 0xc, 7, Id, Send, 4, &[(Obj, 1), (Bool, 2), (Bool, 3)]),
    p("SendServerToPlayerInventory_UnequipCancel", 0x0064_6fc0, 0xc, 8, Id, Send, 2, &[(Obj, 1)]),
    // LearnScroll: major 0xc, the minor is the third argument's low byte; returns 1.
    Plain { minor_arg: Some(2), ..p("SendServerToPlayerInventory_LearnScroll", 0x0064_d720, 0xc, 0, Id, One, 3, &[(Obj, 1)]) },
    // The sound messages (major 0x17) and 9/7.
    p("sound 0x17/2", 0x0063_aec0, 0x17, 2, Player, Send, 2, &[(Obj, 1)]),
    p("sound 0x17/3", 0x0063_af30, 0x17, 3, Player, Send, 2, &[(Obj, 1)]),
    p("sound 0x17/5", 0x0063_afa0, 0x17, 5, Player, Send, 5, &[(Obj, 1), (Float, 2), (Float, 3), (Float, 4)]),
    p("chat-side 9/7", 0x0063_ae30, 9, 7, Id, Send, 3, &[(Obj, 1), (Text, 2)]),
    // Module, area and status frames.
    p("0x10/2", 0x0063_7040, 0x10, 2, Player, Send, 2, &[(Byte, 1)]),
    p("bare 2/0x10", 0x0063_7180, 2, 0x10, Id, Send, 1, &[]),
    p("bare 3/6", 0x0063_74b0, 3, 6, Player, Send, 1, &[]),
    p("SendServerToPlayerModule_DumpPlayer bare 3/8", 0x0063_75f0, 3, 8, Player, Send, 1, &[]),
    p("SendServerToPlayerSaveLoad_Status 0x2d/1", 0x0063_74e0, 0x2d, 1, Player, Send, 3, &[(Byte, 1), (Dword, 2)]),
    p("SendServerToPlayerArea_Weather 4/4", 0x0063_7c60, 4, 4, Player, Send, 4, &[(Byte, 1), (Bool, 2), (Byte, 3)]),
    // Containers, GUI and the rest.
    p("SendServerToPlayerGuiContainerObject_Open 0x19/1", 0x0064_b620, 0x19, 1, Player, Send, 3, &[(Obj, 1), (Dword, 2)]),
    p("SendServerToPlayerShutDownServer 0x2f/0", 0x0064_d790, 0x2f, 0, Id, One, 2, &[(Dword, 1)]),
    p("bare 0x24/2", 0x0064_d7f0, 0x24, 2, Id, One, 1, &[]),
    p("SendServerToPlayerGUICharacterSheet_NotPermitted 0x15/2", 0x0064_db50, 0x15, 2, Id, Send, 2, &[(Obj, 1)]),
    p("SendServerToPlayerCheatNasty 0xf/0xb", 0x0064_b1b0, 0xf, 0xb, Id, Send, 2, &[(Obj, 1)]),
    p("0x20/1", 0x0064_c590, 0x20, 1, Player, Send, 3, &[(Obj, 1), (Bool, 2)]),
    p("0x20/4", 0x0064_c600, 0x20, 4, Player, Send, 6, &[(Float, 1), (Float, 2), (Float, 3), (Text, 4), (Dword, 5)]),
    // The journal's small frames (major 0x1c).
    p("journal remove quest 0x1c/7", 0x0064_b900, 0x1c, 7, Player, Send, 2, &[(Text, 1)]),
    p("journal 0x1c/2", 0x0064_ba90, 0x1c, 2, Player, Send, 5, &[(Dword, 1), (Dword, 2), (Dword, 3), (Dword, 4)]),
    p("journal 0x1c/3", 0x0064_bb30, 0x1c, 3, Player, Send, 2, &[(Dword, 1)]),
    p("journal 0x1c/4", 0x0064_bba0, 0x1c, 4, Player, Send, 2, &[(Dword, 1)]),
    Plain { minor_arg: Some(2), ..p("SendServerToPlayerChat_StrRef 9/minor", 0x0063_b050, 9, 0, Id, Send, 4, &[(Obj, 1), (Dword, 3)]) },
    p("0x16/0", 0x0063_b2a0, 0x16, 0, Id, Send, 3, &[(Obj, 1), (Word, 2)]),
    p("0x32/1", 0x0063_9ea0, 0x32, 1, Id, Send, 3, &[(Dword, 1), (Text, 2)]),
    p("journal world entry 0x1c/1", 0x0064_b990, 0x1c, 1, Player, Send, 6, &[(Dword, 1), (Text, 2), (Text, 3), (Dword, 4), (Dword, 5)]),
];

/// EquipCancel, which calls (on the server app's `+8` object) with the player id and 0
/// after its send.
pub const EQUIP_CANCEL: u32 = 0x0064_6df0;

/// The table's entry at `address`.
pub fn find(address: u32) -> Option<&'static Plain> {
    PLAIN.iter().find(|p| p.address == address)
}

impl Plain {
    /// The minor this call sends.
    pub fn minor_of(&self, args: &[u32]) -> u8 {
        self.minor_arg.map_or(self.minor, |i| args[i as usize] as u8)
    }

    /// The player the frame goes to: the first argument, or the id read from the CSWSPlayer.
    pub fn target(&self, first: u32, player_id: u32) -> u32 {
        match self.to {
            To::Id => first,
            To::Player => player_id,
        }
    }
}

/// The frame a linear writer sends for `args` (the stack arguments in order, the player or its
/// id first) and the `texts` its Text fields point at, in order. A bare frame is the 3-byte
/// header, which SendServerToPlayerMessage makes without a buffer.
pub fn plain(spec: &Plain, args: &[u32], texts: &[&[u8]]) -> Vec<u8> {
    let minor = spec.minor_of(args);
    if spec.fields.is_empty() {
        return header_only(spec.major, minor);
    }
    let mut w = Writer::new();
    let mut text = texts.iter();
    for &(kind, at) in spec.fields {
        let v = args[at as usize];
        match kind {
            Kind::Bool => w.boolean(v),
            Kind::Byte => w.byte(v as u8),
            Kind::Dword => w.dword(v),
            Kind::Obj => w.object_id(v),
            Kind::Float => w.dword(x87_round_trip(v)),
            Kind::Text => w.exo_string(text.next().copied().unwrap_or(&[])),
            Kind::Word => w.word(v as u16),
        }
    }
    w.finish(spec.major, minor)
}

// --- the writers with a branch or a loop ---------------------------------------------------

pub fn camera_change_location(mask: u8, floats: [u32; 3], byte: u8) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(mask);
    for (bit, f) in [1u8, 2, 4].into_iter().zip(floats) {
        if mask & bit != 0 {
            w.dword(x87_round_trip(f));
        }
    }
    if mask & 8 != 0 {
        w.byte(byte);
    }
    w.finish(0x10, 1)
}

pub fn module_2_0a(ints: &[u32], bytes: &[u8], last: u32) -> Vec<u8> {
    let n = ints.len().min(bytes.len()).min(255);
    let mut w = Writer::new();
    w.byte(n as u8);
    for i in 0..n {
        w.dword(ints[i]);
        w.byte(bytes[i]);
    }
    w.dword(last);
    w.finish(2, 0xa)
}

pub fn frame_0x18(object: u32, byte: u8, mask: u8, values: &[u8; 8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.object_id(object);
    w.byte(byte);
    w.byte(mask);
    for (i, &v) in values.iter().enumerate() {
        if mask & (1 << i) != 0 {
            w.byte(v);
        }
    }
    w.finish(0x18, 1)
}

pub fn gui_timing(on: u32, byte: u8, dword: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.boolean(on);
    if on != 0 {
        w.dword(dword);
        w.byte(byte);
    }
    w.finish(0x30, 1)
}

pub fn journal_9(flag: u32) -> Vec<u8> {
    let mut w = Writer::new();
    if flag != 0 {
        w.boolean(1);
        w.boolean(1);
        w.dword(0);
    } else {
        w.boolean(0);
    }
    w.finish(0x1c, 9)
}

pub fn journal_5() -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(1);
    w.finish(0x1c, 5)
}

pub fn bare_0x1d(flag: u32) -> Vec<u8> {
    header_only(0x1d, if flag != 0 { 1 } else { 2 })
}

/// Which pop-up a panel number selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopUp {
    /// 0x24 / 1: BOOL, BOOL, INT, STR.
    Full,
    /// 0x24 / 3: STR.
    TextOnly,
}

pub fn pop_up_kind(panel: u32, first: u32, second: u32) -> Option<PopUp> {
    if panel == first {
        Some(PopUp::Full)
    } else if panel == second {
        Some(PopUp::TextOnly)
    } else {
        None
    }
}

/// The pop-up's frame.
pub fn pop_up(kind: PopUp, bool_a: u32, bool_b: u32, int: u32, text: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    match kind {
        PopUp::Full => {
            w.boolean(bool_a);
            w.boolean(bool_b);
            w.dword(int);
            w.exo_string(text);
            w.finish(0x24, 1)
        }
        PopUp::TextOnly => {
            w.exo_string(text);
            w.finish(0x24, 3)
        }
    }
}

// --- 5/3: the object effect ------------------------------------------------------------------

/// CLoopingVisualEffect::GetIsBeam: the effect ids that are beams.
pub fn is_beam(effect: u16) -> bool {
    matches!(effect, 0x7f5 | 0x7f6 | 0x1770 | 0x7ea | 0x7eb | 0x7ec | 0x801..=0x805 | 0xfc5 | 0x7ed | 0x80d | 0x811 | 0x812 | 0x814 | 0x815)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectEffect {
    /// + 0xc.
    pub effect: u16,
    /// + 0x10: the object the effect is on (OBJID); + 0x14 the target; + 0x18 a third object.
    pub subject: u32,
    pub target: u32,
    pub third: u32,
    /// + 0x1c and + 0x20.
    pub byte_1c: u8,
    pub byte_20: u8,
    /// + 0x24, + 0x28, + 0x2c: the position used when the subject has no object.
    pub position: [u32; 3],
    /// + 0x30: sent after a beam's target position when the subject is OBJECT_INVALID.
    pub float_30: u32,
    /// The subject's position, when the subject's id finds
    /// an object.
    pub subject_position: Option<[u32; 3]>,
    /// The target's, when the target's id finds an object.
    pub target_position: Option<[u32; 3]>,
}

/// : 5 / 3, OBJID subject, WORD effect, three FLOATs (the subject's position, else
/// the arguments'); for a beam (GetIsBeam) also OBJID target, OBJID third, BYTE, BYTE, three
/// FLOATs (the target's position) and, when the subject is OBJECT_INVALID (0x7f000000), the
/// FLOAT at + 0x30. A beam whose target has no object reads a null pointer in the game: `None`.
pub fn object_effect(e: &ObjectEffect) -> Option<Vec<u8>> {
    let mut w = Writer::new();
    w.object_id(e.subject);
    w.word(e.effect);
    for c in e.subject_position.unwrap_or(e.position) {
        w.dword(x87_round_trip(c));
    }
    if is_beam(e.effect) {
        let target = e.target_position?;
        w.object_id(e.target);
        w.object_id(e.third);
        w.byte(e.byte_1c);
        w.byte(e.byte_20);
        for c in target {
            w.dword(x87_round_trip(c));
        }
        if e.subject == INVALID_OBJECT {
            w.dword(x87_round_trip(e.float_30));
        }
    }
    Some(w.finish(5, 3))
}

// --- the journal's wire bytes ---------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalAddQuest {
    pub plot: Vec<u8>,
    pub state: i32,
    pub priority: u32,
    pub picture: u16,
    pub end: u32,
    pub date: u32,
    pub time: u32,
    pub name: LocWire,
    pub text: LocWire,
    pub plot_index: i32,
    pub planet: i32,
    pub xp: i32,
}

/// 0x1c / 6: LOC name, LOC text, DWORD date, DWORD time, STR plot, INT state, DWORD priority,
/// WORD picture, BOOL end, INT plot index, INT planet, INT xp.
pub fn journal_add_quest(q: &JournalAddQuest) -> Vec<u8> {
    let mut w = Writer::new();
    w.loc(&q.name);
    w.loc(&q.text);
    w.dword(q.date);
    w.dword(q.time);
    w.exo_string(&q.plot);
    w.dword(q.state as u32);
    w.dword(q.priority);
    w.word(q.picture);
    w.boolean(q.end);
    w.dword(q.plot_index as u32);
    w.dword(q.planet as u32);
    w.dword(q.xp as u32);
    w.finish(0x1c, 6)
}

pub fn journal_updated(first: u32, end: u32, name: &LocWire) -> Vec<u8> {
    let mut w = Writer::new();
    w.loc(name);
    w.boolean(first);
    w.boolean(end);
    w.finish(0x1c, 0xc)
}

// --- the chat dispatch's plan -----------------------------------------------------------------

/// How far Talk (volume 1) and Whisper (volume 3) carry: the floats at (1000.0) and
/// (3.0) that SendServerToPlayerChatMessage squares.
pub const TALK_RANGE: f32 = 1000.0;
pub const WHISPER_RANGE: f32 = 3.0;

/// A player the dispatch walks: its id and, when it has a game object, that object's area and
/// position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub player: u32,
    pub body: Option<(u32, [f32; 3])>,
}

/// The players a Talk or Whisper reaches, in the player list's order: those with a game object in
/// the speaker's area whose squared distance from the speaker is within `range` squared. The game
/// subtracts the speaker's position from the listener's, adds the three squares (x87, stored as a
/// float) and compares that with the range squared (also stored as a float), `<=`.
/// SendServerToPlayerChat_Talk or _Whisper then goes to each of them, and the speaker's object
/// also BroadcastDialogs (a world effect this does not model).
pub fn chat_listeners(speaker_area: u32, speaker: [f32; 3], range: f32, listeners: &[Listener]) -> Vec<u32> {
    let limit = range * range;
    listeners
        .iter()
        .filter_map(|l| {
            let (area, pos) = l.body?;
            let d = [pos[0] - speaker[0], pos[1] - speaker[1], pos[2] - speaker[2]];
            let sum = (d[0] as f64 * d[0] as f64 + d[1] as f64 * d[1] as f64 + d[2] as f64 * d[2] as f64) as f32;
            (area == speaker_area && sum <= limit).then_some(l.player)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_layouts() {
        let s = find(0x0064_d260).unwrap();
        assert_eq!(plain(s, &[7, 1, 0x1234, 0], &[]), b"P\x28\x03\x01\0\0\0\x34\x12\0\0\0\0\0\0".to_vec());
        let bare = find(0x0064_d7f0).unwrap();
        assert_eq!(plain(bare, &[3], &[]), vec![b'P', 0x24, 2]);
    }

    #[test]
    fn learn_scroll_takes_its_minor_from_an_argument() {
        let s = find(0x0064_d720).unwrap();
        assert_eq!(plain(s, &[1, 5, 0x1234_5602], &[]), vec![b'P', 0xc, 2, 5, 0, 0, 0x80]);
    }

    #[test]
    fn the_table_is_consistent() {
        let mut seen = std::collections::HashSet::new();
        for s in PLAIN {
            assert!(seen.insert(s.address), "{}", s.name);
            assert!(s.fields.iter().all(|&(_, at)| at < s.args), "{}", s.name);
            assert!(s.minor_arg.is_none_or(|i| i < s.args), "{}", s.name);
            let args = vec![0; s.args as usize];
            let texts = s.fields.iter().filter(|f| f.0 == Kind::Text).count();
            let frame = plain(s, &args, &vec![&b"x"[..]; texts]);
            assert_eq!(frame[..3], [b'P', s.major, s.minor_of(&args)], "{}", s.name);
        }
    }

    #[test]
    fn beams() {
        assert!((0x801..=0x805).all(is_beam) && is_beam(0xfc5) && !is_beam(0x800) && !is_beam(0x813));
    }

    #[test]
    fn object_effect_layouts() {
        let mut e = ObjectEffect { effect: 0x10, subject: 5, position: [1, 2, 3], ..Default::default() };
        assert_eq!(object_effect(&e).unwrap().len(), 3 + 4 + 2 + 12);
        e.subject_position = Some([9, 9, 9]);
        assert_eq!(&object_effect(&e).unwrap()[9..13], &[9, 0, 0, 0]);
        e.effect = 0x801;
        assert_eq!(object_effect(&e), None);
        e.target_position = Some([4, 5, 6]);
        assert_eq!(object_effect(&e).unwrap().len(), 3 + 4 + 2 + 12 + 8 + 2 + 12);
        e.subject = INVALID_OBJECT;
        assert_eq!(object_effect(&e).unwrap().len(), 3 + 4 + 2 + 12 + 8 + 2 + 12 + 4);
    }

    #[test]
    fn the_chat_listeners() {
        let at = |player, area, x| Listener { player, body: Some((area, [x, 0.0, 0.0])) };
        let ls = [at(1, 7, 3.0), at(2, 7, 3.01), at(3, 8, 0.0), Listener { player: 4, body: None }, at(5, 7, -1000.0)];
        assert_eq!(chat_listeners(7, [0.0; 3], WHISPER_RANGE, &ls), vec![1]);
        assert_eq!(chat_listeners(7, [0.0; 3], TALK_RANGE, &ls), vec![1, 2, 5]);
    }

    #[test]
    fn small_branches() {
        assert_eq!(gui_timing(0, 9, 9), vec![b'P', 0x30, 1, 0, 0, 0, 0]);
        assert_eq!(gui_timing(1, 7, 0x100).len(), 3 + 4 + 4 + 1);
        assert_eq!(frame_0x18(1, 2, 0x05, &[10, 11, 12, 13, 14, 15, 16, 17])[3 + 4 + 1..], [5, 10, 12]);
        assert_eq!(module_2_0a(&[1, 2], &[3, 4], 5).len(), 3 + 1 + 2 * 5 + 4);
        assert_eq!(pop_up_kind(1, 0, 1), Some(PopUp::TextOnly));
        assert_eq!(pop_up_kind(2, 0, 1), None);
        assert_eq!(bare_0x1d(7), vec![b'P', 0x1d, 1]);
    }

    #[test]
    fn chat_strref_and_0x16_and_the_camera_lay_out_as_expected() {
        let spec = find(0x0063_b050).unwrap();
        assert_eq!(plain(spec, &[1, 5, 0xabcd_0003, 0x1234], &[]), [b'P', 9, 3, 5, 0, 0, 0x80, 0x34, 0x12, 0, 0]);
        let spec = find(0x0063_b2a0).unwrap();
        assert_eq!(plain(spec, &[1, 0x7f00_0000, 0xffff_0102], &[]), [b'P', 0x16, 0, 0, 0, 0, 0x7f, 2, 1]);
        assert_eq!(camera_change_location(0, [1, 2, 3], 9), [b'P', 0x10, 1, 0]);
        assert_eq!(camera_change_location(0x0d, [0x3f80_0000, 2, 0x7f80_0001], 9), [b'P', 0x10, 1, 0x0d, 0, 0, 0x80, 0x3f, 1, 0, 0xc0, 0x7f, 9]);
    }
}
