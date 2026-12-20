use super::*;
use crate::app_flow::tests::Log as Sound;
use std::collections::HashMap;

#[derive(Default)]
struct Calls {
    log: Vec<String>,
    flags: HashMap<u32, u32>,
    cached: Vec<u32>,
    module: u32,
    area: u32,
    skip_legal: bool,
    next: u32,
    /// The legal screen's operator new gives 0.
    no_legal: bool,
}

impl Flow for Calls {
    fn set_clear_color(&mut self, text: &str) {
        self.log.push(format!("clear color {text}"));
    }
    fn set_player_creature(&mut self, id: u32) {
        self.log.push(format!("player {id:#x}"));
    }
    fn set_paused_by_combat(&mut self, a: u32, b: u32, c: u32) {
        self.log.push(format!("combat pause {a} {b} {c}"));
    }
    fn set_pause_state(&mut self, which: u32, a: u32, b: u32) {
        self.log.push(format!("pause state {which} {a} {b}"));
    }
    fn clear_pause_exclusion_list(&mut self) {
        self.log.push("clear exclusions".into());
    }
    fn destroy_module(&mut self) {
        self.log.push("destroy module".into());
    }
    fn remove_player(&mut self) {
        self.log.push("remove player".into());
    }
    fn destroy_object_array(&mut self) {
        self.log.push("destroy array".into());
    }
    fn reset_objects(&mut self) {
        self.log.push("internal".into());
    }
    fn new_object_array(&mut self) -> u32 {
        self.log.push("new array".into());
        0xa44a
    }
    fn area_not_ready_to_display(&mut self, arg: u32) {
        self.log.push(format!("area not ready {arg}"));
    }
    fn destroy_server(&mut self) {
        self.log.push("destroy server".into());
    }
    fn client_module(&mut self) -> u32 {
        self.module
    }
    fn module_area(&mut self, _module: u32) -> u32 {
        self.area
    }
    fn delete_area_object(&mut self, area: u32) {
        self.log.push(format!("delete object {area:#x}"));
    }
    fn unload_area(&mut self, area: u32) {
        self.log.push(format!("unload area {area:#x}"));
    }
    fn panel_flags(&mut self, panel: u32) -> u32 {
        self.flags.get(&panel).copied().unwrap_or(0)
    }
    fn set_panel_flags(&mut self, panel: u32, flags: u32) {
        self.log.push(format!("flags {panel:#x} {flags:#x}"));
        self.flags.insert(panel, flags);
    }
    fn panel_cached(&mut self, panel: u32) -> bool {
        self.cached.contains(&panel)
    }
    fn panel_destroy(&mut self, panel: u32) {
        self.log.push(format!("destroy panel {panel:#x}"));
    }
    fn new_scene_view(&mut self) -> u32 {
        self.next += 1;
        self.log.push(format!("new scene view {}", 0x5000 + self.next));
        0x5000 + self.next
    }
    fn new_legal_screen(&mut self, manager: u32, ms: u32) -> u32 {
        self.log.push(format!("new legal {manager:#x} {ms}"));
        if self.no_legal { 0 } else { 0x7e9a }
    }
    fn set_input_class(&mut self, a: u32, b: u32) {
        self.log.push(format!("input class {a} {b}"));
    }
    fn add_panel(&mut self, panel: u32, a: u32, b: u32) {
        self.log.push(format!("add panel {panel:#x} {a} {b}"));
    }
    fn remove_panel(&mut self, panel: u32) {
        self.log.push(format!("remove panel {panel:#x}"));
    }
    fn set_global_unpauseable_state(&mut self, state: u32) {
        self.log.push(format!("unpauseable {state}"));
    }
    fn add_movie(&mut self, name: &str, arg: u32) {
        self.log.push(format!("movie {name} {arg}"));
    }
    fn movie_set_up(&mut self, arg: u32) {
        self.log.push(format!("{arg}"));
    }
    fn legal_picture(&mut self, resref: &str) {
        self.log.push(format!("legal picture {resref:?}"));
    }
    fn skip_legal(&self) -> bool {
        self.skip_legal
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.log.push(format!("sound state {state} {flag}"));
    }
    fn void_return(&mut self) {
        self.log.push("void_return".into());
    }
    fn clear_player_table(&mut self) {
        self.log.push("clear player table".into());
    }
}

