//! Read-in-place loader for optional locally installed *Star Wars: Jedi Starfighter* (PS2)
//! `STREAMS.PAK` orchestral space-combat scores (`SCRX` stereo Sony PS2 SPU2 ADPCM).
//!
//! Strictly read-only, in-place data access: no proprietary audio assets are stored in or
//! extracted into the repository. If the user does not have a local ISO at `REDEMPTION_JSF_ISO`
//! or the standard local ROM path, [`load_scx_pcm`] returns `None` and callers fall back
//! cleanly to KOTOR II's retail `StreamMusic`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::decode::Pcm;

const ISO_SECTOR_SIZE: u64 = 2048;

/// Standard Sony PS2 SPU2 ADPCM 5-filter predictor table (`f0 / 64`, `f1 / 64`).
const PS2_ADPCM_COEF: [(f32, f32); 5] = [
    (0.0, 0.0),
    (60.0 / 64.0, 0.0),
    (115.0 / 64.0, -52.0 / 64.0),
    (98.0 / 64.0, -55.0 / 64.0),
    (122.0 / 64.0, -60.0 / 64.0),
];

struct JsfIndex {
    iso_path: PathBuf,
    pak_base: u64,
    entries: HashMap<String, (u64, u32)>,
}

static JSF_INDEX: OnceLock<Option<JsfIndex>> = OnceLock::new();

fn candidate_iso_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(env_path) = std::env::var("REDEMPTION_JSF_ISO") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            out.push(PathBuf::from(trimmed));
        }
    }
    out.push(PathBuf::from(r"C:\Games\ROMs\Star Wars - Jedi Starfighter (USA).iso"));
    out.push(PathBuf::from(r"C:\Games\ROMs\Star Wars - Jedi Starfighter (USA) [Mods].iso"));
    out
}

/// Locates `STREAMS.PAK;1` inside an ISO-9660 image by parsing the Primary Volume Descriptor
/// (sector 16) and root directory extent directly.
fn find_streams_pak_in_iso(f: &mut File) -> Option<(u64, u64)> {
    let mut pvd = [0u8; 2048];
    f.seek(SeekFrom::Start(16 * ISO_SECTOR_SIZE)).ok()?;
    f.read_exact(&mut pvd).ok()?;
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return None;
    }
    // Root Directory Record starts at byte 156 of the Primary Volume Descriptor.
    let root_lba = u32::from_le_bytes(pvd[156 + 2..156 + 6].try_into().ok()?) as u64;
    let root_len = u32::from_le_bytes(pvd[156 + 10..156 + 14].try_into().ok()?) as usize;
    if root_len == 0 || root_len > 1024 * 1024 {
        return None;
    }
    let mut dir = vec![0u8; root_len];
    f.seek(SeekFrom::Start(root_lba * ISO_SECTOR_SIZE)).ok()?;
    f.read_exact(&mut dir).ok()?;

    let mut pos = 0usize;
    while pos < dir.len() {
        let rec_len = dir[pos] as usize;
        if rec_len == 0 {
            // Advance to next 2048-byte sector boundary inside directory extent.
            let next_sector = ((pos / 2048) + 1) * 2048;
            if next_sector >= dir.len() {
                break;
            }
            pos = next_sector;
            continue;
        }
        if pos + rec_len > dir.len() || rec_len < 34 {
            break;
        }
        let name_len = dir[pos + 32] as usize;
        if 33 + name_len <= rec_len {
            let raw_name = &dir[pos + 33..pos + 33 + name_len];
            let name = String::from_utf8_lossy(raw_name);
            let upper = name.to_ascii_uppercase();
            if upper == "STREAMS.PAK" || upper == "STREAMS.PAK;1" {
                let lba = u32::from_le_bytes(dir[pos + 2..pos + 6].try_into().ok()?) as u64;
                let size = u32::from_le_bytes(dir[pos + 10..pos + 14].try_into().ok()?) as u64;
                return Some((lba * ISO_SECTOR_SIZE, size));
            }
        }
        pos += rec_len;
    }
    None
}

fn build_index_for_iso(path: &Path) -> Option<JsfIndex> {
    let mut f = File::open(path).ok()?;
    let (pak_base, pak_size) = find_streams_pak_in_iso(&mut f)?;

    let mut hdr = [0u8; 47];
    f.seek(SeekFrom::Start(pak_base)).ok()?;
    f.read_exact(&mut hdr).ok()?;
    if &hdr[0..16] != b"Europa Packfile\0" {
        return None;
    }
    let table_off = u32::from_le_bytes(hdr[0x15..0x19].try_into().ok()?) as u64;
    let table_size = u32::from_le_bytes(hdr[0x19..0x1d].try_into().ok()?) as usize;
    let nfiles = u32::from_le_bytes(hdr[0x1d..0x21].try_into().ok()?) as usize;
    if table_off + table_size as u64 > pak_size || table_size > 16 * 1024 * 1024 {
        return None;
    }

    let mut tbl = vec![0u8; table_size];
    f.seek(SeekFrom::Start(pak_base + table_off)).ok()?;
    f.read_exact(&mut tbl).ok()?;

    // STREAMS.PAK uses 16-byte per-entry metadata (`offset, size, extra, timestamp`).
    let mut entries = HashMap::with_capacity(nfiles);
    let mut pos = 0usize;
    for _ in 0..nfiles {
        if pos >= tbl.len() {
            break;
        }
        let nl = tbl[pos] as usize;
        pos += 1;
        if pos + nl + 16 > tbl.len() {
            break;
        }
        let raw_name = &tbl[pos..pos + nl];
        let trimmed = raw_name.split(|&b| b == 0).next().unwrap_or(raw_name);
        let name = String::from_utf8_lossy(trimmed).to_ascii_lowercase();
        pos += nl;
        let off = u32::from_le_bytes(tbl[pos..pos + 4].try_into().ok()?) as u64;
        let sz = u32::from_le_bytes(tbl[pos + 4..pos + 8].try_into().ok()?);
        pos += 16;
        entries.insert(name, (off, sz));
    }

    Some(JsfIndex {
        iso_path: path.to_path_buf(),
        pak_base,
        entries,
    })
}

