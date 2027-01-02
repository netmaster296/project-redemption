//! Sound for redemption conversations and menus (--sound): the dialogue window's voice-over, and
//! the GUI's click and hover sounds.
//!
//! One `UiAudio` per process, kept in a thread-local like the game's single CExoSound: the
//! windows (gui.rs, play_ui.rs, talk.rs) reach it through `with`. It has its own SoundSystem
//! over the mixer `--sound` already uses for the area (or its own device when there is no
//! area: `--gui`, `--talk --window`), so priority groups 9 (the dialogue's voice-over) and 11
//! (GUI sounds) are counted apart from the area's.
//!
//! TSL_AUDIO_DEBUG=1 prints every sound it starts with the time since it opened:
//! `audio: [12.345 s] voice-over gblatton028 -> StreamVoice\...\gblatton028.wav as type 8, 2268 ms`.
//! TSL_AUDIO_NULL=1 opens no device and mixes into the air at the clock's pace, so a headless
//! run (`--screenshot`, the tests) plays and ends sounds in real time and logs the same lines.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tsl_audio::files::{self, SoundFiles};
use tsl_audio::levels::{PriorityGroups, Sliders};
use tsl_audio::mixer::{Mixer, MixerBackend};
use tsl_audio::system::SoundSystem;
use tsl_audio::voice::{self, DialogVoice, GuiSounds};
use tsl_resman::{Kind, ResMan};

pub struct UiAudio {
    mixer: Arc<Mutex<Mixer>>,
    _output: Option<tsl_audio::output::Output>,
    system: SoundSystem,
    files: SoundFiles,
    gui: GuiSounds,
    voice: DialogVoice,
    /// The windows' time in seconds, the sum of the frame times given to `frame` (a headless
    /// drive's frames are not the wall clock's).
    clock: f64,
    debug: bool,
    /// swkotor2.ini [Sound Options] "Lip Delay" (seconds added to the lip keys' times).
    lip_delay: f32,
    /// A voice-over has been started and the log has not yet said it ended.
    announced_end: bool,
    /// The bark bubble's stream, for a headless run that has no area sound to play the barks.
    bark: tsl_audio::creature::BarkVoice,
    /// No device and no shared mixer: `frame` runs the mixer itself.
    pump: bool,
    /// The title music screen's stream.
    music: Option<tsl_audio::system::SourceId>,
    /// The client app's menu music fields.
    menu: tsl_render::app_flow::App,
    /// The resref each menu or load stream (by handle) was last asked to play (CExoStreamingSoundSource::GetFilePlaying
    /// answers it, a file that did not open included).
    menu_files: Vec<(u32, Vec<u8>)>,
    /// The minigame's music source (CSWMiniGame's CExoStreamingSoundSource(1) with SetLooping(1)), made on its first Play.
    minigame_music: Option<tsl_audio::system::SourceId>,
    /// CGuiInGame's dialog ambient track stream.
    dialog_ambient: Option<tsl_audio::system::SourceId>,
    /// Previously stopped dialog ambient streams currently fading out over 500 ms; reclaimed via
    /// `stream_remove` inside `UiAudio::frame` once finished so streams never leak across dialogues.
    fading_dialog_ambients: Vec<tsl_audio::system::SourceId>,
    /// Optional Project Redemption custom drop-in dialogue voice WAV (`(voice_id, started_ms, resref)`).
    custom_voice: Option<(tsl_audio::system::VoiceId, u32, String)>,
    /// Saved playhead (ms) when `custom_voice` is paused by a movie/cutscene takeover.
    custom_voice_paused_at: Option<u32>,
    /// True while `UiAudio` holds a `MOVIE_OR_LOAD` pause frame on behalf of a movie takeover.
    takeover_paused: bool,
}

thread_local! {
    static AUDIO: RefCell<Option<UiAudio>> = const { RefCell::new(None) };
}

/// Opens the sound for the windows. `shared` is the area sound's mixer (--sound with --play) and
/// whether it has no device (TSL_AUDIO_NULL: then the windows' sound runs it); without one a
/// device of its own is opened. Quietly keeps what is installed if called again.
pub fn install(game: &Path, shared: Option<(Arc<Mutex<Mixer>>, bool)>) -> Result<(), String> {
    if active() {
        return Ok(());
    }
    let audio = UiAudio::open(game, shared)?;
    AUDIO.with(|a| *a.borrow_mut() = Some(audio));
    Ok(())
}

/// Closes the windows' sound, for `main` before it returns or exits. The device's stream (cpal) joins its thread when
/// it is dropped; left in the thread-local, it is dropped by the thread-local's destructor while the process exits,
/// after Windows has ended the other threads, and the join then panics: every run with --sound and a device ended
/// with "thread 'main' panicked at library/std/src/thread/lifecycle.rs: threads should not terminate unexpectedly"
/// and exit status 127 after its work was done. Says so once in the log when there was a sound to close.
pub fn uninstall() {
    let audio = AUDIO.with(|a| a.borrow_mut().take());
    if audio.is_some() {
        println!("sound: the windows' sound closed (the device's thread joined before the process ends)");
    }
    drop(audio);
}

/// Whether the windows' sound is open.
pub fn active() -> bool {
    AUDIO.with(|a| a.borrow().is_some())
}

