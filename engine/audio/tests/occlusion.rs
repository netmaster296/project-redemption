//! OcclusionRender, GetClosestRecentSound and the 3D voice start's
//! obstruction over a synthetic occluder: which sources are asked about, when a
//! record is reused, how the 3 ms budget slices the walk, and what the factor does (Miles'
//! obstruction on a sample's voice, `1 - factor` in a positional stream's panner).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use tsl_audio::files::{Stream, WAV};
use tsl_audio::levels::{self, Listener, PriorityGroup, PriorityGroups, Sliders};
use tsl_audio::occlusion::Occluder;
use tsl_audio::system::{Backend, Clip, OneShot, SoundSystem, VoiceId, VoiceStart};
use tsl_formats::ResType;

/// The levels each voice was given, by name.
type Gains = Rc<RefCell<Vec<(String, (f32, f32))>>>;

struct Tiny {
    voices: HashMap<VoiceId, String>,
    next: VoiceId,
    obstructions: Rc<RefCell<Vec<(String, f32)>>>,
    gains: Gains,
}

impl Backend for Tiny {
    fn sample(&mut self, name: &str) -> Option<Clip> {
        Some(Clip { name: name.to_string(), rate: 22050, channels: 1, length_ms: 10_000, pcm: None })
    }

    fn stream(&mut self, _folder: Stream, name: &str, _restype: ResType) -> Option<Clip> {
        Some(Clip { name: name.to_string(), rate: 22050, channels: 1, length_ms: 10_000, pcm: None })
    }

    fn start(&mut self, clip: &Clip, s: VoiceStart) -> VoiceId {
        self.next += 1;
        self.voices.insert(self.next, clip.name.clone());
        self.gains.borrow_mut().push((clip.name.clone(), s.gains));
        self.next
    }

    fn update(&mut self, voice: VoiceId, gains: (f32, f32), _rate: u32) {
        if let Some(n) = self.voices.get(&voice) {
            self.gains.borrow_mut().push((n.clone(), gains));
        }
    }

    fn stop(&mut self, voice: VoiceId) {
        self.voices.remove(&voice);
    }

    fn finished(&self, voice: VoiceId, _now_ms: u32) -> bool {
        !self.voices.contains_key(&voice)
    }

    fn obstruction(&mut self, voice: VoiceId, amount: f32) {
        if let Some(n) = self.voices.get(&voice) {
            self.obstructions.borrow_mut().push((n.clone(), amount));
        }
    }
}

/// A wall on the plane x = 5: a sound and the listener on its two sides are obstructed 0.4.
struct Wall {
    asked: Rc<Cell<u32>>,
}

impl Occluder for Wall {
    fn obstruction(&mut self, from: [f32; 3], to: [f32; 3]) -> f32 {
        self.asked.set(self.asked.get() + 1);
        if (from[0] < 5.0) != (to[0] < 5.0) { 0.4 } else { 0.0 }
    }
}

struct H {
    sys: SoundSystem,
    asked: Rc<Cell<u32>>,
    obstructions: Rc<RefCell<Vec<(String, f32)>>>,
    gains: Gains,
    clock: Rc<Cell<u32>>,
}

fn h() -> H {
    let mut rows = vec![PriorityGroup::default(); 27];
    rows[5] = PriorityGroup { interrupt: true, max_playing: 10, priority: 5, volume: 120, min_distance: 3.0, max_distance: 30.0, playback_variance: 0.0, fade_time: 0 };
    rows[22] = PriorityGroup { interrupt: false, max_playing: 20, priority: 7, volume: 105, min_distance: 20.0, max_distance: 30.0, playback_variance: 0.0, fade_time: 0 };
    let obstructions = Rc::new(RefCell::new(Vec::new()));
    let gains = Rc::new(RefCell::new(Vec::new()));
    let tiny = Tiny { voices: HashMap::new(), next: 0, obstructions: obstructions.clone(), gains: gains.clone() };
    let mut sys = SoundSystem::new(Box::new(tiny), PriorityGroups { rows }, Sliders::default());
    let asked = Rc::new(Cell::new(0));
    sys.occluder = Some(Box::new(Wall { asked: asked.clone() }));
    sys.listener = Listener { position: [0.0, 0.0, 0.0], forward: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0] };
    let clock = Rc::new(Cell::new(0u32));
    H { sys, asked, obstructions, gains, clock }
}

impl H {
    fn sample_at(&mut self, name: &str, p: [f32; 3]) -> usize {
        // CExoSoundSource(resref): no Render (CExoSoundSource::SetResRef renders, which would walk the occlusion).
        let id = self.sys.new_sample_named(name);
        self.sys.sample_set_3d(id, true);
        self.sys.sample_set_group(id, 22);
        self.sys.sample_set_position(id, p);
        self.sys.sample_play(id, false);
        id
    }

    fn stream_at(&mut self, name: &str, p: [f32; 3]) -> usize {
        let id = self.sys.new_stream();
        self.sys.stream_set_group(id, 5);
        self.sys.stream_set_3d(id, true);
        self.sys.stream_set_looping(id, true);
        self.sys.stream_set_position(id, p);
        self.sys.stream_play(id, Stream::Sounds, name, WAV);
        id
    }

