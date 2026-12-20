//! Creature sound sets and bark voice-over.
//!
//! - a server creature that is dead, or whose current hit points are below 1, plays only
//! entry 0x10 (the death cry); everything else is silent
//! - the priority group: the player creature 8, another human player's creature 9, any other
//! creature 0x11 when its appearance.2da SIZECATEGORY is below 4, else 0x10
//! - the creature's stream is dropped and a new CExoStreamingSoundSource(0) made
//! Set3D(the call's flag), SetPriorityGroup, SetPosition(the creature's position, not
//! raised) when 3D, then Play(sound, type 4, 0, 0, 0): a WAV from StreamSounds. A Play that
//! fails drops the stream.
//!
//! **Barks.** CSWGuiBarkBubble::SetBark, reached by ShowBarkBubble (from
//! CSWCObject::BarkBubble for an object, or with OBJECT_INVALID for the GUI's own
//! bubble): the previous bark stream is stopped and dropped, a new stream made (constructor
//! argument 1: StreamVoice), 3D at the object's position (raised to 0.5 above the area's
//! ground when it is lower) unless the bark is over OBJECT_INVALID, group 0x1a, volume 127
//! then Play(sound, type 8) and, if that fails, Play(sound, type 4).

use tsl_formats::twoda::TwoDA;

use crate::files::{MP3, Stream, WAV};
use crate::system::{SoundSystem, SourceId};

/// OBJECT_INVALID, the bark over no object.
pub const OBJECT_INVALID: u32 = 0x7f00_0000;
/// The player creature's sounds.
pub const PLAYER_GROUP: u8 = 8;
/// Another human player's creature (CClientExoApp::GetPlayerByGameObjectID).
pub const OTHER_PLAYER_GROUP: u8 = 9;
/// Creatures of SIZECATEGORY below 4.
pub const SMALL_CREATURE_GROUP: u8 = 0x11;
/// Creatures of SIZECATEGORY 4 and above.
pub const LARGE_CREATURE_GROUP: u8 = 0x10;
/// The bark bubble's stream.
pub const BARK_GROUP: u8 = 0x1a;
/// The death cry, the one entry a dead creature plays.
pub const DEATH_ENTRY: u16 = 0x10;

/// soundset.2da: the SSF file of each SoundSetFile row (None where the cell is empty).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundSetList {
    pub rows: Vec<Option<String>>,
}

impl SoundSetList {
    pub fn from_2da(t: &TwoDA) -> SoundSetList {
        let rows = (0..t.rows()).map(|r| t.get(r, "resref").filter(|s| !s.is_empty() && *s != "****").map(str::to_ascii_lowercase)).collect();
        SoundSetList { rows }
    }

    /// CSoundSetList::GetSoundSet as SetSoundSet uses it: the row's
    /// resref; -1, a row past the count, and an empty cell make no sound set.
    pub fn ssf(&self, row: i16) -> Option<&str> {
        if row < 0 {
            return None;
        }
        self.rows.get(row as usize)?.as_deref()
    }
}

/// The priority group PlaySoundSetSound picks.
pub fn priority_group(is_player_creature: bool, is_other_player: bool, size_category: i32) -> u8 {
    if is_player_creature {
        PLAYER_GROUP
    } else if is_other_player {
        OTHER_PLAYER_GROUP
    } else if size_category < 4 {
        SMALL_CREATURE_GROUP
    } else {
        LARGE_CREATURE_GROUP
    }
}

/// Whether PlaySoundSetSound goes on: a server creature that is dead or has fewer than one hit
/// point plays only the death cry; a creature with no server object plays everything.
/// `server`: (dead, current hit points) of the server creature.
pub fn allowed(entry: u16, server: Option<(bool, i16)>) -> bool {
    match server {
        Some((dead, hp)) if dead || hp < 1 => entry == DEATH_ENTRY,
        _ => true,
    }
}

/// What a PlaySoundSetSound call asked for, once the entry has become a sound.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceCall {
    pub sound: String,
    pub group: u8,
    pub position: Option<[f32; 3]>,
}

/// The streams of creatures' voices, by the creature's id: one each.
#[derive(Default)]
pub struct CreatureVoices {
    streams: std::collections::HashMap<u32, SourceId>,
}

impl CreatureVoices {
    /// PlaySoundSetSound's end: the creature's previous stream dropped, a new one in `group`,
    /// 3D at the creature's position when `position` is given, playing `sound` as a WAV of
    /// StreamSounds. Returns the length in ms, 0 when the file wouldn't open (the stream is
    /// then dropped too).
    pub fn play(&mut self, system: &mut SoundSystem, creature: u32, call: &VoiceCall) -> u32 {
        if let Some(old) = self.streams.remove(&creature) {
            system.stream_remove(old);
        }
        let id = system.new_stream();
        system.stream_set_3d(id, call.position.is_some());
        system.stream_set_group(id, call.group);
        if let Some(p) = call.position {
            system.stream_set_position(id, p);
        }
        let length = system.stream_play(id, Stream::Sounds, &call.sound, WAV);
        if length == 0 {
            system.stream_remove(id);
        } else {
            self.streams.insert(creature, id);
        }
        length
    }