/// `f` on the open sound, if there is one. Not re-entrant (a call from inside `f` finds none).
pub fn with<R>(f: impl FnOnce(&mut UiAudio) -> R) -> Option<R> {
    AUDIO.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// The install's resource manager as the GUI and voice sounds need it: chitin.key and override/.
fn resman(game: &Path) -> Result<ResMan, String> {
    let mut r = ResMan::new(game);
    r.add("HD0:CHITIN", Kind::KeyFile, 0).map_err(|e| e.to_string())?;
    r.add("OVERRIDE:", Kind::Directory, 0).map_err(|e| e.to_string())?;
    Ok(r)
}

fn table(res: &ResMan, name: &str) -> Option<tsl_formats::twoda::TwoDA> {
    let data = res.read(name, tsl_formats::ResType::from_extension("2da")?).ok().flatten()?;
    tsl_formats::twoda::TwoDA::parse(&data).ok()
}

/// "Lip Delay" from the ini's text.
pub fn lip_delay_from_ini(text: &str) -> f32 {
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_string();
        } else if section.eq_ignore_ascii_case("Sound Options")
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("Lip Delay")
        {
            return value.trim().parse().unwrap_or(0.0);
        }
    }
    0.0
}

impl UiAudio {
    fn open(game: &Path, shared: Option<(Arc<Mutex<Mixer>>, bool)>) -> Result<UiAudio, String> {
        let null = std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1");
        let mut output_none = false;
        let (mixer, output) = match shared {
            Some((m, pump)) => {
                output_none = pump;
                (m, None)
            }
            None => {
                let m = Arc::new(Mutex::new(Mixer::new(48000)));
                let output = if null { None } else { Some(tsl_audio::output::open(m.clone())?) };
                output_none = output.is_none();
                (m, output)
            }
        };
        let res = resman(game)?;
        let groups = table(&res, "prioritygroups").map(|t| PriorityGroups::from_2da(&t)).unwrap_or_default();
        let gui = table(&res, "guisounds").map(|t| GuiSounds::from_2da(&t)).unwrap_or_default();
        let ini = std::fs::read_to_string(game.join("swkotor2.ini")).unwrap_or_default();
        let sliders = Sliders::from_ini(&ini);
        let backend = MixerBackend::new(mixer.clone(), res, SoundFiles::new(game));
        let system = SoundSystem::new(Box::new(backend), groups, sliders);
        let debug = std::env::var_os("TSL_AUDIO_DEBUG").is_some_and(|v| v != "0");
        let audio = UiAudio {
            mixer,
            _output: output,
            system,
            files: SoundFiles::new(game),
            gui,
            voice: DialogVoice::default(),
            clock: 0.0,
            debug,
            lip_delay: lip_delay_from_ini(&ini),
            announced_end: true,
            bark: tsl_audio::creature::BarkVoice::default(),
            pump: output_none,
            music: None,
            menu: tsl_render::menu_music::initial(),
            menu_files: Vec::new(),
            minigame_music: None,
            dialog_ambient: None,
            fading_dialog_ambients: Vec::new(),
            custom_voice: None,
            custom_voice_paused_at: None,
            takeover_paused: false,
        };
        if debug {
            audio.log(&format!(
                "opened ({}); guisounds.2da {} rows, voice-over group {} and GUI group {}, Lip Delay {} s, voice-over slider {}",
                if audio._output.is_some() { "a device" } else { "the area's mixer or no device" },
                audio.gui.rows.len(),
                voice::DIALOG_VOICE_GROUP,
                voice::GUI_GROUP,
                audio.lip_delay,
                audio.system.sliders.voice
            ));
        }
        Ok(audio)
    }

    fn log(&self, line: &str) {
        if self.debug {
            println!("audio: [{:.3} s] {line}", self.clock);
        }
    }

    pub(crate) fn now_ms(&self) -> u32 {
        (self.clock * 1000.0) as u32
    }

