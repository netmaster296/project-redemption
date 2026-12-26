//! Clean-room read-in-place Star Wars Galaxies (`.tre` v0005 / `FORM` IFF / `.dds`) archive reader.
//!
//! Strictly optional and read-only: lets players who already own a local SWG / SWG Legends install
//! mount extra alien species references, swoop/starfighter blueprints, props, and DDS textures at
//! runtime via `--swg-dir DIR` or `REDEMPTION_SWG_DIR` without bundling or distributing a single
//! proprietary byte in Project Redemption.
//!
//! Standard SWG `.tre` (`EERT` + `5000` / `4000` / `6000`) archives are parsed natively (supporting
//! both uncompressed mode `0` and zlib mode `2` TOC, filename, and payload blocks). Third-party
//! encrypted patch containers (e.g. `.tres` / `LEGENDS3`) are safely skipped without error.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;

use crate::{Error, Result};

const TRE_MAGIC: &[u8; 4] = b"EERT";
const COMP_NONE: u32 = 0;
const COMP_ZLIB: u32 = 2;

/// Default read-only local install candidates for optional SWG asset mounting.
pub const SWG_DEFAULT_CANDIDATES: &[&str] = &[
    r"C:\Program Files (x86)\SWG Legends",
    r"C:\Program Files\SWG Legends",
    r"C:\SWGLegends",
    r"D:\SWGLegends",
    r"C:\Program Files (x86)\StarWarsGalaxies",
    r"C:\Program Files\StarWarsGalaxies",
];

/// Single file record inside a `.tre` archive TOC.
#[derive(Clone, Debug)]
pub struct TreEntry {
    pub path: String,
    pub crc: u32,
    pub uncompressed_len: u32,
    pub offset: u32,
    pub compression: u32,
    pub compressed_len: u32,
}

/// Read-only handle to a parsed standard SWG `.tre` archive (`EERT` v0004/v0005/v0006).
#[derive(Clone, Debug)]
pub struct TreArchive {
    pub file_path: PathBuf,
    pub version: [u8; 4],
    pub entries: Vec<TreEntry>,
    index: HashMap<String, usize>,
}

