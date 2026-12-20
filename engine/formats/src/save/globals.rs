//! GLOBALVARS.res ("GVT "): the global script variables, set and read with SetGlobalNumber,
//! GetGlobalBoolean and the like, which is where the story keeps its state. globalcat.2da
//! declares them and the save holds every one: per type a list of names (CatBoolean,
//! CatNumber, CatString, CatLocation) and the values in the same order (ValBoolean, ...).
//!
//! Booleans are packed eight to a byte, most significant bit first. Numbers are one signed
//! byte each (-128 to 127, as SetGlobalNumber's documentation says). Locations are six floats:
//! position, then facing as a direction vector; ValLocation has room for 100.

use super::{list, string, void};
use crate::gff::{Gff, Value};
use crate::{Result, bad};

const LOCATION_SIZE: usize = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Location {
    pub position: [f32; 3],
    /// Which way it faces, as a direction vector rather than an angle.
    pub facing: [f32; 3],
}

/// The variables of each type, as (name, value) in file order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Globals {
    pub booleans: Vec<(String, bool)>,
    pub numbers: Vec<(String, i8)>,
    pub strings: Vec<(String, String)>,
    pub locations: Vec<(String, Location)>,
}

impl Globals {
    pub fn parse(data: &[u8]) -> Result<Globals> {
        Globals::from_gff(&Gff::parse(data)?)
    }

    pub fn from_gff(gff: &Gff) -> Result<Globals> {
        let root = &gff.root;
        let names = |label: &str| -> Result<Vec<String>> { list(root, label)?.iter().map(|s| string(s, "Name")).collect() };

        let boolean_names = names("CatBoolean")?;
        let bits = values(void(root, "ValBoolean")?, boolean_names.len().div_ceil(8), "ValBoolean", boolean_names.len())?;
        let booleans = boolean_names.into_iter().enumerate().map(|(i, name)| (name, bit(bits, i))).collect();

        let number_names = names("CatNumber")?;
        let bytes = values(void(root, "ValNumber")?, number_names.len(), "ValNumber", number_names.len())?;
        let numbers = number_names.into_iter().zip(bytes).map(|(name, &b)| (name, b as i8)).collect();

        let string_names = names("CatString")?;
        let string_values = list(root, "ValString")?;
        if string_values.len() < string_names.len() {
            return Err(bad(format!("{} string names but {} values", string_names.len(), string_values.len())));
        }
        let strings = string_names.into_iter().zip(string_values).map(|(name, s)| Ok((name, string(s, "String")?))).collect::<Result<_>>()?;

        let location_names = names("CatLocation")?;
        let size = location_names.len().saturating_mul(LOCATION_SIZE);
        let raw = values(void(root, "ValLocation")?, size, "ValLocation", location_names.len())?;
        let records = raw.as_chunks::<LOCATION_SIZE>().0;
        let locations = location_names.into_iter().zip(records).map(|(name, record)| (name, decode_location(record))).collect();

        Ok(Globals { booleans, numbers, strings, locations })
    }

    /// Looks a variable up by name, ignoring case as the game does.
    pub fn number(&self, name: &str) -> Option<i8> {
        find(&self.numbers, name).map(|(_, v)| *v)
    }

    pub fn boolean(&self, name: &str) -> Option<bool> {
        find(&self.booleans, name).map(|(_, v)| *v)
    }

    pub fn string(&self, name: &str) -> Option<&str> {
        find(&self.strings, name).map(|(_, v)| v.as_str())
    }

    pub fn location(&self, name: &str) -> Option<Location> {
        find(&self.locations, name).map(|(_, v)| *v)
    }

    /// Sets a number the save already has. The game ignores saved variables that
    /// globalcat.2da doesn't declare, so a name that isn't there is an error, not a new
    /// variable.
    pub fn set_number(&mut self, name: &str, value: i8) -> Result<()> {
        let slot = find_mut(&mut self.numbers, name).ok_or_else(|| bad(format!("no global number named {name}")))?;
        slot.1 = value;
        Ok(())
    }

    pub fn set_boolean(&mut self, name: &str, value: bool) -> Result<()> {
        let slot = find_mut(&mut self.booleans, name).ok_or_else(|| bad(format!("no global boolean named {name}")))?;
        slot.1 = value;
        Ok(())
    }

