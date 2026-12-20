//! Counts the recorded 0x12 (CC) frames by kind and, for kind 0xb, by sub-kind:
//! `cargo run --release -p tsl-net --example cc_census [NETLOGS]` (default `TSL_NETLOGS`).
use std::collections::BTreeMap;
use tsl_net::framelog::{Kind, Reader};

fn main() {
    let dir = std::env::args().nth(1).or_else(|| std::env::var("TSL_NETLOGS").ok()).expect("a netlogs folder");
    let (mut kinds, mut subs) = (BTreeMap::<u8, (usize, usize)>::new(), BTreeMap::<u16, usize>::new());
    let mut files = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if !(n.starts_with("frames-") && n.ends_with(".bin")) {
            continue;
        }
        let Ok(reader) = Reader::new(std::io::BufReader::new(std::fs::File::open(e.path()).unwrap())) else { continue };
        files += 1;
        for f in reader.flatten() {
            if f.kind() != Kind::S2c || f.ours() || f.bytes.len() < 3 || f.bytes[1] != 0x12 {
                continue;
            }
            let k = f.bytes[2];
            let c = kinds.entry(k).or_default();
            c.0 += 1;
            c.1 += f.bytes.len();
            if k == 0xb && f.bytes.len() >= 5 {
                *subs.entry(u16::from_le_bytes([f.bytes[3], f.bytes[4]])).or_default() += 1;
            }
        }
    }
    println!("{files} sidecars");
    for (k, (n, b)) in &kinds {
        println!("kind {k:#x}: {n} frames, {b} bytes");
    }
    let mut s: Vec<_> = subs.into_iter().collect();
    s.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (k, n) in s {
        println!("sub {k:#x}: {n}");
    }
}
