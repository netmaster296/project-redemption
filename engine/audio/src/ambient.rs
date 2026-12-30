use crate::files::{MP3, Stream, WAV};
use crate::levels::group;
use crate::object::TimeOfDay;
use crate::system::{SoundSystem, SourceId};

/// How long the music fades out when it is turned off (PlayMusic(0), PlayBattleMusic(0)).
pub const MUSIC_FADE_MS: u32 = 800;
/// And the ambience (PlayAmbientSound(0)).
pub const AMBIENT_FADE_MS: u32 = 6000;
/// The retry wait after a track that wouldn't open.
pub const FAILED_RETRY_MS: u32 = 10_000;
/// The gap between battle tracks.
pub const BATTLE_GAP_MS: u32 = 1000;
/// The alternative mode's wait before the next pick, and after a
/// file that wouldn't open.
pub const ALT_WAIT_MS: u32 = 10;
pub const ALT_FAILED_MS: u32 = 10_000;
/// The fade the alternative mode gives a track a higher priority one replaces.
pub const ALT_FADE_MS: u32 = 1000;
pub const THUNDER: [&str; 4] = ["as_wt_thundercl1", "as_wt_thundercl2", "as_wt_thunderds1", "as_wt_thunderds2"];
pub const THUNDER_GROUP: u8 = 0x15;

/// CSWCAmbientSound's dispatch table, the slots the ambient messages call (tsl-net's `client::sheet_msgs`): the
/// slot's offset and the function there: PlayMusic, SetMusicDelay, SetMusicDayTrack, SetMusicNightTrack
/// PlayBattleMusic, SetBattleMusicTrack, PlayAmbientSound, SetAmbientDayTrack, SetAmbientNightTrack.
pub const VTABLE: [(u32, u32); 9] = [
    (0x00, 0x0089_02f0),
    (0x04, 0x0089_0580),
    (0x08, 0x0089_05a0),
    (0x0c, 0x0089_06a0),
    (0x10, 0x0089_07a0),
    (0x14, 0x0089_09d0),
    (0x18, 0x0089_0ad0),
    (0x1c, 0x0089_0d00),
    (0x20, 0x0089_0de0),
];
/// The volume setters the eighth message calls by address.
pub const DAY_VOLUME: u32 = 0x0089_0ec0;
pub const NIGHT_VOLUME: u32 = 0x0089_0f90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaProperties {
    pub music_on: bool,
    pub music_delay: u32,
    pub music_day: i32,
    pub music_night: i32,
    pub battle_on: bool,
    pub music_battle: i32,
    pub ambient_on: bool,
    pub ambient_day: i32,
    pub ambient_night: i32,
    pub ambient_day_volume: u8,
    pub ambient_night_volume: u8,
}

impl Default for AreaProperties {
    fn default() -> Self {
        AreaProperties {
            music_on: true,
            music_delay: 5000,
            music_day: 2,
            music_night: 3,
            battle_on: false,
            music_battle: 1,
            ambient_on: true,
            ambient_day: 1,
            ambient_night: 2,
            ambient_day_volume: 0,
            ambient_night_volume: 0,
        }
    }
}

impl AreaProperties {
    /// The GIT's "AreaProperties" struct (fields read as INTs; the volumes kept as bytes).
    pub fn from_git(git: &tsl_formats::gff::Gff) -> AreaProperties {
        use tsl_formats::gff::Value;
        let mut p = AreaProperties::default();
        let Some(Value::Struct(s)) = git.root.get("AreaProperties") else { return p };
        let int = |label: &str| s.get(label).and_then(Value::as_int);
        if let Some(v) = int("MusicDelay") {
            p.music_delay = v as u32;
        }
        if let Some(v) = int("MusicDay") {
            p.music_day = v as i32;
        }
        if let Some(v) = int("MusicNight") {
            p.music_night = v as i32;
        }
        if let Some(v) = int("MusicBattle") {
            p.music_battle = v as i32;
        }
        if let Some(v) = int("AmbientSndDay") {
            p.ambient_day = v as i32;
        }
        if let Some(v) = int("AmbientSndNight") {
            p.ambient_night = v as i32;
        }
        if let Some(v) = int("AmbientSndDayVol") {
            p.ambient_day_volume = v as u8;
        }
        if let Some(v) = int("AmbientSndNitVol") {
            p.ambient_night_volume = v as u8;
        }
        p
    }
}

