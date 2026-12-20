use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use tsl_audio::files::{Stream, WAV};
use tsl_audio::levels::{self, PriorityGroup, PriorityGroups, Sliders};
use tsl_audio::pause::kind;
use tsl_audio::system::{Backend, Clip, OneShot, SoundSystem, State, VoiceId, VoiceStart};
use tsl_formats::ResType;

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Start(String),
    Stop(String),
    Level(String, f32),
    Pause(String),
    Resume(String, u32),
}

struct Voice {
    name: String,
    /// Where it was at `since` (ms into the sound) and whether it is held.
    at: u32,
    since: u32,
    length: u32,
    looping: bool,
    held: bool,
}

struct Recording {
    clock: Rc<Cell<u32>>,
    clips: HashMap<String, (u16, u32)>,
    voices: HashMap<VoiceId, Voice>,
    next: VoiceId,
    calls: Rc<RefCell<Vec<Call>>>,
}

impl Recording {
    fn clip(&self, key: &str, name: &str) -> Option<Clip> {
        let &(channels, length_ms) = self.clips.get(key)?;
        Some(Clip { name: name.to_string(), rate: 22050, channels, length_ms, pcm: None })
    }

    fn played(&self, v: &Voice, now: u32) -> u32 {
        if v.held { v.at } else { v.at + now.saturating_sub(v.since) }
    }
}

impl Backend for Recording {
    fn sample(&mut self, name: &str) -> Option<Clip> {
        self.clip(name, name)
    }

    fn stream(&mut self, folder: Stream, name: &str, restype: ResType) -> Option<Clip> {
        let name = name.to_ascii_lowercase();
        self.clip(&format!("{}/{name}.{}", folder.folder().to_ascii_lowercase(), restype.extension().unwrap()), &name)
    }

    fn start(&mut self, clip: &Clip, s: VoiceStart) -> VoiceId {
        let id = self.next;
        self.next += 1;
        let now = self.clock.get();
        self.voices.insert(id, Voice { name: clip.name.clone(), at: 0, since: now, length: clip.length_ms, looping: s.looping, held: false });
        self.calls.borrow_mut().push(Call::Start(clip.name.clone()));
        id
    }

    fn update(&mut self, voice: VoiceId, gains: (f32, f32), _rate: u32) {
        if let Some(v) = self.voices.get(&voice) {
            self.calls.borrow_mut().push(Call::Level(v.name.clone(), gains.0));
        }
    }

    fn stop(&mut self, voice: VoiceId) {
        if let Some(v) = self.voices.remove(&voice) {
            self.calls.borrow_mut().push(Call::Stop(v.name));
        }
    }

    fn finished(&self, voice: VoiceId, now_ms: u32) -> bool {
        match self.voices.get(&voice) {
            Some(v) => !v.held && !v.looping && self.played(v, now_ms) >= v.length,
            None => true,
        }
    }

    fn pause(&mut self, voice: VoiceId) -> u32 {
        let now = self.clock.get();
        let Some(v) = self.voices.get(&voice) else { return 0 };
        let at = self.played(v, now);
        let v = self.voices.get_mut(&voice).unwrap();
        v.at = at;
        v.held = true;
        self.calls.borrow_mut().push(Call::Pause(v.name.clone()));
        at
    }

    fn resume(&mut self, voice: VoiceId, position: u32) {
        let now = self.clock.get();
        if let Some(v) = self.voices.get_mut(&voice) {
            v.at = position;
            v.since = now;
            v.held = false;
            self.calls.borrow_mut().push(Call::Resume(v.name.clone(), position));
        }
    }
}

/// Groups with the install's volumes, limits and priorities where the tests need them.
fn groups() -> PriorityGroups {
    let mut rows = vec![PriorityGroup::default(); 27];
    let row = |volume, max_playing, interrupt, priority| PriorityGroup { interrupt, max_playing, priority, volume, min_distance: 10.0, max_distance: 20.0, playback_variance: 0.0, fade_time: 0 };
    rows[1] = row(64, 1, false, 1);
    rows[2] = row(64, 255, true, 1);
    rows[4] = row(112, 10, true, 3);
    rows[5] = row(120, 10, true, 5);
    rows[9] = row(90, 10, false, 2);
    rows[11] = row(85, 2, true, 1);
    rows[15] = row(100, 2, true, 6);
    rows[21] = row(115, 30, false, 4);
    rows[22] = row(105, 20, false, 7);
    rows[23] = row(100, 30, false, 8);
    PriorityGroups { rows }
}

