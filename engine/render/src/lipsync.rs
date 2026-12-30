//! Lip sync for a line's voice-over:
//! 1. Authored `.lip` ("LIP V1.0") from `lips/<module>_loc.mod`, `lips/localization.mod`,
//!    `override/`, or mounted `pack/override/` overlays.
//! 2. Universal real-time acoustic formant lip-sync fallback: whenever a voiced line has NO `.lip`
//!    file (e.g. ALL retail `StreamVoice/avo/` alien speech such as Quarren, Twi'lek, Duros,
//!    Sullustan, Bith, Rodian, Trandoshan, Gran, AND any newly added custom voice-actor `.wav`
//!    lacking a pre-baked `.lip`), decodes the audio waveform and synthesizes a smooth 26 Hz
//!    `LIP V1.0` viseme curve so every speaking character moves their mouth/jaw/tentacles in
//!    tight sync with the spoken syllables!

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tsl_audio::decode::Pcm;
use tsl_audio::files::SoundFiles;
use tsl_formats::ResType;
use tsl_formats::lip::{Curve, Key, Lip};
use tsl_resman::{Kind, ResMan};

/// The lip files (and automatic acoustic lip-sync synthesizer) of a module.
pub struct Lips {
    game: PathBuf,
    resman: ResMan,
    cache: RefCell<HashMap<String, Option<Lip>>>,
    sound_files: RefCell<SoundFiles>,
}

fn find_child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)).then(|| e.path()))
}

impl Lips {
    pub fn new(game: &Path, module: &str) -> Lips {
        let mut resman = ResMan::new(game);
        let lips = find_child_ci(game, "lips");
        // ResMan::add prepends each source, so register global `localization` first and
        // module-specific `{module}_loc` second so `{module}_loc` takes higher priority.
        for name in ["localization".to_string(), format!("{module}_loc")] {
            let mod_file = format!("{name}.mod");
            if lips.as_ref().and_then(|d| find_child_ci(d, &mod_file)).is_some_and(|p| p.is_file()) {
                let _ = resman.add(&format!("LIPS:{name}"), Kind::Encapsulated, 2);
            }
        }
        let _ = resman.add("OVERRIDE:", Kind::Directory, 0);
        let _ = tsl_resman::add_overlay_overrides(&mut resman);
        Lips {
            game: game.to_path_buf(),
            resman,
            cache: RefCell::new(HashMap::new()),
            sound_files: RefCell::new(SoundFiles::new(game)),
        }
    }

    /// Loads an authored `.lip` file if present, otherwise synthesizes an acoustic formant `Lip`
    /// directly from the voice-over audio (`StreamVoice/avo/*`, `StreamVoice/*`, or `override/*`).
    pub fn load(&self, resref: &str) -> Option<Lip> {
        if resref.is_empty() {
            return None;
        }
        let key = resref.to_ascii_lowercase();
        if let Some(hit) = self.cache.borrow().get(&key) {
            return hit.clone();
        }
        // 1. Project Redemption custom Malachor drop-in `.lip` file takes top priority when present.
        if let Some(path) = tsl_render::resources::find_malachor_voice_lip(resref)
            && let Ok(bytes) = std::fs::read(&path)
            && let Ok(lip) = Lip::parse(&bytes)
            && lip.curve(0.0).is_some()
        {
            self.cache.borrow_mut().insert(key, Some(lip.clone()));
            return Some(lip);
        }
        // 2. Authored studio/packed `.lip` file takes priority next.
        if let Some(lip_type) = ResType::from_extension("lip")
            && let Ok(Some(data)) = self.resman.read(resref, lip_type)
            && let Ok(lip) = Lip::parse(&data)
            && lip.curve(0.0).is_some()
        {
            self.cache.borrow_mut().insert(key, Some(lip.clone()));
            return Some(lip);
        }
        // 2. Universal acoustic lip-sync fallback for all alienese (`avo_*`) and custom voices.
        let synth = self.synthesize_from_voice(resref);
        self.cache.borrow_mut().insert(key, synth.clone());
        synth
    }

