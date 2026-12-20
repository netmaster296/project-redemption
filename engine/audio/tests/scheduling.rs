//! The sound objects, music and ambience stepped against a backend that only keeps time
//! checked against what the mapped code does: when each sound starts, in what
//! order, at what rate and volume, and where rand and CExoRandInternal are drawn.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use tsl_audio::ambient::{AmbientSound, AreaProperties, Tables};
use tsl_audio::files::Stream;
use tsl_audio::levels::{self, Listener, PriorityGroup, PriorityGroups, Sliders, group};
use tsl_audio::object::{SoundObject, TimeOfDay};
use tsl_audio::rand::{CrtRand, ExoRand};
use tsl_audio::system::{Backend, Clip, SoundSystem, VoiceId, VoiceStart};
use tsl_formats::ResType;
use tsl_formats::twoda::TwoDA;

#[derive(Clone, Debug, PartialEq)]
struct Start {
    at: u32,
    name: String,
    rate: u32,
    looping: bool,
    gains: (f32, f32),
}

/// Sounds by name: (rate, channels, length ms); streams under "folder/name.ext".
struct Fake {
    clock: Rc<Cell<u32>>,
    clips: HashMap<String, (u32, u16, u32)>,
    voices: HashMap<VoiceId, (u32, u32, bool)>,
    next: VoiceId,
    starts: Rc<RefCell<Vec<Start>>>,
    stops: Rc<RefCell<Vec<(u32, VoiceId)>>>,
}

impl Fake {
    fn clip(&self, key: &str, name: &str) -> Option<Clip> {
        let &(rate, channels, length_ms) = self.clips.get(key)?;
        Some(Clip { name: name.to_string(), rate, channels, length_ms, pcm: None })
    }
}

impl Backend for Fake {
    fn sample(&mut self, name: &str) -> Option<Clip> {
        self.clip(name, name)
    }

    fn stream(&mut self, folder: Stream, name: &str, restype: ResType) -> Option<Clip> {
        self.clip(&format!("{}/{name}.{}", folder.folder(), restype.extension().unwrap()), name)
    }

    fn start(&mut self, clip: &Clip, s: VoiceStart) -> VoiceId {
        let id = self.next;
        self.next += 1;
        let now = self.clock.get();
        // A voice at another rate than its file's lasts proportionally longer or shorter.
        let length = (clip.length_ms as u64 * clip.rate as u64 / s.rate.max(1) as u64) as u32;
        self.voices.insert(id, (now, length, s.looping));
        self.starts.borrow_mut().push(Start { at: now, name: clip.name.clone(), rate: s.rate, looping: s.looping, gains: s.gains });
        id
    }

    fn update(&mut self, _voice: VoiceId, _gains: (f32, f32), _rate: u32) {}

    fn stop(&mut self, voice: VoiceId) {
        if self.voices.remove(&voice).is_some() {
            self.stops.borrow_mut().push((self.clock.get(), voice));
        }
    }

    fn finished(&self, voice: VoiceId, now_ms: u32) -> bool {
        match self.voices.get(&voice) {
            Some(&(start, length, looping)) => !looping && now_ms >= start + length,
            None => true,
        }
    }
}

struct Harness {
    sys: SoundSystem,
    clock: Rc<Cell<u32>>,
    starts: Rc<RefCell<Vec<Start>>>,
    stops: Rc<RefCell<Vec<(u32, VoiceId)>>>,
}

/// prioritygroups.2da's rows the tests use, as the install has them.
fn groups() -> PriorityGroups {
    let mut rows = vec![PriorityGroup::default(); 27];
    let row = |volume, max_playing, interrupt, min, max, variance| PriorityGroup {
        interrupt,
        max_playing,
        priority: 0,
        volume,
        min_distance: min,
        max_distance: max,
        playback_variance: variance,
        fade_time: 0,
    };
    rows[1] = row(64, 1, false, 10.0, 20.0, 0.0);
    rows[2] = row(64, 255, true, 10.0, 30.0, 0.0);
    rows[4] = row(112, 10, true, 10.0, 20.0, 0.0);
    rows[5] = row(120, 10, true, 3.0, 30.0, 0.0);
    rows[19] = row(55, 10, true, 4.0, 10.0, 0.3);
    rows[21] = row(115, 30, false, 10.0, 20.0, 0.0);
    rows[22] = row(105, 20, false, 20.0, 30.0, 0.0);
    rows[23] = row(100, 30, false, 10.0, 30.0, 0.0);
    PriorityGroups { rows }
}

fn harness(clips: &[(&str, u32, u16, u32)]) -> Harness {
    let clock = Rc::new(Cell::new(0));
    let starts = Rc::new(RefCell::new(Vec::new()));
    let stops = Rc::new(RefCell::new(Vec::new()));
    let fake = Fake {
        clock: clock.clone(),
        clips: clips.iter().map(|&(n, r, c, l)| (n.to_string(), (r, c, l))).collect(),
        voices: HashMap::new(),
        next: 1,
        starts: starts.clone(),
        stops: stops.clone(),
    };
    let sys = SoundSystem::new(Box::new(fake), groups(), Sliders::default());
    Harness { sys, clock, starts, stops }
}

fn resref(name: &str) -> [u8; 16] {
    let mut r = [0u8; 16];
    r[..name.len()].copy_from_slice(name.as_bytes());
    r
}