struct H {
    sys: SoundSystem,
    clock: Rc<Cell<u32>>,
    calls: Rc<RefCell<Vec<Call>>>,
}

impl H {
    fn new(clips: &[(&str, u16, u32)]) -> H {
        let clock = Rc::new(Cell::new(0));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let rec = Recording { clock: clock.clone(), clips: clips.iter().map(|&(n, c, l)| (n.to_string(), (c, l))).collect(), voices: HashMap::new(), next: 1, calls: calls.clone() };
        H { sys: SoundSystem::new(Box::new(rec), groups(), Sliders::default()), clock, calls }
    }

    fn at(&mut self, t: u32) {
        self.clock.set(t);
        self.sys.now_ms = t;
    }

    fn render(&mut self, t: u32) {
        self.clock.set(t);
        self.sys.render(t);
    }

    fn take(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.borrow_mut())
    }

    /// The calls without the level updates.
    fn take_events(&self) -> Vec<Call> {
        self.take().into_iter().filter(|c| !matches!(c, Call::Level(..))).collect()
    }

    fn stream(&mut self, name: &str, group: u8, looping: bool) -> usize {
        let id = self.sys.new_stream();
        self.play_stream(id, name, group, looping)
    }

    /// A stream of the reserved kind (CExoStreamingSoundSource(1): the ambient music and beds), which the open
    /// streams' count doesn't hold back.
    fn reserved_stream(&mut self, name: &str, group: u8, looping: bool) -> usize {
        let id = self.sys.new_stream_reserved();
        self.play_stream(id, name, group, looping)
    }

    fn play_stream(&mut self, id: usize, name: &str, group: u8, looping: bool) -> usize {
        self.sys.stream_set_group(id, group);
        self.sys.stream_set_looping(id, looping);
        assert!(self.sys.stream_play(id, Stream::Music, name, WAV) > 0, "{name}");
        id
    }

    fn sample(&mut self, name: &str, group: u8) -> usize {
        let id = self.sys.new_sample();
        self.sys.sample_set_resref(id, name);
        self.sys.sample_set_group(id, group);
        assert!(self.sys.sample_play(id, false) > 0, "{name}");
        id
    }
}

fn s(x: &str) -> String {
    x.to_string()
}

const CLIPS: &[(&str, u16, u32)] = &[
    ("streammusic/mus_a_200.wav", 2, 60_000),
    ("streammusic/bed_203tel.wav", 2, 30_000),
    ("streammusic/mus_gui.wav", 2, 30_000),
    ("streammusic/evil_ending.wav", 2, 30_000),
    ("gui_click", 1, 156),
    ("amb_trafm_04", 1, 4_000),
];

#[test]
fn a_movie_pauses_the_music_and_its_end_resumes_it() {
    let mut h = H::new(CLIPS);
    let music = h.stream("mus_a_200", 2, false);
    h.at(10);
    let bed = h.stream("bed_203tel", 4, true);
    let click = h.sample("gui_click", 11);
    let traffic = h.sample("amb_trafm_04", 21);
    h.take();
    h.at(100);
    h.sys.pause_request(kind::MOVIE_OR_LOAD, false);
    assert_eq!(h.take_events(), vec![Call::Pause(s("bed_203tel")), Call::Pause(s("mus_a_200")), Call::Pause(s("amb_trafm_04")), Call::Pause(s("gui_click"))]);
    assert!(h.sys.paused && h.sys.pause.top() == kind::MOVIE_OR_LOAD && h.sys.pause.index == 1);
    assert!(!h.sys.stream_playing(music) && !h.sys.stream_playing(bed));
    assert_eq!(h.sys.stream(music).unwrap().paused_at, 100);
    assert!(h.sys.sample_is_paused(click) && h.sys.sample_is_paused(traffic));
    // The global flag keeps the paused non-looping music on the playing list through Render.
    h.render(116);
    assert_eq!(h.sys.playing_streams(), &[bed, music]);
    h.take();
    h.at(5_000);
    h.sys.pause_request(kind::END, false);
    let calls = h.take();
    let music_level = levels::stream_volume(127, 1.0, 64, 1.0);
    assert_eq!(
        calls,
        vec![
            Call::Level(s("bed_203tel"), levels::stream_volume(127, 1.0, 112, 1.0)),
            Call::Resume(s("bed_203tel"), 90),
            Call::Level(s("mus_a_200"), music_level),
            Call::Resume(s("mus_a_200"), 100),
        ]
    );
    assert!(!h.sys.paused && h.sys.pause.index == 0);
    assert!(h.sys.stream_playing(music) && h.sys.stream_playing(bed));
    // Render took the paused samples off the playing list (they weren't playing; sources of
    // their own, paused, keep their voices), so sample walk doesn't reach them.
    assert!(h.sys.sample_is_paused(traffic) && h.sys.sample_is_paused(click));
    assert!(h.sys.playing_samples().is_empty());
}

