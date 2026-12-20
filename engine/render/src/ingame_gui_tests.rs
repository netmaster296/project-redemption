use super::*;
use crate::ingame_object::{Class, Manager};
use std::collections::HashSet;

#[derive(Default)]
struct Rec {
    log: Vec<String>,
    cached: HashSet<u32>,
    keep: bool,
    modal: bool,
    vm: bool,
    mini: bool,
    paused: bool,
    suppress: bool,
    level_up: Option<bool>,
    /// What the panels' and objects' memory reads answer, by address (0 otherwise); the writes go there too.
    mem: std::collections::HashMap<u32, u32>,
    options: u32,
    party_118: i32,
    area_2dc: Option<u32>,
    party_count: Option<i32>,
    creature: u32,
    area_2f8: Option<u32>,
    not_ready: bool,
    vf94: u32,
    vf9c: i16,
    items: HashSet<u32>,
    camera: Option<u32>,
    input_ready: bool,
    input_active: u32,
    server_up: bool,
    blocked: bool,
    wanted: u32,
}

impl crate::ingame_object::FactoryHost for Rec {
    fn gui_manager(&mut self) -> u32 {
        self.log.push("guimanager".into());
        0x3800
    }
    fn new_panel(&mut self, class: Class, manager: Manager) -> u32 {
        if let Some(i) = SCREEN_CLASSES.iter().position(|c| *c == class) {
            self.log.push(format!("create {i}"));
            return 0x1000 + i as u32;
        }
        self.log.push(format!("new {class:?} {manager:?}"));
        0x2000
    }
    fn load_step(&mut self, step: u8) -> u8 {
        step
    }
    fn set_load_progress(&mut self, progress: i32) {
        self.log.push(format!("progress {progress}"));
    }
    fn update_screen(&mut self) {
        self.log.push("updatescreen".into());
    }
    fn keep_screens(&mut self) -> bool {
        self.keep
    }
    fn fade_held(&mut self, manager: u32, fade: u32) {
        self.log.push(format!("fadeheld {manager:#x} {fade:#x}"));
    }
    fn copy_summary(&mut self, summary: u32, pending: u32) {
        self.log.push(format!("copysummary {summary:#x} {pending:#x}"));
    }
    fn delete_panel(&mut self, panel: u32) {
        self.log.push(format!("delete {panel:#x}"));
    }
    fn center_panel(&mut self, panel: u32) {
        self.log.push(format!("center {panel:#x}"));
    }
    fn panel_vf6c(&mut self, panel: u32) {
        self.log.push(format!("vf6c {panel:#x}"));
    }
}

