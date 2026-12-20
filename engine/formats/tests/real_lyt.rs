//! Every.lyt in the real install (TSL_DIR, or the default Steam install; skipped without one) through
//! CLYT::LoadLayout's port (`Layout::parse`) and the older toolset-tolerant reader: on files the engine can
//! read they must agree exactly, and every file must load.

use std::path::PathBuf;

use tsl_formats::lyt::Layout;
use tsl_formats::{Archive, Install, ResType};

const DEFAULT_INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

#[test]
fn every_lyt_loads_the_way_game_reads_it() {
    let dir = std::env::var_os("TSL_DIR").map_or_else(|| PathBuf::from(DEFAULT_INSTALL), PathBuf::from);
    if !dir.join("chitin.key").is_file() {
        eprintln!("no KOTOR II install at {} (set TSL_DIR): skipped", dir.display());
        return;
    }
    let install = Install::open(&dir).expect("install opens");
    let lyt = ResType::from_extension("lyt").expect("lyt is a known type");
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for path in install.archive_paths().unwrap() {
        let Ok(archive) = Archive::open(&path) else { continue };
        for e in archive.entries.iter().filter(|e| e.restype == lyt) {
            files.push((format!("{}:{}", path.file_name().unwrap().to_string_lossy(), e.resref), archive.read(e).unwrap().to_vec()));
        }
    }
    for (i, bif) in install.bifs.iter().enumerate() {
        for e in bif.entries.iter().filter(|e| e.restype == lyt) {
            files.push((format!("bif{i}:{}", e.resref), bif.read(e).unwrap()));
        }
    }
    for path in install.override_paths().unwrap() {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lyt")) {
            files.push((path.display().to_string(), std::fs::read(&path).unwrap()));
        }
    }
    assert!(files.len() > 80, "found only {} lyt files", files.len());
    let (mut rooms, mut hooks, mut lf, mut blank, mut failures) = (0usize, 0usize, 0usize, 0usize, Vec::new());
    for (name, data) in &files {
        if !data.windows(2).any(|w| w == b"\r\n") {
            lf += 1;
        }
        if data.windows(4).any(|w| w == b"\r\n\r\n") {
            blank += 1;
        }
        match (Layout::parse(data), Layout::parse_lenient(data)) {
            (Ok(a), Ok(b)) if a == b => {
                rooms += a.rooms.len();
                hooks += a.door_hooks.len();
            }
            (Ok(_), Ok(_)) => failures.push(format!("{name}: the engine port and the lenient reader differ")),
            (a, b) => failures.push(format!("{name}: exe port {:?}, lenient {:?}", a.err(), b.err())),
        }
    }
    eprintln!("{} lyt files, {rooms} rooms, {hooks} door hooks, {lf} without CRLF, {blank} with a blank line", files.len());
    assert!(failures.is_empty(), "{} files: {:#?}", failures.len(), &failures[..failures.len().min(10)]);
}
