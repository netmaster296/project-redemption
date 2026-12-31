//! redemption --sound: the area's music, ambience and sound objects through tsl-audio, heard from
//! where the game puts its listener. Every creature's footsteps come from the scene's standalone footstep
//! as sound calls.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use glam::Vec3;
use tsl_audio::area::{AreaData, AreaSound};
use tsl_audio::levels::{LISTENER_TOWARD_LEADER, Listener, PriorityGroups, Sliders};
use tsl_audio::mixer::{Mixer, MixerBackend};
use tsl_audio::occlusion::Occluder;
use tsl_audio::system::SoundSystem;
use tsl_formats::ResType;
use tsl_render::camera::Camera;
use tsl_render::resources::Resources;
use tsl_render::scene::Scene;
use tsl_render::window::Play;

/// What `--sound` keeps between frames.
pub struct Sound {
    game: std::path::PathBuf,
    mixer: Arc<Mutex<Mixer>>,
    _output: Option<tsl_audio::output::Output>,
    system: SoundSystem,
    area: AreaSound,
    /// The area's walkmesh (the camera's room, the surface under the player's feet) and its
    /// layout's room names.
    walkmesh: Option<tsl_walkmesh::Area>,
    rooms: Vec<String>,
    started: Instant,
    info: bool,
    /// The weather's thunder one-shots played so far (src/weather.rs).
    thunder_seen: usize,
    /// The visual effects' sounds played so far (src/vfx.rs SoundEvent) and their looping
    /// sources by the effect's source id.
    vfx_seen: usize,
    vfx_loops: std::collections::HashMap<u32, tsl_audio::system::SourceId>,
    /// Deduplication state preventing multi-target Force Storm / Force Wave casts from stacking
    /// 8-12 identical VFX sounds in phase (+18..22 dB clipping).
    vfx_once_last_ms: std::collections::HashMap<String, u32>,
    vfx_loop_shared: std::collections::HashMap<String, (tsl_audio::system::SourceId, Vec<u32>)>,
    vfx_loop_name_by_id: std::collections::HashMap<u32, String>,
    /// Live Force-power VFX loudness multiplier (`0.0..=1.0`, controlled by Audio slider; default 0.50).
    force_sfx_scale: f32,
    /// Rolling/hovering creature looping walk sounds indexed by creature object id:
    /// `(resref, source, last_pitch_scale, last_seen_ms)`.
    walk_loops: std::collections::HashMap<u32, (String, tsl_audio::system::SourceId, f32, u32)>,
    /// Persistent 2D stereo looping sound channels (swoop engines, boost afterburner, wind, drift):
    /// `(resref, source, last_volume, last_pitch_scale)`.
    loops_2d: std::collections::HashMap<u32, (String, tsl_audio::system::SourceId, u8, f32)>,
    /// The creature, combat and bark sounds (src/creature_sound.rs): the tables, the creatures'
    /// voice streams and the bark bubble's.
    creature_tables: tsl_render::creature_sound::Tables,
    voices: tsl_audio::creature::CreatureVoices,
    bark: tsl_audio::creature::BarkVoice,
    /// musictable.2da and ambientsound.2da, for the area sound's track setters.
    tables: tsl_audio::ambient::Tables,
    /// The server's CSWSAmbientSound for the area (tsl-world's `ServerAmbient`), made at the first script call from the
    /// client's copy: both read the GIT's AreaProperties and every change goes through
    /// the server first, so in a game of one player they hold the same values.
    server_ambient: Option<tsl_world::area_objects_life::ServerAmbient>,
    /// Custom sample-accurate looping WAV music voice (e.g. `bridge_malachor_loop.wav` on `154har`),
    /// along with its backing path, base music gain, and dialogue-duck state.
    custom_music: Option<tsl_audio::system::VoiceId>,
    custom_music_path: Option<std::path::PathBuf>,
    custom_music_gain: f32,
    custom_music_ducked: bool,
    /// Active one-shot overheard bridge comms voice (`pr_mal_rad_*.wav`), stopped cleanly on dialogue/exit.
    custom_chatter: Option<tsl_audio::system::VoiceId>,
    custom_chatter_gain_scale: f32,
    /// True while `Sound` holds a `MOVIE_OR_LOAD` takeover pause covering custom mixer voices and `UiAudio`.
    movie_paused: bool,
    /// Saved playhead (ms) when `custom_music` is paused during a movie takeover.
    custom_music_paused_at: Option<u32>,
}

/// The server's player list as the ambient setters walk it: one player, its creature in the area (
/// test), the frames kept.
struct OnePlayer {
    area: u32,
    frames: Vec<Vec<u8>>,
}

impl tsl_world::area_objects_life::Players for OnePlayer {
    fn sws_message(&mut self) -> bool {
        true
    }
    fn player_list(&mut self) -> Option<Vec<tsl_world::area_objects_life::Player>> {
        Some(vec![tsl_world::area_objects_life::Player { id: 0, creature: true, area: Some(tsl_world::ObjectId(self.area)) }])
    }
    fn send(&mut self, _player: u32, frame: Vec<u8>) {
        self.frames.push(frame);
    }
}

/// The client's sound objects as the 0x17 handler asks for them (GetSoundObjectByGameObjectID) and what it does.
struct SoundObjects<'a> {
    objects: &'a mut [tsl_audio::object::SoundObject],
    system: &'a mut SoundSystem,
    lines: Vec<String>,
}

impl tsl_net::client::session_apply::SessionHost for SoundObjects<'_> {
    fn has_server(&mut self) -> bool {
        true
    }
    fn internal_188(&mut self) -> u32 {
        0
    }
    fn internal_240(&mut self) -> u32 {
        0
    }
    fn has_module(&mut self) -> bool {
        true
    }
    fn has_sound_object(&mut self, id: u32) -> bool {
        let found = self.objects.iter().any(|o| o.id == id & 0x7fff_ffff);
        if !found {
            self.lines.push(format!("sound: a sound object message for {:#x}: the client has no such sound object (GetSoundObjectByGameObjectID): nothing done", id & 0x7fff_ffff));
        }
        found
    }
    fn step(&mut self, step: tsl_net::client::session_apply::SessionStep) {
        use tsl_net::client::session_apply::SessionStep;
        let (id, minor, at) = match step {
            SessionStep::SoundStart(id) => (id, 2, None),
            SessionStep::SoundStop(id) => (id, 3, None),
            SessionStep::SoundPosition(id, p) => (id, 5, Some(p.map(f32::from_bits))),
            _ => return,
        };
        let Some(o) = self.objects.iter_mut().find(|o| o.id == id & 0x7fff_ffff) else { return };
        match (minor, at) {
            (2, _) => {
                o.play(self.system);
                self.lines.push(format!("sound: sound object {:#x} ({}) started", o.id, o.tag));
            }
            (3, _) => {
                o.stop(self.system);
                self.lines.push(format!("sound: sound object {:#x} ({}) stopped (0x17/3: CSWCSoundObject::Stop)", o.id, o.tag));
            }
            (_, Some(p)) => {
                o.move_to(self.system, p);
                self.lines.push(format!("sound: sound object {:#x} ({}) moved to {:?} (elevation {:.2})", o.id, o.tag, o.position, o.elevation));
            }
            _ => {}
        }
    }
}

/// Group-volume scale for custom looping WAV scores (e.g. `bridge_malachor_loop.wav`) matching
/// vanilla KOTOR II `prioritygroups.2da` `STREAMS_MUSIC` (`64 / 127 ≈ 0.504`) so custom scores
/// sit at the exact same level as retail module music instead of blasting +6 dB hotter.
const CUSTOM_MUSIC_GROUP_SCALE: f32 = 0.52;

