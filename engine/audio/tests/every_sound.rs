//! Every sound in the install decodes: the BIFs' and override/'s WAVs, the module archives'
//! (none in KOTOR II), and every file in StreamMusic, StreamSounds and StreamVoice. Skipped
//! without an install (TSL_GAME_DIR, else the Steam library's).
//!
//! `cargo test --release -p tsl-audio --test every_sound -- --nocapture` prints the counts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use tsl_audio::decode::{self, Codec, Container};
use tsl_formats::{Archive, Install, ResType};

const STEAM_TSL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };
const STEAM_K1: &str = r"C:\Program Files (x86)\Steam\steamapps\common\swkotor";

fn install(var: &str, default: &str) -> Option<PathBuf> {
    let dir = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default));
    dir.join("chitin.key").is_file().then_some(dir)
}

/// Where a sound comes from: the resource's place, and how to read it.
enum Source {
    File(PathBuf),
    Archive(usize, usize),
}

struct Found {
    place: String,
    name: String,
    source: Source,
}

fn is_sound_type(t: ResType) -> bool {
    // wav, mp3, wma
    matches!(t.0, 4 | 8 | 11)
}

fn collect(root: &Path, stream_dirs: &[&str]) -> (Vec<Found>, Vec<Archive>) {
    let install = Install::open(root).expect("chitin.key");
    let mut archives: Vec<Archive> = Vec::new();
    let mut found = Vec::new();
    let mut add_archive = |archive: Archive, place: String, found: &mut Vec<Found>| {
        let index = archives.len();
        for (e, entry) in archive.entries.iter().enumerate() {
            if is_sound_type(entry.restype) {
                found.push(Found { place: place.clone(), name: entry.file_name(), source: Source::Archive(index, e) });
            }
        }
        archives.push(archive);
    };
    for (i, bif) in install.bifs.into_iter().enumerate() {
        let place = install.key.bifs[i].path.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
        add_archive(bif, place, &mut found);
    }
    let modules = Install::open(root).unwrap().archive_paths().unwrap();
    for path in modules {
        if let Ok(a) = Archive::open(&path) {
            add_archive(a, "modules".into(), &mut found);
        }
    }
    let sound_file = |p: &Path| p.extension().is_some_and(|e| ["wav", "mp3", "wma"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    if let Ok(dir) = std::fs::read_dir(root.join("override")) {
        for e in dir.flatten() {
            let p = e.path();
            if p.is_file() && sound_file(&p) {
                found.push(Found { place: "override".into(), name: e.file_name().to_string_lossy().into(), source: Source::File(p) });
            }
        }
    }
    for &stream in stream_dirs {
        let mut stack = vec![root.join(stream)];
        while let Some(dir) = stack.pop() {
            let Ok(listing) = std::fs::read_dir(&dir) else { continue };
            for e in listing.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    found.push(Found { place: stream.to_ascii_lowercase(), name: e.file_name().to_string_lossy().into(), source: Source::File(p) });
                }
            }
        }
    }
    (found, archives)
}

#[derive(Default)]
struct Tally {
    kinds: BTreeMap<(String, Container, Codec, u32, u16), usize>,
    failures: Vec<String>,
    bad_frames: Vec<String>,
    seconds: f64,
    /// Files whose WAVE data chunk states more than the file holds.
    short: Vec<String>,
}

/// Decodes everything in parallel.
fn check(found: &[Found], archives: &[Archive], mut also: impl FnMut(&Found, &[u8], &decode::Info) + Send) -> Tally {
    let next = AtomicUsize::new(0);
    let tally = Mutex::new(Tally::default());
    let also = Mutex::new(&mut also);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = found.get(i) else { break };
                    let data = match &f.source {
                        Source::File(p) => std::fs::read(p).map_err(|e| e.to_string()),
                        Source::Archive(a, e) => archives[*a].read(&archives[*a].entries[*e]).map_err(|e| e.to_string()),
                    };
                    let result = data.and_then(|d| {
                        let info = decode::probe(&d).map_err(|e| e.to_string())?;
                        let pcm = decode::decode_info(&d, &info).map_err(|e| e.to_string())?;
                        if pcm.samples.is_empty() {
                            return Err("decoded to nothing".to_string());
                        }
                        (also.lock().unwrap())(f, &d, &info);
                        Ok((info, pcm))
                    });
                    let mut t = tally.lock().unwrap();
                    match result {
                        Ok((info, pcm)) => {
                            *t.kinds.entry((f.place.clone(), info.container, info.codec, pcm.rate, pcm.channels)).or_default() += 1;
                            t.seconds += pcm.frames() as f64 / pcm.rate as f64;
                            if pcm.bad_frames > 0 {
                                t.bad_frames.push(format!("{}/{}: {} bad MP3 frames", f.place, f.name, pcm.bad_frames));
                            }
                            if info.stated_data_len.is_some() {
                                t.short.push(format!("{}/{}", f.place, f.name));
                            }
                        }
                        Err(e) => t.failures.push(format!("{}/{}: {e}", f.place, f.name)),
                    }
                }
            });
        }
    });
    tally.into_inner().unwrap()
}