#[test]
fn unload_module_clears_the_modules_fields() {
    let head = ["clear color 0 0 0", "player 0x7f000000", "combat pause 0 0 0", "pause state 2 0 0", "pause state 1 0 0", "clear exclusions"];
    let mut f = Fields::default();
    let mut calls = Calls::default();
    unload_module(&mut f, &mut calls);
    assert_eq!(calls.log, head, "no module: only the clear colour and the pauses");
    let mut f = Fields { module: 1, objects: 7, field_248: 5, f38c: 1, f390: 2, f394: 3, f3a0: 4, f398: 9, f384: 0xff, f324: 6, f328: 7, f320: 8, ..Default::default() };
    let mut calls = Calls::default();
    unload_module(&mut f, &mut calls);
    let tail = ["destroy module", "remove player", "destroy array", "internal", "new array", "area not ready 1"];
    assert_eq!(calls.log[..6], head);
    assert_eq!(calls.log[6..], tail);
    assert_eq!((f.module, f.objects, f.field_248), (0, 0xa44a, 0));
    assert_eq!((f.f38c, f.f390, f.f394, f.f3a0, f.f398, f.f384, f.f324, f.f328, f.f320), (0, 0, 0, 0, 0xff, 0xfe, 0, 0, 0));
    // No object array: no destructor (but a new one all the same).
    let mut f = Fields { module: 1, ..Default::default() };
    let mut calls = Calls::default();
    unload_module(&mut f, &mut calls);
    assert!(!calls.log.contains(&"destroy array".to_string()));
    assert!(calls.log.contains(&"new array".to_string()));
}

/// DisplayMainMenu: nothing when the menu panel is held; else the old panel is destroyed (not held) or flagged
/// (held: bits 0x80 clear, 8-9 = 2), the menu panel flagged (0x80 clear, bits 8-9 = 1 unless already 2, then 2) and
/// forgotten, a new scene view added (2, 1) with the input class (2, 1), the menu music started and the state cleared.
#[test]
fn the_main_menu_replaces_the_old_panels() {
    let mut f = Fields::default();
    let mut calls = Calls::default();
    let mut app = app_flow::App { menu_music_due: true, ..Default::default() };
    let mut sound = Sound { step: 1, ..Default::default() };
    f.main_menu = 0x111;
    calls.cached = vec![0x111];
    display_main_menu(&mut f, &mut calls, &mut app, &mut sound);
    assert!(calls.log.is_empty() && sound.calls.is_empty() && f.main_menu == 0x111, "a held menu is left alone");
    // Not held: old panel 0x222 not held (destroyed), menu 0x111 flagged and replaced.
    calls.cached.clear();
    f.old_menu = 0x222;
    f.f49c = 1;
    calls.flags.insert(0x111, 0x1ff);
    display_main_menu(&mut f, &mut calls, &mut app, &mut sound);
    assert_eq!(
        calls.log,
        ["destroy panel 0x222", "flags 0x111 0x17f", "flags 0x111 0x17f", "flags 0x111 0x27f", "new scene view 20481", "input class 2 1", "add panel 0x5001 2 1", "void_return", "unpauseable 0"]
    );
    assert_eq!((f.old_menu, f.main_menu, f.f49c), (0, 0x5001, 0));
    assert_eq!(sound.calls[0], "new 0 -> 1");
    assert_eq!(*sound.calls.last().unwrap(), "play 1 mus_sion 8 0 1 0");
    // An old panel the manager holds is flagged, not destroyed; a menu already in state 2 keeps it.
    let mut f = Fields { old_menu: 0x222, main_menu: 0x333, ..Default::default() };
    let mut calls = Calls { cached: vec![0x222], ..Default::default() };
    calls.flags.insert(0x222, 0x1ff);
    calls.flags.insert(0x333, 0x2ff);
    display_main_menu(&mut f, &mut calls, &mut app_flow::App::default(), &mut Sound::default());
    assert_eq!(calls.log[0], "flags 0x222 0x27f");
    assert_eq!(calls.log[1], "flags 0x333 0x27f", "the first mask only");
    assert_eq!(calls.log[2], "flags 0x333 0x27f", "then bits 8-9 = 2");
}