    /// Writes the values into `gff`, which must be the file they were read from (same names,
    /// same order). Only the value bytes are touched, so whatever else is in the value
    /// blocks (the spare bits after the last boolean, the unused location slots) stays as it
    /// was, and storing unchanged values leaves the file as it was.
    pub fn store(&self, gff: &mut Gff) -> Result<()> {
        let stored = Globals::from_gff(gff)?;
        if !same_names(&self.booleans, &stored.booleans)
            || !same_names(&self.numbers, &stored.numbers)
            || !same_names(&self.strings, &stored.strings)
            || !same_names(&self.locations, &stored.locations)
        {
            return Err(bad("these globals weren't read from this file (their names differ)"));
        }

        let root = &mut gff.root;
        if let Some(Value::Void(bits)) = root.get_mut("ValBoolean") {
            for (i, (_, value)) in self.booleans.iter().enumerate() {
                set_bit(bits, i, *value);
            }
        }
        if let Some(Value::Void(bytes)) = root.get_mut("ValNumber") {
            for (byte, (_, value)) in bytes.iter_mut().zip(&self.numbers) {
                *byte = *value as u8;
            }
        }
        if let Some(Value::List(items)) = root.get_mut("ValString") {
            for (item, (_, value)) in items.iter_mut().zip(&self.strings) {
                item.set("String", Value::String(value.clone()));
            }
        }
        if let Some(Value::Void(bytes)) = root.get_mut("ValLocation") {
            for (slot, (_, value)) in bytes.as_chunks_mut::<LOCATION_SIZE>().0.iter_mut().zip(&self.locations) {
                *slot = encode_location(value);
            }
        }
        Ok(())
    }
}

/// The first `needed` bytes of a value block, or an error if it's too short for `count` values.
fn values<'a>(bytes: &'a [u8], needed: usize, label: &str, count: usize) -> Result<&'a [u8]> {
    bytes.get(..needed).ok_or_else(|| bad(format!("{label} has {} bytes, too few for {count} values", bytes.len())))
}

/// Boolean `i`: bit 7 of byte 0 is the first, bit 0 of byte 0 the eighth.
fn bit(bits: &[u8], i: usize) -> bool {
    bits.get(i / 8).is_some_and(|byte| byte & (0x80 >> (i % 8)) != 0)
}

fn set_bit(bits: &mut [u8], i: usize, value: bool) {
    if let Some(byte) = bits.get_mut(i / 8) {
        let mask = 0x80 >> (i % 8);
        if value {
            *byte |= mask;
        } else {
            *byte &= !mask;
        }
    }
}

fn decode_location(record: &[u8; LOCATION_SIZE]) -> Location {
    let [x, y, z, dx, dy, dz]: [f32; 6] = std::array::from_fn(|i| f32::from_le_bytes(record.as_chunks::<4>().0[i]));
    Location { position: [x, y, z], facing: [dx, dy, dz] }
}

fn encode_location(location: &Location) -> [u8; LOCATION_SIZE] {
    let mut out = [0; LOCATION_SIZE];
    for (slot, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(location.position.iter().chain(&location.facing)) {
        *slot = value.to_le_bytes();
    }
    out
}

fn same_names<T>(a: &[(String, T)], b: &[(String, T)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.0 == y.0)
}

fn find<'a, T>(vars: &'a [(String, T)], name: &str) -> Option<&'a (String, T)> {
    vars.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))
}

