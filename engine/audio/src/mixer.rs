//! The mixer: voices of decoded sound resampled to the output rate, at the gains the sound
//! engine sets, summed into stereo. It stands where Miles' digital driver does; the audio
//! thread (output.rs) pulls from it. `MixerBackend` is the `Backend` that loads sounds the way
//! the game finds them and plays them here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tsl_formats::ResType;
use tsl_resman::ResMan;

use crate::decode::{self, Container, Pcm};
use crate::files::{self, MP3, SoundFiles, Stream, WAV};
use crate::system::{Backend, Clip, VoiceId, VoiceStart};

struct Voice {
    id: VoiceId,
    pcm: Arc<Pcm>,
    /// Frames into the sound.
    pos: f64,
    /// Source frames per output frame.
    step: f64,
    looping: bool,
    gains: (f32, f32),
    target: (f32, f32),
    done: bool,
    /// Sound fed while it plays (`start_stream`): `pcm` is empty and this is the source.
    feed: Option<Feed>,
    /// Held where it is (a paused stream or sample): silent, not advancing, never done.
    paused: bool,
    /// The obstruction (0..1, AIL_set_sample_obstruction) and the filter's last output per
    /// channel.
    obstruction: f32,
    filtered: (f32, f32),
}

/// A streamed voice's samples: interleaved, from source frame `base` on (what has been played
/// is dropped), until `ended`.
struct Feed {
    channels: usize,
    samples: Vec<i16>,
    base: u64,
    ended: bool,
}

/// Stereo, f32, at `rate`.
pub struct Mixer {
    pub rate: u32,
    voices: Vec<Voice>,
    next: VoiceId,
    /// Master gain (1 = as the game's levels say).
    pub master: f32,
}

impl Mixer {
    pub fn new(rate: u32) -> Mixer {
        Mixer { rate, voices: Vec::new(), next: 1, master: 1.0 }
    }

    pub fn start(&mut self, pcm: Arc<Pcm>, rate: u32, looping: bool, gains: (f32, f32)) -> VoiceId {
        let id = self.next;
        self.next += 1;
        let step = rate.max(1) as f64 / self.rate.max(1) as f64;
        self.voices.push(Voice { id, pcm, pos: 0.0, step, looping, gains, target: gains, done: false, feed: None, paused: false, obstruction: 0.0, filtered: (0.0, 0.0) });
        id
    }

    /// A voice for sound that arrives while it plays (a movie's audio decoded as the movie
    /// runs): silent until `feed` gives it samples, waiting when it has played them all, done
    /// after `end_stream` once they are played.
    pub fn start_stream(&mut self, rate: u32, channels: u16, gains: (f32, f32)) -> VoiceId {
        let id = self.next;
        self.next += 1;
        let step = rate.max(1) as f64 / self.rate.max(1) as f64;
        let pcm = Arc::new(Pcm { rate, channels, samples: Vec::new(), bad_frames: 0 });
        let feed = Feed { channels: channels.max(1) as usize, samples: Vec::new(), base: 0, ended: false };
        self.voices.push(Voice { id, pcm, pos: 0.0, step, looping: false, gains, target: gains, done: false, feed: Some(feed), paused: false, obstruction: 0.0, filtered: (0.0, 0.0) });
        id
    }

    /// Appends interleaved samples to a streamed voice.
    pub fn feed(&mut self, id: VoiceId, samples: &[i16]) {
        if let Some(f) = self.voices.iter_mut().find(|v| v.id == id).and_then(|v| v.feed.as_mut()) {
            f.samples.extend_from_slice(samples);
        }
    }

    /// No more samples are coming to a streamed voice.
    pub fn end_stream(&mut self, id: VoiceId) {
        if let Some(f) = self.voices.iter_mut().find(|v| v.id == id).and_then(|v| v.feed.as_mut()) {
            f.ended = true;
        }
    }

    /// How far a voice has played, in frames of its source (a stalled stream stands still).
    pub fn position(&self, id: VoiceId) -> Option<f64> {
        self.voices.iter().find(|v| v.id == id).map(|v| v.pos)
    }

    /// Source frames a streamed voice holds ahead of its play position.
    pub fn buffered(&self, id: VoiceId) -> Option<f64> {
        let v = self.voices.iter().find(|v| v.id == id)?;
        let f = v.feed.as_ref()?;
        Some((f.base + (f.samples.len() / f.channels) as u64) as f64 - v.pos)
    }

