//! Project Redemption — AI-Voiced HK-47 Space Combat & Pirate Boarding Audio Module (`space_voice.rs`)
//!
//! 100% original, clean-room (`LEGAL.md` / `PR-SCL v1.0`) playback module for AI-synthesized
//! HK-47 assassin-droid voice lines stored under `assets/voices/hk47/` (generated via
//! `tools/voice_factory/generate_hk47_space.py`).
//!
//! Uses `tsl_audio::decode` + `tsl_audio::mixer::Mixer` + `tsl_audio::output::open` with zero
//! extra Cargo dependencies:
//! - Non-blocking playback dispatched to a dedicated lazy audio thread (`hk47-space-voice`).
//! - Decoded PCM clips are cached in memory after first play.
//! - Anti-spam global & per-cue cooldowns + priority tiers prevent overlapping combat chatter
//!   while letting Ace kills, Carrier Ring stunts, and Boarding beats cut in immediately.
//! - Round-robin variation cycles across multi-line cues and synchronizes `subtitle_for(cue)`.
//! - Graceful silent no-op when `TSL_AUDIO_NULL=1`, in headless environments without an audio
//!   device, or during `cargo test`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tsl_audio::decode::Pcm;
use tsl_audio::mixer::Mixer;
use tsl_audio::system::VoiceId;

/// Every HK-47 space-combat and pirate-freighter-boarding voice cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hk47Cue {
    TurretOnline,
    TargetLocked,
    FighterKill,
    AceKill,
    ClusterSalvo,
    ThreadTheNeedle,
    IncomingMissile,
    BoardingBreach,
    BoardingCaptainMock,
    ForceSightCrimson,
    BoardingSlaughter,
    BoardingMercy,
}

/// Complete list of all `Hk47Cue` variants in canonical order.
pub const ALL_CUES: [Hk47Cue; 12] = [
    Hk47Cue::TurretOnline,
    Hk47Cue::TargetLocked,
    Hk47Cue::FighterKill,
    Hk47Cue::AceKill,
    Hk47Cue::ClusterSalvo,
    Hk47Cue::ThreadTheNeedle,
    Hk47Cue::IncomingMissile,
    Hk47Cue::BoardingBreach,
    Hk47Cue::BoardingCaptainMock,
    Hk47Cue::ForceSightCrimson,
    Hk47Cue::BoardingSlaughter,
    Hk47Cue::BoardingMercy,
];

#[derive(Clone, Copy, Debug)]
struct Hk47Line {
    resref: &'static str,
    subtitle: &'static str,
}

impl Hk47Cue {
    const fn index(self) -> usize {
        match self {
            Self::TurretOnline => 0,
            Self::TargetLocked => 1,
            Self::FighterKill => 2,
            Self::AceKill => 3,
            Self::ClusterSalvo => 4,
            Self::ThreadTheNeedle => 5,
            Self::IncomingMissile => 6,
            Self::BoardingBreach => 7,
            Self::BoardingCaptainMock => 8,
            Self::ForceSightCrimson => 9,
            Self::BoardingSlaughter => 10,
            Self::BoardingMercy => 11,
        }
    }

