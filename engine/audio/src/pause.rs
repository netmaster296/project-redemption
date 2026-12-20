//! The requests:

use crate::levels::{Slider, group};
use crate::system::{SoundSystem, SourceId};

/// The request kinds.
pub mod kind {
    pub const END: i32 = 0;
    pub const FADE_OUT: i32 = 1;
    pub const COMBAT: i32 = 2;
    pub const MOVIE_OR_LOAD: i32 = 3;
    pub const MENU: i32 = 4;
    pub const DEACTIVATE: i32 = 5;
    pub const ACTIVATE: i32 = 6;
}

pub const SLIDER_FADE_MS: u32 = 500;

/// CExoSoundInternal's pause fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseState {
    pub stack: [i32; 10],
    pub index: i32,
    /// : the window is inactive (kind 5 until kind 6).
    pub window_inactive: bool,
    /// : the fade-out pause is on (Render then leaves the stream fades and the ambience
    /// scale alone).
    pub fading: bool,
    /// the fade's start (high-resolution ms), a fade down's length, a fade up's.
    pub fade_start: u32,
    pub fade_down: u32,
    pub fade_up: u32,
}

impl PauseState {
    /// (CExoSound): the request on top.
    pub fn top(&self) -> i32 {
        self.stack[self.index.clamp(0, 9) as usize]
    }
}

pub(crate) fn high_res_low_ms(now_ms: u32) -> u32 {
    ((now_ms as u64 * 1000) as u32) / 1000
}

/// `min(1, v)`, then 0 unless that is at least `low` (a NaN comes out as `low`'s floor): the
/// setters' clamp as compiled.
fn clamp_slider(v: f32, low: f32, floor: f32) -> f32 {
    let capped = if 1.0 <= v { 1.0 } else { v };
    if low <= capped { capped } else { floor }
}

impl SoundSystem {
    pub fn pause_request(&mut self, kind: i32, flag: bool) {
        if kind == kind::DEACTIVATE || kind == kind::ACTIVATE {
            if kind == kind::DEACTIVATE {
                if !flag {
                    self.pause_streams_and_samples(true);
                } else {
                    self.pause_unfocused();
                }
                self.pause.window_inactive = true;
            } else {
                self.pause.window_inactive = false;
                self.resume_streams_and_samples();
                let top = self.pause.top();
                if self.pause.index != 0 {
                    self.pause.index -= 1;
                    self.pause_request(top, false);
                }
            }
            return;
        }
        let top = self.pause.top();
        if !(kind == kind::END || kind != top) {
            return;
        }
        if top == kind::FADE_OUT {
            self.fade_sliders_up();
        }
        if (kind::COMBAT..=kind::MENU).contains(&top) {
            self.resume_streams_and_samples();
        }
        let kind = if kind == kind::END {
            self.pause.index = (self.pause.index - 1).max(0);
            self.pause.top()
        } else {
            self.pause.index = (self.pause.index + 1).min(9);
            self.pause.stack[self.pause.index as usize] = kind;
            kind
        };
        if kind == kind::FADE_OUT {
            self.fade_sliders_down();
        }
        if (kind::COMBAT..=kind::MENU).contains(&kind) {
            if !flag {
                self.pause_streams_and_samples(false);
            } else {
                self.pause_unfocused();
            }
        }
    }

    /// CExoSoundInternal::GetPauseable and (a
    /// stream's): under the combat pause (2) groups 1, 2, 4 and 11 keep playing, under the menus'
    /// (4) groups 1, 2 and 11; everything else is taken.
    pub fn pauseable(&self, g: u8) -> bool {
        match self.pause.top() {
            kind::COMBAT => !matches!(g, group::MUSIC_STINGERS | group::STREAMS_MUSIC | group::LOOPING_AREAWIDE_AMBIENTS | 11),
            kind::MENU => !matches!(g, group::MUSIC_STINGERS | group::STREAMS_MUSIC | 11),
            _ => true,
        }
    }

    /// : the global pause flag set; every playing stream paused (with `all`, else the
    /// pauseable ones), then every playing sample not paused already that is pauseable.
    fn pause_streams_and_samples(&mut self, all: bool) {
        self.paused = true;
        for id in self.playing_streams.clone() {
            let g = self.stream(id).map(|s| s.group).unwrap_or(0);
            if all || self.pauseable(g) {
                self.stream_pause(id);
            }
        }
        self.pause_samples();
    }

