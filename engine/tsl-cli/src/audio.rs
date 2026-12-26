//! `tsl audio`: what a sound file is and how it decodes.

use std::path::{Path, PathBuf};

use tsl_audio::decode::{self, Pcm};
use tsl_audio::files::{self, SoundFiles, Stream};
use tsl_resman::{Kind, ResMan};

pub const USAGE: &str = "\
usage: redemption-cli audio info FILE|NAME         what the sound is: where the game finds it, its wrapper
                                                   and codec, the length the game computes, and decoded
       redemption-cli audio decode FILE|NAME OUT   decode it to a 16-bit PCM WAVE file (to listen to)
       redemption-cli audio area MODULE SECONDS OUT [--at X,Y,Z] [--night]
                                                   the area's sound as tsl-audio plays it (music, ambience,
                                                   sound objects) for SECONDS, heard at the entry point (or
                                                   X,Y,Z) facing its way, mixed into a stereo WAVE file; prints
                                                   what started when and the levels second by second

NAME is looked up where the game looks: override/ and the BIFs (a sample, type WAV), then
StreamSounds, StreamMusic and StreamVoice (MP3, then WAV).";

/// A sound found somewhere: where, and its bytes.
struct Found {
    place: String,
    data: Vec<u8>,
}

fn resman(game: &Path) -> Result<ResMan, Box<dyn std::error::Error>> {
    let mut r = ResMan::new(game);
    r.add("HD0:CHITIN", Kind::KeyFile, 0)?;
    r.add("OVERRIDE:", Kind::Directory, 0)?;
    Ok(r)
}

/// Every place the game would find NAME (or the file itself).
fn find(game: &Path, target: &str) -> Result<Vec<Found>, Box<dyn std::error::Error>> {
    let path = Path::new(target);
    if path.is_file() {
        return Ok(vec![Found { place: path.display().to_string(), data: std::fs::read(path)? }]);
    }
    let name = target.rsplit_once('.').filter(|(_, e)| ["wav", "mp3"].iter().any(|x| e.eq_ignore_ascii_case(x))).map_or(target, |(n, _)| n);
    let mut out = Vec::new();
    if let Some(data) = files::sample(&resman(game)?, name) {
        out.push(Found { place: "a sample (override/ or the BIFs, type WAV)".into(), data });
    }
    let mut streams = SoundFiles::new(game);
    let mut add = |p: Option<PathBuf>, what: &str| -> std::io::Result<()> {
        if let Some(p) = p {
            out.push(Found { place: format!("{what}: {}", p.display()), data: std::fs::read(&p)? });
        }
        Ok(())
    };
    add(streams.stream_path(Stream::Sounds, name, files::WAV), "a sound stream")?;
    for restype in [files::MP3, files::WAV] {
        add(streams.stream_path(Stream::Music, name, restype), "a music stream")?;
        add(streams.stream_path(Stream::Voice, name, restype), "a voice stream")?;
    }
    if out.is_empty() {
        return Err(format!("{name}: not in override/, the BIFs, StreamSounds, StreamMusic or StreamVoice").into());
    }
    Ok(out)
}

fn peak_dbfs(pcm: &Pcm) -> f64 {
    let peak = pcm.samples.iter().map(|s| (*s as i32).unsigned_abs()).max().unwrap_or(0);
    if peak == 0 { f64::NEG_INFINITY } else { 20.0 * (peak as f64 / 32768.0).log10() }
}

pub fn run(game: &Path, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("info") => {
            for f in find(game, arg(1).ok_or(USAGE)?)? {
                println!("{} ({} bytes)", f.place, f.data.len());
                let info = match decode::probe(&f.data) {
                    Ok(i) => i,
                    Err(e) => {
                        println!("  not a sound: {e}");
                        continue;
                    }
                };
                println!("  {}: {:?}, {} bytes from {:#x}", info.container.describe(), info.codec, info.data.len(), info.data.start);
                if let Some(fmt) = &info.format {
                    println!(
                        "  WAVE header: format {:#x}, {} ch, {} Hz, {} bits, block {}{}",
                        fmt.tag,
                        fmt.channels,
                        fmt.rate,
                        fmt.bits,
                        fmt.block_align,
                        info.stated_data_len.map(|n| format!(", data chunk states {n} bytes")).unwrap_or_default()
                    );
                }
                if let Some(ms) = info.game_length_ms() {
                    println!("  length as a sample (CExoSoundSourceInternal::Play): {ms} ms");
                }
                match decode::decode_info(&f.data, &info) {
                    Ok(pcm) => println!(
                        "  decoded: {} Hz, {} ch, {} frames, {:.3} s, peak {:.1} dBFS{}",
                        pcm.rate,
                        pcm.channels,
                        pcm.frames(),
                        if pcm.rate > 0 { pcm.frames() as f64 / pcm.rate as f64 } else { 0.0 },
                        peak_dbfs(&pcm),
                        if pcm.bad_frames > 0 { format!(", {} MP3 frames skipped", pcm.bad_frames) } else { String::new() }
                    ),
                    Err(e) => println!("  decoding failed: {e}"),
                }
            }
            Ok(())
        }
        Some("decode") => {
            let (target, out) = (arg(1).ok_or(USAGE)?, arg(2).ok_or(USAGE)?);
            let f = find(game, target)?.into_iter().next().ok_or("not found")?;
            let pcm = decode::decode(&f.data)?;
            std::fs::write(out, wave(&pcm))?;
            let secs = if pcm.rate > 0 { pcm.frames() as f64 / pcm.rate as f64 } else { 0.0 };
            println!("wrote {out} from {} ({} Hz, {} ch, {:.3} s)", f.place, pcm.rate, pcm.channels, secs);
            Ok(())
        }
        Some("area") => area(game, &args[1..]),
        _ => Err(USAGE.into()),
    }
}

