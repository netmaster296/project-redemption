//! RIM archives: the read-only module files in Modules/ (`xxx.rim` and `xxx_s.rim`).

use std::fs::File;

use crate::archive::{Entry, read_table};
use crate::bytes::{Reader, read_at};
use crate::{ResRef, ResType, Result, bad};

pub(crate) fn read_entries(file: &File, len: u64) -> Result<Vec<Entry>> {
    let header = read_at(file, 0, 20)?;
    let mut r = Reader::new(&header);
    if r.take(8)? != b"RIM V1.0" {
        return Err(bad("unsupported RIM version"));
    }
    let _reserved = r.u32()?;
    let count = r.usize()?;
    let table_offset = match r.usize()? {
        0 => 120, // the table directly follows the fixed-size header
        offset => offset,
    };

    let table = read_table(file, len, table_offset, count, 32)?;
    (0..count)
        .map(|i| {
            let mut t = Reader::at(&table, i * 32);
            let resref = ResRef::from_bytes(t.take(16)?);
            let restype = t.u32()?;
            let restype = ResType(u16::try_from(restype).map_err(|_| bad(format!("{resref}: resource type {restype}")))?);
            let _id = t.u32()?;
            Ok(Entry { resref, restype, offset: t.u32()?, size: t.u32()? })
        })
        .collect()
}
