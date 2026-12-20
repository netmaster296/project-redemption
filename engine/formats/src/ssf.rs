//! SSF sound-set files (resource type 2060): the strrefs of a creature's voice lines.
//!
//! The layout CResSSF's reader in the sound set code uses, from (CSoundSet's
//! entry lookup):
//!
//! | offset | | |
//! | 0 | "SSF " "V1.1" | not checked by the engine |
//! | 8 | u32 | the offset of the entry table (12 in every file of the install) |
//! | table + 4 i | u32 | entry i: a dialog.tlk strref, 0xffffffff for none; its sound is the line |
//!
//! the engine numbers the entries from 1: refuses 0 and anything above 0x1c
//! (28), and reads the dword at `data + table - 4 + 4 * index`, so index 1 is the table's first
//! entry. A value of -1 answers "no sound"; otherwise `CTlkTable::Fetch` of the strref gives the
//! line, whose sound resref is what plays. The entries a file holds beyond 28 (the install's
//! files hold 40) are never asked for. The game never checks the file's size; `parse` does.

use crate::bytes::Reader;
use crate::{Result, bad};

/// The last entry index accepts.
pub const LAST_ENTRY: u16 = 0x1c;

/// The entry names by the game's index (1 based), as the community's SSF notes name the table's
/// first 28 slots; the engine only uses the number. The ones the client code asks for: 7-9 the
/// character select (CClientExoAppInternal::PlayCharacterSelectSound), 10-12 the attack cries
/// (AddFireForgetAnimation), 13-14 pain (the "hit" event), 16 death, 21 the stealth cue.
pub const NAMES: [&str; 28] = [
    "battlecry 1",
    "battlecry 2",
    "battlecry 3",
    "battlecry 4",
    "battlecry 5",
    "battlecry 6",
    "selected 1",
    "selected 2",
    "selected 3",
    "attack 1",
    "attack 2",
    "attack 3",
    "pain 1",
    "pain 2",
    "low health",
    "death",
    "critical hit",
    "target immune",
    "lay mine",
    "disarm mine",
    "begin stealth",
    "begin search",
    "begin unlock",
    "unlock failed",
    "unlock success",
    "separated from party",
    "rejoined party",
    "poisoned",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ssf {
    /// The table's entries (None: 0xffffffff).
    pub entries: Vec<Option<u32>>,
}

impl Ssf {
    pub fn parse(data: &[u8]) -> Result<Ssf> {
        let table = Reader::at(data, 8).u32()? as usize;
        if table > data.len() {
            return Err(bad("SSF: the entry table is past the end of the file"));
        }
        let mut r = Reader::at(data, table);
        let mut entries = Vec::with_capacity((data.len() - table) / 4);
        for _ in 0..(data.len() - table) / 4 {
            let v = r.u32()?;
            entries.push((v != 0xffff_ffff).then_some(v));
        }
        Ok(Ssf { entries })
    }

    /// lookup: the strref of the game's entry `index` (1..=28), None for 0, for
    /// anything above 28 and for an entry of -1.
    pub fn strref(&self, index: u16) -> Option<u32> {
        if index == 0 || index > LAST_ENTRY {
            return None;
        }
        self.entries.get(index as usize - 1).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(entries: &[u32]) -> Vec<u8> {
        let mut d = b"SSF V1.1".to_vec();
        d.extend(12u32.to_le_bytes());
        for e in entries {
            d.extend(e.to_le_bytes());
        }
        d
    }

    #[test]
    fn index_one_is_the_first_table_entry() {
        // : *(data + table - 4 + index * 4).
        let ssf = Ssf::parse(&file(&[100, 101, 0xffff_ffff, 103])).unwrap();
        assert_eq!(ssf.strref(1), Some(100));
        assert_eq!(ssf.strref(2), Some(101));
        assert_eq!(ssf.strref(3), None);
        assert_eq!(ssf.strref(4), Some(103));
        assert_eq!(ssf.strref(5), None);
    }

    #[test]
    fn zero_and_past_28_are_refused() {
        let all: Vec<u32> = (0..40).map(|i| 1000 + i).collect();
        let ssf = Ssf::parse(&file(&all)).unwrap();
        assert_eq!(ssf.strref(0), None);
        assert_eq!(ssf.strref(28), Some(1027));
        assert_eq!(ssf.strref(29), None);
    }

    #[test]
    fn a_table_offset_past_the_file_is_an_error() {
        let mut d = b"SSF V1.1".to_vec();
        d.extend(99u32.to_le_bytes());
        assert!(Ssf::parse(&d).is_err());
        assert!(Ssf::parse(b"SSF V1.1").is_err());
    }

    #[test]
    fn the_attack_pain_and_death_entries_are_where_the_client_asks() {
        assert_eq!(NAMES[10 - 1], "attack 1");
        assert_eq!(NAMES[12 - 1], "attack 3");
        assert_eq!(NAMES[13 - 1], "pain 1");
        assert_eq!(NAMES[14 - 1], "pain 2");
        assert_eq!(NAMES[0x10 - 1], "death");
        assert_eq!(NAMES[0x15 - 1], "begin stealth");
    }
}