/// A UTS as CSWSSoundObject loads it (tsl-world's defaults), with `names`.
fn uts(names: &[&str]) -> tsl_world::Sound {
    let mut s = tsl_world::Sound::new(tsl_world::ObjectId(7));
    s.positional = 0;
    s.volume = 100;
    s.sounds = names.iter().map(|n| resref(n)).collect();
    s
}

impl Harness {
    fn step(&mut self, objects: &mut [SoundObject], time: TimeOfDay, to: u32, every: u32) {
        let mut t = self.clock.get();
        while t < to {
            t += every;
            self.clock.set(t);
            self.sys.now_ms = t;
            for o in objects.iter_mut() {
                o.update(&mut self.sys, time);
            }
            self.sys.render(t);
        }
    }

    fn starts(&self) -> Vec<(u32, String)> {
        self.starts.borrow().iter().map(|s| (s.at, s.name.clone())).collect()
    }
}

const DAY: TimeOfDay = TimeOfDay { hour: 13, phase: 1 };
const NIGHT: TimeOfDay = TimeOfDay { hour: 1, phase: 2 };

#[test]
fn a_sequential_list_plays_once_with_its_interval() {
    let mut h = harness(&[("a", 22050, 1, 500), ("b", 22050, 1, 500), ("c", 22050, 1, 500)]);
    let mut s = uts(&["a", "b", "c"]);
    s.interval = 1000;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    // The first interval is drawn at load: the first sound waits for it. After each sound,
    // the interval counts from its end (the overshoot isn't carried).
    assert_eq!(o[0].wait_ms, 1000);
    h.step(&mut o, DAY, 8000, 100);
    assert_eq!(h.starts(), [(1000, "a".into()), (2500, "b".into()), (4000, "c".into())]);
    // The end of a list that doesn't continue turns the object off.
    assert!(!o[0].active);
}

#[test]
fn a_random_continuous_list_reshuffles_on_each_wrap() {
    let mut h = harness(&[("a", 22050, 1, 300), ("b", 22050, 1, 300), ("c", 22050, 1, 300), ("d", 22050, 1, 300)]);
    let mut s = uts(&["a", "b", "c", "d"]);
    s.continuous = 1;
    s.random = 1;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    h.step(&mut o, DAY, 2390, 10);
    let names: Vec<String> = h.starts().into_iter().map(|(_, n)| n).collect();
    // The first pass is the GIT's order (GetNextSound starts at 0 without a shuffle). Then
    // ShuffleList takes rand % 4, % 3, % 2, % 1 from the list: the CRT's first draws after
    // srand(1) are 41, 18467, 6334, 26500, so b, then d (of a c d), then a, then c.
    assert_eq!(names, ["a", "b", "c", "d", "b", "d", "a", "c"]);
    // Back to back: no interval.
    let at: Vec<u32> = h.starts().into_iter().map(|(t, _)| t).collect();
    assert_eq!(at[..4], [10, 310, 610, 910]);
}

#[test]
fn volume_and_pitch_variation_draw_rand_in_the_games_order() {
    let mut h = harness(&[("a", 22050, 1, 400), ("b", 22050, 1, 400)]);
    h.sys.rand = CrtRand::seed(12345);
    let mut s = uts(&["a", "b"]);
    s.continuous = 1;
    s.random = 1;
    s.volume_variation = 10;
    s.pitch_variation = 0.2f32.to_bits();
    // A FixedVariance inside 0.5..2 would clear the pitch variance (SetFixedVariance after
    // SetPitchVariance); 0 is refused and keeps it.
    s.fixed_variance = 0.0f32.to_bits();
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    // Three plays: at 10, 410 and 810 (Play reports the file's 400 ms whatever the rate).
    h.step(&mut o, DAY, 1150, 10);
    let starts = h.starts.borrow().clone();
    assert_eq!(starts.len(), 3);
    let mut r = CrtRand::seed(12345);
    let expect = |r: &mut CrtRand, shuffle: usize| {
        for i in 0..shuffle {
            let _ = r.rand() % (shuffle - i) as i32;
        }
        let volume = (100 - 10 + r.rand() % 20).clamp(0, 127) as u8;
        let rate = if r.parity() == 0 { 22050 - r.rand() as u32 % 2205 } else { 22050 + r.rand() as u32 % 4410 };
        (volume, rate)
    };
    for (i, start) in starts.iter().enumerate() {
        // The third play wraps the list: two draws for the shuffle come first.
        let (volume, rate) = expect(&mut r, if i == 2 { 2 } else { 0 });
        assert_eq!(start.rate, rate, "play {i}");
        let level = levels::sample_level(volume, 1.0, 115);
        let v = levels::sample_2d_volume(level, 1.0, 1.0);
        assert_eq!(start.gains, (v, v), "play {i}");
    }
    assert_eq!(h.sys.rand, r, "no other draws");
}

#[test]
fn a_fixed_variance_clears_the_pitch_variance() {
    let mut h = harness(&[("a", 22050, 1, 400)]);
    let mut s = uts(&["a"]);
    s.pitch_variation = 0.5f32.to_bits();
    s.fixed_variance = 1.5f32.to_bits();
    s.interval = 100;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    let before = h.sys.rand;
    h.step(&mut o, DAY, 300, 10);
    assert_eq!(h.starts.borrow()[0].rate, 33075);
    assert_eq!(h.sys.rand, before, "no pitch draws");
}