/// The combat pause (SetPausedByCombat, kind 2) leaves groups 1, 2, 4 and 11 playing; the menus'
/// (kind 4) groups 1, 2 and 11.
#[test]
fn the_combat_and_menu_pauses_keep_their_groups() {
    let mut h = H::new(CLIPS);
    let music = h.stream("mus_a_200", 2, false);
    let bed = h.stream("bed_203tel", 4, true);
    let click = h.sample("gui_click", 11);
    let traffic = h.sample("amb_trafm_04", 21);
    h.take();
    h.sys.pause_request(kind::COMBAT, false);
    assert_eq!(h.take_events(), vec![Call::Pause(s("amb_trafm_04"))]);
    assert!(h.sys.stream_playing(music) && h.sys.stream_playing(bed) && h.sys.sample_playing(click));
    // A menu over the combat pause: the combat pause's resume first, then the menu's pause.
    h.sys.pause_request(kind::MENU, false);
    assert_eq!(h.take_events(), vec![Call::Resume(s("amb_trafm_04"), 0), Call::Pause(s("bed_203tel")), Call::Pause(s("amb_trafm_04"))]);
    assert_eq!((h.sys.pause.index, h.sys.pause.stack[1], h.sys.pause.stack[2]), (2, kind::COMBAT, kind::MENU));
    assert!(h.sys.stream_playing(music) && !h.sys.stream_playing(bed) && !h.sys.sample_playing(traffic));
    // The menu ends: back to the combat pause (the bed resumes, the sample is paused again).
    h.sys.pause_request(kind::END, false);
    assert_eq!(h.take_events(), vec![Call::Resume(s("bed_203tel"), 0), Call::Resume(s("amb_trafm_04"), 0), Call::Pause(s("amb_trafm_04"))]);
    assert_eq!(h.sys.pause.top(), kind::COMBAT);
    // The same request again does nothing.
    h.sys.pause_request(kind::COMBAT, false);
    assert_eq!(h.take_events(), vec![]);
}

/// A stream started while a pause that takes its group is on is paused at once (the end of
/// Play), as is any started while the window is inactive.
#[test]
fn a_stream_started_during_a_pause_is_paused_at_once() {
    let mut h = H::new(CLIPS);
    h.sys.pause_request(kind::MENU, false);
    let bed = h.stream("bed_203tel", 4, true);
    let music = h.stream("mus_a_200", 2, false);
    assert_eq!(h.take_events(), vec![Call::Start(s("bed_203tel")), Call::Pause(s("bed_203tel")), Call::Start(s("mus_a_200"))]);
    assert!(!h.sys.stream_playing(bed) && h.sys.stream_playing(music));
}