    /// Once a frame of `dt` seconds: the sound engine's Render (finished sounds leave), and with
    /// no device the mixer run for the frame.
    pub fn frame(&mut self, dt: f32) {
        self.clock += f64::from(dt.clamp(0.0, 1.0));
        let now = self.now_ms();
        self.system.render(now);
        self.reclaim_fading_dialog_ambients();
        if self.pump {
            let rate = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).rate;
            let mut scratch = vec![0.0f32; 2 * (f64::from(dt.clamp(0.0, 1.0)) * rate as f64) as usize];
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).mix(&mut scratch);
        }
        if let Some((vid, started_ms, resref)) = self.custom_voice.as_ref() {
            let done = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).finished(*vid);
            if done {
                let played = f64::from(now.saturating_sub(*started_ms)) / 1000.0;
                let resref = resref.clone();
                self.custom_voice = None;
                self.announced_end = true;
                self.log(&format!("voice-over {resref} (custom WAV) over after {played:.2} s"));
            }
        }
        if !self.announced_end && !self.voice.playing(&self.system) && self.custom_voice.is_none() {
            self.announced_end = true;
            let played = f64::from(now.saturating_sub(self.voice.started_ms)) / 1000.0;
            self.log(&format!("voice-over {} over after {played:.2} s", self.voice.resref));
        }
    }

    /// guisounds.2da's rows that have a sound (for the GUI world's table).
    pub fn gui_rows(&self) -> Vec<bool> {
        self.gui.rows.iter().map(Option::is_some).collect()
    }

    /// CSWGuiManager::PlayGuiSound for table row `row`.
    pub fn gui_sound(&mut self, row: usize) {
        let now = self.now_ms();
        self.system.now_ms = now;
        let name = self.gui.resref(row.min(127) as i8).map(str::to_string);
        let length = self.gui.play(&mut self.system, row.min(127) as i8);
        match name {
            Some(n) if length > 0 => self.log(&format!("gui sound row {row} {n} ({length} ms)")),
            Some(n) => self.log(&format!("gui sound row {row} {n}: the sample could not be loaded")),
            None => self.log(&format!("gui sound row {row}: no sound")),
        }
    }

    /// CExoSoundSource's constructor (the resref), SetLooping and SetVolume: a sample source of its own, as the
    /// computer terminal's loop is (gui_computer.rs). The group is the source's default.
    pub fn sample_loop_new(&mut self, resref: &str, looping: bool, volume: u8) -> tsl_audio::system::SourceId {
        let id = self.system.new_sample();
        self.system.sample_set_resref(id, resref);
        self.system.sample_set_looping(id, looping);
        self.system.sample_set_volume(id, volume);
        self.log(&format!("sample source {resref} made (looping {looping}, volume {volume})"));
        id
    }

    /// CExoSoundSource::Play. Returns the sample's length in ms (0: it could not be loaded).
    pub fn sample_loop_play(&mut self, id: tsl_audio::system::SourceId) -> u32 {
        self.system.now_ms = self.now_ms();
        let length = self.system.sample_play(id, false);
        self.log(&format!("sample source {id} played ({length} ms)"));
        length
    }

    /// The source's Decref: CExoSoundSourceInternal::ShutDownSource, the voice off.
    pub fn sample_loop_stop(&mut self, id: tsl_audio::system::SourceId) {
        self.system.sample_stop(id);
        self.log(&format!("sample source {id} shut down"));
    }

    /// Whether the voice-over folders, Project Redemption custom drop-in `voices/` folder, or
    /// retail `StreamSounds` (e.g. T3-M4 / astromech chirps `p_t3m3_slct1` / `p_t3m3_srch`) have the resref.
    pub fn voice_exists(&mut self, resref: &str) -> bool {
        voice::exists(&mut self.files, resref)
            || tsl_render::resources::find_malachor_voice_wav(resref).is_some()
            || self.files.stream_path(files::Stream::Sounds, resref, files::WAV).is_some()
    }

    /// Current depth of the UI sound system's pause stack (must be 0 during gameplay/dialogue).
    pub fn pause_depth(&self) -> usize {
        self.system.pause.index.max(0) as usize
    }

    /// : the previous voice-over stopped, `resref` started. Returns its length in
    /// ms, or None when neither type opens (a silent line).
    pub fn voice_start(&mut self, resref: &str) -> Option<u32> {
        self.system.now_ms = self.now_ms();
        // Never allow leaked load/fade-out pause states on the UI sound system to silence dialogue voice-overs (R2-22).
        if !self.system.pause.window_inactive && self.system.pause.index > 0 {
            while self.system.pause.index > 0 {
                self.system.pause_request(0, false);
            }
            self.system.render(self.system.now_ms);
        }
        if let Some((old_vid, _, _)) = self.custom_voice.take() {
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(old_vid);
        }
        self.custom_voice_paused_at = None;
        let opened = self.voice.start(&mut self.system, resref);
        if let Some(ms) = opened {
            self.announced_end = false;
            let path = self.files.stream_path(files::Stream::Voice, resref, files::WAV).or_else(|| self.files.stream_path(files::Stream::Voice, resref, files::MP3)).map(|p| p.display().to_string()).unwrap_or_default();
            self.log(&format!("voice-over {resref} -> {path}, {ms} ms, group {}", voice::DIALOG_VOICE_GROUP));
            return Some(ms);
        }
        if let Some(wav_path) = tsl_render::resources::find_malachor_voice_wav(resref)
            .or_else(|| self.files.stream_path(files::Stream::Sounds, resref, files::WAV))
            && let Ok(bytes) = std::fs::read(&wav_path)
            && let Ok(pcm) = tsl_audio::decode::decode(&bytes)
        {
            let ms = pcm.duration_ms().max(250);
            let rate = pcm.rate;
            let g = (self.system.sliders.voice * 0.96).clamp(0.10, 1.0);
            let vid = self
                .mixer
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .start(Arc::new(pcm), rate, false, (g, g));
            let now = self.now_ms();
            self.custom_voice = Some((vid, now, resref.to_string()));
            self.announced_end = false;
            self.log(&format!("voice-over {resref} -> {} (custom/StreamSounds WAV), {ms} ms, gain {g:.2}", wav_path.display()));
            return Some(ms);
        }
        self.announced_end = true;
        self.log(&format!("voice-over {resref}: no StreamVoice or custom WAV opens; the line is silent"));
        None
    }

    /// CSWGuiBarkBubble::SetBark's sound: the last bark's stream dropped, a voice stream in group
    /// 0x1a, 3D at `at` for a bark over an object, type 8 then type 4. Logs the file that opens, or that none does. The length in
    /// ms, None when no file opens.
    pub fn bark(&mut self, sound: &str, at: Option<[f32; 3]>) -> Option<u32> {
        self.system.now_ms = self.now_ms();
        let opened = self.bark.start(&mut self.system, sound, at);
        self.log_bark(sound, at, opened);
        opened
    }

    /// CExoSound::Play3DOneShotSound(sound, at, 0.0, group, 0, 0, 0.0, 0.0): a fire-and-forget sample at the
    /// position, its length in ms (0 when it does not open). Logged with TSL_AUDIO_DEBUG.
    pub fn one_shot_3d(&mut self, sound: &str, at: [f32; 3], group: u8) -> u32 {
        self.system.now_ms = self.now_ms();
        let ms = self.system.play_one_shot_with(&tsl_audio::system::OneShot { position: Some(at), ..tsl_audio::system::OneShot::new(sound, group) });
        self.log(&format!("one-shot {sound} 3D at {:.2},{:.2},{:.2}, group {group:#x}: {ms} ms", at[0], at[1], at[2]));
        ms
    }

    /// 2D one-shot sample playback (e.g. Security unlock success/fail sound, item/GUI audio).
    pub fn one_shot_2d(&mut self, sound: &str, group: u8) -> u32 {
        self.system.now_ms = self.now_ms();
        let ms = self.system.play_one_shot_with(&tsl_audio::system::OneShot { position: None, ..tsl_audio::system::OneShot::new(sound, group) });
        self.log(&format!("one-shot {sound} 2D, group {group:#x}: {ms} ms"));
        ms
    }

    /// The minigame's music (CSWMiniGame::Go CExoStreamingSoundSource::Play(name, 8, 0, 1, 0) on the source its
    /// constructor made with SetLooping(1)): StreamMusic's file, looping; its length in ms (0 when no file opens).
    pub fn minigame_music(&mut self, file: &str) -> u32 {
        let id = match self.minigame_music {
            Some(id) => id,
            None => {
                let id = self.system.new_stream();
                self.system.stream_set_group(id, tsl_audio::levels::group::STREAMS_MUSIC);
                self.system.stream_set_looping(id, true);
                self.minigame_music = Some(id);
                id
            }
        };
        self.system.now_ms = self.now_ms();
        let length = self.system.stream_play(id, files::Stream::Music, file, files::MP3);
        self.log(&format!("minigame music {file}: {length} ms, looping"));
        length
    }

    /// The minigame's destructor deletes its music source (the stream stopped); whether one was there.
    pub fn minigame_music_stop(&mut self) -> bool {
        let Some(id) = self.minigame_music.take() else { return false };
        self.system.stream_stop(id);
        self.log("minigame music source deleted (stopped)");
        true
    }

    /// The bark's log line (also for the area sound's bark, sound.rs): which file, how long, where.
    pub fn log_bark(&mut self, sound: &str, at: Option<[f32; 3]>, opened: Option<u32>) {
        let place = match at {
            Some(p) => format!("3D at {:.2},{:.2},{:.2}", p[0], p[1], p[2]),
            None => "2D".to_string(),
        };
        match opened {
            Some(ms) => {
                let wav = self.files.stream_path(files::Stream::Voice, sound, files::WAV);
                let path = wav.or_else(|| self.files.stream_path(files::Stream::Voice, sound, files::MP3)).map(|p| p.display().to_string()).unwrap_or_default();
                self.log(&format!("bark {sound} -> {path}, {ms} ms, {place}, group {}", tsl_audio::creature::BARK_GROUP));
            }
            None => self.log(&format!("bark {sound}: no StreamVoice file opens as type 8 or 4; the bark is silent ({place})")),
        }
    }

    /// StopSoundPlayingInDialog (a skip, the next line, the end of the conversation).
    pub fn voice_stop(&mut self) {
        if let Some((vid, _, ref resref)) = self.custom_voice.take() {
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(vid);
            self.log(&format!("voice-over {resref} (custom WAV) stopped"));
        }
        self.custom_voice_paused_at = None;
        if self.voice.opened && !self.announced_end {
            self.log(&format!("voice-over {} stopped", self.voice.resref));
        }
        self.announced_end = true;
        self.voice.stop(&mut self.system);
    }

    /// IsSoundPlayingInDialog.
    pub fn voice_playing(&self) -> bool {
        if let Some((vid, _, _)) = self.custom_voice {
            if !self.mixer.lock().unwrap_or_else(|e| e.into_inner()).finished(vid) {
                return true;
            }
        }
        self.voice.playing(&self.system)
    }

    /// Seconds into the voice-over now (None when it is not playing).
    pub fn voice_elapsed(&self) -> Option<f32> {
        if let Some((vid, started_ms, _)) = self.custom_voice
            && !self.mixer.lock().unwrap_or_else(|e| e.into_inner()).finished(vid)
        {
            return Some(self.now_ms().saturating_sub(started_ms) as f32 / 1000.0);
        }
        self.voice.playing(&self.system).then(|| self.now_ms().saturating_sub(self.voice.started_ms) as f32 / 1000.0)
    }

    pub fn lip_delay(&self) -> f32 {
        self.lip_delay
    }

    pub fn voice_resref(&self) -> &str {
        &self.voice.resref
    }

    pub fn log_line(&self, line: &str) {
        self.log(line);
    }

    /// The title music screen's stream, made on first use (CExoStreamingSoundSource(0); the files
    /// are StreamMusic's, type 8 as CSWCAmbientSound::PlayMusic plays them).
    fn music_stream(&mut self) -> tsl_audio::system::SourceId {
        if let Some(m) = self.music {
            return m;
        }
        let id = self.system.new_stream();
        self.system.stream_set_group(id, tsl_audio::levels::group::STREAMS_MUSIC);
        self.system.stream_set_looping(id, false);
        self.music = Some(id);
        id
    }

    /// -> : a pause request of the sound system (tsl-audio pause.rs `pause_request`): the main menu's
    /// constructor asks for 0, the end of the pause the last game left.
    pub fn pause_request(&mut self, kind: i32, flag: bool) {
        self.system.pause_request(kind, flag);
    }

    /// Pauses or resumes all UI streams/samples and custom voice playback around a movie takeover
    /// so `dialog_ambient`, `minigame_music`, title/load music, and voice streams never bleed under
    /// full-screen cutscenes.
    pub fn pause_for_takeover(&mut self, paused: bool) {
        if paused {
            if !self.takeover_paused {
                self.takeover_paused = true;
                self.system.pause_request(tsl_audio::pause::kind::MOVIE_OR_LOAD, false);
                if let Some((vid, _, _)) = self.custom_voice.as_ref() {
                    let pos = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).pause(*vid);
                    self.custom_voice_paused_at = Some(pos);
                }
            }
        } else if self.takeover_paused {
            self.takeover_paused = false;
            self.system.pause_request(tsl_audio::pause::kind::END, false);
            if let (Some((vid, _, _)), Some(pos)) = (self.custom_voice.as_ref(), self.custom_voice_paused_at.take()) {
                self.mixer.lock().unwrap_or_else(|e| e.into_inner()).resume(*vid, pos);
            }
        }
    }

    /// Immediately stops every UI music, dialog-ambient, minigame-music, menu/load, bark, and
    /// voice stream with zero fade tail when launching a full-screen Malachor cutscene.
    pub fn silence_for_cutscene(&mut self) {
        self.voice_stop();
        self.bark.stop(&mut self.system);
        if let Some(id) = self.dialog_ambient.take() {
            self.system.stream_stop(id);
            self.system.stream_remove(id);
        }
        for id in self.fading_dialog_ambients.drain(..) {
            self.system.stream_stop(id);
            self.system.stream_remove(id);
        }
        if let Some(id) = self.minigame_music.take() {
            self.system.stream_stop(id);
            self.system.stream_remove(id);
        }
        if let Some(id) = self.music.take() {
            self.system.stream_stop(id);
            self.system.stream_remove(id);
        }
        if self.menu.menu_music != 0 {
            let id = self.menu.menu_music.saturating_sub(1) as usize;
            self.system.stream_stop(id);
            self.system.stream_remove(id);
            self.menu.menu_music = 0;
        }
        if self.menu.load_music != 0 {
            let id = self.menu.load_music.saturating_sub(1) as usize;
            self.system.stream_stop(id);
            self.system.stream_remove(id);
            self.menu.load_music = 0;
        }
        self.menu.menu_music_due = false;
        self.menu_files.clear();
    }

    /// CExoStreamingSoundSource::SetLooping on the title music's stream.
    pub fn music_set_looping(&mut self, on: bool) {
        let id = self.music_stream();
        self.system.stream_set_looping(id, on);
    }

    /// CExoStreamingSoundSource::Play(file, 8, 0, 1, 0): false when no file opens.
    pub fn music_play(&mut self, file: &str) -> bool {
        let id = self.music_stream();
        self.system.now_ms = self.now_ms();
        let length = self.system.stream_play(id, files::Stream::Music, file, files::MP3);
        self.log(&format!("title music {file}: {} ms", length));
        length > 0
    }

    /// FadeAndStopStreamingSoundSource over `ms`.
    pub fn music_fade_out(&mut self, ms: u32) {
        if let Some(id) = self.music {
            self.system.stream_fade_out(id, ms);
        }
    }

    /// CExoStreamingSoundSource::Stop(0).
    pub fn music_stop(&mut self) {
        if let Some(id) = self.music {
            self.system.stream_stop(id);
        }
    }

    /// CExoStreamingSoundSource::IsPlaying.
    pub fn music_playing(&self) -> bool {
        self.music.is_some_and(|id| self.system.stream_playing(id))
    }

    /// (the stream's end), for a stream that was started: it has stopped.
    pub fn music_ended(&self) -> bool {
        self.music.is_some_and(|id| self.system.stream_file(id).is_some() && !self.system.stream_playing(id))
    }

    /// : CExoSound's music volume as a fraction (clamped to 0..1; the stream byte is
    /// the fraction times 127 rounded).
    pub fn music_volume(&mut self, fraction: f32) {
        let f = fraction.clamp(0.0, 1.0);
        let byte = (f * 127.0).round() as u8;
        if let Some(id) = self.music {
            self.system.stream_set_volume(id, byte);
        }
    }

    /// Reclaims any faded-out dialog ambient stream sources once they stop playing so
    /// `SoundSystem::streams` and open stream handles never leak across long sessions.
    fn reclaim_fading_dialog_ambients(&mut self) {
        let mut keep = Vec::with_capacity(self.fading_dialog_ambients.len());
        for id in self.fading_dialog_ambients.drain(..) {
            if self.system.stream_playing(id) {
                keep.push(id);
            } else {
                self.system.stream_remove(id);
            }
        }
        self.fading_dialog_ambients = keep;
    }

    /// CGuiInGame::LoadAmbientTrackForDialog: streams a DLG's `AmbientTrack` (e.g.
    /// `mus_sbat_260` on HK-50 emergence, `mus_s_kreiadark` on intro, `mus_s_revel` on Peragus
    /// T3-M4 comm contact, `mus_sion` on Harbinger arrival) once (`Play(resref, 8, 0, 1, 0)` where
    /// Miles loop_count 1 = one-shot, non-looping) on priority group 4
    /// (`LOOPING_AREAWIDE_AMBIENTS`, unducked during conversation) using a reserved stream
    /// (`CExoStreamingSoundSource(1)`) so consecutive dialogues never exhaust `streams_free()`.
    pub fn dialog_ambient(&mut self, name: &str) -> u32 {
        self.system.now_ms = self.now_ms();
        if !self.system.pause.window_inactive && self.system.pause.index > 0 {
            while self.system.pause.index > 0 {
                self.system.pause_request(0, false);
            }
            self.system.render(self.system.now_ms);
        }
        self.dialog_ambient_stop();
        self.reclaim_fading_dialog_ambients();
        let id = self.system.new_stream_reserved();
        self.system.stream_set_group(id, tsl_audio::levels::group::LOOPING_AREAWIDE_AMBIENTS);
        self.system.stream_set_looping(id, false);
        let mut ms = 0;
        'probe: for dir in [files::Stream::Sounds, files::Stream::Music] {
            for ext in [files::WAV, files::MP3] {
                ms = self.system.stream_play(id, dir, name, ext);
                if ms > 0 {
                    break 'probe;
                }
            }
        }
        if ms > 0 {
            self.dialog_ambient = Some(id);
            self.log(&format!("dialog ambient {name}: {ms} ms (group 4, one-shot, reserved)"));
        } else {
            self.system.stream_remove(id);
            self.log(&format!("dialog ambient {name}: no StreamSounds/StreamMusic file opened"));
        }
        ms
    }

    /// Stops any active dialog ambient track (fading out smoothly over 500 ms and reclaiming the
    /// stream handle once finished).
    pub fn dialog_ambient_stop(&mut self) -> bool {
        let Some(id) = self.dialog_ambient.take() else { return false };
        self.system.now_ms = self.now_ms();
        if self.system.stream_playing(id) {
            self.system.stream_fade_out(id, 500);
            self.fading_dialog_ambients.push(id);
        } else {
            self.system.stream_remove(id);
        }
        true
    }

    #[cfg(test)]
    pub fn open_silent(game: &Path) -> Result<UiAudio, String> {
        let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
        UiAudio::open(game, Some((mixer, true)))
    }

    #[cfg(test)]
    pub fn dialog_ambient_looping(&self) -> Option<bool> {
        let id = self.dialog_ambient?;
        self.system.stream(id).map(|s| s.looping)
    }

    #[cfg(test)]
    pub fn dialog_ambient_playing(&self) -> bool {
        self.dialog_ambient.is_some_and(|id| self.system.stream_playing(id))
    }

    #[cfg(test)]
    pub fn streams_free_count(&self) -> i32 {
        self.system.streams_free()
    }

    #[cfg(test)]
    pub fn fading_dialog_ambient_count(&self) -> usize {
        self.fading_dialog_ambients.len()
    }
}