/// A music row of ambientmusic.2da as ReadInfo reads it: Resource and the three
/// stingers ("" where empty).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicInfo {
    pub resource: String,
    pub stingers: [String; 3],
}

/// The two tables ReadInfo reads.
#[derive(Clone, Default)]
pub struct Tables {
    pub music: Option<std::sync::Arc<tsl_formats::twoda::TwoDA>>,
    pub ambience: Option<std::sync::Arc<tsl_formats::twoda::TwoDA>>,
}

impl Tables {
    fn cell(t: &Option<std::sync::Arc<tsl_formats::twoda::TwoDA>>, row: i32, column: &str) -> String {
        if row < 0 {
            return String::new();
        }
        t.as_ref().and_then(|t| t.get(row as usize, column)).map(|v| v.trim().to_ascii_lowercase()).unwrap_or_default()
    }

    pub fn music(&self, row: i32) -> MusicInfo {
        MusicInfo {
            resource: Self::cell(&self.music, row, "Resource"),
            stingers: ["Stinger1", "Stinger2", "Stinger3"].map(|c| Self::cell(&self.music, row, c)),
        }
    }

    pub fn ambience(&self, row: i32) -> String {
        Self::cell(&self.ambience, row, "Resource")
    }
}

#[derive(Clone, Debug)]
pub struct AmbientSound {
    pub props: AreaProperties,
    pub day_music: MusicInfo,
    pub night_music: MusicInfo,
    pub battle_music: MusicInfo,
    pub day_ambience: String,
    pub night_ambience: String,
    /// The music (not looping) and ambience (looping, group 4) streams, and a stinger's.
    pub music: SourceId,
    pub ambience: SourceId,
    pub stinger: Option<SourceId>,
    pub wait_ms: u32,
    stamp: (u32, u32),
    pub music_enabled: bool,
    pub ambience_enabled: bool,
    /// : StartSounds has run.
    pub active: bool,
    /// : day tracks (the constructor's 1) or night ones.
    pub day: bool,
    /// : the ambience wouldn't open; it isn't retried.
    pub ambience_failed: bool,
    /// : the alternative music mode (the client option): one stream carries the music, the
    /// ambience (as WAV) and the battle music by priority (`play_alt`), and the ambience stream
    /// stays unused.
    pub alt_mode: bool,
    /// : what the alternative mode started (0 nothing, 1 music, 2 ambience, 4 battle).
    pub alt_kind: u32,
}

impl AmbientSound {
    /// CSWCAmbientSound's constructor and LoadFromMessage.
    pub fn new(sys: &mut SoundSystem, props: AreaProperties, tables: &Tables) -> AmbientSound {
        let music = sys.new_stream_reserved();
        let ambience = sys.new_stream_reserved();
        sys.stream_set_looping(music, false);
        sys.stream_set_looping(ambience, true);
        sys.stream_set_group(ambience, group::LOOPING_AREAWIDE_AMBIENTS);
        // LoadFromMessage: a delay under 2 becomes 1.
        let mut props = props;
        props.music_delay = props.music_delay.max(1);
        AmbientSound {
            props,
            day_music: tables.music(props.music_day),
            night_music: tables.music(props.music_night),
            battle_music: tables.music(props.music_battle),
            day_ambience: tables.ambience(props.ambient_day),
            night_ambience: tables.ambience(props.ambient_night),
            music,
            ambience,
            stinger: None,
            wait_ms: 0,
            stamp: (0, 0),
            music_enabled: true,
            ambience_enabled: true,
            active: false,
            day: true,
            ambience_failed: false,
            alt_mode: false,
            alt_kind: 0,
        }
    }