impl GuiHost for Rec {
    fn is_cached(&mut self, panel: u32) -> bool {
        panel != 0 && self.cached.contains(&panel)
    }
    fn add_panel(&mut self, panel: u32, layer: u32) {
        self.log.push(format!("add {panel:#x} {layer}"));
        self.cached.insert(panel);
    }
    fn remove_panel(&mut self, panel: u32) {
        self.log.push(format!("remove {panel:#x}"));
        self.cached.remove(&panel);
    }
    fn send_panel_to_back(&mut self, panel: u32) {
        self.log.push(format!("back {panel:#x}"));
    }
    fn pop_modal_panel(&mut self) {
        self.log.push("popmodal".into());
    }
    fn set_to_destroy(&mut self, panel: u32) {
        self.log.push(format!("destroy {panel:#x}"));
    }
    fn play_gui_sound(&mut self, id: u32) {
        self.log.push(format!("sound {id}"));
    }
    fn panel_input(&mut self, panel: u32, event: u32) {
        self.log.push(format!("input {panel:#x} {event:#x}"));
    }
    fn set_input_class(&mut self, class: u32) {
        self.log.push(format!("class {class}"));
    }
    fn paused_by_combat(&mut self) -> bool {
        self.paused
    }
    fn set_paused_by_combat(&mut self, on: bool, flag: u32) {
        self.paused = on;
        self.log.push(format!("pausedbycombat {on} {flag}"));
    }
    fn mini_game(&mut self) -> bool {
        self.mini
    }
    fn toggle_pause_request(&mut self) {
        self.log.push("togglepause".into());
    }
    fn indicate_object(&mut self) {
        self.log.push("indicate".into());
    }
    fn input_state(&mut self, a: u32) {
        self.log.push(format!("inputstate {a}"));
    }
    fn run_script(&mut self, name: &str, object: u32) {
        self.log.push(format!("script {name} {object:#x}"));
    }
    fn have_vm(&mut self) -> bool {
        self.vm
    }
    fn clear_menu_selection(&mut self) {
        self.log.push("clearselection".into());
    }
    fn bark_pause(&mut self, _bubble: u32) {
        self.log.push("barkpause".into());
    }
    fn bark_resume(&mut self, _bubble: u32) {
        self.log.push("barkresume".into());
    }
    fn set_bark(&mut self, object: u32, text: &[u8], resref: &str, flag: u32) {
        self.log.push(format!("setbark {object:#x} {} {resref} {flag}", text.len()));
    }
    fn set_active_control(&mut self, screen: i32, flag: u32) {
        self.log.push(format!("activecontrol {screen} {flag}"));
    }
    fn can_level_up(&mut self) -> Option<bool> {
        self.level_up
    }
    fn hud_refresh(&mut self) {
        self.log.push("hudrefresh".into());
    }
    fn timing_kind(&mut self, kind: u8) {
        self.log.push(format!("timingkind {kind}"));
    }
    fn modal_up(&mut self) -> bool {
        self.modal
    }
    fn galaxy_party_table(&mut self, arg: u32) {
        self.log.push(format!("galaxytable {arg}"));
    }
    fn suppress_timing(&mut self) -> bool {
        self.suppress
    }
    fn read32(&mut self, at: u32) -> u32 {
        self.mem.get(&at).copied().unwrap_or(0)
    }
    fn read8(&mut self, at: u32) -> u8 {
        self.mem.get(&at).copied().unwrap_or(0) as u8
    }
    fn write32(&mut self, at: u32, value: u32) {
        self.log.push(format!("write {at:#x} {value:#x}"));
        self.mem.insert(at, value);
    }
    fn load_items(&mut self, panel: u32, arg: u32) {
        self.log.push(format!("loaditems {panel:#x} {arg}"));
    }
    fn item_menu_closed(&mut self, panel: u32) {
        self.log.push(format!("itemmenuclosed {panel:#x}"));
    }
    fn character_blocked(&mut self) -> bool {
        self.blocked
    }
    fn character_setup(&mut self, panel: u32, arg: u32) {
        self.log.push(format!("charsetup {panel:#x} {arg}"));
    }
    fn party_table_118(&mut self) -> i32 {
        self.party_118
    }
    fn player_area_2dc(&mut self) -> Option<u32> {
        self.area_2dc
    }
    fn assign_string(&mut self, at: u32, text: &[u8]) {
        self.log.push(format!("string {at:#x} {}", String::from_utf8_lossy(text)));
    }
    fn party_selection_setup(&mut self, panel: u32, a: u32, b: u32) {
        self.log.push(format!("partysetup {panel:#x} {a} {b}"));
    }
    fn sw_party_count(&mut self) -> Option<i32> {
        self.party_count
    }
    fn player_server_creature(&mut self) -> u32 {
        self.creature
    }
    fn server_area_2f8(&mut self) -> Option<u32> {
        self.area_2f8
    }
    fn area_not_ready(&mut self) -> bool {
        self.not_ready
    }
    fn creature_vf94(&mut self, _creature: u32) -> u32 {
        self.vf94
    }
    fn creature_vf9c(&mut self, _creature: u32) -> i16 {
        self.vf9c
    }
    fn solo_query_setup(&mut self, panel: u32, arg: u32) {
        self.log.push(format!("solosetup {panel:#x} {arg}"));
    }
    fn item_exists(&mut self, id: u32) -> bool {
        self.items.contains(&id)
    }
    fn demo_movie(&mut self, panel: u32, resref: &[u8]) {
        self.log.push(format!("demomovie {panel:#x} {}", String::from_utf8_lossy(resref)));
    }
    fn set_transition_object(&mut self, panel: u32, id: u32, position: [f32; 3]) {
        self.log.push(format!("transition {panel:#x} {id:#x} {position:?}"));
    }
    fn option_bits(&mut self) -> u32 {
        self.options
    }
    fn tutorial_wanted(&mut self, panel: u32, id: u8) -> u32 {
        self.log.push(format!("tutorialwanted {panel:#x} {id}"));
        self.wanted
    }
    fn tutorial_shown(&mut self, panel: u32, id: u8) -> u32 {
        self.log.push(format!("tutorialshown {panel:#x} {id}"));
        7
    }
    fn tutorial_setup(&mut self, panel: u32, a: u32, b: u32, c: u32) {
        self.log.push(format!("tutorialsetup {panel:#x} {a} {b} {c}"));
    }
    fn player_creature(&mut self) -> u32 {
        self.creature
    }
    fn module_camera(&mut self) -> Option<u32> {
        self.camera
    }
    fn camera_position(&mut self, _camera: u32) -> [f32; 3] {
        [1.0, 2.0, 3.0]
    }
    fn camera_orientation(&mut self, _camera: u32) -> [f32; 4] {
        [1.0, 0.0, 0.0, 0.0]
    }
    fn input_ready(&mut self) -> bool {
        self.input_ready
    }
    fn input_active(&mut self) -> u32 {
        self.input_active
    }
    fn input_set_active(&mut self, on: u32) {
        self.log.push(format!("inputactive {on}"));
    }
    fn input_clear_events(&mut self) {
        self.log.push("clearevents".into());
    }
    fn server_app_up(&mut self) -> bool {
        self.server_up
    }
    fn alloc(&mut self, size: u32) -> u32 {
        self.log.push(format!("alloc {size:#x}"));
        0x7000
    }
    fn hud_populate(&mut self, hud: u32) {
        self.log.push(format!("populate {hud:#x}"));
    }
    fn hud_initialize_map(&mut self, hud: u32) {
        self.log.push(format!("initmap {hud:#x}"));
    }
    fn hud_combat_message(&mut self, hud: u32, message: u32) {
        self.log.push(format!("combatmessage {hud:#x} {message}"));
    }
    fn hud_flash(&mut self, hud: u32, on: u8) {
        self.log.push(format!("flash {hud:#x} {on}"));
    }
    fn hud_sync_a(&mut self, hud: u32, a: u32, b: u32) {
        self.log.push(format!("74cfb0 {hud:#x} {a} {b}"));
    }
    fn hud_sync_c(&mut self, hud: u32, a: u32, b: u32, c: u32, d: f32) {
        self.log.push(format!("750f30 {hud:#x} {a} {b} {c} {:#x}", d.to_bits()));
    }
    fn hud_sync_b(&mut self, hud: u32) {
        self.log.push(format!("750e60 {hud:#x}"));
    }
    fn hud_sync_d(&mut self, hud: u32, a: u32) {
        self.log.push(format!("752f50 {hud:#x} {a}"));
    }
    fn menu_sync_state(&mut self, menu: u32, a: u32) {
        self.log.push(format!("760170 {menu:#x} {a}"));
    }
    fn message_array_call(&mut self, function: u32, on: u32, array: u32, count: u32) {
        self.log.push(format!("messages {on:#x} {array:#x} {count}"));
    }
    fn screen_refresh(&mut self, function: u32, panel: u32) {
        self.log.push(format!("refresh {panel:#x}"));
    }
    fn app_cached(&mut self, panel: u32) -> bool {
        self.is_cached(panel)
    }
    fn app_add_panel(&mut self, panel: u32, layer: u32) {
        self.log.push(format!("appadd {panel:#x} {layer}"));
        self.cached.insert(panel);
    }
    fn panel_vf84(&mut self, panel: u32) {
        self.log.push(format!("vf84 {panel:#x}"));
    }
}

fn gui() -> InGameGui {
    InGameGui { menu: 0x100, hud: 0x200, timing: 0x300, bark: 0x400, screens: [0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18], ..InGameGui::default() }
}

fn logs(h: &Rec) -> Vec<&str> {
    h.log.iter().map(String::as_str).collect()
}

#[test]
fn status_requests_follow_the_switch_of_0x7c9c40() {
    // (status before, request, status after)
    for (before, request, after) in [(0, 1, 1), (3, 1, 3), (1, 1, 1), (0, 2, 2), (3, 2, 2), (2, 3, 2), (0, 3, 3), (2, 4, 2), (3, 4, 1), (0, 4, 1)] {
        let mut g = gui();
        g.status = before;
        g.set_sw_gui_status(&mut Rec::default(), request, true);
        assert_eq!(g.status, after, "{before} + {request}");
    }
    // Outside 1..=4 the switch's default leaves everything alone, the panels too.
    let mut g = gui();
    g.status = 3;
    let mut h = Rec::default();
    g.set_sw_gui_status(&mut h, 0, true);
    g.set_sw_gui_status(&mut h, 5, true);
    assert_eq!((g.status, h.log.len()), (3, 0));
}