impl UiAudio {
    /// Updates the UI sound system's 3D listener so 3D one-shots routed through `UiAudio`
    /// (container open/close, bark bubbles, use-client sounds) pan and attenuate relative to the camera.
    pub fn set_listener(&mut self, listener: tsl_audio::levels::Listener) {
        self.system.set_listener(listener);
    }

    /// what the Options screen's Music slider calls: the music slider stored and
    /// live, every playing level set again. A menu music stream already playing follows it.
    pub fn music_slider(&mut self, v: f32) {
        self.system.set_music_volume(v, false);
        println!("menu music: ({v}, 0): the music slider is {}", self.system.sliders.music);
    }

    pub fn voice_slider(&mut self, v: f32) {
        self.system.set_voice_volume(v);
    }

    pub fn effects_slider(&mut self, v: f32) {
        self.system.set_effects_volume(v);
    }
}

/// What the engine does to the menu music at `event` (menu_music.rs), through the open sound: one log line naming the game's
/// functions, the state before and after and each stream call between. Without `--sound` nothing happens and nothing
/// is printed. The sound's own waits (the engine renders the sound engine while it fades, and
/// FadeAndStopStreamingSoundSource) take their time here too: the window or the headless run stands still that long
/// as the game's main loop does.
pub fn menu_event(event: tsl_render::menu_music::Event) {
    with(|a| {
        let mut app = std::mem::take(&mut a.menu);
        let before = describe(&app);
        let mut host = MenuHost { a, ops: Vec::new(), last: std::time::Instant::now(), renders: 0, waited: 0 };
        tsl_render::menu_music::on_event(&mut app, &mut host, event);
        let MenuHost { a, ops, renders, waited, .. } = host;
        let after = describe(&app);
        let calls = if ops.is_empty() { "no stream call: left as it is".to_string() } else { ops.join("; ") };
        let rendered = if renders > 0 { format!("CExoSound::Render {renders} times over {waited} ms") } else { String::new() };
        println!("menu music: {}: [{before}] {calls}{rendered} [{after}]", event.exe());
        a.menu = app;
    });
}