fn read_u32_le(buf: &[u8], off: usize) -> Result<u32> {
    let slice = buf
        .get(off..off + 4)
        .ok_or_else(|| Error::Format("unexpected EOF in TRE header/TOC".into()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

const MAX_TRE_PAYLOAD: usize = 256 * 1024 * 1024;

fn maybe_decompress(raw: &[u8], compression: u32, expected_len: usize) -> Result<Vec<u8>> {
    match compression {
        COMP_NONE => Ok(raw.to_vec()),
        COMP_ZLIB => {
            let limit = expected_len.min(MAX_TRE_PAYLOAD);
            let mut dec = ZlibDecoder::new(raw).take(limit as u64 + 1);
            let mut out = Vec::with_capacity(limit.min(raw.len().saturating_mul(4)).min(1024 * 1024));
            dec.read_to_end(&mut out)
                .map_err(|e| Error::Format(format!("TRE zlib inflate failed: {e}")))?;
            if out.len() > limit {
                return Err(Error::Format(format!("TRE zlib payload exceeded bound ({limit} bytes)")));
            }
            Ok(out)
        }
        other => Err(Error::Format(format!("unsupported TRE compression mode {other}"))),
    }
}

impl TreArchive {
    /// Opens and indexes a standard SWG `.tre` file (read-only).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let file_path = path.as_ref().to_path_buf();
        let mut f = File::open(&file_path)?;
        let file_len = f.metadata()?.len();
        let mut hdr = [0u8; 36];
        f.read_exact(&mut hdr)?;

        if &hdr[0..4] != TRE_MAGIC {
            return Err(Error::Format(format!(
                "not a standard SWG TRE archive (magic {:?})",
                String::from_utf8_lossy(&hdr[0..4])
            )));
        }
        let version = [hdr[4], hdr[5], hdr[6], hdr[7]];
        if !matches!(&version, b"4000" | b"5000" | b"6000") {
            return Err(Error::Format(format!(
                "unsupported TRE version {:?}",
                String::from_utf8_lossy(&version)
            )));
        }

        let count = read_u32_le(&hdr, 8)? as usize;
        let toc_offset = read_u32_le(&hdr, 12)? as u64;
        let toc_comp = read_u32_le(&hdr, 16)?;
        let toc_size = read_u32_le(&hdr, 20)? as usize;
        let name_comp = read_u32_le(&hdr, 24)?;
        let name_size = read_u32_le(&hdr, 28)? as usize;
        let uncomp_name_size = read_u32_le(&hdr, 32)? as usize;

        if count > 2_000_000
            || toc_size > 128 * 1024 * 1024
            || name_size > 128 * 1024 * 1024
            || uncomp_name_size > 128 * 1024 * 1024
        {
            return Err(Error::Format("implausible TRE table bounds".into()));
        }
        let tables_end = toc_offset
            .checked_add(toc_size as u64)
            .and_then(|v| v.checked_add(name_size as u64));
        if tables_end.is_none_or(|end| end > file_len) {
            return Err(Error::Format("TRE TOC/name tables run past end of file".into()));
        }

        f.seek(SeekFrom::Start(toc_offset))?;
        let mut toc_raw = vec![0u8; toc_size];
        f.read_exact(&mut toc_raw)?;
        let mut name_raw = vec![0u8; name_size];
        f.read_exact(&mut name_raw)?;

        let toc_bytes = maybe_decompress(&toc_raw, toc_comp, count.saturating_mul(24))?;
        let name_bytes = maybe_decompress(&name_raw, name_comp, uncomp_name_size)?;

        let actual_count = count.min(toc_bytes.len() / 24);
        let mut entries = Vec::with_capacity(actual_count);
        let mut index = HashMap::with_capacity(actual_count);
        for i in 0..actual_count {
            let base = i * 24;
            if base + 24 > toc_bytes.len() {
                break;
            }
            let crc = read_u32_le(&toc_bytes, base)?;
            let uncompressed_len = read_u32_le(&toc_bytes, base + 4)?;
            let offset = read_u32_le(&toc_bytes, base + 8)?;
            let compression = read_u32_le(&toc_bytes, base + 12)?;
            let compressed_len = read_u32_le(&toc_bytes, base + 16)?;
            let name_off = read_u32_le(&toc_bytes, base + 20)? as usize;

            let name = if name_off < name_bytes.len() {
                let tail = &name_bytes[name_off..];
                let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
                String::from_utf8_lossy(&tail[..end]).replace('\\', "/")
            } else {
                format!("unnamed_{i:06}")
            };

            let key = name.to_ascii_lowercase();
            index.insert(key, entries.len());
            entries.push(TreEntry {
                path: name,
                crc,
                uncompressed_len,
                offset,
                compression,
                compressed_len,
            });
        }

        Ok(Self {
            file_path,
            version,
            entries,
            index,
        })
    }

    pub fn entry(&self, virtual_path: &str) -> Option<&TreEntry> {
        let key = virtual_path.replace('\\', "/").to_ascii_lowercase();
        self.index.get(&key).map(|&i| &self.entries[i])
    }

    /// Reads and decompresses a resource payload from this `.tre` archive.
    pub fn read_file(&self, virtual_path: &str) -> Result<Option<Vec<u8>>> {
        let Some(e) = self.entry(virtual_path) else {
            return Ok(None);
        };
        self.read_entry(e).map(Some)
    }

    pub fn read_entry(&self, e: &TreEntry) -> Result<Vec<u8>> {
        let mut f = File::open(&self.file_path)?;
        let file_len = f.metadata()?.len();
        let read_len = if e.compression == COMP_NONE {
            e.uncompressed_len as usize
        } else {
            e.compressed_len as usize
        };
        if read_len > MAX_TRE_PAYLOAD || (e.uncompressed_len as usize) > MAX_TRE_PAYLOAD {
            return Err(Error::Format(format!("TRE entry {} exceeds size bound", e.path)));
        }
        if (e.offset as u64).checked_add(read_len as u64).is_none_or(|end| end > file_len) {
            return Err(Error::Format(format!("TRE entry {} runs past end of file", e.path)));
        }
        f.seek(SeekFrom::Start(e.offset as u64))?;
        let mut raw = vec![0u8; read_len];
        f.read_exact(&mut raw)?;
        maybe_decompress(&raw, e.compression, e.uncompressed_len as usize)
    }
}

/// Recursive Big-Endian SWG `FORM` / IFF chunk tree node (`.iff`, `.msh`, `.mgn`, `.sht`, `.sat`).
#[derive(Clone, Debug)]
pub struct IffNode {
    pub tag: [u8; 4],
    pub form_type: Option<[u8; 4]>,
    pub children: Vec<IffNode>,
    pub data_len: usize,
}

impl IffNode {
    pub fn tag_str(&self) -> String {
        String::from_utf8_lossy(&self.tag).into_owned()
    }

    pub fn form_str(&self) -> Option<String> {
        self.form_type.map(|t| String::from_utf8_lossy(&t).into_owned())
    }

    /// Parses an SWG Big-Endian IFF / FORM tree without copying leaf payloads.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let (node, _) = Self::parse_at(bytes, 0, 0)?;
        Ok(node)
    }

    fn parse_at(bytes: &[u8], off: usize, depth: usize) -> Result<(Self, usize)> {
        if depth > 48 {
            return Err(Error::Format("IFF nesting depth exceeded".into()));
        }
        if off + 8 > bytes.len() {
            return Err(Error::Format("truncated IFF header".into()));
        }
        let tag = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
        let size = u32::from_be_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]) as usize;
        let payload_start = off + 8;
        let payload_end = payload_start
            .checked_add(size)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| Error::Format(format!("IFF chunk {:?} size {size} out of bounds", String::from_utf8_lossy(&tag))))?;

        if &tag == b"FORM" && size >= 4 {
            let ft = [
                bytes[payload_start],
                bytes[payload_start + 1],
                bytes[payload_start + 2],
                bytes[payload_start + 3],
            ];
            let mut cur = payload_start + 4;
            let mut children = Vec::new();
            while cur + 8 <= payload_end {
                let (child, next) = Self::parse_at(bytes, cur, depth + 1)?;
                children.push(child);
                if next <= cur {
                    break;
                }
                cur = next;
            }
            Ok((
                Self {
                    tag,
                    form_type: Some(ft),
                    children,
                    data_len: size,
                },
                payload_end,
            ))
        } else {
            Ok((
                Self {
                    tag,
                    form_type: None,
                    children: Vec::new(),
                    data_len: size,
                },
                payload_end,
            ))
        }
    }

    /// Collects a compact summary of nested FORM/chunk tags for CLI inspection.
    pub fn format_tree(&self, max_depth: usize) -> String {
        fn walk(n: &IffNode, depth: usize, max_depth: usize, out: &mut String) {
            if depth > max_depth {
                return;
            }
            for _ in 0..depth {
                out.push_str("  ");
            }
            if let Some(ft) = n.form_str() {
                out.push_str(&format!("FORM[{ft}] ({} bytes, {} children)\n", n.data_len, n.children.len()));
            } else {
                out.push_str(&format!("{} ({} bytes)\n", n.tag_str(), n.data_len));
            }
            for c in &n.children {
                walk(c, depth + 1, max_depth, out);
            }
        }
        let mut s = String::new();
        walk(self, 0, max_depth, &mut s);
        s
    }
}

