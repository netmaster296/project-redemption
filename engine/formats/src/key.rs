//! chitin.key: the index naming every resource stored in the data/*.bif archives.

use crate::bytes::{Reader, slice};
use crate::{ResRef, ResType, Result, bad, text};

pub struct Key {
    pub bifs: Vec<BifFile>,
    pub entries: Vec<KeyEntry>,
}

pub struct BifFile {
    /// Relative to the install folder, with '/' separators (stored as "data\\2da.bif").
    pub path: String,
    pub size: u32,
}

pub struct KeyEntry {
    pub resref: ResRef,
    pub restype: ResType,
    /// Index into `Key::bifs`.
    pub bif: usize,
    /// The resource's index inside that BIF.
    pub index: u32,
}

pub fn parse(data: &[u8]) -> Result<Key> {
    let mut r = Reader::new(data);
    if r.take(8)? != b"KEY V1  " {
        return Err(bad("not a KEY V1 file"));
    }
    let bif_count = r.usize()?;
    let key_count = r.usize()?;
    let file_table = r.usize()?;
    let key_table = r.usize()?;

    let bif_bytes = bif_count
        .checked_mul(12)
        .filter(|&n| file_table.checked_add(n).is_some_and(|e| e <= data.len()))
        .ok_or_else(|| bad("KEY: BIF table runs past the end"))?;
    let _ = bif_bytes;
    let mut bifs = Vec::with_capacity(bif_count);
    for i in 0..bif_count {
        let mut f = Reader::at(data, file_table + i * 12);
        let size = f.u32()?;
        let name_offset = f.usize()?;
        let name_len = f.u16()? as usize;
        let name = slice(data, name_offset, name_len, "BIF file name")?;
        let name = name.split(|&b| b == 0).next().unwrap_or_default();
        bifs.push(BifFile { path: text::decode(name).replace('\\', "/"), size });
    }

    let key_bytes = key_count
        .checked_mul(22)
        .filter(|&n| key_table.checked_add(n).is_some_and(|e| e <= data.len()))
        .ok_or_else(|| bad("KEY: resource table runs past the end"))?;
    let _ = key_bytes;
    let mut entries = Vec::with_capacity(key_count);
    for i in 0..key_count {
        let mut k = Reader::at(data, key_table + i * 22);
        let resref = ResRef::from_bytes(k.take(16)?);
        let restype = ResType(k.u16()?);
        let id = k.u32()?;
        let bif = (id >> 20) as usize;
        if bif >= bifs.len() {
            return Err(bad(format!("{resref}.{restype} points at BIF {bif} of {}", bifs.len())));
        }
        entries.push(KeyEntry { resref, restype, bif, index: id & 0xf_ffff });
    }
    Ok(Key { bifs, entries })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_overflowing_table_counts() {
        let mut d = b"KEY V1  ".to_vec();
        d.extend(u32::MAX.to_le_bytes()); // bif_count
        d.extend(0u32.to_le_bytes());
        d.extend(24u32.to_le_bytes());
        d.extend(24u32.to_le_bytes());
        assert!(parse(&d).is_err());
    }
}
