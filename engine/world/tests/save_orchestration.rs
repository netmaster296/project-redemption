//! The save's orchestration (tsl-module's SaveGame and, run over tsl-world by
//! `save::orchestration`) against the test library:
//! each save loaded and written again through the steps, its resource list against the game's
//! and every file against the writer's own; savenfo.res built from the standalone field lists (the
//! manual save's and DoPCAutosave's) against the game's files byte for byte; SaveGame's slot
//! made, cleaned, refused. Nothing is checked without the install and the library
//! (`TSL_TEST_SAVES` for another library); scratch folders go under the system's temp folder.

use std::path::{Path, PathBuf};

use tsl_formats::erf::Erf;
use tsl_module::save_steps::{self as lift, Autosave, InfoValues, SaveSteps, Steps};
use tsl_module::save_game::Table;
use tsl_world::save::env::{GameEnv, WriteOptions};
use tsl_world::save::game::{GAME_FILE, Nfo, raw};
use tsl_world::save::gff::{F, write_gff};
use tsl_world::save::orchestration::out_of;

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn library() -> PathBuf {
    std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into())
}

fn save_dirs() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(library()) else { return Vec::new() };
    let mut dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("savenfo.res").is_file()).collect();
    dirs.sort();
    dirs
}

fn scratch(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tsl-save-orchestration-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An archive's entries: (name, type), in order.
fn entry_list(bytes: &[u8]) -> Vec<(String, u16)> {
    let erf = Erf::parse(bytes.to_vec()).expect("an ERF");
    erf.entries.iter().map(|e| (e.resref.as_str().to_ascii_lowercase(), e.restype.0)).collect()
}

fn folder_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    names.sort();
    names
}

/// Every save of the library written again through the steps (`GameEnv::write`, its own dates):
/// the same files as the folder's; SAVEGAME.sav's resources the game's, in its order; each file
/// what the writers give for it (`GameEnv::files`, the path before the orchestration), byte for
/// byte; the files written in order.
#[test]
fn every_save_written_through_the_steps_holds_the_games_resources() {
    let Ok(env) = GameEnv::open(Path::new(INSTALL)) else { return };
    let out = scratch("steps");
    let mut checked = 0;
    for dir in save_dirs() {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut saved = env.load(&dir).unwrap_or_else(|e| panic!("{name}: {e}"));
        let expected = env.files(&saved, saved.build, false);
        let target = out.join(&name);
        let written = env.write(&mut saved, &target, &WriteOptions { keep_times: true, overwrite: true, ..WriteOptions::default() }).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(folder_names(&target), folder_names(&dir), "{name}: the folder's files");
        let original = std::fs::read(dir.join(GAME_FILE)).unwrap();
        let ours = std::fs::read(target.join(GAME_FILE)).unwrap();
        assert_eq!(entry_list(&ours), entry_list(&original), "{name}: SAVEGAME.sav's resources");
        for (file, bytes) in &expected {
            let ours = std::fs::read(target.join(file)).unwrap();
            assert!(ours == *bytes, "{name}: {file} differs from the writers' ({} and {} bytes)", ours.len(), bytes.len());
        }
        // The order the steps wrote them: the screenshot, then.
        let order: Vec<String> = written.files.iter().map(|(f, _)| f.to_ascii_lowercase()).collect();
        let at = |f: &str| order.iter().position(|o| o == f).unwrap_or_else(|| panic!("{name}: {f} written"));
        assert!(at("partytable.res") < at("globalvars.res") && at("globalvars.res") < at("savenfo.res") && at("savenfo.res") < at("savegame.sav"), "{name}: {order:?}");
        if let Some(s) = order.iter().position(|o| o == "screen.tga") {
            assert!(s < at("partytable.res"), "{name}: the screenshot first");
        }
        eprintln!("{name}: {} files, {} resources in SAVEGAME.sav, as the game's", order.len(), entry_list(&ours).len());
        checked += 1;
    }
    let _ = std::fs::remove_dir_all(&out);
    eprintln!("{checked} saves written through the steps");
}

/// A savenfo.res's values as the steps ask for them (the file read back).
struct FileValues(tsl_world::save::Out);

fn text(o: &tsl_world::save::Out, label: &str) -> Vec<u8> {
    match o.get(label) {
        Some(F::Data(_, d)) if d.len() >= 4 => d[4..].to_vec(),
        _ => Vec::new(),
    }
}

