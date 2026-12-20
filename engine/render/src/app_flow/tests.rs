use super::*;
use std::collections::HashSet;

/// A host that logs every call as text and answers from fields.
#[derive(Default)]
pub struct Log {
    pub calls: Vec<String>,
    pub engine: bool,
    pub clock: u32,
    /// Milliseconds the clock moves on each `now_ms` call.
    pub step: u32,
    pub low: Vec<u32>,
    pub next_source: u32,
    pub playing: HashSet<u32>,
    pub file_playing: Vec<u8>,
    pub app: bool,
    pub internal: bool,
    pub module: Vec<u8>,
    pub story: bool,
    pub ini: Vec<u8>,
    pub tables: Vec<(&'static str, Vec<u8>)>,
}

impl Host for Log {
    fn sound_engine(&self) -> bool {
        self.engine
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.calls.push(format!("state {state} {flag}"));
    }
    fn stream_new(&mut self, kind: u32) -> u32 {
        self.next_source += 1;
        self.calls.push(format!("new {kind} -> {}", self.next_source));
        self.next_source
    }
    fn stream_set_looping(&mut self, source: u32, on: u32) {
        self.calls.push(format!("looping {source} {on}"));
    }
    fn stream_set_volume(&mut self, source: u32, volume: u8) {
        self.calls.push(format!("volume {source} {volume}"));
    }
    fn stream_set_priority_group(&mut self, source: u32, group: u8) {
        self.calls.push(format!("group {source} {group}"));
    }
    fn stream_play(&mut self, source: u32, resref: &[u8], kind: u32, a: u32, b: u32, c: u32) {
        self.calls.push(format!("play {source} {} {kind} {a} {b} {c}", String::from_utf8_lossy(resref)));
        self.playing.insert(source);
    }
    fn stream_is_playing(&mut self, source: u32) -> bool {
        self.playing.contains(&source)
    }
    fn stream_resume(&mut self, source: u32) {
        self.calls.push(format!("resume {source}"));
    }
    fn stream_file_playing(&mut self, _source: u32) -> Vec<u8> {
        self.file_playing.clone()
    }
    fn stream_stop(&mut self, source: u32, arg: u32) {
        self.calls.push(format!("stop {source} {arg}"));
        self.playing.remove(&source);
    }
    fn stream_free(&mut self, source: u32) {
        self.calls.push(format!("free {source}"));
    }
    fn stream_fade(&mut self, source: u32, ms: u32) {
        self.calls.push(format!("fade {source} {ms}"));
    }
    fn sound_render(&mut self) {
        self.calls.push("render".into());
    }
    fn now_ms(&mut self) -> u32 {
        let now = self.clock;
        self.clock += self.step;
        now
    }
    fn low_res_timer(&mut self) -> u32 {
        self.low.remove(0)
    }
    fn server_app(&self) -> bool {
        self.app
    }
    fn server_internal(&self) -> bool {
        self.internal
    }
    fn server_module_name(&mut self) -> Vec<u8> {
        self.module.clone()
    }
    fn module_is_story(&mut self, module: &[u8]) -> bool {
        self.calls.push(format!("story? {}", String::from_utf8_lossy(module)));
        self.story
    }
    fn ini_read(&mut self, file: &str, section: &str, key: &str) -> Vec<u8> {
        self.calls.push(format!("ini read {file} [{section}] {key}"));
        self.ini.clone()
    }
    fn ini_write_int(&mut self, value: i32, file: &str, section: &str, key: &str) {
        self.calls.push(format!("ini write {value} {file} [{section}] {key}"));
    }
    fn load_2da(&mut self, name: &str) -> Option<C2da> {
        self.calls.push(format!("2da {name}"));
        let file = self.tables.iter().find(|(n, _)| *n == name)?.1.clone();
        C2da::load(&file).ok()
    }
    fn set_hint_text(&mut self, strref: i32) {
        self.calls.push(format!("hint {strref}"));
    }
}

fn hints(rows: &[&str]) -> Vec<u8> {
    let mut t = String::from("2DA V2.0\n\n  GamePlayHint\n");
    for (i, r) in rows.iter().enumerate() {
        t.push_str(&format!("{i} {r}\n"));
    }
    t.into_bytes()
}

fn story(rows: &[(i32, &str)]) -> Vec<u8> {
    let mut t = String::from("2DA V2.0\n\n  AreaNumber StoryHint\n");
    for (i, (a, h)) in rows.iter().enumerate() {
        t.push_str(&format!("{i} {a} {h}\n"));
    }
    t.into_bytes()
}

/// gameplay branch: GetINTEntry either gives the strref and the row advances (a
/// byte), or the row restarts at 0 and the first row answers; an empty table answers 0 and leaves row 0.
#[test]
fn the_gameplay_hint_rotates_and_wraps_to_row_zero() {
    let mut host = Log { tables: vec![("loadscreenhints", hints(&["100", "200", "300"]))], ..Default::default() };
    let mut app = App::default();
    let got: Vec<i32> = (0..5).map(|_| next_hint_strref(&mut app, &mut host, b"", 1)).collect();
    assert_eq!(got, [100, 200, 300, 100, 200]);
    assert_eq!(app.gameplay_row, 2);
    // A byte: row 255's successor wraps to 0 in the game's `add cl, 1`; the table has no row 255, so it restarts anyway.
    app.gameplay_row = 255;
    assert_eq!(next_hint_strref(&mut app, &mut host, b"", 1), 100);
    assert_eq!(app.gameplay_row, 1);
    // An empty (**** ) cell is not found: the row restarts and the second read of row 0 fails the same way.
    let mut host = Log { tables: vec![("loadscreenhints", hints(&["****"]))], ..Default::default() };
    let mut app = App { gameplay_row: 0, ..Default::default() };
    assert_eq!(next_hint_strref(&mut app, &mut host, b"", 1), 0);
    assert_eq!(app.gameplay_row, 0);
    // No table: 0, the row untouched.
    let mut host = Log::default();
    let mut app = App { gameplay_row: 7, ..Default::default() };
    assert_eq!(next_hint_strref(&mut app, &mut host, b"", 1), 0);
    assert_eq!(app.gameplay_row, 7);
}

/// The 2DA is chosen by `mode` (1: gameplay, 2: story) and otherwise by the server's module: only with the server app, its
/// internal and answering 1 is it the story table.
#[test]
fn the_mode_and_the_servers_module_choose_the_table() {
    let tables = vec![("loadscreenhints", hints(&["11"])), ("loadstoryhints", story(&[(3, "33")]))];
    let run = |mode: u8, app: bool, internal: bool, is_story: bool| {
        let mut host = Log { tables: tables.clone(), app, internal, story: is_story, ..Default::default() };
        let mut state = App::default();
        let v = next_hint_strref(&mut state, &mut host, b"301NAR", mode);
        (v, host.calls.iter().any(|c| c == "2da loadstoryhints"), host.calls.iter().any(|c| c.starts_with("story?")))
    };
    assert_eq!(run(1, true, true, true), (11, false, false), "mode 1 is the gameplay hints whatever the server says");
    assert_eq!(run(2, false, false, false), (33, true, false), "mode 2 is the story hints without asking");
    assert_eq!(run(0, true, true, true), (33, true, true));
    assert_eq!(run(0, true, true, false), (11, false, true));
    assert_eq!(run(0, true, false, true), (11, false, false), "no internal object: not asked");
    assert_eq!(run(0, false, true, true), (11, false, false), "no server app: not asked");
    assert_eq!(run(7, true, true, true), (33, true, true), "any other mode asks too");
}

/// The story branch: the category is the first character minus '0' (0 to 10), the rows are walked
/// from + category for the first with that AreaNumber, its StoryHint (0 for an empty cell) is the answer, and the
/// row advances; a row without an AreaNumber restarts at 0; at most rows + 2 tries.
#[test]
fn the_story_hint_is_the_next_row_of_the_areas_number() {
    let table = story(&[(3, "30"), (5, "50"), (3, "31"), (3, "****")]);
    let mut host = Log { tables: vec![("loadstoryhints", table)], ..Default::default() };
    let mut app = App::default();
    let ask = |app: &mut App, host: &mut Log, name: &[u8]| next_hint_strref(app, host, name, 2);
    // Area 3: row 0 is it (30); the counter is 1; then row 1 is area 5 (skipped, counter 2), row 2 gives 31.
    assert_eq!(ask(&mut app, &mut host, b"301NAR"), 30);
    assert_eq!(app.story_row[3], 1);
    assert_eq!(ask(&mut app, &mut host, b"301NAR"), 31);
    assert_eq!(app.story_row[3], 3);
    // Row 3 is area 3 with an empty StoryHint: found false, the answer 0, the counter moves on.
    assert_eq!(ask(&mut app, &mut host, b"301NAR"), 0);
    assert_eq!(app.story_row[3], 4);
    // Row 4 does not exist: the counter restarts at 0 (GetINTEntry fails) and the next try finds row 0.
    assert_eq!(ask(&mut app, &mut host, b"301NAR"), 30);
    assert_eq!(app.story_row[3], 1);
    // An area the table has none of (4): at most rows + 2 tries, the counter ends where the last restart left it.
    assert_eq!(ask(&mut app, &mut host, b"401"), 0);
    // A category over 10, an empty name and a non-digit give 0 and touch no counter.
    let before = app.clone();
    for name in [&b"A01"[..], b"", b"/01", b"\xff"] {
        assert_eq!(ask(&mut app, &mut host, name), 0, "{name:?}");
    }
    assert_eq!(app.story_row, before.story_row);
}

#[test]
fn a_module_unlocks_the_planet_song_of_its_number() {
    let run = |module: &[u8], ini: &[u8]| {
        let mut host = Log { tables: vec![("loadscreenhints", hints(&["1"]))], ini: ini.to_vec(), ..Default::default() };
        let mut app = App::default();
        next_hint_strref(&mut app, &mut host, module, 1);
        host.calls.into_iter().filter(|c| c.starts_with("ini")).collect::<Vec<_>>()
    };
    let read = ".\\swkotor2.ini [Game Options] UnlockedPlanetSongs";
    assert_eq!(run(b"301NAR", b"5"), [format!("ini read {read}"), format!("ini write 13 {read}")]);
    assert_eq!(run(b"003x", b""), [format!("ini read {read}"), format!("ini write 1 {read}")]);
    assert_eq!(run(b"9", b"512"), [format!("ini read {read}"), format!("ini write 512 {read}")]);
    assert_eq!(run(b"950CORX", b""), [format!("ini read {read}"), format!("ini write 512 {read}")], "only the exact name is the finale's");
    assert!(run(b"950COR", b"5").is_empty());
    assert!(run(b"950cor", b"5").is_empty());
    assert!(run(b"A01", b"5").is_empty(), "'A' - '0' is 17");
    assert!(run(b"/x", b"5").is_empty());
    assert!(run(b"", b"5").is_empty());
}

/// UpdateLoadingScreenHint: nothing without the screen's; the first call takes no difference (the
/// timer starts at the call's own time), ten seconds restart the count and choose a hint: story with a named module
/// gameplay (an empty name) with none, and SetHint reaches the label only with the panel.
#[test]
fn the_hint_changes_every_ten_seconds() {
    let tables = vec![("loadscreenhints", hints(&["11", "12"])), ("loadstoryhints", story(&[(3, "33")]))];
    let mut host = Log { tables, app: true, internal: true, module: b"301NAR".to_vec(), low: vec![1000, 6000, 11_000, 12_000, 30_000], ..Default::default() };
    let mut app = App { load_screen: true, ..Default::default() };
    update_loading_screen_hint(&mut app, &mut host, false);
    assert!(host.calls.is_empty());
    update_loading_screen_hint(&mut app, &mut host, true);
    assert_eq!((app.hint_spent, app.hint_timer), (0, 1000), "the first call takes no difference");
    update_loading_screen_hint(&mut app, &mut host, true);
    assert_eq!(app.hint_spent, 5000);
    assert!(host.calls.is_empty(), "under ten seconds nothing is chosen");
    update_loading_screen_hint(&mut app, &mut host, true);
    assert_eq!(app.hint_spent, 0, "10 000 ms: the count restarts");
    // Module 301NAR's own planet song (bit 3) is unlocked first, then the story hint is chosen.
    assert_eq!(host.calls[..2], ["ini read .\\swkotor2.ini [Game Options] UnlockedPlanetSongs", "ini write 8 .\\swkotor2.ini [Game Options] UnlockedPlanetSongs"]);
    assert_eq!(host.calls[2..], ["2da loadstoryhints", "hint 33"]);
    host.calls.clear();
    // No module name: the gameplay hints with an empty name; without the panel SetHint sets nothing.
    host.module = Vec::new();
    app.load_screen = false;
    app.hint_spent = 9999;
    update_loading_screen_hint(&mut app, &mut host, true);
    assert_eq!(host.calls, ["2da loadscreenhints"]);
    // No server app at all: the same.
    let mut host = Log { tables: vec![("loadscreenhints", hints(&["11"]))], low: vec![5, 20_000], ..Default::default() };
    let mut app = App { load_screen: true, ..Default::default() };
    update_loading_screen_hint(&mut app, &mut host, true);
    update_loading_screen_hint(&mut app, &mut host, true);
    assert_eq!(host.calls, ["2da loadscreenhints", "hint 11"]);
}

#[test]
fn the_pending_text_and_the_screen_test() {
    let mut app = App::default();
    pending_set(&mut app, b"mus_x");
    assert_eq!((app.pending_flag, app.pending_text.clone()), (1, b"mus_x".to_vec()));
    assert_eq!(pending_take(&mut app), b"mus_x");
    assert_eq!(app.pending_flag, 0);
    let mut app = App { load_screen: true, gui_manager: true, ..Default::default() };
    assert!(load_screen_exists(&app, || true));
    assert!(!load_screen_exists(&app, || false));
    app.gui_manager = false;
    assert!(!load_screen_exists(&app, || panic!("IsCached is not called without the manager")));
    app.gui_manager = true;
    app.load_screen = false;
    assert!(!load_screen_exists(&app, || panic!("nor without the panel")));
    // SetHint sets the label only with the panel.
    let mut host = Log::default();
    set_hint(&app, &mut host, 5);
    assert!(host.calls.is_empty());
    app.load_screen = true;
    set_hint(&app, &mut host, 5);
    assert_eq!(host.calls, ["hint 5"]);
}

/// The resources the manager has, and the (name, type) it was asked about: the names are CResRefs (lower case, 16 characters).
struct Exists(Vec<(Vec<u8>, u16)>, Vec<(Vec<u8>, u16)>);

impl Resources for Exists {
    fn exists(&mut self, name: &[u8], res_type: u16) -> bool {
        self.1.push((name.to_vec(), res_type));
        self.0.contains(&(name.to_vec(), res_type))
    }
}

fn screens() -> C2da {
    C2da::load(b"2DA V2.0\n\n  BMPResRef MusicResRef\n301NAR pic301 mus301\nDEFAULT picdef musdef\nEMPTY **** ****\n").unwrap()
}

/// and GetLoadMusicByModuleName: the module's row first; failing that "load_<name>"
/// when the resource exists (tga then tpc for the picture, wav for the music); failing that the DEFAULT row. The text
/// a failed lookup leaves is kept ("load_<name>" when the DEFAULT row too is missing).
#[test]
fn the_picture_and_the_music_follow_the_row_then_the_resource_then_default() {
    let table = screens();
    let mut res = Exists(vec![], vec![]);
    assert_eq!(load_music_by_module_name(&table, &mut res, b"301nar"), b"mus301".to_vec(), "labels compare ignoring case");
    assert!(res.1.is_empty(), "a found cell asks the resource manager nothing");
    assert_eq!(load_music_by_module_name(&table, &mut res, b"XYZ"), b"musdef".to_vec());
    assert_eq!(res.1, [(b"load_xyz".to_vec(), 8)], "asked as a CResRef: lower case");
    let mut res = Exists(vec![(b"load_xyz".to_vec(), 8)], vec![]);
    assert_eq!(load_music_by_module_name(&table, &mut res, b"XYZ"), b"load_XYZ".to_vec());
    // An empty module name: an empty name, no lookup.
    let mut res = Exists(vec![], vec![]);
    assert!(load_music_by_module_name(&table, &mut res, b"").is_empty() && res.1.is_empty());
    // An empty cell (****) is not found: the same path as a missing row.
    assert_eq!(load_music_by_module_name(&table, &mut res, b"EMPTY"), b"musdef".to_vec());
    // The picture: tga first, then tpc, then the default.
    let mut app = App::default();
    let mut res = Exists(vec![(b"load_q".to_vec(), RES_TPC)], vec![]);
    set_load_picture(&mut app, &table, &mut res, b"Q");
    assert_eq!((app.load_picture.clone(), app.load_picture_set), (b"load_Q".to_vec(), 1));
    assert_eq!(res.1, [(b"load_q".to_vec(), RES_TGA), (b"load_q".to_vec(), RES_TPC)]);
    // A name over 16 characters is cut as a CResRef is.
    assert_eq!(resref_of(b"Load_Nothing_Here_Long"), b"load_nothing_her".to_vec());
    let mut res = Exists(vec![], vec![]);
    set_load_picture(&mut app, &table, &mut res, b"Z");
    assert_eq!(app.load_picture, b"picdef");
    // The same name (ignoring case) changes nothing, and the flag stays as it was.
    app.load_picture_set = 0;
    set_load_picture(&mut app, &table, &mut res, b"ZZZ");
    assert_eq!(app.load_picture, b"picdef");
    assert_eq!(app.load_picture_set, 0);
    app.load_picture = b"PICDEF".to_vec();
    set_load_picture(&mut app, &table, &mut res, b"ZZZ");
    assert_eq!((app.load_picture.clone(), app.load_picture_set), (b"PICDEF".to_vec(), 0));
    // An empty name clears it and sets the flag.
    set_load_picture(&mut app, &table, &mut res, b"");
    assert_eq!((app.load_picture.clone(), app.load_picture_set), (Vec::new(), 1));
}

#[test]
fn a_resref_equals_text_with_its_nul() {
    assert!(resref_equals(b"mus_sion\0\0\0\0\0\0\0\0", b"mus_sion"));
    assert!(resref_equals(b"mus_sion", b"mus_sion"), "a short slice reads as padded");
    assert!(!resref_equals(b"mus_sion2", b"mus_sion"), "the NUL is compared");
    assert!(!resref_equals(b"MUS_SION", b"mus_sion"), "case counts");
    assert!(resref_equals(b"0123456789abcdefXXXX", b"0123456789abcdefYYYY"), "only 16 bytes are compared");
    assert!(!resref_equals(b"", b"mus_sion"));
}

/// StartMenuMusic: with no source it makes one (kind 0), loops it, sets the volume and the priority group and
/// plays mus_sion as type 8 (0, 1, 0); a source that stopped plays again with the resume flag; a source playing
/// something else is stopped (500 ms fade) and replaced; with nothing due and the right file nothing happens.
#[test]
fn the_menu_music_starts_and_restarts() {
    let mut host = Log { step: 100, ..Default::default() };
    let mut app = App { menu_music_due: true, ..Default::default() };
    start_menu_music(&mut app, &mut host, 90, 3);
    assert_eq!(host.calls, ["new 0 -> 1", "looping 1 1", "volume 1 90", "group 1 3", "play 1 mus_sion 8 0 1 0"]);
    assert_eq!((app.menu_music, app.menu_music_due), (1, false));
    // Nothing due, the right file: nothing.
    host.calls.clear();
    host.file_playing = b"mus_sion".to_vec();
    start_menu_music(&mut app, &mut host, 90, 3);
    assert!(host.calls.is_empty());
    // Due again and the source stopped playing: the resume form.
    host.playing.clear();
    app.menu_music_due = true;
    start_menu_music(&mut app, &mut host, 90, 3);
    assert_eq!(host.calls, ["play 1 mus_sion 8 0 1 1"]);
    assert!(!app.menu_music_due);
    // The source plays another file: StopMenuMusic (fade 500, render until 500 ms, free) then a new source.
    host.calls.clear();
    host.file_playing = b"mus_other".to_vec();
    host.clock = 0;
    start_menu_music(&mut app, &mut host, 1, 2);
    let at = host.calls.iter().position(|c| c == "free 1").expect("freed");
    assert_eq!(host.calls[0], "fade 1 500");
    assert_eq!(host.calls[1..at].iter().filter(|c| *c == "render").count(), 5, "500 ms at 100 ms a read: five renders");
    assert_eq!(host.calls[at + 1..], ["new 0 -> 2", "looping 2 1", "volume 2 1", "group 2 2", "play 2 mus_sion 8 0 1 0"]);
    assert_eq!(app.menu_music, 2);
    // Nothing to stop: StopMenuMusic does nothing.
    let mut host = Log::default();
    let mut app = App::default();
    stop_menu_music(&mut app, &mut host);
    assert!(host.calls.is_empty());
}

/// FadeAndStopStreamingSoundSource: the clock is read first, the fade asked once, and the engine renders until
/// `ms` have gone on the clock (a clock that has not moved renders until it does; the difference is unsigned).
#[test]
fn the_fade_renders_until_the_time_is_up() {
    let mut host = Log { step: 250, clock: 1000, ..Default::default() };
    fade_and_stop(&mut host, 7, 500);
    // start 1000; reads 1250, 1500 -> two renders (the loop tests before rendering).
    assert_eq!(host.calls, ["fade 7 500", "render", "render"]);
    let mut host = Log { step: 0, clock: 0, ..Default::default() };
    // ms 0: the loop never runs.
    fade_and_stop(&mut host, 7, 0);
    assert_eq!(host.calls, ["fade 7 0"]);
}

/// StartLoadMusic: stops the menu music, needs the sound engine and clear; no source and no name selects
/// the engine's state 3; a name makes a looped kind-1 source in group 2 and plays it as type 8; a source that is not
/// playing resumes.
#[test]
fn the_load_music_starts_stops_and_is_taken_over() {
    let mut host = Log { engine: true, step: 100, ..Default::default() };
    let mut app = App { menu_music: 9, ..Default::default() };
    start_load_music(&mut app, &mut host);
    assert_eq!(host.calls[0], "fade 9 500");
    assert_eq!(*host.calls.last().unwrap(), "state 3 0", "no name: the engine's state 3");
    assert_eq!(app.menu_music, 0);
    host.calls.clear();
    app.load_music_name = b"mus_load".to_vec();
    start_load_music(&mut app, &mut host);
    assert_eq!(host.calls, ["new 1 -> 1", "looping 1 1", "group 1 2", "play 1 mus_load 8 0 1 0"]);
    // Playing: nothing; stopped: Resume.
    host.calls.clear();
    start_load_music(&mut app, &mut host);
    assert!(host.calls.is_empty());
    host.playing.clear();
    start_load_music(&mut app, &mut host);
    assert_eq!(host.calls, ["resume 1"]);
    // Off by or by a missing engine.
    host.calls.clear();
    app.load_music_off = 1;
    start_load_music(&mut app, &mut host);
    host.engine = false;
    app.load_music_off = 0;
    start_load_music(&mut app, &mut host);
    assert!(host.calls.is_empty());
    // : Stop(0) then the destructor.
    stop_load_music(&mut app, &mut host);
    assert_eq!(host.calls, ["stop 1 0", "free 1"]);
    assert_eq!(app.load_music, 0);
    stop_load_music(&mut app, &mut host);
    assert_eq!(host.calls.len(), 2);
}

/// : the load source is handed out only when the CResRef equals, ignoring case, the
/// load music's name.
#[test]
fn the_load_source_is_taken_when_the_name_is_the_same() {
    let mut app = App { load_music: 4, load_music_name: b"mus_a".to_vec(), ..Default::default() };
    assert_eq!(take_load_music_if_same(&mut app, b"mus_b"), 0, "another file: the source stays");
    assert_eq!(app.load_music, 4);
    assert_eq!(take_load_music_if_same(&mut app, b"MUS_A"), 4, "the same file, any case: handed over");
    assert_eq!(app.load_music, 0);
    assert_eq!(take_load_music_if_same(&mut app, b"mus_a"), 0, "nothing playing");
}

#[test]
fn the_short_fades_and_the_shows_sound_state() {
    let mut host = Log { step: 250, clock: 0, engine: true, ..Default::default() };
    let app = App { menu_music: 3, ..Default::default() };
    fade_menu_music_short(&app, &mut host);
    // 0x2ee = 750 ms: the clock reads 0 (start), then 0, 250, 500, 750: three renders, then Stop(0).
    assert_eq!(host.calls, ["fade 3 2500", "render", "render", "render", "stop 3 0"]);
    let mut host = Log { step: 250, engine: true, ..Default::default() };
    fade_menu_music_short(&App::default(), &mut host);
    assert!(host.calls.iter().all(|c| c == "render"), "no stream: only the renders");
    let mut host = Log { step: 250, engine: true, ..Default::default() };
    state_one_and_render(&mut host);
    assert_eq!(host.calls[0], "state 1 0");
    assert_eq!(host.calls.iter().filter(|c| *c == "render").count(), 2, "500 ms at 250 a read: renders at 0 and 250");
    let mut host = Log { engine: true, ..Default::default() };
    let mut app = App::default();
    show_load_screen_sound(&app, &mut host, false);
    assert!(host.calls.is_empty(), "no name, not saving: nothing");
    app.load_music_name = b"x".to_vec();
    show_load_screen_sound(&app, &mut host, false);
    show_load_screen_sound(&app, &mut host, true);
    assert_eq!(host.calls, ["state 4 0", "state 3 0"]);
    host.engine = false;
    show_load_screen_sound(&app, &mut host, true);
    assert_eq!(host.calls.len(), 2);
}
