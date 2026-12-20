//! Every module's area sound loads from the install, and what it names is where the game looks:
//! the music and ambience tracks (StreamMusic, MP3 then the WAVE-wrapped MP3), the looping sound
//! objects' streams (StreamSounds, WAV from byte 470), the one-shots' samples (the resource
//! manager). Prints the counts and the quirks the data meets (`--nocapture`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tsl_audio::area::AreaData;
use tsl_audio::files::{self, MP3, SoundFiles, Stream, WAV};
use tsl_audio::mixer::open_stream;
use tsl_resman::ResMan;

const STEAM_TSL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(STEAM_TSL));
    dir.join("chitin.key").is_file().then_some(dir)
}

/// The resource manager as the game has it with `module` loaded.
fn resman(root: &Path, module: &str) -> Option<ResMan> {
    files::module_resman(root, module).ok()
}

fn modules(root: &Path) -> Vec<String> {
    let mut names = BTreeSet::new();
    for e in std::fs::read_dir(root.join("modules")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if let Some(stem) = name.strip_suffix(".mod").or_else(|| name.strip_suffix(".rim"))
            && !stem.ends_with("_s")
        {
            names.insert(stem.to_string());
        }
    }
    names.into_iter().collect()
}

#[test]
fn every_area_sound_resolves() {
    let Some(root) = install() else {
        eprintln!("no KOTOR II install: skipped");
        return;
    };
    let mut files = SoundFiles::new(&root);
    let (mut areas, mut objects, mut looping, mut one_shot_names, mut stream_names) = (0, 0, 0, 0, 0);
    let mut missing_samples = BTreeSet::new();
    let mut missing_streams = BTreeSet::new();
    let mut missing_music = BTreeSet::new();
    let (mut pitch_kept, mut pitch_cleared, mut random_position, mut stereo_3d) = (0, 0, 0, 0);
    let mut tracks = BTreeSet::new();
    for module in modules(&root) {
        let Some(res) = resman(&root, &module) else { continue };
        let Some(ifo) = res.read("module", tsl_formats::ResType::from_extension("ifo").unwrap()).ok().flatten() else { continue };
        let Ok(ifo) = tsl_formats::gff::Gff::parse(&ifo) else { continue };
        let area = match ifo.root.get("Mod_Entry_Area") {
            Some(tsl_formats::gff::Value::ResRef(r)) => r.as_str().to_ascii_lowercase(),
            _ => continue,
        };
        let data = AreaData::load(&res, &area, None);
        areas += 1;
        let t = &data.tables;
        for (row, what) in [(data.props.music_day, "day"), (data.props.music_night, "night"), (data.props.music_battle, "battle")] {
            let info = t.music(row);
            if !info.resource.is_empty() {
                tracks.insert(info.resource.clone());
            }
            if !info.resource.is_empty() && files.stream_path(Stream::Music, &info.resource, WAV).is_none() && files.stream_path(Stream::Music, &info.resource, MP3).is_none() {
                missing_music.insert(format!("{module}: {what} music {}", info.resource));
            }
        }
        for row in [data.props.ambient_day, data.props.ambient_night] {
            let bed = t.ambience(row);
            // PlayAmbientSound: MP3 (the WAVE-wrapped MP3 or name.mp3), then WAV from byte 470.
            if !bed.is_empty() && open_stream(&mut files, Stream::Music, &bed, MP3).is_none() && open_stream(&mut files, Stream::Music, &bed, WAV).is_none() {
                missing_music.insert(format!("{module}: ambience {bed}"));
            }
        }
        for s in &data.sounds {
            objects += 1;
            let names: Vec<String> = s.sounds.iter().map(|r| String::from_utf8_lossy(r).trim_end_matches('\0').to_string()).filter(|n| !n.is_empty()).collect();
            let fixed = f32::from_bits(s.fixed_variance);
            if f32::from_bits(s.pitch_variation) != 0.0 {
                if (0.5..=2.0).contains(&fixed) { pitch_cleared += 1 } else { pitch_kept += 1 }
            }
            random_position += (s.random_position != 0) as usize;
            if s.looping != 0 {
                looping += 1;
                for n in names {
                    stream_names += 1;
                    if files.stream_path(Stream::Sounds, &n, WAV).is_none() {
                        missing_streams.insert(n);
                    }
                }
            } else {
                for n in names {
                    one_shot_names += 1;
                    match files::sample(&res, &n) {
                        None => {
                            missing_samples.insert(n);
                        }
                        Some(d) if s.positional != 0 => {
                            if tsl_audio::decode::probe(&d).ok().and_then(|i| i.format).is_some_and(|f| f.channels != 1) {
                                stereo_3d += 1;
                            }
                        }
                        Some(_) => {}
                    }
                }
            }
        }
    }
    println!("{areas} areas, {objects} sound objects ({looping} looping streams), {} music tracks", tracks.len());
    println!("  one-shot sounds named: {one_shot_names}, not found as samples: {} {:?}", missing_samples.len(), missing_samples.iter().take(8).collect::<Vec<_>>());
    println!("  looping sounds named: {stream_names}, not in StreamSounds: {} {:?}", missing_streams.len(), missing_streams.iter().take(8).collect::<Vec<_>>());
    println!("  music and ambience missing: {} {:?}", missing_music.len(), missing_music.iter().take(8).collect::<Vec<_>>());
    println!("  pitch variation kept (FixedVariance outside 0.5..2): {pitch_kept}, cleared by FixedVariance: {pitch_cleared}");
    println!("  RandomPosition set (no effect in this build): {random_position}; stereo samples on positional objects (never play): {stereo_3d}");
    assert!(areas > 90, "only {areas} areas loaded");
    assert!(objects > 3000);
    // What the data names and the install lacks (the game fails on them the same way): a
    // handful, not a pattern.
    assert!(missing_music.len() <= 2 && missing_streams.len() <= 2 && missing_samples.len() <= 7, "more missing than the install's known gaps");
}

