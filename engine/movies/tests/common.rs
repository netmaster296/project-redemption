//! What the install tests share: the install's Movies folder (skipped when it isn't there).
#![allow(dead_code)]
use std::path::PathBuf;

pub fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }));
    dir.join("Movies").is_dir().then_some(dir)
}

pub fn movie(name: &str) -> Option<PathBuf> {
    let p = install()?.join("Movies").join(format!("{name}.bik"));
    p.is_file().then_some(p)
}

/// FNV-1a, 64-bit.
pub fn fnv(data: impl IntoIterator<Item = u8>, mut h: u64) -> u64 {
    for b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

pub const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;
