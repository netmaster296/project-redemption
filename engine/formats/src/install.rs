//! A KOTOR II (or KOTOR I) install folder: chitin.key with its BIFs, the talk table, and the
//! loose archives.

use std::fs;
use std::path::{Path, PathBuf};

use crate::archive::Archive;
use crate::key::{self, Key};
use crate::tlk::Tlk;
use crate::{ResType, Result, bif};

/// Folders holding archives that chitin.key doesn't index. Only KOTOR I has rims/ (the
/// global, main menu and character generation RIMs its executable opens as RIMS:GLOBAL and
/// so on); KOTOR II keeps those in Modules/.
const ARCHIVE_DIRS: [&str; 4] = ["Modules", "lips", "TexturePacks", "rims"];
/// KOTOR I's patch archive in the install folder (HD0:patch in its executable).
const ROOT_ARCHIVES: [&str; 1] = ["patch.erf"];

pub struct Install {
    pub root: PathBuf,
    pub key: Key,
    /// One per `key.bifs` entry, in the same order.
    pub bifs: Vec<Archive>,
}

impl Install {
    pub fn open(root: impl AsRef<Path>) -> Result<Install> {
        let root = root.as_ref().to_path_buf();
        let key = key::parse(&fs::read(root.join("chitin.key"))?)?;
        let bifs = (0..key.bifs.len())
            .map(|i| bif::open(&root.join(&key.bifs[i].path), &key, i))
            .collect::<Result<_>>()?;
        Ok(Install { root, key, bifs })
    }

    pub fn talk_table(&self) -> Result<Tlk> {
        Tlk::parse(fs::read(self.root.join("dialog.tlk"))?)
    }

    /// The module, lip-sync, texture-pack and (KOTOR I) RIM and patch archives, sorted by
    /// path.
    pub fn archive_paths(&self) -> Result<Vec<PathBuf>> {
        let mut paths: Vec<PathBuf> =
            ROOT_ARCHIVES.iter().map(|name| self.root.join(name)).filter(|path| path.is_file()).collect();
        for dir in ARCHIVE_DIRS {
            let Ok(listing) = fs::read_dir(self.root.join(dir)) else { continue };
            for entry in listing {
                let path = entry?.path();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
                if ["rim", "erf", "mod"].iter().any(|e| e.eq_ignore_ascii_case(ext)) {
                    paths.push(path);
                }
            }
        }
        paths.sort();
        Ok(paths)
    }

    /// Loose files in override/, which take precedence over everything else in the game.
    pub fn override_paths(&self) -> Result<Vec<PathBuf>> {
        let Ok(listing) = fs::read_dir(self.root.join("override")) else { return Ok(Vec::new()) };
        let mut paths = Vec::new();
        for entry in listing {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                paths.push(entry.path());
            }
        }
        paths.sort();
        Ok(paths)
    }

    /// A resource from the BIFs (not override or modules), or None if chitin.key lacks it.
    pub fn bif_resource(&self, resref: &str, restype: ResType) -> Result<Option<Vec<u8>>> {
        for bif in &self.bifs {
            if let Some(entry) = bif.find(resref, restype) {
                return bif.read(entry).map(Some);
            }
        }
        Ok(None)
    }
}
