//! The consumed-length decoder against every whole server-to-player frame of the recorded
//! sessions' sidecars (`netlogs/frames-*.bin`, tsl-net `framelog`; "Whole
//! frames in the session logs").
//!
//! The decoder asks a [`ClientView`] about the client (creatures, doors, triggers, the area
//! baseitems.2da). A recording does not keep the client's state, so a frame passes when the
//! decoder consumes the whole body under at least one view: the base items come from the
//! install's baseitems.2da, and the other
//! answers are tried in every combination (a creature known or not, a door, a trigger with its
//! set or not). The DLL's `client_decode` shadow compares against the real client.
//!
//! Skipped (with a note) when the sidecars or the install are not on this machine
//! (`TSL_NETLOGS`, `TSL_DIR`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use tsl_formats::{Install, ResType};
use tsl_net::client::consume::BaseItemShape;
use tsl_net::client::{ClientView, Consumed, consumed_with};
use tsl_net::framelog::{Kind, Reader};

const DEFAULT_INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
const DEFAULT_NETLOGS: &str = "";

fn install_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map_or_else(|| PathBuf::from(DEFAULT_INSTALL), PathBuf::from);
    dir.join("chitin.key").is_file().then_some(dir)
}

/// baseitems.2da as the game reads it (override first, then the BIFs): the two columns the item
/// readers branch on, by row.
fn base_items() -> Option<Vec<BaseItemShape>> {
    let dir = install_dir()?;
    let install = Install::open(&dir).ok()?;
    let over = install.override_paths().ok()?.into_iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("baseitems.2da")));
    let data = match over {
        Some(path) => std::fs::read(path).ok()?,
        None => install.bif_resource("baseitems", ResType::from_extension("2da")?).ok()??,
    };
    let table = tsl_formats::twoda::TwoDA::parse(&data).ok()?;
    let (model, item) = (table.column("ModelType")?, table.column("ItemType")?);
    let int = |row, col| table.cell(row, col).trim().parse::<i64>().unwrap_or(0);
    Some((0..table.rows()).map(|row| BaseItemShape::from_columns(int(row, model), int(row, item))).collect())
}

struct Combo<'a> {
    bits: u8,
    items: &'a [BaseItemShape],
}

impl ClientView for Combo<'_> {
    fn creature_known(&self, _: u32) -> Option<bool> {
        Some(self.bits & 1 != 0)
    }
    fn area_loaded(&self) -> Option<bool> {
        Some(true)
    }
    fn door_known(&self, _: u32) -> Option<bool> {
        Some(self.bits & 2 != 0)
    }
    fn trigger_trapped(&self, _: u32) -> Option<bool> {
        Some(self.bits & 4 != 0)
    }
    fn base_item(&self, base: u32) -> Option<BaseItemShape> {
        self.items.get(base as usize).copied()
    }
}