#[test]
fn the_interval_variation_comes_from_cexorand() {
    let mut h = harness(&[("a", 22050, 1, 500)]);
    h.sys.exo = ExoRand::reseed([0x12345678, 0x9abcdef0, 0x0fedcba9, 0x87654321]);
    let mut s = uts(&["a"]);
    s.continuous = 1;
    s.interval = 2000;
    s.interval_variation = 500;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    let mut exo = ExoRand::reseed([0x12345678, 0x9abcdef0, 0x0fedcba9, 0x87654321]);
    let mut wait = || exo.rand() % 1000 + 1500;
    let (w1, w2, w3) = (wait(), wait(), wait());
    h.step(&mut o, DAY, w1 + w2 + w3 + 1600, 1);
    let at: Vec<u32> = h.starts().into_iter().map(|(t, _)| t).collect();
    assert_eq!(at, [w1, w1 + 500 + w2, w1 + 500 + w2 + 500 + w3]);
}

#[test]
fn times_and_hours_gate_the_sound() {
    let mut h = harness(&[("a", 22050, 1, 100)]);
    let mut s = uts(&["a"]);
    s.continuous = 1;
    s.interval = 50;
    s.times = 1; // day only
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    o[0].update_time_of_day(NIGHT);
    h.step(&mut o, NIGHT, 1000, 10);
    assert!(h.starts().is_empty());
    o[0].update_time_of_day(DAY);
    h.step(&mut o, DAY, 1200, 10);
    assert!(!h.starts().is_empty());

    // Times 0: the Hours bits, checked at every update.
    let mut h = harness(&[("a", 22050, 1, 100)]);
    let mut s = uts(&["a"]);
    s.continuous = 1;
    s.interval = 50;
    s.times = 0;
    s.hours = 1 << 13;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    h.step(&mut o, TimeOfDay { hour: 12, phase: 1 }, 1000, 10);
    assert!(h.starts().is_empty());
    h.step(&mut o, TimeOfDay { hour: 13, phase: 1 }, 1200, 10);
    assert!(!h.starts().is_empty());
}

#[test]
fn a_looping_stream_starts_at_once_and_does_not_come_back_after_the_night() {
    let mut h = harness(&[("StreamSounds/hum.wav", 22050, 1, 5000)]);
    let mut s = uts(&["hum"]);
    s.looping = 1;
    s.continuous = 1;
    s.times = 1;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    assert!(o[0].restart, "AddToArea sets the restart for a looping source");
    h.step(&mut o, DAY, 100, 10);
    let starts = h.starts.borrow().clone();
    assert_eq!((starts.len(), starts[0].at, starts[0].looping), (1, 10, true));
    // Area-wide looping ambience: Looping_AreaWide_Ambients (112), stream volume 100.
    let v = levels::stream_volume(100, 1.0, 112, 1.0);
    assert_eq!(starts[0].gains, (v, v));
    // Night stops it; morning doesn't restart it...
    o[0].update_time_of_day(NIGHT);
    h.step(&mut o, NIGHT, 200, 10);
    assert_eq!(h.stops.borrow().len(), 1);
    o[0].update_time_of_day(DAY);
    h.step(&mut o, DAY, 300, 10);
    assert_eq!(h.starts.borrow().len(), 1);
    // ...but turning it off and on (SoundObjectStop/Play) does.
    o[0].set_active(&h.sys, false);
    o[0].set_active(&h.sys, true);
    h.step(&mut o, DAY, 400, 10);
    assert_eq!(h.starts.borrow().len(), 2);
}

#[test]
fn a_single_continuous_sound_without_interval_loops_its_sample() {
    let mut h = harness(&[("drip", 22050, 1, 700)]);
    let mut s = uts(&["drip"]);
    s.continuous = 1;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    h.step(&mut o, DAY, 5000, 10);
    let starts = h.starts.borrow();
    assert_eq!(starts.len(), 1);
    assert!(starts[0].looping);
}

#[test]
fn an_out_of_range_positional_sound_keeps_its_timing_silently() {
    let mut h = harness(&[("a", 22050, 1, 500)]);
    let mut s = uts(&["a"]);
    s.positional = 1;
    s.continuous = 1;
    s.interval = 1000;
    s.object.set_position([50.0f32, 0.0, 0.0].map(f32::to_bits), false);
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    h.sys.listener = Listener::default();
    h.step(&mut o, DAY, 5000, 100);
    assert!(h.starts().is_empty());
    // Play returned the length all the same: the object is in its third cycle.
    assert!(o[0].remaining_ms + o[0].wait_ms > 0);
    // The listener walks up: the next play is heard (a positional one-shot, Single_Shot_Positional).
    h.sys.listener.position = [45.0, 0.0, 0.0];
    h.step(&mut o, DAY, 7000, 100);
    let starts = h.starts.borrow();
    assert!(!starts.is_empty());
    let level = levels::sample_level(100, 1.0, 105);
    // The UTS's MinDistance 10 and MaxDistance 20 (tsl-world's defaults) replace the group's:
    // at 5 m, inside MinDistance, full volume; to the right (+x, the listener facing +y).
    let v = levels::sample_3d_volume(level, 1.0, 1.0) * levels::miles_3d_gain(5.0, 10.0, 20.0);
    let (pan, _) = levels::stream_pan(&h.sys.listener, [50.0, 0.0, 0.0]);
    assert_eq!(starts[0].gains, levels::pan_gains(v, pan));
}