impl Sound {
    /// Selects an authentic KOTOR II battle track row from `ambientmusic.2da` when the active
    /// area's GIT `MusicBattle` is empty (e.g. peaceful hubs like `601dan` when sparring or fighting).
    /// Prefers a planet-matched `mus_bat_X00` track (e.g. `mus_a_601` -> `mus_bat_600`), then
    /// `mus_bat_600`, then the first `mus_bat_*` row in the table.
    fn pick_fallback_battle_track(tables: &tsl_audio::ambient::Tables, day_resource: &str) -> Option<u32> {
        let music = tables.music.as_deref()?;
        let planet_digit = day_resource
            .to_ascii_lowercase()
            .split('_')
            .find_map(|tok| {
                let b = tok.as_bytes();
                (b.len() >= 3 && b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2].is_ascii_digit())
                    .then_some(b[0] as char)
            });
        let preferred_planet = planet_digit.map(|d| format!("mus_bat_{d}00"));
        let mut first_bat: Option<u32> = None;
        let mut dantooine_bat: Option<u32> = None;
        for row in 0..music.rows() {
            let Some(res) = music.get(row, "Resource") else { continue };
            let r = res.trim().to_ascii_lowercase();
            if r.is_empty() || r == "****" {
                continue;
            }
            if let Some(ref pref) = preferred_planet
                && r == *pref
            {
                return Some(row as u32);
            }
            if r == "mus_bat_600" && dantooine_bat.is_none() {
                dantooine_bat = Some(row as u32);
            }
            if r.starts_with("mus_bat_") && first_bat.is_none() {
                first_bat = Some(row as u32);
            }
        }
        dantooine_bat.or(first_bat)
    }

    /// A script's call on the area's music or ambience: the server's setter on its copy (only a change is sent where
    /// the game's setter compares), then each 0x28 frame it sends applied by the client's handler.
    fn area_script(&mut self, call: tsl_render::sound_calls::AreaCall) {
        use tsl_render::sound_calls::AreaCall;
        let props = self.area.ambient.props;
        let server = self.server_ambient.get_or_insert_with(|| {
            let mut s = tsl_world::area_objects_life::ServerAmbient::new(1);
            s.music_on = props.music_on as u32;
            s.music_delay = props.music_delay;
            s.music_day = props.music_day as u32;
            s.music_night = props.music_night as u32;
            s.battle_on = props.battle_on as u32;
            s.music_battle = props.music_battle as u32;
            s.ambient_on = props.ambient_on as u32;
            s.ambient_day = props.ambient_day as u32;
            s.ambient_night = props.ambient_night as u32;
            s.ambient_day_volume = props.ambient_day_volume;
            s.ambient_night_volume = props.ambient_night_volume;
            s
        });
        let mut players = OnePlayer { area: server.area, frames: Vec::new() };
        match call {
            AreaCall::Music(on) => {
                if on && self.custom_music.is_some() {
                    return;
                }
                server.play_music(&mut players, on as u32);
            }
            AreaCall::Battle(on) => {
                if on && self.custom_music.is_some() {
                    return;
                }
                if on && self.area.ambient.battle_music.resource.is_empty() {
                    if let Some(row) = Self::pick_fallback_battle_track(&self.tables, &self.area.ambient.day_music.resource) {
                        server.set_battle_music_track(&mut players, row);
                    }
                }
                server.play_battle_music(&mut players, on as u32);
            }
            AreaCall::Ambience(on) => server.play_ambient_sound(&mut players, on as u32),
            AreaCall::MusicDelay(ms) => server.set_music_delay(&mut players, ms as u32),
            AreaCall::MusicDay(row, b) => server.set_music_day_track(&mut players, row as u32, b as u32),
            AreaCall::MusicNight(row, b) => server.set_music_night_track(&mut players, row as u32, b as u32),
            AreaCall::BattleTrack(row) => server.set_battle_music_track(&mut players, row as u32),
            AreaCall::AmbienceDay(row) => server.set_ambient_day_track(&mut players, row as u32),
            AreaCall::AmbienceNight(row) => server.set_ambient_night_track(&mut players, row as u32),
            AreaCall::AmbienceDayVolume(v) => server.set_ambient_day_volume(&mut players, v),
            AreaCall::AmbienceNightVolume(v) => server.set_ambient_night_volume(&mut players, v),
        }
        if players.frames.is_empty() {
            println!("sound: {call:?}: the server's CSWSAmbientSound holds that already: nothing sent (its setter sends only a change)");
        }
        for frame in players.frames {
            let (minor, body) = (frame.get(2).copied().unwrap_or(0), frame.get(3..).unwrap_or(&[]));
            let answer = self.area.ambient.apply_message(&mut self.system, &self.tables, minor, body);
            let a = &self.area.ambient;
            println!(
                "sound: {call:?}: 0x28/{minor} applied by the client ({answer}): music {:?} / {:?} (on {}), battle {:?}, delay {} ms, ambience {:?} / {:?}",
                a.day_music.resource, a.night_music.resource, a.props.music_on, a.battle_music.resource, a.props.music_delay, a.day_ambience, a.night_ambience
            );
        }
    }

    /// A 0x17 frame: the client's handler on the area's sound objects.
    fn sound_message(&mut self, frame: &[u8]) {
        let (Some(&major), Some(&minor)) = (frame.get(1), frame.get(2)) else { return };
        if major != 0x17 {
            println!("sound: a frame of major {major:#x} for the sound objects: not one of theirs");
            return;
        }
        let mut host = SoundObjects { objects: &mut self.area.objects, system: &mut self.system, lines: Vec::new() };
        let (ok, _) = tsl_net::client::session_apply::apply_sound(minor, frame.get(3..).unwrap_or(&[]), &mut host);
        for line in host.lines {
            println!("{line}");
        }
        if !ok {
            println!("sound: 0x17/{minor}: the client's handler refused the frame (a read past its end or bytes left over)");
        }
    }
}

/// GetObstructionFactor over the area's rooms: tsl-walkmesh's lift
/// with no doors or placeables in the viewer's line of sight and the wall clock since the process
/// started as the game's (its 100 ms cut-off: a slow walk returns what it has).
pub struct WalkmeshOccluder {
    pub walkmesh: tsl_walkmesh::Area,
}

/// The obstruction's world: the rooms only.
struct RoomsOnly<'a> {
    area: &'a tsl_walkmesh::Area,
}

impl tsl_walkmesh::area_rest::ObstructionWorld for RoomsOnly<'_> {
    fn has_area(&mut self) -> bool {
        true
    }
    fn clear_line_of_sight(&mut self, from: [f32; 3], to: [f32; 3], _: u32, _: u32) -> tsl_walkmesh::Checked<tsl_walkmesh::LineOfSight> {
        let (clear, point) = tsl_walkmesh::clear_line_of_sight(self.area, from, to, true, None)?;
        Ok(tsl_walkmesh::LineOfSight { clear, point, blocker: None })
    }
    fn blocker(&mut self, _: u32) -> Option<(bool, bool)> {
        None
    }
    fn now_ms(&mut self) -> u32 {
        // Clock rule (frame_clock.rs): the game's wall clock, a window's area sound only.
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_millis() as u32
    }
}

impl Occluder for WalkmeshOccluder {
    fn obstruction(&mut self, from: [f32; 3], to: [f32; 3]) -> f32 {
        tsl_walkmesh::area_rest::obstruction_factor(&mut RoomsOnly { area: &self.walkmesh }, from, to).unwrap_or(0.0)
    }
}

/// The priority group of the visual effects' sounds (StartVisualEffect: 13, both the one-shot
/// Play3DOneShotSound and the looping source's SetPriorityGroup).
const VFX_GROUP: u8 = 13;

/// A saved game's GIT for its current module.
pub fn saved_git(save: &tsl_formats::save::Save) -> Option<Vec<u8>> {
    let state = save.current_module().ok().flatten()?;
    let entry = state.erf.entries.iter().find(|e| e.restype == ResType(2023))?;
    state.erf.read(entry).ok().map(<[u8]>::to_vec)
}

fn table(res: &Resources, name: &str) -> Option<tsl_formats::twoda::TwoDA> {
    res.read(name, "2da").ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok())
}

/// The module's resources, its area's name and layout, and the area's sound data.
struct Loaded {
    res: Resources,
    data: AreaData,
    walkmesh: Option<tsl_walkmesh::Area>,
    rooms: Vec<String>,
    creature_tables: tsl_render::creature_sound::Tables,
}

fn load(game: &Path, module: &str, git: Option<&[u8]>) -> Result<Loaded, String> {
    let mut res = Resources::new(game, Some(module), tsl_render::resources::DEFAULT_TEXTURE_PACK).map_err(|e| e.to_string())?;
    let ifo = res.read("module", "ifo").ok().flatten().and_then(|d| tsl_formats::gff::Gff::parse(&d).ok());
    let area = match ifo.as_ref().and_then(|i| i.root.get("Mod_Entry_Area")) {
        Some(tsl_formats::gff::Value::ResRef(r)) => r.as_str().to_ascii_lowercase(),
        _ => module.to_string(),
    };
    let data = AreaData::load(&res.resman, &area, git);
    let layout = res.read(&area, "lyt").ok().flatten().and_then(|d| tsl_formats::lyt::Layout::parse(&d).ok());
    let rooms = layout.as_ref().map(|l| l.rooms.iter().map(|r| r.model.as_str().to_ascii_lowercase()).collect()).unwrap_or_default();
    let walkmesh = layout.as_ref().and_then(|l| tsl_render::walk::load(&mut res, l).ok());
    let creature_tables = tsl_render::creature_sound::Tables::load(&res, game);
    Ok(Loaded { res, data, walkmesh, rooms, creature_tables })
}

impl Sound {
    /// Opens the audio device and starts `module`'s area sound (`git`: a save's).
    pub fn open(game: &Path, module: &str, git: Option<&[u8]>, _appearance: Option<usize>, info: bool) -> Result<Sound, String> {
        let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
        // TSL_AUDIO_NULL=1: no device (a headless run); the conversation's sound runs the mixer.
        let null = std::env::var_os("TSL_AUDIO_NULL").is_some_and(|v| v == "1");
        let output = if null { None } else { Some(tsl_audio::output::open(mixer.clone())?) };
        if let Err(e) = crate::ui_audio::install(game, Some((mixer.clone(), null))) {
            eprintln!("warning: --sound: the conversations' sound: {e}");
        }
        tsl_render::sound_calls::enable();
        let loaded = load(game, module, git)?;
        let (system, area) = start(game, &mixer, loaded.res, &loaded.data, loaded.walkmesh.as_ref(), info);
        if info && let Some(output) = &output {
            println!("sound: {} at {} Hz, {} channels", output.device, output.rate, output.channels);
        }
        Ok(Sound {
            game: game.to_path_buf(),
            mixer,
            _output: output,
            system,
            area,
            walkmesh: loaded.walkmesh,
            rooms: loaded.rooms,
            started: Instant::now(),
            info,
            thunder_seen: 0,
            vfx_seen: 0,
            vfx_loops: std::collections::HashMap::new(),
            vfx_once_last_ms: std::collections::HashMap::new(),
            vfx_loop_shared: std::collections::HashMap::new(),
            vfx_loop_name_by_id: std::collections::HashMap::new(),
            force_sfx_scale: 0.50,
            walk_loops: std::collections::HashMap::new(),
            loops_2d: std::collections::HashMap::new(),
            creature_tables: loaded.creature_tables,
            voices: Default::default(),
            bark: Default::default(),
            tables: loaded.data.tables.clone(),
            server_ambient: None,
            custom_music: None,
            custom_music_path: None,
            custom_music_gain: (0.85 * CUSTOM_MUSIC_GROUP_SCALE),
            custom_music_ducked: false,
            custom_chatter: None,
            custom_chatter_gain_scale: 0.85,
            movie_paused: false,
            custom_music_paused_at: None,
        })
    }