    const fn lines(self) -> &'static [Hk47Line] {
        match self {
            Self::TurretOnline => &[
                Hk47Line {
                    resref: "hk47_turret_01",
                    subtitle: "Statement: Ventral turret online, Master. I do so look forward to perforating organic pilots in vacuum.",
                },
                Hk47Line {
                    resref: "hk47_turret_02",
                    subtitle: "Observation: Both turrets are finally operational. The odds of fiery meatbag disassembly have improved dramatically.",
                },
            ],
            Self::TargetLocked => &[
                Hk47Line {
                    resref: "hk47_lock_01",
                    subtitle: "Statement: Hostile starfighter locked. Calculating the most insulting trajectory for their hull breach.",
                },
                Hk47Line {
                    resref: "hk47_lock_02",
                    subtitle: "Query: Shall I vaporize their engines first, Master, or let them panic in zero gravity a moment longer?",
                },
            ],
            Self::FighterKill => &[
                Hk47Line {
                    resref: "hk47_kill_01",
                    subtitle: "Exclamation: Direct hit! Another fragile meatbag converted into decorative orbital debris.",
                },
                Hk47Line {
                    resref: "hk47_kill_02",
                    subtitle: "Mockery: Oh dear, did their deflector shields fail? How terribly inconvenient for their internal organs.",
                },
            ],
            Self::AceKill => &[
                Hk47Line {
                    resref: "hk47_ace_01",
                    subtitle: "Exclamation: Enemy squadron ace eliminated! So much for all that tedious boasting over open channels.",
                },
                Hk47Line {
                    resref: "hk47_ace_02",
                    subtitle: "Mockery: That was their finest pilot? Truly, organic standards of excellence continue to disappoint.",
                },
            ],
            Self::ClusterSalvo => &[
                Hk47Line {
                    resref: "hk47_clust_01",
                    subtitle: "Exclamation: Four-lock cluster salvo away! Nothing says greeting quite like simultaneous warhead detonation.",
                },
                Hk47Line {
                    resref: "hk47_clust_02",
                    subtitle: "Statement: Multi-target warheads away, Master. I do appreciate efficient bulk liquidation.",
                },
            ],
            Self::ThreadTheNeedle => &[
                Hk47Line {
                    resref: "hk47_needle_01",
                    subtitle: "Exclamation: Master, you just flew straight through a warship's superstructure! My gyroscopes are thrilled.",
                },
                Hk47Line {
                    resref: "hk47_needle_02",
                    subtitle: "Observation: Flying through the carrier's hollow ring was statistically suicidal, yet undeniably stylish.",
                },
            ],
            Self::IncomingMissile => &[Hk47Line {
                resref: "hk47_warn_01",
                subtitle: "Observation: Incoming missile lock, Master. Evade promptly, or I shall have to polish my chassis out of a crater.",
            }],
            Self::BoardingBreach => &[Hk47Line {
                resref: "hk47_breach_01",
                subtitle: "Statement: Boarding umbilical sealed and airlock breached. Now begins my favorite part of orbital diplomacy.",
            }],
            Self::BoardingCaptainMock => &[Hk47Line {
                resref: "hk47_capt_01",
                subtitle: "Mockery: Listen to this loud pirate captain bluster. Query: Master, may I ventilate his bridge before he finishes monologuing?",
            }],
            Self::ForceSightCrimson => &[Hk47Line {
                resref: "hk47_sight_01",
                subtitle: "Exclamation: Oh splendid, they are glowing bright crimson! Surely that certifies them for immediate blaster incineration.",
            }],
            Self::BoardingSlaughter => &[Hk47Line {
                resref: "hk47_slay_01",
                subtitle: "Statement: Total pirate liquidation authorized. Setting blaster rifle to maximum enthusiasm, Master.",
            }],
            Self::BoardingMercy => &[Hk47Line {
                resref: "hk47_mercy_01",
                subtitle: "Observation: Sparing the surrendering organics again, Master? How dreadfully civilized. My trigger finger weeps.",
            }],
        }
    }

    /// Minimum interval before the exact same cue can fire again.
    const fn per_cue_cooldown(self) -> Duration {
        match self {
            Self::TurretOnline => Duration::from_millis(8_000),
            Self::TargetLocked => Duration::from_millis(8_500),
            Self::FighterKill => Duration::from_millis(5_500),
            Self::AceKill => Duration::from_millis(2_000),
            Self::ClusterSalvo => Duration::from_millis(4_500),
            Self::ThreadTheNeedle => Duration::from_millis(3_500),
            Self::IncomingMissile => Duration::from_millis(9_000),
            Self::BoardingBreach
            | Self::BoardingCaptainMock
            | Self::ForceSightCrimson
            | Self::BoardingSlaughter
            | Self::BoardingMercy => Duration::from_millis(1_500),
        }
    }

    /// High-priority cues (Ace kills, carrier ring stunts, turret activation, and boarding beats)
    /// bypass the global combat-chatter throttle and replace lower-priority combat barks cleanly.
    const fn high_priority(self) -> bool {
        matches!(
            self,
            Self::TurretOnline
                | Self::AceKill
                | Self::ThreadTheNeedle
                | Self::BoardingBreach
                | Self::BoardingCaptainMock
                | Self::ForceSightCrimson
                | Self::BoardingSlaughter
                | Self::BoardingMercy
        )
    }
}

/// Global gap preventing low-priority combat chatter from stepping on an active HK-47 bark.
const GLOBAL_CHATTER_COOLDOWN: Duration = Duration::from_millis(2_800);

/// Default playback gain (paired with `-17.5 dBFS` mastered clips so HK-47 sits cleanly over SFX).
const HK47_PLAYBACK_GAIN: f32 = 0.88;