fn music_tables() -> Tables {
    let music = "2DA V2.0\n\n description resource stinger1 stinger2 stinger3\n0 1 mus_day mus_s1 mus_s2 ****\n1 2 mus_night **** **** ****\n2 3 mus_battle mus_s1 mus_s2 ****\n";
    let ambience = "2DA V2.0\n\n description resource\n0 1 bed_day\n1 2 bed_night\n";
    Tables { music: Some(TwoDA::parse(music.as_bytes()).unwrap().into()), ambience: Some(TwoDA::parse(ambience.as_bytes()).unwrap().into()) }
}

#[test]
fn music_waits_its_delay_battle_music_fades_the_area_music_out() {
    let mut h = harness(&[
        ("StreamMusic/mus_day.mp3", 44100, 2, 3000),
        ("StreamMusic/mus_battle.mp3", 44100, 2, 4000),
        ("StreamMusic/mus_s1.mp3", 44100, 2, 1500),
        ("StreamMusic/mus_s2.mp3", 44100, 2, 1500),
        ("StreamMusic/bed_day.mp3", 22050, 2, 20000),
    ]);
    let props = AreaProperties { music_delay: 2000, music_day: 0, music_night: 1, music_battle: 2, ambient_day: 0, ambient_night: 1, ambient_day_volume: 127, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    let mut t = 0;
    let mut step_to = |h: &mut Harness, a: &mut AmbientSound, to: u32| {
        while t < to {
            t += 10;
            h.clock.set(t);
            h.sys.now_ms = t;
            a.update(&mut h.sys);
            h.sys.render(t);
        }
    };
    // StartSounds plays the day track and the bed at once.
    assert_eq!(h.starts(), [(0, "mus_day".into()), (0, "bed_day".into())]);
    // The track ends at 3000; MusicDelay (2000) later it plays again.
    step_to(&mut h, &mut a, 6000);
    assert_eq!(h.starts()[2], (5000, "mus_day".into()));
    // Battle: the area music fades out over 800 ms, then (10 ms on) the battle track.
    a.play_battle_music(&mut h.sys, true);
    step_to(&mut h, &mut a, 8000);
    let battle = h.starts()[3].clone();
    assert_eq!(battle.1, "mus_battle");
    assert!(battle.0 >= 6800 && battle.0 <= 6830, "{battle:?}");
    // The battle ends: its track fades, a stinger plays over it (rand % 2 picks one), and the
    // area music returns MusicDelay after the fade.
    let pick = CrtRand::default().rand() % 2;
    a.play_battle_music(&mut h.sys, false);
    step_to(&mut h, &mut a, 12000);
    let s = h.starts();
    assert_eq!(s[4], (8000, if pick == 0 { "mus_s1".into() } else { "mus_s2".into() }));
    assert_eq!(s[5].1, "mus_day");
    assert!(s[5].0 >= 8800 + 2000 && s[5].0 <= 8800 + 2040, "{:?}", s[5]);
}

#[test]
fn night_switches_the_tracks_after_a_fade() {
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 60000), ("StreamMusic/mus_night.mp3", 44100, 2, 60000), ("StreamMusic/bed_day.mp3", 22050, 2, 20000), ("StreamMusic/bed_night.mp3", 22050, 2, 20000)]);
    let props = AreaProperties { music_delay: 1000, music_day: 0, music_night: 1, ambient_day: 0, ambient_night: 1, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    a.set_time_of_day(&mut h.sys, NIGHT);
    let mut t = 0;
    while t < 10_000 {
        t += 10;
        h.clock.set(t);
        h.sys.now_ms = t;
        a.update(&mut h.sys);
        h.sys.render(t);
    }
    let s = h.starts();
    // The music fades for 800 ms, waits MusicDelay, then the night track; the bed fades for
    // 6 s and the night bed follows at once.
    assert_eq!(s[2].1, "mus_night");
    assert!(s[2].0 >= 1800 && s[2].0 <= 1840, "{s:?}");
    assert_eq!(s[3].1, "bed_night");
    assert!(s[3].0 >= 6000 && s[3].0 <= 6020, "{s:?}");
}

#[test]
fn a_fade_out_falls_linearly_in_volume_units() {
    let mut h = harness(&[("StreamMusic/m.mp3", 44100, 2, 60000)]);
    let id = h.sys.new_stream();
    h.sys.stream_set_group(id, group::STREAMS_MUSIC);
    h.sys.stream_play(id, Stream::Music, "m", tsl_audio::files::MP3);
    h.sys.stream_fade_out(id, 800);
    h.clock.set(400);
    h.sys.render(400);
    // 127 - trunc(400 / 800 * 127) = 64.
    assert_eq!(h.sys.stream_fading_volume(id), Some(64));
    assert!(h.sys.stream_playing(id));
    h.clock.set(800);
    h.sys.render(800);
    assert!(!h.sys.stream_playing(id));
}