/// A backend that notes what starts when (for `tsl audio area`).
struct Logged {
    inner: tsl_audio::mixer::MixerBackend,
    clock: std::rc::Rc<std::cell::Cell<u32>>,
    log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl tsl_audio::system::Backend for Logged {
    fn sample(&mut self, name: &str) -> Option<tsl_audio::system::Clip> {
        self.inner.sample(name)
    }
    fn stream(&mut self, folder: Stream, name: &str, restype: tsl_formats::ResType) -> Option<tsl_audio::system::Clip> {
        self.inner.stream(folder, name, restype)
    }
    fn start(&mut self, clip: &tsl_audio::system::Clip, start: tsl_audio::system::VoiceStart) -> tsl_audio::system::VoiceId {
        self.log.borrow_mut().push(format!(
            "{:8.3}s  {:20} {} Hz{} at {:.2}/{:.2}",
            self.clock.get() as f64 / 1000.0,
            clip.name,
            start.rate,
            if start.looping { ", looping" } else { "" },
            start.gains.0,
            start.gains.1
        ));
        self.inner.start(clip, start)
    }
    fn update(&mut self, voice: tsl_audio::system::VoiceId, gains: (f32, f32), rate: u32) {
        self.inner.update(voice, gains, rate)
    }
    fn stop(&mut self, voice: tsl_audio::system::VoiceId) {
        self.inner.stop(voice)
    }
    fn finished(&self, voice: tsl_audio::system::VoiceId, now_ms: u32) -> bool {
        self.inner.finished(voice, now_ms)
    }
    fn pause(&mut self, voice: tsl_audio::system::VoiceId) -> u32 {
        self.inner.pause(voice)
    }
    fn resume(&mut self, voice: tsl_audio::system::VoiceId, position: u32) {
        self.inner.resume(voice, position)
    }
    fn obstruction(&mut self, voice: tsl_audio::system::VoiceId, amount: f32) {
        self.inner.obstruction(voice, amount)
    }
    fn position(&self, voice: tsl_audio::system::VoiceId, now_ms: u32) -> Option<u32> {
        self.inner.position(voice, now_ms)
    }
    fn set_looping(&mut self, voice: tsl_audio::system::VoiceId, looping: bool) {
        self.inner.set_looping(voice, looping)
    }
}

fn area(game: &Path, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::{Arc, Mutex};
    use tsl_audio::area::{AreaData, AreaSound};
    use tsl_audio::levels::{Listener, PriorityGroups, Sliders};
    use tsl_audio::mixer::{Mixer, MixerBackend};
    use tsl_audio::system::SoundSystem;
    let (module, seconds, out) = match args {
        [m, s, o, ..] => (m.to_ascii_lowercase(), s.parse::<f64>()?, o.clone()),
        _ => return Err(USAGE.into()),
    };
    let mut at: Option<[f32; 3]> = None;
    let mut night = false;
    let mut rest = args[3..].iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--at" => {
                let v: Vec<f32> = rest.next().ok_or("--at needs X,Y,Z")?.split(',').map(|n| n.trim().parse()).collect::<Result<_, _>>()?;
                let [x, y, z] = v[..] else { return Err("--at needs X,Y,Z".into()) };
                at = Some([x, y, z]);
            }
            "--night" => night = true,
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    let started = std::time::Instant::now();
    let resman = files::module_resman(game, &module)?;
    let ifo = resman.read("module", tsl_formats::ResType::from_extension("ifo").unwrap())?.ok_or("no module.ifo")?;
    let ifo = tsl_formats::gff::Gff::parse(&ifo)?;
    let float = |l: &str| match ifo.root.get(l) {
        Some(tsl_formats::gff::Value::Float(f)) => *f,
        _ => 0.0,
    };
    let area_name = match ifo.root.get("Mod_Entry_Area") {
        Some(tsl_formats::gff::Value::ResRef(r)) => r.as_str().to_ascii_lowercase(),
        _ => module.clone(),
    };
    let entry = [float("Mod_Entry_X"), float("Mod_Entry_Y"), float("Mod_Entry_Z") + 1.8];
    let facing = [float("Mod_Entry_Dir_X"), float("Mod_Entry_Dir_Y"), 0.0];
    let listener = Listener { position: at.unwrap_or(entry), forward: if facing == [0.0; 3] { [0.0, 1.0, 0.0] } else { facing }, up: [0.0, 0.0, 1.0] };
    let mut data = AreaData::load(&resman, &area_name, None);
    if night {
        data.time.phase = 2;
    }
    let table = |name: &str| resman.read(name, tsl_formats::ResType::from_extension("2da").unwrap()).ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok());
    let groups = table("prioritygroups").map(|t| PriorityGroups::from_2da(&t)).unwrap_or_default();
    let sliders = std::fs::read_to_string(game.join("swkotor2.ini")).map(|t| Sliders::from_ini(&t)).unwrap_or_default();
    let rate = 44100u32;
    let mixer = Arc::new(Mutex::new(Mixer::new(rate)));
    let clock = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let resman2 = files::module_resman(game, &module)?;
    let backend = Logged { inner: MixerBackend::new(mixer.clone(), resman2, SoundFiles::new(game)), clock: clock.clone(), log: log.clone() };
    let mut sys = SoundSystem::new(Box::new(backend), groups, sliders);
    let mut area = AreaSound::start(&mut sys, &data);
    let load_ms = started.elapsed().as_millis();
    // 60 frames a second; the mixer fills each frame's samples.
    let frame_ms = 1000.0 / 60.0;
    let total = (seconds * rate as f64) as usize;
    let mut pcm: Vec<f32> = Vec::with_capacity(total * 2);
    let mut frame = 0u32;
    while pcm.len() / 2 < total {
        let now = (frame as f64 * frame_ms) as u32;
        clock.set(now);
        area.frame(&mut sys, now, listener, None);
        let next = (((frame + 1) as f64 * frame_ms / 1000.0) * rate as f64) as usize;
        let n = next.min(total) - pcm.len() / 2;
        let mut buf = vec![0.0f32; n * 2];
        mixer.lock().unwrap().mix(&mut buf);
        pcm.extend_from_slice(&buf);
        frame += 1;
    }
    println!(
        "{module} ({area_name}): {} sound objects, music {:?}, ambience {:?}, listener at {:.2},{:.2},{:.2}, time {:?}; loaded in {load_ms} ms",
        area.objects.len(),
        area.ambient.day_music.resource,
        area.ambient.day_ambience,
        listener.position[0],
        listener.position[1],
        listener.position[2],
        data.time
    );
    for line in log.borrow().iter().take(60) {
        println!("  {line}");
    }
    if log.borrow().len() > 60 {
        println!("  ... {} starts in all", log.borrow().len());
    }
    for (second, chunk) in pcm.chunks(rate as usize * 2).enumerate() {
        let peak = chunk.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len().max(1) as f32).sqrt();
        let db = |v: f32| if v > 0.0 { 20.0 * v.log10() } else { f32::NEG_INFINITY };
        println!("  second {second:3}: peak {:6.1} dBFS, rms {:6.1} dBFS", db(peak), db(rms));
    }
    let samples: Vec<i16> = pcm.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    std::fs::write(&out, wave(&Pcm { rate, channels: 2, samples, bad_frames: 0 }))?;
    println!("wrote {out}");
    Ok(())
}

/// A 16-bit PCM WAVE file.
pub(crate) fn wave(pcm: &Pcm) -> Vec<u8> {
    let max_samples = (u32::MAX as usize - 36) / 2;
    let samples = &pcm.samples[..pcm.samples.len().min(max_samples)];
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend(b"RIFF");
    out.extend((36u32 + data_len).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(pcm.channels.to_le_bytes());
    out.extend(pcm.rate.to_le_bytes());
    out.extend((pcm.rate.saturating_mul(pcm.channels as u32).saturating_mul(2)).to_le_bytes());
    out.extend((pcm.channels.saturating_mul(2)).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data_len.to_le_bytes());
    for s in samples {
        out.extend(s.to_le_bytes());
    }
    out
}
