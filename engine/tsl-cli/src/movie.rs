//! `tsl movie`: the install's.bik movies through tsl-movies.

use std::path::{Path, PathBuf};
use std::time::Instant;

use tsl_audio::decode::Pcm;
use tsl_movies::{Movie, audio};

pub const USAGE: &str = "\
usage: redemption-cli movie list         every movie in the install: size, frames, rate, audio
       redemption-cli movie info NAME|FILE [--decode]
                                         the header, frame index, and audio tracks; with
                                         --decode every frame and audio track decoded
       redemption-cli movie frames NAME|FILE OUTDIR [FIRST[-LAST]] [--every N]
                                         frames as PNG (OUTDIR/NAME-NNNNN.png;
                                         default: the first frame; `all` for every frame)
       redemption-cli movie audio NAME|FILE OUT.wav
                                         the first audio track as a 16-bit WAVE file

NAME is looked up in the install's Movies folder.";

fn movie_path(game: &Path, name: &str) -> Result<PathBuf, String> {
    tsl_movies::find(game, name).ok_or_else(|| format!("{name}: no such movie in {}", game.join("Movies").display()))
}

pub fn run(game: &Path, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("list") => list(game),
        Some("info") => info(&movie_path(game, arg(1).ok_or(USAGE)?)?, args.iter().any(|a| a == "--decode")),
        Some("frames") => frames(&movie_path(game, arg(1).ok_or(USAGE)?)?, Path::new(arg(2).ok_or(USAGE)?), &args[3..]),
        Some("audio") => audio_out(&movie_path(game, arg(1).ok_or(USAGE)?)?, Path::new(arg(2).ok_or(USAGE)?)),
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn list(game: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let paths = tsl_movies::list(game);
    let mut total = 0.0;
    for p in &paths {
        let data = std::fs::read(p)?;
        let name = p.file_stem().unwrap_or_default().to_string_lossy();
        match tsl_movies::Header::parse(&data) {
            Ok(h) => {
                total += h.duration();
                let audio: Vec<String> = h.audio.iter().map(|t| format!("{} Hz {}{}", t.sample_rate, if t.channels() == 2 { "stereo" } else { "mono" }, if t.dct() { " DCT" } else { " RDFT" })).collect();
                println!(
                    "{name:<14} {:>10} bytes  BIK{}  {:>4}x{:<4} {:>6} frames at {:>6.3} fps  {:>7.1} s  {}",
                    data.len(),
                    h.revision as char,
                    h.width,
                    h.height,
                    h.frames,
                    h.fps(),
                    h.duration(),
                    if audio.is_empty() { "no audio".to_string() } else { audio.join(", ") }
                );
            }
            Err(e) => println!("{name:<14} {e}"),
        }
    }
    println!("{} movies, {:.1} minutes", paths.len(), total / 60.0);
    Ok(())
}

fn info(path: &Path, decode: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut m = Movie::open(path)?;
    let h = m.header.clone();
    println!("{}", path.display());
    println!("  Bink 1 revision '{}', {} bytes", h.revision as char, h.file_size);
    println!("  video: {}x{}, {} frames at {}/{} = {:.3} fps, {:.2} s; flags {:#010x}{}{}", h.width, h.height, h.frames, h.fps_num, h.fps_den, h.fps(), h.duration(), h.video_flags, if h.has_alpha() { " (alpha)" } else { "" }, if h.gray() { " (grey)" } else { "" });
    let keys = h.index.iter().filter(|e| e.keyframe).count();
    let largest = h.index.iter().map(|e| e.size).max().unwrap_or(0);
    println!("  frame index: {keys} key frames, largest packet {largest} bytes (header says {})", h.largest_frame);
    for (i, t) in h.audio.iter().enumerate() {
        println!("  audio track {i} (id {}): {} Hz, {} channel(s), flags {:#06x} ({}{}), largest decoded packet {} bytes", t.id, t.sample_rate, t.channels(), t.flags, if t.dct() { "DCT" } else { "RDFT" }, if t.flags & tsl_movies::container::AUDIO_16BITS != 0 { ", 16-bit" } else { "" }, t.max_decoded);
    }
    if !decode {
        return Ok(());
    }
    let start = Instant::now();
    let mut failed = 0;
    loop {
        match m.next_frame() {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                failed += 1;
                if failed <= 5 {
                    println!("  frame {}: {e}", m.position() - 1);
                }
            }
        }
    }
    let took = start.elapsed().as_secs_f64();
    let s = m.video.stats;
    let names = ["skip", "16x16", "motion", "run", "residue", "intra", "fill", "inter", "pattern", "raw"];
    let total: u64 = s.blocks.iter().sum();
    println!("  decoded {} frames in {took:.2} s ({:.0} fps): {} errors, {} short", s.frames, s.frames as f64 / took.max(1e-9), s.errors, s.short);
    let shares: Vec<String> = names.iter().zip(s.blocks).map(|(n, c)| format!("{n} {:.1}%", 100.0 * c as f64 / total.max(1) as f64)).collect();
    println!("  blocks: {}", shares.join(", "));
    if !h.audio.is_empty() {
        let start = Instant::now();
        let (samples, dec) = m.decode_audio(0)?;
        let took = start.elapsed().as_secs_f64();
        let a = dec.stats;
        let secs = samples.len() as f64 / dec.channels as f64 / dec.sample_rate as f64;
        println!("  audio: {:.2} s in {took:.2} s: {} packets, {} blocks, {} errors, {} bytes decoded ({} reported)", secs, a.packets, a.blocks, a.errors, a.decoded_bytes, a.reported_bytes);
    }
    Ok(())
}