    pub fn playing(&self, system: &SoundSystem, creature: u32) -> bool {
        self.streams.get(&creature).is_some_and(|&id| system.stream_playing(id))
    }
}

/// The bark bubble's stream.
#[derive(Default)]
pub struct BarkVoice {
    source: Option<SourceId>,
    /// The file that plays, when one does: its name and length in ms.
    pub opened: Option<(String, u32)>,
}

impl BarkVoice {
    /// SetBark's sound: the last bark's stream dropped, a new voice stream in group 0x1a at
    /// volume 127; 3D at `position` for a bark over an object (None: OBJECT_INVALID, a plain
    /// 2D stream), type 8 then type 4. Returns the length in ms of the file that plays.
    pub fn start(&mut self, system: &mut SoundSystem, sound: &str, position: Option<[f32; 3]>) -> Option<u32> {
        self.stop(system);
        // CExoStreamingSoundSource(1).
        let id = system.new_stream_reserved();
        self.source = Some(id);
        if let Some(p) = position {
            system.stream_set_3d(id, true);
            system.stream_set_position(id, p);
        }
        system.stream_set_group(id, BARK_GROUP);
        system.stream_set_volume(id, 0x7f);
        let mut length = system.stream_play(id, Stream::Voice, sound, MP3);
        if length == 0 {
            length = system.stream_play(id, Stream::Voice, sound, WAV);
        }
        self.opened = (length != 0).then(|| (sound.to_ascii_lowercase(), length));
        self.opened.as_ref().map(|o| o.1)
    }

    pub fn playing(&self, system: &SoundSystem) -> bool {
        self.source.is_some_and(|id| system.stream_playing(id))
    }

    pub fn stop(&mut self, system: &mut SoundSystem) {
        if let Some(id) = self.source.take() {
            system.stream_remove(id);
        }
        self.opened = None;
    }
}

/// SetBark's position: the object's, its height raised to 0.5 above the ground when it is
/// lower than that (`ground`: CServerExoApp::ComputeHeight at the object, None when the area
/// has none).
pub fn bark_position(object: [f32; 3], ground: Option<f32>) -> [f32; 3] {
    let mut p = object;
    if let Some(g) = ground
        && p[2] - g < 0.5
    {
        p[2] = g + 0.5;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_without_a_resref_make_no_set() {
        let mut t = TwoDA::new(vec!["label".into(), "resref".into(), "strref".into(), "gender".into(), "type".into()]);
        t.push_row("0", vec!["None".into(), "****".into(), "****".into(), "****".into(), "****".into()]);
        t.push_row("1", vec!["Droid".into(), "C_DrdAssassin".into(), "38358".into(), "0".into(), "****".into()]);
        let l = SoundSetList::from_2da(&t);
        assert_eq!(l.ssf(0), None);
        assert_eq!(l.ssf(1), Some("c_drdassassin"));
        assert_eq!(l.ssf(2), None);
        assert_eq!(l.ssf(-1), None);
    }

    #[test]
    fn the_group_is_the_players_then_a_players_then_the_size() {
        assert_eq!(priority_group(true, true, 9), 8);
        assert_eq!(priority_group(false, true, 9), 9);
        assert_eq!(priority_group(false, false, 3), 0x11);
        assert_eq!(priority_group(false, false, 4), 0x10);
    }

    #[test]
    fn a_creature_that_is_down_plays_only_its_death_cry() {
        assert!(allowed(10, None));
        assert!(allowed(10, Some((false, 1))));
        assert!(!allowed(10, Some((false, 0))));
        assert!(!allowed(14, Some((true, 12))));
        assert!(allowed(DEATH_ENTRY, Some((true, 0))));
        assert!(allowed(DEATH_ENTRY, Some((false, -3))));
    }

    #[test]
    fn a_bark_sits_at_least_half_a_metre_over_the_ground() {
        assert_eq!(bark_position([1.0, 2.0, 0.2], Some(0.0)), [1.0, 2.0, 0.5]);
        assert_eq!(bark_position([1.0, 2.0, 1.4], Some(0.0)), [1.0, 2.0, 1.4]);
        assert_eq!(bark_position([1.0, 2.0, 0.2], None), [1.0, 2.0, 0.2]);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResSsf {
    pub loaded: bool,
}

impl ResSsf {
    pub fn serviced(&mut self, has_data: bool) -> bool {
        if !has_data {
            return false;
        }
        self.loaded = true;
        true
    }

    pub fn freed(&mut self) -> bool {
        self.loaded = false;
        true
    }
}

#[cfg(test)]
mod ressf_tests {
    use super::*;

    #[test]
    fn the_ssf_resource_is_loaded_when_serviced_with_data() {
        let mut r = ResSsf::default();
        assert!(!r.serviced(false) && !r.loaded);
        assert!(r.serviced(true) && r.loaded);
        assert!(r.serviced(true) && r.loaded);
        assert!(r.freed() && !r.loaded);
    }
}
