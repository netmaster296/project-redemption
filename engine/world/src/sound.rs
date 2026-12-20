//! CSWSSoundObject (0x2c0 bytes): an area's ambient sound. Loaded from a UTS or a GIT
//! "SoundList" struct by Load.

use crate::gff::{Reader, Reads};
use crate::object::{self, Object, ObjectId, POSITION_LABELS};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sound {
    pub object: Object,
    pub active: u32,
    pub positional: u32,
    pub looping: u32,
    pub volume: u32,
    pub volume_variation: u32,
    pub times: u32,
    /// Float bits.
    pub pitch_variation: u32,
    pub hours: u32,
    pub generated_type: u8,
    pub interval: u32,
    pub interval_variation: u32,
    /// Float bits.
    pub min_distance: u32,
    pub max_distance: u32,
    pub continuous: u32,
    pub random: u32,
    /// Float bits.
    pub fixed_variance: u32,
    pub random_position: u32,
    /// Float bits.
    pub random_range_x: u32,
    pub random_range_y: u32,
    /// The sounds it picks from (a CExoArrayList<CResRef>), lowercased.
    pub sounds: Vec<[u8; 16]>,
}

/// The BOOLs read as BYTEs with the field's value as the default, in read order up to Times.
fn flags_a(s: &mut Sound) -> [(&'static str, &mut u32); 6] {
    [
        ("Active", &mut s.active),
        ("Positional", &mut s.positional),
        ("Looping", &mut s.looping),
        ("Volume", &mut s.volume),
        ("VolumeVrtn", &mut s.volume_variation),
        ("Times", &mut s.times),
    ]
}

impl Sound {
    /// CSWSSoundObject::CSWSSoundObject.
    pub fn new(id: ObjectId) -> Sound {
        Sound {
            object: Object::new(id),
            active: 1,
            positional: 1,
            looping: 0,
            volume: 0x7f,
            volume_variation: 0,
            times: 3,
            pitch_variation: 0,
            hours: 0,
            generated_type: 0,
            interval: 0,
            interval_variation: 0,
            min_distance: 10.0f32.to_bits(),
            max_distance: 20.0f32.to_bits(),
            continuous: 0,
            random: 0,
            fixed_variance: 1.0f32.to_bits(),
            random_position: 0,
            random_range_x: 0,
            random_range_y: 0,
            sounds: Vec::new(),
        }
    }

    pub fn load<R: Reader + ?Sized>(&mut self, r: &R, s: u32) -> u32 {
        self.object.tag = object::read_tag(r, s, &self.object.tag.clone());
        let byte = |label: &str, at: &mut u32| *at = r.byte(s, label, *at as u8).1 as u32;
        for (label, at) in flags_a(self) {
            byte(label, at);
        }
        let float = |label: &str, at: &mut u32| *at = r.float(s, label, *at).1;
        let dword = |label: &str, at: &mut u32| *at = r.dword(s, label, *at).1;
        float("PitchVariation", &mut self.pitch_variation);
        dword("Hours", &mut self.hours);
        self.generated_type = r.dword(s, "GeneratedType", self.generated_type as u32).1 as u8;
        dword("Interval", &mut self.interval);
        dword("IntervalVrtn", &mut self.interval_variation);
        float("MinDistance", &mut self.min_distance);
        float("MaxDistance", &mut self.max_distance);
        byte("Continuous", &mut self.continuous);
        byte("Random", &mut self.random);
        float("FixedVariance", &mut self.fixed_variance);
        byte("RandomPosition", &mut self.random_position);
        float("RandomRangeX", &mut self.random_range_x);
        float("RandomRangeY", &mut self.random_range_y);
        let mut found = false;
        let position = POSITION_LABELS.map(|l| {
            let (f, v) = r.float(s, l, 0);
            found = f;
            v
        });
        self.object.set_position(position, false);
        if let Some(list) = r.list(s, b"Sounds") {
            for i in 0..r.list_count(&list) {
                let Some(e) = r.list_element(&list, i) else { continue };
                let (f, name) = r.resref(e, b"Sound", [0; 16]);
                found = f != 0;
                if found {
                    // Through CResRef::operator=: lowercased.
                    self.sounds.push(name.map(|b| b.to_ascii_lowercase()));
                }
            }
        }
        found as u32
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
    fn loads_a_sound() {
        let sound = |name: &str| Struct { id: 0, fields: vec![field("Sound", Value::ResRef(tsl_formats::ResRef::new(name)))] };
        let root = Struct {
            id: u32::MAX,
            fields: vec![
                field("Tag", Value::String("Fire".into())),
                field("Volume", Value::Byte(90)),
                field("MaxDistance", Value::Float(30.0)),
                field("GeneratedType", Value::Dword(0x1_0002)),
                field("Sounds", Value::List(vec![sound("Amb_Fire_A"), sound("amb_fire_b")])),
            ],
        };
        let bytes = Gff { file_type: "UTS ".to_string(), root }.write();
        let mut s = Sound::new(ObjectId(9));
        assert_eq!(s.load(&File::new(&bytes).unwrap(), 0), 1);
        assert_eq!(s.object.tag, b"fire");
        // Untouched fields keep the constructor's values.
        assert_eq!((s.active, s.volume, s.times, f32::from_bits(s.min_distance), f32::from_bits(s.max_distance)), (1, 90, 3, 10.0, 30.0));
        assert_eq!(s.generated_type, 2, "a DWORD read stored as a byte");
        assert_eq!(s.sounds.iter().map(|n| &n[..10]).collect::<Vec<_>>(), [b"amb_fire_a", b"amb_fire_b"]);
        // Without Sounds the result is ZPosition's found flag.
        let empty = Gff { file_type: "UTS ".to_string(), root: Struct { id: u32::MAX, fields: vec![] } }.write();
        assert_eq!(Sound::new(ObjectId(1)).load(&File::new(&empty).unwrap(), 0), 0);
    }
}
