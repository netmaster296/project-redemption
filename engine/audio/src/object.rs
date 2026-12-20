//! CSWCSoundObject: an area's sound object as the client plays it ("Sound
//! objects"). Built from the server's CSWSSoundObject (tsl-world's `Sound`, the UTS and GIT
//! fields) the way CSWCSoundObject::LoadFromMessage and AddToArea build
//! it, and stepped each frame by AIUpdate.

use crate::files::{Stream, WAV};
use crate::levels::group;
use crate::system::{SoundSystem, SourceId};

/// The client's time of day: the hour and the phase the server sends
/// : 1 day, 2 night, 3 dawn, 4 dusk (0 before the first message).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeOfDay {
    pub hour: u8,
    pub phase: u8,
}

impl TimeOfDay {
    /// Phases 0, 1 and 3 count as day for the sounds, 2 and 4 as night (UpdateTimeOfDay
    pub fn is_day(self) -> bool {
        matches!(self.phase, 0 | 1 | 3)
    }
}

/// A sound object.
#[derive(Clone, Debug)]
pub struct SoundObject {
    /// The server's object id (the messages name it).
    pub id: u32,
    pub tag: String,
    /// The server's fields, in PackIntoMessage's order.
    pub active: bool,
    pub positional: bool,
    pub looping: bool,
    pub volume: u8,
    pub volume_variation: u8,
    /// 0 the hours in `hours`, 1 day only, 2 night only, 3 always.
    pub times: u8,
    pub pitch_variation: f32,
    pub fixed_variance: f32,
    /// Bit n: audible at hour n (Times 0).
    pub hours: u32,
    pub generated_type: u8,
    pub interval: u32,
    pub interval_variation: u32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub continuous: bool,
    pub random: bool,
    /// RandomPosition and its ranges reach the client but do nothing: the position randomiser
    /// AIUpdate calls is an empty function in this build.
    pub random_position: bool,
    pub random_range: [f32; 2],
    pub position: [f32; 3],
    /// : the height LoadFromMessage read with the position (its third float), which adds to the z
    /// of every position a 0x17/5 message gives.
    pub elevation: f32,
    /// The sounds, lowercased, in play order (ShuffleList reorders it).
    pub sounds: Vec<String>,

    /// A sample source (one-shots) or a stream source.
    pub source: SourceId,
    pub streaming: bool,
    pub index: i32,
    pub first: bool,
    pub remaining_ms: u32,
    pub wait_ms: u32,
    /// : the time of day allows it.
    pub audible: bool,
    /// : a looping source is to (re)start.
    pub restart: bool,
    /// : the world time of the last update.
    pub last_ms: u32,
}

/// What GetNextSound returns at the end of a list that doesn't continue.
const BLANK: &str = "";

impl SoundObject {
    /// LoadFromMessage and AddToArea for `sound`: its source made and set up, the first
    /// interval drawn.
    pub fn load(sys: &mut SoundSystem, sound: &tsl_world::Sound) -> SoundObject {
        let f = |bits: u32| f32::from_bits(bits);
        let name = |r: &[u8; 16]| String::from_utf8_lossy(r).trim_end_matches('\0').to_ascii_lowercase();
        let looping = sound.looping != 0;
        let positional = sound.positional != 0;
        let source = if looping { sys.new_stream() } else { sys.new_sample() };
        let mut o = SoundObject {
            id: sound.object.id.0,
            tag: String::from_utf8_lossy(&sound.object.tag).into_owned(),
            active: true,
            positional,
            looping,
            volume: sound.volume as u8,
            volume_variation: sound.volume_variation as u8,
            times: sound.times as u8,
            pitch_variation: f(sound.pitch_variation),
            fixed_variance: f(sound.fixed_variance),
            hours: sound.hours,
            generated_type: sound.generated_type,
            interval: sound.interval,
            interval_variation: sound.interval_variation,
            min_distance: f(sound.min_distance),
            max_distance: f(sound.max_distance),
            continuous: sound.continuous != 0,
            random: sound.random != 0,
            random_position: sound.random_position != 0,
            random_range: [f(sound.random_range_x), f(sound.random_range_y)],
            position: sound.object.position(),
            elevation: sound.object.position()[2],
            sounds: sound.sounds.iter().map(name).filter(|n| !n.is_empty()).collect(),
            source,
            streaming: looping,
            index: 0,
            first: false,
            remaining_ms: 0,
            wait_ms: 0,
            audible: true,
            restart: false,
            last_ms: 0,
        };
        // The order LoadFromMessage sets the source up in.
        o.set_active(sys, sound.active != 0);
        if o.streaming {
            sys.stream_set_3d(source, positional);
            sys.stream_set_looping(source, true);
            sys.stream_set_group(source, if positional { group::LOOPING_POSITIONAL_AMBIENTS } else { group::LOOPING_AREAWIDE_AMBIENTS });
            sys.stream_set_distance(source, o.min_distance, o.max_distance);
            sys.stream_set_position(source, o.position);
        } else {
            sys.sample_set_3d(source, positional);
            sys.sample_set_looping(source, false);
            sys.sample_set_group(source, if positional { group::SINGLE_SHOT_POSITIONAL } else { group::SINGLE_SHOT_GLOBAL });
            sys.sample_set_distance(source, o.min_distance, o.max_distance);
            sys.sample_set_position(source, o.position);
        }
        o.first = true;
        o.remaining_ms = 0;
        // One sound, continuous, not moving and with no interval: the source itself loops.
        if o.continuous && o.sounds.len() == 1 && !o.random_position && o.interval == 0 {
            o.set_source_looping(sys, true);
        }
        o.next_interval(sys);
        // AddToArea.
        o.last_ms = sys.now_ms;
        if o.source_looping(sys) && o.active {
            o.restart = true;
        }
        o
    }

