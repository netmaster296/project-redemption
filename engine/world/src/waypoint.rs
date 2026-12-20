//! CSWSWaypoint (0x280 bytes): a named point in an area, with an optional map note. Loaded
//! from a UTW or a GIT "WaypointList" struct by.

use crate::gff::{Reader, Reads};
use crate::loc::{Loc, Talk};
use crate::object::{self, Object, ObjectId, ORIENTATION_LABELS, POSITION_LABELS};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waypoint {
    pub object: Object,
    pub localized_name: Loc,
    pub has_map_note: u32,
    pub map_note_enabled: u32,
    pub map_note: Loc,
}

impl Waypoint {
    /// CSWSWaypoint::CSWSWaypoint: the object's defaults (animation 0x2711), empty
    /// names and no map note.
    pub fn new(id: ObjectId) -> Waypoint {
        Waypoint { object: Object { animation: 0x2711, ..Object::new(id) }, localized_name: Loc::default(), has_map_note: 0, map_note_enabled: 0, map_note: Loc::default() }
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk) -> u32 {
        self.object.tag = object::read_tag(r, s, b"");
        self.localized_name = Loc::read(r, s, "LocalizedName", &Loc::default(), talk).1;
        let position = object::read_vector(r, s, POSITION_LABELS);
        let orientation = object::unit(object::read_vector(r, s, ORIENTATION_LABELS));
        self.object.set_position(position, false);
        self.object.set_orientation(orientation);
        let (found, has) = r.byte(s, "HasMapNote", 0);
        if found && has != 0 {
            let (_, enabled) = r.byte(s, "MapNoteEnabled", 0);
            let (found, note) = Loc::read(r, s, "MapNote", &Loc::default(), talk);
            if found {
                self.has_map_note = has as u32;
                self.map_note_enabled = enabled as u32;
                self.map_note = note;
            }
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::File;
    use crate::loc::NoTalk;
    use tsl_formats::gff::{Field, Gff, LocString, Struct, Value};

    fn utw(fields: Vec<(&str, Value)>) -> Vec<u8> {
        let fields = fields.into_iter().map(|(label, value)| Field { label: label.to_string(), value }).collect();
        Gff { file_type: "UTW ".to_string(), root: Struct { id: u32::MAX, fields } }.write()
    }

    #[test]
    fn loads_a_waypoint() {
        let name = LocString { strref: None, strings: vec![(0, "Entrance".into())] };
        let bytes = utw(vec![
            ("Tag", Value::String("WP_Entry".into())),
            ("LocalizedName", Value::LocString(name.clone())),
            ("XPosition", Value::Float(1.0)),
            ("XOrientation", Value::Float(0.0)),
            ("YOrientation", Value::Float(2.0)),
            ("HasMapNote", Value::Byte(1)),
            ("MapNoteEnabled", Value::Byte(1)),
            ("MapNote", Value::LocString(name)),
        ]);
        let mut w = Waypoint::new(ObjectId(3));
        assert_eq!(w.load(&File::new(&bytes).unwrap(), 0, &NoTalk), 1);
        assert_eq!(w.object.tag, b"wp_entry");
        assert_eq!(w.localized_name.strings, vec![(0, b"Entrance".to_vec())]);
        assert_eq!((w.object.position(), w.object.orientation()), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        assert_eq!(w.object.dirty, 0b110);
        assert_eq!((w.has_map_note, w.map_note_enabled, w.map_note.strings.len()), (1, 1, 1));
    }

    #[test]
    fn a_map_note_needs_its_text() {
        let bytes = utw(vec![("HasMapNote", Value::Byte(1)), ("MapNoteEnabled", Value::Byte(1))]);
        let mut w = Waypoint::new(ObjectId(3));
        w.load(&File::new(&bytes).unwrap(), 0, &NoTalk);
        assert_eq!((w.has_map_note, w.map_note_enabled), (0, 0));
        // No orientation read: (0, 0, 0) normalizes to (1, 0, 0), but it is set (dirty flag 2).
        assert_eq!((w.object.orientation(), w.object.dirty), ([1.0, 0.0, 0.0], 0b100));
    }
}