    /// A high-resolution timer that moves `step` ms each time it is read.
    fn ticking(&mut self, step: u32) {
        let clock = self.clock.clone();
        self.sys.timer = Some(Box::new(move || {
            let t = clock.get();
            clock.set(t + step);
            t
        }));
    }
}

/// : a 3D sample's voice start asks for its obstruction (or reuses a neighbour's
/// record from the same millisecond) and hands it to Miles.
#[test]
fn a_3d_voice_start_takes_its_obstruction() {
    let mut h = h();
    let a = h.sample_at("a", [8.0, 0.0, 0.0]);
    assert_eq!(h.asked.get(), 1);
    assert_eq!(*h.obstructions.borrow(), vec![("a".to_string(), 0.4)]);
    let rec = h.sys.sample(a).unwrap().obstruction;
    assert_eq!((rec.listener, rec.time, rec.factor), ([0.0; 3], 0, 0.4));
    // A sound 0.3 away from it in the same millisecond reuses the record (no question asked).
    h.sample_at("b", [8.3, 0.0, 0.0]);
    assert_eq!(h.asked.get(), 1);
    assert_eq!(h.obstructions.borrow()[1], ("b".to_string(), 0.4));
    // 0.9 from the nearest: asked.
    h.sample_at("c", [9.2, 0.0, 0.0]);
    assert_eq!(h.asked.get(), 2);
    // GetClosestRecentSound compares the record's time less now unsigned: one from an earlier
    // millisecond never matches.
    h.sys.now_ms = 1;
    h.sample_at("d", [8.0, 0.0, 0.0]);
    assert_eq!(h.asked.get(), 3);
    // Asked at 0, d's record (found at 1, "ahead" by less than 175 ms) is the first that matches
    // (the newest sample first).
    assert_eq!(h.sys.closest_recent_sound([8.0, 0.0, 0.0], [0.0; 3], 0).map(|r| r.time), Some(1));
    assert!(h.sys.closest_recent_sound([8.0, 0.0, 0.0], [0.6, 0.0, 0.0], 0).is_none());
}

/// OcclusionRender with the budget unspent: every playing 3D sample of its own (a fire-and-forget
/// one is skipped) gets a record and Miles the factor; starting with no cursor the walk ends
/// with the sample list, so a positional stream isn't reached.
#[test]
fn a_whole_walk_covers_the_samples_and_not_the_streams() {
    let mut h = h();
    h.sample_at("a", [8.0, 0.0, 0.0]);
    h.sample_at("b", [-3.0, 0.0, 0.0]);
    h.sys.play_one_shot_with(&OneShot { position: Some([12.0, 0.0, 0.0]), ..OneShot::new("shot", 22) });
    let s = h.stream_at("loop", [9.0, 0.0, 0.0]);
    h.obstructions.borrow_mut().clear();
    h.asked.set(0);
    // Later than the start records, so nothing is reused.
    h.sys.render(16);
    assert_eq!(h.asked.get(), 2);
    let names: Vec<String> = h.obstructions.borrow().iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(names, vec!["b", "a"]);
    assert_eq!(h.sys.stream(s).unwrap().obstruction.factor, 0.0);
    assert_eq!(h.sys.occlusion.cursor, None);
    assert_eq!(h.sys.occlusion.list, 1);
}

/// The 3 ms budget on a timer that moves 1 ms a read: the walk stops inside the list and the
/// next frame goes on from there; past the samples it reaches the streams, whose factor the
/// panner then takes (`v * (1 - factor)`).
#[test]
fn the_budget_slices_the_walk_and_the_streams_take_their_factor() {
    let mut h = h();
    for i in 0..4 {
        h.sample_at(&format!("s{i}"), [8.0 + i as f32, 0.0, 0.0]);
    }
    let s = h.stream_at("loop", [9.0, 0.0, 0.0]);
    h.ticking(1);
    h.asked.set(0);
    h.sys.render(16);
    // The first source visited: 1 ms reading its record time, 1 for after; the budget is spent
    // after the second.
    let first = h.asked.get();
    assert!((1..4).contains(&first), "{first}");
    assert!(h.sys.occlusion.cursor.is_some());
    for frame in 2..10 {
        h.sys.render(16 * frame);
    }
    let rec = h.sys.stream(s).unwrap().obstruction;
    assert_eq!(rec.factor, 0.4);
    // The panner reads it at the next frame.
    h.gains.borrow_mut().clear();
    h.sys.render(16 * 10);
    let st = h.sys.stream(s).unwrap();
    let base = levels::stream_volume(127, 1.0, 120, 1.0);
    let d = levels::distance([0.0; 3], st.position);
    let (pan, dot) = levels::stream_pan(&h.sys.listener, st.position);
    let want = levels::pan_gains(levels::stream_positional_volume(base, d, 3.0, 30.0, dot, 0.4), pan);
    assert!(h.gains.borrow().iter().any(|(n, g)| n == "loop" && *g == want), "{:?}", h.gains.borrow());
    let clear = levels::pan_gains(levels::stream_positional_volume(base, d, 3.0, 30.0, dot, 0.0), pan);
    assert!(want.0 < clear.0 && want.1 < clear.1);
}
