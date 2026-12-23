//! BIF archives (data/*.bif). They store resources by index only; names come from chitin.key.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use crate::archive::{Archive, Entry, read_table};
use crate::bytes::{Reader, read_at};
use crate::key::Key;
use crate::{Result, bad};

/// Reads a BIF's variable resource table into `(id & 0xf_ffff, offset, size)` triples without
/// scanning `chitin.key`, so callers can index all BIFs in a single linear pass.
pub fn read_table_entries(path: &Path) -> Result<Vec<(u32, u32, u32)>> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    let header = read_at(&file, 0, 20)?;
    let mut r = Reader::new(&header);
    if r.take(8)? != b"BIFFV1  " {
        return Err(bad(format!("{}: not a BIFF V1 file", path.display())));
    }
    let count = r.usize()?;
    let _fixed_count = r.u32()?;
    let table_offset = r.usize()?;
    let table = read_table(&file, len, table_offset, count, 16)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let mut t = Reader::at(&table, i * 16);
        let id = t.u32()? & 0xf_ffff;
        let offset = t.u32()?;
        let size = t.u32()?;
        out.push((id, offset, size));
    }
    Ok(out)
}

/// Opens BIF number `bif` of `key`, naming its resources from the key's entries.
pub fn open(path: &Path, key: &Key, bif: usize) -> Result<Archive> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    let header = read_at(&file, 0, 20)?;
    let mut r = Reader::new(&header);
    if r.take(8)? != b"BIFFV1  " {
        return Err(bad(format!("{}: not a BIFF V1 file", path.display())));
    }
    let count = r.usize()?;
    let _fixed_count = r.u32()?; // fixed-size resources are unused in KOTOR
    let table_offset = r.usize()?;
    let table = read_table(&file, len, table_offset, count, 16)?;

    // Resource index (low 20 bits of the id) -> (offset, size).
    let mut by_index = HashMap::with_capacity(count);
    for i in 0..count {
        let mut t = Reader::at(&table, i * 16);
        let id = t.u32()?;
        let offset = t.u32()?;
        let size = t.u32()?;
        by_index.insert(id & 0xf_ffff, (offset, size));
    }

    let mut entries = Vec::new();
    for k in key.entries.iter().filter(|k| k.bif == bif) {
        let &(offset, size) = by_index.get(&k.index).ok_or_else(|| {
            bad(format!("{}: {}.{} (index {}) is missing", path.display(), k.resref, k.restype, k.index))
        })?;
        entries.push(Entry { resref: k.resref.clone(), restype: k.restype, offset, size });
    }
    Ok(Archive::from_parts(path.to_path_buf(), file, len, entries))
}
