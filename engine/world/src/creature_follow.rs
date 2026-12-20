//! SaveCreature calls SetInParty(0, 1) first and SetInParty(member, 1) before the follow info, so
//! the follow info a save holds is always a fresh one: every one of the 1,021 FollowInfo structs of
//! the test saves (the modules' Mod_PlayerList, the party's availnpc files) is Clear's. None of
//! the saved GITs' creatures (the structs LoadCreature reads) has one.

use crate::creature::Creature;
use crate::gff::{Reader, Reads};
use crate::save::Out;

/// OBJECT_INVALID.
const INVALID: u32 = 0x7f00_0000;

/// CSWSCreaturePartyFollowInfo's fields, in its layout (floats as their bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FollowInfo {
    /// FollowObject: the object followed.
    pub follow_object: u32,
    pub follow_location: [u32; 3],
    pub last_leader_pos: [u32; 3],
    pub last_follower_pos: [u32; 3],
    /// MaxSpeed.
    pub max_speed: u32,
    /// StickToPos (a byte, kept in a dword).
    pub stick_to_pos: u32,
    pub result: u32,
    pub time_elapsed: u32,
    /// InSafetyRange (a byte, kept in a dword).
    pub in_safety_range: u32,
}

impl FollowInfo {
    pub fn new() -> FollowInfo {
        let mut f = FollowInfo {
            follow_object: 0,
            follow_location: [0; 3],
            last_leader_pos: [0; 3],
            last_follower_pos: [0; 3],
            max_speed: 0,
            stick_to_pos: 0,
            result: 0,
            time_elapsed: 0,
            in_safety_range: 0,
        };
        f.clear();
        f
    }

    /// CSWSCreaturePartyFollowInfo::Clear: nothing followed (OBJECT_INVALID), the
    /// vectors and the speed 0, StickToPos 0, Result 2, TimeElapsed 0, InSafetyRange 1.
    pub fn clear(&mut self) {
        self.follow_object = INVALID;
        self.follow_location = [0; 3];
        self.last_leader_pos = [0; 3];
        self.last_follower_pos = [0; 3];
        self.max_speed = 0;
        self.stick_to_pos = 0;
        self.result = 2;
        self.time_elapsed = 0;
        self.in_safety_range = 1;
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        self.follow_object = r.dword(s, "FollowObject", self.follow_object).1;
        self.follow_location = vector(r, s, b"FollowLocation", self.follow_location);
        self.last_leader_pos = vector(r, s, b"LastLeaderPos", self.last_leader_pos);
        self.last_follower_pos = vector(r, s, b"LastFollowerPos", self.last_follower_pos);
        self.max_speed = r.float(s, "MaxSpeed", self.max_speed).1;
        self.stick_to_pos = r.byte(s, "StickToPos", self.stick_to_pos as u8).1 as u32;
        self.result = r.dword(s, "Result", self.result).1;
        self.time_elapsed = r.dword(s, "TimeElapsed", self.time_elapsed).1;
        self.in_safety_range = r.byte(s, "InSafetyRange", self.in_safety_range as u8).1 as u32;
    }

    pub fn save(&self, w: &mut Out) {
        w.dword("FollowObject", self.follow_object);
        w.vector("FollowLocation", self.follow_location);
        w.vector("LastLeaderPos", self.last_leader_pos);
        w.vector("LastFollowerPos", self.last_follower_pos);
        w.float("MaxSpeed", self.max_speed);
        w.byte("StickToPos", self.stick_to_pos & 0xff);
        w.dword("Result", self.result);
        w.dword("TimeElapsed", self.time_elapsed);
        w.byte("InSafetyRange", self.in_safety_range & 0xff);
    }
}

impl Default for FollowInfo {
    fn default() -> FollowInfo {
        FollowInfo::new()
    }
}