/// ShutDownToMainMenu: the server goes first, the client module's area is deleted from the array and unloaded
/// before UnloadModule, and unless the menu, the engine state 0, the menu music and the player table follow.
#[test]
fn shutting_down_returns_to_the_menu() {
    let mut f = Fields { quitting: 0, field_18c: 1, module: 1, ..Default::default() };
    let mut calls = Calls { module: 0x77, area: 0xa7ea, ..Default::default() };
    let mut app = app_flow::App::default();
    let mut sound = Sound { step: 1, ..Default::default() };
    shut_down_to_main_menu(&mut f, &mut calls, &mut app, &mut sound);
    assert_eq!(calls.log[0], "destroy server");
    assert_eq!(calls.log[1..3], ["delete object 0xa7ea", "unload area 0xa7ea"]);
    assert_eq!(calls.log[3], "clear color 0 0 0");
    let at = calls.log.iter().position(|c| c == "sound state 0 0").unwrap();
    assert!(calls.log[..at].contains(&"new scene view 20481".to_string()), "the menu before the state");
    assert_eq!(calls.log[at + 1..], ["void_return", "clear player table"]);
    assert_eq!((f.quit_request, f.field_18c), (0, 0));
    assert!(sound.calls.iter().any(|c| c == "play 1 mus_sion 8 0 1 0"));
    let mut f = Fields { quitting: 1, ..Default::default() };
    let mut calls = Calls::default();
    shut_down_to_main_menu(&mut f, &mut calls, &mut app_flow::App::default(), &mut Sound::default());
    assert_eq!(calls.log, ["destroy server"]);
    assert_eq!(f.quit_request, 1);
    // A module without an area: UnloadModule only.
    let mut f = Fields { quitting: 1, module: 1, ..Default::default() };
    let mut calls = Calls { module: 0x77, ..Default::default() };
    shut_down_to_main_menu(&mut f, &mut calls, &mut app_flow::App::default(), &mut Sound::default());
    assert_eq!(calls.log[..2], ["destroy server", "clear color 0 0 0"]);
}

#[test]
fn the_intro_queues_the_movies_and_shows_the_legal_screen() {
    let mut f = Fields { intro_done: 1, ..Default::default() };
    let mut calls = Calls::default();
    begin_intro(&mut f, &mut calls);
    assert!(calls.log.is_empty());
    let mut f = Fields { gui_manager: 0x99, ..Default::default() };
    begin_intro(&mut f, &mut calls);
    assert_eq!(
        calls.log,
        [
            "movie leclogo 1", "movie obsidianent 1", "1", "new legal 0x99 2000", "add panel 0x7e9a 1 1", "legal picture \"legal\"",
            "legal picture \"\"", "remove panel 0x7e9a", "destroy panel 0x7e9a"
        ]
    );
    assert_eq!(f.legal_screen, 0);
    let mut f = Fields { legal_screen: 5, ..Default::default() };
    let mut calls = Calls::default();
    begin_intro(&mut f, &mut calls);
    assert!(!calls.log.iter().any(|c| c.starts_with("new legal")));
    let mut calls = Calls { skip_legal: true, ..Default::default() };
    begin_intro(&mut Fields::default(), &mut calls);
    assert_eq!(calls.log, ["movie leclogo 1", "movie obsidianent 1", "1"]);
}