/// Returns all Odyssey ResRefs associated with `cue` (1 or 2 round-robin variations).
pub fn cue_resrefs(cue: Hk47Cue) -> Vec<&'static str> {
    cue.lines().iter().map(|l| l.resref).collect()
}

/// Candidate directories where `assets/voices/hk47/` may live across dev, test, and deployed layouts.
fn voice_candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env_dir) = std::env::var("REDEMPTION_HK47_VOICES_DIR")
        && !env_dir.trim().is_empty()
    {
        dirs.push(PathBuf::from(env_dir));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(ed) = exe.parent()
    {
        dirs.push(ed.join("assets").join("voices").join("hk47"));
        if let Some(p1) = ed.parent() {
            dirs.push(p1.join("assets").join("voices").join("hk47"));
            if let Some(p2) = p1.parent() {
                dirs.push(p2.join("assets").join("voices").join("hk47"));
                if let Some(p3) = p2.parent() {
                    dirs.push(p3.join("assets").join("voices").join("hk47"));
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("assets").join("voices").join("hk47"));
        if let Some(p1) = cwd.parent() {
            dirs.push(p1.join("assets").join("voices").join("hk47"));
            if let Some(p2) = p1.parent() {
                dirs.push(p2.join("assets").join("voices").join("hk47"));
            }
        }
    }
    for overlay in tsl_resman::overlays() {
        dirs.push(overlay.join("assets").join("voices").join("hk47"));
        dirs.push(overlay.join("voices").join("hk47"));
    }
    if let Some(repo_root) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
    {
        dirs.push(repo_root.join("assets").join("voices").join("hk47"));
    }
    dirs
}

/// Returns the first existing `assets/voices/hk47` directory found on disk.
pub fn hk47_voice_dir() -> Option<PathBuf> {
    voice_candidate_dirs().into_iter().find(|d| d.is_dir())
}

/// Resolves a voice ResRef (e.g. `"hk47_turret_01"`) to its `.wav` path under `assets/voices/hk47/`.
pub fn resolve_wav_path(resref: &str) -> Option<PathBuf> {
    let filename = format!("{}.wav", resref.trim().to_ascii_lowercase());
    voice_candidate_dirs()
        .into_iter()
        .map(|d| d.join(&filename))
        .find(|p| p.is_file())
}

/// Resolves a voice ResRef to its binary KOTOR II `LIP V1.0` `.lip` path under `assets/voices/hk47/`.
pub fn resolve_lip_path(resref: &str) -> Option<PathBuf> {
    let filename = format!("{}.lip", resref.trim().to_ascii_lowercase());
    voice_candidate_dirs()
        .into_iter()
        .map(|d| d.join(&filename))
        .find(|p| p.is_file())
}

struct CueScheduler {
    last_any_play: Option<Instant>,
    last_cue_play: [Option<Instant>; 12],
    next_variant: [usize; 12],
    last_variant: [usize; 12],
}

impl CueScheduler {
    const fn new() -> Self {
        Self {
            last_any_play: None,
            last_cue_play: [None; 12],
            next_variant: [0; 12],
            last_variant: [0; 12],
        }
    }

    fn select_for_play(&mut self, cue: Hk47Cue, now: Instant) -> Option<Hk47Line> {
        let idx = cue.index();
        if let Some(prev) = self.last_cue_play[idx]
            && now.saturating_duration_since(prev) < cue.per_cue_cooldown()
        {
            return None;
        }
        if !cue.high_priority()
            && let Some(prev_any) = self.last_any_play
            && now.saturating_duration_since(prev_any) < GLOBAL_CHATTER_COOLDOWN
        {
            return None;
        }
        let lines = cue.lines();
        let chosen = self.next_variant[idx] % lines.len();
        self.next_variant[idx] = (chosen + 1) % lines.len();
        self.last_variant[idx] = chosen;
        self.last_cue_play[idx] = Some(now);
        self.last_any_play = Some(now);
        Some(lines[chosen])
    }

    fn current_subtitle(&self, cue: Hk47Cue) -> &'static str {
        let lines = cue.lines();
        let chosen = self.last_variant[cue.index()] % lines.len();
        lines[chosen].subtitle
    }
}

fn scheduler() -> &'static Mutex<CueScheduler> {
    static SCHED: OnceLock<Mutex<CueScheduler>> = OnceLock::new();
    SCHED.get_or_init(|| Mutex::new(CueScheduler::new()))
}

enum AudioCmd {
    Play { path: PathBuf, gain: f32 },
    Stop,
}

