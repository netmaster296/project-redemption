//! dialog.tlk: every string the game shows, addressed by number ("strref"), with an optional
//! voice-over sound per string.

use crate::bytes::{Reader, slice};
use crate::{ResRef, Result, bad, text};

pub const FLAG_TEXT: u32 = 1;
pub const FLAG_SOUND: u32 = 2;
pub const FLAG_SOUND_LENGTH: u32 = 4;

#[derive(Clone, Debug)]
pub struct TlkEntry {
    pub flags: u32,
    pub sound: ResRef,
    pub sound_length: f32,
    offset: usize,
    size: usize,
}

pub struct Tlk {
    pub language: u32,
    entries: Vec<TlkEntry>,
    data: Vec<u8>,
    strings_offset: usize,
}

impl Tlk {
    pub fn parse(data: Vec<u8>) -> Result<Tlk> {
        let mut r = Reader::new(&data);
        if r.take(8)? != b"TLK V3.0" {
            return Err(bad("not a TLK V3.0 file"));
        }
        let language = r.u32()?;
        let count = r.usize()?;
        let strings_offset = r.usize()?;
        let mut entries = Vec::with_capacity(count.min(data.len() / 40));
        for i in 0..count {
            let mut e = Reader::at(&data, 20 + i * 40);
            let flags = e.u32()?;
            let sound = ResRef::from_bytes(e.take(16)?);
            let _volume_variance = e.u32()?;
            let _pitch_variance = e.u32()?;
            let offset = e.usize()?;
            let size = e.usize()?;
            let sound_length = e.f32()?;
            let start = strings_offset.checked_add(offset).ok_or_else(|| bad("string offset overflows"))?;
            slice(&data, start, size, &format!("text of strref {i}"))?;
            entries.push(TlkEntry { flags, sound, sound_length, offset, size });
        }
        Ok(Tlk { language, entries, data, strings_offset })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, strref: u32) -> Option<&TlkEntry> {
        self.entries.get(strref as usize)
    }

    pub fn text(&self, strref: u32) -> Option<String> {
        let e = self.entry(strref)?;
        let start = self.strings_offset + e.offset;
        Some(text::decode(&self.data[start..start + e.size]))
    }
}