/// The window (kinds 5 and 6): deactivated without the flag, everything pauses whatever the
/// group; activated, everything resumes and the request on top is made again (here the menu's).
#[test]
fn the_window_pauses_everything_and_puts_the_top_request_back() {
    let mut h = H::new(CLIPS);
    let music = h.stream("mus_a_200", 2, false);
    let bed = h.stream("bed_203tel", 4, true);
    h.sys.pause_request(kind::MENU, false);
    h.take();
    h.sys.pause_request(kind::DEACTIVATE, false);
    assert_eq!(h.take_events(), vec![Call::Pause(s("mus_a_200"))]);
    assert!(h.sys.pause.window_inactive && h.sys.paused);
    h.sys.pause_request(kind::ACTIVATE, false);
    assert_eq!(h.take_events(), vec![Call::Resume(s("bed_203tel"), 0), Call::Resume(s("mus_a_200"), 0), Call::Pause(s("bed_203tel"))]);
    assert_eq!((h.sys.pause.index, h.sys.pause.top()), (1, kind::MENU));
    assert!(!h.sys.pause.window_inactive && h.sys.stream_playing(music) && !h.sys.stream_playing(bed));
    // Deactivated with the flag: the pauseable streams not marked only
    // and the global flag is left alone.
    let mut h = H::new(CLIPS);
    let music = h.stream("mus_a_200", 2, false);
    let other = h.stream("mus_gui", 2, false);
    h.sys.stream_set_keep_unfocused(music, true);
    h.take();
    h.sys.pause_request(kind::DEACTIVATE, true);
    assert_eq!(h.take_events(), vec![Call::Pause(s("mus_gui"))]);
    assert!(!h.sys.paused && h.sys.stream_playing(music) && !h.sys.stream_playing(other));
}

#[test]
fn evil_ending_plays_through_a_pause() {
    let mut h = H::new(CLIPS);
    let ending = h.stream("evil_ending", 2, false);
    h.take();
    h.sys.pause_request(kind::MOVIE_OR_LOAD, false);
    assert!(h.sys.stream_playing(ending));
    h.sys.pause_request(kind::END, false);
    h.sys.evil_ending_pauses = true;
    h.sys.pause_request(kind::MOVIE_OR_LOAD, false);
    assert!(!h.sys.stream_playing(ending));
}

#[test]
fn the_dialogue_duck_reapplies_the_stream_volumes() {
    let mut h = H::new(CLIPS);
    h.stream("mus_a_200", 2, false);
    h.stream("bed_203tel", 4, true);
    h.sample("gui_click", 11);
    h.take();
    h.sys.duck_music();
    let duck = f32::from_bits(0x3e4c_cccd);
    let ducked = |gv: u8| {
        let factor = (gv as f32 / 127.0) * 1.0f32 * duck;
        ((127.0 * factor as f64) / 127.0) as f32
    };
    let click = levels::sample_2d_volume(levels::sample_level(127, 1.0, 85), 1.0, 1.0);
    assert_eq!(h.take(), vec![Call::Level(s("bed_203tel"), ducked(112)), Call::Level(s("mus_a_200"), ducked(64)), Call::Level(s("gui_click"), click)]);
    assert!((ducked(64) - 0.100_787_4).abs() < 1e-6);
    h.sys.unduck_music();
    assert_eq!(
        h.take(),
        vec![
            Call::Level(s("bed_203tel"), levels::stream_volume(127, 1.0, 112, 1.0)),
            Call::Level(s("mus_a_200"), levels::stream_volume(127, 1.0, 64, 1.0)),
            Call::Level(s("gui_click"), click)
        ]
    );
}

