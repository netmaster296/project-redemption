//! An area's sound as the client holds it (CSWCArea's ambient sound, its sound objects and its
//! rooms' audio), loaded from the module's files and stepped once a frame in the client's
//! order., "An area's sound".

use tsl_formats::gff::{Gff, Value};
use tsl_resman::ResMan;

use crate::ambient::{AmbientSound, AreaProperties, Tables};
use crate::files::WAV;
use crate::levels::{self, Listener};
use crate::object::{SoundObject, TimeOfDay};
use crate::system::SoundSystem;

/// A room of the.are's "Rooms" list (CSWSArea::LoadArea reads them; the client's room keeps
/// EnvAudio and AmbientScale ).
#[derive(Clone, Debug, PartialEq)]
pub struct RoomAudio {
    pub name: String,
    /// An EAX preset (soundeax.2da row): stored, never applied in this build.
    pub env_audio: i32,
    pub ambient_scale: f32,
}

/// What an area's sound is made of.
#[derive(Clone, Default)]
pub struct AreaData {
    pub props: AreaProperties,
    pub sounds: Vec<tsl_world::Sound>,
    pub rooms: Vec<RoomAudio>,
    pub time: TimeOfDay,
    pub tables: Tables,
    /// Messages for --info.
    pub notes: Vec<String>,
}

fn gff(resman: &ResMan, name: &str, ext: &str) -> Option<Gff> {
    let restype = tsl_formats::ResType::from_extension(ext)?;
    resman.read(name, restype).ok().flatten().and_then(|d| Gff::parse(&d).ok())
}

fn int(s: &tsl_formats::gff::Struct, label: &str) -> Option<i64> {
    s.get(label).and_then(Value::as_int)
}

/// True when all 8 AreaProperties music/ambient fields are zero (characteristic of saves written
/// before `template_state` preserved `AreaProperties`).
pub fn is_zero_area_props(p: &AreaProperties) -> bool {
    p.music_delay == 0
        && p.music_day == 0
        && p.music_night == 0
        && p.music_battle == 0
        && p.ambient_day == 0
        && p.ambient_night == 0
        && p.ambient_day_volume == 0
        && p.ambient_night_volume == 0
}

/// The client's time of day for an area, as far as the files say: an area without a day and
/// night cycle (.are DayNightCycle 0) is night when IsNight is set, else day; one with it takes
/// module.ifo's Mod_StartHour against Mod_DawnHour and Mod_DuskHour (dawn and dusk hours being
/// the dawn and dusk phases). The server's own clock isn't modelled here.
pub fn time_of_day(are: Option<&Gff>, ifo: Option<&Gff>) -> TimeOfDay {
    let are_int = |l: &str| are.and_then(|g| int(&g.root, l));
    let ifo_int = |l: &str| ifo.and_then(|g| int(&g.root, l));
    let hour = ifo_int("Mod_StartHour").unwrap_or(13).clamp(0, 23) as u8;
    let cycle = are_int("DayNightCycle").unwrap_or(0) != 0;
    if !cycle {
        let night = are_int("IsNight").unwrap_or(0) != 0;
        return TimeOfDay { hour, phase: if night { 2 } else { 1 } };
    }
    let dawn = ifo_int("Mod_DawnHour").unwrap_or(6) as u8;
    let dusk = ifo_int("Mod_DuskHour").unwrap_or(18) as u8;
    let phase = if hour == dawn {
        3
    } else if hour == dusk {
        4
    } else if (dawn < dusk && hour > dawn && hour < dusk) || (dawn > dusk && (hour > dawn || hour < dusk)) {
        1
    } else {
        2
    };
    TimeOfDay { hour, phase }
}