    /// (CSWCArea::StartSounds): the music (or the battle music) and the ambience
    /// as the server's flags say.
    pub fn start(&mut self, sys: &mut SoundSystem) {
        self.active = true;
        if self.music_enabled {
            if !self.props.battle_on {
                self.play_music(sys, self.props.music_on);
            } else {
                self.play_battle_music(sys, true);
            }
        }
        if self.ambience_enabled {
            self.play_ambience(sys, self.props.ambient_on);
        }
    }

    /// : the pause timer's world time kept as the wait's start.
    fn stamp(&mut self, sys: &SoundSystem) {
        self.stamp = crate::battle_clock::stamp(&sys.pause_timer());
    }

    /// CSWCAmbientSound::PlayMusic.
    pub fn play_music(&mut self, sys: &mut SoundSystem, on: bool) {
        if !self.active {
            return;
        }
        if !on {
            sys.stream_fade_out(self.music, MUSIC_FADE_MS);
            self.props.music_on = false;
            return;
        }
        if !self.music_enabled {
            return;
        }
        if !sys.stream_playing(self.music) {
            self.wait_ms = 0;
            sys.stream_set_group(self.music, group::STREAMS_MUSIC);
            let track = if self.day { self.day_music.resource.clone() } else { self.night_music.resource.clone() };
            if sys.stream_play(self.music, Stream::Music, &track, MP3) == 0 {
                self.wait_ms = FAILED_RETRY_MS;
            }
        }
        self.props.music_on = true;
    }

    /// CSWCAmbientSound::PlayBattleMusic.
    pub fn play_battle_music(&mut self, sys: &mut SoundSystem, on: bool) {
        if !on {
            if self.props.battle_on {
                sys.stream_set_looping(self.music, false);
                sys.stream_fade_out(self.music, MUSIC_FADE_MS);
                if self.music_enabled {
                    let info = self.battle_music.clone();
                    self.play_stinger(sys, &info);
                    self.play_music(sys, true);
                }
                self.props.battle_on = false;
            }
            return;
        }
        if !(self.music_enabled && self.active && !self.battle_music.resource.is_empty()) {
            return;
        }
        self.props.battle_on = true;
        if sys.stream_playing(self.music) {
            let playing = sys.stream_file(self.music).unwrap_or_default();
            if !playing.eq_ignore_ascii_case(&self.battle_music.resource) {
                sys.stream_fade_out(self.music, MUSIC_FADE_MS);
                self.props.music_on = false;
                self.wait_ms = 10;
                self.stamp(sys);
            }
            return;
        }
        sys.stream_set_group(self.music, group::STREAMS_MUSIC);
        let track = self.battle_music.resource.clone();
        self.wait_ms = if sys.stream_play(self.music, Stream::Music, &track, MP3) == 0 { FAILED_RETRY_MS } else { 0 };
    }

    /// : one of the battle row's stingers (rand % how many there are before the
    /// first empty one) on a stream of its own (Music_Stingers): MP3 from StreamMusic, else WAV
    /// from StreamSounds.
    pub fn play_stinger(&mut self, sys: &mut SoundSystem, info: &MusicInfo) {
        if !self.active {
            return;
        }
        let n = info.stingers.iter().take_while(|s| !s.is_empty()).count();
        if n == 0 {
            return;
        }
        let pick = (sys.rand.rand() % n as i32) as usize;
        let name = info.stingers[pick].clone();
        if let Some(old) = self.stinger.take() {
            sys.stream_remove(old);
        }
        let s = sys.new_stream_reserved();
        sys.stream_set_group(s, group::MUSIC_STINGERS);
        if sys.stream_play(s, Stream::Music, &name, MP3) == 0 && sys.stream_play(s, Stream::Sounds, &name, WAV) == 0 {
            sys.stream_remove(s);
            return;
        }
        self.stinger = Some(s);
    }