    fn pause_samples(&mut self) {
        for id in self.playing_samples.clone() {
            if self.sample_is_paused(id) {
                continue;
            }
            let g = self.sample(id).map(|s| s.group).unwrap_or(0);
            if self.pauseable(g) {
                self.sample_pause(id);
            }
        }
    }

    /// : the global pause flag cleared; every playing stream and then every playing
    /// sample resumed.
    fn resume_streams_and_samples(&mut self) {
        self.paused = false;
        for id in self.playing_streams.clone() {
            self.stream_resume(id);
        }
        for id in self.playing_samples.clone() {
            self.sample_resume(id);
        }
    }

    /// : without the global flag, the pauseable streams not marked and the
    /// pauseable samples pause.
    fn pause_unfocused(&mut self) {
        for id in self.playing_streams.clone() {
            let Some(s) = self.stream(id) else { continue };
            let (g, keep) = (s.group, s.keep_unfocused);
            if self.pauseable(g) && !keep {
                self.stream_pause(id);
            }
        }
        self.pause_samples();
    }

    pub fn resume_kept_streams(&mut self) {
        self.paused = false;
        for id in self.playing_streams.clone() {
            if self.stream(id).is_some_and(|s| s.keep_unfocused) {
                self.stream_resume(id);
            }
        }
    }

    pub fn stream_pause(&mut self, id: SourceId) {
        let Some(s) = self.stream(id) else { return };
        if s.name.eq_ignore_ascii_case("evil_ending") && !self.evil_ending_pauses {
            return;
        }
        if !self.stream_playing(id) {
            return;
        }
        let Some(mut h) = self.stream_mut(id).and_then(|s| s.handle.take()) else { return };
        let at = self.handle_hold(&mut h);
        if let Some(s) = self.stream_mut(id) {
            s.handle = Some(h);
            s.paused_at = at;
        }
    }

    /// CExoStreamingSoundSourceInternal::Resume:
    /// a stream with a file open that isn't playing gets its level set again ((v, 0
    /// 1.0)), its loop count, its kept position (AIL_set_stream_position) and AIL_pause_stream(0):
    /// a paused one goes on from there, one stopped starts again, one that played to its end stays
    /// ended; the position is cleared.
    pub fn stream_resume(&mut self, id: SourceId) {
        let Some(s) = self.stream(id) else { return };
        if s.handle.is_none() || self.stream_playing(id) {
            return;
        }
        let volume = s.volume;
        self.stream_apply_volume(id, volume, true, false, 1.0);
        let Some(s) = self.stream_mut(id) else { return };
        let (looping, at) = (s.looping, s.paused_at);
        let Some(mut h) = s.handle.take() else { return };
        h.looping = looping;
        self.handle_unpause(&mut h, at);
        if let Some(s) = self.stream_mut(id) {
            s.handle = Some(h);
            s.paused_at = 0;
        }
    }

    /// : the sample is paused: the slot it points at holds a source (the 3D slot
    /// first) and either is kept, or the handle isn't playing and stands at 0 (or at the
    /// sample's, a field nothing in the sound engine writes: the heap's leftovers, never a
    /// position in practice).
    pub fn sample_is_paused(&self, id: SourceId) -> bool {
        let Some(s) = self.sample(id) else { return false };
        let slot = match (s.slot_3d, s.slot_2d) {
            (Some(k), _) if self.slot(true, k).source.is_some() => Some((true, k)),
            (_, Some(k)) if self.slot(false, k).source.is_some() => Some((false, k)),
            _ => None,
        };
        let Some((d, k)) = slot else { return false };
        if s.paused_at != 0 {
            return true;
        }
        let at = self.handle_position(&self.slot(d, k).handle);
        !self.sample_playing(id) && at == 0
    }