#[test]
fn the_hud_goes_up_with_status_one_and_down_with_the_others() {
    let mut g = gui();
    g.timing_shown = true;
    let mut h = Rec::default();
    g.set_sw_gui_status(&mut h, 1, true);
    // AddPanel(hud, 4, 1), SendPanelToBack(hud), then the timing panel the same way.
    assert_eq!(logs(&h), ["add 0x200 4", "back 0x200", "add 0x300 4", "back 0x300"]);
    // Already up: nothing is added twice.
    h.log.clear();
    g.set_sw_gui_status(&mut h, 1, true);
    assert!(h.log.is_empty(), "{:?}", h.log);
    // Status 3: the HUD removed, the timing panel marked for destruction (param_3 set).
    g.set_sw_gui_status(&mut h, 3, true);
    assert_eq!(logs(&h), ["remove 0x200", "destroy 0x300"]);
    // Without param_3 the timing panel stays.
    let mut g = gui();
    let mut h = Rec::default();
    h.cached.extend([0x200, 0x300]);
    g.set_sw_gui_status(&mut h, 3, false);
    assert_eq!(logs(&h), ["remove 0x200"]);
    // An unbuilt object changes the status and nothing else.
    let mut g = gui();
    g.created = false;
    let mut h = Rec::default();
    g.set_sw_gui_status(&mut h, 2, true);
    assert_eq!((g.status, h.log.len()), (2, 0));
}

#[test]
fn showing_the_menu_runs_the_calls_of_0x7c9df0_in_order() {
    let mut g = gui();
    g.screens = [0; 8];
    let mut h = Rec { vm: true, ..Rec::default() };
    let up = g.show_sw_in_game_gui(&mut h, 5);
    assert!(up);
    assert_eq!((g.screen, g.open, g.status), (5, true, 3));
    assert_eq!(
        logs(&h),
        [
            "clearselection",
            "inputstate 4",
            "indicate",
            "script k_sup_guiopen 0x0",
            "create 5",
            "add 0x100 0",
            "add 0x1005 2",
            "back 0x1005",
            "activecontrol 5 0",
            "togglepause",
            "barkpause",
            "script k_pend_screenchg 0x7f000000",
            "sound 4",
        ]
    );
}

#[test]
fn an_unknown_screen_means_the_last_one_or_the_level_up_screen() {
    for (which, level_up, want) in [(-1, Some(true), 2), (8, Some(true), 2), (-1, Some(false), 4), (9, None, 4), (0, Some(true), 0), (7, None, 7)] {
        let mut g = gui();
        g.screen = 4;
        let mut h = Rec { level_up, ..Rec::default() };
        g.show_sw_in_game_gui(&mut h, which);
        assert_eq!(g.screen, want, "{which} {level_up:?}");
    }
}

#[test]
fn no_pause_request_while_the_timing_flag_holds_it_and_no_script_without_the_vm() {
    let mut g = gui();
    g.timing_on = 1;
    let mut h = Rec::default();
    g.show_sw_in_game_gui(&mut h, 0);
    assert!(!h.log.contains(&"togglepause".to_string()));
    assert!(!h.log.iter().any(|l| l.starts_with("script k_pend")));
    assert!(h.log.iter().any(|l| l.starts_with("script k_sup_guiopen")));
}

#[test]
fn hiding_the_menu_runs_the_calls_of_0x7ca060_in_order() {
    let mut g = gui();
    g.open = true;
    g.screen = 3;
    g.status = 3;
    let mut h = Rec { keep: true, ..Rec::default() };
    h.cached.extend([0x100, 0x14]);
    assert!(g.hide_sw_in_game_gui(&mut h, false));
    assert!(!g.open);
    assert_eq!(g.status, 1);
    // hud!= 0: first; status 4 (the HUD goes up); the menu and (screens kept) the screen removed
    // UpdateCreatedInGameGUI(screen, -1) does nothing with the screens kept; the pause request; the bark resumed
    // sound 5;.
    assert_eq!(logs(&h), ["hudrefresh", "add 0x200 4", "back 0x200", "remove 0x100", "remove 0x14", "togglepause", "barkresume", "sound 5", "inputstate 0"]);
    // Screens not kept: UpdateCreatedInGameGUI marks the screen for destruction inline (0x80 cleared, 0x200
    // in 0x300) and forgets it.
    let mut g = gui();
    g.open = true;
    g.screen = 3;
    let mut h = Rec::default();
    g.hide_sw_in_game_gui(&mut h, false);
    assert_eq!(g.screens[3], 0);
    assert!(h.log.contains(&"write 0x5c 0x200".to_string()) && !h.log.contains(&"remove 0x14".to_string()), "{:?}", h.log);
}

#[test]
fn a_modal_panel_or_an_unbuilt_object_keeps_the_menu_up() {
    let mut g = gui();
    g.open = true;
    let mut h = Rec { modal: true, ..Rec::default() };
    assert!(!g.hide_sw_in_game_gui(&mut h, false));
    assert!(g.open);
    assert_eq!(logs(&h), ["hudrefresh"]);
    g.created = false;
    let mut h = Rec::default();
    assert!(!g.hide_sw_in_game_gui(&mut h, false));
    assert!(h.log.is_empty());
}

#[test]
fn hiding_with_the_timing_flag_puts_the_timing_panel_back_unless_suppressed() {
    let mut g = gui();
    g.open = true;
    g.timing_on = 1;
    let mut h = Rec { keep: true, ..Rec::default() };
    g.hide_sw_in_game_gui(&mut h, false);
    assert!(h.log.windows(2).any(|w| w[0] == "add 0x300 4" && w[1] == "back 0x300"), "{:?}", h.log);
    assert!(!h.log.contains(&"togglepause".to_string()));
    let mut g = gui();
    g.open = true;
    g.timing_on = 1;
    let mut h = Rec { keep: true, suppress: true, ..Rec::default() };
    g.hide_sw_in_game_gui(&mut h, false);
    assert!(!h.log.iter().any(|l| l == "add 0x300 4"));
    // keep_timing (the argument): the timing panel in the manager is marked for destruction instead.
    let mut g = gui();
    g.open = true;
    g.timing_on = 1;
    let mut h = Rec { keep: true, ..Rec::default() };
    h.cached.insert(0x300);
    g.hide_sw_in_game_gui(&mut h, true);
    assert!(h.log.contains(&"destroy 0x300".to_string()));
}

