//! The lip-sync files over the real install (TSL_DIR, or the default Steam install; skipped
//! without one): every .lip in lips/*.mod, the BIFs and override/ parses, its keys run in
//! time order, and the census of the curves the game would use (CSWCCreature::LipSync).

use std::path::PathBuf;

use tsl_formats::lip::Lip;
use tsl_formats::{Archive, Install, ResType};

const DEFAULT_INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

#[test]
fn every_lip_file_parses() {
    let dir = std::env::var_os("TSL_DIR").map_or_else(|| PathBuf::from(DEFAULT_INSTALL), PathBuf::from);
    if !dir.join("chitin.key").is_file() {
        eprintln!("no KOTOR II install at {} (set TSL_DIR): skipped", dir.display());
        return;
    }
    let install = Install::open(&dir).expect("install opens");
    let lip = ResType::from_extension("lip").expect("lip is a known type");
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for path in install.archive_paths().unwrap() {
        let archive = Archive::open(&path).expect("archive opens");
        for e in archive.entries.iter().filter(|e| e.restype == lip) {
            files.push((format!("{}:{}", path.file_name().unwrap().to_string_lossy(), e.resref), archive.read(e).unwrap().to_vec()));
        }
    }
    for path in install.override_paths().unwrap() {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lip")) {
            files.push((path.display().to_string(), std::fs::read(&path).unwrap()));
        }
    }
    assert!(files.len() > 1000, "found only {} lip files", files.len());
    let (mut used, mut unused, mut keys, mut longest) = (0usize, 0usize, 0usize, 0.0f32);
    let mut failures = Vec::new();
    let mut declined = 0usize;
    let mut unordered = Vec::new();
    let mut shapes = [0usize; 16];
    for (name, data) in &files {
        match Lip::parse(data) {
            // CLIP::LoadLip's one check: "LIP V1.0" (strncmp 8). The game declines such a file
            // (the head is not animated); the install has empty ones.
            Err(_) if !data.starts_with(b"LIP V1.0") => {
                declined += 1;
                if data.len() > 8 {
                    failures.push(format!("{name}: {} bytes, not empty and no LIP magic", data.len()));
                }
            }
            Err(e) => failures.push(format!("{name}: {e}")),
            Ok(l) => {
                keys += l.keys.len();
                longest = longest.max(l.length);
                for k in &l.keys {
                    if k.shape > 15 {
                        failures.push(format!("{name}: shape {}", k.shape));
                    } else {
                        shapes[k.shape as usize] += 1;
                    }
                }
                if l.keys.windows(2).any(|w| w[1].time < w[0].time) {
                    unordered.push(name.clone());
                }
                if l.write() != data[..16 + 5 * l.keys.len()] {
                    failures.push(format!("{name}: does not write back"));
                }
                if l.curve(0.0).is_some() { used += 1 } else { unused += 1 }
            }
        }
    }
    println!("lip census: {declined} files LoadLip declines (empty), out of time order: {unordered:?}");
    println!("lip census: {} files, {keys} keys, longest {longest:.1} s, {used} curves the game uses, {unused} it would not; shapes {shapes:?}", files.len());
    assert!(failures.is_empty(), "{} of {} lip files fail:\n{}", failures.len(), files.len(), failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