#[test]
fn every_whole_recorded_frame_decodes_to_its_full_length() {
    let dir = std::env::var_os("TSL_NETLOGS").map_or_else(|| PathBuf::from(DEFAULT_NETLOGS), PathBuf::from);
    let Some(items) = base_items() else {
        eprintln!("no install on this machine (TSL_DIR); skipped");
        return;
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        eprintln!("no netlogs on this machine (TSL_NETLOGS); skipped");
        return;
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("frames-") && n.to_string_lossy().ends_with(".bin")))
        .collect();
    files.sort();
    let (mut frames, mut by_kind, mut sessions) = (0usize, BTreeMap::<(u8, u8), usize>::new(), 0usize);
    let mut bad = Vec::new();
    for path in &files {
        let Ok(file) = std::fs::File::open(path) else { continue };
        let Ok(reader) = Reader::new(std::io::BufReader::new(file)) else { continue };
        sessions += 1;
        for frame in reader.flatten() {
            if frame.kind() != Kind::S2c || frame.ours() || frame.bytes.len() < 3 {
                continue;
            }
            let body = frame.bytes.len() as u32 - 3;
            frames += 1;
            let mut ok = false;
            let mut last = Consumed::Short;
            for bits in 0..8 {
                last = consumed_with(&frame.bytes, &Combo { bits, items: &items });
                ok = match last {
                    Consumed::Bytes(n) => n == body,
                    Consumed::BytesOrAll(n) => n <= body,
                    _ => false,
                };
                if ok {
                    break;
                }
            }
            if ok {
                *by_kind.entry((frame.bytes[1], frame.bytes[2])).or_default() += 1;
            } else if bad.len() < 20 {
                let head: String = frame.bytes.iter().take(60).map(|b| format!("{b:02x}")).collect();
                bad.push(format!("{} {:#x}/{:#x}: {last:?} of {body}: {head}", path.file_name().unwrap().to_string_lossy(), frame.bytes[1], frame.bytes[2]));
            }
        }
    }
    eprintln!("{sessions} sidecars, {frames} server-to-player frames; decoded by (major, minor): {by_kind:x?}");
    assert!(bad.is_empty(), "{} not decoded to their full length:\n{}", bad.len(), bad.join("\n"));
    if sessions > 0 {
        assert!(frames > 0);
    }
}