    pub fn update(&mut self, id: VoiceId, gains: (f32, f32), rate: u32) {
        let out = self.rate.max(1) as f64;
        if let Some(v) = self.voices.iter_mut().find(|v| v.id == id) {
            v.target = gains;
            if rate != 0 {
                v.step = rate as f64 / out;
            }
        }
    }

    pub fn stop(&mut self, id: VoiceId) {
        self.voices.retain(|v| v.id != id);
    }

    /// The voice holds where it is; its position in ms of its source.
    pub fn pause(&mut self, id: VoiceId) -> u32 {
        let Some(v) = self.voices.iter_mut().find(|v| v.id == id) else { return 0 };
        v.paused = true;
        (v.pos * 1000.0 / v.pcm.rate.max(1) as f64) as u32
    }

    /// The voice goes on from `position_ms` (an ended one plays again from there).
    pub fn resume(&mut self, id: VoiceId, position_ms: u32) {
        if let Some(v) = self.voices.iter_mut().find(|v| v.id == id) {
            v.paused = false;
            if v.feed.is_none() {
                v.pos = position_ms as f64 * v.pcm.rate.max(1) as f64 / 1000.0;
                v.done = false;
            }
        }
    }

    /// A voice loops from now on, or plays to the end of its sound (Miles' loop count set on a
    /// sounding voice).
    pub fn set_looping(&mut self, id: VoiceId, looping: bool) {
        if let Some(v) = self.voices.iter_mut().find(|v| v.id == id) {
            v.looping = looping;
        }
    }

    /// How far a voice has played, in ms of its source (None when it isn't there).
    pub fn position_ms(&self, id: VoiceId) -> Option<u32> {
        self.voices.iter().find(|v| v.id == id).map(|v| (v.pos * 1000.0 / v.pcm.rate.max(1) as f64) as u32)
    }

    /// Miles' obstruction, approximated as a one-pole low-pass that
    /// closes with the amount: 0 leaves the sound as it is.
    pub fn obstruct(&mut self, id: VoiceId, amount: f32) {
        if let Some(v) = self.voices.iter_mut().find(|v| v.id == id) {
            v.obstruction = amount.clamp(0.0, 1.0);
        }
    }

    /// Whether the voice has ended (or was never started); a paused one hasn't.
    pub fn finished(&self, id: VoiceId) -> bool {
        !self.voices.iter().any(|v| v.id == id && (!v.done || v.paused))
    }

    /// Every voice stops (an area left).
    pub fn clear(&mut self) {
        self.voices.clear();
    }

    /// Stops every voice except `keep` (used when entering a loading screen so continuous area music
    /// keeps playing while 3D sound objects, voices, and ambience clear).
    pub fn retain_voice(&mut self, keep: Option<VoiceId>) {
        match keep {
            Some(id) => self.voices.retain(|v| v.id == id),
            None => self.voices.clear(),
        }
    }

    pub fn voices(&self) -> usize {
        self.voices.len()
    }

    /// A streamed voice: as a plain one, but the source is what has been fed. It waits (and
    /// the frames it would have played stay silent) while the next source frame hasn't come.
    fn mix_stream(v: &mut Voice, out: &mut [f32], frames: usize, master: f32) {
        let Some(feed) = v.feed.as_mut() else { return };
        let ch = feed.channels;
        let (g0, g1) = v.gains;
        let (t0, t1) = v.target;
        let d0 = (t0 - g0) / frames as f32;
        let d1 = (t1 - g1) / frames as f32;
        for f in 0..frames {
            let total = feed.base + (feed.samples.len() / ch) as u64;
            let i = v.pos as u64;
            // Interpolation reads frame i + 1: it has to be there, unless nothing more comes.
            if i + 1 >= total {
                if feed.ended && i >= total {
                    v.done = true;
                    break;
                }
                if !feed.ended {
                    break;
                }
            }
            let frac = (v.pos - i as f64) as f32;
            let at = |frame: u64, c: usize| -> f32 {
                let frame = frame.min(total.saturating_sub(1));
                feed.samples.get((frame - feed.base) as usize * ch + c.min(ch - 1)).map_or(0.0, |&s| s as f32 / 32768.0)
            };
            let (l, r) = if ch == 1 {
                let s = at(i, 0) + (at(i + 1, 0) - at(i, 0)) * frac;
                (s, s)
            } else {
                (at(i, 0) + (at(i + 1, 0) - at(i, 0)) * frac, at(i, 1) + (at(i + 1, 1) - at(i, 1)) * frac)
            };
            let gl = g0 + d0 * f as f32;
            let gr = g1 + d1 * f as f32;
            out[f * 2] += l * gl * master;
            out[f * 2 + 1] += r * gr * master;
            v.pos += v.step;
        }
        v.gains = v.target;
        // What has been played is dropped, a little behind the position.
        let keep_from = (v.pos as u64).saturating_sub(2);
        if keep_from > feed.base + 16384 {
            let drop_frames = (keep_from - feed.base) as usize;
            feed.samples.drain(..drop_frames * ch);
            feed.base += drop_frames as u64;
        }
    }

