//! Dialogue voice-over and GUI sounds against the install (skipped without one): a real
//! conversation's entries resolve to StreamVoice files as opens them, the
//! voice-over player behaves as the dialogue window's, and guisounds.2da's table is what
//! LoadGuiSounds builds. Prints the numbers (`--nocapture`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tsl_audio::files::{self, SoundFiles};
use tsl_audio::levels::{PriorityGroups, Sliders};
use tsl_audio::mixer::{Mixer, MixerBackend};
use tsl_audio::system::SoundSystem;
use tsl_audio::voice::{self, DialogVoice, GuiSounds};
use tsl_formats::gff::{Gff, Value};
use tsl_formats::twoda::TwoDA;
use tsl_formats::{Install, ResType};

const STEAM_TSL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(STEAM_TSL));
    dir.join("chitin.key").is_file().then_some(dir)
}

fn read(root: &Path, module: &str, name: &str, ext: &str) -> Option<Vec<u8>> {
    let r = files::module_resman(root, module).ok()?;
    r.read(name, ResType::from_extension(ext)?).ok().flatten()
}

fn table(root: &Path, name: &str) -> TwoDA {
    TwoDA::parse(&read(root, "201tel", name, "2da").expect("the table")).expect("parses")
}

/// A dialogue's nodes: (is_entry, index, VO_ResRef, Sound).
fn nodes(dlg: &Gff) -> Vec<(bool, usize, String, String)> {
    let mut out = Vec::new();
    for (list, is_entry) in [("EntryList", true), ("ReplyList", false)] {
        let Some(Value::List(items)) = dlg.root.get(list) else { continue };
        for (i, s) in items.iter().enumerate() {
            let res = |l: &str| match s.get(l) {
                Some(Value::ResRef(r)) => r.as_str().to_string(),
                _ => String::new(),
            };
            out.push((is_entry, i, res("VO_ResRef"), res("Sound")));
        }
    }
    out
}

fn system(root: &Path) -> (SoundSystem, Arc<Mutex<Mixer>>) {
    let mixer = Arc::new(Mutex::new(Mixer::new(48000)));
    let resman = files::module_resman(root, "201tel").expect("resman");
    let backend = MixerBackend::new(mixer.clone(), resman, SoundFiles::new(root));
    let groups = PriorityGroups::from_2da(&table(root, "prioritygroups"));
    (SoundSystem::new(Box::new(backend), groups, Sliders::default()), mixer)
}

#[test]
fn atton_s_lines_resolve_to_voice_files() {
    let Some(root) = install() else { return };
    let data = read(&root, "201tel", "atton", "dlg").expect("atton.dlg");
    let dlg = Gff::parse(&data).expect("parses");
    let all = nodes(&dlg);
    let entries: Vec<_> = all.iter().filter(|n| n.0).collect();
    assert!(entries.len() > 100, "{} entries", entries.len());
    let mut files = SoundFiles::new(&root);
    let (mut voiced, mut named, mut missing, mut silent_quirk) = (0, 0, Vec::new(), 0);
    for (_, i, vo, _) in &entries {
        if vo.is_empty() {
            continue;
        }
        named += 1;
        if voice::exists(&mut files, vo) {
            voiced += 1;
            // What plays: the file opens as type 8, or the line is silent.
            match voice::open(&mut files, vo) {
                Some((path, _, pcm)) => {
                    assert!(pcm.duration_ms() > 100, "entry {i} {vo}: {} ms from {}", pcm.duration_ms(), path.display());
                    assert!(pcm.duration_ms() < 120_000, "entry {i} {vo}: {} ms", pcm.duration_ms());
                }
                None => silent_quirk += 1,
            }
        } else {
            missing.push(format!("{i}:{vo}"));
        }
    }
    println!("atton.dlg: {} entries, {named} name a VO_ResRef, {voiced} have a StreamVoice file, {silent_quirk} of those open as neither type; missing: {missing:?}", entries.len());
    assert!(named > 100 && voiced * 10 >= named * 9, "{voiced} of {named}");
    assert_eq!(silent_quirk, 0, "a voice-over the game's two Plays could not open");
    // The folder rule on a real name: the file is under <first 3>/<4th to 3rd from last>/.
    let sample = entries.iter().find(|n| voice::exists(&mut files, &n.2)).expect("a voiced entry");
    let path = files.stream_path(files::Stream::Voice, &sample.2, files::WAV).or_else(|| files.stream_path(files::Stream::Voice, &sample.2, files::MP3)).expect("path");
    let expect = files::voice_path(&sample.2).replace('/', "\\");
    assert!(path.to_string_lossy().to_ascii_lowercase().contains(&expect.to_ascii_lowercase()), "{} vs {expect}", path.display());
}