#[test]
fn the_ambient_scale_eases_over_a_second_and_a_frame() {
    let mut h = harness(&[]);
    h.sys.render(0);
    h.sys.set_desired_ambient_scale(0.5);
    // The first frame steps from the settled start (1.0 - 0.1 * 0.5 = 0.95); then the start is
    // reset to there (the desired value changed), and the rest is linear from 0.95 at 0.45/s.
    h.sys.render(100);
    assert!((h.sys.ambient_scale() - 0.95).abs() < 1e-6);
    for t in (200..=500).step_by(100) {
        h.sys.render(t);
    }
    assert!((h.sys.ambient_scale() - 0.77).abs() < 1e-5, "{}", h.sys.ambient_scale());
    for t in (600..=1000).step_by(100) {
        h.sys.render(t);
    }
    assert!(h.sys.ambient_scale() > 0.5);
    h.sys.render(1100);
    assert_eq!(h.sys.ambient_scale(), 0.5);
}

// ---- CSWCAmbientSound's setters, the alternative mode, the thunder pair and the attached sound ----

fn run_to(h: &mut Harness, a: &mut AmbientSound, from: u32, to: u32) {
    let mut t = from;
    while t < to {
        t += 10;
        h.clock.set(t);
        h.sys.now_ms = t;
        a.update(&mut h.sys);
        h.sys.render(t);
    }
}

/// : a delay above 0 is kept (the wait before the next track), 0 and below are not.
#[test]
fn set_music_delay_keeps_only_a_positive_delay() {
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 3000)]);
    let props = AreaProperties { music_delay: 2000, music_day: 0, music_night: 1, music_battle: 2, ambient_on: false, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.set_music_delay(0);
    a.set_music_delay(-5);
    assert_eq!(a.props.music_delay, 2000);
    a.set_music_delay(1000);
    assert_eq!(a.props.music_delay, 1000);
    a.start(&mut h.sys);
    run_to(&mut h, &mut a, 0, 5000);
    // The first track ends at 3000; the new delay later it plays again.
    assert_eq!(h.starts()[1], (4000, "mus_day".into()));
}

/// : with the music stream idle the new day track starts at once (ReadInfo, the row kept
/// PlayMusic(1), the 1 ms wait); the server's row is the one asked for.
#[test]
fn a_day_track_set_while_idle_plays_at_once() {
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 3000), ("StreamMusic/mus_night.mp3", 44100, 2, 3000)]);
    let props = AreaProperties { music_day: 0, music_night: 1, music_battle: 2, ambient_on: false, music_on: false, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    assert!(h.starts().is_empty());
    a.set_music_day_track(&mut h.sys, &music_tables(), 1, 0);
    assert_eq!(h.starts(), [(0, "mus_night".into())]);
    assert_eq!(a.day_music.resource, "mus_night");
    assert_eq!(a.props.music_day, 1);
    assert_eq!(a.wait_ms, 1);
    assert!(a.props.music_on);
}

/// with the old day track playing: the music is turned off (an 800 ms fade), and the
/// new track follows once the stream has stopped (the 1 ms wait, the update).
#[test]
fn a_day_track_set_over_the_playing_one_fades_it_then_plays_the_new() {
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 60000), ("StreamMusic/mus_night.mp3", 44100, 2, 60000)]);
    let props = AreaProperties { music_day: 0, music_night: 1, music_battle: 2, ambient_on: false, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    run_to(&mut h, &mut a, 0, 1000);
    a.set_music_day_track(&mut h.sys, &music_tables(), 1, 0);
    assert_eq!(h.starts().len(), 1);
    run_to(&mut h, &mut a, 1000, 3000);
    let s = h.starts();
    assert_eq!(s[1].1, "mus_night");
    assert!(s[1].0 >= 1800 && s[1].0 <= 1850, "{s:?}");
}

/// : the night track's row and info; a night track set over the playing day track
/// (a different file) does not turn the music off.
#[test]
fn a_night_track_set_leaves_the_day_music_playing() {
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 60000), ("StreamMusic/mus_battle.mp3", 44100, 2, 60000)]);
    let props = AreaProperties { music_day: 0, music_night: 1, music_battle: 2, ambient_on: false, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    a.set_music_night_track(&mut h.sys, &music_tables(), 2, 0);
    assert_eq!(a.night_music.resource, "mus_battle");
    assert_eq!(a.props.music_night, 2);
    assert!(h.sys.stream_playing(a.music));
    assert_eq!(h.sys.stream_file(a.music), Some("mus_day"));
    assert_eq!(a.wait_ms, 1);
}