impl InfoValues for FileValues {
    fn area_name(&mut self) -> Vec<u8> {
        text(&self.0, "AREANAME")
    }
    fn played_seconds(&mut self) -> u32 {
        self.0.value("TIMEPLAYED").unwrap_or(0)
    }
    fn cheat_flags(&mut self) -> u8 {
        self.0.value("CHEATUSED").unwrap_or(0) as u8
    }
    fn save_name(&mut self) -> Vec<u8> {
        text(&self.0, "SAVEGAMENAME")
    }
    fn timestamp(&mut self) -> u64 {
        match self.0.get("TIMESTAMP") {
            Some(F::Data(_, d)) if d.len() == 8 => u64::from_le_bytes(d[..8].try_into().unwrap()),
            _ => 0,
        }
    }
    fn pc_name(&mut self) -> Vec<u8> {
        text(&self.0, "PCNAME")
    }
    fn save_number(&mut self) -> u32 {
        self.0.value("SAVENUMBER").unwrap_or(0)
    }
    fn gameplay_hint(&mut self) -> u8 {
        self.0.value("GAMEPLAYHINT").unwrap_or(0) as u8
    }
    fn story_hint(&mut self, i: u32) -> u8 {
        self.0.value(&format!("STORYHINT{i}")).unwrap_or(0) as u8
    }
    fn live_content(&mut self, slot: i32) -> Vec<u8> {
        text(&self.0, &format!("LIVE{slot}"))
    }
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>> {
        let mut slots: Vec<Option<Vec<u8>>> = Vec::new();
        for (label, f) in &self.0.fields {
            let (Some(n), F::Data(_, d)) = (label.strip_prefix("PORTRAIT"), f) else { continue };
            let slot: usize = n.parse().unwrap();
            if slots.len() <= slot {
                slots.resize(slot + 1, None);
            }
            slots[slot] = Some(d[1..1 + d[0] as usize].to_vec());
        }
        slots
    }
}

/// Every manual save's savenfo.res is field list over its own values, written by
/// tsl-world's CResGFF writer: the game's file, byte for byte.
#[test]
fn the_steps_savenfo_is_the_games_file() {
    let mut checked = 0;
    for dir in save_dirs() {
        let bytes = std::fs::read(dir.join("savenfo.res")).unwrap();
        let top = raw(&bytes).expect("savenfo.res");
        if top.get("PCAUTOSAVE").is_some() {
            continue;
        }
        let module = String::from_utf8_lossy(&text(&top, "LASTMODULE")).into_owned();
        let fields = lift::save_info(&mut FileValues(top.clone()), &module);
        let ours = write_gff(b"NFO ", &out_of(&fields, top.id));
        assert!(ours == bytes, "{dir:?}: savenfo.res from the steps' fields differs ({} and {} bytes)", ours.len(), bytes.len());
        // And through the save screen's path (`SavedGame::set_nfo`): the same file.
        let nfo = Nfo {
            area_name: text(&top, "AREANAME"),
            played: top.value("TIMEPLAYED").unwrap(),
            cheat: top.value("CHEATUSED").unwrap() as u8,
            name: text(&top, "SAVEGAMENAME"),
            timestamp: FileValues(top.clone()).timestamp(),
            number: top.value("SAVENUMBER").unwrap(),
            portraits: FileValues(top.clone()).portraits().into_iter().flatten().map(|p| String::from_utf8(p).unwrap()).collect(),
            ..Nfo::default()
        };
        let built = tsl_world::save::game::nfo_out(&top, &nfo);
        assert!(write_gff(b"NFO ", &built) == bytes, "{dir:?}: nfo_out");
        checked += 1;
    }
    eprintln!("{checked} manual saves' savenfo.res byte for byte");
}

/// A transition autosave's values for DoPCAutosave (the file read back, AUTOSAVEPARAMS included).
struct AutosaveFile {
    values: FileValues,
    steps: Steps,
    screens: tsl_formats::twoda::TwoDA,
}

impl InfoValues for AutosaveFile {
    fn area_name(&mut self) -> Vec<u8> {
        self.values.area_name()
    }
    fn played_seconds(&mut self) -> u32 {
        self.values.played_seconds()
    }
    fn cheat_flags(&mut self) -> u8 {
        self.values.cheat_flags()
    }
    fn save_name(&mut self) -> Vec<u8> {
        self.values.save_name()
    }
    fn timestamp(&mut self) -> u64 {
        self.values.timestamp()
    }
    fn pc_name(&mut self) -> Vec<u8> {
        self.values.pc_name()
    }
    fn save_number(&mut self) -> u32 {
        self.values.save_number()
    }
    fn gameplay_hint(&mut self) -> u8 {
        self.values.gameplay_hint()
    }
    fn story_hint(&mut self, i: u32) -> u8 {
        self.values.story_hint(i)
    }
    fn portraits(&mut self) -> Vec<Option<Vec<u8>>> {
        self.values.portraits()
    }
}

