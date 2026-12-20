//! ERF archives, also used for MOD (lip-sync packs), SAV (saved games) and the texture packs.

use std::fs::File;

use crate::archive::{Entry, read_table};
use crate::bytes::{Reader, read_at, slice};
use crate::{ResRef, ResType, Result, bad};

const HEADER_SIZE: usize = 160;
const KEY_SIZE: usize = 24;
const RESOURCE_SIZE: usize = 8;

/// An ERF-family archive (`file_type` "MOD ", "ERF ", "SAV ") holding `resources` in order: the
/// header, no localized strings, the key list, the resource list, then the data.
pub fn write(file_type: &[u8; 4], resources: &[(ResRef, ResType, Vec<u8>)]) -> Vec<u8> {
    let count = resources.len();
    let keys_at = HEADER_SIZE;
    let list_at = keys_at + count * KEY_SIZE;
    let data_at = list_at + count * RESOURCE_SIZE;
    let mut out = Vec::with_capacity(data_at + resources.iter().map(|r| r.2.len()).sum::<usize>());
    out.extend(file_type);
    out.extend(b"V1.0");
    for value in [0, 0, count as u32, keys_at as u32, keys_at as u32, list_at as u32, 0, 0, u32::MAX] {
        out.extend(value.to_le_bytes());
    }
    out.resize(HEADER_SIZE, 0);
    for (i, (resref, restype, _)) in resources.iter().enumerate() {
        let mut name = [0u8; 16];
        let bytes = crate::text::encode(resref.as_str());
        name[..bytes.len().min(16)].copy_from_slice(&bytes[..bytes.len().min(16)]);
        out.extend(name);
        out.extend((i as u32).to_le_bytes());
        out.extend(restype.0.to_le_bytes());
        out.extend([0, 0]);
    }
    let mut offset = data_at;
    for (_, _, data) in resources {
        out.extend((offset as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, _, data) in resources {
        out.extend(data);
    }
    out
}

pub(crate) fn read_entries(file: &File, len: u64) -> Result<Vec<Entry>> {
    let header = Header::parse(&read_at(file, 0, HEADER_SIZE)?)?;
    let keys = read_table(file, len, header.keys_offset, header.count, KEY_SIZE)?;
    let resources = read_table(file, len, header.resources_offset, header.count, RESOURCE_SIZE)?;
    entries(&keys, &resources, header.count)
}

/// An ERF-family archive held in memory. Saved games nest them: each module's state inside
/// SAVEGAME.sav is itself a .sav archive.
pub struct Erf {
    data: Vec<u8>,
    pub entries: Vec<Entry>,
}

impl Erf {
    pub fn parse(data: Vec<u8>) -> Result<Erf> {
        let header = Header::parse(slice(&data, 0, HEADER_SIZE, "ERF header")?)?;
        let table = |offset: usize, record_size: usize| {
            let size = header.count.checked_mul(record_size).ok_or_else(|| bad("ERF: too many entries"))?;
            slice(&data, offset, size, "ERF table")
        };
        let entries = entries(table(header.keys_offset, KEY_SIZE)?, table(header.resources_offset, RESOURCE_SIZE)?, header.count)?;
        Ok(Erf { data, entries })
    }

    pub fn find(&self, resref: &str, restype: ResType) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.restype == restype && e.resref.as_str().eq_ignore_ascii_case(resref))
    }

    pub fn read(&self, entry: &Entry) -> Result<&[u8]> {
        slice(&self.data, entry.offset as usize, entry.size as usize, &entry.file_name())
    }
}

/// The parts of the 160-byte header the readers need.
struct Header {
    count: usize,
    keys_offset: usize,
    resources_offset: usize,
}

impl Header {
    fn parse(data: &[u8]) -> Result<Header> {
        let mut r = Reader::new(data);
        let (file_type, version) = (r.take(4)?, r.take(4)?);
        if ![b"ERF ", b"MOD ", b"SAV ", b"HAK "].iter().any(|t| t == &file_type) {
            return Err(bad(format!("not an ERF archive (it starts with {:02x?})", &data[..8])));
        }
        if version != b"V1.0" {
            return Err(bad("unsupported ERF version"));
        }
        let _language_count = r.u32()?;
        let _localized_string_size = r.u32()?;
        let count = r.usize()?;
        let _localized_string_offset = r.u32()?;
        let keys_offset = r.usize()?;
        let resources_offset = r.usize()?;
        Ok(Header { count, keys_offset, resources_offset })
    }
}

/// Pairs each key (name, type) with its resource-list record (offset, size).
fn entries(keys: &[u8], resources: &[u8], count: usize) -> Result<Vec<Entry>> {
    (0..count)
        .map(|i| {
            let mut k = Reader::at(keys, i * KEY_SIZE);
            let resref = ResRef::from_bytes(k.take(16)?);
            let _id = k.u32()?;
            let restype = ResType(k.u16()?);
            let mut v = Reader::at(resources, i * RESOURCE_SIZE);
            Ok(Entry { resref, restype, offset: v.u32()?, size: v.u32()? })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_writer_wrote_from_memory() {
        let resources = vec![
            (ResRef::new("module"), ResType(2014), b"ifo bytes".to_vec()),
            (ResRef::new("Area01"), ResType(2023), b"git".to_vec()),
        ];
        let erf = Erf::parse(write(b"SAV ", &resources)).unwrap();
        assert_eq!(erf.entries.len(), 2);
        let git = erf.find("AREA01", ResType(2023)).unwrap();
        assert_eq!(erf.read(git).unwrap(), b"git");
        assert_eq!(erf.read(&erf.entries[0]).unwrap(), b"ifo bytes");
    }

    #[test]
    fn rejects_truncated_archives() {
        let data = write(b"SAV ", &[(ResRef::new("module"), ResType(2014), vec![1, 2, 3])]);
        assert!(Erf::parse(data[..100].to_vec()).is_err());
        // The key table is intact but the data is cut short.
        let erf = Erf::parse(data[..data.len() - 1].to_vec()).unwrap();
        assert!(erf.read(&erf.entries[0]).is_err());
    }
}