fn audio_silenced() -> bool {
    cfg!(test) || std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1")
}

fn audio_channel() -> Option<&'static mpsc::Sender<AudioCmd>> {
    if audio_silenced() {
        return None;
    }
    static TX: OnceLock<Option<mpsc::Sender<AudioCmd>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let spawned = std::thread::Builder::new()
            .name("hk47-space-voice".to_string())
            .spawn(move || voice_worker_loop(rx));
        match spawned {
            Ok(_) => Some(tx),
            Err(_) => None,
        }
    })
    .as_ref()
}

fn voice_worker_loop(rx: mpsc::Receiver<AudioCmd>) {
    let mixer = Arc::new(Mutex::new(Mixer::new(48_000)));
    let _output = match tsl_audio::output::open(mixer.clone()) {
        Ok(out) => out,
        Err(_) => {
            // Headless or audio-device-less host: drain commands silently without panicking.
            while rx.recv().is_ok() {}
            return;
        }
    };
    let mut cache: HashMap<PathBuf, Arc<Pcm>> = HashMap::new();
    let mut active_voice: Option<VoiceId> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Stop => {
                if let Some(vid) = active_voice.take() {
                    mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(vid);
                }
            }
            AudioCmd::Play { path, gain } => {
                let pcm = if let Some(cached) = cache.get(&path) {
                    Some(cached.clone())
                } else {
                    std::fs::read(&path)
                        .ok()
                        .and_then(|bytes| tsl_audio::decode::decode(&bytes).ok())
                        .map(|decoded| {
                            let arc = Arc::new(decoded);
                            cache.insert(path.clone(), arc.clone());
                            arc
                        })
                };
                if let Some(pcm) = pcm {
                    let rate = pcm.rate;
                    let g = gain.clamp(0.0, 1.0);
                    let mut guard = mixer.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(prev) = active_voice.take() {
                        guard.stop(prev);
                    }
                    active_voice = Some(guard.start(pcm, rate, false, (g, g)));
                }
            }
        }
    }
}

/// Triggers non-blocking HK-47 voice playback for `cue` from `assets/voices/hk47/` with anti-spam
/// cooldowns and round-robin line variation. Safe silent no-op when headless or audio is unavailable.
pub fn play_hk47(cue: Hk47Cue) {
    let chosen = {
        let mut sched = scheduler().lock().unwrap_or_else(|e| e.into_inner());
        sched.select_for_play(cue, Instant::now())
    };
    let Some(line) = chosen else {
        return;
    };
    if let Some(tx) = audio_channel()
        && let Some(path) = resolve_wav_path(line.resref)
    {
        let _ = tx.send(AudioCmd::Play {
            path,
            gain: HK47_PLAYBACK_GAIN,
        });
    }
}

/// Stops any currently playing HK-47 voice line immediately (e.g. when exiting space combat or boarding).
pub fn stop_hk47() {
    if let Some(tx) = audio_channel() {
        let _ = tx.send(AudioCmd::Stop);
    }
}