/// The fade-out pause: starts a 500 ms fade; Render sets
/// the live sliders to the stored ones less the elapsed share of them and every level from them
/// at the end the streams fading out are stopped. Its end request fades them back up.
#[test]
fn the_fade_out_pause_fades_the_sliders_and_back() {
    let mut h = H::new(CLIPS);
    h.sys.sliders.music = 0.8;
    h.sys.live.music = 0.8;
    let music = h.stream("mus_a_200", 2, false);
    let bed = h.stream("bed_203tel", 4, true);
    h.sys.stream_fade_out(bed, 10_000);
    h.at(1_000);
    h.sys.pause_request(kind::FADE_OUT, false);
    assert!(h.sys.pause.fading && h.sys.pause.fade_down == 500 && h.sys.pause.fade_start == 1_000);
    h.take();
    h.render(1_250);
    assert_eq!(h.sys.live.music, (0.8f32 as f64 - 0.5 * 0.8f32 as f64) as f32);
    assert_eq!(h.sys.live.effects, 0.5);
    assert_eq!(h.sys.sliders.music, 0.8);
    // The levels read the live sliders.
    let calls = h.take();
    assert!(calls.contains(&Call::Level(s("mus_a_200"), levels::stream_volume(127, 1.0, 64, 0.4))), "{calls:?}");
    // While it is on, the stream fade-out isn't stepped.
    assert_eq!(h.sys.stream_fading_volume(bed), None);
    h.render(1_500);
    assert_eq!((h.sys.live.music, h.sys.pause.fade_down, h.sys.pause.fade_start), (0.0, 0, 0));
    assert!(!h.sys.playing_streams().contains(&bed) && h.sys.stream_playing(music));
    h.at(2_000);
    h.sys.pause_request(kind::END, false);
    assert!(!h.sys.pause.fading && h.sys.pause.fade_up == 500);
    h.render(2_100);
    assert!((h.sys.live.music - 0.16).abs() < 1e-6);
    h.render(2_600);
    assert_eq!((h.sys.live.music, h.sys.pause.fade_up), (0.8, 0));
}

#[test]
fn the_slider_setters_clamp_as_compiled() {
    let mut h = H::new(CLIPS);
    h.sys.set_voice_volume(0.0);
    assert_eq!((h.sys.sliders.voice, h.sys.live.voice), (0.01, 0.01));
    h.sys.set_voice_volume(f32::NAN);
    assert_eq!(h.sys.sliders.voice, 0.01);
    h.sys.set_effects_volume(-1.0);
    assert_eq!(h.sys.sliders.effects, 0.0);
    h.sys.set_effects_volume(3.0);
    assert_eq!(h.sys.sliders.effects, 1.0);
    h.sys.set_2d3d_bias(5.0);
    assert_eq!(h.sys.sliders.bias, 1.9);
    h.sys.set_2d3d_bias(0.0);
    assert_eq!(h.sys.sliders.bias, 0.1);
    h.sys.set_music_volume(0.5, false);
    assert_eq!(h.sys.groups.get(2).volume, 64);
    h.sys.set_music_volume(0.5, true);
    assert_eq!(h.sys.groups.get(2).volume, 63);
    h.sys.set_music_volume(0.3, true);
    assert_eq!(h.sys.groups.get(2).volume, 38);
    // A music stream already playing keeps the group volume it took, at the new slider.
    let music = h.stream("mus_a_200", 2, false);
    assert_eq!(h.sys.stream(music).unwrap().group_volume, 38);
    h.take();
    h.sys.set_music_volume(1.0, true);
    assert_eq!(h.take(), vec![Call::Level(s("mus_a_200"), levels::stream_volume(127, 1.0, 38, 1.0))]);
}

/// SetOneShotDelay: the one-shot waits on the delayed list (PlayOneShotSound returns 0); Render
/// plays it once now - start (less 1 when the timer wrapped) reaches the delay, not at 0.
#[test]
fn a_delayed_one_shot_waits_for_render() {
    let mut h = H::new(CLIPS);
    h.at(100);
    let length = h.sys.play_one_shot_with(&OneShot { delay_ms: 300, ..OneShot::new("gui_click", 11) });
    assert_eq!(length, 0);
    assert_eq!(h.sys.delayed().len(), 1);
    let id = h.sys.delayed()[0];
    assert_eq!(h.sys.sample_state(id), State::Delayed);
    h.render(399);
    assert_eq!(h.take_events(), vec![]);
    h.render(400);
    assert_eq!(h.take_events(), vec![Call::Start(s("gui_click"))]);
    assert!(h.sys.delayed().is_empty());
    assert_eq!(h.sys.sample(id).unwrap().delay_ms, 0);
    // Ended, the fire-and-forget source is deleted by Render.
    h.render(600);
    assert!(h.sys.sample(id).is_none());
    assert_eq!(h.take_events(), vec![Call::Stop(s("gui_click"))]);
    // A delay start after "now" (the timer wrapped): now - start - 1.
    h.at(u32::MAX - 10);
    h.sys.play_one_shot_with(&OneShot { delay_ms: 20, ..OneShot::new("gui_click", 11) });
    // 21 ms have passed at 10, counted as 20.
    h.render(9);
    assert_eq!(h.take_events(), vec![]);
    h.render(10);
    assert_eq!(h.take_events(), vec![Call::Start(s("gui_click"))]);
}