#[test]
fn the_screen_arrows_wrap_and_swap_panels_as_0x7ca230_and_0x7ca3c0_do() {
    let mut g = gui();
    g.open = true;
    g.screen = 7;
    let mut h = Rec { keep: true, vm: true, ..Rec::default() };
    g.next_screen(&mut h);
    assert_eq!(g.screen, 0);
    // The old panel removed (screens kept), the new one added at layer 2 and sent to back, its tab active (flag 1),
    // k_pend_screenchg on the invalid object.
    assert_eq!(logs(&h), ["remove 0x18", "add 0x11 2", "back 0x11", "activecontrol 0 1", "script k_pend_screenchg 0x7f000000"]);
    let mut h = Rec { keep: true, ..Rec::default() };
    g.previous_screen(&mut h);
    assert_eq!(g.screen, 7);
    assert_eq!(logs(&h), ["remove 0x11", "add 0x18 2", "back 0x18", "activecontrol 7 1"]);
    // With the menu closed the screen index moves and no panel does.
    let mut g = gui();
    g.screen = 3;
    let mut h = Rec { keep: true, ..Rec::default() };
    g.next_screen(&mut h);
    assert_eq!((g.screen, h.log.len()), (4, 0));
    // The screens not kept: UpdateCreatedInGameGUI(old, new) destroys the old one and builds the new one.
    let mut g = gui();
    g.open = true;
    g.screens[5] = 0;
    g.screen = 4;
    let mut h = Rec::default();
    g.next_screen(&mut h);
    assert_eq!(logs(&h)[..4], ["write 0x5d 0x0", "write 0x5d 0x200", "create 5", "add 0x1005 2"]);
}

#[test]
fn switching_to_a_screen_checks_its_range_and_that_it_is_not_the_one_up() {
    let mut g = gui();
    g.open = true;
    g.screen = 2;
    let mut h = Rec { keep: true, ..Rec::default() };
    for bad in [-1, 8, 2] {
        g.switch_screen(&mut h, bad);
    }
    assert!(h.log.is_empty());
    g.switch_screen(&mut h, 6);
    assert_eq!(g.screen, 6);
    assert_eq!(logs(&h), ["remove 0x13", "add 0x17 2", "back 0x17", "activecontrol 6 1"]);
}

#[test]
fn bark_bubble_is_set_and_added_on_layer_four() {
    let mut g = gui();
    let mut h = Rec::default();
    g.show_bark_bubble(&mut h, 0x7f00_0001, b"abc", "snd", 1);
    assert_eq!(logs(&h), ["setbark 0x7f000001 3 snd 1", "add 0x400 4"]);
    g.created = false;
    let mut h = Rec::default();
    g.show_bark_bubble(&mut h, 1, b"", "", 0);
    assert!(h.log.is_empty());
}

#[test]
fn the_modal_screens_pair_their_show_and_hide() {
    let mut g = gui();
    g.p58 = 0x58;
    g.p5c = 0x5c;
    g.p50 = 0x50;
    let mut h = Rec::default();
    g.show_p58(&mut h);
    g.show_p5c(&mut h, 6);
    assert_eq!(logs(&h), ["add 0x58 1", "class 2", "loaditems 0x5c 6", "add 0x5c 1", "class 2"]);
    // Hide: the modal popped, the panel removed, input class 0 (1 in a mini-game).
    let mut h = Rec::default();
    h.cached.extend([0x58, 0x5c]);
    g.hide_p58(&mut h);
    assert_eq!(logs(&h), ["popmodal", "remove 0x58", "class 0"]);
    let mut h = Rec { mini: true, ..Rec::default() };
    h.cached.insert(0x5c);
    assert!(g.hide_p5c(&mut h));
    assert_eq!(logs(&h), ["popmodal", "remove 0x5c", "class 1", "itemmenuclosed 0x5c"]);
    // Not in the manager: nothing.
    let mut h = Rec::default();
    assert!(!g.hide_p5c(&mut h));
    assert!(h.log.is_empty());
    for (mode, class) in [(1, 2), (0, 0), (2, 0)] {
        let mut h = Rec::default();
        h.cached.insert(0x50);
        g.hide_p50(&mut h, mode);
        assert_eq!(h.log, ["popmodal".to_string(), "remove 0x50".into(), format!("class {class}")]);
    }
}

#[test]
fn a_modal_that_pauses_keeps_what_the_game_was_doing() {
    let mut g = gui();
    g.pause_panel = 0xb4;
    let mut h = Rec::default();
    g.pause_for_modal(&mut h, true);
    assert_eq!(logs(&h), ["add 0xb4 1", "pausedbycombat true 1"]);
    assert!(!g.paused_before);
    // Already paused by combat: remembered, not set again.
    let mut h = Rec { paused: true, ..Rec::default() };
    g.pause_for_modal(&mut h, true);
    assert_eq!(logs(&h), ["add 0xb4 1"]);
    assert!(g.paused_before);
    // No app: only the panel.
    let mut h = Rec::default();
    g.pause_for_modal(&mut h, false);
    assert_eq!(logs(&h), ["add 0xb4 1"]);
}

#[test]
fn removing_the_popups_sends_each_one_in_the_manager_the_back_event() {
    let mut g = gui();
    g.popups = [0x54, 0x94, 0xa0, 0xa4, 0xb0];
    let mut h = Rec::default();
    h.cached.extend([0x54, 0xa0, 0xb0]);
    g.remove_gui_popups(&mut h);
    assert_eq!(logs(&h), ["input 0xa0 0x28", "input 0xb0 0x28", "input 0x54 0x28"]);
}

