//! CExoSound: sample and stream sources, the priority groups, the listener, and the per-frame
//! Render that keeps them playing, culled, faded and paused., "The sound engine".
//!
//! A **sample source** is CExoSoundSourceInternal (0xa8 bytes): a WAV resource played on a Miles
//! sample handle the engine lends it from one of its two voice pools. A **stream source** is
//! CExoStreamingSoundSourceInternal: a file played as a Miles stream (music, ambience, looping
//! sound objects). What actually makes sound is the `Backend` (the mixer, or a test double that
//! only keeps time); each Backend call stands for the Miles calls the engine makes at that point

use std::sync::Arc;

use tsl_formats::ResType;

use crate::decode::Pcm;
use crate::files::Stream;
use crate::levels::{self, Listener, PriorityGroup, PriorityGroups, Slider, Sliders, group};
use crate::occlusion::{LIST_SAMPLES, LIST_STREAMS, Obstruction, OcclusionState, Occluder};
use crate::pause::PauseState;
use crate::rand::{CrtRand, ExoRand};
use crate::setters;

pub type SourceId = usize;
pub type VoiceId = u64;

/// A loaded sound: its format, the length Play reports, and (for the mixer) its samples.
#[derive(Clone, Debug)]
pub struct Clip {
    /// The resref (for logs).
    pub name: String,
    pub rate: u32,
    pub channels: u16,
    pub length_ms: u32,
    pub pcm: Option<Arc<Pcm>>,
}

/// How a voice starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceStart {
    pub looping: bool,
    /// Playback rate (Hz): the clip's, or the pitch/fixed variance's.
    pub rate: u32,
    pub gains: (f32, f32),
}

/// What plays the sound.
pub trait Backend {
    /// A sample resource (CResWave): None when it isn't found or can't be read.
    fn sample(&mut self, name: &str) -> Option<Clip>;
    /// A stream file (Play's name, AIL_open_stream): None when it can't be opened.
    fn stream(&mut self, folder: Stream, name: &str, restype: ResType) -> Option<Clip>;
    fn start(&mut self, clip: &Clip, start: VoiceStart) -> VoiceId;
    fn update(&mut self, voice: VoiceId, gains: (f32, f32), rate: u32);
    fn stop(&mut self, voice: VoiceId);
    /// Whether the voice has played to its end (a looping one never does) by `now_ms`.
    fn finished(&self, voice: VoiceId, now_ms: u32) -> bool;
    /// The voice holds where it is (AIL_pause_stream(1) then AIL_stream_position for a stream,
    /// AIL_sample_position then AIL_stop_sample for a sample): its position, which `resume`
    /// takes back. A held voice never reports itself finished.
    fn pause(&mut self, _voice: VoiceId) -> u32 {
        0
    }
    /// The voice goes on from `position` (AIL_set_stream_position + AIL_pause_stream(0); a
    /// sample's voice set up again with AIL_set_sample_position and AIL_resume_sample).
    fn resume(&mut self, _voice: VoiceId, _position: u32) {}
    /// AIL_set_sample_obstruction: 0 clear.. 1 behind walls. Miles filters the
    /// sample.
    fn obstruction(&mut self, _voice: VoiceId, _amount: f32) {}
    /// AIL_sample_position without holding the voice ( asks it of a voice that isn't
    /// playing). None: the backend can't tell, and the engine takes a voice that has ended as being
    /// at its clip's end, any other at 0.
    fn position(&self, _voice: VoiceId, _now_ms: u32) -> Option<u32> {
        None
    }
    /// AIL_set_stream_loop_count / AIL_set_sample_loop_count on a voice that already sounds
    /// : it loops, or ends at the end of the pass it is in.
    fn set_looping(&mut self, _voice: VoiceId, _looping: bool) {}
}

/// Where a source is, for callers and tests: a sample's list byte (1 the playing list, 2
/// the non-playing looping list Render restarts from, 3 the delayed one-shots) or a stream's
/// lists, with the voice its handle plays when it is on the playing list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    /// On the playing list, with the voice its handle has.
    Playing(VoiceId),
    /// Looping, out of range or crowded out: Render starts it again when it can.
    Waiting,
    /// A one-shot waiting for its delay (SetOneShotDelay).
    Delayed,
}

/// The levels Miles was last given for a handle (the last call wins: AIL_set_sample_volume_levels
/// and AIL_set_sample_volume_pan both set the channels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Levels {
    #[default]
    None,
    /// AIL_set_sample_volume_levels(left, right).
    Stereo(f32, f32),
    /// AIL_set_sample_volume_pan(volume, pan): on a 3D sample's handle Miles' own 3D places it
    /// on a stream's it is the game's panner's pan.
    Panned(f32, f32),
}

/// What Miles holds on one handle: a voice pool slot's sample handle (+4) or a stream's handle.
/// The sound set on it (AIL_set_sample_file / the opened file) and the Backend's voice for it;
/// `held` after AIL_stop_sample (or a stream's AIL_pause_stream(1) then AIL_stream_position) of a
/// sounding voice, resumable at `held_at`; `dead` once it was stopped for good (AIL_end_sample, a
/// stream's Stop: SMP_STOPPED, a stream's Resume starts it again); `done` once it played to its
/// end and something was done to it (a stop, a pause, a loop count: SMP_DONE stays, and only a new
/// start sounds again).
#[derive(Clone, Debug, Default)]
pub struct Handle {
    pub clip: Option<Clip>,
    pub voice: Option<VoiceId>,
    pub held: bool,
    pub held_at: u32,
    pub dead: bool,
    pub done: bool,
    /// The loop count as last set (0: loops).
    pub looping: bool,
    /// AIL_set_sample_playback_rate's rate (a stream's: its clip's).
    pub rate: u32,
    pub levels: Levels,
    /// Miles' 3D: AIL_set_sample_3D_position (as the game has it, z not negated) and
    /// AIL_set_sample_3D_distances (min, max). Only a 3D pool handle's are read.
    pub position: [f32; 3],
    pub distances: (f32, f32),
    /// A 3D pool handle (Miles places its sound itself).
    pub three_d: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub source: Option<SourceId>,
    pub reserved: bool,
    pub handle: Handle,
}

/// CExoSoundSourceInternal.
#[derive(Clone, Debug)]
pub struct SampleSource {
    pub resref: String,
    /// : the volume SetVolume last stored (0..127).
    pub volume: u8,
    pub group: u8,
    pub group_volume: u8,
    pub three_d: bool,
    pub looping: bool,
    pub position: [f32; 3],
    pub min_distance: f32,
    pub max_distance: f32,
    pub pitch_variance: f32,
    pub fixed_variance: f32,
    pub rate: u32,
    pub pitch_rate: u32,
    pub fixed_rate: u32,
    /// : the length Play computed, 0 until it loads.
    pub length_ms: u32,
    /// : 0 on no list, 1 the playing list, 2 the non-playing looping list, 3 the delayed one-shots.
    pub list: u8,
    /// : the 2D and 3D pool slots it was set up on (the slot may have been given to
    /// another source since: its +0 says).
    pub slot_2d: Option<usize>,
    pub slot_3d: Option<usize>,
    pub demanded: bool,
    /// A fire-and-forget source (PlayOneShotSound): dropped when it ends.
    pub one_shot: bool,
    /// : a fire-and-forget source Play couldn't start, deleted by its caller.
    pub delete: bool,
    pub delay_ms: u32,
    pub delay_start: u32,
    /// : where Pause left it (Resume starts from there).
    pub paused_at: u32,
    pub obstruction: Obstruction,
    clip: Option<Clip>,
}

impl SampleSource {
    /// CExoSoundSourceInternal::CExoSoundSourceInternal: group 23, volume 127
    /// distances 10 and 20.
    fn new(groups: &PriorityGroups) -> SampleSource {
        SampleSource {
            resref: String::new(),
            volume: 0x7f,
            group: group::DEFAULT,
            group_volume: groups.get(group::DEFAULT).volume,
            three_d: false,
            looping: false,
            position: [0.0; 3],
            min_distance: 10.0,
            max_distance: 20.0,
            pitch_variance: 0.0,
            fixed_variance: 0.0,
            rate: 0,
            pitch_rate: 0,
            fixed_rate: 0,
            length_ms: 0,
            list: 0,
            slot_2d: None,
            slot_3d: None,
            demanded: false,
            one_shot: false,
            delete: false,
            delay_ms: 0,
            delay_start: 0,
            paused_at: 0,
            obstruction: Obstruction::default(),
            clip: None,
        }
    }

    /// The rate the voice plays at: the pitch-varied one, else the
    /// fixed-varied one, else the file's.
    pub fn playback_rate(&self) -> u32 {
        if self.pitch_variance != 0.0 {
            self.pitch_rate
        } else if self.fixed_variance != 0.0 {
            self.fixed_rate
        } else {
            self.rate
        }
    }

    /// The slot it points at, the 3D one first: (3D, index).
    pub fn slot(&self) -> Option<(bool, usize)> {
        self.slot_3d.map(|k| (true, k)).or(self.slot_2d.map(|k| (false, k)))
    }
}

/// CExoStreamingSoundSourceInternal.
#[derive(Clone, Debug)]
pub struct StreamSource {
    pub folder: Stream,
    /// : the resref Play was last given (lowercased).
    pub name: String,
    pub restype: ResType,
    /// (0..127).
    pub volume: u8,
    pub group: u8,
    pub group_volume: u8,
    pub looping: bool,
    pub positional: bool,
    pub position: [f32; 3],
    pub min_distance: f32,
    pub max_distance: f32,
    pub fade_ms: u32,
    pub fade_start: u32,
    /// The length the last Play reported (AIL_stream_ms_position's total).
    pub length_ms: u32,
    /// : where a pause left it.
    pub paused_at: u32,
    pub keep_unfocused: bool,
    /// : SetReverbEnabled and its "changed" flag, which the panner
    /// clears when it sends the reverb.
    pub reverb: u32,
    pub reverb_changed: bool,
    pub level: f32,
    /// : on the playing list (its node).
    pub on_list: bool,
    /// +4: the constructor's argument (CExoStreamingSoundSource(1): the ambient music and ambience, the dialogue's
    /// voice, the stinger, the bark bubble, the load music): its file is opened whatever says and
    /// isn't counted there.
    pub reserved: bool,
    pub obstruction: Obstruction,
    /// +0: the open file (InitializeSource's AIL_open_stream) and what Miles holds on it.
    pub handle: Option<Handle>,
    /// The volume a level was last set from without storing it.
    fading_volume: Option<u8>,
}