    /// Adds every voice into `out` (interleaved stereo frames), the gains moving to their
    /// targets across the buffer.
    pub fn mix(&mut self, out: &mut [f32]) {
        out.iter_mut().for_each(|s| *s = 0.0);
        let frames = out.len() / 2;
        if frames == 0 {
            return;
        }
        let master = self.master;
        for v in self.voices.iter_mut().filter(|v| !v.done && !v.paused) {
            if v.feed.is_some() {
                Mixer::mix_stream(v, out, frames, master);
                continue;
            }
            let pcm = &v.pcm;
            let ch = pcm.channels.max(1) as usize;
            let total = pcm.samples.len() / ch;
            if total == 0 {
                v.done = true;
                continue;
            }
            let (g0, g1) = v.gains;
            let (t0, t1) = v.target;
            let d0 = (t0 - g0) / frames as f32;
            let d1 = (t1 - g1) / frames as f32;
            for f in 0..frames {
                if v.pos >= total as f64 {
                    if v.looping {
                        v.pos %= total as f64;
                    } else {
                        v.done = true;
                        break;
                    }
                }
                let i = v.pos as usize;
                let frac = (v.pos - i as f64) as f32;
                let j = if i + 1 < total { i + 1 } else if v.looping { 0 } else { i };
                let at = |frame: usize, c: usize| pcm.samples[frame * ch + c.min(ch - 1)] as f32 / 32768.0;
                let (mut l, mut r) = if ch == 1 {
                    let s = at(i, 0) + (at(j, 0) - at(i, 0)) * frac;
                    (s, s)
                } else {
                    (at(i, 0) + (at(j, 0) - at(i, 0)) * frac, at(i, 1) + (at(j, 1) - at(i, 1)) * frac)
                };
                if v.obstruction > 0.0 {
                    let k = 1.0 - 0.9 * v.obstruction;
                    l = v.filtered.0 + k * (l - v.filtered.0);
                    r = v.filtered.1 + k * (r - v.filtered.1);
                    v.filtered = (l, r);
                }
                let gl = g0 + d0 * f as f32;
                let gr = g1 + d1 * f as f32;
                out[f * 2] += l * gl * master;
                out[f * 2 + 1] += r * gr * master;
                v.pos += v.step;
            }
            v.gains = v.target;
        }
        // Ended voices stay listed (done) until the sound engine stops them.
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

/// How a stream is opened:
/// MP3 (type 8) is name.wav when that is a WAVE header with MP3 data after it (RIFF size + 8
/// short of the file), else name.mp3; WAV (type 4) is name.wav read from byte 470, which only
/// the StreamSounds files (the MPEG prefix in front) are made for.
pub fn open_stream(files: &mut SoundFiles, folder: Stream, name: &str, restype: ResType) -> Option<(PathBuf, Pcm)> {
    if restype == MP3 {
        if let Some(path) = files.stream_path(folder, name, WAV) {
            let data = std::fs::read(&path).ok()?;
            if data.starts_with(b"RIFF")
                && let Some(len_bytes) = data.get(4..8)
            {
                let size = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
                if let Some(offset) = size.checked_add(8)
                    && offset < data.len()
                {
                    return decode::mp3(&data[offset..]).ok().map(|p| (path, p));
                }
            }
        }
        let path = files.stream_path(folder, name, MP3)?;
        let data = std::fs::read(&path).ok()?;
        return decode::mp3(&data).ok().map(|p| (path, p));
    }
    let path = files.stream_path(folder, name, WAV)?;
    let data = std::fs::read(&path).ok()?;
    if let Some(tail) = data.get(decode::PREFIX_LEN..)
        && let Ok(info) = decode::probe(tail)
        && info.container == Container::Wave
        && let Ok(p) = decode::decode_info(tail, &info)
    {
        return Some((path, p));
    }
    let info = decode::probe(&data).ok().filter(|i| i.container == Container::Wave)?;
    decode::decode_info(&data, &info).ok().map(|p| (path, p))
}

/// The `Backend` over a shared mixer: samples through the resource manager, streams from the
/// install's folders, each decoded once.
pub struct MixerBackend {
    pub mixer: Arc<Mutex<Mixer>>,
    pub resman: ResMan,
    pub files: SoundFiles,
    samples: HashMap<String, Option<Clip>>,
    streams: HashMap<(Stream, String, u16), Option<Clip>>,
    /// Names asked for and not found or not decodable, for --info.
    pub missing: Vec<String>,
}

impl MixerBackend {
    pub fn new(mixer: Arc<Mutex<Mixer>>, resman: ResMan, files: SoundFiles) -> MixerBackend {
        MixerBackend { mixer, resman, files, samples: HashMap::new(), streams: HashMap::new(), missing: Vec::new() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Backend for MixerBackend {
    fn sample(&mut self, name: &str) -> Option<Clip> {
        let key = name.to_ascii_lowercase();
        if let Some(c) = self.samples.get(&key) {
            return c.clone();
        }
        let clip = files::sample(&self.resman, &key).and_then(|data| {
            let info = decode::probe(&data).ok()?;
            let pcm = decode::decode_info(&data, &info).ok()?;
            Some(Clip { name: key.clone(), rate: pcm.rate, channels: pcm.channels, length_ms: info.game_length_ms().unwrap_or(pcm.duration_ms()), pcm: Some(Arc::new(pcm)) })
        });
        if clip.is_none() {
            self.missing.push(format!("{key}.wav (sample)"));
        }
        self.samples.insert(key, clip.clone());
        clip
    }

    fn stream(&mut self, folder: Stream, name: &str, restype: ResType) -> Option<Clip> {
        let key = (folder, name.to_ascii_lowercase(), restype.0);
        if let Some(c) = self.streams.get(&key) {
            return c.clone();
        }
        let clip = if let Some(rest) = name.strip_prefix("jsf:") {
            let (scx_name, fallback) = match rest.split_once('|') {
                Some((s, fb)) => (s.trim(), fb.trim()),
                None => (rest.trim(), ""),
            };
            if let Some(pcm) = crate::jsf_stream::load_scx_pcm(scx_name) {
                Some(Clip {
                    name: key.1.clone(),
                    rate: pcm.rate,
                    channels: pcm.channels,
                    length_ms: pcm.duration_ms().max(1),
                    pcm: Some(Arc::new(pcm)),
                })
            } else if !fallback.is_empty() {
                open_stream(&mut self.files, folder, fallback, restype).map(|(_, pcm)| Clip {
                    name: fallback.to_ascii_lowercase(),
                    rate: pcm.rate,
                    channels: pcm.channels,
                    length_ms: pcm.duration_ms().max(1),
                    pcm: Some(Arc::new(pcm)),
                })
            } else {
                None
            }
        } else {
            open_stream(&mut self.files, folder, name, restype)
                .map(|(_, pcm)| Clip { name: key.1.clone(), rate: pcm.rate, channels: pcm.channels, length_ms: pcm.duration_ms().max(1), pcm: Some(Arc::new(pcm)) })
        };
        if clip.is_none() && !name.is_empty() {
            self.missing.push(format!("{}/{}.{} (stream)", folder.folder(), key.1, restype.extension().unwrap_or("?")));
        }
        self.streams.insert(key, clip.clone());
        clip
    }

    fn start(&mut self, clip: &Clip, start: VoiceStart) -> VoiceId {
        let Some(pcm) = clip.pcm.clone() else { return 0 };
        self.lock().start(pcm, start.rate, start.looping, start.gains)
    }

    fn update(&mut self, voice: VoiceId, gains: (f32, f32), rate: u32) {
        self.lock().update(voice, gains, rate);
    }

    fn stop(&mut self, voice: VoiceId) {
        self.lock().stop(voice);
    }

    fn finished(&self, voice: VoiceId, _now_ms: u32) -> bool {
        self.lock().finished(voice)
    }

    fn pause(&mut self, voice: VoiceId) -> u32 {
        self.lock().pause(voice)
    }

    fn resume(&mut self, voice: VoiceId, position: u32) {
        self.lock().resume(voice, position);
    }

    fn obstruction(&mut self, voice: VoiceId, amount: f32) {
        self.lock().obstruct(voice, amount);
    }

    fn position(&self, voice: VoiceId, _now_ms: u32) -> Option<u32> {
        self.lock().position_ms(voice)
    }

    fn set_looping(&mut self, voice: VoiceId, looping: bool) {
        self.lock().set_looping(voice, looping);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_resampled_and_panned() {
        let mut m = Mixer::new(44100);
        let pcm = Arc::new(Pcm { rate: 22050, channels: 1, samples: vec![16384; 100], bad_frames: 0 });
        let id = m.start(pcm, 22050, false, (1.0, 0.5));
        let mut out = vec![0.0; 2 * 150];
        m.mix(&mut out);
        assert_eq!((out[0], out[1]), (0.5, 0.25));
        // 100 frames at half the output rate last 200 output frames.
        assert!(!m.finished(id));
        m.mix(&mut out);
        assert!(m.finished(id));
        m.stop(id);
        assert_eq!(m.voices(), 0);
    }

    #[test]
    fn a_streamed_voice_waits_for_its_samples_and_reports_its_position() {
        let mut m = Mixer::new(100);
        let id = m.start_stream(100, 1, (1.0, 1.0));
        let mut out = vec![0.0; 2 * 10];
        // Nothing fed: silence, and the position stands still.
        m.mix(&mut out);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(m.position(id), Some(0.0));
        // Six frames: five can play (the sixth is the interpolation's next).
        m.feed(id, &[3277, 6554, 9830, 13107, 16384, 19661]);
        m.mix(&mut out);
        assert_eq!(m.position(id), Some(5.0));
        assert!((out[0] - 0.1).abs() < 1e-4 && (out[8] - 0.5).abs() < 1e-4);
        assert!(out[10..].iter().all(|&s| s == 0.0));
        assert!(!m.finished(id));
        // More arrives and the end is said: it plays out and is done.
        m.feed(id, &[0, 0]);
        m.end_stream(id);
        m.mix(&mut out);
        assert!(m.finished(id));
    }

    #[test]
    fn loops_wrap() {
        let mut m = Mixer::new(100);
        let pcm = Arc::new(Pcm { rate: 100, channels: 2, samples: vec![1000, -1000, 2000, -2000], bad_frames: 0 });
        let id = m.start(pcm, 100, true, (1.0, 1.0));
        let mut out = vec![0.0; 2 * 5];
        m.mix(&mut out);
        assert!(!m.finished(id));
        assert_eq!(out[4], 1000.0 / 32768.0);
    }

    #[test]
    fn retain_voice_keeps_continuous_music_while_clearing_other_voices() {
        let mut m = Mixer::new(1000);
        let pcm = Arc::new(Pcm { rate: 1000, channels: 1, samples: vec![16384; 5000], bad_frames: 0 });
        let music = m.start(pcm.clone(), 1000, true, (0.8, 0.8));
        let sfx = m.start(pcm, 1000, false, (1.0, 1.0));
        let mut out = vec![0.0; 2 * 500];
        m.mix(&mut out);
        assert_eq!(m.position_ms(music), Some(500));
        m.retain_voice(Some(music));
        assert_eq!(m.voices(), 1);
        assert!(!m.finished(music));
        assert!(m.finished(sfx));
        assert_eq!(m.position_ms(music), Some(500));
        m.retain_voice(None);
        assert_eq!(m.voices(), 0);
    }

    #[test]
    fn open_stream_survives_short_riff_file() {
        let tmp = std::env::temp_dir().join(format!("pr_short_riff_{}", std::process::id()));
        let dir = tmp.join("StreamMusic");
        std::fs::create_dir_all(&dir).unwrap();
        // 5-byte file starting with "RIFF" used to panic slicing data[4..8].
        std::fs::write(dir.join("trunc.wav"), b"RIFF!").unwrap();
        let mut files = SoundFiles::new(&tmp);
        assert!(open_stream(&mut files, Stream::Music, "trunc", MP3).is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