/// New Game's event, after the class selection's constructor stored the module name "classsel"'s picture and
/// load music name (`names` does that against the install's tables, menu_music::class_selection_names). Without
/// `--sound` nothing happens and `names` is not called.
pub fn menu_new_game(names: impl FnOnce(&mut tsl_render::app_flow::App)) {
    let have = with(|a| names(&mut a.menu)).is_some();
    if have {
        menu_event(tsl_render::menu_music::Event::NewGame);
    }
}

/// ShowLoadScreen's StartLoadMusic for `module` (play_ui.rs `show_loading` when the call asks for the music): the picture and the
/// load music name the module's row of loadscreens.2da gives are stored ( and GetLoadMusicByModuleName, `read` gets a
/// resource by name and extension), then the game's StartLoadMusic runs through the open sound and `ui: load music NAME` says
/// what plays. Without `--sound` nothing happens.
pub fn load_screen_music(module: &str, read: &dyn Fn(&str, &str) -> Option<Vec<u8>>) {
    struct Exists<'a>(&'a dyn Fn(&str, &str) -> Option<Vec<u8>>);
    impl tsl_render::app_flow::Resources for Exists<'_> {
        fn exists(&mut self, name: &[u8], res_type: u16) -> bool {
            let ext = match res_type {
                3 => "tga",
                0xbbf => "tpc",
                8 => "wav",
                _ => return false,
            };
            (self.0)(&String::from_utf8_lossy(name), ext).is_some()
        }
    }
    if !active() {
        return;
    }
    let Some(table) = read("loadscreens", "2da").and_then(|d| tsl_world::c2da::C2da::load(&d).ok()) else {
        println!("ui: load music: loadscreens.2da does not load: no load music for {module}");
        return;
    };
    let name = with(|a| {
        tsl_render::app_flow::set_load_picture(&mut a.menu, &table, &mut Exists(read), module.as_bytes());
        a.menu.load_music_name = tsl_render::app_flow::load_music_by_module_name(&table, &mut Exists(read), module.as_bytes());
        String::from_utf8_lossy(&a.menu.load_music_name).into_owned()
    })
    .unwrap_or_default();
    menu_event(tsl_render::menu_music::Event::LoadScreenShown);
    println!("ui: load music {}", if name.is_empty() { "none (the row names none)" } else { name.as_str() });
}

