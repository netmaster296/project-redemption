//! Dialogue voice-over and the GUI's sounds.
//!
//! **GUI sounds**: CSWGuiManager::LoadGuiSounds reads guisounds.2da's SoundResRef
//! column into an array indexed by row (a CExoSoundSource per non-empty row, priority group 11
//! "GUI": 2 at once, interrupt); CSWGuiManager::PlayGuiSound (a signed byte index
//! -1 and anything at or past the count do nothing) calls Play on the row's source.

use std::path::PathBuf;

use tsl_formats::ResType;
use tsl_formats::twoda::TwoDA;

use crate::decode::Pcm;
use crate::files::{MP3, SoundFiles, Stream, WAV};
use crate::mixer::open_stream;
use crate::system::{SoundSystem, SourceId, State};

/// Non_Player_Chat in prioritygroups.2da: what sets on the dialogue's stream.
pub const DIALOG_VOICE_GROUP: u8 = 9;
/// GUI in prioritygroups.2da: what LoadGuiSounds sets on each GUI sound.
pub const GUI_GROUP: u8 = 11;

/// The file a voice-over resref opens, as two Plays try it: type 8 first (name
/// .wav holding MP3 behind a WAVE header, else name.mp3), then type 4 (name.wav from byte
/// 470, which only the StreamSounds files are made for: a plain PCM WAVE in StreamVoice
/// fails here and the line is silent).
pub fn open(files: &mut SoundFiles, resref: &str) -> Option<(PathBuf, ResType, Pcm)> {
    if resref.is_empty() {
        return None;
    }
    for restype in [MP3, WAV] {
        if let Some((path, pcm)) = open_stream(files, Stream::Voice, resref, restype) {
            return Some((path, restype, pcm));
        }
    }
    None
}

/// Whether the dialogue's probe finds a voice-over for the resref (CSWSDialog::SendDialogEntry's
/// fopen of `streamvoice\...` as type 8 then 4: the file exists), without decoding it.
pub fn exists(files: &mut SoundFiles, resref: &str) -> bool {
    !resref.is_empty() && (files.stream_path(Stream::Voice, resref, WAV).is_some() || files.stream_path(Stream::Voice, resref, MP3).is_some())
}

/// The dialogue window's voice-over stream.
#[derive(Default)]
pub struct DialogVoice {
    source: Option<SourceId>,
    /// The resref the last Play was given and whether it opened.
    pub resref: String,
    pub opened: bool,
    /// The sound system's clock when it started (ms).
    pub started_ms: u32,
}

impl DialogVoice {
    /// : the previous stream stopped and dropped, a new one in group 9 playing
    /// `resref`. Returns the length (ms) of the file that plays; None when neither type opens
    /// (the line is silent).
    pub fn start(&mut self, system: &mut SoundSystem, resref: &str) -> Option<u32> {
        self.stop(system);
        // CExoStreamingSoundSource(1).
        let id = system.new_stream_reserved();
        system.stream_set_group(id, DIALOG_VOICE_GROUP);
        self.source = Some(id);
        self.resref = resref.to_ascii_lowercase();
        self.started_ms = system.now_ms;
        let mut length = system.stream_play(id, Stream::Voice, resref, MP3);
        if length == 0 {
            length = system.stream_play(id, Stream::Voice, resref, WAV);
        }
        self.opened = length != 0;
        self.opened.then_some(length)
    }

    /// IsSoundPlayingInDialog's answer for the stream: it is playing and has not ended.
    pub fn playing(&self, system: &SoundSystem) -> bool {
        self.source.is_some_and(|id| system.stream_playing(id))
    }

    /// The mixer voice, to read how far it has played.
    pub fn voice(&self, system: &SoundSystem) -> Option<crate::system::VoiceId> {
        match system.stream_state(self.source?) {
            State::Playing(v) => Some(v),
            _ => None,
        }
    }

    /// StopSoundPlayingInDialog / the next line: the stream stopped and dropped.
    pub fn stop(&mut self, system: &mut SoundSystem) {
        if let Some(id) = self.source.take() {
            system.stream_remove(id);
        }
    }
}

/// guisounds.2da: row i's SoundResRef, None when the cell is empty ("****").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuiSounds {
    pub rows: Vec<Option<String>>,
}

impl GuiSounds {
    pub fn from_2da(table: &TwoDA) -> GuiSounds {
        let rows = (0..table.rows())
            .map(|r| table.get(r, "soundresref").filter(|s| !s.is_empty() && *s != "****").map(str::to_ascii_lowercase))
            .collect();
        GuiSounds { rows }
    }

    /// PlayGuiSound's index test: a signed byte, -1 and past the count do nothing; the row's
    /// resref when it has one.
    pub fn resref(&self, index: i8) -> Option<&str> {
        if index < 0 || index as usize >= self.rows.len() {
            return None;
        }
        self.rows[index as usize].as_deref()
    }

    /// CExoSoundSource::Play on the row's source: the sample in group 11, 2D (a GUI sound has
    /// no position). Returns its length in ms (0 when nothing played).
    pub fn play(&self, system: &mut SoundSystem, index: i8) -> u32 {
        match self.resref(index) {
            Some(name) => system.play_one_shot(name, GUI_GROUP, None, 0.0),
            None => 0,
        }
    }
}