impl SaveSteps for AutosaveFile {
    fn module_resource_name(&mut self) -> String {
        String::new()
    }
    fn save_state(&mut self) -> (String, String) {
        Default::default()
    }
    fn save_module_state(&mut self) {}
    fn save_party(&mut self, _: &str, _: bool) {}
    fn save_globals(&mut self, _: &str) {}
    fn write_info(&mut self, _: &str, _: u16, fields: &[lift::Field]) {
        self.steps.info = fields.to_vec();
    }
    fn create_archive(&mut self, _: &str) {}
    fn import_files(&mut self, _: &str, _: (i32, i32)) {}
    fn finish_archive(&mut self, _: &str, _: bool) {}
}

impl Autosave for AutosaveFile {
    fn create_directory(&mut self, _: &str) -> bool {
        true
    }
    fn clean_directory(&mut self, _: &str) {}
    fn load_step(&mut self) -> u8 {
        100
    }
    fn save_party_table(&mut self, _: &str) {}
    fn talk(&mut self, _: i32) -> Vec<u8> {
        self.values.area_name()
    }
    fn load_screens(&mut self) -> Option<&dyn Table> {
        Some(&self.screens)
    }
    fn exists(&mut self, _: &str, _: u16) -> bool {
        false
    }
    fn load_music(&mut self, _: &str) -> Vec<u8> {
        self.steps.facts.load_music.clone()
    }
    fn move_movies(&mut self) -> Vec<Vec<u8>> {
        self.steps.facts.movies.clone()
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.steps.facts.world_time
    }
    fn time_of_day(&mut self, _: u32) -> (u32, u32, u32, u32) {
        self.steps.facts.time_of_day
    }
    fn module_date(&mut self) -> (u32, u32, u32, u32) {
        self.steps.facts.module_date
    }
    fn start_waypoint(&mut self) -> Vec<u8> {
        self.steps.facts.start_waypoint.clone()
    }
    fn status_summary(&mut self) -> [u32; 10] {
        self.steps.facts.status
    }
    fn copy_file(&mut self, _: &str, _: &str, _: u16) {}
}

/// Every transition autosave's savenfo.res is DoPCAutosave's field list over its own values
/// (the screenshot from loadscreens.2da as the install has it), written by tsl-world's writer:
/// the game's file, byte for byte.
#[test]
fn dopcautosaves_savenfo_is_the_games_file() {
    let Ok(env) = GameEnv::open(Path::new(INSTALL)) else { return };
    let screens = env.res.read("loadscreens", tsl_formats::ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok()).expect("loadscreens.2da");
    let mut checked = 0;
    for dir in save_dirs() {
        let bytes = std::fs::read(dir.join("savenfo.res")).unwrap();
        let top = raw(&bytes).expect("savenfo.res");
        let Some(F::Struct(params)) = top.get("AUTOSAVEPARAMS").cloned() else { continue };
        let Some(F::Struct(status)) = params.get("STATUSSUMMARY").cloned() else { panic!("STATUSSUMMARY") };
        let module = String::from_utf8_lossy(&text(&top, "LASTMODULE")).into_owned();
        let v = |o: &tsl_world::save::Out, l: &str| o.value(l).unwrap_or(0);
        let mut words = [0u32; 10];
        for (label, bit) in [("DISPLAYSPENDING", 0), ("SOUNDPENDING", 1), ("ITEMRECEIVED", 2), ("ITEMLOST", 3), ("JOURNAL", 4), ("LEVELUPSOUND", 5), ("NEWQUESTSOUND", 6), ("COMPLETESOUND", 7), ("DARKALIGNSOUND", 8), ("LIGHTALIGNSOUND", 9), ("CREDITSNET", 10)] {
            words[0] |= (v(&status, label) & 1) << bit;
        }
        words[1] = v(&status, "LIGHTSHIFT") | v(&status, "DARKSHIFT") << 8;
        for (i, label) in ["CREDITS", "XP", "STEALTHXP", "SUPPRESSED", "INFGAIN", "INFLOST", "MAXFPGAIN", "MAXFPLOST"].into_iter().enumerate() {
            words[2 + i] = v(&status, label);
        }
        let facts = lift::Facts {
            load_music: text(&params, "LOADMUSIC"),
            movies: (1..7).map(|i| text(&params, &format!("MOVIE{i}"))).collect(),
            world_time: (v(&params, "TIME_PAUSEDAY"), v(&params, "TIME_PAUSETIME")),
            time_of_day: (0, v(&params, "TIME_MINUTE"), v(&params, "TIME_SECOND"), v(&params, "TIME_MILLISECOND")),
            module_date: (v(&params, "TIME_YEAR"), v(&params, "TIME_MONTH"), v(&params, "TIME_DAY"), v(&params, "TIME_HOUR")),
            start_waypoint: text(&params, "STARTWAYPOINT"),
            status: words,
            ..lift::Facts::default()
        };
        let modulesave = env.res.read("modulesave", tsl_formats::ResType(2017)).ok().flatten().and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok());
        let mut h = AutosaveFile { values: FileValues(top.clone()), steps: Steps::new(facts), screens: tsl_formats::twoda::TwoDA::parse(&screens.write().unwrap()).unwrap() };
        lift::pc_autosave(&mut h, modulesave.as_ref().map(|t| t as &dyn Table), &module);
        let ours = write_gff(b"NFO ", &out_of(&h.steps.info, top.id));
        assert!(ours == bytes, "{dir:?}: DoPCAutosave's savenfo.res differs ({} and {} bytes)", ours.len(), bytes.len());
        checked += 1;
    }
    eprintln!("{checked} autosaves' savenfo.res byte for byte");
}