impl StreamSource {
    fn new(groups: &PriorityGroups) -> StreamSource {
        let g = groups.get(group::STREAMS_MUSIC);
        StreamSource {
            folder: Stream::Sounds,
            name: String::new(),
            restype: crate::files::WAV,
            volume: 0x7f,
            group: group::STREAMS_MUSIC,
            group_volume: g.volume,
            looping: false,
            positional: false,
            position: [0.0; 3],
            min_distance: 0.0,
            max_distance: 0.0,
            fade_ms: 0,
            fade_start: 0,
            length_ms: 0,
            paused_at: 0,
            keep_unfocused: false,
            reverb: 1,
            reverb_changed: true,
            level: -1.0,
            on_list: false,
            reserved: false,
            obstruction: Obstruction::default(),
            handle: None,
            fading_volume: None,
        }
    }

    /// The voice its handle plays (None with no file open or nothing started on it).
    pub fn voice(&self) -> Option<VoiceId> {
        self.handle.as_ref()?.voice
    }
}

/// A listener call Miles was given (AIL_set_listener_3D_position, AIL_set_listener_3D_orientation), the z values
/// negated as sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListenerCall {
    Position([f32; 3]),
    Orientation([f32; 6]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AmbientScale {
    current: f32,
    start: f32,
    last_desired: f32,
    desired: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OneShot<'a> {
    pub name: &'a str,
    pub group: u8,
    /// Set: Play3DOneShotSound at this position.
    pub position: Option<[f32; 3]>,
    /// 0: the source's 127 is kept.
    pub volume: u8,
    /// ms; 0 plays at once.
    pub delay_ms: u32,
    pub fixed_variance: f32,
    pub pitch_variance: f32,
}

impl<'a> OneShot<'a> {
    pub fn new(name: &'a str, group: u8) -> OneShot<'a> {
        OneShot { name, group, position: None, volume: 0, delay_ms: 0, fixed_variance: 0.0, pitch_variance: 0.0 }
    }
}

/// CExoSoundInternal.
pub struct SoundSystem {
    pub backend: Box<dyn Backend>,
    pub groups: PriorityGroups,
    pub sliders: Sliders,
    /// The live sliders: the stored ones except while the fade-out pause
    /// (kind 1) moves them; a level set with the "don't store" flag reads these.
    pub live: Sliders,
    /// : the music duck factor (0.2 while a conversation exists, 1.0 otherwise), on music
    /// and the looping ambience groups 4 and 5.
    pub duck: f32,
    pub listener: Listener,
    pub listener_sent: crate::engine_tail::ListenerState,
    pub listener_calls: Option<Vec<ListenerCall>>,
    /// The C runtime's rand, shared by everything the sound code draws.
    pub rand: CrtRand,
    /// CExoRandInternal, for the sound objects' interval variation.
    pub exo: ExoRand,
    /// The timer, ms.
    pub now_ms: u32,
    /// The client's pause timer as the music's wait reads it, when the host has one
    /// (its snapshot kept current each frame); None: a running timer whose snapshot is `now_ms` (`pause_timer`).
    pub world_timer: Option<crate::battle_clock::WorldTimer>,
    /// The room's EnvAudio: stored, never sent to Miles in this
    /// build (no room-type or return value call is imported).
    pub environment: i32,
    pub room_type: u8,
    /// The pause requests.
    pub pause: PauseState,
    /// : a pause of kinds 2-4 (or the unfocused window) is on.
    pub paused: bool,
    pub evil_ending_pauses: bool,
    /// What OcclusionRender and the 3D voice start ask the obstruction of (GetObstructionFactor's
    /// stand-in); None: nothing obstructs, as when the server has no area.
    pub occluder: Option<Box<dyn Occluder>>,
    /// The high-resolution timer OcclusionRender measures its budget with (None: `now_ms`, so the
    /// budget is never spent).
    pub timer: Option<Box<dyn FnMut() -> u32>>,
    pub occlusion: OcclusionState,
    /// : Play3DOneShotSound's one shared stream for the creature (C_, P_, N_) sounds.
    pub creature_stream: Option<SourceId>,
    pub(crate) samples: Vec<Option<SampleSource>>,
    pub(crate) streams: Vec<Option<StreamSource>>,
    /// The lists, newest first (every Add is AddHead).
    pub(crate) playing_samples: Vec<SourceId>,
    pub(crate) playing_streams: Vec<SourceId>,
    pub(crate) waiting_samples: Vec<SourceId>,
    pub(crate) waiting_streams: Vec<SourceId>,
    pub(crate) delayed: Vec<SourceId>,
    pub(crate) orphans: Vec<SourceId>,
    ambient: AmbientScale,
    /// The 2D and 3D Miles sample voices ("Number 2D Voices", "Number 3D Voices"), as
    /// CExoSoundInternal::Initialize takes them: is the 2D count clamped to 24..64 (its
    /// lower half the 2D pool, its upper half the stream budget), the 3D one
    /// clamped to 16..64.
    pub voices_2d: usize,
    pub voices_3d: usize,
    /// The pools (64 slots each, as Initialize allocates them).
    pub(crate) pool_2d: Vec<Slot>,
    pub(crate) pool_3d: Vec<Slot>,
    /// Each priority group record's +5: the sources of the group added to a playing list and not
    /// yet taken off (counted for the group the source has at that moment, a byte).
    pub(crate) group_playing: Vec<u8>,
    /// The streams opened (by a source whose +4 is 0, not `reserved`) and not closed: is
    /// ` / 2 - 8` less these, and InitializeSource opens nothing for such a source while it is not above 0.
    pub(crate) open_streams: i32,
    last_render_ms: u32,
}

/// The sound's resref as the engine compares it (CResRef: lowercase).
fn lower(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// The pool slots Initialize allocates (0x400 bytes, 16 a slot).
const POOL_SLOTS: usize = 64;

impl SoundSystem {
    /// The pause timer the music's wait reads: the host's, else a running one at `now_ms` milliseconds.
    pub fn pause_timer(&self) -> crate::battle_clock::WorldTimer {
        self.world_timer.unwrap_or(crate::battle_clock::WorldTimer { snapshot_us: u64::from(self.now_ms) * 1000, ..Default::default() })
    }

    pub fn new(backend: Box<dyn Backend>, groups: PriorityGroups, sliders: Sliders) -> SoundSystem {
        let records = groups.rows.len().max(group::DEFAULT as usize + 1);
        SoundSystem {
            backend,
            groups,
            sliders,
            live: sliders,
            duck: 1.0,
            listener: Listener::default(),
            listener_sent: crate::engine_tail::ListenerState::default(),
            listener_calls: None,
            rand: CrtRand::default(),
            exo: ExoRand::default(),
            now_ms: 0,
            world_timer: None,
            environment: 0,
            room_type: 0,
            pause: PauseState::default(),
            paused: false,
            evil_ending_pauses: false,
            occluder: None,
            timer: None,
            occlusion: OcclusionState::default(),
            creature_stream: None,
            samples: Vec::new(),
            streams: Vec::new(),
            playing_samples: Vec::new(),
            playing_streams: Vec::new(),
            waiting_samples: Vec::new(),
            waiting_streams: Vec::new(),
            delayed: Vec::new(),
            orphans: Vec::new(),
            ambient: AmbientScale { current: 1.0, start: 1.0, last_desired: 1.0, desired: 1.0 },
            voices_2d: 32,
            voices_3d: 32,
            pool_2d: vec![Slot::default(); POOL_SLOTS],
            pool_3d: (0..POOL_SLOTS).map(|_| Slot { handle: Handle { three_d: true, ..Handle::default() }, ..Slot::default() }).collect(),
            group_playing: vec![0; records],
            open_streams: 0,
            last_render_ms: 0,
        }
    }

    /// CExoSound::SetListenerOrientation then (the position), as
    /// CClientExoAppInternal::UpdateSoundEngine calls them: the listener stored, and what changed sent.
    pub fn set_listener(&mut self, l: Listener) {
        self.listener = l;
        if let Some(o) = self.listener_sent.set_orientation(l.forward, l.up) {
            self.log_listener(ListenerCall::Orientation(o));
        }
        if let Some(p) = self.listener_sent.set_position(l.position) {
            self.log_listener(ListenerCall::Position(p));
        }
    }

    fn log_listener(&mut self, call: ListenerCall) {
        if let Some(log) = self.listener_calls.as_mut() {
            log.push(call);
        }
    }

    /// The time the engine was made: its constructor reads the high-resolution timer into
    /// which Render's first frame measures from.
    pub fn set_created_at(&mut self, now_ms: u32) {
        self.now_ms = now_ms;
        self.last_render_ms = now_ms;
    }

    // ---- the pools and the group records ----

    /// as Initialize stores it: the 2D voices, at most 64 and at least 24.
    fn count_2d(&self) -> usize {
        self.voices_2d.clamp(24, 64)
    }

    /// : the 3D voices, at most 64 and at least 16.
    fn count_3d(&self) -> usize {
        self.voices_3d.clamp(16, 64)
    }

    fn record(&self, g: u8) -> PriorityGroup {
        self.groups.get(g)
    }

    fn record_index(&self, g: u8) -> usize {
        PriorityGroups::row_of(g, self.groups.rows.len())
    }

    /// 's +5: the group's sources on the playing lists, as counted.
    pub fn group_playing(&self, g: u8) -> u8 {
        self.group_playing.get(self.record_index(g)).copied().unwrap_or(0)
    }

    fn count_group(&mut self, g: u8, up: bool) {
        let i = self.record_index(g);
        if let Some(c) = self.group_playing.get_mut(i) {
            *c = if up { c.wrapping_add(1) } else { c.wrapping_sub(1) };
        }
    }

    pub fn slot(&self, three_d: bool, k: usize) -> &Slot {
        if three_d { &self.pool_3d[k] } else { &self.pool_2d[k] }
    }

    fn slot_mut(&mut self, three_d: bool, k: usize) -> &mut Slot {
        if three_d { &mut self.pool_3d[k] } else { &mut self.pool_2d[k] }
    }

    // ---- what Miles holds on a handle ----

    /// The gains the Backend plays a handle's levels at: a 3D pool handle's volume through
    /// tsl-audio's stand-in for Miles' 3D (distance and pan at the listener), a stream's panned
    /// volume through `pan_gains`.
    fn handle_gains(&self, h: &Handle) -> (f32, f32) {
        match h.levels {
            Levels::None => (0.0, 0.0),
            Levels::Stereo(l, r) => (l, r),
            Levels::Panned(volume, _) if h.three_d => {
                let d = levels::distance(self.listener.position, h.position);
                let (pan, _) = levels::stream_pan(&self.listener, h.position);
                levels::pan_gains(volume * levels::miles_3d_gain(d, h.distances.0, h.distances.1), pan)
            }
            Levels::Panned(volume, pan) => levels::pan_gains(volume, pan),
        }
    }

    /// SMP_PLAYING: a voice that is neither held nor stopped nor at its end.
    fn handle_playing(&self, h: &Handle) -> bool {
        h.voice.is_some_and(|v| !h.held && !h.dead && !h.done && !self.backend.finished(v, self.now_ms))
    }

    /// SMP_DONE: a voice that played to its end.
    fn handle_done(&self, h: &Handle) -> bool {
        h.voice.is_some_and(|v| !h.held && !h.dead && (h.done || self.backend.finished(v, self.now_ms)))
    }

    /// Still to be heard, now or after a resume: a held voice or one playing.
    fn handle_sounding(&self, h: &Handle) -> bool {
        h.voice.is_some_and(|v| !h.dead && !h.done && (h.held || !self.backend.finished(v, self.now_ms)))
    }

    /// A voice that played to its end (and isn't held) stays SMP_DONE from now on, its Backend voice let go:
    /// whether it was one.
    fn handle_freeze_done(&mut self, h: &mut Handle) -> bool {
        let Some(v) = h.voice else { return false };
        if h.held || h.dead || !(h.done || self.backend.finished(v, self.now_ms)) {
            return false;
        }
        if !h.done {
            h.held_at = self.handle_position(h);
            self.backend.stop(v);
            h.done = true;
        }
        true
    }

    /// AIL_sample_position: where the handle's sound is.
    pub(crate) fn handle_position(&self, h: &Handle) -> u32 {
        let Some(v) = h.voice else { return 0 };
        if h.held || h.dead || h.done {
            return h.held_at;
        }
        let finished = self.backend.finished(v, self.now_ms);
        self.backend.position(v, self.now_ms).unwrap_or(if finished { h.clip.as_ref().map_or(0, |c| c.length_ms) } else { 0 })
    }

    /// AIL_stop_sample (a stream's AIL_pause_stream(1)): a sounding voice holds where it is, one
    /// that had ended is dead. Returns the position.
    pub(crate) fn handle_hold(&mut self, h: &mut Handle) -> u32 {
        let Some(v) = h.voice else { return 0 };
        if h.dead || self.handle_freeze_done(h) {
            return h.held_at;
        }
        let at = self.backend.pause(v);
        h.held = true;
        h.held_at = at;
        at
    }

    /// A pool slot's handle held (Pause's AIL_sample_position and AIL_stop_sample): the position.
    pub(crate) fn slot_hold(&mut self, three_d: bool, k: usize) -> u32 {
        let mut h = std::mem::take(&mut self.slot_mut(three_d, k).handle);
        let at = self.handle_hold(&mut h);
        self.slot_mut(three_d, k).handle = h;
        at
    }

    /// A stream's AIL_set_stream_loop_count, AIL_set_stream_position(`at`) and AIL_pause_stream(0)
    /// (Resume): a paused voice goes on from `at`, a stopped one (or one never started) starts
    /// again, one that played to its end stays ended.
    pub(crate) fn handle_unpause(&mut self, h: &mut Handle, at: u32) {
        match h.voice {
            Some(v) if h.held && !h.dead => {
                self.backend.set_looping(v, h.looping);
                self.backend.resume(v, at);
                h.held = false;
            }
            Some(_) if !h.dead => {
                // At its end (Resume isn't asked of one playing): SMP_DONE stays.
                self.handle_freeze_done(h);
            }
            _ => self.handle_go(h, false),
        }
    }

    /// AIL_end_sample (a stream's Stop, its close): the sound is over.
    fn handle_end(&mut self, h: &mut Handle) {
        let Some(v) = h.voice else { return };
        if h.dead || self.handle_freeze_done(h) {
            return;
        }
        h.held_at = self.handle_position(h);
        self.backend.stop(v);
        h.dead = true;
        h.held = false;
    }

    /// The levels Miles is given for a handle; a voice on it takes them at once.
    fn handle_levels(&mut self, h: &mut Handle, levels: Levels) {
        h.levels = levels;
        if let Some(v) = h.voice
            && !h.dead
            && !h.done
        {
            let gains = self.handle_gains(h);
            self.backend.update(v, gains, h.rate);
        }
    }

    /// A new sound on the handle (AIL_set_sample_file, a stream's AIL_start_stream after its
    /// open): a sounding one it replaces stops.
    fn handle_load(&mut self, h: &mut Handle, clip: Clip) {
        if let Some(v) = h.voice.take()
            && !h.dead
        {
            self.backend.stop(v);
        }
        h.clip = Some(clip);
        h.held = false;
        h.dead = false;
        h.done = false;
        h.held_at = 0;
    }

    /// AIL_resume_sample after the handle was set up for `clip` from `at`: the held sound of that
    /// name goes on from there (Backend::resume), anything else starts (the sounding one it replaces
    /// stopped first). `before` runs between the set-up and the start or resume (a 3D voice's
    /// obstruction: before a resumed voice goes on, after a new one starts). Returns whether it was a resume.
    fn handle_setup(&mut self, h: &mut Handle, clip: &Clip, at: u32) -> bool {
        let resumed = h.held && !h.dead && !h.done && h.voice.is_some() && h.clip.as_ref().is_some_and(|c| c.name == clip.name);
        if !resumed {
            self.handle_load(h, clip.clone());
            h.held_at = at;
        } else {
            h.held_at = at;
        }
        resumed
    }

    /// The AIL_resume_sample of a set-up handle (see `handle_setup`).
    fn handle_go(&mut self, h: &mut Handle, resumed: bool) {
        if resumed {
            if let Some(v) = h.voice {
                self.backend.set_looping(v, h.looping);
                self.backend.resume(v, h.held_at);
            }
            h.held = false;
            return;
        }
        let Some(clip) = h.clip.clone() else { return };
        let gains = self.handle_gains(h);
        if let Some(old) = h.voice.take()
            && !h.dead
            && !h.done
        {
            self.backend.stop(old);
        }
        let v = self.backend.start(&clip, VoiceStart { looping: h.looping, rate: h.rate, gains });
        h.voice = Some(v);
        h.held = false;
        h.dead = false;
        h.done = false;
    }

    // ---- sample sources ----

    pub fn new_sample(&mut self) -> SourceId {
        self.samples.push(Some(SampleSource::new(&self.groups)));
        self.samples.len() - 1
    }

    pub fn sample(&self, id: SourceId) -> Option<&SampleSource> {
        self.samples.get(id)?.as_ref()
    }

    pub(crate) fn sample_mut(&mut self, id: SourceId) -> Option<&mut SampleSource> {
        self.samples.get_mut(id)?.as_mut()
    }

    /// Where a sample is: its list byte, with its slot's voice on the playing list.
    pub fn sample_state(&self, id: SourceId) -> State {
        let Some(s) = self.sample(id) else { return State::Idle };
        match s.list {
            1 => self.sample_voice(id).map_or(State::Idle, State::Playing),
            2 => State::Waiting,
            3 => State::Delayed,
            _ => State::Idle,
        }
    }

    /// The voice of the slot a sample points at (its own or, if another took the slot since, that
    /// one's).
    pub fn sample_voice(&self, id: SourceId) -> Option<VoiceId> {
        let (d, k) = self.sample(id)?.slot()?;
        let h = &self.slot(d, k).handle;
        if h.dead || h.done { None } else { h.voice }
    }

    /// CExoSoundSource::CExoSoundSource(resref): a new source whose resource is `name`
    /// (CResHelper<CResWave,4>::SetResRef, nothing rendered).
    pub fn new_sample_named(&mut self, name: &str) -> SourceId {
        let id = self.new_sample();
        self.sample_resource(id, name);
        id
    }

    /// CResHelper<CResWave,4>::SetResRef: the resource named (PlayOneShotSound's and the constructor's).
    fn sample_resource(&mut self, id: SourceId, name: &str) {
        if let Some(s) = self.sample_mut(id) {
            s.clip = None;
            s.demanded = false;
            s.resref = lower(name);
        }
    }

    /// : the resource demanded (CRes::Demand): whether it is there.
    fn sample_demand(&mut self, id: SourceId) -> bool {
        let Some(s) = self.sample(id) else { return false };
        if s.demanded && s.clip.is_some() {
            return true;
        }
        let name = s.resref.clone();
        let clip = if s.resref.is_empty() { None } else { self.backend.sample(&name) };
        let Some(s) = self.sample_mut(id) else { return false };
        s.demanded = clip.is_some();
        if clip.is_some() {
            s.clip = clip;
        }
        s.demanded
    }

    fn sample_release(&mut self, id: SourceId) {
        if let Some(s) = self.sample_mut(id) {
            s.demanded = false;
        }
    }

    /// CExoSoundSource::SetResRef: Decref (ShutDownSource(0)), the length forgotten (Play reloads), then
    /// **the sound engine rendered** (`call ` at : Render at the time now, before the new resource
    /// is set), then the resource.
    pub fn sample_set_resref(&mut self, id: SourceId, name: &str) {
        self.sample_stop(id);
        if let Some(s) = self.sample_mut(id) {
            s.length_ms = 0;
        }
        let now = self.now_ms;
        self.render(now);
        self.sample_resource(id, name);
    }

    /// CExoSoundSource::SetVolume: clamped to 127, stored (SetVolume(v, 0, 1.0)).
    pub fn sample_set_volume(&mut self, id: SourceId, volume: u8) {
        self.sample_apply_volume(id, volume.min(127), true, false, 1.0);
    }

    /// CExoSoundSourceInternal::SetVolume as its callers use it: the volume stored
    /// with `store` (the flag clear), the level from the stored or (`live`, the flag set) the live
    /// sliders, `scale` on group 4 and a 2D-slotted group 21; sent to the slot it
    /// points at: AIL_set_sample_volume_levels for a 2D sample, AIL_set_sample_volume_pan with
    /// Miles' 3D for a 3D one.
    pub(crate) fn sample_apply_volume(&mut self, id: SourceId, volume: u8, store: bool, live: bool, scale: f32) {
        let Some(s) = self.sample_mut(id) else { return };
        if store {
            s.volume = volume;
        }
        let s = self.sample(id).expect("checked");
        let kind = levels::slider_type(s.group);
        let slider = if live { self.live.get(kind) } else { self.sliders.get(kind) };
        let scaled = s.group == group::LOOPING_AREAWIDE_AMBIENTS || (s.group == group::SINGLE_SHOT_GLOBAL && s.slot_2d.is_some());
        let level = levels::sample_level(volume, if scaled { scale } else { 1.0 }, s.group_volume);
        let bias = self.sliders.bias;
        if !s.three_d {
            let Some(k) = s.slot_2d else { return };
            let v = levels::sample_2d_volume(level, slider, bias);
            let mut h = std::mem::take(&mut self.pool_2d[k].handle);
            self.handle_levels(&mut h, Levels::Stereo(v, v));
            self.pool_2d[k].handle = h;
        } else {
            let Some(k) = s.slot_3d else { return };
            let v = levels::sample_3d_volume(level, slider, bias);
            let mut h = std::mem::take(&mut self.pool_3d[k].handle);
            self.handle_levels(&mut h, Levels::Panned(v, 0.5));
            self.pool_3d[k].handle = h;
        }
    }

    /// CExoSoundSourceInternal::SetPriorityGroup: the group's volume (SetVolume)
    /// playback variance and distances.
    pub fn sample_set_group(&mut self, id: SourceId, group: u8) {
        let g = self.record(group);
        let Some(s) = self.sample_mut(id) else { return };
        s.group = group;
        s.group_volume = g.volume;
        let volume = s.volume;
        self.sample_apply_volume(id, volume, true, false, 1.0);
        self.sample_set_pitch_variance(id, g.playback_variance);
        if let Some(s) = self.sample_mut(id) {
            s.min_distance = g.min_distance;
            s.max_distance = g.max_distance;
        }
    }

    /// CExoSoundSourceInternal::Set3D: only off the playing list and with no slot.
    pub fn sample_set_3d(&mut self, id: SourceId, on: bool) {
        if let Some(s) = self.sample_mut(id)
            && s.list != 1
            && s.slot_3d.is_none()
            && s.slot_2d.is_none()
        {
            s.three_d = on;
        }
    }

    /// CExoSoundSource::SetLooping -> : stored only while the source is on no list.
    pub fn sample_set_looping(&mut self, id: SourceId, on: bool) {
        if let Some(s) = self.sample_mut(id)
            && s.list == 0
        {
            s.looping = on;
        }
    }

    /// CExoSoundSourceInternal::SetPosition: stored; a playing 3D sample's handle is
    /// given it (AIL_set_sample_3D_position).
    pub fn sample_set_position(&mut self, id: SourceId, p: [f32; 3]) {
        let Some(s) = self.sample_mut(id) else { return };
        s.position = p;
        if !s.three_d || !self.sample_playing(id) {
            return;
        }
        let Some(k) = self.sample(id).and_then(|s| s.slot_3d) else { return };
        let mut h = std::mem::take(&mut self.pool_3d[k].handle);
        h.position = p;
        let levels = h.levels;
        self.handle_levels(&mut h, levels);
        self.pool_3d[k].handle = h;
    }

    /// CExoSoundSource::SetDistance: min then max.
    pub fn sample_set_distance(&mut self, id: SourceId, min: f32, max: f32) {
        if let Some(s) = self.sample_mut(id) {
            s.min_distance = min;
            s.max_distance = max;
        }
    }

    /// The handle's rate set (AIL_set_sample_playback_rate) on the slot a sample points at.
    fn sample_send_rate(&mut self, id: SourceId, rate: u32) {
        let Some((d, k)) = self.sample(id).and_then(|s| s.slot()) else { return };
        let mut h = std::mem::take(&mut self.slot_mut(d, k).handle);
        h.rate = rate;
        let levels = h.levels;
        self.handle_levels(&mut h, levels);
        self.slot_mut(d, k).handle = h;
    }

    /// CExoSoundSourceInternal::SetPitchVariance: clamped to 0..1 as the engine tests it
    /// (setters.rs), the fixed variance cleared; Pause, and with a slot the rate drawn
    /// (CalculatePitchVarianceFrequency: rand) and sent, then Resume.
    pub fn sample_set_pitch_variance(&mut self, id: SourceId, v: f32) {
        let Some(s) = self.sample_mut(id) else { return };
        s.pitch_variance = setters::clamp_pitch_variance(v);
        s.fixed_variance = 0.0;
        self.sample_pause(id);
        if self.sample(id).is_some_and(|s| s.slot().is_some()) {
            self.calculate_pitch(id);
            let rate = self.sample(id).map_or(0, |s| s.pitch_rate);
            self.sample_send_rate(id, rate);
        }
        self.sample_resume(id);
    }

    /// CExoSoundSourceInternal::SetFixedVariance: refused outside 0.5..2 (and a NaN)
    /// clears the pitch variance; Pause, with a slot the rate computed and sent, Resume.
    pub fn sample_set_fixed_variance(&mut self, id: SourceId, v: f32) -> bool {
        if !setters::fixed_variance_accepted(v) {
            return false;
        }
        let Some(s) = self.sample_mut(id) else { return false };
        s.fixed_variance = v;
        s.pitch_variance = 0.0;
        self.sample_pause(id);
        if let Some(s) = self.sample_mut(id)
            && s.slot().is_some()
        {
            s.fixed_rate = setters::fixed_variance_frequency(s.rate, v);
            let rate = s.fixed_rate;
            self.sample_send_rate(id, rate);
        }
        self.sample_resume(id);
        true
    }

    /// CExoSoundSourceInternal::CalculatePitchVarianceFrequency: rand % 2
    /// picks lower (by up to half the variance, rand % trunc(rate * 0.5 * v)) or higher (by up
    /// to the variance, rand % trunc(rate * v)); a range of 0 draws no second rand.
    fn calculate_pitch(&mut self, id: SourceId) {
        let Some(s) = self.sample(id) else { return };
        let (rate, v, pitch) = (s.rate, s.pitch_variance, s.pitch_rate);
        let rand = &mut self.rand;
        let pitch = setters::pitch_variance_frequency(rate, v, pitch, || rand.rand());
        if let Some(s) = self.sample_mut(id) {
            s.pitch_rate = pitch;
        }
    }

    /// CExoSoundSourceInternal::GetWithinRangeOfListener: a 2D one always, a 3D one
    /// within its maximum distance.
    pub(crate) fn in_range_sample(&self, s: &SampleSource) -> bool {
        !s.three_d || levels::distance(self.listener.position, s.position) <= s.max_distance
    }

    // ---- the sample lists ----

    fn add_to_playing_list(&mut self, id: SourceId) {
        let Some(s) = self.sample_mut(id) else { return };
        s.list = 1;
        let g = s.group;
        self.playing_samples.insert(0, id);
        self.count_group(g, true);
    }

    /// CExoSoundInternal::RemoveFromPlayingList: the occlusion walk's cursor moves on
    /// when it is this node (to the next sample, else the streams' head, else none); off the
    /// list, 0, the group's +5 less one. Returns the next node's source.
    fn remove_from_playing_list(&mut self, id: SourceId) -> Option<SourceId> {
        let at = self.playing_samples.iter().position(|&p| p == id);
        let next = at.and_then(|i| self.playing_samples.get(i + 1).copied());
        if self.occlusion.list == LIST_SAMPLES && self.occlusion.cursor == Some(id) {
            self.occlusion.cursor = next;
            if next.is_none() {
                self.occlusion.cursor = self.playing_streams.first().copied();
                self.occlusion.list = LIST_STREAMS;
                if self.occlusion.cursor.is_none() {
                    self.occlusion.list = LIST_SAMPLES;
                }
            }
        }
        if let Some(i) = at {
            self.playing_samples.remove(i);
        }
        let Some(s) = self.sample_mut(id) else { return next };
        s.list = 0;
        let g = s.group;
        self.count_group(g, false);
        next
    }

    fn add_to_waiting_samples(&mut self, id: SourceId) {
        if let Some(s) = self.sample_mut(id) {
            s.list = 2;
            self.waiting_samples.insert(0, id);
        }
    }

    /// CExoSoundInternal::RemoveFromNonPlayingLoopingList.
    fn remove_from_waiting_samples(&mut self, id: SourceId) {
        if let Some(i) = self.waiting_samples.iter().position(|&p| p == id) {
            self.waiting_samples.remove(i);
        }
        if let Some(s) = self.sample_mut(id) {
            s.list = 0;
        }
    }

    /// CExoSoundInternal::RemoveFromDelayedOneShotList.
    fn remove_from_delayed(&mut self, id: SourceId) {
        if let Some(i) = self.delayed.iter().position(|&p| p == id) {
            self.delayed.remove(i);
        }
        if let Some(s) = self.sample_mut(id) {
            s.list = 0;
        }
    }

    // ---- the voice pools ----

    fn pick_slot(&mut self, three_d: bool, group: u8) -> Option<usize> {
        use crate::engine_tail::{Op, Pick, pick_slot, steal_ops};
        let count = if three_d { self.count_3d() } else { self.count_2d() / 2 };
        let slots: Vec<crate::engine_tail::Slot> = (0..count)
            .map(|k| {
                let slot = self.slot(three_d, k);
                let source_group = slot.source.map(|id| self.sample(id).map_or(group::DEFAULT, |s| s.group));
                crate::engine_tail::Slot { source_group, reserved: slot.reserved }
            })
            .collect();
        // records: the table's count is the byte; a missing row reads as the entry constructor's.
        let records = (self.groups.rows.len() & 0xff) as u8;
        let priority = |r: u8| Some(self.groups.rows.get(r as usize).copied().unwrap_or_default().priority);
        let k = match pick_slot(&slots, records, group, priority) {
            Pick::None | Pick::Nothing => return None,
            Pick::Free(k) => return Some(k),
            Pick::Steal(k) => k,
        };
        let victim = self.slot(three_d, k).source.expect("a busy slot");
        let Some(v) = self.sample(victim) else { return Some(k) };
        let ops = steal_ops(!v.one_shot, v.looping, self.sample_playing(victim), self.orphans.contains(&victim));
        for op in ops {
            match op {
                Op::ShutDownSource => self.sample_stop(victim),
                Op::Finish => self.add_to_waiting_samples(victim),
                Op::AddHead => self.orphans.insert(0, victim),
                Op::Delete => self.sample_remove(victim),
            }
        }
        Some(k)
    }

    /// : a 2D sample set up on slot `k` and started (or, the slot holding its sound
    /// paused, resumed from ): the slot and the source point at each other, AIL_init_sample
    /// the file, the loop count, the position, the rate, SetVolume
    /// AIL_resume_sample.
    pub(crate) fn setup_2d(&mut self, id: SourceId, k: usize) {
        let Some(s) = self.sample_mut(id) else { return };
        s.slot_2d = Some(k);
        let (clip, looping, at, rate, volume) = (s.clip.clone(), s.looping, s.paused_at, s.playback_rate(), s.volume);
        self.pool_2d[k].source = Some(id);
        let Some(clip) = clip else { return };
        let mut h = std::mem::take(&mut self.pool_2d[k].handle);
        let resumed = self.handle_setup(&mut h, &clip, at);
        h.looping = looping;
        h.rate = rate;
        self.pool_2d[k].handle = h;
        let scale = self.ambient.current;
        self.sample_apply_volume(id, volume, true, false, scale);
        let mut h = std::mem::take(&mut self.pool_2d[k].handle);
        self.handle_go(&mut h, resumed);
        self.pool_2d[k].handle = h;
    }

    pub(crate) fn setup_3d(&mut self, id: SourceId, k: usize) {
        let Some(s) = self.sample_mut(id) else { return };
        s.slot_3d = Some(k);
        let (clip, looping, at, rate, volume, position, min, max) = (s.clip.clone(), s.looping, s.paused_at, s.playback_rate(), s.volume, s.position, s.min_distance, s.max_distance);
        self.pool_3d[k].source = Some(id);
        let Some(clip) = clip else { return };
        let mut h = std::mem::take(&mut self.pool_3d[k].handle);
        let resumed = self.handle_setup(&mut h, &clip, at);
        h.looping = looping;
        self.pool_3d[k].handle = h;
        self.sample_apply_volume(id, volume, true, false, 1.0);
        let mut h = std::mem::take(&mut self.pool_3d[k].handle);
        h.distances = (min, max);
        h.position = position;
        h.rate = rate;
        let levels = h.levels;
        self.handle_levels(&mut h, levels);
        if resumed {
            // The obstruction is set before AIL_resume_sample: on the voice that goes on.
            self.pool_3d[k].handle = h;
            self.start_obstruction(id);
            let mut h = std::mem::take(&mut self.pool_3d[k].handle);
            self.handle_go(&mut h, true);
            self.pool_3d[k].handle = h;
        } else {
            // A new voice: the Backend's start gives the voice the obstruction is set on.
            self.handle_go(&mut h, false);
            self.pool_3d[k].handle = h;
            self.start_obstruction(id);
        }
    }

    /// Play's way out without a voice: the resource released; a looping
    /// source not on a list onto the non-playing looping list; a fire-and-forget
    /// one marked for deletion.
    fn sample_not_started(&mut self, id: SourceId) {
        self.sample_release(id);
        let Some(s) = self.sample(id) else { return };
        if s.looping {
            if s.list == 0 {
                self.add_to_waiting_samples(id);
            }
        } else if s.one_shot
            && let Some(s) = self.sample_mut(id)
        {
            s.delete = true;
        }
    }

    /// CExoSoundSourceInternal::Play. Returns the length (ms) whether or not it
    /// could start. `from_render` is Play(1, 0): a full group isn't interrupted for it.
    pub fn sample_play(&mut self, id: SourceId, from_render: bool) -> u32 {
        let Some(s) = self.sample_mut(id) else { return 0 };
        s.delete = false;
        s.delay_ms = 0;
        s.delay_start = 0;
        s.paused_at = 0;
        let looping = s.looping;
        if let Some((d, k)) = s.slot() {
            // Its slot is set (whoever holds it now): AIL_stop_sample, the loop count, position 0,
            // AIL_resume_sample on that handle.
            let length = s.length_ms;
            let mut h = std::mem::take(&mut self.slot_mut(d, k).handle);
            let sounding = self.handle_sounding(&h);
            self.handle_hold(&mut h);
            h.looping = looping;
            h.held_at = 0;
            self.handle_go(&mut h, sounding);
            self.slot_mut(d, k).handle = h;
            return length;
        }
        if s.length_ms == 0 && !s.demanded {
            if !self.sample_demand(id) {
                if let Some(s) = self.sample_mut(id)
                    && s.one_shot
                {
                    s.delete = true;
                }
                return self.sample(id).map_or(0, |s| s.length_ms);
            }
            let s = self.sample_mut(id).expect("checked");
            let clip = s.clip.clone().expect("demanded");
            s.length_ms = clip.length_ms;
            // A 3D sample must be mono (the resource released, the fire-and-forget mark).
            if s.three_d && clip.channels != 1 {
                let length = s.length_ms;
                self.sample_release(id);
                let s = self.sample_mut(id).expect("checked");
                if s.one_shot {
                    s.delete = true;
                }
                return length;
            }
            s.rate = clip.rate;
            s.pitch_rate = clip.rate;
            if s.pitch_variance != 0.0 {
                self.calculate_pitch(id);
            }
            let s = self.sample_mut(id).expect("checked");
            if s.fixed_variance != 0.0 {
                s.fixed_rate = setters::fixed_variance_frequency(s.rate, s.fixed_variance);
            }
        }
        let s = self.sample(id).expect("checked");
        let length = s.length_ms;
        if !self.in_range_sample(s) {
            self.sample_not_started(id);
            return length;
        }
        // The group's limit (the record's +4 against its +5).
        let (g, group_id, three_d) = (self.record(s.group), s.group, s.three_d);
        if g.max_playing <= self.group_playing(group_id) {
            if from_render || !g.interrupt {
                self.sample_not_started(id);
                return length;
            }
            self.interrupt_sample(group_id);
        }
        // A slot of the pool, then the resource demanded again if it was released.
        let Some(k) = self.pick_slot(three_d, group_id) else {
            self.sample_not_started(id);
            return length;
        };
        if !self.sample(id).is_some_and(|s| s.demanded) && !self.sample_demand(id) {
            if let Some(s) = self.sample_mut(id)
                && s.one_shot
            {
                s.delete = true;
            }
            return length;
        }
        if three_d {
            self.setup_3d(id, k);
        } else {
            self.setup_2d(id, k);
        }
        if self.sample(id).is_some_and(|s| s.list == 2) {
            self.remove_from_waiting_samples(id);
        }
        self.add_to_playing_list(id);
        if self.pause.window_inactive || (self.paused && self.pauseable(group_id)) {
            self.sample_pause(id);
        }
        length
    }

    /// : the group's first sample on the playing list gives way: one of its own is shut
    /// down (a looping one onto the non-playing list); a fire-and-forget one is not stopped: still
    /// playing, it is put on the orphan list (and stays on the playing list), else deleted.
    fn interrupt_sample(&mut self, group_id: u8) {
        let Some(&id) = self.playing_samples.iter().find(|&&p| self.sample(p).is_some_and(|o| o.group == group_id)) else { return };
        let Some(s) = self.sample(id) else { return };
        if !s.one_shot {
            let looping = s.looping;
            self.sample_stop(id);
            if looping {
                self.add_to_waiting_samples(id);
            }
            return;
        }
        if self.sample_playing(id) {
            if !self.orphans.contains(&id) {
                self.orphans.insert(0, id);
            }
        } else if !self.orphans.contains(&id) {
            self.sample_remove(id);
        }
    }

    /// CExoSoundSourceInternal::ShutDownSource: off its list; the slot it
    /// points at (the 3D one first) ended (AIL_end_sample) and freed when it still holds this
    /// source, the pointer cleared; the resource released.
    pub fn sample_stop(&mut self, id: SourceId) {
        let Some(s) = self.sample(id) else { return };
        match s.list {
            1 => {
                self.remove_from_playing_list(id);
            }
            2 => self.remove_from_waiting_samples(id),
            3 => self.remove_from_delayed(id),
            _ => {}
        }
        let s = self.sample(id).expect("checked");
        if let Some((d, k)) = s.slot() {
            if self.slot(d, k).source == Some(id) {
                let mut h = std::mem::take(&mut self.slot_mut(d, k).handle);
                self.handle_end(&mut h);
                let slot = self.slot_mut(d, k);
                slot.handle = h;
                slot.source = None;
            }
            let s = self.sample_mut(id).expect("checked");
            if d {
                s.slot_3d = None;
            } else {
                s.slot_2d = None;
            }
        }
        self.sample_release(id);
        if let Some(s) = self.sample_mut(id) {
            s.list = 0;
        }
    }

    /// CExoSoundSourceInternal::IsPlaying: the handle of the slot it points at (the 3D
    /// one first) is SMP_PLAYING (a paused one's isn't; nor is it once another source's sound
    /// ended on the slot).
    pub fn sample_playing(&self, id: SourceId) -> bool {
        let Some((d, k)) = self.sample(id).and_then(|s| s.slot()) else { return false };
        self.handle_playing(&self.slot(d, k).handle)
    }

    /// The source deleted (its destructor: ShutDownSource; the CResHelper let go).
    pub fn sample_remove(&mut self, id: SourceId) {
        self.sample_stop(id);
        self.orphans.retain(|&p| p != id);
        if let Some(slot) = self.samples.get_mut(id) {
            *slot = None;
        }
    }

    /// PlayOneShotSound / Play3DOneShotSound for a sample in `group` (3D at `position`) with
    /// the group's distances and `pitch_variance` (when not 0); returns its length.
    pub fn play_one_shot(&mut self, name: &str, group: u8, position: Option<[f32; 3]>, pitch_variance: f32) -> u32 {
        self.play_one_shot_with(&OneShot { position, pitch_variance, ..OneShot::new(name, group) })
    }

    /// CExoSoundInternal::PlayOneShotSound and Play3DOneShotSound: a blank
    /// resref plays nothing. A 3D one whose resref starts "C_", "P_" or "N_" (any case: the
    /// creature sounds) plays on the one shared positional stream (the last one stopped
    /// and deleted, a new one made: group, 3D, position, volume, the group's distances, Play as
    /// type 4 from StreamSounds); everything else is a fire-and-forget sample (group, position
    /// volume when not 0, the fixed then the pitch variance when not 0), played at once (and
    /// deleted if it couldn't start) or put on the delayed list (SetOneShotDelay: 0 returned).
    pub fn play_one_shot_with(&mut self, o: &OneShot) -> u32 {
        if o.name.is_empty() {
            return 0;
        }
        let bytes = o.name.as_bytes();
        if let Some(position) = o.position
            && matches!(bytes[0].to_ascii_uppercase(), b'C' | b'P' | b'N')
            && bytes.get(1) == Some(&b'_')
        {
            if let Some(old) = self.creature_stream.take() {
                self.stream_stop(old);
                self.stream_remove(old);
            }
            let id = self.new_stream();
            self.creature_stream = Some(id);
            self.stream_set_group(id, o.group);
            self.stream_set_3d(id, true);
            self.stream_set_position(id, position);
            if o.volume != 0 {
                self.stream_set_volume(id, o.volume);
            }
            let g = self.record(o.group);
            self.stream_set_distance(id, g.min_distance, g.max_distance);
            return self.stream_play(id, Stream::Sounds, o.name, crate::files::WAV);
        }
        // A new source and CResHelper's SetResRef (no Render: not CExoSoundSource's).
        let id = self.new_sample_named(o.name);
        if let Some(s) = self.sample_mut(id) {
            s.one_shot = true;
        }
        if let Some(p) = o.position {
            self.sample_set_3d(id, true);
            self.sample_set_group(id, o.group);
            self.sample_set_position(id, p);
        } else {
            self.sample_set_group(id, o.group);
        }
        if o.volume != 0 {
            self.sample_apply_volume(id, o.volume, true, false, 1.0);
        }
        if o.fixed_variance != 0.0 {
            self.sample_set_fixed_variance(id, o.fixed_variance);
        }
        if o.pitch_variance != 0.0 {
            self.sample_set_pitch_variance(id, o.pitch_variance);
        }
        if o.position.is_some() {
            let g = self.record(o.group);
            self.sample_set_distance(id, g.min_distance, g.max_distance);
        }
        if o.delay_ms != 0 {
            self.sample_set_delay(id, o.delay_ms);
            return 0;
        }
        let length = self.sample_play(id, false);
        if self.sample(id).is_some_and(|s| s.delete) {
            self.sample_remove(id);
        }
        length
    }

    /// CExoSoundSourceInternal::SetOneShotDelay: the delay and the low-resolution time
    /// it starts from, and onto the delayed list.
    pub fn sample_set_delay(&mut self, id: SourceId, delay_ms: u32) {
        let now = self.now_ms;
        let Some(s) = self.sample_mut(id) else { return };
        s.delay_ms = delay_ms;
        s.delay_start = now;
        s.list = 3;
        self.delayed.insert(0, id);
    }

    /// CExoSoundInternal::StopAllOneShots: every
    /// fire-and-forget sample leaves the playing list; one that has ended is deleted (unless
    /// it is an orphan already), one still playing is not stopped but kept as an orphan until
    /// it ends.
    pub fn stop_all_one_shots(&mut self) {
        let mut at = self.playing_samples.first().copied();
        while let Some(id) = at {
            let Some(s) = self.sample(id) else {
                at = self.next_in(&self.playing_samples, id);
                continue;
            };
            if !s.one_shot {
                at = self.next_in(&self.playing_samples, id);
                continue;
            }
            at = self.remove_from_playing_list(id);
            if !self.sample_playing(id) {
                if !self.orphans.contains(&id) {
                    self.sample_remove(id);
                }
            } else if !self.orphans.contains(&id) {
                self.orphans.insert(0, id);
            }
        }
    }

    fn next_in(&self, list: &[SourceId], id: SourceId) -> Option<SourceId> {
        let i = list.iter().position(|&p| p == id)?;
        list.get(i + 1).copied()
    }

    /// The delayed one-shots waiting, newest first.
    pub fn delayed(&self) -> &[SourceId] {
        &self.delayed
    }

    /// The one-shots playing on off the playing list.
    pub fn orphans(&self) -> &[SourceId] {
        &self.orphans
    }

    // ---- stream sources ----

    pub fn new_stream(&mut self) -> SourceId {
        self.streams.push(Some(StreamSource::new(&self.groups)));
        self.streams.len() - 1
    }

    /// CExoStreamingSoundSource(1): a stream of the reserved kind (+4), opened whatever says.
    pub fn new_stream_reserved(&mut self) -> SourceId {
        let id = self.new_stream();
        if let Some(s) = self.stream_mut(id) {
            s.reserved = true;
        }
        id
    }

    pub fn stream(&self, id: SourceId) -> Option<&StreamSource> {
        self.streams.get(id)?.as_ref()
    }

    pub(crate) fn stream_mut(&mut self, id: SourceId) -> Option<&mut StreamSource> {
        self.streams.get_mut(id)?.as_mut()
    }

    /// Where a stream is: on the playing list (with its voice), the waiting list, or neither.
    pub fn stream_state(&self, id: SourceId) -> State {
        let Some(s) = self.stream(id) else { return State::Idle };
        if s.on_list {
            s.voice().map_or(State::Idle, State::Playing)
        } else if self.waiting_streams.contains(&id) {
            State::Waiting
        } else {
            State::Idle
        }
    }

    /// CExoStreamingSoundSource::SetPriorityGroup: the group taken when
    /// its record exists, the group's volume, the level set again ((v, 0
    /// 1.0)) and the record's distances.
    pub fn stream_set_group(&mut self, id: SourceId, group: u8) {
        let g = self.record(group);
        let Some(s) = self.stream_mut(id) else { return };
        s.group = group;
        s.group_volume = g.volume;
        let volume = s.volume;
        self.stream_apply_volume(id, volume, true, false, 1.0);
        if let Some(s) = self.stream_mut(id) {
            s.min_distance = g.min_distance;
            s.max_distance = g.max_distance;
        }
    }

    pub fn stream_set_volume(&mut self, id: SourceId, volume: u8) {
        self.stream_apply_volume(id, volume.min(127), true, false, 1.0);
    }

    pub(crate) fn stream_apply_volume(&mut self, id: SourceId, volume: u8, store: bool, live: bool, scale: f32) {
        let Some(s) = self.stream_mut(id) else { return };
        // fading_volume: a level set from a volume it doesn't store and that differs from the stored one (a fade's step).
        if store {
            s.volume = volume;
            s.fading_volume = None;
        } else {
            s.fading_volume = (volume != s.volume).then_some(volume);
        }
        let Some(s) = self.stream(id) else { return };
        if s.handle.is_none() {
            return;
        }
        let kind = levels::slider_type(s.group);
        let scaled = s.group == group::LOOPING_AREAWIDE_AMBIENTS || s.group == group::SINGLE_SHOT_GLOBAL;
        let sliders = if live { &self.live } else { &self.sliders };
        let duck = if kind == Slider::Music || s.group == group::LOOPING_AREAWIDE_AMBIENTS || s.group == group::LOOPING_POSITIONAL_AMBIENTS { Some(self.duck) } else { None };
        let level = levels::stream_volume_ducked(volume, if scaled { scale } else { 1.0 }, s.group_volume, sliders.get(kind), duck);
        let Some(mut h) = self.stream_mut(id).and_then(|s| s.handle.take()) else { return };
        self.handle_levels(&mut h, Levels::Stereo(level, level));
        if let Some(s) = self.stream_mut(id) {
            s.handle = Some(h);
            s.level = level;
        }
        self.stream_panner(id);
    }

    // The negated comparisons are the game's: `test ah, 0x41; jne` skips on a NaN as on a level not above 0.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub(crate) fn stream_panner(&mut self, id: SourceId) {
        let Some(s) = self.stream(id) else { return };
        let p = s.position;
        let at_origin = p[0] == 0.0 && p[1] == 0.0 && p[2] == 0.0;
        if at_origin || !s.positional || !(s.level > 0.0) || !(s.max_distance > 0.0) || !(s.max_distance > s.min_distance) {
            return;
        }
        let top = self.pause.top();
        let levels = if top == crate::pause::kind::MOVIE_OR_LOAD || top == crate::pause::kind::MENU {
            Levels::Stereo(0.0, 0.0)
        } else {
            let d = levels::distance(self.listener.position, p);
            let (pan, dot) = levels::stream_pan(&self.listener, p);
            let v = levels::stream_positional_volume(s.level, d, s.min_distance, s.max_distance, dot, s.obstruction.factor);
            Levels::Panned(v, pan)
        };
        let reverb = matches!(levels, Levels::Panned(..));
        if let Some(mut h) = self.stream_mut(id).and_then(|s| s.handle.take()) {
            self.handle_levels(&mut h, levels);
            if let Some(s) = self.stream_mut(id) {
                s.handle = Some(h);
            }
        }
        if reverb && let Some(s) = self.stream_mut(id) {
            s.reverb_changed = false;
        }
    }

    /// CExoStreamingSoundSource::SetLooping -> : stored; a playing stream's loop count
    /// set (AIL_set_stream_loop_count).
    pub fn stream_set_looping(&mut self, id: SourceId, on: bool) {
        let playing = self.stream_playing(id);
        let Some(s) = self.stream_mut(id) else { return };
        s.looping = on;
        if playing && let Some(h) = s.handle.as_mut() {
            h.looping = on;
            if let Some(v) = h.voice {
                self.backend.set_looping(v, on);
            }
        }
    }

    pub fn stream_set_3d(&mut self, id: SourceId, on: bool) {
        if let Some(s) = self.stream_mut(id) {
            s.positional = on;
        }
    }

    /// CExoStreamingSoundSource::SetPosition: stored; the pan follows at the next level
    /// set or Render.
    pub fn stream_set_position(&mut self, id: SourceId, p: [f32; 3]) {
        if let Some(s) = self.stream_mut(id) {
            s.position = p;
        }
    }

    pub fn stream_set_distance(&mut self, id: SourceId, min: f32, max: f32) {
        if let Some(s) = self.stream_mut(id) {
            s.min_distance = min;
            s.max_distance = max;
        }
    }

    pub fn stream_set_keep_unfocused(&mut self, id: SourceId, on: bool) {
        if let Some(s) = self.stream_mut(id) {
            s.keep_unfocused = on;
        }
    }

    /// CExoStreamingSoundSource::SetReverbEnabled: stored with a
    /// "changed" flag when it differs. Miles' reverb isn't modelled.
    pub fn stream_set_reverb(&mut self, id: SourceId, on: u32) {
        if let Some(s) = self.stream_mut(id)
            && s.reverb != on
        {
            s.reverb = on;
            s.reverb_changed = true;
        }
    }

    /// : a positional stream is in range within its maximum distance.
    pub(crate) fn in_range_stream(&self, s: &StreamSource) -> bool {
        !s.positional || levels::distance(self.listener.position, s.position) <= s.max_distance
    }

    /// The stream budget.
    pub fn stream_budget(&self) -> usize {
        let v = self.count_2d();
        v - v / 2
    }

    // ---- the stream lists ----

    fn add_to_playing_streams(&mut self, id: SourceId) {
        let Some(s) = self.stream_mut(id) else { return };
        s.on_list = true;
        let g = s.group;
        self.playing_streams.insert(0, id);
        self.count_group(g, true);
    }

    /// CExoSoundInternal::RemoveFromStreamingList: with a node: the occlusion
    /// cursor moves on when it is this node (to the next stream, else the samples' head); off the
    /// list, 0, the group's +5 less one. Returns the next node's stream.
    fn remove_from_playing_streams(&mut self, id: SourceId) -> Option<SourceId> {
        if !self.stream(id).is_some_and(|s| s.on_list) {
            return None;
        }
        let at = self.playing_streams.iter().position(|&p| p == id);
        let next = at.and_then(|i| self.playing_streams.get(i + 1).copied());
        if self.occlusion.list == LIST_STREAMS && self.occlusion.cursor == Some(id) {
            self.occlusion.cursor = next;
            if next.is_none() {
                self.occlusion.cursor = self.playing_samples.first().copied();
                self.occlusion.list = LIST_SAMPLES;
            }
        }
        if let Some(i) = at {
            self.playing_streams.remove(i);
        }
        let s = self.stream_mut(id).expect("checked");
        s.on_list = false;
        let g = s.group;
        self.count_group(g, false);
        next
    }

    /// CExoSoundInternal::AddToNonPlayingStreamingLoopingList: AddHead (no test: a
    /// stream can be on it twice).
    fn add_to_waiting_streams(&mut self, id: SourceId) {
        self.waiting_streams.insert(0, id);
    }

    /// CExoSoundInternal::RemoveFromNonPlayingStreamingLoopingList: its first node off.
    /// Returns the next node's stream.
    fn remove_from_waiting_streams(&mut self, id: SourceId) -> Option<SourceId> {
        let i = self.waiting_streams.iter().position(|&p| p == id)?;
        self.waiting_streams.remove(i);
        self.waiting_streams.get(i).copied()
    }

    /// CExoStreamingSoundSourceInternal::InitializeSource as far as the engine sees it:
    /// nothing for a source that has no file open and isn't `reserved` while
    /// is not above 0; else the file opened
    /// (AIL_open_stream) and, for one not reserved, counted.
    fn stream_open(&mut self, id: SourceId, folder: Stream, name: &str, restype: ResType) {
        let free = self.streams_free();
        let Some(s) = self.stream(id) else { return };
        let reserved = s.reserved;
        if s.handle.is_none() && !reserved && free <= 0 {
            return;
        }
        let Some(clip) = self.backend.stream(folder, name, restype) else { return };
        if !reserved {
            self.open_streams += 1;
        }
        let rate = clip.rate;
        if let Some(s) = self.stream_mut(id) {
            s.handle = Some(Handle { clip: Some(clip), rate, ..Handle::default() });
        }
    }

    /// AIL_close_stream: the file closed and the count given back.
    fn stream_close(&mut self, id: SourceId) {
        let Some(s) = self.stream_mut(id) else { return };
        let reserved = s.reserved;
        let Some(mut h) = s.handle.take() else { return };
        self.handle_end(&mut h);
        if !reserved {
            self.open_streams -= 1;
        }
    }

    /// CExoStreamingSoundSourceInternal::Play: the file under `folder` with the
    /// type's extension (the one open kept when it is the same resref); its length (ms) when it
    /// starts or waits looping, else 0. Stop(0) first; with a file: the level from the live
    /// sliders and the ambience scale, the panner, the loop count, the length; a full group
    /// without Interrupt doesn't start (a looping one onto the non-playing list); with it, the
    /// group's newest stream stops. A looping stream out of range is closed
    /// (Stop(1)) and waits. Then the stream budget (with the budget spent, the
    /// playing looping stream of the largest Priority number above this one's stops and waits
    /// and without one this one doesn't start, 0 returned); AIL_start_stream; a stream started
    /// while the window is inactive, or while a pause that takes its group is on, is paused at once.
    pub fn stream_play(&mut self, id: SourceId, folder: Stream, name: &str, restype: ResType) -> u32 {
        let Some(s) = self.stream(id) else { return 0 };
        let same = s.handle.is_some() && s.name.eq_ignore_ascii_case(name);
        if !same {
            let Some(s) = self.stream_mut(id) else { return 0 };
            s.restype = restype;
            s.name = lower(name);
            s.folder = folder;
            self.stream_stop(id);
            self.stream_close(id);
            self.stream_open(id, folder, name, restype);
        } else {
            self.stream_stop(id);
        }
        let Some(volume) = self.stream(id).and_then(|s| s.handle.as_ref().map(|_| s.volume)) else {
            return 0;
        };
        let current = self.ambient.current;
        self.stream_apply_volume(id, volume, false, true, current);
        self.stream_panner(id);
        let (looping, length) = {
            let Some(s) = self.stream_mut(id) else { return 0 };
            let looping = s.looping;
            let Some(h) = s.handle.as_mut() else { return 0 };
            h.looping = looping;
            s.paused_at = 0;
            let length = h.clip.as_ref().map_or(0, |c| c.length_ms);
            s.length_ms = length;
            (looping, length)
        };
        let Some((g, group_id)) = self.stream(id).map(|s| (self.record(s.group), s.group)) else {
            return 0;
        };
        if g.max_playing <= self.group_playing(group_id) {
            if !g.interrupt {
                if looping {
                    self.add_to_waiting_streams(id);
                    return length;
                }
                return 0;
            }
            self.interrupt_stream(group_id);
        }
        let Some(s) = self.stream(id) else { return 0 };
        if looping && !self.in_range_stream(s) {
            self.stream_stop(id);
            self.stream_close(id);
            self.add_to_waiting_streams(id);
            return length;
        }
        if !self.stream_budget_take(id) {
            return 0;
        }
        // AIL_start_stream.
        let Some(mut h) = self.stream_mut(id).and_then(|s| s.handle.take()) else {
            return 0;
        };
        if let Some(clip) = h.clip.clone() {
            self.handle_load(&mut h, clip);
        }
        self.handle_go(&mut h, false);
        if let Some(s) = self.stream_mut(id) {
            s.handle = Some(h);
        }
        if self.pause.window_inactive || (self.paused && self.pauseable(group_id)) {
            self.stream_pause(id);
        }
        length
    }

    /// : the group's first stream on the playing list stops (Stop(0)) and, looping
    /// goes onto the non-playing list.
    fn interrupt_stream(&mut self, group_id: u8) {
        let Some(&victim) = self.playing_streams.iter().find(|&&p| self.stream(p).is_some_and(|o| o.group == group_id)) else { return };
        let looping = self.stream(victim).is_some_and(|o| o.looping);
        self.stream_stop(victim);
        if looping {
            self.add_to_waiting_streams(victim);
        }
    }

    /// : with the budget spent, the
    /// playing looping stream whose group has the largest Priority number above this one's (the
    /// first of equals) stops and goes onto the non-playing list, and without one nothing more
    /// (false); then this stream onto the playing list.
    fn stream_budget_take(&mut self, id: SourceId) -> bool {
        if self.playing_streams.len() >= self.stream_budget() {
            let Some(s) = self.stream(id) else { return false };
            let mine = self.record(s.group).priority;
            let mut victim = None;
            let mut best = 0u8;
            for &p in &self.playing_streams {
                let Some(o) = self.stream(p) else { continue };
                if !o.looping {
                    continue;
                }
                let prio = self.record(o.group).priority;
                if mine < prio && best < prio {
                    victim = Some(p);
                    best = prio;
                }
            }
            let Some(victim) = victim else { return false };
            self.stream_stop(victim);
            if self.stream(victim).is_some_and(|o| o.looping) {
                self.add_to_waiting_streams(victim);
            }
        }
        self.add_to_playing_streams(id);
        true
    }

    /// CExoStreamingSoundSourceInternal::Stop(0): the stream paused in Miles
    /// (AIL_pause_stream(1): it never goes on by itself), the fade and the pause position cleared
    /// off its list (the playing one with a node, else the non-playing one). The file stays open.
    pub fn stream_stop(&mut self, id: SourceId) {
        let Some(s) = self.stream_mut(id) else { return };
        s.fade_ms = 0;
        s.fade_start = 0;
        s.paused_at = 0;
        if let Some(mut h) = s.handle.take() {
            self.handle_end(&mut h);
            if let Some(s) = self.stream_mut(id) {
                s.handle = Some(h);
            }
        }
        if self.stream(id).is_some_and(|s| s.on_list) {
            self.remove_from_playing_streams(id);
        } else {
            self.remove_from_waiting_streams(id);
        }
    }

    /// Stop(1): Stop(0) and the file closed.
    pub fn stream_stop_close(&mut self, id: SourceId) {
        self.stream_stop(id);
        self.stream_close(id);
    }

    /// : a playing stream fades out over `ms` from the low-resolution time now
    /// (Render lowers it and stops it).
    pub fn stream_fade_out(&mut self, id: SourceId, ms: u32) {
        let now = self.now_ms;
        if self.stream_playing(id)
            && let Some(s) = self.stream_mut(id)
        {
            s.fade_ms = ms;
            s.fade_start = now;
        }
    }

    /// The volume a fade-out has brought a stream to (None when its level was last set from the
    /// stored volume).
    pub fn stream_fading_volume(&self, id: SourceId) -> Option<u8> {
        self.stream(id)?.fading_volume
    }

    /// : a file open and
    /// AIL_stream_status SMP_PLAYING. The resref's "al_", "as_", "mus_", "amb_" and "bed_"
    /// comparisons it makes when is set feed nothing (a debug path).
    pub fn stream_playing(&self, id: SourceId) -> bool {
        self.stream(id).and_then(|s| s.handle.as_ref()).is_some_and(|h| self.handle_playing(h))
    }

    /// : a file open and AIL_stream_status
    /// SMP_DONE (it played to its end and nothing stopped it since).
    pub fn stream_done(&self, id: SourceId) -> bool {
        self.stream(id).and_then(|s| s.handle.as_ref()).is_some_and(|h| self.handle_done(h))
    }

    /// GetFilePlaying: the stream's resref (lowercased) while a file is open.
    pub fn stream_file(&self, id: SourceId) -> Option<&str> {
        self.stream(id).filter(|s| s.handle.is_some()).map(|s| s.name.as_str())
    }

    /// The backend voice id currently backing an open stream, if active.
    pub fn stream_voice(&self, id: SourceId) -> Option<VoiceId> {
        self.stream(id).and_then(|s| s.handle.as_ref()).and_then(|h| h.voice)
    }

    /// Seeks a currently playing stream to `position_ms` (used to seamlessly continue identical
    /// area music across module transitions without restarting from 0:00).
    pub fn stream_seek_ms(&mut self, id: SourceId, position_ms: u32) {
        if position_ms > 0
            && let Some(voice) = self.stream_voice(id)
        {
            self.backend.resume(voice, position_ms);
        }
    }

    /// The stream deleted: off its list, the file
    /// closed (AIL_close_stream, without a pause first).
    pub fn stream_remove(&mut self, id: SourceId) {
        if self.stream(id).is_some_and(|s| s.on_list) {
            self.remove_from_playing_streams(id);
        } else {
            self.remove_from_waiting_streams(id);
        }
        self.stream_close(id);
        if self.creature_stream == Some(id) {
            self.creature_stream = None;
        }
        if let Some(slot) = self.streams.get_mut(id) {
            *slot = None;
        }
    }

    // ---- the room ambience ----

    /// CExoSound::SetDesiredAmbientScale: the room's AmbientScale.
    pub fn set_desired_ambient_scale(&mut self, scale: f32) {
        self.ambient.desired = scale;
    }

    pub fn ambient_scale(&self) -> f32 {
        self.ambient.current
    }

    /// The high-resolution timer (OcclusionRender's budget, the 3D voice start's measure).
    pub(crate) fn high_res(&mut self) -> u32 {
        match self.timer.as_mut() {
            Some(t) => t(),
            None => self.now_ms,
        }
    }

    /// CExoSoundInternal::Render at `now_ms` (its high-resolution time), in the game's
    /// order:
    /// 1. the ambience scale eased (a second from where the ease started to the room's)
    /// 2. the first playing stream that is not playing (ended or paused), doesn't loop and isn't
    /// held by the global pause leaves the playing list (one a frame; its file stays open)
    /// 3. looping positional streams out of range close (Stop(1)) and wait, the positional ones
    /// are panned
    /// 4. waiting looping streams in range start again (Play of their own resref, type 4 or 8
    /// from StreamSounds when the file was closed) while the budget and their group allow
    /// 5. the fade-out pause's slider fades (500 ms down or up, every level set again)
    /// 6. delayed one-shots whose delay has passed play (deleted if they couldn't start)
    /// 7. unless the fade-out pause is on: the ambience scale set again while it eases, and
    /// the streams' fade-outs (then stopped)
    /// 8. playing samples: ones not playing leave (a source of its own is shut down unless paused
    /// a fire-and-forget one deleted unless an orphan), 3D ones out of range leave (a looping
    /// one waits, a fire-and-forget one plays on as an orphan), the rest take the ambience
    /// scale while it eases
    /// 9. waiting looping samples are played again (Play(1, 0))
    /// 10. the listener sent again; orphans that are not playing are deleted; then OcclusionRender.
    ///
    /// Miles' own 3D follows the listener: tsl-audio's stand-in pans every 3D handle again here.
    pub fn render(&mut self, now_ms: u32) {
        self.now_ms = now_ms;
        let elapsed = now_ms.wrapping_sub(self.last_render_ms);
        let dt = (elapsed as f64 / 1000.0).min(0.10000000149011612) as f32;
        self.last_render_ms = now_ms;
        let environment = self.environment as u8;
        if self.room_type != environment {
            self.room_type = environment;
        }
        let a = &mut self.ambient;
        if a.current == a.desired {
            a.start = a.current;
        } else {
            // (desired - start) * (dt / 1.0) + current in double steps, stored as a float.
            a.current = ((a.desired as f64 - a.start as f64) * (dt as f64 / 1.0) + a.current as f64) as f32;
            if a.start < a.desired {
                a.current = if a.desired < a.current { a.desired } else { a.current };
            }
            if a.desired < a.start {
                a.current = if a.desired <= a.current { a.current } else { a.desired };
            }
        }
        if a.desired != a.last_desired {
            a.start = a.current;
        }
        a.last_desired = a.desired;
        let easing = a.start != a.current;
        let current = a.current;

        // 2. One stream not playing a frame leaves the list (RemoveFromStreamingList; it stays open).
        for id in self.playing_streams.clone() {
            let Some(s) = self.stream(id) else { continue };
            if !self.stream_playing(id) && !self.paused && !s.looping {
                self.remove_from_playing_streams(id);
                break;
            }
        }
        // 3. Out of range looping positional streams close and wait; the positional ones are panned.
        let mut at = self.playing_streams.first().copied();
        while let Some(id) = at {
            let Some(s) = self.stream(id) else {
                at = self.next_in(&self.playing_streams, id);
                continue;
            };
            if !s.positional || !s.looping || self.in_range_stream(s) {
                if s.positional {
                    self.stream_panner(id);
                }
                at = self.next_in(&self.playing_streams, id);
            } else {
                at = self.next_in(&self.playing_streams, id);
                self.stream_stop_close(id);
                self.add_to_waiting_streams(id);
            }
        }
        // 4. Waiting looping streams start again in range with room in the budget and group.
        let mut at = self.waiting_streams.first().copied();
        while let Some(id) = at {
            let Some(s) = self.stream(id) else {
                at = self.next_in(&self.waiting_streams, id);
                continue;
            };
            let g = self.record(s.group);
            if self.playing_streams.len() < self.stream_budget() && self.group_playing(s.group) < g.max_playing {
                if !s.looping || !self.in_range_stream(s) {
                    at = self.next_in(&self.waiting_streams, id);
                } else {
                    self.stream_panner(id);
                    let s = self.stream(id).expect("checked");
                    // Play: the folder flags are 0, so a closed file opens
                    // under StreamSounds; one still open is kept as it is.
                    let (name, restype) = (s.name.clone(), s.restype);
                    self.stream_play(id, Stream::Sounds, &name, restype);
                    at = self.remove_from_waiting_streams(id);
                }
            } else {
                at = self.next_in(&self.waiting_streams, id);
            }
        }
        // 5. The fade-out pause's slider fades.
        self.render_pause_fades(crate::pause::high_res_low_ms(now_ms));
        // 6. The delayed one-shots (the low-resolution time).
        let mut at = self.delayed.first().copied();
        while let Some(id) = at {
            let Some(s) = self.sample(id) else {
                at = self.next_in(&self.delayed, id);
                continue;
            };
            let elapsed = if now_ms < s.delay_start { now_ms.wrapping_sub(s.delay_start).wrapping_sub(1) } else { now_ms - s.delay_start };
            if elapsed == 0 || elapsed < s.delay_ms {
                at = self.next_in(&self.delayed, id);
                continue;
            }
            at = self.next_in(&self.delayed, id);
            self.remove_from_delayed(id);
            self.sample_play(id, false);
            if self.sample(id).is_some_and(|s| s.delete) {
                self.sample_remove(id);
            }
        }
        // 7. The ambience scale on the streams, and the fade-outs.
        if !self.pause.fading {
            let mut at = self.playing_streams.first().copied();
            while let Some(id) = at {
                if easing {
                    let v = self.stream(id).map_or(0, |s| s.volume);
                    self.stream_apply_volume(id, v, true, false, current);
                }
                let Some(s) = self.stream(id) else {
                    at = self.next_in(&self.playing_streams, id);
                    continue;
                };
                if s.fade_ms == 0 {
                    at = self.next_in(&self.playing_streams, id);
                    continue;
                }
                let elapsed = if now_ms < s.fade_start { now_ms.wrapping_sub(s.fade_start).wrapping_sub(1) } else { now_ms - s.fade_start };
                if elapsed == 0 {
                    at = self.next_in(&self.playing_streams, id);
                } else if elapsed < s.fade_ms {
                    let drop = (elapsed as f64 / s.fade_ms as f64 * s.volume as f64) as i32;
                    let v = s.volume.wrapping_sub(drop as i8 as u8);
                    self.stream_apply_volume(id, v, false, true, 1.0);
                    at = self.next_in(&self.playing_streams, id);
                } else {
                    at = self.remove_from_playing_streams(id);
                    self.stream_stop(id);
                }
            }
        }
        // 8. The samples.
        let mut at = self.playing_samples.first().copied();
        while let Some(id) = at {
            let Some(s) = self.sample(id) else {
                at = self.next_in(&self.playing_samples, id);
                continue;
            };
            let (one_shot, looping) = (s.one_shot, s.looping);
            if !self.sample_playing(id) {
                at = self.remove_from_playing_list(id);
                if !one_shot {
                    if !self.sample_is_paused(id) {
                        self.sample_stop(id);
                    }
                } else if !self.orphans.contains(&id) {
                    self.sample_remove(id);
                }
            } else if !self.in_range_sample(s) {
                at = self.remove_from_playing_list(id);
                if !one_shot {
                    self.sample_stop(id);
                    if looping {
                        self.add_to_waiting_samples(id);
                    }
                } else if !self.sample_playing(id) {
                    if !self.orphans.contains(&id) {
                        self.sample_remove(id);
                    }
                } else if !self.orphans.contains(&id) {
                    self.orphans.insert(0, id);
                }
            } else {
                if easing {
                    let v = s.volume;
                    self.sample_apply_volume(id, v, true, false, current);
                }
                at = self.next_in(&self.playing_samples, id);
            }
        }
        // 9. Waiting looping samples are played again.
        let mut at = self.waiting_samples.first().copied();
        while let Some(id) = at {
            at = self.next_in(&self.waiting_samples, id);
            self.sample_play(id, true);
        }
        // 10. The listener's three vectors zeroed and sent again from what they were (position first:
        // then SetListenerOrientation).
        let kept = self.listener;
        self.listener_sent = crate::engine_tail::ListenerState::default();
        if let Some(p) = self.listener_sent.set_position(kept.position) {
            self.log_listener(ListenerCall::Position(p));
        }
        if let Some(o) = self.listener_sent.set_orientation(kept.forward, kept.up) {
            self.log_listener(ListenerCall::Orientation(o));
        }
        // Miles' 3D (the stand-in) follows the listener; orphans not playing are deleted;
        // OcclusionRender.
        for k in 0..POOL_SLOTS {
            if self.pool_3d[k].handle.voice.is_some() {
                let mut h = std::mem::take(&mut self.pool_3d[k].handle);
                let levels = h.levels;
                self.handle_levels(&mut h, levels);
                self.pool_3d[k].handle = h;
            }
        }
        let mut at = self.orphans.first().copied();
        while let Some(id) = at {
            at = self.next_in(&self.orphans, id);
            if !self.sample_playing(id) {
                self.orphans.retain(|&p| p != id);
                self.sample_remove(id);
            }
        }
        self.occlusion_render(elapsed);
    }

    /// The sources on the playing lists, for --info and tests.
    pub fn playing(&self) -> (usize, usize) {
        (self.playing_samples.len(), self.playing_streams.len())
    }

    /// The playing streams, newest first.
    pub fn playing_streams(&self) -> &[SourceId] {
        &self.playing_streams
    }

    /// The playing samples, newest first.
    pub fn playing_samples(&self) -> &[SourceId] {
        &self.playing_samples
    }

    pub fn waiting_samples(&self) -> &[SourceId] {
        &self.waiting_samples
    }

    pub fn waiting_streams(&self) -> &[SourceId] {
        &self.waiting_streams
    }

    /// How many sample and stream ids have been handed out (the live ones are among them).
    pub fn source_ids(&self) -> (usize, usize) {
        (self.samples.len(), self.streams.len())
    }

    pub fn ambient_ease(&self) -> [f32; 4] {
        let a = &self.ambient;
        [a.current, a.start, a.last_desired, a.desired]
    }

    /// as the engine keeps it: ` / 2 - 8` less the streams open.
    pub fn streams_free(&self) -> i32 {
        (self.count_2d() / 2) as i32 - 8 - self.open_streams
    }

    /// : the high-resolution time (ms) Render last ran at (the constructor's at first).
    pub fn last_render(&self) -> u32 {
        self.last_render_ms
    }

    pub fn slots(&self) -> impl Iterator<Item = (bool, usize, Option<SourceId>)> + '_ {
        let n2 = self.count_2d() / 2;
        let n3 = self.count_3d();
        self.pool_2d[..n2].iter().enumerate().map(|(k, s)| (false, k, s.source)).chain(self.pool_3d[..n3].iter().enumerate().map(|(k, s)| (true, k, s.source)))
    }
}