    fn synthesize_from_voice(&self, resref: &str) -> Option<Lip> {
        if let Some(wav_path) = tsl_render::resources::find_malachor_voice_wav(resref)
            && let Ok(bytes) = std::fs::read(&wav_path)
            && let Ok(pcm) = tsl_audio::decode::decode(&bytes)
            && let Some(lip) = synthesize_lip_from_pcm(&pcm)
        {
            return Some(lip);
        }
        if let Some((_, _, pcm)) = tsl_audio::voice::open(&mut self.sound_files.borrow_mut(), resref)
            && let Some(lip) = synthesize_lip_from_pcm(&pcm)
        {
            return Some(lip);
        }
        // Secondary fallback: plain PCM WAV / MP3 sitting directly in override/ or a mounted overlay.
        for ext in ["wav", "mp3"] {
            if let Some(res_type) = ResType::from_extension(ext)
                && let Ok(Some(bytes)) = self.resman.read(resref, res_type)
                && let Ok(pcm) = tsl_audio::decode::decode(&bytes)
            {
                return synthesize_lip_from_pcm(&pcm);
            }
        }
        let _ = &self.game;
        None
    }

    /// The curve LipSync would hand the head, with the ini's Lip Delay.
    pub fn curve(&self, resref: &str, delay: f32) -> Option<Curve> {
        self.load(resref)?.curve(delay)
    }
}

