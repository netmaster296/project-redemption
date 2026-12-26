//! Bounds-checked little-endian reads, so malformed files produce errors instead of panics.

use std::fs::File;
use std::io;

use crate::{Result, bad};

pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    pub fn at(data: &'a [u8], pos: usize) -> Self {
        Reader { data, pos }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let bytes = slice(self.data, self.pos, n, "read")?;
        self.pos += n;
        Ok(bytes)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    pub fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    pub fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    /// A u32 offset or count, as usize.
    pub fn usize(&mut self) -> Result<usize> {
        Ok(self.u32()? as usize)
    }
}

/// `len` bytes at `offset`, or an error naming `what` if that runs past the end.
pub(crate) fn slice<'a>(data: &'a [u8], offset: usize, len: usize, what: &str) -> Result<&'a [u8]> {
    offset.checked_add(len).and_then(|end| data.get(offset..end)).ok_or_else(|| {
        bad(format!("{what}: {len} bytes at {offset:#x} runs past the end ({:#x})", data.len()))
    })
}

/// Reads `len` bytes at `offset` without moving a shared cursor, so archives can be read
/// through `&self`.
pub(crate) fn read_at(file: &File, offset: u64, len: usize) -> Result<Vec<u8>> {
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (file, offset, len);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "positional file reads require Windows or Unix; pass in-memory bytes on Wasm",
        )
        .into())
    }
    #[cfg(any(windows, unix))]
    {
        let file_len = file.metadata()?.len();
        if offset.checked_add(len as u64).is_none_or(|end| end > file_len) {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        let mut buf = vec![0; len];
        let mut done = 0;
        while done < len {
            #[cfg(windows)]
            let n = std::os::windows::fs::FileExt::seek_read(file, &mut buf[done..], offset + done as u64)?;
            #[cfg(unix)]
            let n = std::os::unix::fs::FileExt::read_at(file, &mut buf[done..], offset + done as u64)?;
            if n == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            done += n;
        }
        Ok(buf)
    }
}
