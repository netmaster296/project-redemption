//! Prints the creature 'U' records of a whole-frame sidecar (netlogs/frames-<stamp>[-guest].bin),
//! one TSV row per record, for reading what the host's server tells a client about a creature
//! (the 0x4 bit's animation and path, the position and the facing).
//!
//! cargo run --release -p tsl-net --example u_records -- FILE [ID_HEX ...]
//!
//! Columns: t_ms, player, id (wire form, hex), mask (hex), x, y, z, facing x, y, animation (hex,
//! "-" without the 0x4 bit), anim speed, path points (count, "-" without the 0x4 bit), path
//! flags, the points themselves ("x,y;x,y", "-" without any). Only the s2c 5/1 frames that decode (the partial records of one that does not are
//! kept). With ids, only those creatures.

use std::io::Write;

use tsl_net::client::consume::Everything;
use tsl_net::client::{RecordValue, decode_with};
use tsl_net::framelog::{Kind, Loaded};
use tsl_net::update::CREATURE;

fn f(bits: u32) -> String {
    format!("{:.3}", f32::from_bits(bits))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: u_records FILE [ID_HEX ...]");
        std::process::exit(2);
    };
    let ids: Vec<u32> = args.filter_map(|a| u32::from_str_radix(a.trim_start_matches("0x"), 16).ok()).collect();
    let loaded = Loaded::load(&path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    });
    let view = Everything(true);
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    let mut stats = (0usize, 0usize);
    let mut reasons: std::collections::BTreeMap<String, usize> = Default::default();
    for frame in loaded.frames.iter().filter(|f| f.kind() == Kind::S2c && f.received() || f.kind() == Kind::S2c && !f.ours()) {
        if frame.major_minor() != Some((5, Some(1))) {
            continue;
        }
        let records = match decode_with(&frame.bytes, &view) {
            Ok(d) => {
                stats.0 += 1;
                d.records
            }
            Err(e) => {
                stats.1 += 1;
                *reasons.entry(format!("{:?}", e.reason)).or_insert(0usize) += 1;
                e.partial
            }
        };
        for record in &records {
            let RecordValue::Update(u) = &record.value else { continue };
            if u.object_type != CREATURE || (!ids.is_empty() && !ids.contains(&u.id.0)) {
                continue;
            }
            let m = u.mask;
            let listed = if u.path.points.is_empty() {
                "-".to_string()
            } else {
                u.path.points.iter().map(|(x, y)| format!("{:.3},{:.3}", f32::from_bits(*x), f32::from_bits(*y))).collect::<Vec<_>>().join(";")
            };
            let (anim, speed, points, flags) = if m & 4 != 0 {
                (
                    format!("{:#x}", u.animation),
                    f(u.anim_speed),
                    format!("{}", u.path.points.len()),
                    format!("stationary={} count8c={} start9c={}", u.path.stationary as u8, u.path.count_8c, u.path.start_9c),
                )
            } else {
                ("-".into(), "-".into(), "-".into(), "-".into())
            };
            let (p, o) = (u.position, u.orientation);
            let (px, py, pz) = if m & 1 != 0 { (f(p[0]), f(p[1]), f(p[2])) } else { ("-".into(), "-".into(), "-".into()) };
            let (ox, oy) = if m & 2 != 0 { (f(o[0]), f(o[1])) } else { ("-".into(), "-".into()) };
            let _ = writeln!(
                out,
                "{}\t{}\t{:#x}\t{:#x}\t{px}\t{py}\t{pz}\t{ox}\t{oy}\t{anim}\t{speed}\t{points}\t{flags}\t{listed}",
                frame.t_ms, frame.player, u.id.0, m
            );
        }
    }
    drop(out);
    eprintln!("5/1 frames decoded whole: {}, partial: {} {:?}", stats.0, stats.1, reasons);
}
