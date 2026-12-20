//! How long until a movie can start: reading the file whole and decoding all its audio (what
//! `redemption --movie` did) against `Stream` (the header, the first frame and the first second
//! of audio). `cargo run --release -p tsl-movies --example latency -- NAME...`
use std::time::Instant;

use tsl_movies::{Movie, Stream};

fn main() {
    let game = std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    for name in std::env::args().skip(1) {
        let Some(path) = tsl_movies::find(&game, &name) else {
            println!("{name}: not found");
            continue;
        };
        let t = Instant::now();
        let mut m = Movie::open(&path).unwrap();
        let read = t.elapsed().as_secs_f64() * 1000.0;
        let pcm = if m.header.audio.is_empty() { 0 } else { m.decode_audio(0).unwrap().0.len() * 2 };
        let audio = t.elapsed().as_secs_f64() * 1000.0;
        m.next_frame().unwrap();
        let first = t.elapsed().as_secs_f64() * 1000.0;
        drop(m);
        let t = Instant::now();
        let mut s = Stream::open(&path).unwrap();
        let rate = s.header.audio.first().map(|a| a.sample_rate).unwrap_or(0);
        let mut out = Vec::new();
        if rate > 0 {
            s.open_audio(0).unwrap();
            // A second of audio ahead.
            let ahead = (s.header.fps().ceil() as usize).max(1);
            s.decode_audio_until(ahead, &mut out).unwrap();
        }
        let audio_s = t.elapsed().as_secs_f64() * 1000.0;
        s.next_frame().unwrap();
        let first_s = t.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{name}: whole file {:.1} MB read in {read:.0} ms, audio decoded ({:.1} MB of 16-bit) by {audio:.0} ms, first frame at {first:.0} ms | streamed: first second of audio at {audio_s:.0} ms, first frame at {first_s:.0} ms",
            std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) as f64 / 1e6,
            pcm as f64 / 1e6
        );
    }
}
