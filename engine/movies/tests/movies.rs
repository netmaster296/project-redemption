//! The install's movies (skipped without the install): every header parses, the first frames
//! and the audio decode to pinned checksums (taken from this decoder once it matched ffmpeg's
//! and binkw32's output frame for frame), and the audio packets decode to the
//! length they report.
mod common;

use tsl_movies::{Header, Movie};

fn sums(name: &str, frames: usize) -> Option<(u64, u64, u64)> {
    let path = common::movie(name)?;
    let mut m = Movie::open(&path).unwrap();
    let mut h = common::FNV_START;
    for _ in 0..frames {
        assert!(m.next_frame().unwrap());
        let f = m.frame();
        for p in [f.y(), f.u(), f.v()] {
            h = common::fnv(p.packed(), h);
        }
    }
    assert_eq!(m.video.stats.errors, 0);
    let mut rgba = Vec::new();
    m.rgba(&mut rgba);
    let rh = common::fnv(rgba.iter().copied(), common::FNV_START);
    let audio = if m.header.audio.is_empty() {
        0
    } else {
        let (s, _) = m.decode_audio(0).unwrap();
        common::fnv(tsl_movies::audio::to_i16(&s).iter().flat_map(|v| v.to_le_bytes()), common::FNV_START)
    };
    Some((h, rh, audio))
}

#[test]
fn the_first_frames_and_the_audio_are_pinned() {
    for (name, frames, want) in [
        ("Legal", 30, (0x739cfa3267fe3a35, 0xe584f494668a0e52, 0)),
        ("ObsidianEnt", 60, (0x875a0df21c92c79e, 0x2df50adfcf82ffaa, 0xd55cabf746a533b4)),
        ("TelMov05", 20, (0xcfb4aaaddd1dfb30, 0x0f01f8fd926b2165, 0x2af3d4c10afe2508)),
    ] {
        let Some(got) = sums(name, frames) else {
            eprintln!("skipped: no {name}.bik");
            continue;
        };
        assert_eq!(got, want, "{name}: (frames, last frame's RGBA, audio)");
    }
}

#[test]
fn every_header_parses() {
    let Some(dir) = common::install() else { return };
    let mut n = 0;
    for e in std::fs::read_dir(dir.join("Movies")).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|x| !x.eq_ignore_ascii_case("bik")) {
            continue;
        }
        let data = std::fs::read(&path).unwrap();
        let h = Header::parse(&data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(h.revision, b'i', "{}", path.display());
        assert_eq!(h.file_size as usize, data.len(), "{}", path.display());
        assert!(!h.has_alpha() && !h.gray());
        for t in &h.audio {
            assert!(t.dct() && t.channels() == 2 && [32000, 44100, 48000].contains(&t.sample_rate), "{}: {t:?}", path.display());
        }
        // The index covers the file: each frame starts where the last ended.
        for w in h.index.windows(2) {
            assert_eq!(w[0].offset + w[0].size, w[1].offset);
        }
        assert!(h.index[0].keyframe);
        n += 1;
    }
    assert!(n >= 70, "{n} movies");
}

#[test]
fn audio_packets_decode_to_what_they_report() {
    for name in ["ObsidianEnt", "TelMov05"] {
        let Some(path) = common::movie(name) else { continue };
        let m = Movie::open(&path).unwrap();
        let (samples, dec) = m.decode_audio(0).unwrap();
        assert_eq!(dec.stats.errors, 0);
        assert_eq!(dec.stats.reported_bytes, dec.stats.decoded_bytes, "{name}");
        // The track runs as long as the video, to within one block.
        let seconds = samples.len() as f64 / dec.channels as f64 / dec.sample_rate as f64;
        let block = dec.block_samples() as f64 / dec.sample_rate as f64;
        assert!((seconds - m.header.duration()).abs() < block + 1.0 / m.header.fps(), "{name}: audio {seconds} s, video {} s", m.header.duration());
    }
}

/// Every frame of every movie decodes without an error (`--ignored`: a few minutes).
#[test]
#[ignore]
fn every_frame_of_every_movie_decodes() {
    let Some(dir) = common::install() else { return };
    for e in std::fs::read_dir(dir.join("Movies")).unwrap() {
        let path = e.unwrap().path();
        let mut m = Movie::open(&path).unwrap();
        while m.next_frame().unwrap() {}
        assert_eq!(m.video.stats.errors + m.video.stats.short, 0, "{}", path.display());
        if !m.header.audio.is_empty() {
            let (_, dec) = m.decode_audio(0).unwrap();
            assert_eq!(dec.stats.errors, 0, "{}", path.display());
        }
    }
}