fn find_mut<'a, T>(vars: &'a mut [(String, T)], name: &str) -> Option<&'a mut (String, T)> {
    vars.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::{Field, Struct};

    fn one_string(label: &str, text: &str) -> Struct {
        Struct { id: 0, fields: vec![Field { label: label.into(), value: Value::String(text.into()) }] }
    }

    fn named(names: &[&str]) -> Value {
        Value::List(names.iter().map(|n| one_string("Name", n)).collect())
    }

    /// A GLOBALVARS.res with ten booleans (two bytes of bits), three numbers, a string and a
    /// location, plus a spare location slot, laid out as the game lays them out.
    fn sample() -> Gff {
        let booleans: Vec<String> = (0..10).map(|i| format!("B{i}")).collect();
        let booleans: Vec<&str> = booleans.iter().map(String::as_str).collect();
        let location = [1.0f32, 2.0, 3.0, 0.0, -1.0, 0.0];
        let mut location_bytes: Vec<u8> = location.iter().flat_map(|f| f.to_le_bytes()).collect();
        location_bytes.resize(2 * LOCATION_SIZE, 0);
        let fields = vec![
            ("CatBoolean", named(&booleans)),
            ("CatNumber", named(&["n_low", "N_HIGH", "N_ZERO"])),
            ("CatLocation", named(&["L_START"])),
            ("CatString", named(&["S_MODULE"])),
            // B0, B7 and B9 set; the low six bits of the second byte are spare and set too.
            ("ValBoolean", Value::Void(vec![0b1000_0001, 0b0111_1111])),
            ("ValNumber", Value::Void(vec![0x80, 0x7f, 0])),
            ("ValLocation", Value::Void(location_bytes)),
            ("ValString", Value::List(vec![one_string("String", "204tel")])),
        ];
        let fields = fields.into_iter().map(|(label, value)| Field { label: label.into(), value }).collect();
        Gff { file_type: "GVT ".into(), root: Struct { id: u32::MAX, fields } }
    }

    #[test]
    fn booleans_are_packed_most_significant_bit_first() {
        let globals = Globals::from_gff(&sample()).unwrap();
        let set: Vec<&str> = globals.booleans.iter().filter(|(_, v)| *v).map(|(n, _)| n.as_str()).collect();
        assert_eq!(set, ["B0", "B7", "B9"]);
        assert_eq!(globals.boolean("b9"), Some(true));
        assert_eq!(globals.boolean("B8"), Some(false));
    }

    #[test]
    fn numbers_are_signed_bytes_and_names_ignore_case() {
        let globals = Globals::from_gff(&sample()).unwrap();
        assert_eq!(globals.number("N_LOW"), Some(-128));
        assert_eq!(globals.number("n_high"), Some(127));
        assert_eq!(globals.number("missing"), None);
        assert_eq!(globals.string("s_module"), Some("204tel"));
        assert_eq!(globals.location("L_START"), Some(Location { position: [1.0, 2.0, 3.0], facing: [0.0, -1.0, 0.0] }));
    }

    #[test]
    fn store_changes_only_the_edited_bits() {
        let mut gff = sample();
        let mut globals = Globals::from_gff(&gff).unwrap();
        globals.set_boolean("B0", false).unwrap();
        globals.set_boolean("b8", true).unwrap();
        globals.set_number("N_ZERO", -3).unwrap();
        globals.store(&mut gff).unwrap();
        // B8 is the top bit of the second byte; the spare bits below B9 are untouched.
        assert_eq!(gff.root.get("ValBoolean"), Some(&Value::Void(vec![0b0000_0001, 0b1111_1111])));
        assert_eq!(gff.root.get("ValNumber"), Some(&Value::Void(vec![0x80, 0x7f, 0xfd])));
        assert_eq!(Globals::from_gff(&gff).unwrap(), globals);
    }

    #[test]
    fn storing_unchanged_values_round_trips_the_file() {
        let original = sample().write();
        let mut gff = Gff::parse(&original).unwrap();
        Globals::from_gff(&gff).unwrap().store(&mut gff).unwrap();
        assert_eq!(gff.write(), original);
    }

    #[test]
    fn unknown_names_and_short_blocks_are_errors() {
        let mut globals = Globals::from_gff(&sample()).unwrap();
        assert!(globals.set_number("NOT_THERE", 1).is_err());
        assert!(globals.set_boolean("N_LOW", true).is_err());

        let mut gff = sample();
        gff.root.set("ValBoolean", Value::Void(vec![0]));
        assert!(Globals::from_gff(&gff).is_err());
        let mut gff = sample();
        gff.root.set("ValLocation", Value::Void(vec![0; 23]));
        assert!(Globals::from_gff(&gff).is_err());
    }

    #[test]
    fn store_refuses_another_files_globals() {
        let globals = Globals::from_gff(&sample()).unwrap();
        let mut other = sample();
        other.root.set("CatNumber", named(&["n_low", "N_HIGH", "N_OTHER"]));
        assert!(globals.store(&mut other).is_err());
    }
}
