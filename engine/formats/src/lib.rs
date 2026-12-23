//! Readers for the KOTOR II (Odyssey engine) file formats.
//!
//! The foundation of the Rust rewrite: every engine system loads its data through these.
//! `tsl verify` (in tsl-cli) checks them by parsing every resource in a real install.

mod bytes;

pub mod archive;
pub mod bif;
pub mod bwm;
pub mod dds;
pub mod erf;
pub mod exo;
pub mod gff;
pub mod install;
pub mod key;
pub mod lip;
pub mod lyt;
pub mod mdl;
pub mod restype;
pub mod rim;
pub mod save;
pub mod ssf;
pub mod swg_tre;
pub mod text;
pub mod texture;
pub mod tga;
pub mod tlk;
pub mod tpc;
pub mod twoda;
pub mod txi;
pub mod vis;

use std::fmt;

pub use archive::{Archive, Entry};
pub use install::Install;
pub use restype::ResType;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The data does not match the format.
    Format(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Format(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub(crate) fn bad(msg: impl Into<String>) -> Error {
    Error::Format(msg.into())
}

/// A resource name: up to 16 characters, matched case-insensitively, so stored lowercase.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct ResRef(String);

impl ResRef {
    /// From a fixed-size, NUL-padded name field.
    pub fn from_bytes(raw: &[u8]) -> ResRef {
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        ResRef(text::decode(&raw[..end]).to_ascii_lowercase())
    }

    pub fn new(name: &str) -> ResRef {
        ResRef(name.to_ascii_lowercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ResRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for ResRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}