fn report(game: &str, found: usize, t: &Tally) {
    println!("{game}: {found} sound resources, {} decoded, {} failures, {:.1} hours of sound", found - t.failures.len(), t.failures.len(), t.seconds / 3600.0);
    for ((place, container, codec, rate, channels), n) in &t.kinds {
        println!("  {n:6}  {place:14} {:44} {codec:?} {rate} Hz {channels} ch", container.describe());
    }
    for f in t.failures.iter().take(20) {
        println!("  FAILED {f}");
    }
    println!("  {} files with skipped MP3 frames", t.bad_frames.len());
    for f in t.bad_frames.iter().take(10) {
        println!("    {f}");
    }
    println!("  {} WAVE files whose data chunk states more than the file holds{}", t.short.len(), t.short.first().map(|f| format!(" (e.g. {f})")).unwrap_or_default());
}

#[test]
fn every_kotor2_sound_decodes() {
    let Some(root) = install("TSL_GAME_DIR", STEAM_TSL) else {
        eprintln!("no KOTOR II install: skipped");
        return;
    };
    let (found, archives) = collect(&root, &["StreamMusic", "StreamSounds", "StreamVoice"]);
    let t = check(&found, &archives, |_, _, _| {});
    report("KOTOR II", found.len(), &t);
    assert!(found.len() > 20_000, "the install's sound folders weren't found ({})", found.len());
    assert!(t.failures.is_empty(), "{} sounds failed to decode", t.failures.len());
}

/// KOTOR I (TSL_K1_DIR or Steam's) has 8-bit and IMA ADPCM sounds KOTOR II doesn't; its IMA
/// ADPCM decoded with symphonia's nibble expansion (ImaExpansion::Multiply) must equal
/// symphonia's decoding sample for sample, which checks the block layout; decode itself uses
/// the IMA reference's expansion (decode.rs, Ima::nibble), and the largest difference between
/// the two is reported.
#[test]
fn every_kotor1_sound_decodes() {
    let Some(root) = install("TSL_K1_DIR", STEAM_K1) else {
        eprintln!("no KOTOR I install: skipped");
        return;
    };
    let compared = AtomicUsize::new(0);
    let max_diff = AtomicUsize::new(0);
    let (found, archives) = collect(&root, &["streammusic", "streamsounds", "streamwaves"]);
    let mismatches = Mutex::new(Vec::new());
    let t = check(&found, &archives, |f, d, info| {
        if info.codec == Codec::ImaAdpcm {
            let ours = decode::decode_info(d, info).unwrap();
            let format = info.format.as_ref().unwrap();
            let multiply = decode::ima_adpcm(&d[info.data.clone()], format, decode::ImaExpansion::Multiply).unwrap();
            let riff = &d[info.riff_at.unwrap()..];
            match reference(riff) {
                Some(theirs) if theirs == multiply.samples => {
                    let worst = theirs.iter().zip(&ours.samples).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0);
                    compared.fetch_add(1, Ordering::Relaxed);
                    max_diff.fetch_max(worst as usize, Ordering::Relaxed);
                }
                Some(theirs) => mismatches.lock().unwrap().push(format!("{}: {} samples, symphonia {}", f.name, ours.samples.len(), theirs.len())),
                None => mismatches.lock().unwrap().push(format!("{}: symphonia couldn't decode it", f.name)),
            }
        }
    });
    report("KOTOR I", found.len(), &t);
    let mismatches = mismatches.into_inner().unwrap();
    println!(
        "  IMA ADPCM: {} files identical to symphonia's with its nibble expansion (the IMA reference's differs by up to {}), {} not",
        compared.load(Ordering::Relaxed),
        max_diff.load(Ordering::Relaxed),
        mismatches.len()
    );
    for m in mismatches.iter().take(10) {
        println!("    {m}");
    }
    assert!(t.failures.is_empty(), "{} sounds failed to decode", t.failures.len());
    assert!(mismatches.is_empty());
}

/// symphonia's WAV reader and ADPCM decoder over a RIFF file.
fn reference(riff: &[u8]) -> Option<Vec<i16>> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(riff.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("wav");
    let probed = symphonia::default::get_probe().format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
    let mut format = probed.format;
    let params = format.default_track()?.codec_params.clone();
    let mut decoder = symphonia::default::get_codecs().make(&params, &Default::default()).ok()?;
    let mut out = Vec::new();
    while let Ok(packet) = format.next_packet() {
        let decoded = decoder.decode(&packet).ok()?;
        let mut b = SampleBuffer::<i16>::new(decoded.capacity() as u64, *decoded.spec());
        b.copy_interleaved_ref(decoded);
        out.extend_from_slice(b.samples());
    }
    Some(out)
}