    fn set_source_looping(&self, sys: &mut SoundSystem, on: bool) {
        if self.streaming {
            sys.stream_set_looping(self.source, on);
        } else {
            sys.sample_set_looping(self.source, on);
        }
    }

    /// CExoStreamingSoundSource::GetLooping as CSWCSoundObject uses it: the
    /// source's looping flag.
    pub fn source_looping(&self, sys: &SoundSystem) -> bool {
        if self.streaming { sys.stream(self.source).is_some_and(|s| s.looping) } else { sys.sample(self.source).is_some_and(|s| s.looping) }
    }

    pub fn set_active(&mut self, sys: &SoundSystem, active: bool) {
        if self.active != active {
            self.wait_ms = 0;
            self.active = active;
            if active && self.source_looping(sys) {
                self.restart = true;
            }
        }
    }

    pub fn play(&mut self, sys: &mut SoundSystem) {
        if !self.source_playing(sys) {
            self.remaining_ms = 0;
            self.wait_ms = 0;
            self.first = true;
            self.last_ms = sys.now_ms;
        }
        self.set_active(sys, true);
    }

    pub fn move_to(&mut self, sys: &mut SoundSystem, p: [f32; 3]) {
        let at = [p[0], p[1], p[2] + self.elevation];
        if self.streaming {
            sys.stream_set_position(self.source, at);
        } else {
            sys.sample_set_position(self.source, at);
        }
        self.position = at;
        if self.streaming {
            sys.stream_set_position(self.source, at);
        } else {
            sys.sample_set_position(self.source, at);
        }
    }

    pub fn fade_and_stop(&mut self, sys: &mut SoundSystem, ms: u32) {
        self.set_active(sys, false);
        if self.streaming {
            sys.stream_fade_out(self.source, ms);
        } else {
            sys.sample_stop(self.source);
        }
        self.remaining_ms = 0;
        self.wait_ms = 0;
    }

    /// CSWCSoundObject::Stop: SoundObjectStop.
    pub fn stop(&mut self, sys: &mut SoundSystem) {
        self.set_active(sys, false);
        self.stop_source(sys);
        self.remaining_ms = 0;
        self.wait_ms = 0;
    }

    fn stop_source(&self, sys: &mut SoundSystem) {
        if self.streaming {
            sys.stream_stop(self.source);
        } else {
            sys.sample_stop(self.source);
        }
    }

    fn source_playing(&self, sys: &SoundSystem) -> bool {
        if self.streaming { sys.stream_playing(self.source) } else { sys.sample_playing(self.source) }
    }

    /// CSWCSoundObject::UpdateTimeOfDay.
    pub fn update_time_of_day(&mut self, time: TimeOfDay) {
        if self.times == 0 {
            self.audible = (1u32 << (time.hour as u32 & 31)) & self.hours != 0;
            return;
        }
        match time.phase {
            0 | 1 | 3 => self.audible = self.times != 2,
            2 | 4 => self.audible = self.times != 1,
            _ => {}
        }
    }

    /// : the wait before the next sound, Interval more or less IntervalVrtn
    /// (CExoRandInternal), never below 0; left alone when Interval is 0.
    pub fn next_interval(&mut self, sys: &mut SoundSystem) {
        if self.interval == 0 {
            return;
        }
        let mut wait = self.interval;
        let span = self.interval_variation.wrapping_shl(1);
        // (A variation of 2^31 would divide by zero in the game.)
        if self.interval_variation != 0 && span != 0 {
            let r = sys.exo.rand();
            wait = (r % span).wrapping_add(self.interval.wrapping_sub(self.interval_variation));
            if (wait as i32) < 0 {
                wait = 0;
            }
        }
        self.wait_ms = wait;
    }