/// SaveGame through tsl-world: a new slot is made under the saves folder with the game's name
/// and holds the save; an existing slot's files of a known type are removed first (CleanDirectory:
/// a stale pifo.ifo goes, a file of no known type stays); the memorial slots are refused before
/// anything is touched.
#[test]
fn savegame_makes_cleans_and_refuses_slots() {
    let Ok(env) = GameEnv::open(Path::new(INSTALL)) else { return };
    let dir = library().join("201TEL");
    let Ok(mut saved) = env.load(&dir) else { return };
    let saves = scratch("slots");
    let top = saved.info.clone();
    let nfo = Nfo { area_name: text(&top, "AREANAME"), played: 100, name: b"Before the trial".to_vec(), number: 4, portraits: vec!["po_pfhc06".into()], ..Nfo::default() };
    let options = WriteOptions { nfo: Some(nfo), name: Some(b"Before the trial".to_vec()), number: Some(4), ..WriteOptions::default() };
    let done = env.save_game(&mut saved, &saves, 4, "Game3", &options).expect("a new slot");
    let slot = saves.join("000004 - Game3");
    assert_eq!(done.folder, slot);
    assert_eq!(folder_names(&slot), ["globalvars.res", "partytable.res", "savegame.sav", "savenfo.res", "screen.tga"]);
    let info = raw(&std::fs::read(slot.join("savenfo.res")).unwrap()).unwrap();
    let labels: Vec<&str> = info.fields.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(&labels[..9], ["AREANAME", "LASTMODULE", "TIMEPLAYED", "CHEATUSED", "SAVEGAMENAME", "TIMESTAMP", "PCNAME", "SAVENUMBER", "GAMEPLAYHINT"]);
    assert_eq!(text(&info, "SAVEGAMENAME"), b"Before the trial");
    assert_eq!(info.value("SAVENUMBER"), Some(4));
    assert_eq!(entry_list(&std::fs::read(slot.join(GAME_FILE)).unwrap()), entry_list(&std::fs::read(dir.join(GAME_FILE)).unwrap()));
    // The slot again, with a stale autosave file and a file of no known type in it.
    std::fs::write(slot.join("pifo.ifo"), b"stale").unwrap();
    std::fs::write(slot.join("CORRUPT"), b"").unwrap();
    let mut saved = env.load(&dir).unwrap();
    env.save_game(&mut saved, &saves, 4, "Game3", &options).expect("the slot written over");
    let names = folder_names(&slot);
    assert!(!names.contains(&"pifo.ifo".to_string()), "CleanDirectory removed the .ifo: {names:?}");
    assert!(names.contains(&"corrupt".to_string()), "a file of no known type stays: {names:?}");
    // The memorial slots: refused, nothing made.
    for (n, tail) in [(2, "Game1"), (7, "Game6"), (11, "Game10")] {
        let mut saved = env.load(&dir).unwrap();
        let e = env.save_game(&mut saved, &saves, n, tail, &options).expect_err("a memorial save");
        assert!(e.contains("memorial"), "{e}");
        assert!(!saves.join(format!("{n:06} - {tail}")).exists());
    }
    let _ = std::fs::remove_dir_all(&saves);
}