#[test]
fn the_timing_message_follows_0x7cbdb0() {
    let mut g = gui();
    g.status = 1;
    let mut h = Rec::default();
    g.set_timing(&mut h, 1, 4);
    assert_eq!(logs(&h), ["timingkind 4", "add 0x300 4"]);
    assert!(g.timing_shown && g.timing_on == 1);
    // A kind that does not show: the flag is 0, the panel is left.
    let mut g = gui();
    let mut h = Rec::default();
    g.set_timing(&mut h, 1, 2);
    assert!(h.log.is_empty() && !g.timing_shown && g.timing_on == 1);
    // Status other than 1 and no mini-game: the panel in the manager is marked for destruction.
    let mut g = gui();
    g.status = 3;
    let mut h = Rec::default();
    h.cached.insert(0x300);
    g.set_timing(&mut h, 1, 9);
    assert_eq!(logs(&h), ["timingkind 9", "destroy 0x300"]);
    g.set_timing(&mut h, 0, 0);
    assert!(!g.timing_shown && g.timing_on == 0);
    // Suppressed by : not added.
    let mut g = gui();
    g.status = 1;
    let mut h = Rec { suppress: true, ..Rec::default() };
    g.set_timing(&mut h, 1, 1);
    assert_eq!(logs(&h), ["timingkind 1"]);
    // An unbuilt object ignores it.
    g.created = false;
    g.set_timing(&mut h, 0, 0);
    assert_eq!(g.timing_on, 1);
}

#[test]
fn the_unpauseable_counter_counts_up_and_stops_at_zero() {
    let mut g = gui();
    g.set_global_unpauseable_state(0);
    assert_eq!(g.unpauseable, 0);
    g.set_global_unpauseable_state(1);
    g.set_global_unpauseable_state(1);
    g.set_global_unpauseable_state(5);
    assert_eq!(g.unpauseable, 1);
    g.set_global_unpauseable_state(0);
    g.set_global_unpauseable_state(0);
    assert_eq!(g.unpauseable, 0);
}

#[test]
fn the_placeable_cameras_keep_expected_bounds() {
    let mut g = gui();
    assert!(!g.initialize_placeable_cameras(0x47));
    assert_eq!(g.camera_count, 0);
    assert!(g.initialize_placeable_cameras(0x46));
    assert_eq!(g.camera_count, 0x46);
    let cam = PlaceableCamera { id: 7, position: [1, 2, 3], orientation: [4, 5, 6, 7], rest: [8, 9, 10, 11] };
    g.initialize_placeable_cameras(3);
    g.set_placeable_camera(2, cam);
    g.set_placeable_camera(3, PlaceableCamera { id: 99, ..cam });
    assert_eq!(g.placeable_camera(2), Some(&cam));
    // stores below the count; GetPlaceableCamera answers up to and including it (`count < n` is none).
    assert_eq!(g.cameras[3].id, 0);
    assert!(g.placeable_camera(3).is_some());
    assert!(g.placeable_camera(4).is_none());
}

#[test]
fn the_galaxy_map_opens_and_closes_in_the_order_of_0x7ca730_and_0x7ca920() {
    let mut g = gui();
    let mut h = Rec::default();
    g.show_galaxy_map(&mut h, 9);
    assert_eq!(logs(&h), ["pausedbycombat true 0", "indicate", "inputstate 4", "setbark 0x7f000000 0  0", "class 2", "new GalaxyMap Held(0)", "galaxytable 9", "add 0x2000 2", "sound 4"]);
    assert_eq!(g.status, 3);
    // The menu up, or a blocking panel: nothing.
    let mut g2 = gui();
    g2.open = true;
    let mut h2 = Rec::default();
    g2.show_galaxy_map(&mut h2, 0);
    g2.open = false;
    g2.dialog_state = 1;
    g2.show_galaxy_map(&mut h2, 0);
    assert!(h2.log.is_empty());
    // Hide.
    let mut h = Rec { paused: true, ..Rec::default() };
    let freed = g.hide_galaxy_map(&mut h);
    assert_eq!(freed, Some(0x2000));
    assert_eq!(g.galaxy_map, 0);
    assert_eq!(h.log[0], "pausedbycombat false 0");
    assert_eq!(h.log[h.log.len() - 4..], ["remove 0x2000".to_string(), "delete 0x2000".into(), "sound 5".into(), "inputstate 0".into()][..]);
}


fn built() -> InGameGui {
    InGameGui { manager: 0x38, ..gui() }
}

#[test]
fn the_character_screen_needs_f12c_and_asks_the_app_from_the_hud() {
    let mut g = built();
    let mut h = Rec::default();
    assert_eq!(g.show_character(&mut h, 0), 0);
    assert!(h.log.is_empty());
    // From the HUD (0): refusing gives 0.
    g.f12c = 1;
    let mut h = Rec { blocked: true, ..Rec::default() };
    assert_eq!(g.show_character(&mut h, 0), 0);
    assert!(h.log.is_empty());
    // Allowed: the screen made (index 2), told the argument, class 2.
    let mut h = Rec::default();
    g.screens[2] = 0;
    assert_eq!(g.show_character(&mut h, 0), 1);
    assert_eq!(logs(&h), ["create 2", "charsetup 0x1002 0", "class 2"]);
    // The level-up path: the pause request and first; the screen kept.
    let mut h = Rec::default();
    assert_eq!(g.show_character(&mut h, 1), 1);
    assert_eq!(logs(&h), ["togglepause", "inputstate 4", "charsetup 0x1002 1", "class 2"]);
    g.timing_on = 1;
    let mut h = Rec::default();
    g.show_character(&mut h, 1);
    assert_eq!(logs(&h)[0], "inputstate 4");
}

#[test]
fn the_party_selection_opens_only_for_the_players_own_character() {
    let mut g = built();
    g.screens[4] = 0;
    // not -1: nothing.
    let mut h = Rec { party_118: 0, area_2dc: Some(0), ..Rec::default() };
    g.show_party_selection(&mut h, b"k_scr", 0, 1, 2, 3);
    assert!(h.log.is_empty());
    // No area: nothing. An area with and not forced: nothing.
    let mut h = Rec { party_118: -1, area_2dc: None, ..Rec::default() };
    g.show_party_selection(&mut h, b"k_scr", 0, 1, 2, 3);
    let mut h2 = Rec { party_118: -1, area_2dc: Some(1), ..Rec::default() };
    g.show_party_selection(&mut h2, b"k_scr", 0, 1, 2, 3);
    assert!(h.log.is_empty() && h2.log.is_empty());
    let mut h = Rec { party_118: -1, area_2dc: Some(0), ..Rec::default() };
    g.show_party_selection(&mut h, b"k_scr", 0, 1, 2, 3);
    assert_eq!(logs(&h), ["create 4", "string 0x1080 k_scr", "write 0x1078 0x0", "partysetup 0x1004 1 2", "write 0x107c 0x3", "write 0x106c 0x0", "add 0x1004 3", "class 2"]);
    // In the manager already: nothing. Forced over : the pause request, sound 4, first.
    let mut h = Rec { party_118: -1, area_2dc: Some(0), ..Rec::default() };
    h.cached.insert(0x1004);
    g.show_party_selection(&mut h, b"", 1, 0, 0, 0);
    assert!(h.log.is_empty());
    let mut h = Rec { party_118: -1, area_2dc: Some(5), ..Rec::default() };
    g.show_party_selection(&mut h, b"", 1, 0, 0, 0);
    assert_eq!(logs(&h)[..3], ["togglepause", "sound 4", "inputstate 4"]);
}