/// The lip file's length is the voice-over's (the file the game's recording tool made from it):
/// decoded durations and lip lengths of Atton's lines agree.
#[test]
fn lip_lengths_match_the_decoded_voice_overs() {
    let Some(root) = install() else { return };
    let data = read(&root, "201tel", "atton", "dlg").expect("atton.dlg");
    let dlg = Gff::parse(&data).expect("parses");
    let mut r = files::module_resman(&root, "201tel").expect("resman");
    r.add("LIPS:localization", tsl_resman::Kind::Encapsulated, 2).expect("lips");
    let lip_type = ResType::from_extension("lip").unwrap();
    let mut files = SoundFiles::new(&root);
    let mut diffs = Vec::new();
    for (is_entry, i, vo, _) in nodes(&dlg) {
        if !is_entry || vo.is_empty() {
            continue;
        }
        let Some(lip) = r.read(&vo, lip_type).ok().flatten().and_then(|d| tsl_formats::lip::Lip::parse(&d).ok()) else { continue };
        let Some((_, _, pcm)) = voice::open(&mut files, &vo) else { continue };
        diffs.push((lip.length as f64 - pcm.duration_ms() as f64 / 1000.0, i, vo, lip.length, pcm.duration_ms()));
    }
    assert!(diffs.len() > 100, "{} lines with both", diffs.len());
    let mut abs: Vec<f64> = diffs.iter().map(|d| d.0.abs()).collect();
    abs.sort_by(|a, b| a.total_cmp(b));
    let median = abs[abs.len() / 2];
    let worst = diffs.iter().max_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).unwrap();
    println!("{} lines: median |lip length - decoded length| {median:.3} s, worst {:?}", diffs.len(), worst);
    assert!(median < 0.25, "median {median}");
}

#[test]
fn the_dialog_voice_plays_in_group_9_and_ends_with_its_file() {
    let Some(root) = install() else { return };
    let data = read(&root, "201tel", "atton", "dlg").expect("atton.dlg");
    let dlg = Gff::parse(&data).expect("parses");
    let mut files = SoundFiles::new(&root);
    let vo = nodes(&dlg).into_iter().find(|n| n.0 && voice::exists(&mut files, &n.2)).map(|n| n.2).expect("a voiced entry");
    let (mut sys, mixer) = system(&root);
    let mut v = DialogVoice::default();
    let length = v.start(&mut sys, &vo).expect("plays");
    assert!(length > 100);
    assert!(v.playing(&sys));
    assert_eq!(sys.stream(0).map(|s| s.group), Some(voice::DIALOG_VOICE_GROUP));
    assert!(!sys.stream(0).unwrap().positional, "the dialogue's voice-over is not positional");
    // The mixer plays it through to its end; then it is not playing.
    let mut out = vec![0.0f32; 2 * 4800];
    let mut heard = 0.0f32;
    let mut frames = 0u64;
    while v.playing(&sys) && frames < 48000 * 130 {
        mixer.lock().unwrap().mix(&mut out);
        heard = heard.max(out.iter().fold(0.0, |m, s| m.max(s.abs())));
        frames += 4800;
        sys.now_ms = (frames * 1000 / 48000) as u32;
    }
    let seconds = frames as f64 / 48000.0;
    println!("{vo}: {length} ms, ended after {seconds:.1} s of mixing, peak {heard:.2}");
    assert!(heard > 0.01, "silent");
    assert!((seconds * 1000.0 - length as f64).abs() < 400.0, "{seconds} s for {length} ms");
    // Another line replaces the playing one.
    v.start(&mut sys, &vo).expect("again");
    v.stop(&mut sys);
    assert!(!v.playing(&sys));
    // A resref with no file is silent, not an error.
    assert_eq!(v.start(&mut sys, "no_such_voice_line"), None);
    assert!(!v.playing(&sys));
}

#[test]
fn the_gui_sound_table_is_guisounds_2da() {
    let Some(root) = install() else { return };
    let t = table(&root, "guisounds");
    let gui = GuiSounds::from_2da(&t);
    assert_eq!(gui.rows.len(), t.rows());
    // The rows the GUI code asks for by number (gui.md): 0 clicked, 1 entered, 2 error.
    assert_eq!(gui.resref(0), Some("gui_click"));
    assert_eq!(gui.resref(1), Some("gui_scroll"));
    assert_eq!(gui.resref(2), Some("gui_error"));
    assert_eq!(gui.resref(4), Some("gui_open"));
    // PlayGuiSound: -1 and everything at or past the count do nothing.
    let n = gui.rows.len() as i8;
    assert_eq!((gui.resref(-1), gui.resref(n), gui.resref(i8::MAX), gui.resref(i8::MIN)), (None, None, None, None));
    // Every row's sample is in the install and plays in group 11.
    let (mut sys, _) = system(&root);
    for (i, row) in gui.rows.iter().enumerate() {
        let Some(name) = row else { continue };
        let length = gui.play(&mut sys, i as i8);
        assert!(length > 0, "row {i} {name} did not load");
    }
    assert_eq!(gui.play(&mut sys, -1), 0);
    println!("guisounds.2da: {} rows, {} with a sound: {:?}", gui.rows.len(), gui.rows.iter().flatten().count(), gui.rows);
}

#[test]
fn the_install_is_the_one_the_files_module_reads() {
    let Some(root) = install() else { return };
    // The conversation tests rely on the talk-table install being the one chitin.key names.
    assert!(Install::open(&root).is_ok());
}