/// StopAllOneShots (StartNewModule): a playing fire-and-forget sample isn't stopped: it leaves
/// the playing list and plays on as an orphan, deleted by Render once it has ended. A source of
/// its own is left alone.
#[test]
fn stop_all_one_shots_lets_them_play_out() {
    let mut h = H::new(CLIPS);
    h.sys.play_one_shot("amb_trafm_04", 21, None, 0.0);
    let own = h.sample("gui_click", 11);
    let one_shot = *h.sys.playing_samples().iter().find(|&&p| p != own).unwrap();
    h.take();
    h.sys.stop_all_one_shots();
    assert_eq!(h.take_events(), vec![]);
    assert_eq!(h.sys.playing_samples(), &[own]);
    assert_eq!(h.sys.orphans(), &[one_shot]);
    assert!(h.sys.sample_playing(one_shot));
    h.render(3_999);
    assert!(h.sys.sample(one_shot).is_some());
    h.render(4_000);
    assert!(h.sys.sample(one_shot).is_none() && h.sys.orphans().is_empty());
}

/// Play3DOneShotSound with a "C_", "P_" or "N_" resref: the one shared stream from
/// StreamSounds as type 4, positional in the group with its distances; the next stops the last.
#[test]
fn creature_one_shots_share_one_positional_stream() {
    let mut h = H::new(&[("streamsounds/c_drdastro_atk1.wav", 1, 800), ("streamsounds/n_commf_hit2.wav", 1, 600), ("cb_sh_blast1", 1, 300)]);
    let o = OneShot { position: Some([1.0, 2.0, 0.0]), ..OneShot::new("c_drdastro_atk1", 15) };
    assert_eq!(h.sys.play_one_shot_with(&o), 800);
    let first = h.sys.creature_stream.unwrap();
    let st = h.sys.stream(first).unwrap();
    assert!(st.positional && st.position == [1.0, 2.0, 0.0] && st.group == 15 && st.restype == WAV && st.folder == Stream::Sounds);
    assert_eq!((st.min_distance, st.max_distance), (10.0, 20.0));
    let o = OneShot { position: Some([0.0; 3]), ..OneShot::new("N_commf_hit2", 15) };
    assert_eq!(h.sys.play_one_shot_with(&o), 600);
    assert_eq!(h.take_events(), vec![Call::Start(s("c_drdastro_atk1")), Call::Stop(s("c_drdastro_atk1")), Call::Start(s("n_commf_hit2"))]);
    assert!(h.sys.stream(first).is_none());
    // Any other resref is a sample; a 2D call never takes the stream path.
    let o = OneShot { position: Some([0.0; 3]), ..OneShot::new("cb_sh_blast1", 15) };
    assert_eq!(h.sys.play_one_shot_with(&o), 300);
    assert_eq!(h.sys.play_one_shot_with(&OneShot::new("c_drdastro_atk1", 15)), 0);
}

