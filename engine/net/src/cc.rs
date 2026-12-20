//! CSWSMessage::SendServerToPlayerCCMessage: the combat and feedback messages
//! major 0x12, the minor being the kind, the fields from a CSWCCMessageData.

use crate::loc::LocWire;
use crate::write::{INVALID_OBJECT, Writer};

pub const MAJOR: u8 = 0x12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CcData {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub strings: Vec<Vec<u8>>,
    pub objects: Vec<u32>,
}

impl CcData {
    pub fn int(&self, i: usize) -> i32 {
        self.ints.get(i).copied().unwrap_or(0)
    }
    fn u(&self, i: usize) -> u32 {
        self.int(i) as u32
    }
    pub fn float(&self, i: usize) -> f32 {
        self.floats.get(i).copied().unwrap_or(0.0)
    }
    pub fn string(&self, i: usize) -> &[u8] {
        self.strings.get(i).map(Vec::as_slice).unwrap_or(b"")
    }
    pub fn object(&self, i: usize) -> u32 {
        self.objects.get(i).copied().unwrap_or(INVALID_OBJECT)
    }
}

/// What else the writer reads: the combat debug log flag (written with
/// WriteBOOL as is) and the items' names (CServerExoApp::GetItemByGameObjectID, then
/// WriteCExoLocStringServer of the item's with gender 0; None for no such item).
pub trait CcWorld {
    fn combat_debug_log(&self) -> u32;
    fn item_name(&self, id: u32) -> Option<LocWire>;
}

/// What the writer does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cc {
    /// Sends this frame (and returns what the send returns).
    Send(Vec<u8>),
    /// Sends nothing and returns this.
    Nothing(u32),
    /// A kind whose frame isn't built from its inputs: the game's.
    Stale,
}

/// Feedback kind 0xb's sub-kinds (integer 9) that send no object id.
const FEEDBACK_NO_OBJECT: &[i32] = &[0x32, 0x33, 0xa0, 0xa1, 0xa2, 0xa4, 0xa5, 0xa3];
const FEEDBACK_INT0: &[i32] = &[1, 5, 0x47, 0x6c, 0x94, 0x95, 0x97, 0xe4, 0xb6, 0xb7, 0xde, 0xe9, 0xea];
const FEEDBACK_INT1: &[i32] = &[0x3e, 0x44, 0x3f, 0x42, 0x40, 0x43, 0x45, 0x46, 0x47, 0x6c, 0x8e];
const FEEDBACK_INT2: &[i32] = &[0x3e, 0x42, 0x43, 0x46, 0x8e];

