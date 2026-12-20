//! CSWSAreaOfEffectObject (0x2d0 bytes): a lasting spell's area. Loaded from a GIT
//! "AreaEffectList" struct by LoadEffect.

use crate::gff::{Reader, Reads};
use crate::object::{self, INVALID, Object, ObjectId};

/// The low dword of `fistp` with the rounding forced to truncation (the game's `(int)` of a double).
fn ftol_low(x: f64) -> u32 {
    if x.is_finite() && x.abs() < 9.2e18 { (x.trunc() as i64) as u32 } else { 0 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaOfEffect {
    pub object: Object,
    /// CSWSObject.
    pub meta_magic: u8,
    pub area_effect_id: u32,
    /// 0 a circle, 1 a rectangle.
    pub shape: u8,
    pub spell_id: u32,
    /// Float bits: a circle's radius, or a rectangle's half-diagonal.
    pub radius: u32,
    pub width: u32,
    pub length: u32,
    pub creator: u32,
    pub linked_to_object: u32,
    pub last_entered: u32,
    pub last_left: u32,
    pub spell_save_dc: u32,
    pub spell_level: u32,
    pub last_heartbeat_day: u32,
    pub last_heartbeat_time: u32,
    pub duration: u32,
    pub duration_type: u8,
    /// Not the game's: SetShape allocated a rectangle's corners (their array isn't modelled).
    pub corners_pending: bool,
    /// (u16): where GetFirst/GetNextInPersistentObject's walk of the area's object list
    /// goes on from (0: not started or finished).
    pub walk_index: u16,
    /// eight bytes each: the scripts, OnHeartbeat, (OnUserDefined) OnEnter, OnExit
    /// (`script_slot`), as resref text; empty for none.
    pub scripts: [Vec<u8>; 4],
    /// : a rectangle's four corners, the 48 bytes SetShape allocates and AddToArea fills
    /// (float bits); None before SetShape (and for a circle).
    pub corners: Option<[[u32; 3]; 4]>,
    /// (CSWSObject): the world time (calendar day, time of day) of the last AIUpdate
    /// the constructor sets it to the time it ran.
    pub last_ai: [u32; 2],
    /// (CSWSObject): the milliseconds between the last two AIUpdates.
    pub ai_elapsed: u32,
}

/// The slots of `AreaOfEffect::scripts`: LoadAreaEffect's HEARTBEAT 0, ONENTER 2
/// and ONEXIT 3; CSWSArea::ApplyEffect's effect strings 0, 1 and 2 go to 2, 0 and 3.
pub mod script_slot {
    pub const HEARTBEAT: usize = 0;
    pub const USER_DEFINED: usize = 1;
    pub const ON_ENTER: usize = 2;
    pub const ON_EXIT: usize = 3;
    /// The effect string (EffectAreaOfEffect's OnEnter 0, Heartbeat 1, OnExit 2) to its slot.
    pub const OF_EFFECT_STRING: [usize; 3] = [ON_ENTER, HEARTBEAT, ON_EXIT];
}

impl AreaOfEffect {
    /// An area of effect before LoadEffect. Its constructor isn't modelled: LoadEffect sets
    /// every field here from the struct or a fixed default, so these are only placeholders.
    pub fn new(id: ObjectId) -> AreaOfEffect {
        AreaOfEffect {
            object: Object::new(id),
            meta_magic: 0,
            area_effect_id: 0,
            shape: 0,
            spell_id: 0,
            radius: 0,
            width: 0,
            length: 0,
            creator: 0,
            linked_to_object: 0,
            last_entered: 0,
            last_left: 0,
            spell_save_dc: 0,
            spell_level: 0,
            last_heartbeat_day: 0,
            last_heartbeat_time: 0,
            duration: 0,
            duration_type: 0,
            corners_pending: false,
            walk_index: 0,
            scripts: Default::default(),
            corners: None,
            last_ai: [0; 2],
            ai_elapsed: 0,
        }
    }

    pub fn constructed(id: ObjectId, now: (u32, u32)) -> AreaOfEffect {
        AreaOfEffect {
            creator: INVALID.0,
            linked_to_object: INVALID.0,
            last_entered: INVALID.0,
            last_left: INVALID.0,
            spell_id: u32::MAX,
            spell_save_dc: 0xe,
            spell_level: 0,
            duration_type: 2,
            last_ai: [now.0, now.1],
            ..AreaOfEffect::new(id)
        }
    }

    pub fn set_duration(&mut self, duration_type: u8, seconds: u32) {
        self.duration_type = duration_type;
        let s = f32::from_bits(seconds);
        if 0.0 < s as f64 {
            self.duration = ftol_low(s as f64 * 1000.0);
        }
    }

    /// CSWSAreaOfEffectObject::SetShape(shape, a, b): a circle of radius a; a
    /// rectangle a wide and b long (its radius the half-diagonal, its corners allocated, the
    /// linked object cleared); any other shape only stores the number.
    pub fn set_shape(&mut self, shape: u8, a: u32, b: u32) {
        self.shape = shape;
        match shape {
            0 => self.radius = a,
            1 => {
                self.width = a;
                self.length = b;
                let half_w = (f32::from_bits(a) as f64 / 2.0) as f32;
                let half_l = (f32::from_bits(b) as f64 / 2.0) as f32;
                let l2 = (half_l as f64 * half_l as f64) as f32;
                let w2 = (half_w as f64 * half_w as f64) as f32;
                let sum = (l2 as f64 + w2 as f64) as f32;
                self.radius = ((sum as f64).sqrt() as f32).to_bits();
                self.corners_pending = true;
                self.corners = Some([[0; 3]; 4]);
                self.linked_to_object = INVALID.0;
            }
            _ => {}
        }
    }

    /// CSWSAreaOfEffectObject::LoadAreaEffect(row) from vfx_persistent.2da: the row
    /// kept, the SHAPE ("C": a circle of RADIUS; "R": a rectangle WIDTH by LENGTH
    /// anything else leaves the shape), the three scripts (ONENTER, HEARTBEAT, ONEXIT) and the
    /// LABEL, lowercased, as the tag. A column the table lacks reads as the 2DA reader's
    /// default (an empty text, 0.0).
    pub fn load_area_effect(&mut self, row: u32, table: &crate::c2da::C2da) {
        self.area_effect_id = row;
        let r = row as i32;
        let text = |name: &[u8]| table.string_entry(r, name).0;
        let shape = text(b"SHAPE");
        if shape == b"C" {
            self.set_shape(0, table.float_entry(r, b"RADIUS").0.to_bits(), 0);
        } else if shape == b"R" {
            let width = table.float_entry(r, b"WIDTH").0.to_bits();
            let length = table.float_entry(r, b"LENGTH").0.to_bits();
            self.set_shape(1, width, length);
        }
        self.scripts[script_slot::ON_ENTER] = text(b"ONENTER");
        self.scripts[script_slot::HEARTBEAT] = text(b"HEARTBEAT");
        self.scripts[script_slot::ON_EXIT] = text(b"ONEXIT");
        self.object.tag = text(b"LABEL").to_ascii_lowercase();
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32) -> u32 {
        self.object.tag = object::read_tag(r, s, b"");
        self.area_effect_id = r.int(s, "AreaEffectId", 0).1;
        self.spell_id = r.dword(s, "SpellId", 0).1;
        let shape = r.byte(s, "Shape", 0).1;
        self.meta_magic = r.byte(s, "MetaMagicType", 0).1;
        self.spell_save_dc = r.int(s, "SpellSaveDC", 0).1;
        self.spell_level = r.int(s, "SpellLevel", 0).1;
        if shape == 0 {
            let radius = r.float(s, "Radius", 0).1;
            self.set_shape(0, radius, 0);
        } else if shape == 1 {
            let length = r.float(s, "Length", 0).1;
            let width = r.float(s, "Width", 0).1;
            self.set_shape(1, width, length);
        }
        self.creator = r.dword(s, "CreatorId", 0).1;
        self.linked_to_object = r.dword(s, "LinkedToObject", 0).1;
        self.last_entered = r.dword(s, "LastEntered", 0).1;
        self.last_left = r.dword(s, "LastLeft", 0).1;
        self.duration = r.dword(s, "Duration", 0).1;
        self.duration_type = r.byte(s, "DurationType", 0).1;
        self.last_heartbeat_day = r.dword(s, "LastHrtbtDay", 0).1;
        self.last_heartbeat_time = r.dword(s, "LastHrtbtTime", 0).1;
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructor_and_set_duration_follow_expected() {
        let mut a = AreaOfEffect::constructed(ObjectId(5), (3, 7));
        assert_eq!((a.creator, a.linked_to_object, a.spell_id, a.spell_save_dc, a.duration_type, a.last_ai), (INVALID.0, INVALID.0, u32::MAX, 0xe, 2, [3, 7]));
        // The duration only changes for seconds above 0, in milliseconds truncated.
        a.set_duration(1, 0.0f32.to_bits());
        assert_eq!((a.duration_type, a.duration), (1, 0));
        a.set_duration(1, 1.2345f32.to_bits());
        assert_eq!(a.duration, (1.2345f32 as f64 * 1000.0) as u32);
        a.set_duration(0, (-4.0f32).to_bits());
        assert_eq!((a.duration_type, a.duration), (0, 1234));
    }

    #[test]
    fn a_row_of_vfx_persistent_sets_the_shape_scripts_and_tag() {
        let text = "2DA V2.0\n\n    SHAPE RADIUS WIDTH LENGTH ONENTER ONEXIT HEARTBEAT LABEL\n0   C     2.5    ****  ****   en      ex     hb        Fog_Bank\n1   R     ****   4.0   6.0    ****    ****   ****      Wall\n";
        let table = crate::c2da::C2da::load(text.as_bytes()).unwrap();
        let mut a = AreaOfEffect::constructed(ObjectId(1), (0, 0));
        a.load_area_effect(0, &table);
        assert_eq!((a.shape, f32::from_bits(a.radius)), (0, 2.5));
        assert_eq!((&a.scripts[script_slot::ON_ENTER][..], &a.scripts[script_slot::HEARTBEAT][..], &a.scripts[script_slot::ON_EXIT][..]), (&b"en"[..], &b"hb"[..], &b"ex"[..]));
        assert_eq!(a.object.tag, b"fog_bank");
        a.load_area_effect(1, &table);
        assert_eq!((a.shape, f32::from_bits(a.width), f32::from_bits(a.length)), (1, 4.0, 6.0));
        assert_eq!(f32::from_bits(a.radius), ((9.0f64 + 4.0).sqrt()) as f32);
        assert!(a.corners.is_some());
    }
}