/// The stream budget: the 2D voices less their half; with it
/// spent, the playing looping stream with the largest Priority number above the new one's stops
/// and waits; without one the new stream doesn't start.
#[test]
fn the_stream_budget_takes_the_least_important_looping_stream() {
    let mut clips: Vec<(String, u16, u32)> = (0..14).map(|i| (format!("streammusic/s{i}.wav"), 1, 10_000)).collect();
    clips.push(("streammusic/mus_a_200.wav".into(), 1, 10_000));
    let clips: Vec<(&str, u16, u32)> = clips.iter().map(|(n, c, l)| (n.as_str(), *c, *l)).collect();
    let mut h = H::new(&clips);
    h.sys.voices_2d = 24;
    h.sys.groups.rows[4].max_playing = 50;
    assert_eq!(h.sys.stream_budget(), 12);
    let mut ids = Vec::new();
    for i in 0..12 {
        // Groups 4 (priority 3) and 5 (priority 5), looping; reserved, as the ambient beds are (24 voices leave 4
        // files for the others).
        ids.push(h.reserved_stream(&format!("s{i}"), if i == 3 { 5 } else { 4 }, true));
    }
    h.take();
    // Music (priority 1): the group-5 stream (priority 5) gives way and waits.
    h.reserved_stream("mus_a_200", 2, false);
    assert_eq!(h.take_events(), vec![Call::Stop(s("s3")), Call::Start(s("mus_a_200"))]);
    assert_eq!(h.sys.stream_state(ids[3]), State::Waiting);
    // A group-23 stream (priority 8): nothing less important loops, so it doesn't start (0 returned).
    let id = h.sys.new_stream();
    h.sys.stream_set_group(id, 23);
    assert_eq!(h.sys.stream_play(id, Stream::Music, "s12", WAV), 0);
    assert_eq!(h.take_events(), vec![]);
    assert!(!h.sys.stream_playing(id));
}

/// Render takes one ended stream off the playing list a frame (the first loop breaks after one).
#[test]
fn render_drops_one_ended_stream_a_frame() {
    let mut h = H::new(&[("streammusic/a.wav", 1, 100), ("streammusic/b.wav", 1, 100)]);
    h.stream("a", 2, false);
    h.stream("b", 2, false);
    h.render(200);
    assert_eq!(h.sys.playing().1, 1);
    h.render(216);
    assert_eq!(h.sys.playing().1, 0);
}

/// a full group with Interrupt: a fire-and-forget victim isn't stopped: it is put
/// on the orphan list and stays on the playing list too, and the new sound starts beside it.
#[test]
fn an_interrupted_one_shot_plays_on() {
    let mut h = H::new(&[("a", 1, 1_000), ("b", 1, 1_000), ("c", 1, 1_000)]);
    h.sys.play_one_shot("a", 15, None, 0.0);
    h.sys.play_one_shot("b", 15, None, 0.0);
    h.take();
    h.sys.play_one_shot("c", 15, None, 0.0);
    assert_eq!(h.take_events(), vec![Call::Start(s("c"))]);
    assert_eq!(h.sys.playing().0, 3);
    assert_eq!(h.sys.orphans().len(), 1);
}

#[test]
fn round_8_h_source_paths_keep_their_backend_calls() {
    let mut h = H::new(&[("gui_click", 1, 1_000), ("streammusic/mus_a_200.wav", 2, 60_000)]);

    // CExoSoundSourceInternal::CExoSoundSourceInternal: group 23, volume 127, distances 10 and 20.
    let sample = h.sys.new_sample();
    let source = h.sys.sample(sample).unwrap();
    assert_eq!((source.group, source.volume, source.min_distance, source.max_distance), (23, 0x7f, 10.0, 20.0));

    // CExoStreamingSoundSourceInternal::CExoStreamingSoundSourceInternal: group 2
    // volume 127, reverb 1, level -1.0.
    let stream = h.sys.new_stream();
    let source = h.sys.stream(stream).unwrap();
    assert_eq!((source.group, source.volume, source.reverb, source.level), (2, 0x7f, 1, -1.0));

    h.sys.sample_set_resref(sample, "GUI_CLICK");
    assert_eq!(h.sys.sample(sample).unwrap().resref, "gui_click");
    assert_eq!(h.sys.sample_play(sample, false), 1_000);
    assert_eq!(h.take_events(), vec![Call::Start(s("gui_click"))]);
    assert_eq!(h.sys.sample_state(sample), State::Playing(1));

    h.sys.sample_stop(sample);
    assert_eq!(h.take_events(), vec![Call::Stop(s("gui_click"))]);
    assert!(h.sys.playing_samples().is_empty());
    assert_eq!(h.sys.sample_state(sample), State::Idle);

    // ~CExoStreamingSoundSourceInternal: stream_remove closes the stream without pausing it first.
    let stream = h.stream("mus_a_200", 2, false);
    h.take();
    h.sys.stream_remove(stream);
    assert_eq!(h.take_events(), vec![Call::Stop(s("mus_a_200"))]);
    assert!(h.sys.stream(stream).is_none());
}