/// High-level catalog counts discovered across a local read-only SWG install.
#[derive(Clone, Debug, Default)]
pub struct SwgCatalogSummary {
    pub root: PathBuf,
    pub mounted_archives: usize,
    pub skipped_archives: usize,
    pub total_files: usize,
    pub textures_dds: usize,
    pub static_meshes: usize,
    pub skeletal_meshes: usize,
    pub swoop_assets: usize,
    pub starfighter_assets: usize,
    pub alien_species_assets: usize,
    pub weapon_prop_assets: usize,
}

/// Read-in-place mounted directory of local SWG `.tre` archives.
#[derive(Clone, Debug)]
pub struct SwgMount {
    pub root: PathBuf,
    pub archives: Vec<TreArchive>,
    pub skipped_archives: usize,
    /// Virtual lowercase path -> index into `archives` (later patch archives override earlier ones).
    lookup: HashMap<String, usize>,
    pub summary: SwgCatalogSummary,
}

impl SwgMount {
    /// Discovers a local read-only SWG install from an explicit `--swg-dir` path,
    /// `REDEMPTION_SWG_DIR`, or standard install folders on disk.
    pub fn discover(explicit: Option<&Path>) -> Option<PathBuf> {
        if let Some(p) = explicit {
            return p.is_dir().then(|| p.to_path_buf());
        }
        if let Ok(env_p) = std::env::var("REDEMPTION_SWG_DIR") {
            let p = PathBuf::from(env_p.trim());
            if p.is_dir() {
                return Some(p);
            }
        }
        for cand in SWG_DEFAULT_CANDIDATES {
            let p = Path::new(cand);
            if p.join("bottom.tre").is_file() {
                return Some(p.to_path_buf());
            }
        }
        None
    }