    /// CSWCAmbientSound::PlayAmbientSound: MP3, then WAV, from StreamMusic.
    pub fn play_ambience(&mut self, sys: &mut SoundSystem, on: bool) {
        if !self.active {
            return;
        }
        if !on {
            sys.stream_fade_out(self.ambience, AMBIENT_FADE_MS);
            self.props.ambient_on = false;
            self.ambience_failed = false;
            return;
        }
        if !self.ambience_enabled {
            return;
        }
        if !sys.stream_playing(self.ambience) {
            let (volume, bed) = if self.day {
                (self.props.ambient_day_volume, self.day_ambience.clone())
            } else {
                (self.props.ambient_night_volume, self.night_ambience.clone())
            };
            sys.stream_set_volume(self.ambience, volume);
            sys.stream_set_group(self.ambience, group::LOOPING_AREAWIDE_AMBIENTS);
            self.ambience_failed = sys.stream_play(self.ambience, Stream::Music, &bed, MP3) == 0;
            if self.ambience_failed {
                self.ambience_failed = sys.stream_play(self.ambience, Stream::Music, &bed, WAV) == 0;
            }
        }
        self.props.ambient_on = true;
    }

    /// : on a change between day and night, music or ambience still on the other
    /// time's track is turned off and on (a fade, then the new track once it has stopped).
    pub fn set_time_of_day(&mut self, sys: &mut SoundSystem, time: TimeOfDay) {
        let day = time.is_day();
        if day != self.day {
            let (old_music, old_bed) = if day { (self.night_music.resource.clone(), self.night_ambience.clone()) } else { (self.day_music.resource.clone(), self.day_ambience.clone()) };
            self.day = day;
            if sys.stream_file(self.music).is_some_and(|f| f.eq_ignore_ascii_case(&old_music)) {
                self.play_music(sys, false);
                self.play_music(sys, true);
            }
            if sys.stream_file(self.ambience).is_some_and(|f| f.eq_ignore_ascii_case(&old_bed)) {
                self.play_ambience(sys, false);
                self.play_ambience(sys, true);
            }
        }
    }

    /// every frame (CSWCArea::Update): music that has stopped comes back after the
    /// area's MusicDelay (the battle music after a second), the ambience at once.
    pub fn update(&mut self, sys: &mut SoundSystem) {
        if sys.pause.top() == crate::pause::kind::MOVIE_OR_LOAD || sys.pause.window_inactive {
            return;
        }
        if !sys.stream_playing(self.music) {
            if self.wait_ms == 0 {
                if self.props.music_on || self.props.battle_on {
                    // : 10 ms in the alternative mode, else a second after battle music.
                    self.wait_ms = if self.alt_mode {
                        ALT_WAIT_MS
                    } else if self.props.battle_on {
                        BATTLE_GAP_MS
                    } else {
                        self.props.music_delay.max(1)
                    };
                    self.stamp(sys);
                }
            } else {
                // : the milliseconds the pause timer's world time has moved since the stamp.
                let elapsed = crate::battle_clock::elapsed_ms(&sys.pause_timer(), self.stamp);
                if elapsed < self.wait_ms {
                    self.wait_ms -= elapsed;
                    self.stamp(sys);
                } else {
                    self.wait_ms = 0;
                    if self.alt_mode {
                        self.play_alt(sys, true, 0);
                    } else if self.props.battle_on {
                        self.play_battle_music(sys, true);
                    } else {
                        self.play_music(sys, true);
                    }
                }
            }
        }
        if !self.alt_mode && !sys.stream_playing(self.ambience) && self.props.ambient_on && !self.ambience_failed {
            self.play_ambience(sys, true);
        }
    }

    /// CSWCAmbientSound::SetMusicDelay: the wait between tracks, kept when above 0.
    pub fn set_music_delay(&mut self, ms: i32) {
        if ms > 0 {
            self.props.music_delay = ms as u32;
        }
    }

    /// Whether the music stream is playing the file named `info` (GetFilePlaying, IsPlaying and
    /// CExoString::CompareNoCase, which returns 1 for equal strings).
    fn music_playing_is(&self, sys: &SoundSystem, info: &str) -> bool {
        sys.stream_playing(self.music) && sys.stream_file(self.music).unwrap_or("").eq_ignore_ascii_case(info)
    }

    fn ambience_playing_is(&self, sys: &SoundSystem, info: &str) -> bool {
        sys.stream_playing(self.ambience) && sys.stream_file(self.ambience).unwrap_or("").eq_ignore_ascii_case(info)
    }