/// HideLoadScreen: the load music stops (the module's own music takes over) and the pause state pushed by
/// ShowLoadScreen is popped so dialogue voice streams and SFX resume normally.
pub fn load_screen_music_stop() {
    if active() {
        menu_event(tsl_render::menu_music::Event::LoadScreenHidden);
        with(|a| {
            // Drain all stacked load/fade-out pause states pushed by New Game / ShowLoadScreen / StartLoadMusic (R2-22).
            let now = a.now_ms();
            a.system.now_ms = now;
            while a.system.pause.index > 0 {
                a.system.pause_request(0, false);
            }
            a.system.render(now);
        });
    }
}

/// Immediately stops and frees any menu, load, or title music streams in this process and clears
/// the UI mixer so no menu audio bleeds while a launched game subprocess runs.
pub fn stop_menu_music() {
    with(|a| {
        if a.menu.menu_music != 0 {
            let id = a.menu.menu_music.saturating_sub(1) as usize;
            a.system.stream_stop(id);
            a.system.stream_remove(id);
            a.menu.menu_music = 0;
        }
        if a.menu.load_music != 0 {
            let id = a.menu.load_music.saturating_sub(1) as usize;
            a.system.stream_stop(id);
            a.system.stream_remove(id);
            a.menu.load_music = 0;
        }
        if let Some(id) = a.music.take() {
            a.system.stream_stop(id);
            a.system.stream_remove(id);
        }
        a.menu.menu_music_due = false;
        a.menu_files.clear();
        a.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear();
    });
}