fn index() -> Option<&'static JsfIndex> {
    JSF_INDEX
        .get_or_init(|| {
            for p in candidate_iso_paths() {
                if p.exists()
                    && let Some(idx) = build_index_for_iso(&p)
                {
                    return Some(idx);
                }
            }
            None
        })
        .as_ref()
}

/// Decodes one mono Sony PS2 SPU2 ADPCM channel stream (16 bytes -> 28 samples per block).
fn decode_ps2_adpcm_channel(data: &[u8], gain: f32) -> Vec<i16> {
    let blocks = data.len() / 16;
    let mut out = Vec::with_capacity(blocks * 28);
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    for blk in data.chunks_exact(16) {
        let pf = blk[0];
        let shift = (pf & 0x0F).min(12);
        let pred = ((pf >> 4) & 0x0F) as usize;
        let (f0, f1) = if pred < PS2_ADPCM_COEF.len() {
            PS2_ADPCM_COEF[pred]
        } else {
            (0.0, 0.0)
        };
        for &byte in &blk[2..16] {
            for raw_nib in [byte & 0x0F, (byte >> 4) & 0x0F] {
                let nib = if raw_nib >= 8 { (raw_nib as i32) - 16 } else { raw_nib as i32 };
                let s = ((nib << 12) >> shift) as f32;
                let val = (s + s1 * f0 + s2 * f1).clamp(-32768.0, 32767.0);
                s2 = s1;
                s1 = val;
                let scaled = (val * gain).clamp(-32768.0, 32767.0);
                out.push(scaled.round() as i16);
            }
        }
    }
    out
}

/// Decodes a stereo LucasArts `SCRX` (PS2 interleaved `VAGp` ADPCM) blob into 16-bit interleaved PCM.
pub fn decode_scrx(blob: &[u8]) -> Option<Pcm> {
    if blob.len() < 0x100 || &blob[0..4] != b"SCRX" {
        return None;
    }
    let channels = blob[7] as usize;
    let stride = u16::from_le_bytes(blob[8..10].try_into().ok()?) as usize;
    let hdr_sz = u16::from_le_bytes(blob[10..12].try_into().ok()?) as usize;
    if channels != 2 || stride < 16 || !stride.is_multiple_of(16) || hdr_sz + 0x80 >= blob.len() {
        return None;
    }
    if &blob[hdr_sz..hdr_sz + 4] != b"VAGp" {
        return None;
    }
    let rate = u32::from_be_bytes(blob[hdr_sz + 16..hdr_sz + 20].try_into().ok()?);
    if !(8_000..=96_000).contains(&rate) {
        return None;
    }
    let start = hdr_sz + 0x80;
    let payload = &blob[start..];
    let pair = stride * 2;
    let npairs = payload.len() / pair;
    let mut left_adpcm = Vec::with_capacity(npairs * stride);
    let mut right_adpcm = Vec::with_capacity(npairs * stride);
    for chunk in payload.chunks_exact(pair) {
        left_adpcm.extend_from_slice(&chunk[..stride]);
        right_adpcm.extend_from_slice(&chunk[stride..]);
    }
    // Gentle 0.78 gain keeps orchestral brass balanced cleanly beneath KOTOR II blasters & crew radio.
    let left = decode_ps2_adpcm_channel(&left_adpcm, 0.78);
    let right = decode_ps2_adpcm_channel(&right_adpcm, 0.78);
    let frames = left.len().min(right.len());
    if frames == 0 {
        return None;
    }
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        samples.push(left[i]);
        samples.push(right[i]);
    }
    Some(Pcm {
        rate,
        channels: 2,
        samples,
        bad_frames: 0,
    })
}

/// Reads and decodes a `.scx` orchestral music stream directly in-place from the user's local
/// *Star Wars: Jedi Starfighter* ISO (`STREAMS.PAK`), if present on disk.
pub fn load_scx_pcm(scx_name: &str) -> Option<Pcm> {
    let idx = index()?;
    let key = scx_name.trim().to_ascii_lowercase();
    let &(off, sz) = idx.entries.get(&key)?;
    if sz < 0x100 || sz > 32 * 1024 * 1024 {
        return None;
    }
    let mut f = File::open(&idx.iso_path).ok()?;
    let mut blob = vec![0u8; sz as usize];
    f.seek(SeekFrom::Start(idx.pak_base + off)).ok()?;
    f.read_exact(&mut blob).ok()?;
    decode_scrx(&blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_decodes_local_jsf_iso_if_present() {
        let Some(idx) = index() else {
            // On machines without a local Jedi Starfighter ISO, graceful None fallback is expected.
            return;
        };
        assert!(idx.entries.len() > 5000, "STREAMS.PAK should index all entries");
        for track in ["03_prisoners.scx", "08_blockade.scx", "16_fleet.scx", "16_fleetc.scx"] {
            let pcm = load_scx_pcm(track).unwrap_or_else(|| panic!("expected {track} to decode"));
            assert_eq!(pcm.rate, 44100);
            assert_eq!(pcm.channels, 2);
            assert!(pcm.frames() > 44100 * 30, "{track} should be >30s long");
            let peak = pcm.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            assert!(peak > 2000, "{track} must decode to audible non-silent orchestral PCM");
        }
    }
}