/// Returns the matching HK-47 subtitle text for `cue` (synchronized with the active round-robin
/// variation selected by `play_hk47(cue)`).
pub fn subtitle_for(cue: Hk47Cue) -> &'static str {
    let sched = scheduler().lock().unwrap_or_else(|e| e.into_inner());
    sched.current_subtitle(cue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_audio::decode::{Codec, Container};

    #[test]
    fn every_hk47_cue_resolves_to_valid_wav_and_lip_on_disk() {
        let mut total_clips = 0usize;
        for &cue in &ALL_CUES {
            let resrefs = cue_resrefs(cue);
            assert!(!resrefs.is_empty(), "{cue:?} must have at least one voice clip");
            for resref in resrefs {
                assert!(
                    resref.len() <= 16,
                    "Odyssey ResRef {resref:?} exceeds 16 ASCII characters"
                );
                let wav_path = resolve_wav_path(resref).unwrap_or_else(|| {
                    panic!(
                        "Missing WAV for {cue:?} ({resref}) under assets/voices/hk47/ (searched {:?})",
                        voice_candidate_dirs()
                    )
                });
                let bytes = std::fs::read(&wav_path)
                    .unwrap_or_else(|e| panic!("Failed to read {}: {e}", wav_path.display()));
                assert!(
                    bytes.len() > 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
                    "{} does not have a valid RIFF/WAVE header",
                    wav_path.display()
                );

                let info = tsl_audio::decode::probe(&bytes)
                    .unwrap_or_else(|e| panic!("probe failed for {}: {e}", wav_path.display()));
                assert_eq!(info.container, Container::Wave, "{}", wav_path.display());
                assert_eq!(info.codec, Codec::Pcm, "{}", wav_path.display());

                let pcm = tsl_audio::decode::decode_info(&bytes, &info)
                    .unwrap_or_else(|e| panic!("decode failed for {}: {e}", wav_path.display()));
                assert_eq!(pcm.rate, 48_000, "{} should be 48 kHz", wav_path.display());
                assert_eq!(pcm.channels, 1, "{} should be mono", wav_path.display());
                assert!(
                    pcm.duration_ms() >= 500,
                    "{} has unexpectedly short duration {} ms",
                    wav_path.display(),
                    pcm.duration_ms()
                );
                let mean_sq = pcm
                    .samples
                    .iter()
                    .map(|&s| {
                        let f = s as f64 / 32768.0;
                        f * f
                    })
                    .sum::<f64>()
                    / (pcm.samples.len().max(1) as f64);
                let rms = mean_sq.sqrt();
                assert!(
                    rms > 0.015,
                    "{} appears silent (rms={rms:.5})",
                    wav_path.display()
                );

                let lip_path = resolve_lip_path(resref).unwrap_or_else(|| {
                    panic!("Missing LIP V1.0 file for {cue:?} ({resref})")
                });
                let lip = std::fs::read(&lip_path)
                    .unwrap_or_else(|e| panic!("Failed to read {}: {e}", lip_path.display()));
                assert!(
                    lip.starts_with(b"LIP V1.0") && lip.len() >= 16,
                    "{} is not a valid binary LIP V1.0 file",
                    lip_path.display()
                );
                total_clips += 1;
            }
        }
        assert!(
            (14..=18).contains(&total_clips),
            "Expected 14-18 HK-47 voice clips, found {total_clips}"
        );
    }

    #[test]
    fn every_hk47_cue_has_in_character_subtitle() {
        let prefixes = [
            "Statement:",
            "Query:",
            "Mockery:",
            "Exclamation:",
            "Observation:",
        ];
        for &cue in &ALL_CUES {
            for line in cue.lines() {
                assert!(
                    !line.subtitle.trim().is_empty(),
                    "{cue:?} has empty subtitle"
                );
                assert!(
                    prefixes.iter().any(|p| line.subtitle.starts_with(p)),
                    "{cue:?} subtitle {:?} should start with an HK-47 preamble",
                    line.subtitle
                );
            }
            let sub = subtitle_for(cue);
            assert!(!sub.is_empty());
        }
    }

    #[test]
    fn scheduler_round_robin_and_cooldowns_work() {
        let mut sched = CueScheduler::new();
        let t0 = Instant::now();

        let first = sched
            .select_for_play(Hk47Cue::FighterKill, t0)
            .expect("first kill bark fires");
        assert_eq!(first.resref, "hk47_kill_01");
        assert_eq!(sched.current_subtitle(Hk47Cue::FighterKill), first.subtitle);

        // Immediate repeat blocked by per-cue cooldown
        assert!(
            sched
                .select_for_play(Hk47Cue::FighterKill, t0 + Duration::from_secs(1))
                .is_none()
        );

        // Low-priority bark blocked by global chatter cooldown right after kill
        assert!(
            sched
                .select_for_play(Hk47Cue::TargetLocked, t0 + Duration::from_secs(1))
                .is_none()
        );

        // High-priority AceKill or ThreadTheNeedle cuts through immediately!
        let ace = sched
            .select_for_play(Hk47Cue::AceKill, t0 + Duration::from_secs(1))
            .expect("AceKill bypasses global combat chatter cooldown");
        assert_eq!(ace.resref, "hk47_ace_01");

        // After FighterKill cooldown elapses, round-robin advances to variant 2
        let second = sched
            .select_for_play(Hk47Cue::FighterKill, t0 + Duration::from_secs(10))
            .expect("second kill bark fires after cooldown");
        assert_eq!(second.resref, "hk47_kill_02");
        assert_eq!(sched.current_subtitle(Hk47Cue::FighterKill), second.subtitle);
    }

    #[test]
    fn play_hk47_is_graceful_noop_in_tests() {
        play_hk47(Hk47Cue::TurretOnline);
        stop_hk47();
        assert!(!subtitle_for(Hk47Cue::TurretOnline).is_empty());
    }
}