/// The menu and load music fields as a log reads them.
fn describe(app: &tsl_render::app_flow::App) -> String {
    let source = |s: u32| if s == 0 { "none".to_string() } else { s.to_string() };
    let name = String::from_utf8_lossy(&app.load_music_name);
    format!("due {}, menu source {}, load source {}", app.menu_music_due, source(app.menu_music), source(app.load_music))
}

/// app_flow's `Host` over the open sound, for the menu music's calls only: the stream calls go to a source of the
/// system (handle = its id + 1; 0 is no source), the rest of the trait is what the menu music never asks.
struct MenuHost<'a> {
    a: &'a mut UiAudio,
    ops: Vec<String>,
    /// The real time of the last Render, so the window's clock follows the wall clock through a wait.
    last: std::time::Instant,
    renders: u32,
    waited: u32,
}

impl MenuHost<'_> {
    fn id(source: u32) -> tsl_audio::system::SourceId {
        source.saturating_sub(1) as usize
    }
}

impl tsl_render::app_flow::Host for MenuHost<'_> {
    fn sound_engine(&self) -> bool {
        true
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.a.system.pause_request(state as i32, flag != 0);
        self.ops.push(format!("({state}, {flag}) (the request stack)"));
    }
    fn stream_new(&mut self, kind: u32) -> u32 {
        let id = if kind != 0 { self.a.system.new_stream_reserved() } else { self.a.system.new_stream() };
        self.ops.push(format!("CExoStreamingSoundSource ({kind}) -> source {}", id + 1));
        id as u32 + 1
    }
    fn stream_set_looping(&mut self, source: u32, on: u32) {
        self.a.system.stream_set_looping(Self::id(source), on != 0);
        self.ops.push(format!("SetLooping ({on})"));
    }
    fn stream_set_volume(&mut self, source: u32, volume: u8) {
        self.a.system.stream_set_volume(Self::id(source), volume);
        self.ops.push(format!("SetVolume ({volume})"));
    }
    fn stream_set_priority_group(&mut self, source: u32, group: u8) {
        self.a.system.stream_set_group(Self::id(source), group);
        let volume = self.a.system.groups.get(group).volume;
        self.ops.push(format!("SetPriorityGroup ({group}), the group's volume {volume}"));
    }
    fn stream_play(&mut self, source: u32, resref: &[u8], kind: u32, a: u32, b: u32, c: u32) {
        let name = String::from_utf8_lossy(resref).to_string();
        self.a.menu_files.retain(|(s, _)| *s != source);
        self.a.menu_files.push((source, resref.to_vec()));
        self.a.system.now_ms = self.a.now_ms();
        let length = self.a.system.stream_play(Self::id(source), files::Stream::Music, &name, files::MP3);
        let slider = self.a.system.sliders.music;
        if length > 0 {
            self.ops.push(format!("Play ({name}, {kind}, {a}, {b}, {c}): {length} ms, looping, the Music Volume slider {slider}"));
        } else {
            self.ops.push(format!("Play ({name}, {kind}, {a}, {b}, {c}): no StreamMusic file opens, silent"));
        }
    }
    fn stream_is_playing(&mut self, source: u32) -> bool {
        self.a.system.stream_playing(Self::id(source))
    }
    fn stream_resume(&mut self, source: u32) {
        self.a.system.stream_resume(Self::id(source));
        self.ops.push("Resume".to_string());
    }
    fn stream_file_playing(&mut self, source: u32) -> Vec<u8> {
        self.a.menu_files.iter().find(|(s, _)| *s == source).map(|(_, f)| f.clone()).unwrap_or_default()
    }
    fn stream_stop(&mut self, source: u32, arg: u32) {
        self.a.system.stream_stop(Self::id(source));
        self.ops.push(format!("Stop ({arg}) on source {source}"));
    }
    fn stream_free(&mut self, source: u32) {
        self.a.system.stream_remove(Self::id(source));
        self.a.menu_files.retain(|(s, _)| *s != source);
        self.ops.push(format!("the source {source} destroyed"));
    }
    fn stream_fade(&mut self, source: u32, ms: u32) {
        self.a.system.now_ms = self.a.now_ms();
        self.a.system.stream_fade_out(Self::id(source), ms);
        self.ops.push(format!(": fade source {source} out over {ms} ms"));
    }
    fn sound_render(&mut self) {
        // Clock rule (frame_clock.rs): --gui only, the game's wall clock; the fades wait their real time as the game's do.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let dt = self.last.elapsed().as_secs_f32();
        self.last = std::time::Instant::now();
        self.a.frame(dt);
        self.renders += 1;
        self.waited += (dt * 1000.0).round() as u32;
    }
    fn now_ms(&mut self) -> u32 {
        self.a.now_ms()
    }
    fn low_res_timer(&mut self) -> u32 {
        self.a.now_ms()
    }
    // The load screen's and the hints' calls: the menu music asks none of them.
    fn server_app(&self) -> bool {
        false
    }
    fn server_internal(&self) -> bool {
        false
    }
    fn server_module_name(&mut self) -> Vec<u8> {
        Vec::new()
    }
    fn module_is_story(&mut self, _module: &[u8]) -> bool {
        false
    }
    fn ini_read(&mut self, _file: &str, _section: &str, _key: &str) -> Vec<u8> {
        Vec::new()
    }
    fn ini_write_int(&mut self, _value: i32, _file: &str, _section: &str, _key: &str) {}
    fn load_2da(&mut self, _name: &str) -> Option<tsl_world::c2da::C2da> {
        None
    }
    fn set_hint_text(&mut self, _strref: i32) {}
}