/// The writer's answer for `kind` and `data` (None: a null CSWCCMessageData).
pub fn build(kind: u8, data: Option<&CcData>, world: &impl CcWorld) -> Cc {
    let Some(d) = data else { return Cc::Nothing(0) };
    let mut w = Writer::new();
    // The 15 optional WORDs of kinds 2 and 3: BOOL 0 for a negative value, else BOOL 1 + WORD.
    let optional_words = |w: &mut Writer| {
        for i in 0..15 {
            let v = d.int(i);
            if v < 0 {
                w.boolean(0);
            } else {
                w.boolean(1);
                w.word(v as u16);
            }
        }
    };
    match kind {
        1 => {
            w.object_id(d.object(0));
            w.dword(d.u(0));
        }
        2 => {
            w.object_id(d.object(0));
            optional_words(&mut w);
        }
        3 => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            optional_words(&mut w);
            let log = world.combat_debug_log();
            w.boolean(log);
            if log != 0 {
                w.exo_string(d.string(0));
            }
        }
        4 => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            w.dword(d.u(0));
        }
        // the engine sends 5 and 6 from without CreateWriteMessage: the buffer as the caller left it.
        5 | 6 => return Cc::Stale,
        7 => {
            for i in 0..6 {
                w.byte(d.int(i) as u8);
            }
            w.object_id(d.u(6));
        }
        8 => {
            w.object_id(d.object(0));
            w.object_id(d.object(2));
            w.dword(d.u(0));
            let item = d.object(1);
            if item == INVALID_OBJECT {
                w.boolean(0);
            } else {
                w.boolean(1);
                if let Some(name) = world.item_name(item) {
                    w.loc(&name);
                }
            }
            for i in 1..=5 {
                w.dword(d.u(i));
            }
        }
        9 => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            w.dword(d.u(0));
            w.byte(d.int(1) as u8);
            w.byte(d.int(2) as u8);
            w.byte(d.int(3) as u8);
            w.boolean(d.u(4));
            w.byte(d.int(5) as u8);
            w.dword(d.u(6));
        }
        10 => {
            w.object_id(d.object(0));
            w.byte(d.int(0) as u8);
        }
        0xb => feedback(&mut w, d, world),
        0xc => {
            w.exo_string(d.string(0));
            for i in 0..3 {
                w.dword(d.u(i));
            }
        }
        0xd => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            w.byte(d.int(0) as u8);
            w.byte(d.int(1) as u8);
            w.byte(d.int(2) as u8);
            w.boolean(d.u(3));
            if d.int(4) < 1 {
                w.boolean(0);
            } else {
                w.boolean(1);
                w.byte(d.int(4) as u8);
            }
        }
        0xe => {
            w.object_id(d.object(0));
            w.byte(d.int(0) as u8);
            w.byte(d.int(1) as u8);
        }
        0xf => {
            w.object_id(d.object(0));
            let n = d.int(0) as u8;
            w.byte(n);
            for i in 0..n as usize {
                w.word(d.int(i + 1) as u16);
            }
        }
        0x10 => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            w.boolean(d.u(0));
            for i in 1..=10 {
                w.word(d.int(i) as u16);
            }
        }
        0x11 => {
            if d.int(2) == 0 {
                return Cc::Nothing(1);
            }
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            for i in 0..3 {
                w.byte(d.int(i) as u8);
            }
        }
        0x12 => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            w.dword(d.u(0));
            w.word(d.int(1) as u16);
            for i in 2..=8 {
                w.dword(d.u(i));
            }
            for i in 9..=11 {
                w.boolean(d.u(i));
            }
        }
        0x13 => {
            w.object_id(d.object(0));
            w.object_id(d.object(1));
            for i in 0..3 {
                w.word(d.int(i) as u16);
            }
        }
        0x14 => (0..=0x1e).for_each(|i| w.dword(d.u(i))),
        0x15 => (0..7).for_each(|i| w.dword(d.u(i))),
        0x16 => (0..9).for_each(|i| w.dword(d.u(i))),
        0x17 => (0..0x1f).for_each(|i| w.dword(d.u(i))),
        0x19 => {
            w.object_id(d.object(0));
            (0..9).for_each(|i| w.dword(d.u(i)));
        }
        0x1a => {
            w.object_id(d.object(0));
            (0..=0x10).for_each(|i| w.dword(d.u(i)));
        }
        0x1b => {
            w.object_id(d.object(0));
            w.dword(d.u(0));
        }
        _ => return Cc::Stale,
    }
    Cc::Send(w.finish(MAJOR, kind))
}

/// Kind 0xb, the feedback message (CSWSCreature::SendFeedbackMessage): WORD sub-kind (integer
/// 9), then fields by sub-kind.
fn feedback(w: &mut Writer, d: &CcData, world: &impl CcWorld) {
    let sub = d.int(9);
    w.word(sub as u16);
    if d.object(0) != INVALID_OBJECT && !FEEDBACK_NO_OBJECT.contains(&sub) {
        w.object_id(d.object(0));
    }
    if FEEDBACK_INT0.contains(&sub) {
        w.dword(d.u(0));
    }
    if FEEDBACK_INT1.contains(&sub) {
        w.dword(d.u(1));
    }
    if FEEDBACK_INT2.contains(&sub) {
        w.dword(d.u(2));
    }
    if sub == 0x8e {
        w.float_via_x87(d.float(0));
    }
    let item_name = |w: &mut Writer, id: u32| {
        if let Some(name) = world.item_name(id) {
            w.boolean(1);
            w.loc(&name);
        }
    };
    if sub == 0x32 || sub == 0x33 {
        item_name(w, d.object(0));
    }
    if sub == 4 || sub == 0x2f {
        item_name(w, d.object(1));
    }
    if sub == 0x5d && d.object(0) != INVALID_OBJECT {
        w.dword(d.u(0));
    }
    if sub == 0x5e && d.object(0) != INVALID_OBJECT {
        w.exo_string(d.string(0));
    }
    if sub == 0xa0 {
        w.object_id(d.object(1));
        w.exo_string(d.string(0));
        w.exo_string(d.string(1));
        w.dword(d.u(0));
    }
    if (0xa1..=0xa5).contains(&sub) {
        w.object_id(d.object(1));
        w.exo_string(d.string(1));
        w.dword(d.u(0));
        w.dword(d.u(1));
        if sub == 0xa3 {
            w.exo_string(d.string(2));
            w.dword(d.u(2));
            w.dword(d.u(3));
        }
    }
    if sub == 0xcc {
        w.exo_string(d.string(0));
    }
    if sub == 0x8f {
        w.dword(d.u(0));
    }
}