    pub fn set_music_day_track(&mut self, sys: &mut SoundSystem, tables: &Tables, row: i32, _flag: u32) {
        if self.music_playing_is(sys, &self.day_music.resource.clone()) {
            self.play_music(sys, false);
        }
        self.day_music = tables.music(row);
        self.props.music_day = row;
        self.play_music(sys, true);
        self.wait_ms = 1;
    }

    pub fn set_music_night_track(&mut self, sys: &mut SoundSystem, tables: &Tables, row: i32, _flag: u32) {
        if self.music_playing_is(sys, &self.night_music.resource.clone()) {
            self.play_music(sys, false);
        }
        self.night_music = tables.music(row);
        self.props.music_night = row;
        self.play_music(sys, true);
        self.wait_ms = 1;
    }

    /// SetBattleMusicTrack: when the stream is playing the old battle track the battle
    /// music is turned off before the row is read and on again after.
    pub fn set_battle_music_track(&mut self, sys: &mut SoundSystem, tables: &Tables, row: i32) {
        let swap = self.music_playing_is(sys, &self.battle_music.resource.clone());
        if swap {
            self.play_battle_music(sys, false);
        }
        self.battle_music = tables.music(row);
        self.props.music_battle = row;
        if swap {
            self.play_battle_music(sys, true);
        }
    }

    /// SetAmbientDayTrack: an ambience playing the old day bed is turned off, the row
    /// read (ReadInfo(0, row)) and the ambience turned on.
    pub fn set_ambient_day_track(&mut self, sys: &mut SoundSystem, tables: &Tables, row: i32) {
        if self.ambience_playing_is(sys, &self.day_ambience.clone()) {
            self.play_ambience(sys, false);
        }
        self.day_ambience = tables.ambience(row);
        self.props.ambient_day = row;
        self.play_ambience(sys, true);
    }

    pub fn set_ambient_night_track(&mut self, sys: &mut SoundSystem, tables: &Tables, row: i32) {
        if self.ambience_playing_is(sys, &self.night_ambience.clone()) {
            self.play_ambience(sys, false);
        }
        self.night_ambience = tables.ambience(row);
        self.props.ambient_night = row;
        self.play_ambience(sys, true);
    }

    /// : the day bed's volume byte; a change is also put on the ambience
    /// stream when it is playing that bed.
    pub fn set_ambient_day_volume(&mut self, sys: &mut SoundSystem, volume: u8) {
        if self.props.ambient_day_volume != volume {
            if self.ambience_playing_is(sys, &self.day_ambience.clone()) {
                sys.stream_set_volume(self.ambience, volume);
            }
            self.props.ambient_day_volume = volume;
        }
    }

    pub fn set_ambient_night_volume(&mut self, sys: &mut SoundSystem, volume: u8) {
        if self.props.ambient_night_volume != volume {
            if self.ambience_playing_is(sys, &self.night_ambience.clone()) {
                sys.stream_set_volume(self.ambience, volume);
            }
            self.props.ambient_night_volume = volume;
        }
    }

    pub fn apply_message(&mut self, sys: &mut SoundSystem, tables: &Tables, minor: u8, body: &[u8]) -> u32 {
        let mut host = tsl_net::client::sheet_msgs::AmbientOnly::default();
        let Ok((answer, _)) = tsl_net::client::sheet_msgs::apply_ambient(minor, body, &mut host) else { return 0 };
        for (f, args) in &host.calls {
            self.object_call(sys, tables, *f, args);
        }
        answer
    }

    /// One call the ambient messages make on the object: a slot of CSWCAmbientSound's dispatch table by its offset
    /// or one of the two volume setters by address, with its DWORD arguments.
    pub fn object_call(&mut self, sys: &mut SoundSystem, tables: &Tables, f: u32, args: &[u32]) {
        let a = args.first().copied().unwrap_or(0);
        let b = args.get(1).copied().unwrap_or(0);
        match f {
            0x00 => self.play_music(sys, a != 0),
            0x04 => self.set_music_delay(a as i32),
            0x08 => self.set_music_day_track(sys, tables, a as i32, b),
            0x0c => self.set_music_night_track(sys, tables, a as i32, b),
            0x10 => self.play_battle_music(sys, a != 0),
            0x14 => self.set_battle_music_track(sys, tables, a as i32),
            0x18 => self.play_ambience(sys, a != 0),
            0x1c => self.set_ambient_day_track(sys, tables, a as i32),
            0x20 => self.set_ambient_night_track(sys, tables, a as i32),
            DAY_VOLUME => self.volume_message(sys, true, a),
            NIGHT_VOLUME => self.volume_message(sys, false, a),
            _ => {}
        }
    }