#[test]
fn the_intro_destroys_only_a_legal_screen_there_is() {
    let mut calls = Calls { no_legal: true, ..Default::default() };
    let mut f = Fields::default();
    begin_intro(&mut f, &mut calls);
    assert_eq!(calls.log[3..], ["new legal 0x0 2000", "add panel 0x0 1 1", "legal picture \"legal\"", "legal picture \"\"", "remove panel 0x0"]);
    assert_eq!(f.legal_screen, 0);
}

#[test]
fn the_accessors() {
    let mut f = Fields::default();
    disable_input(&mut f);
    assert_eq!(f.input_disabled, 1);
    enable_input(&mut f);
    assert_eq!(f.input_disabled, 0);
    assert_eq!(module_name(b"danm14aa"), b"danm14aa");
    for (key, want) in [(5, Some(0xbe54)), (6, None), (0x6d, None), (0x6e, Some(0xbe54)), (-1, Some(0xbe54)), (0, Some(0xbe54))] {
        assert_eq!(display_character_strref(key), want, "{key}");
    }
}

#[derive(Default)]
struct Small {
    log: Vec<String>,
    options_ok: bool,
}

impl Misc for Small {
    fn drive_reset(&mut self) {
        self.log.push("drive vfunc 0x2c".into());
    }
    fn new_journal(&mut self) -> u32 {
        self.log.push("new journal".into());
        0x50
    }
    fn cancel_movie(&mut self, a: u32, b: u32) {
        self.log.push(format!("cancel movie {a} {b}"));
    }
    fn load_options(&mut self, arg: u32) -> bool {
        self.log.push(format!("load options {arg}"));
        self.options_ok
    }
    fn set_default_options(&mut self) {
        self.log.push("default options".into());
    }
    fn gamma_setting(&mut self) -> f32 {
        1.25
    }
    fn set_gamma(&mut self, gamma: f32) {
        self.log.push(format!("gamma {gamma}"));
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.log.push(format!("state {state} {flag}"));
    }
    fn engine_audio_hook(&mut self) {
        self.log.push("internal".into());
    }
}

#[test]
fn the_small_functions_follow_their_guards() {
    let mut m = Small::default();
    reset_drive_acceleration(&Fields::default(), &mut m);
    assert!(m.log.is_empty());
    reset_drive_acceleration(&Fields { player_control: 1, ..Default::default() }, &mut m);
    let (mut journal, mut again) = (0u32, 0x99u32);
    create_quest_journal(&mut journal, &mut m);
    create_quest_journal(&mut again, &mut m);
    assert_eq!((journal, again), (0x50, 0x99));
    cancel_movie(&Fields::default(), &mut m);
    cancel_movie(&Fields { movie_player: 1, ..Default::default() }, &mut m);
    sound_state_five(&mut m);
    engine_hook(&mut m);
    assert_eq!(m.log, ["drive vfunc 0x2c", "new journal", "cancel movie 1 0", "state 5 0", "internal"]);
    // : LoadOptions failing runs SetDefaultOptions; either way the gamma is set; the answer is 1.
    let mut m = Small { options_ok: false, ..Default::default() };
    assert_eq!(load_client_options(7, &mut m), 1);
    assert_eq!(m.log, ["load options 7", "default options", "gamma 1.25"]);
    let mut m = Small { options_ok: true, ..Default::default() };
    load_client_options(7, &mut m);
    assert_eq!(m.log, ["load options 7", "gamma 1.25"]);
    // : dead is hit points <= 0 (a signed short), only with a character, a server creature and.
    let c = |character, server_creature, field_11ac, hit_points| controlled_character_dead(&Controlled { character, server_creature, field_11ac, hit_points });
    assert!(c(true, true, 1, 0) && c(true, true, 1, -5) && c(true, true, 1, i16::MIN));
    assert!(!c(true, true, 1, 1) && !c(true, true, 1, i16::MAX));
    assert!(!c(false, true, 1, 0) && !c(true, false, 1, 0) && !c(true, true, 0, 0));
}