impl AreaData {
    /// The area `area`'s sound: the GIT's AreaProperties and sound objects (tsl-world's
    /// LoadSounds: the UTS templates, or a saved GIT's own structs), the .are's rooms, the
    /// time of day, and ambientmusic.2da / ambientsound.2da. `git` is a saved game's GIT, else
    /// the module's is read.
    pub fn load(resman: &ResMan, area: &str, git: Option<&[u8]>) -> AreaData {
        let mut out = AreaData::default();
        let module_git;
        let (git_bytes, from_save) = match git {
            Some(g) => (Some(g), true),
            None => {
                module_git = resman.read(area, tsl_formats::ResType::from_extension("git").expect("git")).ok().flatten();
                (module_git.as_deref(), false)
            }
        };
        if let Some(bytes) = git_bytes {
            if let Ok(g) = Gff::parse(bytes) {
                out.props = AreaProperties::from_git(&g);
                // Older saves created before template_state preserved AreaProperties wrote all-zero
                // music/ambient fields; recover them from the module's base .git.
                if from_save && is_zero_area_props(&out.props)
                    && let Some(base_bytes) = resman.read(area, tsl_formats::ResType::from_extension("git").expect("git")).ok().flatten()
                    && let Ok(base_g) = Gff::parse(&base_bytes)
                {
                    out.props = AreaProperties::from_git(&base_g);
                }
            }
            if let Some(file) = tsl_world::gff::File::new(bytes) {
                let mut ids = tsl_world::ObjectIds::default();
                let loaded = tsl_world::Area::new(tsl_world::INVALID).load_git(&file, from_save, &mut ids, resman, &tsl_world::NoTalk, &tsl_world::NoRules);
                out.sounds = loaded.sounds;
            }
        } else {
            out.notes.push(format!("{area}.git not found: no sound objects, the default music"));
        }
        let are = gff(resman, area, "are");
        if let Some(are) = &are
            && let Some(Value::List(rooms)) = are.root.get("Rooms")
        {
            for r in rooms {
                let name = match r.get("RoomName") {
                    Some(Value::String(s)) => s.to_ascii_lowercase(),
                    _ => String::new(),
                };
                let scale = match r.get("AmbientScale") {
                    Some(Value::Float(f)) => *f,
                    _ => 0.0,
                };
                out.rooms.push(RoomAudio { name, env_audio: int(r, "EnvAudio").unwrap_or(0) as i32, ambient_scale: scale });
            }
        }
        let ifo = gff(resman, "module", "ifo");
        out.time = time_of_day(are.as_ref(), ifo.as_ref());
        let table = |name: &str| resman.read(name, tsl_formats::ResType::from_extension("2da").expect("2da")).ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok()).map(std::sync::Arc::new);
        out.tables = Tables { music: table("ambientmusic"), ambience: table("ambientsound") };
        out
    }
}

/// CSWCArea's sound: the music and ambience, the sound objects, the rooms.
pub struct AreaSound {
    pub ambient: AmbientSound,
    pub objects: Vec<SoundObject>,
    pub rooms: Vec<RoomAudio>,
    pub time: TimeOfDay,
    /// The room the listener is in (index into `rooms`), as UpdateRoom last found it.
    pub room: Option<usize>,
}

impl AreaSound {
    /// The area's objects made (LoadFromMessage, AddToArea), then StartSounds and the time of
    /// day's first UpdateTimeOfDay.
    pub fn start(sys: &mut SoundSystem, data: &AreaData) -> AreaSound {
        let mut ambient = AmbientSound::new(sys, data.props, &data.tables);
        let objects: Vec<SoundObject> = data.sounds.iter().map(|s| SoundObject::load(sys, s)).collect();
        if !data.time.is_day() {
            ambient.day = false;
        }
        ambient.start(sys);
        let mut area = AreaSound { ambient, objects, rooms: data.rooms.clone(), time: data.time, room: None };
        for o in &mut area.objects {
            o.update_time_of_day(area.time);
        }
        area
    }

    /// The phase or hour changing: every sound object's UpdateTimeOfDay, and the
    /// music and ambience's day/night switch.
    pub fn set_time(&mut self, sys: &mut SoundSystem, time: TimeOfDay) {
        let phase_changed = time.phase != self.time.phase;
        self.time = time;
        if phase_changed {
            for o in &mut self.objects {
                o.update_time_of_day(time);
            }
            self.ambient.set_time_of_day(sys, time);
        }
    }