    /// CExoSoundSourceInternal::Pause: a playing sample's handle (the 3D slot's first)
    /// asked its position and stopped (AIL_stop_sample).
    pub fn sample_pause(&mut self, id: SourceId) {
        if !self.sample_playing(id) {
            return;
        }
        let Some((d, k)) = self.sample(id).and_then(|s| s.slot()) else { return };
        let at = self.slot_hold(d, k);
        if let Some(s) = self.sample_mut(id) {
            s.paused_at = at;
        }
    }

    pub fn sample_resume(&mut self, id: SourceId) {
        if !self.sample_is_paused(id) {
            return;
        }
        let Some(s) = self.sample(id) else { return };
        match (s.slot_3d, s.slot_2d) {
            (Some(k), _) => self.setup_3d(id, k),
            (None, Some(k)) => self.setup_2d(id, k),
            _ => {}
        }
        if let Some(s) = self.sample_mut(id) {
            s.paused_at = 0;
        }
    }

    /// : the fade-out pause starts (once): set, a 500 ms fade down from now.
    fn fade_sliders_down(&mut self) {
        if !self.pause.fading {
            self.pause.fade_up = 0;
            self.pause.fading = true;
            self.pause.fade_down = SLIDER_FADE_MS;
            self.pause.fade_start = high_res_low_ms(self.now_ms);
        }
    }

    fn fade_sliders_up(&mut self) {
        if self.pause.fading {
            self.pause.fade_down = 0;
            self.pause.fading = false;
            self.pause.fade_up = SLIDER_FADE_MS;
            self.pause.fade_start = high_res_low_ms(self.now_ms);
        }
    }

    /// Render's slider fades: the elapsed share f (0..1) of the fade; down, the live sliders are
    /// the stored ones less f of them, up, f of them (voice, effects, music in that order), and
    /// every playing source's level is set again from them. A finished fade
    /// down stops the streams that were fading out.
    pub(crate) fn render_pause_fades(&mut self, now: u32) {
        for down in [true, false] {
            let length = if down { self.pause.fade_down } else { self.pause.fade_up };
            if length == 0 {
                continue;
            }
            let elapsed = now.wrapping_sub(self.pause.fade_start);
            if elapsed == 0 {
                continue;
            }
            let share = elapsed as f64 / length as f64;
            let f = share.clamp(0.0, 1.0) as f32;
            let stored = self.sliders;
            let fade = |x: f32| -> f32 { if down { (x as f64 - f as f64 * x as f64) as f32 } else { (f as f64 * x as f64) as f32 } };
            self.live.voice = fade(stored.voice);
            self.live.effects = fade(stored.effects);
            self.live.music = fade(stored.music);
            self.reapply_volumes(true);
            if f == 1.0 {
                self.pause.fade_start = 0;
                if down {
                    self.pause.fade_down = 0;
                    for id in self.playing_streams.clone() {
                        if self.stream(id).is_some_and(|s| s.fade_ms != 0) {
                            self.stream_stop(id);
                        }
                    }
                } else {
                    self.pause.fade_up = 0;
                }
            }
        }
    }

    /// : every playing stream's and sample's level set again (scale 1.0), from the
    /// live sliders with `live` (the volumes not stored), else from the stored ones.
    pub fn reapply_volumes(&mut self, live: bool) {
        for id in self.playing_streams.clone() {
            let Some(s) = self.stream(id) else { continue };
            let v = s.volume;
            self.stream_apply_volume(id, v, !live, live, 1.0);
        }
        for id in self.playing_samples.clone() {
            let Some(s) = self.sample(id) else { continue };
            let v = s.volume;
            self.sample_apply_volume(id, v, !live, live, 1.0);
        }
    }

    /// : the music duck at 0.2
    /// (0x3e4ccccd) and the levels set again.
    pub fn duck_music(&mut self) {
        self.duck = f32::from_bits(0x3e4c_cccd);
        self.reapply_volumes(false);
    }

    pub fn unduck_music(&mut self) {
        self.duck = 1.0;
        self.reapply_volumes(false);
    }