#[test]
fn the_solo_query_shows_with_a_party_and_a_living_leader() {
    let mut g = built();
    g.popups[1] = 0x94;
    let shown = ["togglepause", "solosetup 0x94 7", "add 0x94 1", "class 2"];
    // Two members, no creature (the creature checks skipped): shown.
    let mut h = Rec { party_count: Some(2), ..Rec::default() };
    g.show_solo_query(&mut h, 7);
    assert_eq!(logs(&h), shown);
    // One member, or no party: sound 2.
    for count in [Some(1), None] {
        let mut h = Rec { party_count: count, ..Rec::default() };
        g.show_solo_query(&mut h, 7);
        assert_eq!(logs(&h), ["sound 2"]);
    }
    // A conversation, a no-solo area, an area not ready, a dead creature: sound 2.
    for case in 0..4 {
        let mut h = Rec { party_count: Some(3), creature: 0x500, ..Rec::default() };
        let mut g = g.clone();
        match case {
            0 => g.dialog_state = 1,
            1 => h.area_2f8 = Some(1),
            2 => h.not_ready = true,
            _ => h.vf94 = 1,
        }
        g.show_solo_query(&mut h, 7);
        assert_eq!(logs(&h), ["sound 2"], "case {case}");
    }
    // A creature down ( set and virtual method(0) below 1): sound 2; with hit points: shown.
    let mut h = Rec { party_count: Some(3), creature: 0x500, vf9c: 0, ..Rec::default() };
    h.mem.insert(0x500 + 0x11ac, 1);
    g.show_solo_query(&mut h, 7);
    assert_eq!(logs(&h), ["sound 2"]);
    let mut h = Rec { party_count: Some(3), creature: 0x500, vf9c: 5, area_2f8: Some(0), ..Rec::default() };
    h.mem.insert(0x500 + 0x11ac, 1);
    h.cached.insert(0x94);
    g.show_solo_query(&mut h, 7);
    assert_eq!(logs(&h), ["togglepause", "solosetup 0x94 7", "class 2"]);
    // Down: in the manager, the pause standalone, popped, setToDestroy_, class 0.
    let mut h = Rec::default();
    h.cached.insert(0x94);
    g.hide_solo_query(&mut h);
    assert_eq!(logs(&h), ["pausedbycombat false 0", "popmodal", "destroy 0x94", "class 0"]);
    let mut h = Rec::default();
    g.hide_solo_query(&mut h);
    assert!(h.log.is_empty());
}

#[test]
fn the_screens_made_on_demand_open_and_close_in_pairs() {
    let mut g = built();
    // The medical bench:, the pause request, made with the argument, layer 3, class 2.
    let mut h = Rec::default();
    g.show_medical(&mut h, 9);
    assert_eq!(logs(&h), ["inputstate 4", "togglepause", "new MedicalItem(9) Held(56)", "add 0x2000 3", "class 2"]);
    assert_eq!(g.p8c, 0x2000);
    // Up already: nothing.
    let mut h = Rec::default();
    g.show_medical(&mut h, 9);
    assert!(h.log.is_empty());
    // Down: the pause request, class 0, loses 0x80 then takes 0x200 in 0x300.
    let mut h = Rec::default();
    h.mem.insert(0x2000 + 0x48, 0xffff_ffff);
    g.hide_medical(&mut h);
    assert_eq!(logs(&h), ["togglepause", "class 0", "inputstate 0", "write 0x2048 0xffffff7f", "write 0x2048 0xfffffe7f"]);
    assert_eq!(g.p8c, 0);
    // : an item that is not there refuses; the invalid object does not ask.
    let mut h = Rec::default();
    g.show_p90(&mut h, 5);
    assert!(h.log.is_empty());
    let mut h = Rec::default();
    g.show_p90(&mut h, INVALID);
    assert_eq!(logs(&h), ["inputstate 4", "togglepause", "new Panel90 Held(56)", "add 0x2000 3", "class 2"]);
    let mut h = Rec::default();
    g.hide_p90(&mut h);
    assert_eq!(g.p90, 0);
    // The demo screen: its movie's resref lower-cased.
    let mut h = Rec::default();
    g.show_demo(&mut h, b"DemoMovie", [1, 2, 3, 4]);
    assert_eq!(logs(&h), ["inputstate 4", "togglepause", "new DemoScreen([1, 2, 3, 4]) Held(56)", "add 0x2000 3", "demomovie 0x2000 demomovie", "class 2"]);
    let mut h = Rec::default();
    g.hide_demo(&mut h);
    assert_eq!(g.demo, 0);
    // closes the same way; no manager: nothing.
    g.p88 = 0x88;
    g.manager = 0;
    let mut h = Rec::default();
    g.hide_p88(&mut h);
    assert!(h.log.is_empty());
    assert_eq!(g.p88, 0x88);
}

#[test]
fn the_death_display_is_marked_and_forgotten() {
    let mut g = built();
    g.death = 0xa8;
    let mut h = Rec::default();
    h.cached.insert(0xa8);
    g.remove_death_display(&mut h, true);
    assert_eq!(logs(&h), ["remove 0xa8", "write 0xf0 0x0", "write 0xf0 0x200"]);
    assert_eq!(g.death, 0);
    g.death = 0xa8;
    let mut h = Rec::default();
    h.cached.insert(0xa8);
    g.remove_death_display(&mut h, false);
    assert_eq!(logs(&h)[0], "write 0xf0 0x0");
}