    /// One client frame at `now_ms`: the sound objects' AIUpdate, the music's update
    /// (CSWCArea::Update), the room the camera is in (UpdateRoom: its EnvAudio and
    /// AmbientScale), the listener and CExoSound::Render (UpdateSoundEngine).
    pub fn frame(&mut self, sys: &mut SoundSystem, now_ms: u32, listener: Listener, room: Option<usize>) {
        sys.now_ms = now_ms;
        for o in &mut self.objects {
            o.update(sys, self.time);
        }
        self.ambient.update(sys);
        if let Some(r) = room.and_then(|i| self.rooms.get(i)) {
            sys.environment = r.env_audio;
            sys.set_desired_ambient_scale(r.ambient_scale);
        }
        self.room = room;
        sys.listener = listener;
        sys.render(now_ms);
    }

    /// The .are room for the layout's room `index` named `name`: by RoomName, else by index.
    pub fn room_for(&self, index: usize, name: &str) -> Option<usize> {
        self.rooms.iter().position(|r| r.name.eq_ignore_ascii_case(name)).or_else(|| (index < self.rooms.len()).then_some(index))
    }
}

/// What makes a creature's footsteps.
#[derive(Clone, Default)]
pub struct Footsteps {
    pub appearance: Option<std::sync::Arc<tsl_formats::twoda::TwoDA>>,
    pub sounds: Option<std::sync::Arc<tsl_formats::twoda::TwoDA>>,
    pub surfaces: Option<std::sync::Arc<tsl_formats::twoda::TwoDA>>,
}

impl Footsteps {
    pub fn load(resman: &ResMan) -> Footsteps {
        let table = |name: &str| resman.read(name, tsl_formats::ResType::from_extension("2da").expect("2da")).ok().flatten().and_then(|d| tsl_formats::twoda::TwoDA::parse(&d).ok()).map(std::sync::Arc::new);
        Footsteps { appearance: table("appearance"), sounds: table("footstepsounds"), surfaces: table("surfacemat") }
    }

    /// One footstep of a creature of appearance `appearance` at `position` on surface
    /// `material`: footstepsounds.2da's row (appearance FootstepType; none if it has Rolling),
    /// the column surfacemat.2da's Name plus rand % 3, PitchOffset as the pitch variance;
    /// the player's in Player_Footsteps, others by SIZECATEGORY; heard within the group's
    /// distance + 2. A player's step on wood creaks one time in twenty (DoFootstepAudio).
    /// Returns the sound played, if any.
    pub fn step(&self, sys: &mut SoundSystem, appearance: usize, position: [f32; 3], material: u32, player: bool) -> Option<String> {
        let (app, sounds) = (self.appearance.as_ref()?, self.sounds.as_ref()?);
        let row: usize = app.get(appearance, "FootstepType")?.trim().parse().ok()?;
        if sounds.get(row, "Rolling").is_some() {
            return None;
        }
        let name = self.surfaces.as_ref().and_then(|s| s.get(material as usize, "Name")).map(str::to_string).unwrap_or_default();
        let column = if name.is_empty() { name } else { format!("{name}{}", sys.rand.rand() % 3) };
        let resref = sounds.get(row, &column).map(str::to_ascii_lowercase);
        let pitch: f32 = sounds.get(row, "PitchOffset").and_then(|p| p.trim().parse().ok()).unwrap_or(0.0);
        let group = if player {
            levels::group::PLAYER_FOOTSTEPS
        } else {
            match app.get(appearance, "SIZECATEGORY").and_then(|v| v.trim().parse::<i32>().ok()) {
                Some(1..=3) => levels::group::MEDIUM_AND_SMALL_CREATURE_FOOTSTEPS,
                _ => levels::group::LARGE_CREATURE_FOOTSTEPS,
            }
        };
        let reach = sys.groups.get(group).max_distance + 2.0;
        if levels::distance(position, sys.listener.position) > reach {
            return None;
        }
        let played = resref.filter(|r| !r.is_empty());
        if let Some(r) = &played {
            sys.play_one_shot(r, group, Some(position), pitch);
        }
        // Wood (surfacemat row 5) under the player.
        if material == 5 && player && sys.rand.rand() % 100 < 5 {
            let creak = format!("as_cv_florcreak{}", sys.rand.rand() % 3 + 1);
            sys.play_one_shot(&creak, levels::group::PLAYER_FOOTSTEPS, Some(position), 0.0);
        }
        played
    }
}