/// The player's footsteps (P_MAL_A_MED_01, the viewer's stand-in) on each walkable surface name
/// surfacemat.2da gives a sound: the sample footstepsounds.2da names plays, with the group's
/// pitch variance drawing rand.
#[test]
fn player_footsteps_resolve() {
    use std::sync::{Arc, Mutex};
    use tsl_audio::area::Footsteps;
    use tsl_audio::levels::{PriorityGroups, Sliders};
    use tsl_audio::mixer::{Mixer, MixerBackend};
    use tsl_audio::system::SoundSystem;
    let Some(root) = install() else { return };
    let res = resman(&root, "203tel").unwrap();
    let steps = Footsteps::load(&res);
    let app = steps.appearance.as_ref().unwrap();
    let row = (0..app.rows()).find(|&r| app.get(r, "label").is_some_and(|l| l.eq_ignore_ascii_case("P_MAL_A_MED_01"))).unwrap();
    let groups = res.read("prioritygroups", tsl_formats::ResType::from_extension("2da").unwrap()).unwrap().unwrap();
    let groups = PriorityGroups::from_2da(&tsl_formats::twoda::TwoDA::parse(&groups).unwrap());
    let backend = MixerBackend::new(Arc::new(Mutex::new(Mixer::new(44100))), files::module_resman(&root, "203tel").unwrap(), SoundFiles::new(&root));
    let mut sys = SoundSystem::new(Box::new(backend), groups, Sliders::default());
    let mut heard = Vec::new();
    for material in [1u32, 3, 4, 5, 6, 9, 10, 11, 14] {
        let before = sys.rand;
        let played = steps.step(&mut sys, row, [0.0, 0.0, 0.0], material, true);
        assert!(played.is_some(), "material {material}");
        assert_ne!(sys.rand, before, "rand() % 3 for the column, then the pitch variance");
        heard.push(played.unwrap());
    }
    println!("footsteps: {heard:?}");
    assert_eq!(sys.playing().0, heard.len(), "every step started a voice");
    // Out of the group's reach (Player_Footsteps: 10 m, + 2): nothing.
    assert!(steps.step(&mut sys, row, [20.0, 0.0, 0.0], 4, true).is_none());
}