    /// Stops non-music area ambience, sound objects, voices, and loops while keeping continuous
    /// area music playing seamlessly through the loading screen.
    pub fn clear_for_loading(&mut self) {
        let music_id = self.area.ambient.music;
        let keep = self.system.stream_playing(music_id).then(|| self.system.stream_voice(music_id)).flatten();
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).retain_voice(keep);
        self.voices = Default::default();
        self.bark = Default::default();
        self.vfx_loops.clear();
        self.vfx_once_last_ms.clear();
        self.vfx_loop_shared.clear();
        self.vfx_loop_name_by_id.clear();
        self.walk_loops.clear();
        self.loops_2d.clear();
        self.custom_music = None;
        self.custom_music_path = None;
        self.custom_music_ducked = false;
        self.custom_chatter = None;
        self.movie_paused = false;
        self.custom_music_paused_at = None;
        crate::ui_audio::with(|a| {
            a.pause_for_takeover(false);
            a.dialog_ambient_stop();
        });
    }

    /// A transition: switches area audio to `module`, seamlessly preserving playback position when
    /// the destination module uses the same background music track so music never resets across
    /// loading screens.
    pub fn enter(&mut self, module: &str) {
        let music_id = self.area.ambient.music;
        let prev_music: Option<(String, u32)> = if self.system.stream_playing(music_id) {
            let track = self.system.stream_file(music_id).map(str::to_ascii_lowercase);
            let pos = self
                .system
                .stream_voice(music_id)
                .and_then(|v| self.mixer.lock().unwrap_or_else(|e| e.into_inner()).position_ms(v));
            track.zip(pos)
        } else {
            None
        };
        match load(&self.game, module, None) {
            Ok(loaded) => {
                self.mixer.lock().unwrap_or_else(|e| e.into_inner()).clear();
                let (mut system, area) = start(&self.game, &self.mixer, loaded.res, &loaded.data, loaded.walkmesh.as_ref(), self.info);
                if let Some((prev_track, pos_ms)) = prev_music
                    && pos_ms > 0
                    && system.stream_playing(area.ambient.music)
                    && system.stream_file(area.ambient.music).is_some_and(|t| t.eq_ignore_ascii_case(&prev_track))
                {
                    system.stream_seek_ms(area.ambient.music, pos_ms);
                }
                (self.system, self.area) = (system, area);
                self.walkmesh = loaded.walkmesh;
                self.rooms = loaded.rooms;
                self.creature_tables = loaded.creature_tables;
                self.tables = loaded.data.tables.clone();
                self.server_ambient = None;
                self.voices = Default::default();
                self.bark = Default::default();
                self.thunder_seen = 0;
                self.vfx_loops.clear();
                self.vfx_once_last_ms.clear();
                self.vfx_loop_shared.clear();
                self.vfx_loop_name_by_id.clear();
                self.walk_loops.clear();
                self.loops_2d.clear();
                self.custom_music = None;
                self.custom_music_ducked = false;
                self.custom_chatter = None;
                self.movie_paused = false;
                self.custom_music_paused_at = None;
                crate::ui_audio::with(|a| {
                    a.pause_for_takeover(false);
                    a.dialog_ambient_stop();
                });
            }
            Err(e) => eprintln!("sound: {module}: {e}"),
        }
    }

    /// Drains queued `sound_calls` synchronously when a full-screen movie/cutscene takeover starts
    /// or finishes (while the main scene loop is suspended in `WindowEvent::RedrawRequested`), so
    /// `Call::Pause { MOVIE_OR_LOAD }` and `Call::CutsceneSilence` take effect BEFORE frame 0!
    pub fn flush_takeover_calls(&mut self, scene: &Scene) {
        let now_ms = self.started.elapsed().as_millis() as u32;
        self.system.now_ms = now_ms;
        self.creature_sounds(scene, now_ms);
    }

    /// Applies a `Call::Pause` to the area `SoundSystem`, any custom mixer loops/chatter, and `UiAudio`.
    fn apply_pause_request(&mut self, kind: i32, flag: bool) {
        self.system.pause_request(kind, flag);
        if kind == tsl_audio::pause::kind::MOVIE_OR_LOAD {
            self.movie_paused = true;
            if let Some(vid) = self.custom_music {
                let pos = self.mixer.lock().unwrap_or_else(|e| e.into_inner()).pause(vid);
                self.custom_music_paused_at = Some(pos);
            }
            if let Some(vid) = self.custom_chatter.take() {
                self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(vid);
            }
            crate::ui_audio::with(|a| a.pause_for_takeover(true));
        } else if kind == tsl_audio::pause::kind::END
            && self.movie_paused
            && self.system.pause.top() != tsl_audio::pause::kind::MOVIE_OR_LOAD
        {
            self.movie_paused = false;
            if let (Some(vid), Some(pos)) = (self.custom_music, self.custom_music_paused_at.take()) {
                self.mixer.lock().unwrap_or_else(|e| e.into_inner()).resume(vid, pos);
            }
            crate::ui_audio::with(|a| a.pause_for_takeover(false));
        }
    }

    /// Immediately stops all area music, ambience, stingers, sound objects, custom music/chatter,
    /// loops, barks, and UI audio streams with zero fade tail when launching Malachor cutscenes.
    fn silence_all_for_cutscene(&mut self) {
        self.system.stream_stop(self.area.ambient.music);
        self.system.stream_stop(self.area.ambient.ambience);
        if let Some(st) = self.area.ambient.stinger.take() {
            self.system.stream_stop(st);
            self.system.stream_remove(st);
        }
        self.area.ambient.props.music_on = false;
        self.area.ambient.props.battle_on = false;
        self.area.ambient.props.ambient_on = false;
        self.area.ambient.wait_ms = 0;
        if let Some(s) = self.server_ambient.as_mut() {
            s.music_on = 0;
            s.battle_on = 0;
            s.ambient_on = 0;
        }
        for obj in &mut self.area.objects {
            obj.stop(&mut self.system);
        }
        if let Some(vid) = self.custom_music.take() {
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(vid);
        }
        self.custom_music_path = None;
        self.custom_music_paused_at = None;
        if let Some(vid) = self.custom_chatter.take() {
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(vid);
        }
        self.bark.stop(&mut self.system);
        for (_, (_, src, _, _)) in self.walk_loops.drain() {
            self.system.sample_remove(src);
        }
        for (_, (_, src, _, _)) in self.loops_2d.drain() {
            self.system.sample_remove(src);
        }
        crate::ui_audio::with(|a| a.silence_for_cutscene());
    }

    /// One frame: the listener where UpdateSoundEngine puts it (the camera, moved 75% of the way
    /// to the player's head while playing), the room the camera is in (UpdateRoom), the area's
    /// sound stepped.
    pub fn frame(&mut self, scene: &Scene, camera: &Camera, play: Option<&Play>) {
        // Clock rule (frame_clock.rs): a window's area sound keeps the game's wall clock; no headless drive reaches this.
        let now_ms = self.started.elapsed().as_millis() as u32;
        let mut position = camera.position;
        if let Some(play) = play.filter(|p| p.driving && p.view_override.is_none()) {
            let head = play.player.pos + Vec3::Z * play.player.height;
            position += (head - position) * LISTENER_TOWARD_LEADER;
        }
        let listener = Listener { position: position.to_array(), forward: camera.forward().to_array(), up: [0.0, 0.0, 1.0] };
        // Keep UiAudio's 3D listener synchronized so container/remains open sounds and 3D UI
        // one-shots aren't culled against a stale origin [0, 0, 0].
        crate::ui_audio::with(|a| a.set_listener(listener));
        let room = self.walkmesh.as_ref().and_then(|w| {
            let i = tsl_walkmesh::room_index(w, camera.position.to_array(), false).ok().filter(|&i| i >= 0)? as usize;
            self.area.room_for(i, self.rooms.get(i)?)
        });
        self.vfx_sounds(scene, now_ms);
        self.creature_sounds(scene, now_ms);
        // Prune stale droid/creature walk loops (e.g. mk2 mining droids destroyed, hidden, or
        // left behind after the HK-50 camera cutscene ends) so phantom loops never linger.
        if self.system.pause.index <= 0 && !self.walk_loops.is_empty() {
            let stale: Vec<u32> = self
                .walk_loops
                .iter()
                .filter_map(|(&obj, (_, _, _, last_ms))| {
                    let visible = scene.instances.iter().any(|i| !i.hidden && i.attach.is_none() && i.placed.object.is_some_and(|o| o.0 == obj));
                    let expired = now_ms.saturating_sub(*last_ms) > 250;
                    (!visible || expired).then_some(obj)
                })
                .collect();
            for obj in stale {
                if let Some((_, src, _, _)) = self.walk_loops.remove(&obj) {
                    self.system.sample_remove(src);
                }
            }
        }
        self.area.frame(&mut self.system, now_ms, listener, room);
        // Keep vanilla module music completely muted while a custom scene score loop is playing
        // so `154har`'s derelict horror cue never bleeds underneath the somber Malachor V bridge score.
        if self.custom_music.is_some() && self.system.stream_playing(self.area.ambient.music) {
            self.system.stream_stop(self.area.ambient.music);
        }
        // The weather's thunder.
        let asked = scene.weather.as_ref().map_or(0, |w| w.thunder.len());
        if asked < self.thunder_seen {
            self.thunder_seen = 0;
        }
        for name in scene.thunder_since(self.thunder_seen) {
            self.system.play_one_shot(name, tsl_render::weather::THUNDER_GROUP, None, 0.0);
        }
        self.thunder_seen = asked;
    }

    /// The visual effects' sounds: SoundImpact through
    /// Play3DOneShotSound (a sample of its own, 3D, group 13, at the object raised 1.5)
    /// SoundDuration as a looping 3D sample in group 13. Deduplicates stacked AoE Force Storm /
    /// Force Wave impacts & loops within a short window and applies `force_sfx_scale` so multi-
    /// target Force casts stay punchy without clipping speakers.
    fn vfx_sounds(&mut self, scene: &Scene, now_ms: u32) {
        let total = scene.vfx.sounds_total();
        if total < self.vfx_seen {
            self.vfx_seen = 0;
        }
        play_vfx_sounds_managed(
            &mut self.system,
            &mut self.vfx_loops,
            &mut self.vfx_once_last_ms,
            &mut self.vfx_loop_shared,
            &mut self.vfx_loop_name_by_id,
            now_ms,
            self.force_sfx_scale,
            scene.vfx.sounds_since(self.vfx_seen),
            &scene.vfx_sound_loops(),
        );
        self.vfx_seen = total;
    }

    /// The calls the client's code made this frame (src/sound_calls.rs): the creatures' sound
    /// set lines, the swing, hit and clash sounds, the bolts' shot and impact, the barks.
    fn creature_sounds(&mut self, scene: &Scene, now_ms: u32) {
        let calls = tsl_render::sound_calls::take();
        if calls.is_empty() {
            return;
        }
        // The creature's body: the shown one first (an object the render client let go of keeps its hidden instance in
        // the scene, and the same id can come back by a new 'A' with a new instance; the sound is the new one's).
        let position = |id: u32| {
            let body = |i: &&tsl_render::scene::Instance| i.placed.object.is_some_and(|o| o.0 == id) && i.attach.is_none();
            let i = scene.instances.iter().filter(body).find(|i| !i.hidden).or_else(|| scene.instances.iter().find(body))?;
            Some(i.base.w_axis.truncate().to_array())
        };
        for call in &calls {
            match *call {
                tsl_render::sound_calls::Call::Area(switch) => {
                    self.area_script(switch);
                    continue;
                }
                tsl_render::sound_calls::Call::MusicVolume(volume) => {
                    // : the music slider and priority group 2's volume.
                    let mus = volume.clamp(0.0, 1.0);
                    self.system.set_music_volume(mus, true);
                    self.custom_music_gain = (mus * CUSTOM_MUSIC_GROUP_SCALE).clamp(0.0, 1.0);
                    if let Some(vid) = self.custom_music {
                        let g = self.custom_music_gain * if self.custom_music_ducked { 0.42 } else { 1.0 };
                        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).update(vid, (g, g), 0);
                    }
                    println!("sound: SetMusicVolume({volume}):, the music's group volume set");
                    continue;
                }
                tsl_render::sound_calls::Call::SoundMessage(ref frame) => {
                    self.sound_message(frame);
                    continue;
                }
                tsl_render::sound_calls::Call::SoundFadeAndStop { object, argument } => {
                    match self.area.objects.iter_mut().find(|o| o.id == object) {
                        Some(o) => {
                            o.fade_and_stop(&mut self.system, argument);
                            println!("sound: sound object {object:#x} ({}): : inactive, {}", o.tag, if o.streaming { "its stream fading out" } else { "its sample let go" });
                        }
                        None => println!("sound: SoundObjectFadeAndStop on {object:#x}: the client has no such sound object: nothing faded"),
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::Pause { kind, flag } => {
                    self.apply_pause_request(kind, flag);
                    continue;
                }
                tsl_render::sound_calls::Call::CutsceneSilence => {
                    self.silence_all_for_cutscene();
                    continue;
                }
                tsl_render::sound_calls::Call::MinigameMusic(ref name) => {
                    let line = match name {
                        Some(n) => match crate::ui_audio::with(|a| a.minigame_music(n)) {
                            Some(ms) if ms > 0 => format!("the minigame's music {n:?} plays (looping, {ms} ms)"),
                            Some(_) => format!("the minigame's music {n:?}: no StreamMusic file opens"),
                            None => format!("the minigame's music {n:?}: the client's sound is not open"),
                        },
                        None => match crate::ui_audio::with(|a| a.minigame_music_stop()) {
                            Some(true) => "the minigame's music source deleted (its stream stopped)".to_string(),
                            _ => "the minigame's music source deleted (it had played nothing)".to_string(),
                        },
                    };
                    println!("sound: {line}");
                    continue;
                }
                tsl_render::sound_calls::Call::DialogAmbient(ref name) => {
                    match name {
                        Some(n) => {
                            let ms = crate::ui_audio::with(|a| a.dialog_ambient(n)).unwrap_or(0);
                            println!("sound: dialog ambient track {n:?} ({ms} ms)");
                        }
                        None => {
                            let _ = crate::ui_audio::with(|a| a.dialog_ambient_stop());
                        }
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::Duck(on) => {
                    if on {
                        self.system.duck_music();
                    } else {
                        self.system.unduck_music();
                    }
                    self.custom_music_ducked = on;
                    if let Some(vid) = self.custom_music {
                        let g = self.custom_music_gain * if on { 0.42 } else { 1.0 };
                        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).update(vid, (g, g), 0);
                    }
                    if std::env::var_os("TSL_AUDIO_DEBUG").is_some_and(|v| v != "0") {
                        println!("audio: the music's duck {} ({})", if on { "on" } else { "off" }, if on { "a conversation made:" } else { "a conversation deleted:" });
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::BarkStop => {
                    self.bark.stop(&mut self.system);
                    continue;
                }
                tsl_render::sound_calls::Call::WalkLoop { object, ref sound, group, at, pitch_scale } => {
                    match sound {
                        Some(name) => {
                            let need_new = match self.walk_loops.get_mut(&object) {
                                Some((cur, src, cur_pitch, last_ms)) if cur.eq_ignore_ascii_case(name) => {
                                    *last_ms = now_ms;
                                    self.system.sample_set_position(*src, at);
                                    // Only re-rate the sample when pitch actually changes; calling
                                    // sample_set_fixed_variance every frame pauses/truncates/resumes
                                    // the mixer cursor to integer ms, producing static and drift.
                                    if (pitch_scale - *cur_pitch).abs() > 1e-4 {
                                        let _ = self.system.sample_set_fixed_variance(*src, pitch_scale);
                                        *cur_pitch = pitch_scale;
                                    }
                                    false
                                }
                                Some((_, old, _, _)) => {
                                    self.system.sample_remove(*old);
                                    true
                                }
                                None => true,
                            };
                            if need_new {
                                let src = self.system.new_sample();
                                self.system.sample_set_resref(src, name);
                                self.system.sample_set_3d(src, true);
                                self.system.sample_set_group(src, group);
                                self.system.sample_set_looping(src, true);
                                self.system.sample_set_position(src, at);
                                let _ = self.system.sample_set_fixed_variance(src, pitch_scale);
                                self.system.sample_play(src, false);
                                self.walk_loops.insert(object, (name.clone(), src, pitch_scale, now_ms));
                            }
                        }
                        None => {
                            if let Some((_, src, _, _)) = self.walk_loops.remove(&object) {
                                self.system.sample_remove(src);
                            }
                        }
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::Loop2d { channel, ref sound, group, volume, pitch_scale } => {
                    match sound {
                        Some(name) if volume > 0 => {
                            let need_new = match self.loops_2d.get_mut(&channel) {
                                Some((cur, src, cur_vol, cur_pitch)) if cur.eq_ignore_ascii_case(name) => {
                                    if *cur_vol != volume {
                                        self.system.sample_set_volume(*src, volume);
                                        *cur_vol = volume;
                                    }
                                    if (pitch_scale - *cur_pitch).abs() > 0.015 {
                                        let _ = self.system.sample_set_fixed_variance(*src, pitch_scale);
                                        *cur_pitch = pitch_scale;
                                    }
                                    false
                                }
                                Some((_, old, _, _)) => {
                                    self.system.sample_remove(*old);
                                    true
                                }
                                None => true,
                            };
                            if need_new {
                                let src = self.system.new_sample();
                                self.system.sample_set_resref(src, name);
                                self.system.sample_set_3d(src, false);
                                self.system.sample_set_group(src, group);
                                self.system.sample_set_looping(src, true);
                                self.system.sample_set_volume(src, volume);
                                let _ = self.system.sample_set_fixed_variance(src, pitch_scale);
                                self.system.sample_play(src, false);
                                self.loops_2d.insert(channel, (name.clone(), src, volume, pitch_scale));
                            }
                        }
                        _ => {
                            if let Some((_, src, _, _)) = self.loops_2d.remove(&channel) {
                                self.system.sample_remove(src);
                            }
                        }
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::MusicSlider(v) => {
                    let mus = v.clamp(0.0, 1.0);
                    self.system.set_music_volume(mus, true);
                    self.custom_music_gain = (mus * CUSTOM_MUSIC_GROUP_SCALE).clamp(0.0, 1.0);
                    if let Some(vid) = self.custom_music {
                        let g = self.custom_music_gain * if self.custom_music_ducked { 0.42 } else { 1.0 };
                        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).update(vid, (g, g), 0);
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::VoiceSlider(v) => {
                    let voc = v.clamp(0.0, 1.0);
                    self.system.set_voice_volume(voc.max(0.01));
                    self.custom_chatter_gain_scale = (voc * 0.85).clamp(0.0, 1.0);
                    continue;
                }
                tsl_render::sound_calls::Call::EffectsSlider(v) => {
                    self.system.set_effects_volume(v.clamp(0.0, 1.0));
                    continue;
                }
                tsl_render::sound_calls::Call::SyncSoundObjects(ref list) => {
                    let mut used = vec![false; self.area.objects.len()];
                    for (sim_id, tag, pos) in list {
                        if let Some((idx, obj)) = self
                            .area
                            .objects
                            .iter_mut()
                            .enumerate()
                            .filter(|(i, o)| !used[*i] && o.tag.eq_ignore_ascii_case(tag))
                            .min_by(|(_, a), (_, b)| {
                                let da = Vec3::from(a.position).distance_squared(Vec3::from(*pos));
                                let db = Vec3::from(b.position).distance_squared(Vec3::from(*pos));
                                da.total_cmp(&db)
                            })
                        {
                            obj.id = *sim_id & 0x7fff_ffff;
                            used[idx] = true;
                        }
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::AudioSliders { master, effects, music, voice, force_sfx } => {
                    let m = master.clamp(0.0, 1.0);
                    let sfx = effects.clamp(0.0, 1.0);
                    let mus = music.clamp(0.0, 1.0);
                    let voc = voice.clamp(0.0, 1.0);
                    let frc = force_sfx.clamp(0.0, 1.0);
                    if let Ok(mut mix) = self.mixer.lock() {
                        mix.master = m;
                    }
                    self.system.set_effects_volume(sfx);
                    self.system.set_music_volume(mus, true);
                    self.custom_music_gain = (mus * CUSTOM_MUSIC_GROUP_SCALE).clamp(0.0, 1.0);
                    if let Some(vid) = self.custom_music {
                        let g = self.custom_music_gain * if self.custom_music_ducked { 0.42 } else { 1.0 };
                        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).update(vid, (g, g), 0);
                    }
                    self.system.set_voice_volume(voc.max(0.01));
                    self.custom_chatter_gain_scale = (voc * 0.85).clamp(0.0, 1.0);
                    self.force_sfx_scale = frc;
                    let loop_vol = scaled_vfx_volume(frc);
                    for (name, &(src, _)) in &self.vfx_loop_shared {
                        if is_force_vfx_sound(name) {
                            self.system.sample_set_volume(src, loop_vol.max(1));
                        }
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::CustomMusic(ref path) => {
                    if let Some(old) = self.custom_music.take() {
                        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(old);
                    }
                    self.custom_music_paused_at = None;
                    self.custom_music_path = path.clone();
                    if let Some(p) = path {
                        match std::fs::read(p).ok().and_then(|b| tsl_audio::decode::decode(&b).ok()) {
                            Some(pcm) => {
                                // Silence vanilla module music cleanly while the custom loop plays.
                                self.area_script(tsl_render::sound_calls::AreaCall::Music(false));
                                if self.system.stream_playing(self.area.ambient.music) {
                                    self.system.stream_stop(self.area.ambient.music);
                                }
                                let rate = pcm.rate;
                                let g = self.custom_music_gain * if self.custom_music_ducked { 0.42 } else { 1.0 };
                                let vid = self
                                    .mixer
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .start(Arc::new(pcm), rate, true, (g, g));
                                self.custom_music = Some(vid);
                                println!("sound: custom looping music {} ({rate} Hz, gain {g:.2})", p.display());
                            }
                            None => eprintln!("sound: custom music {} failed to decode", p.display()),
                        }
                    }
                    continue;
                }
                tsl_render::sound_calls::Call::CustomChatter(ref req) => {
                    if let Some(old) = self.custom_chatter.take() {
                        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).stop(old);
                    }
                    if let Some((p, (gl, gr))) = req {
                        if let Some(pcm) = std::fs::read(p).ok().and_then(|b| tsl_audio::decode::decode(&b).ok()) {
                            let rate = pcm.rate;
                            let sc = self.custom_chatter_gain_scale;
                            let vid = self
                                .mixer
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .start(Arc::new(pcm), rate, false, ((gl * sc).clamp(0.0, 1.0), (gr * sc).clamp(0.0, 1.0)));
                            self.custom_chatter = Some(vid);
                        }
                    }
                    continue;
                }
                _ => {}
            }
            let Some(action) = resolve_creature_call(&self.creature_tables, call, scene, &position) else { continue };
            use tsl_render::creature_sound::Action;
            if std::env::var_os("TSL_AUDIO_DEBUG").is_some_and(|v| v != "0") {
                println!("audio: {action:?}");
            }
            match action {
                Action::Voice { creature, call } => {
                    self.voices.play(&mut self.system, creature, &call);
                }
                Action::OneShot { sound, group, at, pitch_variance } => {
                    if group == VFX_GROUP && is_force_vfx_sound(&sound) {
                        let key = sound.to_ascii_lowercase();
                        if !should_emit_vfx_once(&mut self.vfx_once_last_ms, &key, now_ms) {
                            continue;
                        }
                        let vol = scaled_vfx_volume(self.force_sfx_scale);
                        if vol == 0 {
                            continue;
                        }
                        self.system.play_one_shot_with(&tsl_audio::system::OneShot {
                            position: Some(at),
                            volume: vol,
                            pitch_variance,
                            ..tsl_audio::system::OneShot::new(&sound, group)
                        });
                    } else {
                        self.system.play_one_shot(&sound, group, Some(at), pitch_variance);
                    }
                }
                Action::OneShot2d { sound, group, volume } => {
                    // CExoSoundInternal::PlayOneShotSound sets the volume only when the caller's is not 0.
                    self.system.play_one_shot_with(&tsl_audio::system::OneShot { volume, ..tsl_audio::system::OneShot::new(&sound, group) });
                }
                Action::Bark { sound, at } => {
                    let opened = self.bark.start(&mut self.system, &sound, at);
                    crate::ui_audio::with(|a| a.log_bark(&sound, at, opened));
                }
            }
        }
    }
}

/// A headless `--drive --sound` run's view of the creature, combat and bark sounds: the area's
/// sound system isn't open there, so each frame's calls are resolved over the tables and printed
/// (`audio: Action ...`), nothing played.
pub struct CallTrace {
    tables: tsl_render::creature_sound::Tables,
}

impl CallTrace {
    pub fn new(game: &Path, module: &str) -> Option<CallTrace> {
        let res = Resources::new(game, Some(module), tsl_render::resources::DEFAULT_TEXTURE_PACK).ok()?;
        tsl_render::sound_calls::enable();
        Some(CallTrace { tables: tsl_render::creature_sound::Tables::load(&res, game) })
    }

    pub fn frame(&self, scene: &Scene) {
        for call in tsl_render::sound_calls::take() {
            let position = |id: u32| {
                let i = scene.instances.iter().find(|i| i.placed.object.is_some_and(|o| o.0 == id) && i.attach.is_none())?;
                Some(i.base.w_axis.truncate().to_array())
            };
            // The minigame's music is the windows' sound's own stream (ui_audio.rs), as the bark's is.
            if matches!(call, tsl_render::sound_calls::Call::CutsceneSilence) {
                println!("audio: CutsceneSilence (all background music/ambience silenced)");
                continue;
            }
            if let tsl_render::sound_calls::Call::MinigameMusic(name) = &call {
                let line = match name {
                    Some(n) => match crate::ui_audio::with(|a| a.minigame_music(n)) {
                        Some(ms) if ms > 0 => format!("the minigame's music {n:?} plays (looping, {ms} ms)"),
                        Some(_) => format!("the minigame's music {n:?}: no StreamMusic file opens (an empty name: the ARE's MiniGame Music names none)"),
                        None => format!("the minigame's music {n:?}: the client's sound is not open"),
                    },
                    None => format!("the minigame's music source deleted ({})", if crate::ui_audio::with(|a| a.minigame_music_stop()) == Some(true) { "its stream stopped" } else { "it had played nothing" }),
                };
                println!("audio: {line}");
                continue;
            }
            match resolve_creature_call(&self.tables, &call, scene, &position) {
                Some(action) => {
                    println!("audio: {action:?}");
                    // The headless run has no area sound: the bark's stream is the windows' sound's own.
                    if let tsl_render::creature_sound::Action::Bark { sound, at } = &action {
                        crate::ui_audio::with(|a| a.bark(sound, *at));
                    }
                }
                None => println!("audio: {call:?}: no sound"),
            }
        }
    }
}

/// Defense-in-depth: inspects visible weapon models attached to `object_id` (`w_dblsbr*`,
/// `w_shortsbr*`, `w_lghtsbr*`) to infer the equipped lightsaber `baseitems.2da` row if
/// `scene.creature_audio` has `right == None && left == None` when a combat swing/hit fires.
fn infer_attached_lightsaber(scene: &Scene, object_id: u32) -> Option<u32> {
    let mut found: Option<u32> = None;
    for inst in &scene.instances {
        if inst.hidden {
            continue;
        }
        let Some((parent_idx, _)) = inst.attach else {
            continue;
        };
        let Some(parent) = scene.instances.get(parent_idx) else {
            continue;
        };
        if !parent.placed.object.is_some_and(|o| o.0 == object_id) {
            continue;
        }
        let m = inst.placed.model.to_ascii_lowercase();
        if m.starts_with("w_dblsbr") {
            return Some(tsl_audio::combat::BASE_ITEM_DOUBLE_LIGHTSABER);
        } else if m.starts_with("w_shortsbr") {
            found = Some(tsl_audio::combat::BASE_ITEM_SHORT_LIGHTSABER);
        } else if m.starts_with("w_lghtsbr") {
            found.get_or_insert(tsl_audio::combat::BASE_ITEM_LIGHTSABER);
        }
    }
    found
}

fn resolve_creature_call(
    tables: &tsl_render::creature_sound::Tables,
    call: &tsl_render::sound_calls::Call,
    scene: &Scene,
    position: &dyn Fn(u32) -> Option<[f32; 3]>,
) -> Option<tsl_render::creature_sound::Action> {
    let combat_actor = match call {
        tsl_render::sound_calls::Call::Swing { object, .. } => Some(*object),
        tsl_render::sound_calls::Call::Hit(h) => Some(h.attacker),
        _ => None,
    };
    if let Some(actor_id) = combat_actor {
        let missing_weapons = scene
            .creature_audio
            .get(&actor_id)
            .is_none_or(|ca| ca.right.is_none() && ca.left.is_none());
        if missing_weapons
            && let Some(saber_base) = infer_attached_lightsaber(scene, actor_id)
        {
            let mut patched = scene.creature_audio.clone();
            patched.entry(actor_id).or_default().right = Some(saber_base);
            let world = tsl_render::creature_sound::World {
                audio: &patched,
                position,
                player: scene.combat_fx.player,
            };
            return tables.resolve(call, &world);
        }
    }
    let world = tsl_render::creature_sound::World {
        audio: &scene.creature_audio,
        position,
        player: scene.combat_fx.player,
    };
    tables.resolve(call, &world)
}

/// Deduplication window (ms) preventing stacked AoE Force Storm / Force Wave casts from playing
/// multiple identical VFX impact sounds in phase on the same tick.
const VFX_ONCE_DEDUPE_MS: u32 = 120;

fn is_force_vfx_sound(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.starts_with("v_imp_")
        || l.starts_with("v_pro_")
        || l.starts_with("v_dur_")
        || l.starts_with("fc_")
        || l.contains("lightn")
        || l.contains("frcpush")
        || l.contains("frcwave")
        || l.contains("storm")
}

fn scaled_vfx_volume(scale: f32) -> u8 {
    let s = scale.clamp(0.0, 1.0);
    if s <= 0.005 {
        0
    } else {
        (s * 127.0).round().clamp(1.0, 127.0) as u8
    }
}

fn should_emit_vfx_once(last_ms: &mut std::collections::HashMap<String, u32>, key: &str, now_ms: u32) -> bool {
    if let Some(&prev) = last_ms.get(key)
        && now_ms.wrapping_sub(prev) < VFX_ONCE_DEDUPE_MS
    {
        return false;
    }
    last_ms.insert(key.to_string(), now_ms);
    true
}

/// Managed VFX sound dispatcher with AoE impact/loop deduplication and Force-power volume scaling.
#[allow(clippy::too_many_arguments)]
fn play_vfx_sounds_managed(
    system: &mut SoundSystem,
    sources: &mut std::collections::HashMap<u32, tsl_audio::system::SourceId>,
    once_last_ms: &mut std::collections::HashMap<String, u32>,
    shared_loops: &mut std::collections::HashMap<String, (tsl_audio::system::SourceId, Vec<u32>)>,
    loop_name_by_id: &mut std::collections::HashMap<u32, String>,
    now_ms: u32,
    force_sfx_scale: f32,
    events: &[tsl_render::vfx::SoundEvent],
    loops: &[(u32, [f32; 3])],
) {
    use tsl_render::vfx::SoundEvent;
    for event in events {
        match event {
            SoundEvent::Once { name, at } => {
                let key = name.to_ascii_lowercase();
                if !should_emit_vfx_once(once_last_ms, &key, now_ms) {
                    continue;
                }
                if is_force_vfx_sound(&key) {
                    let vol = scaled_vfx_volume(force_sfx_scale);
                    if vol == 0 {
                        continue;
                    }
                    system.play_one_shot_with(&tsl_audio::system::OneShot {
                        position: Some(*at),
                        volume: vol,
                        ..tsl_audio::system::OneShot::new(name, VFX_GROUP)
                    });
                } else {
                    system.play_one_shot(name, VFX_GROUP, Some(*at), 0.0);
                }
            }
            SoundEvent::Loop { id, name } => {
                let key = name.to_ascii_lowercase();
                if let Some((existing_src, holders)) = shared_loops.get_mut(&key) {
                    if !holders.contains(id) {
                        holders.push(*id);
                    }
                    sources.insert(*id, *existing_src);
                    loop_name_by_id.insert(*id, key);
                } else {
                    let s = system.new_sample();
                    system.sample_set_resref(s, name);
                    system.sample_set_3d(s, true);
                    system.sample_set_group(s, VFX_GROUP);
                    system.sample_set_looping(s, true);
                    if is_force_vfx_sound(&key) {
                        let vol = scaled_vfx_volume(force_sfx_scale);
                        if vol > 0 {
                            system.sample_set_volume(s, vol);
                            system.sample_play(s, false);
                        }
                    } else {
                        system.sample_play(s, false);
                    }
                    shared_loops.insert(key.clone(), (s, vec![*id]));
                    loop_name_by_id.insert(*id, key);
                    if let Some(old) = sources.insert(*id, s)
                        && old != s
                    {
                        system.sample_remove(old);
                    }
                }
            }
            SoundEvent::Stop { id } => {
                let removed_src = sources.remove(id);
                if let Some(key) = loop_name_by_id.remove(id) {
                    let mut remove_src = None;
                    if let Some((src, holders)) = shared_loops.get_mut(&key) {
                        holders.retain(|h| h != id);
                        if holders.is_empty() {
                            remove_src = Some(*src);
                        }
                    }
                    if let Some(src) = remove_src {
                        shared_loops.remove(&key);
                        system.sample_remove(src);
                    }
                } else if let Some(src) = removed_src {
                    system.sample_remove(src);
                }
            }
        }
    }
    for (id, at) in loops {
        if let Some(&s) = sources.get(id) {
            system.sample_set_position(s, *at);
        }
    }
}

/// The effects' sound events on the sound system (`Sound::vfx_sounds`), then the looping
/// sources moved to where their objects stand (`loops`: the effect's source id, position).
#[allow(dead_code)]
fn play_vfx_sounds(
    system: &mut SoundSystem,
    sources: &mut std::collections::HashMap<u32, tsl_audio::system::SourceId>,
    events: &[tsl_render::vfx::SoundEvent],
    loops: &[(u32, [f32; 3])],
) {
    let mut once_last = std::collections::HashMap::new();
    let mut shared = std::collections::HashMap::new();
    let mut names = std::collections::HashMap::new();
    play_vfx_sounds_managed(system, sources, &mut once_last, &mut shared, &mut names, 1000, 1.0, events, loops);
}

/// The sound system over the mixer for an area, its objects made and started.
fn start(game: &Path, mixer: &Arc<Mutex<Mixer>>, res: Resources, data: &AreaData, walkmesh: Option<&tsl_walkmesh::Area>, info: bool) -> (SoundSystem, AreaSound) {
    let groups = table(&res, "prioritygroups").map(|t| PriorityGroups::from_2da(&t)).unwrap_or_default();
    let sliders = std::fs::read_to_string(game.join("swkotor2.ini")).map(|t| Sliders::from_ini(&t)).unwrap_or_default();
    let backend = MixerBackend::new(mixer.clone(), res.resman, tsl_audio::files::SoundFiles::new(game));
    let mut system = SoundSystem::new(Box::new(backend), groups, sliders);
    system.occluder = walkmesh.cloned().map(|w| Box::new(WalkmeshOccluder { walkmesh: w }) as Box<dyn Occluder>);
    let started = Instant::now();
    let area = AreaSound::start(&mut system, data);
    if info {
        let a = &area.ambient;
        println!(
            "sound: {} sound objects ({} looping), music {:?} / {:?} / battle {:?} (delay {} ms), ambience {:?} / {:?}, {} rooms, time {:?}; started in {} ms",
            area.objects.len(),
            area.objects.iter().filter(|o| o.looping).count(),
            a.day_music.resource,
            a.night_music.resource,
            a.battle_music.resource,
            a.props.music_delay,
            a.day_ambience,
            a.night_ambience,
            area.rooms.len(),
            area.time,
            started.elapsed().as_millis()
        );
        for n in &data.notes {
            println!("sound: {n}");
        }
    }
    (system, area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_render::vfx::SoundEvent;

    /// 2040's sounds through tsl-audio over the install: SoundImpact a one-shot sample, the
    /// looping SoundDuration a 3D group-13 source that follows its object and goes at the stop.
    #[test]
    fn effect_sounds_reach_the_sound_system() {
        let Some(game) = tsl_render::discover_install() else {
            eprintln!("no install: skipped");
            return;
        };
        let game = game.as_path();
        let res = Resources::new(game, None, tsl_render::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let groups = table(&res, "prioritygroups").map(|t| PriorityGroups::from_2da(&t)).unwrap_or_default();
        let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
        let backend = MixerBackend::new(mixer, res.resman, tsl_audio::files::SoundFiles::new(game));
        let mut system = SoundSystem::new(Box::new(backend), groups, Sliders::default());
        let mut sources = std::collections::HashMap::new();
        let events = [
            SoundEvent::Once { name: "gen_shieldbluon".into(), at: [1.0, 2.0, 4.5] },
            SoundEvent::Loop { id: 7, name: "v_dur_shldblue".into() },
        ];
        play_vfx_sounds(&mut system, &mut sources, &events, &[(7, [1.0, 2.0, 3.0])]);
        let s = system.sample(sources[&7]).expect("the loop's source");
        assert_eq!((s.resref.as_str(), s.group, s.three_d, s.looping, s.position), ("v_dur_shldblue", VFX_GROUP, true, true, [1.0, 2.0, 3.0]));
        assert!(s.length_ms > 0, "the WAV loaded");
        let id = sources[&7];
        play_vfx_sounds(&mut system, &mut sources, &[SoundEvent::Stop { id: 7 }], &[]);
        assert!(sources.is_empty() && system.sample(id).is_none());
    }

    /// The walkmesh occluder over 203tel's rooms: from the module's entry to each positional sound
    /// object, 0 where the rooms' line of sight is clear and 0.4 per wall otherwise (at most 1); and
    /// the sound system started with it obstructs the area's positional streams OcclusionRender
    /// reaches (the panner's `1 - factor`).
    #[test]
    fn the_walkmesh_occluder_obstructs_203tels_sounds_behind_walls() {
        let Some(game) = tsl_render::discover_install() else {
            eprintln!("no install: skipped");
            return;
        };
        let game = game.as_path();
        let loaded = load(game, "203tel", None).unwrap();
        let walkmesh = loaded.walkmesh.clone().expect("203tel's walkmesh");
        let ifo = loaded.res.read("module", "ifo").ok().flatten().and_then(|d| tsl_formats::gff::Gff::parse(&d).ok()).unwrap();
        let float = |k: &str| match ifo.root.get(k) {
            Some(tsl_formats::gff::Value::Float(f)) => *f,
            _ => 0.0,
        };
        let listener = [float("Mod_Entry_X"), float("Mod_Entry_Y"), float("Mod_Entry_Z") + 1.8];
        let mut occluder = WalkmeshOccluder { walkmesh: walkmesh.clone() };
        let (mut clear, mut behind) = (0, 0);
        for o in loaded.data.sounds.iter().filter(|o| o.positional != 0) {
            let at = o.object.position();
            let f = occluder.obstruction(at, listener);
            let sight = walkmesh.clear_line_of_sight(at, listener).unwrap();
            assert_eq!(f == 0.0, sight.is_ok(), "{} at {at:?}: {f}", String::from_utf8_lossy(&o.object.tag));
            assert!(f == 0.0 || f == 0.4 || f == 0.8 || f == 1.0, "{f}");
            if f == 0.0 { clear += 1 } else { behind += 1 }
        }
        println!("203tel: {clear} positional sound objects in sight of the entry, {behind} behind walls");
        assert!(clear > 0 && behind > 0, "{clear} {behind}");
    }

    /// AoE Force Storm / Force Wave protection: 8 simultaneous loop triggers for the same resref
    /// share a single active sample (no +18 dB phase-locked stacking), ref-counted until all stop,
    /// rapid duplicate one-shots inside 120 ms are collapsed, and `force_sfx_scale` attenuates
    /// Force VFX volume cleanly.
    #[test]
    fn force_aoe_vfx_sounds_dedupe_and_respect_force_slider() {
        #[derive(Default)]
        struct DummyBackend {
            next_id: u64,
        }
        impl tsl_audio::system::Backend for DummyBackend {
            fn sample(&mut self, name: &str) -> Option<tsl_audio::system::Clip> {
                Some(tsl_audio::system::Clip {
                    name: name.to_string(),
                    rate: 44100,
                    channels: 1,
                    length_ms: 500,
                    pcm: None,
                })
            }
            fn stream(
                &mut self,
                _folder: tsl_audio::files::Stream,
                _name: &str,
                _restype: tsl_formats::ResType,
            ) -> Option<tsl_audio::system::Clip> {
                None
            }
            fn start(&mut self, _clip: &tsl_audio::system::Clip, _start: tsl_audio::system::VoiceStart) -> tsl_audio::system::VoiceId {
                self.next_id += 1;
                self.next_id
            }
            fn update(&mut self, _voice: tsl_audio::system::VoiceId, _gains: (f32, f32), _rate: u32) {}
            fn stop(&mut self, _voice: tsl_audio::system::VoiceId) {}
            fn finished(&self, _voice: tsl_audio::system::VoiceId, _now_ms: u32) -> bool {
                false
            }
        }

        let mut system = SoundSystem::new(Box::new(DummyBackend::default()), PriorityGroups::default(), Sliders::default());
        let mut sources = std::collections::HashMap::new();
        let mut once_last = std::collections::HashMap::new();
        let mut shared_loops = std::collections::HashMap::new();
        let mut loop_names = std::collections::HashMap::new();

        // 1. Fire 8 simultaneous Force Storm loops + 4 simultaneous Force Wave impacts at t = 1000 ms.
        let mut burst = Vec::new();
        for id in 1..=8u32 {
            burst.push(SoundEvent::Loop { id, name: "v_dur_lghtning".into() });
        }
        for _ in 0..4 {
            burst.push(SoundEvent::Once { name: "v_imp_forcewave".into(), at: [1.0, 2.0, 0.0] });
        }
        let loop_pos: Vec<(u32, [f32; 3])> = (1..=8u32).map(|id| (id, [id as f32, 0.0, 0.0])).collect();
        play_vfx_sounds_managed(
            &mut system,
            &mut sources,
            &mut once_last,
            &mut shared_loops,
            &mut loop_names,
            1000,
            0.50,
            &burst,
            &loop_pos,
        );

        // All 8 logical loop ids must map to ONE shared underlying SourceId!
        assert_eq!(shared_loops.len(), 1);
        let shared_src = shared_loops["v_dur_lghtning"].0;
        assert_eq!(shared_loops["v_dur_lghtning"].1.len(), 8);
        for id in 1..=8u32 {
            assert_eq!(sources.get(&id).copied(), Some(shared_src));
        }
        let sample = system.sample(shared_src).expect("shared Force Storm loop");
        assert_eq!(sample.volume, scaled_vfx_volume(0.50));
        assert!(is_force_vfx_sound("v_dur_lghtning"));
        assert!(is_force_vfx_sound("v_imp_forcewave"));
        assert!(!is_force_vfx_sound("c_rancor_atk1"));

        // 2. Stopping 7 of the 8 emitters keeps the shared loop alive; stopping the 8th removes it.
        let stops_7: Vec<SoundEvent> = (1..=7u32).map(|id| SoundEvent::Stop { id }).collect();
        play_vfx_sounds_managed(
            &mut system,
            &mut sources,
            &mut once_last,
            &mut shared_loops,
            &mut loop_names,
            1050,
            0.50,
            &stops_7,
            &[],
        );
        assert!(system.sample(shared_src).is_some(), "last emitter still holds shared loop");
        play_vfx_sounds_managed(
            &mut system,
            &mut sources,
            &mut once_last,
            &mut shared_loops,
            &mut loop_names,
            1060,
            0.50,
            &[SoundEvent::Stop { id: 8 }],
            &[],
        );
        assert!(shared_loops.is_empty() && system.sample(shared_src).is_none());

        // 3. One-shot dedupe window: second burst within 120ms is skipped; after 120ms plays again.
        assert_eq!(once_last.get("v_imp_forcewave").copied(), Some(1000));
        play_vfx_sounds_managed(
            &mut system,
            &mut sources,
            &mut once_last,
            &mut shared_loops,
            &mut loop_names,
            1080,
            0.50,
            &[SoundEvent::Once { name: "v_imp_forcewave".into(), at: [0.0, 0.0, 0.0] }],
            &[],
        );
        assert_eq!(once_last.get("v_imp_forcewave").copied(), Some(1000), "must ignore duplicate inside 120 ms");
        play_vfx_sounds_managed(
            &mut system,
            &mut sources,
            &mut once_last,
            &mut shared_loops,
            &mut loop_names,
            1150,
            0.50,
            &[SoundEvent::Once { name: "v_imp_forcewave".into(), at: [0.0, 0.0, 0.0] }],
            &[],
        );
        assert_eq!(once_last.get("v_imp_forcewave").copied(), Some(1150), "must allow re-trigger after 120 ms");
    }

    #[test]
    fn fallback_battle_track_picks_planet_matched_battle_music() {
        let mut music = tsl_formats::twoda::TwoDA::new(vec!["Resource".into()]);
        music.push_row("0", vec!["".into()]);
        music.push_row("1", vec!["mus_a_601".into()]);
        music.push_row("2", vec!["mus_bat_200".into()]);
        music.push_row("3", vec!["mus_bat_600".into()]);
        music.push_row("4", vec!["mus_bat_700".into()]);
        let tables = tsl_audio::ambient::Tables {
            music: Some(std::sync::Arc::new(music)),
            ambience: None,
        };
        assert_eq!(Sound::pick_fallback_battle_track(&tables, "mus_a_601"), Some(3));
        assert_eq!(Sound::pick_fallback_battle_track(&tables, "mus_a_201"), Some(2));
        assert_eq!(Sound::pick_fallback_battle_track(&tables, "mus_theme_ehawk"), Some(3));
    }

    /// Offline regression test for the Nar Shaddaa (`301nar`) music leak during cutscenes:
    /// 1) `Call::Pause { kind: MOVIE_OR_LOAD }` flushed via `flush_takeover_calls` BEFORE frame 0
    ///    immediately pauses area music, area ambience, custom looping music, and stops custom
    ///    chatter so the shared `Mixer` renders exact digital silence (`0.0`), and `AmbientSound::update`
    ///    never restarts music/ambience while paused.
    /// 2) `Call::Pause { kind: END }` resumes regular movie pauses cleanly (for `.bik` movies).
    /// 3) `Call::CutsceneSilence` (Malachor Part 1 / Part 2) permanently stops area music,
    ///    ambience, custom music, and custom chatter with zero fade tail so silence holds even
    ///    after `Pause { kind: END }` pops before the destination module loads.
    #[test]
    fn movie_takeover_flush_and_cutscene_silence_mute_all_background_music() {
        struct ToneBackend {
            mixer: Arc<Mutex<Mixer>>,
            tone: Arc<tsl_audio::decode::Pcm>,
        }
        impl tsl_audio::system::Backend for ToneBackend {
            fn sample(&mut self, name: &str) -> Option<tsl_audio::system::Clip> {
                Some(tsl_audio::system::Clip {
                    name: name.to_string(),
                    rate: self.tone.rate,
                    channels: self.tone.channels,
                    length_ms: self.tone.duration_ms(),
                    pcm: Some(self.tone.clone()),
                })
            }
            fn stream(
                &mut self,
                _folder: tsl_audio::files::Stream,
                name: &str,
                _restype: tsl_formats::ResType,
            ) -> Option<tsl_audio::system::Clip> {
                self.sample(name)
            }
            fn start(&mut self, clip: &tsl_audio::system::Clip, start: tsl_audio::system::VoiceStart) -> tsl_audio::system::VoiceId {
                let pcm = clip.pcm.clone().unwrap_or_else(|| self.tone.clone());
                self.mixer.lock().unwrap().start(pcm, start.rate, start.looping, start.gains)
            }
            fn update(&mut self, voice: tsl_audio::system::VoiceId, gains: (f32, f32), rate: u32) {
                self.mixer.lock().unwrap().update(voice, gains, rate);
            }
            fn stop(&mut self, voice: tsl_audio::system::VoiceId) {
                self.mixer.lock().unwrap().stop(voice);
            }
            fn pause(&mut self, voice: tsl_audio::system::VoiceId) -> u32 {
                self.mixer.lock().unwrap().pause(voice)
            }
            fn resume(&mut self, voice: tsl_audio::system::VoiceId, position_ms: u32) {
                self.mixer.lock().unwrap().resume(voice, position_ms);
            }
            fn set_looping(&mut self, voice: tsl_audio::system::VoiceId, looping: bool) {
                self.mixer.lock().unwrap().set_looping(voice, looping);
            }
            fn finished(&self, voice: tsl_audio::system::VoiceId, _now_ms: u32) -> bool {
                self.mixer.lock().unwrap().finished(voice)
            }
        }

        // Run in an isolated thread so thread-local `sound_calls` state never collides with sibling tests.
        std::thread::spawn(|| {
            tsl_render::sound_calls::enable();
            let _ = tsl_render::sound_calls::take();

            let samples: Vec<i16> = (0..48000).map(|i| if (i / 24) % 2 == 0 { 16000 } else { -16000 }).collect();
            let tone = Arc::new(tsl_audio::decode::Pcm { rate: 48000, channels: 1, samples, bad_frames: 0 });
            let mixer = Arc::new(Mutex::new(Mixer::new(48000)));

            let mut music_2da = tsl_formats::twoda::TwoDA::new(vec!["Resource".into(), "Stinger1".into(), "Stinger2".into(), "Stinger3".into()]);
            music_2da.push_row("0", vec!["".into(), "".into(), "".into(), "".into()]);
            music_2da.push_row("1", vec!["mus_a_301".into(), "".into(), "".into(), "".into()]);
            let mut amb_2da = tsl_formats::twoda::TwoDA::new(vec!["Resource".into()]);
            amb_2da.push_row("0", vec!["".into()]);
            amb_2da.push_row("1", vec!["al_an_narshadda".into()]);
            let tables = tsl_audio::ambient::Tables {
                music: Some(Arc::new(music_2da)),
                ambience: Some(Arc::new(amb_2da)),
            };
            let props = tsl_audio::ambient::AreaProperties {
                music_on: true,
                music_delay: 10,
                music_day: 1,
                music_night: 1,
                battle_on: false,
                music_battle: 0,
                ambient_on: true,
                ambient_day: 1,
                ambient_night: 1,
                ambient_day_volume: 100,
                ambient_night_volume: 100,
            };
            let data = AreaData { props, tables: tables.clone(), ..AreaData::default() };
            let backend = ToneBackend { mixer: mixer.clone(), tone: tone.clone() };
            let mut system = SoundSystem::new(Box::new(backend), PriorityGroups::default(), Sliders::default());
            let area = AreaSound::start(&mut system, &data);

            // Also attach a custom looping music track and custom chatter voice directly on the shared mixer.
            let custom_mus = mixer.lock().unwrap().start(tone.clone(), 48000, true, (0.8, 0.8));
            let custom_chat = mixer.lock().unwrap().start(tone.clone(), 48000, false, (0.7, 0.7));

            let mut sound = Sound {
                game: std::path::PathBuf::new(),
                mixer: mixer.clone(),
                _output: None,
                system,
                area,
                walkmesh: None,
                rooms: Vec::new(),
                started: Instant::now(),
                info: false,
                thunder_seen: 0,
                vfx_seen: 0,
                vfx_loops: std::collections::HashMap::new(),
                vfx_once_last_ms: std::collections::HashMap::new(),
                vfx_loop_shared: std::collections::HashMap::new(),
                vfx_loop_name_by_id: std::collections::HashMap::new(),
                force_sfx_scale: 0.5,
                walk_loops: std::collections::HashMap::new(),
                loops_2d: std::collections::HashMap::new(),
                creature_tables: tsl_render::creature_sound::Tables::default(),
                voices: Default::default(),
                bark: Default::default(),
                tables,
                server_ambient: None,
                custom_music: Some(custom_mus),
                custom_music_path: None,
                custom_music_gain: 0.8,
                custom_music_ducked: false,
                custom_chatter: Some(custom_chat),
                custom_chatter_gain_scale: 0.7,
                movie_paused: false,
                custom_music_paused_at: None,
            };
            let scene = Scene::blank();
            let peak = |m: &Arc<Mutex<Mixer>>| -> f32 {
                let mut buf = vec![0.0f32; 512];
                m.lock().unwrap().mix(&mut buf);
                buf.iter().copied().map(f32::abs).fold(0.0f32, f32::max)
            };

            // Before takeover: 301nar area music + ambience + custom tracks are audibly mixing.
            assert!(peak(&mixer) > 0.1, "background music must be audible before takeover");

            // 1. Regular movie takeover pushes Pause(MOVIE_OR_LOAD) and viewer flushes BEFORE frame 0.
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause {
                kind: tsl_audio::pause::kind::MOVIE_OR_LOAD,
                flag: false,
            });
            sound.flush_takeover_calls(&scene);
            assert_eq!(peak(&mixer), 0.0, "MOVIE_OR_LOAD flush must silence ALL mixer voices immediately");
            assert!(sound.custom_chatter.is_none(), "one-shot chatter must stop on takeover");

            // Even if AmbientSound::update ticks while MOVIE_OR_LOAD is active, music/ambience stay silent!
            sound.area.ambient.update(&mut sound.system);
            assert_eq!(peak(&mixer), 0.0, "AmbientSound::update must NOT restart music/ambience during MOVIE_OR_LOAD");

            // 2. Popping Pause(END) after a regular `.bik` movie resumes playback cleanly.
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause {
                kind: tsl_audio::pause::kind::END,
                flag: false,
            });
            sound.flush_takeover_calls(&scene);
            assert!(peak(&mixer) > 0.1, "regular movie Pause(END) must resume background audio");

            // 3. Malachor Part 1 / Part 2 pushes CutsceneSilence + Pause(MOVIE_OR_LOAD) -> instant permanent silence
            //    with ZERO fade tail and ZERO resumption blip even after Pause(END) pops!
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::CutsceneSilence);
            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause {
                kind: tsl_audio::pause::kind::MOVIE_OR_LOAD,
                flag: false,
            });
            sound.flush_takeover_calls(&scene);
            assert_eq!(peak(&mixer), 0.0, "CutsceneSilence must silence 301nar immediately with zero fade tail");

            tsl_render::sound_calls::push(tsl_render::sound_calls::Call::Pause {
                kind: tsl_audio::pause::kind::END,
                flag: false,
            });
            sound.flush_takeover_calls(&scene);
            sound.area.ambient.update(&mut sound.system);
            assert_eq!(peak(&mixer), 0.0, "CutsceneSilence must prevent prior module music blip after Part 1/Part 2 ends");
        })
        .join()
        .unwrap();
    }
}