/// The typed 'A', 'D' and 'W' records, and the single messages 5/2 and 3/8, over every whole
/// recorded server-to-player frame: each 'A', 'D' and 'W' record is typed (never `Other`), rebuilds
/// byte for byte with the writers, and the decoder's consumed length is `consumed_with`'s; a 5/2
/// frame gives its id exactly when the handler would call (a body of exactly the id)
/// a 3/8 frame `Message::UnloadModule`. Prints the tally the package names.
#[test]
fn every_recorded_a_d_w_record_is_typed_and_rebuilds() {
    use tsl_net::client::{Message, RecordValue, decode_with};
    let dir = std::env::var_os("TSL_NETLOGS").map_or_else(|| PathBuf::from(DEFAULT_NETLOGS), PathBuf::from);
    let Some(items) = base_items() else {
        eprintln!("no install on this machine (TSL_DIR); skipped");
        return;
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        eprintln!("no netlogs on this machine (TSL_NETLOGS); skipped");
        return;
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("frames-") && n.to_string_lossy().ends_with(".bin")))
        .collect();
    files.sort();
    let (mut a, mut d, mut w, mut mismatched, mut frames) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut a_types, mut d_types) = (BTreeMap::<u8, usize>::new(), BTreeMap::<u8, usize>::new());
    let (mut control, mut control_not_applied, mut unload) = (0usize, 0usize, 0usize);
    // The 'P' records (rc-client-appearance): typed, full blocks (flags 0xffff), deltas, untyped (a first BYTE not 5, or an
    // equipment entry of another kind), equipment 'A' and 'D' entries.
    let (mut p, mut p_full, mut p_delta, mut p_untyped, mut p_equip, mut p_unequip) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut bad = Vec::new();
    for path in &files {
        let Ok(file) = std::fs::File::open(path) else { continue };
        let Ok(reader) = Reader::new(std::io::BufReader::new(file)) else { continue };
        for frame in reader.flatten() {
            if frame.kind() != Kind::S2c || frame.ours() || frame.bytes.len() < 3 {
                continue;
            }
            let bytes = &frame.bytes;
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            match (bytes[1], bytes[2]) {
                (5, 2) => {
                    let Ok(decoded) = decode_with(bytes, &Combo { bits: 7, items: &items }) else {
                        // A body shorter than the id: the read overflows.
                        assert!(bytes.len() < 7, "{name}: 5/2 of {} bytes not decoded", bytes.len());
                        continue;
                    };
                    let whole = bytes.len() == 7;
                    match decoded.message {
                        Some(Message::ObjectControl(id)) if whole && id.raw() == u32::from_le_bytes(bytes[3..7].try_into().unwrap()) => control += 1,
                        None if !whole => control_not_applied += 1,
                        other => bad.push(format!("{name}: 5/2 of {} bytes: {other:?}", bytes.len())),
                    }
                    continue;
                }
                (3, 8) => {
                    match decode_with(bytes, &Combo { bits: 7, items: &items }) {
                        Ok(decoded) if decoded.message == Some(Message::UnloadModule) => unload += 1,
                        other => bad.push(format!("{name}: 3/8: {:?}", other.map(|d| d.message))),
                    }
                    continue;
                }
                (5, 1) => {}
                _ => continue,
            }
            let body = bytes.len() as u32 - 3;
            frames += 1;
            // The first view under which the handler reads the whole body, as client_frames_bin's other test.
            let bits = (0..8u8).find(|&bits| matches!(consumed_with(bytes, &Combo { bits, items: &items }), Consumed::Bytes(n) if n == body)).unwrap_or(7);
            let view = Combo { bits, items: &items };
            let decoded = match decode_with(bytes, &view) {
                Ok(decoded) => {
                    if decoded.consumed != consumed_with(bytes, &view) {
                        mismatched += 1;
                        bad.push(format!("{name}: consumed {:?} not {:?}", decoded.consumed, consumed_with(bytes, &view)));
                    }
                    decoded.records
                }
                Err(e) => e.partial,
            };
            for rec in &decoded {
                let at = 3 + rec.start as usize..3 + (rec.start + rec.consumed) as usize;
                match (&rec.value, rec.kind) {
                    (RecordValue::Create { object_type, .. }, b'A') => {
                        a += 1;
                        *a_types.entry(*object_type).or_default() += 1;
                    }
                    (RecordValue::Delete(delete), b'D') => {
                        d += 1;
                        *d_types.entry(delete.object_type).or_default() += 1;
                    }
                    (RecordValue::Trailer { .. }, b'W') => w += 1,
                    (RecordValue::Appearance { id, value }, b'P') => {
                        p += 1;
                        if value.flags == 0xffff {
                            p_full += 1;
                        } else if value.flags & 0x200 != 0 {
                            p_delta += 1;
                        }
                        if id.server().raw() != value.id {
                            mismatched += 1;
                            bad.push(format!("{name}: 'P' id {:#x} kept as {:#x}", id.raw(), value.id));
                        }
                        for e in value.equipment.iter().flat_map(|(_, list)| list) {
                            match e {
                                tsl_net::update::EquipRecord::Equip { .. } => p_equip += 1,
                                tsl_net::update::EquipRecord::Unequip { .. } => p_unequip += 1,
                            }
                        }
                    }
                    (RecordValue::Other, b'P') => {
                        p_untyped += 1;
                        continue;
                    }
                    (_, b'A' | b'D' | b'W' | b'P') => {
                        mismatched += 1;
                        bad.push(format!("{name}: {:?} not typed: {:?}", rec.kind as char, rec.value));
                        continue;
                    }
                    _ => continue,
                }
                if rec.value.rebuild().as_deref() != Some(&bytes[at]) {
                    mismatched += 1;
                    if bad.len() < 20 {
                        bad.push(format!("{name}: {:?} does not rebuild: {:?}", rec.kind as char, rec.value));
                    }
                }
            }
        }
    }
    eprintln!("{} 5/1 frames; typed A {a} D {d} W {w}, {mismatched} mismatched; A by type {a_types:?}, D by type {d_types:?}", frames);
    eprintln!("5/2: {control} applied, {control_not_applied} left (body not exactly the id); 3/8: {unload}");
    eprintln!("'P' typed {p} (full {p_full}, delta {p_delta}; equipment 'A' {p_equip}, 'D' {p_unequip}), not typed {p_untyped}");
    assert!(bad.is_empty() && mismatched == 0, "{} problems:\n{}", bad.len(), bad.join("\n"));
    if frames > 0 {
        assert!(a > 0 && d > 0 && w > 0 && p > 0);
    }
}