    fn volume_message(&mut self, sys: &mut SoundSystem, day: bool, value: u32) {
        let (stored, bed) = if day { (self.props.ambient_day_volume, self.day_ambience.clone()) } else { (self.props.ambient_night_volume, self.night_ambience.clone()) };
        if u32::from(stored) != value {
            if self.ambience_playing_is(sys, &bed) {
                sys.stream_set_volume(self.ambience, value as u8);
            }
            if day {
                self.props.ambient_day_volume = value as u8;
            } else {
                self.props.ambient_night_volume = value as u8;
            }
        }
    }

    pub fn play_alt(&mut self, sys: &mut SoundSystem, on: bool, kind: u32) {
        match kind {
            1 => self.props.music_on = on,
            2 => self.props.ambient_on = on,
            4 => self.props.battle_on = on,
            _ => {}
        }
        self.wait_ms = ALT_WAIT_MS;
        if !sys.stream_playing(self.music) {
            if !on {
                return;
            }
            let (name, restype, picked) = if self.props.battle_on {
                (self.battle_music.resource.clone(), MP3, 4)
            } else if self.props.ambient_on {
                (if self.day { self.day_ambience.clone() } else { self.night_ambience.clone() }, WAV, 2)
            } else if self.props.music_on {
                (if self.day { self.day_music.resource.clone() } else { self.night_music.resource.clone() }, MP3, 1)
            } else {
                self.wait_ms = ALT_FAILED_MS;
                self.alt_kind = 0;
                return;
            };
            if sys.stream_play(self.music, Stream::Music, &name, restype) == 0 {
                self.wait_ms = ALT_FAILED_MS;
            }
            self.alt_kind = picked;
        } else if self.alt_kind < kind {
            if on {
                sys.stream_fade_out(self.music, ALT_FADE_MS);
            }
        } else if kind == self.alt_kind && !on {
            sys.stream_fade_out(self.music, ALT_FADE_MS);
            if kind == 4 {
                let info = self.battle_music.clone();
                self.play_stinger(sys, &info);
            }
        }
    }

    /// : the music turned off (PlayMusic(0)), the battle flag cleared and the
    /// wait reset.
    pub fn stop_music(&mut self, sys: &mut SoundSystem) {
        self.play_music(sys, false);
        self.props.battle_on = false;
        self.wait_ms = 0;
    }

    /// : the music stopped as above, then the ambience: faded out
    /// (PlayAmbientSound(0)) when `immediate` is false, else its stream stopped at once with the
    /// ambient flag and the failed flag cleared.
    pub fn stop_all(&mut self, sys: &mut SoundSystem, immediate: bool) {
        self.stop_music(sys);
        if !immediate {
            self.play_ambience(sys, false);
        } else {
            sys.stream_stop(self.ambience);
            self.props.ambient_on = false;
            self.ambience_failed = false;
        }
    }

    pub fn thunder(&mut self, sys: &mut SoundSystem, distant: bool) -> Option<&'static str> {
        if !self.props.ambient_on {
            return None;
        }
        // `rand & 0x80000001`, made a signed remainder: 0 for even, 1 for odd.
        let odd = sys.rand.rand() % 2 != 0;
        let name = match (distant, odd) {
            (false, false) => THUNDER[0],
            (false, true) => THUNDER[1],
            (true, false) => THUNDER[2],
            (true, true) => THUNDER[3],
        };
        sys.play_one_shot(name, THUNDER_GROUP, None, 0.0);
        Some(name)
    }
}

#[cfg(test)]
mod tests {

}