/// The install's voice-over path for a resref, for the terminal's `--talk` (no audio device).
pub fn voice_file(game: &Path, resref: &str) -> Option<(PathBuf, u32)> {
    let mut f = SoundFiles::new(game);
    let (path, _, pcm) = voice::open(&mut f, resref)?;
    Some((path, pcm.duration_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lip_delay_is_read_from_the_sound_options_section() {
        assert_eq!(lip_delay_from_ini("[Game Options]\nLip Delay=0.5\n[Sound Options]\nMusic Volume=80\nLip Delay=0.25\n"), 0.25);
        assert_eq!(lip_delay_from_ini("[Sound Options]\nMusic Volume=80\n"), 0.0);
        assert_eq!(lip_delay_from_ini("[Sound Options]\nlip delay = x\n"), 0.0);
    }

    #[test]
    fn the_files_module_is_the_one_in_use() {
        // voice_path is what the dialogue's folders are named by.
        assert_eq!(files::voice_path("gblatton028"), "gbl/atton/gblatton028");
    }

    #[test]
    fn dialog_ambient_survives_more_than_eight_consecutive_tracks_including_101t3m4_mus_s_revel() {
        let Some(game) = tsl_render::discover_install().filter(|g| g.join("chitin.key").is_file()) else {
            return;
        };
        let mut audio = UiAudio::open_silent(&game).expect("open silent UiAudio");
        let initial_free = audio.streams_free_count();
        assert!(initial_free >= 8, "expected >= 8 free non-reserved streams, got {initial_free}");

        // Exact Prologue (001ebo + 002ebo) -> Peragus (101per) AmbientTrack sequence where the
        // 9th track is 101t3m4.dlg's `mus_s_revel` (previously silenced when non-reserved streams
        // leaked and exhausted all 8 slots), plus 3 extra cycles to prove unbounded stability.
        let sequence = [
            "mus_s_kreiadark",
            "mus_s_romance",
            "mus_s_lightshort",
            "mus_sbat_260",
            "mus_s_misc",
            "mus_s_negative",
            "mus_kreia",
            "mus_s_telepathy",
            "mus_s_revel",
            "mus_s_revel",
            "mus_s_negative",
            "mus_s_revel",
        ];
        for (i, track) in sequence.iter().enumerate() {
            let ms = audio.dialog_ambient(track);
            assert!(
                ms > 0,
                "dialog_ambient #{i} ({track}) must open and play (got 0 ms; free={})",
                audio.streams_free_count()
            );
            assert!(audio.dialog_ambient_playing(), "dialog_ambient #{i} ({track}) must be actively playing");
            assert_eq!(audio.dialog_ambient_looping(), Some(false), "{track} must play one-shot");
            if *track == "mus_s_revel" {
                assert!(ms >= 10_000, "mus_s_revel should be ~12.7s, got {ms} ms");
            }
            assert_eq!(
                audio.streams_free_count(),
                initial_free,
                "reserved dialog_ambient must never leak non-reserved stream slots (step {i})"
            );
            audio.dialog_ambient_stop();
            for _ in 0..8 {
                audio.frame(0.1);
            }
            assert_eq!(
                audio.fading_dialog_ambient_count(),
                0,
                "faded dialog_ambient stream must be reclaimed after 500 ms fade (step {i})"
            );
        }
    }
}