    /// -> : the music slider (clamped 0..1) stored and live; with
    /// `set_group` group 2's volume becomes round(v * 127) (clamped 0..127); the levels set again.
    pub fn set_music_volume(&mut self, v: f32, set_group: bool) {
        let v = clamp_slider(v, 0.0, 0.0);
        self.sliders.music = v;
        self.live.music = v;
        if set_group {
            // v * 127.0 as a double, clamped to 0..127 (`test ah, 5; jp` and `test ah, 0x41; jne`: a NaN passes both)
            // then `fistp` under `or 0xc00`: truncated.
            let x = v as f64 * 127.0;
            let low = if x < 0.0 { 0.0 } else { x };
            let x = if low > 127.0 { 127.0 } else if x < 0.0 { 0.0 } else { x };
            let volume = x as i32 as u8;
            let row = crate::levels::PriorityGroups::row_of(group::STREAMS_MUSIC, self.groups.rows.len());
            if let Some(r) = self.groups.rows.get_mut(row) {
                r.volume = volume;
            }
        }
        self.reapply_volumes(false);
    }

    pub fn set_effects_volume(&mut self, v: f32) {
        let v = clamp_slider(v, 0.0, 0.0);
        self.sliders.effects = v;
        self.live.effects = v;
        self.reapply_volumes(false);
    }

    pub fn set_voice_volume(&mut self, v: f32) {
        let low = 0.01f32;
        let v = clamp_slider(v, low, low);
        self.sliders.voice = v;
        self.live.voice = v;
        self.reapply_volumes(false);
    }

    pub fn set_2d3d_bias(&mut self, v: f32) {
        let capped = if 1.9f32 <= v { 1.9f32 } else { v };
        self.sliders.bias = if 0.1f32 <= capped { capped } else { 0.1 };
    }

    /// : a slider, stored or live.
    pub fn slider(&self, kind: Slider, live: bool) -> f32 {
        if live { self.live.get(kind) } else { self.sliders.get(kind) }
    }
}

#[cfg(test)]
mod pause_stack_tests {
    use super::*;
    use crate::levels::{PriorityGroups, Sliders};
    use crate::system::{Backend, Clip, VoiceId, VoiceStart};
    use tsl_formats::ResType;

    #[derive(Default)]
    struct DummyBackend(u64);

    impl Backend for DummyBackend {
        fn sample(&mut self, name: &str) -> Option<Clip> {
            Some(Clip { name: name.to_string(), rate: 44100, channels: 1, length_ms: 400, pcm: None })
        }
        fn stream(&mut self, _: crate::files::Stream, _: &str, _: ResType) -> Option<Clip> {
            None
        }
        fn start(&mut self, _: &Clip, _: VoiceStart) -> VoiceId {
            self.0 += 1;
            self.0
        }
        fn update(&mut self, _: VoiceId, _: (f32, f32), _: u32) {}
        fn stop(&mut self, _: VoiceId) {}
        fn finished(&self, _: VoiceId, _: u32) -> bool {
            false
        }
    }

    fn sync_audio_pause(sys: &mut SoundSystem, cur: &mut i32, want: i32) {
        if want != *cur {
            if *cur != 0 {
                sys.pause_request(kind::END, false);
            }
            if want != 0 {
                sys.pause_request(want, false);
            }
            *cur = want;
        }
    }

    #[test]
    fn balanced_pause_transitions_never_leak_stack_or_mute_combat_sfx() {
        let mut sys = SoundSystem::new(Box::new(DummyBackend::default()), PriorityGroups::default(), Sliders::default());
        let mut cur = 0;

        // Exercise 0 -> 2 -> 4 -> 2 -> 0 (combat/space pause -> Escape menu -> close menu -> unpause)
        // and 0 -> 2 -> 4 -> 0 (paused -> menu -> direct resume).
        for &want in &[kind::COMBAT, kind::MENU, kind::COMBAT, kind::END, kind::COMBAT, kind::MENU, kind::END] {
            sync_audio_pause(&mut sys, &mut cur, want);
        }
        assert_eq!(sys.pause.index, 0);
        assert_eq!(sys.pause.top(), kind::END);
        assert!(!sys.paused, "pause stack must unwind cleanly back to unpaused");

        // Group 15 combat sample (blaster shot / melee swing) must play unpaused.
        let shot = sys.new_sample_named("cb_sh_blast1");
        sys.sample_set_group(shot, 15);
        sys.sample_play(shot, false);
        assert!(!sys.sample_is_paused(shot), "combat SFX must not be muted after menu/pause cycles");
    }
}