/// Generates a KOTOR II `LIP V1.0` viseme sequence directly from decoded speech PCM samples.
///
/// Uses 38 ms (~26 Hz) overlapping frames with clip-normalized RMS loudness, zero-crossing rate
/// (sibilants/fricatives vs. voiced vowels), and 1-pole ~700 Hz low-pass energy ratio (rounded
/// back vowels `oh`/`ooh` vs. wide `ah` vs. bright front `ee`/`eh`) plus onset plosives (`mpb`).
pub fn synthesize_lip_from_pcm(pcm: &Pcm) -> Option<Lip> {
    let ch = pcm.channels.max(1) as usize;
    let rate = pcm.rate.max(1) as f32;
    let total_frames = pcm.samples.len() / ch;
    if total_frames < 16 {
        return None;
    }
    let length = total_frames as f32 / rate;
    if length < 0.04 {
        return None;
    }

    // Mix down to mono f32 in [-1.0, 1.0].
    let mut mono = Vec::with_capacity(total_frames);
    let inv_scale = 1.0 / (32768.0 * ch as f32);
    for frame in pcm.samples.chunks_exact(ch) {
        let sum: f32 = frame.iter().map(|&s| s as f32).sum();
        mono.push(sum * inv_scale);
    }

    // 1-pole low-pass filter (~700 Hz cutoff) to separate low vowel formants from high consonants.
    let rc = 1.0 / (2.0 * std::f32::consts::PI * 700.0);
    let dt = 1.0 / rate;
    let alpha = dt / (rc + dt);
    let mut lp_mono = Vec::with_capacity(total_frames);
    let mut lp_state = 0.0f32;
    for &x in &mono {
        lp_state += alpha * (x - lp_state);
        lp_mono.push(lp_state);
    }

    let hop = ((rate * 0.038).round() as usize).max(16);
    let win = ((rate * 0.056).round() as usize).max(hop);

    // First pass: extract per-frame (time, rms, zcr, low_ratio) and peak RMS.
    let mut frames_feat: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut peak_rms = 1e-5f32;
    let mut start = 0usize;
    while start < total_frames {
        let end = (start + win).min(total_frames);
        let n = (end - start).max(1) as f32;
        let mut e_total = 0.0f32;
        let mut e_low = 0.0f32;
        let mut zc = 0u32;
        let mut prev = mono[start];
        for i in start..end {
            let x = mono[i];
            let xl = lp_mono[i];
            e_total += x * x;
            e_low += xl * xl;
            if (x >= 0.0) != (prev >= 0.0) {
                zc += 1;
            }
            prev = x;
        }
        let rms = (e_total / n).sqrt();
        if rms > peak_rms {
            peak_rms = rms;
        }
        let zcr = zc as f32 / n;
        let low_ratio = (e_low / (e_total + 1e-9)).clamp(0.0, 1.0);
        let t = (start as f32 / rate).min(length);
        frames_feat.push((t, rms, zcr, low_ratio));
        start += hop;
    }

    // Second pass: map acoustic features into KOTOR II's 16 mouth viseme shapes (0..=15).
    // Shape reference: 0=neutral, 1=ee, 2=eh, 3=ah, 4=oh, 5=ooh, 7=s, 8=fv, 11=mpb, 12=td, 13=sh, 14=l.
    let mut keys: Vec<Key> = Vec::with_capacity(frames_feat.len() + 2);
    keys.push(Key { time: 0.0, shape: 0 });
    let mut prev_silent = true;
    let mut prev_shape = 0u8;

    for (idx, &(t, rms, zcr, low_ratio)) in frames_feat.iter().enumerate() {
        let norm_rms = (rms / peak_rms).clamp(0.0, 1.0);
        let shape: u8 = if norm_rms < 0.09 {
            0 // Closed / neutral during breaths & pauses
        } else if prev_silent && norm_rms >= 0.14 {
            11 // Bilabial onset (`mpb`)
        } else if zcr > 0.24 {
            if norm_rms > 0.34 { 13 } else { 7 } // `sh` / `s` sibilant
        } else if zcr > 0.165 {
            if low_ratio > 0.45 { 12 } else { 8 } // `td` / `fv` consonant
        } else if norm_rms > 0.56 {
            if low_ratio > 0.62 { 4 } else { 3 } // Loud `oh` / wide `ah`
        } else if norm_rms > 0.28 {
            if low_ratio > 0.66 {
                5 // Rounded `ooh`
            } else if low_ratio > 0.42 {
                2 // Mid open `eh`
            } else {
                1 // Bright `ee`
            }
        } else if low_ratio > 0.55 {
            14 // Soft resonant `l`
        } else {
            2 // Soft `eh`
        };

        prev_silent = shape == 0;
        // Skip t==0 (already pushed neutral start) and near-end frame (we push exact closing key).
        if t > 0.005 && t < length - 0.015 && (shape != prev_shape || (idx % 3 == 0 && shape != 0)) {
            keys.push(Key { time: t, shape });
            prev_shape = shape;
        }
    }

    keys.push(Key { time: length, shape: 0 });
    Some(Lip { length, keys })
}