/// FIRST[-LAST] or `all` (default the first frame).
fn frame_range(args: &[String], frames: usize) -> Result<(usize, usize, usize), String> {
    let mut range = (0, 0);
    let mut every = 1;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--every" => every = it.next().ok_or("--every needs N")?.parse().map_err(|e| format!("--every: {e}"))?,
            "all" => range = (0, frames.saturating_sub(1)),
            r => {
                let (a, b) = r.split_once('-').unwrap_or((r, r));
                range = (a.parse().map_err(|e| format!("{r}: {e}"))?, b.parse().map_err(|e| format!("{r}: {e}"))?);
            }
        }
    }
    if range.0 > range.1 || range.1 >= frames {
        return Err(format!("frames {}-{} out of 0-{}", range.0, range.1, frames.saturating_sub(1)));
    }
    Ok((range.0, range.1, every.max(1)))
}

fn frames(path: &Path, out: &Path, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut m = Movie::open(path)?;
    let (first, last, every) = frame_range(args, m.header.frames as usize)?;
    std::fs::create_dir_all(out)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let (w, h) = (m.header.width, m.header.height);
    let mut rgba = Vec::new();
    let mut written = 0;
    for i in 0..=last {
        match m.next_frame() {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => eprintln!("frame {i}: {e}"),
        }
        if i < first || (i - first) % every != 0 {
            continue;
        }
        m.rgba(&mut rgba);
        let file = out.join(format!("{name}-{i:05}.png"));
        write_png(&file, w, h, &rgba)?;
        written += 1;
    }
    println!("wrote {written} frame(s) of {}x{} to {}", w, h, out.display());
    Ok(())
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

fn audio_out(path: &Path, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let m = Movie::open(path)?;
    if m.header.audio.is_empty() {
        return Err(format!("{}: no audio track", path.display()).into());
    }
    let (samples, dec) = m.decode_audio(0)?;
    let pcm = Pcm { rate: dec.sample_rate, channels: dec.channels as u16, samples: audio::to_i16(&samples), bad_frames: 0 };
    std::fs::write(out, crate::audio::wave(&pcm))?;
    let secs = if pcm.rate > 0 { pcm.frames() as f64 / pcm.rate as f64 } else { 0.0 };
    println!("wrote {} ({secs:.2} s, {} Hz, {} channels; {} packet errors)", out.display(), pcm.rate, pcm.channels, dec.stats.errors);
    Ok(())
}