    /// CSWCSoundObject::GetNextSound: the first sound after a (re)start, then each
    /// in turn; at the end the blank resref unless Continuous, which starts over, shuffled
    /// first when Random.
    pub fn next_sound(&mut self, sys: &mut SoundSystem) -> String {
        let count = self.sounds.len() as i32;
        if self.first {
            self.first = false;
            self.index = 0;
        } else if self.index < count - 1 {
            self.index += 1;
        } else if !self.continuous {
            return BLANK.to_string();
        } else {
            if self.random {
                self.shuffle(sys);
            }
            self.index = 0;
        }
        // The game reads past an empty list; here it is the blank resref.
        self.sounds.get(self.index as usize).cloned().unwrap_or_default()
    }

    /// CSWCSoundObject::ShuffleList: a new list built by taking rand % (left)
    /// from the old one, n draws.
    pub fn shuffle(&mut self, sys: &mut SoundSystem) {
        let mut old = std::mem::take(&mut self.sounds);
        let n = old.len();
        for i in 0..n {
            let r = sys.rand.rand() as usize % (n - i);
            self.sounds.push(old.remove(r));
        }
    }

    /// : VolumeVrtn: Volume - VolumeVrtn + rand % (2 VolumeVrtn), within 0..127.
    fn vary_volume(&self, sys: &mut SoundSystem) {
        if self.volume_variation == 0 {
            return;
        }
        let v = self.volume_variation as i32;
        let varied = (self.volume as i32 - v + sys.rand.rand() % (v << 1)).clamp(0, 0x7f) as u8;
        if self.streaming {
            sys.stream_set_volume(self.source, varied);
        } else {
            sys.sample_set_volume(self.source, varied);
        }
    }

    /// CSWCSoundObject::AIUpdate at the system's current time.
    pub fn update(&mut self, sys: &mut SoundSystem, time: TimeOfDay) {
        if !self.active {
            if self.source_playing(sys) {
                self.stop_source(sys);
            }
            return;
        }
        if self.times == 0 {
            self.update_time_of_day(time);
        }
        if !self.audible {
            if self.streaming {
                sys.stream_stop(self.source);
            } else if sys.sample_playing(self.source) {
                sys.sample_stop(self.source);
            }
            return;
        }
        if self.source_looping(sys) {
            if self.restart {
                self.restart = false;
                self.first = true;
                let name = self.next_sound(sys);
                let length = if self.streaming {
                    sys.stream_set_volume(self.source, self.volume);
                    sys.stream_play(self.source, Stream::Sounds, &name, WAV)
                } else {
                    sys.sample_set_resref(self.source, &name);
                    sys.sample_set_volume(self.source, self.volume);
                    sys.sample_play(self.source, false)
                };
                self.remaining_ms = length;
                if length == 0 {
                    self.set_active(sys, false);
                }
            }
            return;
        }
        let now = sys.now_ms;
        let mut elapsed = now.wrapping_sub(self.last_ms);
        self.last_ms = now;
        if self.remaining_ms != 0 {
            if elapsed < self.remaining_ms {
                self.remaining_ms -= elapsed;
                return;
            }
            // The overshoot isn't carried into the wait.
            self.remaining_ms = 0;
            elapsed = 0;
        }
        if self.wait_ms != 0 {
            if elapsed < self.wait_ms {
                self.wait_ms -= elapsed;
                return;
            }
            self.wait_ms = 0;
        }
        let name = self.next_sound(sys);
        if name == BLANK {
            self.set_active(sys, false);
            return;
        }
        let length = if self.streaming {
            sys.stream_set_volume(self.source, self.volume);
            self.vary_volume(sys);
            sys.stream_play(self.source, Stream::Sounds, &name, WAV)
        } else {
            sys.sample_set_resref(self.source, &name);
            sys.sample_set_volume(self.source, self.volume);
            self.vary_volume(sys);
            // clamps the pitch variation to 0..1 first.
            sys.sample_set_pitch_variance(self.source, self.pitch_variation.clamp(0.0, 1.0));
            sys.sample_set_fixed_variance(self.source, self.fixed_variance);
            sys.sample_play(self.source, false)
        };
        self.remaining_ms = length;
        if length == 0 {
            // A sound that won't load leaves the list (unless it is the last).
            if self.sounds.len() < 2 {
                self.set_active(sys, false);
                return;
            }
            self.sounds.remove(self.index as usize);
            if self.index > 0 {
                self.index -= 1;
            }
        }
        if self.continuous || self.index < self.sounds.len() as i32 - 1 {
            self.next_interval(sys);
        }
    }
}
