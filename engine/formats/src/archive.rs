//! Files that pack many resources: BIF (named through chitin.key), ERF (also MOD and SAV) and
//! RIM. Only the index is read when opening; resource bytes are read on demand.

use std::fs::File;
use std::path::{Path, PathBuf};

use crate::bytes::read_at;
use crate::{ResRef, ResType, Result, bad, erf, rim};

#[derive(Clone, Debug)]
pub struct Entry {
    pub resref: ResRef,
    pub restype: ResType,
    pub offset: u32,
    pub size: u32,
}

impl Entry {
    /// `name.ext`, the way the resource would be stored as a loose file.
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.resref, self.restype)
    }
}

pub struct Archive {
    path: PathBuf,
    file: File,
    len: u64,
    pub entries: Vec<Entry>,
}

impl Archive {
    /// Opens an ERF, MOD, SAV or RIM file, recognising the format from its header.
    pub fn open(path: impl AsRef<Path>) -> Result<Archive> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        let len = file.metadata()?.len();
        let tag = read_at(&file, 0, 4)?;
        let entries = match tag.as_slice() {
            b"ERF " | b"MOD " | b"SAV " | b"HAK " => erf::read_entries(&file, len)?,
            b"RIM " => rim::read_entries(&file, len)?,
            _ => return Err(bad(format!("{}: not an ERF or RIM archive", path.display()))),
        };
        Ok(Archive { path, file, len, entries })
    }

    pub(crate) fn from_parts(path: PathBuf, file: File, len: u64, entries: Vec<Entry>) -> Archive {
        Archive { path, file, len, entries }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn find(&self, resref: &str, restype: ResType) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.restype == restype && e.resref.as_str().eq_ignore_ascii_case(resref))
    }

    /// Whether the entry's bytes lie inside the file.
    pub fn contains(&self, entry: &Entry) -> bool {
        entry.offset as u64 + entry.size as u64 <= self.len
    }

    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>> {
        if !self.contains(entry) {
            return Err(bad(format!(
                "{}: {} ({} bytes at {:#x}) runs past the end of the file",
                self.path.display(),
                entry.file_name(),
                entry.size,
                entry.offset
            )));
        }
        read_at(&self.file, entry.offset as u64, entry.size as usize)
    }
}

/// Reads a table of `count` records of `record_size` bytes, refusing counts the file can't hold.
pub(crate) fn read_table(file: &File, file_len: u64, offset: usize, count: usize, record_size: usize) -> Result<Vec<u8>> {
    let size = count
        .checked_mul(record_size)
        .filter(|&size| offset as u64 + size as u64 <= file_len)
        .ok_or_else(|| bad(format!("table of {count} records at {offset:#x} runs past the end")))?;
    read_at(file, offset as u64, size)
}
