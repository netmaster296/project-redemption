//! Creature sound sets, weapon sounds and barks against the install (skipped without one):
//! every sound set's SSF entries resolve through dialog.tlk to StreamSounds files as
//! PlaySoundSetSound opens them, every weaponsounds.2da cell is a sample the resource manager
//! has, and a bark's stream is the one SetBark builds. Prints the numbers (`--nocapture`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tsl_audio::combat::WeaponSounds;
use tsl_audio::creature::{BarkVoice, CreatureVoices, SoundSetList, VoiceCall};
use tsl_audio::files::{self, SoundFiles, Stream, WAV};
use tsl_audio::levels::{PriorityGroups, Sliders};
use tsl_audio::mixer::{Mixer, MixerBackend};
use tsl_audio::system::SoundSystem;
use tsl_formats::ResType;
use tsl_formats::ssf::Ssf;
use tsl_formats::tlk::Tlk;
use tsl_formats::twoda::TwoDA;

const STEAM_TSL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(STEAM_TSL));
    dir.join("chitin.key").is_file().then_some(dir)
}

fn read(root: &Path, name: &str, ext: &str) -> Option<Vec<u8>> {
    let r = files::module_resman(root, "201tel").ok()?;
    r.read(name, ResType::from_extension(ext)?).ok().flatten()
}

fn table(root: &Path, name: &str) -> TwoDA {
    TwoDA::parse(&read(root, name, "2da").expect("the table")).expect("parses")
}

fn system(root: &Path) -> SoundSystem {
    let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
    let resman = files::module_resman(root, "201tel").expect("resman");
    let backend = MixerBackend::new(mixer, resman, SoundFiles::new(root));
    SoundSystem::new(Box::new(backend), PriorityGroups::from_2da(&table(root, "prioritygroups")), Sliders::default())
}

#[test]
fn every_sound_sets_entries_resolve_to_stream_sounds() {
    let Some(root) = install() else { return };
    let list = SoundSetList::from_2da(&table(&root, "soundset"));
    let tlk = Tlk::parse(std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk")).expect("tlk");
    let mut sf = SoundFiles::new(&root);
    let (mut sets, mut entries, mut found, mut missing) = (0, 0, 0, Vec::new());
    for row in 0..list.rows.len() {
        let Some(name) = list.ssf(row as i16) else { continue };
        let Some(data) = read(&root, name, "ssf") else { missing.push(format!("{name}.ssf")); continue };
        let ssf = Ssf::parse(&data).expect("ssf");
        sets += 1;
        for index in 1..=28u16 {
            let Some(strref) = ssf.strref(index) else { continue };
            let Some(sound) = tlk.entry(strref).map(|e| e.sound.as_str().to_string()).filter(|s| !s.is_empty()) else { continue };
            entries += 1;
            if sf.stream_path(Stream::Sounds, &sound, WAV).is_some() {
                found += 1;
            } else {
                missing.push(format!("{name} {index}: {sound}"));
            }
        }
    }
    println!("{sets} sound sets, {entries} entries with a sound, {found} in StreamSounds, {} missing {:?}", missing.len(), &missing[..missing.len().min(5)]);
    assert!(sets > 50 && found > entries * 9 / 10);
}

#[test]
fn a_sound_set_entry_plays_as_a_stream_in_its_group() {
    let Some(root) = install() else { return };
    let list = SoundSetList::from_2da(&table(&root, "soundset"));
    let tlk = Tlk::parse(std::fs::read(root.join("dialog.tlk")).expect("tlk")).expect("tlk");
    let mut sys = system(&root);
    let mut sf = SoundFiles::new(&root);
    let mut voices = CreatureVoices::default();
    let row = (0..list.rows.len()).find(|&r| list.ssf(r as i16) == Some("c_kinrath")).expect("Kinrath");
    let ssf = Ssf::parse(&read(&root, list.ssf(row as i16).unwrap(), "ssf").unwrap()).unwrap();
    // The first entry of the set that has a line (n_commm.ssf names empty tlk entries, so it has none).
    let sound = (1..=28u16).filter_map(|i| ssf.strref(i)).map(|s| tlk.entry(s).unwrap().sound.as_str().to_string()).find(|s| !s.is_empty()).expect("a line");
    assert!(sf.stream_path(Stream::Sounds, &sound, WAV).is_some(), "{sound}");
    let call = VoiceCall { sound, group: 0x11, position: Some([1.0, 2.0, 0.0]) };
    let length = voices.play(&mut sys, 0x7f00_0001, &call);
    println!("kinrath line {}: {length} ms", call.sound);
    assert!(length > 0 && voices.playing(&sys, 0x7f00_0001));
    // A second call drops the first: one stream per creature.
    voices.play(&mut sys, 0x7f00_0001, &call);
    assert_eq!(sys.playing().1, 1);
}

#[test]
fn every_weapon_sound_cell_is_a_sample() {
    let Some(root) = install() else { return };
    let t = table(&root, "weaponsounds");
    let resman = files::module_resman(&root, "201tel").unwrap();
    let (mut cells, mut found, mut missing) = (0, 0, Vec::new());
    for row in 0..t.rows() {
        for c in 2..t.row(row).len() {
            let v = t.cell(row, c).trim().to_ascii_lowercase();
            if v.is_empty() || v == "****" {
                continue;
            }
            cells += 1;
            if resman.read(&v, WAV).ok().flatten().is_some() {
                found += 1;
            } else {
                missing.push(v);
            }
        }
    }
    println!("{cells} weaponsounds cells, {found} samples, missing {missing:?}");
    let w = WeaponSounds::from_2da(t);
    assert!(w.swing(1, "SwingShort", 0).is_some());
    assert!(found * 100 >= cells * 95);
}

#[test]
fn a_bark_is_a_voice_stream_over_the_object() {
    let Some(root) = install() else { return };
    let mut sys = system(&root);
    let mut bark = BarkVoice::default();
    // A line of Atton's.
    let length = bark.start(&mut sys, "gblatton028", Some([3.0, 4.0, 1.0]));
    println!("bark gblatton028: {length:?} ms");
    assert!(length.is_some_and(|l| l > 0) && bark.playing(&sys));
    // The next bark replaces it; a missing file is silent.
    assert_eq!(bark.start(&mut sys, "no_such_bark", None), None);
    assert!(!bark.playing(&sys));
}