    /// Mounts all standard `.tre` archives in `root` (read-only).
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.is_dir() {
            return Err(Error::Format(format!("SWG directory not found: {}", root.display())));
        }
        let mut tre_paths: Vec<PathBuf> = fs::read_dir(&root)?
            .filter_map(|e| e.ok().map(|d| d.path()))
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("tre"))
            })
            .collect();
        // Mount `bottom.tre` first, then `data_*`, then `patch_*` so newer patches override cleanly.
        tre_paths.sort_by(|a, b| {
            let rank = |p: &Path| {
                let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                if n == "bottom.tre" {
                    (0u8, n)
                } else if n.starts_with("data_") {
                    (1u8, n)
                } else if n.starts_with("default_") {
                    (2u8, n)
                } else if n.starts_with("patch_") {
                    (3u8, n)
                } else {
                    (4u8, n)
                }
            };
            rank(a).cmp(&rank(b))
        });

        let mut archives = Vec::new();
        let mut skipped = 0usize;
        let mut lookup = HashMap::new();
        for p in tre_paths {
            match TreArchive::open(&p) {
                Ok(arc) => {
                    let idx = archives.len();
                    for e in &arc.entries {
                        lookup.insert(e.path.to_ascii_lowercase(), idx);
                    }
                    archives.push(arc);
                }
                Err(_) => {
                    skipped += 1;
                }
            }
        }

        let mut summary = SwgCatalogSummary {
            root: root.clone(),
            mounted_archives: archives.len(),
            skipped_archives: skipped,
            total_files: lookup.len(),
            ..Default::default()
        };

        for path in lookup.keys() {
            if path.ends_with(".dds") {
                summary.textures_dds += 1;
            } else if path.ends_with(".msh") {
                summary.static_meshes += 1;
            } else if path.ends_with(".mgn") {
                summary.skeletal_meshes += 1;
            }
            if path.contains("swoop") || path.contains("speederbike") {
                summary.swoop_assets += 1;
            }
            if path.contains("starfighter") || path.contains("xwing") || path.contains("tiefighter") || path.contains("ship/") {
                summary.starfighter_assets += 1;
            }
            if path.contains("twilek")
                || path.contains("rodian")
                || path.contains("zabrak")
                || path.contains("moncal")
                || path.contains("trandoshan")
                || path.contains("ithorian")
                || path.contains("wookiee")
                || path.contains("bothan")
            {
                summary.alien_species_assets += 1;
            }
            if path.contains("weapon") || path.contains("cantina") || path.contains("furniture") {
                summary.weapon_prop_assets += 1;
            }
        }

        Ok(Self {
            root,
            archives,
            skipped_archives: skipped,
            lookup,
            summary,
        })
    }

    pub fn read_file(&self, virtual_path: &str) -> Result<Option<Vec<u8>>> {
        let key = virtual_path.replace('\\', "/").to_ascii_lowercase();
        let Some(&idx) = self.lookup.get(&key) else {
            return Ok(None);
        };
        self.archives[idx].read_file(&key)
    }

    pub fn list_matching(&self, filter: &str, limit: usize) -> Vec<String> {
        let needle = filter.to_ascii_lowercase();
        let mut out: Vec<String> = self
            .lookup
            .keys()
            .filter(|k| needle.is_empty() || k.contains(&needle))
            .cloned()
            .collect();
        out.sort();
        if out.len() > limit {
            out.truncate(limit);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;

    #[test]
    fn synthetic_tre_v0005_and_iff_roundtrip() {
        // Build a tiny clean-room in-memory FORM/IFF payload
        let mut iff_payload = Vec::new();
        iff_payload.extend_from_slice(b"FORM");
        let leaf = b"DATA\x00\x00\x00\x04TEST";
        let form_size = (4 + leaf.len()) as u32;
        iff_payload.extend_from_slice(&form_size.to_be_bytes());
        iff_payload.extend_from_slice(b"SWGP");
        iff_payload.extend_from_slice(leaf);

        // Compress payload + TOC + names with zlib mode 2
        let mut enc_pay = ZlibEncoder::new(Vec::new(), Compression::default());
        enc_pay.write_all(&iff_payload).unwrap();
        let comp_pay = enc_pay.finish().unwrap();

        let data_offset = 36u32;
        let name_bytes = b"appearance/test_prop.iff\0".to_vec();
        let mut toc = Vec::new();
        toc.extend_from_slice(&0x12345678u32.to_le_bytes()); // crc
        toc.extend_from_slice(&(iff_payload.len() as u32).to_le_bytes()); // uncomp len
        toc.extend_from_slice(&data_offset.to_le_bytes()); // offset
        toc.extend_from_slice(&COMP_ZLIB.to_le_bytes()); // comp mode
        toc.extend_from_slice(&(comp_pay.len() as u32).to_le_bytes()); // comp len
        toc.extend_from_slice(&0u32.to_le_bytes()); // name_off

        let mut enc_toc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc_toc.write_all(&toc).unwrap();
        let comp_toc = enc_toc.finish().unwrap();

        let mut enc_names = ZlibEncoder::new(Vec::new(), Compression::default());
        enc_names.write_all(&name_bytes).unwrap();
        let comp_names = enc_names.finish().unwrap();

        let toc_off = data_offset + comp_pay.len() as u32;
        let mut file_bytes = Vec::new();
        file_bytes.extend_from_slice(b"EERT5000");
        file_bytes.extend_from_slice(&1u32.to_le_bytes());
        file_bytes.extend_from_slice(&toc_off.to_le_bytes());
        file_bytes.extend_from_slice(&COMP_ZLIB.to_le_bytes());
        file_bytes.extend_from_slice(&(comp_toc.len() as u32).to_le_bytes());
        file_bytes.extend_from_slice(&COMP_ZLIB.to_le_bytes());
        file_bytes.extend_from_slice(&(comp_names.len() as u32).to_le_bytes());
        file_bytes.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        file_bytes.extend_from_slice(&comp_pay);
        file_bytes.extend_from_slice(&comp_toc);
        file_bytes.extend_from_slice(&comp_names);

        let tmp = std::env::temp_dir().join("pr_test_cleanroom.tre");
        fs::write(&tmp, &file_bytes).unwrap();

        let arc = TreArchive::open(&tmp).expect("parse synthetic TRE");
        assert_eq!(arc.entries.len(), 1);
        let read_back = arc
            .read_file("appearance/test_prop.iff")
            .unwrap()
            .expect("entry found");
        assert_eq!(read_back, iff_payload);

        let parsed = IffNode::parse(&read_back).expect("parse IFF");
        assert_eq!(parsed.form_str().as_deref(), Some("SWGP"));
        assert_eq!(parsed.children.len(), 1);
        assert_eq!(parsed.children[0].tag_str(), "DATA");
        assert_eq!(parsed.children[0].data_len, 4);

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn rejects_zlib_bomb_and_oversized_entry_reads() {
        // Compress 64 KiB of zeros while claiming expected_len = 16 bytes -> must reject!
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(&vec![0u8; 64 * 1024]).unwrap();
        let bomb = enc.finish().unwrap();
        assert!(maybe_decompress(&bomb, COMP_ZLIB, 16).is_err());

        // Minimal valid TRE whose single entry declares a 3 GiB compressed_len past EOF.
        let mut toc = Vec::new();
        toc.extend_from_slice(&0u32.to_le_bytes()); // crc
        toc.extend_from_slice(&16u32.to_le_bytes()); // uncomp len
        toc.extend_from_slice(&36u32.to_le_bytes()); // offset
        toc.extend_from_slice(&COMP_ZLIB.to_le_bytes());
        toc.extend_from_slice(&(3u32 << 30).to_le_bytes()); // 3 GiB compressed_len
        toc.extend_from_slice(&0u32.to_le_bytes());
        let names = b"bomb.bin\0";
        let mut file_bytes = Vec::new();
        file_bytes.extend_from_slice(b"EERT5000");
        file_bytes.extend_from_slice(&1u32.to_le_bytes());
        file_bytes.extend_from_slice(&36u32.to_le_bytes()); // toc_offset
        file_bytes.extend_from_slice(&COMP_NONE.to_le_bytes());
        file_bytes.extend_from_slice(&(toc.len() as u32).to_le_bytes());
        file_bytes.extend_from_slice(&COMP_NONE.to_le_bytes());
        file_bytes.extend_from_slice(&(names.len() as u32).to_le_bytes());
        file_bytes.extend_from_slice(&(names.len() as u32).to_le_bytes());
        file_bytes.extend_from_slice(&toc);
        file_bytes.extend_from_slice(names);

        let tmp = std::env::temp_dir().join(format!("pr_test_tre_bomb_{}.tre", std::process::id()));
        fs::write(&tmp, &file_bytes).unwrap();
        let arc = TreArchive::open(&tmp).unwrap();
        assert!(arc.read_file("bomb.bin").is_err());
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn live_readonly_swg_bottom_tre_if_installed() {
        let Some(root) = SwgMount::discover(None) else {
            return; // Gracefully skipped on machines without a local SWG install
        };
        let mount = SwgMount::open(&root).expect("mount local SWG .tre directory");
        assert!(mount.summary.mounted_archives >= 1);
        assert!(mount.summary.total_files > 100);
        // Verify we can inflate at least one real IFF/FORM resource across the mounted archives
        let sample_path = mount
            .list_matching(".iff", 50)
            .into_iter()
            .find(|p| p.ends_with(".iff"))
            .expect("SWG mount contains .iff files");
        let bytes = mount
            .read_file(&sample_path)
            .expect("read .iff")
            .expect("present");
        let node = IffNode::parse(&bytes).expect("parse real SWG IFF");
        assert_eq!(node.tag_str(), "FORM");
    }
}
