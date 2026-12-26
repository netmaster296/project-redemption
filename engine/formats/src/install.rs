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

/// Finds an immediate child of `dir` matching `name` ASCII case-insensitively.
pub fn find_entry_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let listing = fs::read_dir(dir).ok()?;
    for entry in listing.flatten() {
        let candidate = entry.file_name();
        if candidate.to_string_lossy().eq_ignore_ascii_case(name) {
            return Some(entry.path());
        }
    }
    None
}

/// Resolves `rel` (a `/`- or `\`-separated relative path) beneath `base`, matching path
/// segments case-insensitively on case-sensitive filesystems (Unix) while preferring exact
/// matches first. Missing segments are appended verbatim.
pub fn resolve_path_ci(base: &Path, rel: &str) -> PathBuf {
    let mut cur = base.to_path_buf();
    for seg in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
        if seg == "." {
            continue;
        }
        if seg == ".." {
            cur.push(seg);
            continue;
        }
        let exact = cur.join(seg);
        if exact.exists() {
            cur = exact;
            continue;
        }
        #[cfg(not(windows))]
        {
            if let Some(found) = find_entry_ci(&cur, seg) {
                cur = found;
                continue;
            }
        }
        cur = exact;
    }
    cur
}

/// Resolves an existing path whose tail components may differ in ASCII case on case-sensitive
/// filesystems (Unix), starting from the deepest existing ancestor.
pub fn resolve_existing_ci(path: &Path) -> PathBuf {
    if path.exists() {
        return path.to_path_buf();
    }
    #[cfg(windows)]
    {
        path.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        let mut missing: Vec<std::ffi::OsString> = Vec::new();
        let mut cur = path;
        while !cur.exists() {
            let Some(name) = cur.file_name() else {
                return path.to_path_buf();
            };
            missing.push(name.to_os_string());
            let Some(parent) = cur.parent() else {
                return path.to_path_buf();
            };
            if parent.as_os_str().is_empty() {
                cur = Path::new(".");
                break;
            }
            cur = parent;
        }
        let mut resolved = cur.to_path_buf();
        for seg in missing.into_iter().rev() {
            let exact = resolved.join(&seg);
            if exact.exists() {
                resolved = exact;
            } else if let Some(seg_str) = seg.to_str()
                && let Some(found) = find_entry_ci(&resolved, seg_str)
            {
                resolved = found;
            } else {
                resolved = exact;
            }
        }
        resolved
    }
}

pub struct Install {
    pub root: PathBuf,
    pub key: Key,
    /// One per `key.bifs` entry, in the same order.
    pub bifs: Vec<Archive>,
}

impl Install {
    pub fn open(root: impl AsRef<Path>) -> Result<Install> {
        let root = root.as_ref().to_path_buf();
        let key = key::parse(&fs::read(resolve_path_ci(&root, "chitin.key"))?)?;
        let bifs = (0..key.bifs.len())
            .map(|i| bif::open(&resolve_path_ci(&root, &key.bifs[i].path), &key, i))
            .collect::<Result<_>>()?;
        Ok(Install { root, key, bifs })
    }

    pub fn talk_table(&self) -> Result<Tlk> {
        Tlk::parse(fs::read(resolve_path_ci(&self.root, "dialog.tlk"))?)
    }

    /// The module, lip-sync, texture-pack and (KOTOR I) RIM and patch archives, sorted by
    /// path.
    pub fn archive_paths(&self) -> Result<Vec<PathBuf>> {
        let mut paths: Vec<PathBuf> = ROOT_ARCHIVES
            .iter()
            .map(|name| resolve_path_ci(&self.root, name))
            .filter(|path| path.is_file())
            .collect();
        for dir in ARCHIVE_DIRS {
            let Ok(listing) = fs::read_dir(resolve_path_ci(&self.root, dir)) else { continue };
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

    /// Loose files in override/ (and its immediate subdirectories, matching retail KOTOR II),
    /// which take precedence over everything else in the game.
    pub fn override_paths(&self) -> Result<Vec<PathBuf>> {
        let Ok(listing) = fs::read_dir(resolve_path_ci(&self.root, "override")) else { return Ok(Vec::new()) };
        let mut paths = Vec::new();
        for entry in listing {
            let entry = entry?;
            let ft = entry.file_type()?;
            if ft.is_file() {
                paths.push(entry.path());
            } else if ft.is_dir()
                && let Ok(sub_listing) = fs::read_dir(entry.path())
            {
                for sub in sub_listing {
                    let sub = sub?;
                    if sub.file_type()?.is_file() {
                        paths.push(sub.path());
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_entry_ci_matches_mixed_case_and_override_paths_scans_subdirs() {
        let root = std::env::temp_dir().join(format!("tsl-install-ci-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let sub = root.join("Override").join("SubMod");
        fs::create_dir_all(&sub).unwrap();
        fs::write(root.join("Override").join("top.2da"), b"top").unwrap();
        fs::write(sub.join("nested.utc"), b"sub").unwrap();

        assert!(find_entry_ci(&root, "override").is_some());
        assert!(find_entry_ci(&root.join("Override"), "submod").is_some());

        let install = Install {
            root: root.clone(),
            key: Key { bifs: Vec::new(), entries: Vec::new() },
            bifs: Vec::new(),
        };
        let overrides = install.override_paths().unwrap();
        let names: Vec<String> = overrides
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
            .collect();
        assert!(names.contains(&"top.2da".to_string()), "{names:?}");
        assert!(names.contains(&"nested.utc".to_string()), "{names:?}");
        let _ = fs::remove_dir_all(&root);
    }
}