#[test]
fn the_area_transition_prompt_follows_its_object() {
    let p = 0x9c00;
    let mut g = built();
    g.area_transition = p;
    g.status = 1;
    g.set_area_transition_position(0x77, [1.0, 2.0, 3.0]);
    assert_eq!((g.transition_object, g.transition_position), (0x77, [1.0, 2.0, 3.0]));
    // An area without : SetTransitionObject, added on layer 4 and sent to back.
    let mut h = Rec { area_2f8: Some(0), ..Rec::default() };
    g.update_area_transition(&mut h);
    assert_eq!(logs(&h), ["transition 0x9c00 0x77 [1.0, 2.0, 3.0]", "add 0x9c00 4", "back 0x9c00"]);
    // The prompt showing the object within 1e-4: nothing.
    let mut h = Rec { area_2f8: Some(0), ..Rec::default() };
    for (k, v) in [1.0f32, 2.0, 3.00005].iter().enumerate() {
        h.mem.insert(p + 0x440 + 4 * k as u32, v.to_bits());
    }
    h.mem.insert(p + 0x44c, 0x77);
    g.update_area_transition(&mut h);
    assert!(h.log.is_empty());
    // Moved further: set again (already in the manager: not added).
    h.mem.insert(p + 0x448, 3.5f32.to_bits());
    h.cached.insert(p);
    g.update_area_transition(&mut h);
    assert_eq!(logs(&h), ["transition 0x9c00 0x77 [1.0, 2.0, 3.0]"]);
    // A no-transition area: only sent to back.
    let mut h = Rec { area_2f8: Some(1), ..Rec::default() };
    h.cached.insert(p);
    g.update_area_transition(&mut h);
    assert_eq!(logs(&h), ["back 0x9c00"]);
    // No object:, the prompt cleared and removed.
    g.transition_object = INVALID;
    let mut h = Rec { area_2f8: Some(0), ..Rec::default() };
    h.cached.insert(p);
    g.update_area_transition(&mut h);
    assert_eq!(logs(&h), ["transition 0x9c00 0x7f000000 [0.0, 0.0, 0.0]", "remove 0x9c00"]);
    // The menu up (status 3) or no server area: too.
    g.transition_object = 0x77;
    g.status = 3;
    let mut h = Rec { area_2f8: Some(0), ..Rec::default() };
    g.update_area_transition(&mut h);
    assert_eq!(logs(&h), ["transition 0x9c00 0x7f000000 [0.0, 0.0, 0.0]"]);
    g.status = 1;
    let mut h = Rec { area_2f8: None, ..Rec::default() };
    g.update_area_transition(&mut h);
    assert_eq!(logs(&h), ["transition 0x9c00 0x7f000000 [0.0, 0.0, 0.0]"]);
    let mut h = Rec::default();
    h.mem.insert(p + 0x444, 9);
    assert_eq!(g.transition_prompt_position(&mut h), [0, 9, 0]);
    g.bark = 0x4c00;
    h.mem.insert(0x4c08, 100);
    h.mem.insert(0x4c10, 20);
    assert_eq!(g.bark_bottom(&mut h), None);
    h.cached.insert(0x4c00);
    assert_eq!(g.bark_bottom(&mut h), Some(120));
}

#[test]
fn the_tutorial_bits_and_pop_ups() {
    let mut g = built();
    g.popups[4] = 0xb0;
    assert_eq!(g.tutorial_seen(9), 0);
    g.set_tutorial_seen(9, true);
    assert_eq!((g.tutorial_seen(9), g.tutorial_seen[1]), (2, 2));
    g.set_tutorial_seen(255, true);
    assert_eq!(g.tutorial_seen(255), 0x80);
    g.set_tutorial_seen(9, false);
    assert_eq!(g.tutorial_seen(9), 0);
    // : the option bit 1, not seen, no conversation, the box's answer.
    let mut h = Rec { options: 2, wanted: 1, ..Rec::default() };
    assert_eq!(g.tutorial_due(&mut h, 3), 1);
    assert_eq!(logs(&h), ["tutorialwanted 0xb0 3"]);
    let mut h = Rec { options: 0, wanted: 1, ..Rec::default() };
    assert_eq!(g.tutorial_due(&mut h, 3), 0);
    assert!(h.log.is_empty());
    // : marked seen, set up, added to the app's manager on layer 1; 1. Again: 0.
    let mut h = Rec { options: 2, ..Rec::default() };
    assert_eq!(g.show_tutorial(&mut h, 3, 4, 5, 6), 1);
    assert_eq!(logs(&h), ["tutorialsetup 0xb0 4 5 6", "appadd 0xb0 1"]);
    assert_eq!(g.show_tutorial(&mut h, 3, 4, 5, 6), 0);
    let mut h = Rec::default();
    assert_eq!(g.tutorial_showing(&mut h, 3), 7);
    g.clear_tutorial_seen();
    assert_eq!(g.tutorial_seen(3), 0);
}

#[test]
fn the_listener_is_the_player_or_the_conversation_camera() {
    let g = built();
    let mut h = Rec { creature: 0x500, camera: Some(0x40), ..Rec::default() };
    h.mem.insert(0x500 + 0x1e4, 4.0f32.to_bits());
    h.mem.insert(0x500 + 0x1ec, 6.0f32.to_bits());
    assert_eq!(g.listener_position(&mut h, true), [4.0, 0.0, 6.0]);
    // A conversation camera flag: the camera's position; ahead, five metres down the camera's -z (the identity's
    // z is up: (1, 2, 3) + 5 (0, 0, -1)).
    let mut g = built();
    g.camera_flags[1] = 1;
    assert_eq!(g.listener_position(&mut h, false), [1.0, 2.0, 3.0]);
    assert_eq!(g.listener_position(&mut h, true), [1.0, 2.0, -2.0]);
    let mut h = Rec { camera: None, ..Rec::default() };
    assert_eq!(g.listener_position(&mut h, true), [0.0; 3]);
}

