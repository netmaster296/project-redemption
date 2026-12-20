//! Prints the checksums tests/movies.rs pins: FNV-1a over the first N frames' Y, U, V and over
//! the 16-bit audio.
#[path = "../tests/common.rs"]
mod common;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (name, n) = (&args[0], args[1].parse::<usize>().unwrap());
    let mut m = tsl_movies::Movie::open(&common::movie(name).unwrap()).unwrap();
    let mut h = common::FNV_START;
    for _ in 0..n {
        m.next_frame().unwrap();
        let f = m.frame();
        for p in [f.y(), f.u(), f.v()] {
            h = common::fnv(p.packed(), h);
        }
    }
    let mut rgba = Vec::new();
    m.rgba(&mut rgba);
    let rh = common::fnv(rgba.iter().copied(), common::FNV_START);
    let audio = if m.header.audio.is_empty() { 0 } else {
        let (s, _) = m.decode_audio(0).unwrap();
        common::fnv(tsl_movies::audio::to_i16(&s).iter().flat_map(|v| v.to_le_bytes()), common::FNV_START)
    };
    println!("{name}: first {n} frames {h:#018x}, frame {} rgba {rh:#018x}, audio {audio:#018x}", n - 1);
}