/// and : the beds' rows; the bed playing is turned off when it is the one
/// replaced, and on again (a stopped stream starts at once).
#[test]
fn the_ambient_tracks_are_replaced_in_place() {
    let mut h = harness(&[("StreamMusic/bed_day.mp3", 22050, 2, 60000), ("StreamMusic/bed_night.mp3", 22050, 2, 60000)]);
    let props = AreaProperties { music_on: false, ambient_day: 0, ambient_night: 1, ambient_day_volume: 100, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    assert_eq!(h.starts(), [(0, "bed_day".into())]);
    a.set_ambient_night_track(&mut h.sys, &music_tables(), 0);
    assert_eq!((a.night_ambience.as_str(), a.props.ambient_night), ("bed_day", 0));
    // The day bed is playing and is replaced: faded out, the new one waits for the stream to stop.
    a.set_ambient_day_track(&mut h.sys, &music_tables(), 1);
    assert_eq!((a.day_ambience.as_str(), a.props.ambient_day), ("bed_night", 1));
    h.clock.set(7000);
    h.sys.now_ms = 7000;
    h.sys.render(7000);
    a.update(&mut h.sys);
    assert_eq!(h.starts().last().unwrap().1, "bed_night");
}

/// and : a volume that changes is kept; it goes onto the stream only when the
/// stream is playing that bed.
#[test]
fn the_bed_volumes_follow_the_bed_that_plays() {
    let mut h = harness(&[("StreamMusic/bed_day.mp3", 22050, 2, 60000)]);
    let props = AreaProperties { music_on: false, ambient_day: 0, ambient_night: 1, ambient_day_volume: 100, ambient_night_volume: 50, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    assert_eq!(h.sys.stream(a.ambience).unwrap().volume, 100);
    a.set_ambient_night_volume(&mut h.sys, 20);
    assert_eq!(a.props.ambient_night_volume, 20);
    assert_eq!(h.sys.stream(a.ambience).unwrap().volume, 100);
    a.set_ambient_day_volume(&mut h.sys, 70);
    assert_eq!((a.props.ambient_day_volume, h.sys.stream(a.ambience).unwrap().volume), (70, 70));
}

/// The ambient sound message (major 0x28) through tsl-net's lift of and its setters: minor 8 with the day
/// BOOL sets the day bed's volume and the stream playing that bed follows; with the BOOL clear the night
/// bed's, which leaves the day stream alone; a value above 0xff always differs from the stored byte
/// so the stream gets its low byte; minor 6 turns the ambience off
/// (PlayAmbientSound(0): the fade) and minor 2 sets the music delay; a body with a byte left answers 0 and plays nothing.
#[test]
fn the_ambient_messages_reach_the_areas_sound() {
    let mut h = harness(&[("StreamMusic/bed_day.mp3", 22050, 2, 60000)]);
    let props = AreaProperties { music_on: false, ambient_day: 0, ambient_night: 1, ambient_day_volume: 100, ambient_night_volume: 50, ..Default::default() };
    let tables = music_tables();
    let mut a = AmbientSound::new(&mut h.sys, props, &tables);
    a.start(&mut h.sys);
    let msg = |words: &[u32]| words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    assert_eq!(a.apply_message(&mut h.sys, &tables, 8, &msg(&[1, 70])), 1);
    assert_eq!((a.props.ambient_day_volume, h.sys.stream(a.ambience).unwrap().volume), (70, 70));
    assert_eq!(a.apply_message(&mut h.sys, &tables, 8, &msg(&[0, 20])), 1);
    assert_eq!((a.props.ambient_night_volume, h.sys.stream(a.ambience).unwrap().volume), (20, 70));
    assert_eq!(a.apply_message(&mut h.sys, &tables, 8, &msg(&[0x100, 0x146])), 1, "BOOL 0x100: its first byte is 0, the night bed");
    assert_eq!(a.props.ambient_night_volume, 0x46);
    a.set_ambient_day_volume(&mut h.sys, 0x46);
    h.sys.stream_set_volume(a.ambience, 3);
    assert_eq!(a.apply_message(&mut h.sys, &tables, 8, &msg(&[1, 0x146])), 1);
    assert_eq!((a.props.ambient_day_volume, h.sys.stream(a.ambience).unwrap().volume), (0x46, 0x46), "0x146 differs from the byte 0x46");
    let mut long = msg(&[1, 99]);
    long.push(0);
    assert_eq!(a.apply_message(&mut h.sys, &tables, 8, &long), 0);
    assert_eq!(a.props.ambient_day_volume, 0x46);
    assert_eq!(a.apply_message(&mut h.sys, &tables, 2, &msg(&[7000])), 1);
    assert_eq!(a.props.music_delay, 7000);
    assert_eq!(a.apply_message(&mut h.sys, &tables, 6, &msg(&[0])), 1);
    assert!(!a.props.ambient_on);
    assert_eq!(a.apply_message(&mut h.sys, &tables, 9, &msg(&[1])), 0);
}

/// : one stream, by priority. Battle (MP3) over the ambience (a WAV) over the music (MP3)
/// a higher kind asked for while a lower plays fades it (1000 ms); the playing kind turned off
/// fades; the update starts the next pick after the 10 ms wait.
#[test]
fn the_alternative_music_mode_plays_one_stream_by_priority() {
    let mut h = harness(&[
        ("StreamMusic/mus_day.mp3", 44100, 2, 60000),
        ("StreamMusic/mus_battle.mp3", 44100, 2, 60000),
        ("StreamMusic/mus_s1.mp3", 44100, 2, 1500),
        ("StreamMusic/mus_s2.mp3", 44100, 2, 1500),
        ("StreamMusic/bed_day.wav", 22050, 2, 60000),
    ]);
    let props = AreaProperties { music_day: 0, music_night: 1, music_battle: 2, ambient_day: 0, ambient_night: 1, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.alt_mode = true;
    a.active = true;
    // Music on, the ambience off: the day music (kind 1). Turning the ambience on over it asks a
    // higher kind: the music fades and the bed (a WAV) follows.
    a.props.ambient_on = false;
    a.play_alt(&mut h.sys, true, 1);
    assert_eq!((h.starts()[0].1.as_str(), a.alt_kind, a.wait_ms), ("mus_day", 1, 10));
    a.play_alt(&mut h.sys, true, 2);
    assert!(a.props.ambient_on);
    run_to(&mut h, &mut a, 0, 1200);
    assert_eq!(h.starts()[1].1, "bed_day");
    assert_eq!(a.alt_kind, 2);
    // Battle on: the bed fades, the battle MP3 follows; battle off: it fades and a stinger plays.
    a.play_alt(&mut h.sys, true, 4);
    run_to(&mut h, &mut a, 1200, 2600);
    assert_eq!(h.starts()[2].1, "mus_battle");
    assert_eq!(a.alt_kind, 4);
    a.play_alt(&mut h.sys, false, 4);
    assert!(!a.props.battle_on);
    assert!(h.starts().iter().any(|s| s.1 == "mus_s1" || s.1 == "mus_s2"));
}

/// with nothing on and a file that will not open: the wait is 10 s and nothing is named.
#[test]
fn the_alternative_mode_waits_ten_seconds_when_nothing_is_on() {
    let mut h = harness(&[]);
    let props = AreaProperties { music_on: false, ambient_on: false, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.alt_mode = true;
    a.alt_kind = 2;
    a.play_alt(&mut h.sys, true, 0);
    assert_eq!((a.wait_ms, a.alt_kind), (10_000, 0));
    // A track that would not open: the wait is 10 s too, the kind is still the one tried.
    a.props.music_on = true;
    a.play_alt(&mut h.sys, true, 1);
    assert_eq!((a.wait_ms, a.alt_kind), (10_000, 1));
}

#[test]
fn the_thunder_pair() {
    let mut h = harness(&[("as_wt_thundercl1", 22050, 1, 1000), ("as_wt_thundercl2", 22050, 1, 1000), ("as_wt_thunderds1", 22050, 1, 1000), ("as_wt_thunderds2", 22050, 1, 1000)]);
    let mut a = AmbientSound::new(&mut h.sys, AreaProperties { ambient_on: false, ..Default::default() }, &music_tables());
    h.sys.rand = CrtRand::seed(1);
    assert_eq!(a.thunder(&mut h.sys, false), None);
    assert_eq!(h.sys.rand, CrtRand::seed(1));
    a.props.ambient_on = true;
    let mut r = CrtRand::seed(1);
    for distant in [false, true, false, true, true, false] {
        let odd = r.rand() % 2 != 0;
        let want = [["as_wt_thundercl1", "as_wt_thundercl2"], ["as_wt_thunderds1", "as_wt_thunderds2"]][usize::from(distant)][usize::from(odd)];
        assert_eq!(a.thunder(&mut h.sys, distant), Some(want));
    }
    assert!(h.starts().iter().all(|s| s.1.starts_with("as_wt_thunder")));
    assert_eq!(h.starts().len(), 6);
}

/// and : the music off with the battle flag and the wait cleared; the ambience
/// faded (not immediate) or stopped on the spot with its flags cleared.
#[test]
fn stopping_the_sounds() {
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 60000), ("StreamMusic/bed_day.mp3", 22050, 2, 60000)]);
    let props = AreaProperties { music_day: 0, music_night: 1, music_battle: 2, ambient_day: 0, ambient_night: 1, battle_on: true, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    a.wait_ms = 77;
    a.stop_music(&mut h.sys);
    assert_eq!((a.props.music_on, a.props.battle_on, a.wait_ms), (false, false, 0));
    // The fade of the music is under way (still playing, a fade length set).
    assert!(h.sys.stream(a.music).unwrap().fade_ms > 0 || !h.sys.stream_playing(a.music));
    assert!(h.sys.stream_playing(a.ambience));
    a.stop_all(&mut h.sys, true);
    assert!(!h.sys.stream_playing(a.ambience));
    assert!(!a.props.ambient_on && !a.ambience_failed);
    let mut b = AmbientSound::new(&mut h.sys, props, &music_tables());
    b.start(&mut h.sys);
    b.stop_all(&mut h.sys, false);
    assert!(!b.props.ambient_on);
    assert!(h.sys.stream(b.ambience).unwrap().fade_ms > 0);
}

/// (0x17/2, SoundObjectPlay): an object a SoundObjectStop turned off plays again from the start of its
/// list; CSWCSoundObject::Stop stops it.
#[test]
fn a_started_sound_object_plays_its_list_from_the_start() {
    let mut h = harness(&[("a", 22050, 1, 500), ("b", 22050, 1, 500)]);
    let s = uts(&["a", "b"]);
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    h.step(&mut o, DAY, 300, 100);
    assert_eq!(h.starts(), [(100, "a".into())]);
    o[0].stop(&mut h.sys);
    assert!(!o[0].active);
    h.step(&mut o, DAY, 2000, 100);
    assert_eq!(h.starts().len(), 1, "an inactive object plays nothing");
    o[0].play(&mut h.sys);
    assert!(o[0].active && o[0].first);
    h.step(&mut o, DAY, 2100, 100);
    assert_eq!(h.starts()[1], (2100, "a".into()));
}

/// (0x17/5, SoundObjectSetPosition): the message's point with the elevation LoadFromMessage read
/// added to its z.
#[test]
fn a_moved_sound_object_adds_its_elevation() {
    let mut h = harness(&[("a", 22050, 1, 500)]);
    let mut s = uts(&["a"]);
    s.object.position = [1.0f32.to_bits(), 2.0f32.to_bits(), 0.5f32.to_bits()];
    let mut o = SoundObject::load(&mut h.sys, &s);
    assert_eq!(o.elevation, 0.5);
    o.move_to(&mut h.sys, [10.0, 20.0, 3.0]);
    assert_eq!(o.position, [10.0, 20.0, 3.5]);
}

/// (SoundObjectFadeAndStop): a looping stream is made inactive and set fading; the next AIUpdate of the
/// inactive object stops the stream still playing ( CExoStreamingSoundSource::Stop(0)), so it does not come
/// back.
#[test]
fn a_faded_looping_sound_object_stops_at_its_next_update() {
    let mut h = harness(&[("StreamSounds/hum.wav", 22050, 1, 5000)]);
    let mut s = uts(&["hum"]);
    s.looping = 1;
    s.continuous = 1;
    let mut o = vec![SoundObject::load(&mut h.sys, &s)];
    h.step(&mut o, DAY, 100, 10);
    assert_eq!(h.starts.borrow().len(), 1);
    o[0].fade_and_stop(&mut h.sys, 1000);
    assert!(!o[0].active);
    h.step(&mut o, DAY, 120, 10);
    assert_eq!(h.stops.borrow().len(), 1);
    h.step(&mut o, DAY, 3000, 10);
    assert_eq!(h.starts.borrow().len(), 1);
}

/// MusicBackgroundChangeDay / Night through the server and the client: CSWSAmbientSound::SetMusicDayTrack
/// sends 0x28/3 always, SetMusicNightTrack only a change; the client's handler sets the track.
#[test]
fn a_scripts_track_change_goes_through_the_servers_setter_and_the_clients_message() {
    struct One(Vec<Vec<u8>>);
    impl tsl_world::area_objects_life::Players for One {
        fn sws_message(&mut self) -> bool {
            true
        }
        fn player_list(&mut self) -> Option<Vec<tsl_world::area_objects_life::Player>> {
            Some(vec![tsl_world::area_objects_life::Player { id: 0, creature: true, area: Some(tsl_world::ObjectId(1)) }])
        }
        fn send(&mut self, _: u32, frame: Vec<u8>) {
            self.0.push(frame);
        }
    }
    let mut h = harness(&[("StreamMusic/mus_day.mp3", 44100, 2, 3000), ("StreamMusic/mus_night.mp3", 44100, 2, 3000)]);
    let props = AreaProperties { music_day: 0, music_night: 1, music_battle: 2, ambient_on: false, music_on: false, ..Default::default() };
    let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
    a.start(&mut h.sys);
    let mut server = tsl_world::area_objects_life::ServerAmbient::new(1);
    (server.music_day, server.music_night) = (0, 1);
    let mut p = One(Vec::new());
    server.set_music_day_track(&mut p, 1, 0);
    server.set_music_night_track(&mut p, 1, 0);
    assert_eq!(p.0.len(), 1, "the night track is the one the server holds: nothing sent");
    let f = &p.0[0];
    assert_eq!((f[1], f[2]), (0x28, 3));
    assert_ne!(a.apply_message(&mut h.sys, &music_tables(), f[2], &f[3..]), 0);
    assert_eq!((a.props.music_day, a.day_music.resource.as_str()), (1, "mus_night"));
}

/// with and (battle_clock.rs): the battle track comes back a second of the PAUSE TIMER's time after it ends
/// counted a frame at a time as the milliseconds since the last stamp. A day of 330 ms (so a day ends every 33 frames) changes nothing, and a
/// timer held paused for 1500 ms holds the wait that long.
#[test]
fn the_battle_music_waits_on_the_pause_timer() {
    use tsl_audio::battle_clock::WorldTimer;
    let run = |pause: Option<(u32, u32)>| -> Vec<(u32, String)> {
        let mut h = harness(&[("StreamMusic/mus_battle.mp3", 44100, 2, 2000), ("StreamMusic/mus_day.mp3", 44100, 2, 2000)]);
        let props = AreaProperties { music_delay: 2000, music_day: 0, music_night: 1, music_battle: 2, battle_on: true, ambient_on: false, ..Default::default() };
        let mut a = AmbientSound::new(&mut h.sys, props, &music_tables());
        a.start(&mut h.sys);
        let mut timer = WorldTimer { day_ms: 330, ..Default::default() };
        let mut held = 0u32; // the milliseconds the timer has been paused so far
        let mut kept = (0, 0);
        let mut t = 0;
        while t < 8000 {
            t += 10;
            h.clock.set(t);
            h.sys.now_ms = t;
            match pause {
                Some((from, to)) if t > from && t <= to => {
                    if !timer.paused {
                        kept = timer.world_time();
                    }
                    timer.paused = true;
                    timer.kept = kept;
                    held += 10;
                }
                _ => timer.paused = false,
            }
            timer.snapshot_us = u64::from(t - held) * 1000;
            h.sys.world_timer = Some(timer);
            a.update(&mut h.sys);
            h.sys.render(t);
        }
        h.starts()
    };
    // The track ends at 2000; the wait starts at the first frame after it, a second of timer time later it plays again.
    let plain = run(None);
    assert_eq!(plain[0], (0, "mus_battle".into()));
    assert!(plain[1].0 >= 3000 && plain[1].0 <= 3030 && plain[1].1 == "mus_battle", "{plain:?}");
    // Held 1500 ms in the middle of the wait (2500 to 4000): the track comes back 1500 ms later.
    let held = run(Some((2500, 4000)));
    assert!(held[1].0 >= plain[1].0 + 1500 && held[1].0 <= plain[1].0 + 1530, "{held:?} against {plain:?}");
}