/// ReadFieldVector(struct, label, default): the vector read (its three floats' bits), or the
/// default.
fn vector<R: Reader + ?Sized>(r: &R, s: u32, label: &[u8], default: [u32; 3]) -> [u32; 3] {
    let mut bytes = [0u8; 12];
    for (i, v) in default.iter().enumerate() {
        bytes[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    let (_, read) = r.vector(s, label, bytes);
    std::array::from_fn(|i| u32::from_le_bytes([read[4 * i], read[4 * i + 1], read[4 * i + 2], read[4 * i + 3]]))
}

impl Creature {
    pub fn load_follow_info<R: Reader + ?Sized>(&mut self, r: &R, s: u32) {
        let Some(info) = r.struct_from_struct(s, b"FollowInfo") else { return };
        if self.follow_info.is_some() {
            return;
        }
        let mut f = FollowInfo::new();
        f.load(r, info);
        self.follow_info = Some(f);
    }

    pub fn save_follow_info(&self, w: &mut Out) {
        if let Some(f) = &self.follow_info {
            let mut s = Out::new(0);
            f.save(&mut s);
            w.structure("FollowInfo", s);
        }
    }

    /// CSWSCreature::SetInParty(flag, 1)'s follow info: a member gets one (a new one
    /// when it has none), anyone else has it freed. (The flag and the AI level it
    /// also sets are the party code's.)
    pub fn party_follow_info(&mut self, member: bool) {
        if member {
            if self.follow_info.is_none() {
                self.follow_info = Some(FollowInfo::new());
            }
        } else {
            self.follow_info = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::File;
    use tsl_formats::gff::{Field, Gff, Struct, Value};

    fn field(label: &str, value: Value) -> Field {
        Field { label: label.to_string(), value }
    }

    #[test]
    fn constructed_as_clear_leaves_it() {
        let f = FollowInfo::new();
        assert_eq!(f.follow_object, 0x7f00_0000);
        assert_eq!((f.follow_location, f.last_leader_pos, f.last_follower_pos, f.max_speed, f.stick_to_pos), ([0; 3], [0; 3], [0; 3], 0, 0));
        assert_eq!((f.result, f.time_elapsed, f.in_safety_range), (2, 0, 1));
    }

    #[test]
    fn loads_with_its_own_values_as_defaults() {
        // A struct with only some fields: the others keep what the follow info held; the bytes
        // keep their low byte.
        let root = Struct {
            id: u32::MAX,
            fields: vec![field(
                "FollowInfo",
                Value::Struct(Box::new(Struct {
                    id: 0,
                    fields: vec![
                        field("FollowObject", Value::Dword(5)),
                        field("LastLeaderPos", Value::Vector([1.0, 2.0, 3.0])),
                        field("MaxSpeed", Value::Float(4.5)),
                        field("StickToPos", Value::Byte(1)),
                        field("Result", Value::Int(7)),
                    ],
                })),
            )],
        };
        let bytes = Gff { file_type: "GIT ".to_string(), root }.write();
        let r = File::new(&bytes).unwrap();
        let mut c = Creature::new(crate::object::ObjectId(1));
        c.load_follow_info(&r, 0);
        let f = c.follow_info.expect("a follow info");
        assert_eq!(f.follow_object, 5);
        assert_eq!(f.last_leader_pos, [1.0f32, 2.0, 3.0].map(f32::to_bits));
        assert_eq!(f.follow_location, [0; 3]);
        assert_eq!((f.max_speed, f.stick_to_pos), (4.5f32.to_bits(), 1));
        // "Result" is an INT here, not the DWORD Load asks for: not found, the default stays.
        assert_eq!((f.result, f.time_elapsed, f.in_safety_range), (2, 0, 1));
        // A creature that has one keeps it.
        let mut c2 = Creature::new(crate::object::ObjectId(2));
        c2.party_follow_info(true);
        c2.follow_info.as_mut().unwrap().result = 9;
        c2.load_follow_info(&r, 0);
        assert_eq!(c2.follow_info.unwrap().result, 9);
        // No struct: none made.
        let mut c3 = Creature::new(crate::object::ObjectId(3));
        let empty = Gff { file_type: "GIT ".to_string(), root: Struct { id: u32::MAX, fields: vec![] } }.write();
        c3.load_follow_info(&File::new(&empty).unwrap(), 0);
        assert_eq!(c3.follow_info, None);
    }

    #[test]
    fn load_creature_loads_it_after_post_process() {
        // LoadCreature's tail (`load_tail`): LoadFollowInfo runs on a struct with a FollowInfo.
        let root = Struct {
            id: u32::MAX,
            fields: vec![field("FollowInfo", Value::Struct(Box::new(Struct { id: 0, fields: vec![field("FollowObject", Value::Dword(0x40)), field("InSafetyRange", Value::Byte(0))] })))],
        };
        let bytes = Gff { file_type: "UTC ".to_string(), root }.write();
        let r = File::new(&bytes).unwrap();
        let mut c = Creature::new(crate::object::ObjectId(1));
        c.load_tail(&r, 0, &crate::rules::NoRules);
        let f = c.follow_info.expect("LoadFollowInfo's follow info");
        assert_eq!((f.follow_object, f.in_safety_range, f.result), (0x40, 0, 2));
    }

    #[test]
    fn saves_in_the_savers_order_and_types() {
        let mut c = Creature::new(crate::object::ObjectId(1));
        let mut w = Out::new(0);
        c.save_follow_info(&mut w);
        assert!(w.fields.is_empty(), "no follow info: nothing");
        c.party_follow_info(true);
        c.save_follow_info(&mut w);
        let [(label, crate::save::F::Struct(s))] = &w.fields[..] else { panic!("{:?}", w.fields) };
        assert_eq!((label.as_str(), s.id), ("FollowInfo", 0));
        let labels: Vec<&str> = s.fields.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["FollowObject", "FollowLocation", "LastLeaderPos", "LastFollowerPos", "MaxSpeed", "StickToPos", "Result", "TimeElapsed", "InSafetyRange"]);
        use crate::gff::{BYTE, DWORD, FLOAT};
        assert_eq!(s.get("FollowObject"), Some(&crate::save::F::Value(DWORD, 0x7f00_0000)));
        assert_eq!(s.get("MaxSpeed"), Some(&crate::save::F::Value(FLOAT, 0)));
        assert_eq!(s.get("StickToPos"), Some(&crate::save::F::Value(BYTE, 0)));
        assert_eq!(s.get("InSafetyRange"), Some(&crate::save::F::Value(BYTE, 1)));
        c.party_follow_info(false);
        assert_eq!(c.follow_info, None);
    }
}