/// What the terminal says of a voice-over's lip file.
pub fn lip_summary(game: &Path, module: &str, resref: &str) -> String {
    match Lips::new(game, module).load(resref) {
        Some(l) => format!("; lip: {} keys over {:.2} s", l.keys.len(), l.length),
        None => "; no lip file".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acoustic_lip_sync_synthesizes_dynamic_visemes_for_speech_and_alien_vo() {
        // Synthetic 1.2s speech-like waveform: silence -> loud vowel -> high-freq sibilant -> silence.
        let rate = 24_000u32;
        let total = (rate as f32 * 1.2) as usize;
        let mut samples = Vec::with_capacity(total);
        for i in 0..total {
            let t = i as f32 / rate as f32;
            let v = if t < 0.15 || t > 1.05 {
                0.0
            } else if t < 0.55 {
                // Low-frequency vowel (~260 Hz)
                0.75 * (2.0 * std::f32::consts::PI * 260.0 * t).sin()
            } else if t < 0.78 {
                // High-frequency fricative/sibilant (~4.2 kHz)
                0.38 * (2.0 * std::f32::consts::PI * 4200.0 * t).sin()
            } else {
                // Mid vowel (~950 Hz)
                0.55 * (2.0 * std::f32::consts::PI * 950.0 * t).sin()
            };
            samples.push((v * 30_000.0) as i16);
        }
        let pcm = Pcm { rate, channels: 1, samples, bad_frames: 0 };
        let lip = synthesize_lip_from_pcm(&pcm).expect("synthesized lip");
        let curve = lip.curve(0.0).expect("valid Lip::curve");
        assert!(curve.times.len() >= 6, "expected multiple viseme keys, got {}", curve.times.len());
        let unique_shapes: std::collections::HashSet<u8> = lip.keys.iter().map(|k| k.shape).collect();
        assert!(unique_shapes.len() >= 3, "expected varied mouth shapes, got {unique_shapes:?}");

        // Live retail KOTOR II alien VO check: Quarren, Twi'lek seductive, Duros, Sullustan!
        if let Some(game) = tsl_render::discover_install() {
            let lips = Lips::new(&game, "211tel");
            for vo in ["avo_quarangs1", "avo_twilfsedum1", "avo_durogrets1", "avo_sullgrets1", "avo_bithgrets1"] {
                let curve = lips.curve(vo, 0.0).unwrap_or_else(|| panic!("expected acoustic lip curve for {vo}"));
                assert!(curve.times.len() >= 5, "{vo} should have >= 5 viseme keyframes");
                assert!(curve.length > 0.2, "{vo} length={}", curve.length);
            }
        }
    }

    /// Regression test: `{module}_loc.mod` must take precedence over global `localization.mod`
    /// (ResMan::add prepends sources, so `localization` must be registered first).
    #[test]
    fn module_loc_takes_precedence_over_localization() {
        let dir = std::env::temp_dir().join(format!("redemption_lips_prec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lips_dir = dir.join("lips");
        std::fs::create_dir_all(&lips_dir).unwrap();
        let make_lip = |len_s: f32| -> Vec<u8> {
            let mut b = b"LIP V1.0".to_vec();
            b.extend_from_slice(&len_s.to_le_bytes());
            b.extend_from_slice(&2u32.to_le_bytes());
            b.extend_from_slice(&0.0f32.to_le_bytes());
            b.push(0);
            b.extend_from_slice(&len_s.to_le_bytes());
            b.push(3);
            b
        };
        let write_mod = |path: &Path, lip_bytes: &[u8]| {
            // Minimal valid ERF/MOD V1.0 with 1 LIP entry ("testline", ResType 3004).
            let mut out = Vec::new();
            out.extend_from_slice(b"MOD V1.0");
            out.extend_from_slice(&0u32.to_le_bytes()); // lang count
            out.extend_from_slice(&0u32.to_le_bytes()); // loc string size
            out.extend_from_slice(&1u32.to_le_bytes()); // entry count
            out.extend_from_slice(&160u32.to_le_bytes()); // off_loc
            out.extend_from_slice(&160u32.to_le_bytes()); // off_keys
            out.extend_from_slice(&184u32.to_le_bytes()); // off_res
            out.extend_from_slice(&0u32.to_le_bytes()); // build year
            out.extend_from_slice(&0u32.to_le_bytes()); // build day
            out.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // desc strref
            out.resize(160, 0);
            let mut key = [0u8; 24];
            key[..8].copy_from_slice(b"testline");
            key[16..20].copy_from_slice(&0u32.to_le_bytes());
            key[20..22].copy_from_slice(&3004u16.to_le_bytes());
            out.extend_from_slice(&key);
            out.extend_from_slice(&192u32.to_le_bytes()); // offset
            out.extend_from_slice(&(lip_bytes.len() as u32).to_le_bytes()); // size
            out.extend_from_slice(lip_bytes);
            std::fs::write(path, out).unwrap();
        };
        write_mod(&lips_dir.join("localization.mod"), &make_lip(1.0));
        write_mod(&lips_dir.join("101per_loc.mod"), &make_lip(2.5));

        let lips = Lips::new(&dir, "101per");
        let loaded = lips.load("testline").expect("loaded testline.lip");
        assert!((loaded.length - 2.5).abs() < 1e-4, "101per_loc.mod (2.5s) must shadow localization.mod (1.0s), got {}", loaded.length);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