#[test]
fn the_input_hold_and_its_release() {
    let mut g = built();
    let mut h = Rec { input_ready: true, input_active: 1, server_up: true, ..Rec::default() };
    g.hold_input(&mut h);
    assert_eq!(logs(&h), ["inputactive 1", "pausedbycombat true 1"]);
    assert_eq!((g.input_before, g.input_held), (1, 1));
    // Held: nothing more.
    let mut h2 = Rec { input_ready: true, ..Rec::default() };
    g.hold_input(&mut h2);
    assert!(h2.log.is_empty());
    let mut h = Rec { server_up: true, ..Rec::default() };
    g.release_input(&mut h);
    assert_eq!(logs(&h), ["clearevents", "inputactive 1", "pausedbycombat false 1"]);
    assert_eq!(g.input_held, 0);
    // The unpauseable count stops the hold.
    g.unpauseable = 1;
    let mut h = Rec { input_ready: true, ..Rec::default() };
    g.hold_input(&mut h);
    assert!(h.log.is_empty());
}

#[test]
fn the_summary_values_wait_for_the_summary() {
    let mut g = built();
    let v: [u32; 10] = std::array::from_fn(|i| i as u32);
    let mut h = Rec::default();
    g.set_summary_values(&mut h, &v);
    assert_eq!(h.log[0], "alloc 0x28");
    assert_eq!(h.log[1], "write 0x7000 0x0");
    assert_eq!(g.summary_pending, 0x7000);
    let mut h = Rec::default();
    g.set_summary_values(&mut h, &v);
    assert_eq!(h.log[0], "write 0x7000 0x0");
    g.summary = 0xb800;
    let mut h = Rec::default();
    g.set_summary_values(&mut h, &v);
    assert_eq!(h.log[9], "write 0xb88c 0x9");
    let mut h = Rec::default();
    g.set_summary_7c(&mut h, -1);
    g.set_summary_7c(&mut h, 4);
    assert_eq!(logs(&h), ["write 0xb87c 0x4"]);
}

#[test]
fn the_small_members_do_what_expected() {
    let mut g = built();
    let mut h = Rec::default();
    g.hud = 0;
    g.hud_flash(&mut h, 1);
    g.repopulate_main_interface(&mut h);
    g.initialize_map(&mut h);
    g.set_combat_message(&mut h, 3);
    g.hud_sync_a(&mut h, 1, 2);
    g.hud_sync_c(&mut h, 1, 2, 3, 1.0);
    assert!(h.log.is_empty());
    assert_eq!(g.hud_byte_a900(&mut h), 0);
    g.hud_sync_b(&mut h);
    g.hud_sync_d(&mut h, 5);
    assert_eq!(logs(&h), ["750e60 0x0", "752f50 0x0 5"]);
    g.hud = 0x9800;
    let mut h = Rec::default();
    g.hud_flash(&mut h, 1);
    g.repopulate_main_interface(&mut h);
    g.initialize_map(&mut h);
    g.set_combat_message(&mut h, 3);
    g.hud_sync_a(&mut h, 1, 2);
    // A signalling NaN comes through the x87 quiet.
    g.hud_sync_c(&mut h, 1, 2, 3, f32::from_bits(0x7f80_0001));
    assert_eq!(logs(&h), ["flash 0x9800 1", "populate 0x9800", "initmap 0x9800", "combatmessage 0x9800 3", "74cfb0 0x9800 1 2", "750f30 0x9800 1 2 3 0x7fc00001"]);
    h.mem.insert(0x9800 + 0xa900, 0x1ff);
    assert_eq!(g.hud_byte_a900(&mut h), 0xff);
    // : option bit 3, no mini-game, the HUD's bit 1 (1 without a HUD).
    let mut h = Rec { options: 8, ..Rec::default() };
    h.mem.insert(0x9800 + 0x59b4, 2);
    assert_eq!(g.hud_option_59b4(&mut h), 1);
    h.mem.insert(0x9800 + 0x59b4, 1);
    assert_eq!(g.hud_option_59b4(&mut h), 0);
    g.hud = 0;
    assert_eq!(g.hud_option_59b4(&mut h), 1);
    h.mini = true;
    assert_eq!(g.hud_option_59b4(&mut h), 0);
    g.set_f12c(4);
    assert_eq!(g.f12c, 4);
    g.talkers = [5, 6];
    assert_eq!([g.is_talker(5), g.is_talker(6), g.is_talker(7)], [1, 1, 0]);
    assert_eq!([g.screen_at(1), g.screen_at(8)], [0x12, 0]);
    g.set_camera_animation_pending(0x44);
    assert_eq!((g.camera_animation_pending, g.camera_animation_start), (1, 0x44));
    // : the three calls on the argument, none for 0.
    g.message_arrays = [0x10, 0x20, 0x30];
    g.message_counts = [1, 2, 3];
    let mut h = Rec::default();
    g.hand_message_arrays(&mut h, 0);
    g.hand_message_arrays(&mut h, 0x99);
    assert_eq!(logs(&h), ["messages 0x99 0x10 1", "messages 0x99 0x20 2", "messages 0x99 0x30 3"]);
    let mut h = Rec::default();
    g.dialog_panel = 0x40;
    g.cinematic = 0x41;
    g.dialog_panel_vf84(&mut h);
    g.cinematic = 0x40;
    g.dialog_panel_vf84(&mut h);
    assert_eq!(logs(&h), ["vf84 0x40"]);
    let mut h = Rec::default();
    g.set_menu_3dcc(&mut h, 0);
    g.set_menu_3dd0(&mut h, 7);
    assert_eq!(g.menu_3dd0(&mut h), 7);
    g.menu_sync_state(&mut h, 2);
    assert_eq!(logs(&h), ["write 0x3ecc 0x1", "write 0x3ed0 0x7", "760170 0x100 2"]);
    let mut g2 = built();
    g2.menu = 0;
    assert_eq!(g2.menu_3dd0(&mut h), u32::MAX);
    let mut h = Rec::default();
    g.refresh_screen(&mut h, 3);
    h.cached.extend([0x14, 0x12]);
    g.refresh_screen(&mut h, 3);
    g.refresh_screen(&mut h, 1);
    assert_eq!(logs(&h), ["refresh 0x14", "refresh 0x12"]);
    g.fade = 0x6c00;
    let mut h = Rec::default();
    h.cached.insert(0x6c00);
    for (v, want) in [(0.01f32, 1), (0.009_999, 0), (1.0, 1), (f32::NAN, 0)] {
        h.mem.insert(0x6c50, v.to_bits());
        assert_eq!(g.fade_showing(&mut h), want, "{v}");
    }
    // The bark bubble's sound.
    let mut h = Rec::default();
    g.pause_bark(&mut h);
    g.resume_bark(&mut h);
    assert_eq!(logs(&h), ["barkpause", "barkresume"]);
}