/// Whether a sample exists (for --info's counts).
pub fn sample_exists(resman: &ResMan, name: &str) -> bool {
    resman.lookup(name, WAV, |_| true).is_some()
}

// --- the server's ambient sound (CSWSAmbientSound) ---------------------------------------------

/// CSWSAmbientSound and its setters (tsl-world's `area_objects_life`: the server object the runtime
/// shadows too); `ambient_writer` names tsl-net's 0x28 writers they send through.
pub use tsl_world::area_objects_life::{ServerAmbient, ambient_writer};

/// The server's ambient sound as the client's model holds it (what LoadFromMessage brings over).
impl From<&ServerAmbient> for AreaProperties {
    fn from(a: &ServerAmbient) -> AreaProperties {
        AreaProperties {
            music_on: a.music_on != 0,
            music_delay: a.music_delay,
            music_day: a.music_day as i32,
            music_night: a.music_night as i32,
            battle_on: a.battle_on != 0,
            music_battle: a.music_battle as i32,
            ambient_on: a.ambient_on != 0,
            ambient_day: a.ambient_day as i32,
            ambient_night: a.ambient_night as i32,
            ambient_day_volume: a.ambient_day_volume,
            ambient_night_volume: a.ambient_night_volume,
        }
    }
}

/// The layout's rooms as the client's CSWCArea::LoadArea makes them (CSWRoom's constructor,
/// SetRoomInfo with the layout's name and position, SetRoomEnvAudioProps with the .are's Rooms
/// list): each room's EnvAudio and AmbientScale is the first .are room of its name (ignoring
/// case), else the constructor's 0 and 1.0; a placeholder ("****") keeps those too.
pub fn layout_room_audio(layout: &[([u8; 16], [u32; 3])], rooms: &[RoomAudio]) -> Vec<tsl_world::area_objects_life::Room> {
    let names: Vec<Vec<u8>> = rooms.iter().map(|r| r.name.as_bytes().to_vec()).collect();
    let env: Vec<u32> = rooms.iter().map(|r| r.env_audio as u32).collect();
    let scale: Vec<u32> = rooms.iter().map(|r| r.ambient_scale.to_bits()).collect();
    layout
        .iter()
        .map(|(model, position)| {
            let mut room = tsl_world::area_objects_life::Room::new();
            room.set_room_info(*model, *position);
            room.set_room_env_audio_props(&names, &env, &scale);
            room
        })
        .collect()
}

#[cfg(test)]
mod server_ambient_tests {
    use super::*;

    /// CSWAmbientSound's constructor is both the server's defaults and the client's.
    #[test]
    fn the_server_and_client_defaults_agree() {
        assert_eq!(AreaProperties::from(&ServerAmbient::new(0x40)), AreaProperties::default());
    }

    #[test]
    fn layout_rooms_take_their_audio_by_name() {
        let name = |t: &str| tsl_world::object::resref_of_text(t.as_bytes());
        let rooms = vec![RoomAudio { name: "203tel_01a".into(), env_audio: 7, ambient_scale: 0.5 }, RoomAudio { name: "203tel_02a".into(), env_audio: 3, ambient_scale: 2.0 }];
        let made = layout_room_audio(&[(name("203TEL_02A"), [0; 3]), (name("203tel_09"), [0; 3]), (name("****"), [0; 3])], &rooms);
        assert_eq!((made[0].env_audio, f32::from_bits(made[0].ambient_scale)), (3, 2.0));
        // Not in the .are: the constructor's values (not the .are room at the same index).
        assert_eq!((made[1].env_audio, f32::from_bits(made[1].ambient_scale)), (0, 1.0));
        assert_eq!((made[2].placeholder, made[2].env_audio), (1, 0));
    }

    #[test]
    fn zero_area_props_detects_empty_saved_properties() {
        let mut p = AreaProperties::default();
        assert!(!is_zero_area_props(&p));
        p.music_delay = 0;
        p.music_day = 0;
        p.music_night = 0;
        p.music_battle = 0;
        p.ambient_day = 0;
        p.ambient_night = 0;
        p.ambient_day_volume = 0;
        p.ambient_night_volume = 0;
        assert!(is_zero_area_props(&p));
        p.music_day = 1;
        assert!(!is_zero_area_props(&p));
    }
}
