use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
struct Host {
    log: Vec<String>,
    rets: HashMap<&'static str, VecDeque<i64>>,
    defaults: HashMap<&'static str, i64>,
    load: LoadState,
    diff_world: i64,
    diff_pause: i64,
    clock: u64,
    /// The list's entries, None for a null one.
    queue: VecDeque<Option<QueuedAnim>>,
    lengths: HashMap<String, f32>,
    scratch: f32,
}

impl Host {
    fn rec(&mut self, s: String) {
        self.log.push(s);
    }
    fn val(&mut self, name: &'static str) -> i64 {
        if let Some(q) = self.rets.get_mut(name)
            && let Some(v) = q.pop_front()
        {
            return v;
        }
        self.defaults.get(name).copied().unwrap_or(0)
    }
    fn script(&mut self, name: &'static str, values: &[i64]) {
        self.rets.insert(name, values.iter().copied().collect());
    }
    /// The log without the calls that only read a field or a flag.
    fn calls(&self) -> Vec<&str> {
        const READS: [&str; 9] = ["module_area", "gui_f4", "gui_dialog_up", "gui_fade_waiting", "gui_speaker", "server_exists", "player_anim_base", "client_option_75", "area_sound_object"];
        self.log.iter().map(String::as_str).filter(|l| !READS.iter().any(|r| l == r)).collect()
    }
}

impl MainLoopHost for Host {
    fn load_state(&mut self) -> LoadState {
        self.rec("load_state".into());
        self.load
    }
    fn set_load_state(&mut self, s: LoadState) {
        self.rec(format!("set_load_state({},{})", s.loading, s.kind));
        self.load = s;
    }
    fn creature_by_id(&mut self, id: u32) -> u32 {
        self.rec(format!("creature_by_id({id})"));
        self.val("creature_by_id") as u32
    }
    fn snapshot_time(&mut self, t: Timer) -> u64 {
        self.rec(format!("snapshot_time({t:?})"));
        0x77
    }
    fn snapshot_difference(&mut self, t: Timer) -> i64 {
        self.rec(format!("snapshot_difference({t:?})"));
        if t == Timer::Pause { self.diff_pause } else { self.diff_world }
    }
    fn high_resolution_timer(&mut self) -> u64 {
        self.rec("high_resolution_timer".into());
        self.clock += 1000;
        self.clock
    }
    fn gui_manager_scratch_dt(&mut self, set: Option<f32>) -> f32 {
        self.rec(format!("gui_manager_scratch_dt({set:?})"));
        if let Some(v) = set {
            self.scratch = v;
        }
        self.scratch
    }
    fn anim_queue_pop(&mut self) -> Option<QueuedAnim> {
        self.rec("anim_queue_pop".into());
        self.queue.pop_front().flatten()
    }
    fn anim_play_named_length(&mut self, name: &str) -> f32 {
        self.rec(format!("anim_play_named_length({name})"));
        self.lengths.get(name).copied().unwrap_or(-1.0)
    }
    fn anim_name_for(&mut self, number: u16) -> String {
        self.rec(format!("anim_name_for({number})"));
        format!("anim{number}")
    }
    fn capture_playback(&mut self) -> u32 {
        self.rec("capture_playback".to_string());
        self.val("capture_playback") as u32
    }
    fn net_process_received_frames(&mut self, flag: u32) {
        self.rec(format!("net_process_received_frames({flag:?})"));
    }
    fn net_update_status_loop(&mut self) {
        self.rec("net_update_status_loop".to_string());
    }
    fn area_transition_position(&mut self) {
        self.rec("area_transition_position".to_string());
    }
    fn active_pause_state(&mut self) -> u8 {
        self.rec("active_pause_state".to_string());
        self.val("active_pause_state") as u8
    }
    fn mini_game(&mut self) -> u32 {
        self.rec("mini_game".to_string());
        self.val("mini_game") as u32
    }
    fn crown_future_leader(&mut self) {
        self.rec("crown_future_leader".to_string());
    }
    fn set_input_class(&mut self, class: u32, flag: u32) {
        self.rec(format!("set_input_class({class:?}, {flag:?})"));
    }
    fn player_control_set_enabled(&mut self, on: u32) {
        self.rec(format!("player_control_set_enabled({on:?})"));
    }
    fn gui_set_status(&mut self, status: u32, flag: u32) {
        self.rec(format!("gui_set_status({status:?}, {flag:?})"));
    }
    fn gui_initialize_map(&mut self) {
        self.rec("gui_initialize_map".to_string());
    }
    fn enable_input(&mut self) {
        self.rec("enable_input".to_string());
    }
    fn module_name(&mut self) {
        self.rec("module_name".to_string());
    }
    fn wait_for_movie(&mut self, flag: u32) {
        self.rec(format!("wait_for_movie({flag:?})"));
    }
    fn is_movie_playing(&mut self) -> u32 {
        self.rec("is_movie_playing".to_string());
        self.val("is_movie_playing") as u32
    }
    fn hide_load_screen(&mut self, a: u32, b: u32, c: u32) {
        self.rec(format!("hide_load_screen({a:?}, {b:?}, {c:?})"));
    }
    fn client_frame_hook(&mut self, arg: u32) {
        self.rec(format!("internal"));
    }
    fn show_mouse(&mut self, show: u32) {
        self.rec(format!("show_mouse({show:?})"));
    }
    fn frame_sync_hook(&mut self) {
        self.rec("internal".to_string());
    }
    fn hide_fade_panel(&mut self) {
        self.rec("hide_fade_panel".to_string());
    }
    fn pause_timer(&mut self, t: Timer) {
        self.rec(format!("pause_timer({t:?})"));
    }
    fn unpause_timer(&mut self, t: Timer) {
        self.rec(format!("unpause_timer({t:?})"));
    }
    fn reset_timer(&mut self, t: Timer, from: Timer) {
        self.rec(format!("reset_timer({t:?}, {from:?})"));
    }
    fn set_snapshot_time(&mut self, t: Timer) {
        self.rec(format!("set_snapshot_time({t:?})"));
    }
    fn set_last_snapshot(&mut self, t: Timer, at: u64) {
        self.rec(format!("set_last_snapshot({t:?}, {at:?})"));
    }
    fn server_timer_set_snapshot(&mut self) {
        self.rec("server_timer_set_snapshot".to_string());
    }
    fn server_timer_unpause(&mut self) {
        self.rec("server_timer_unpause".to_string());
    }
    fn auto_save_pending(&mut self) -> u32 {
        self.rec("auto_save_pending".to_string());
        self.val("auto_save_pending") as u32
    }
    fn start_sounds(&mut self) {
        self.rec("start_sounds".to_string());
    }
    fn gui_dialog_up(&mut self) -> u32 {
        self.rec("gui_dialog_up".to_string());
        self.val("gui_dialog_up") as u32
    }
    fn gui_fade_waiting(&mut self) -> u32 {
        self.rec("gui_fade_waiting".to_string());
        self.val("gui_fade_waiting") as u32
    }
    fn gui_set_fade_waiting(&mut self) {
        self.rec("gui_set_fade_waiting".to_string());
    }
    fn gui_f4(&mut self) -> u32 {
        self.rec("gui_f4".to_string());
        self.val("gui_f4") as u32
    }
    fn gui_start_global_fade(&mut self) {
        self.rec("gui_start_global_fade".to_string());
    }
    fn set_can_send_dialog(&mut self, on: u32) {
        self.rec(format!("set_can_send_dialog({on:?})"));
    }
    fn void_return_this_4(&mut self) {
        self.rec("void_return_this_4".to_string());
    }
    fn audio_pause_stack(&mut self, a: u32, b: u32) {
        self.rec(format!("internal"));
    }
    fn gui_set_global_unpauseable_state(&mut self, on: u32) {
        self.rec(format!("gui_set_global_unpauseable_state({on:?})"));
    }
    fn player_creature_vfunc_94(&mut self, arg: u32) {
        self.rec(format!("player_creature_vfunc_94({arg:?})"));
    }
    fn set_player_creature(&mut self, id: u32) {
        self.rec(format!("set_player_creature({id:?})"));
    }
    fn creature_id(&mut self, creature: u32) -> u32 {
        self.rec(format!("creature_id({creature:?})"));
        self.val("creature_id") as u32
    }
    fn clear_log_counters(&mut self, arg: u32) {
        self.rec(format!("clear_log_counters({arg:?})"));
    }
    fn load_step_return_zero(&mut self) {
        self.rec("load_step_return_zero".to_string());
    }
    fn load_step_void_return(&mut self) {
        self.rec("load_step_void_return".to_string());
    }
    fn shut_down_to_main_menu(&mut self) {
        self.rec("shut_down_to_main_menu".to_string());
    }
    fn process_input(&mut self, dt: f32) {
        self.rec(format!("process_input({dt:?})"));
    }
    fn resman_tick_hook(&mut self, arg: u32) {
        self.rec(format!("internal"));
    }
    fn party_update(&mut self, dt: f32) {
        self.rec(format!("party_update({dt:?})"));
    }
    fn module_area(&mut self) -> u32 {
        self.rec("module_area".to_string());
        self.val("module_area") as u32
    }
    fn aur_make_current(&mut self) {
        self.rec("aur_make_current".to_string());
    }
    fn update_death_sequence(&mut self) {
        self.rec("update_death_sequence".to_string());
    }
    fn gui_focus_hook(&mut self, arg: u32) {
        self.rec(format!("internal"));
    }
    fn close_ingame_menu(&mut self, arg: u32) {
        self.rec(format!("internal"));
    }
    fn server_exists(&mut self) -> u32 {
        self.rec("server_exists".to_string());
        self.val("server_exists") as u32
    }
    fn server_poll_hook(&mut self) {
        self.rec("internal".to_string());
    }
    fn destroy_server(&mut self) {
        self.rec("destroy_server".to_string());
    }
    fn display_main_menu(&mut self, arg: u32) {
        self.rec(format!("display_main_menu({arg:?})"));
    }
    fn gui_shut_down(&mut self) {
        self.rec("gui_shut_down".to_string());
    }
    fn start_menu_music(&mut self, a: u32, b: u32, c: u32) {
        self.rec(format!("start_menu_music({a:?}, {b:?}, {c:?})"));
    }
    fn panel_visible(&mut self, offset: u32) -> u32 {
        self.rec(format!("panel_visible({offset:?})"));
        self.val("panel_visible") as u32
    }
    fn gui_state_flush(&mut self) {
        self.rec("internal".to_string());
    }
    fn frame_timers(&mut self, scale: f32) {
        self.rec(format!("frame_timers({scale:?})"));
    }
    fn input_flush_hook(&mut self) {
        self.rec("internal".to_string());
    }
    fn player_anim_base(&mut self) -> u32 {
        self.rec("player_anim_base".to_string());
        self.val("player_anim_base") as u32
    }
    fn anim_queue_empty(&mut self) -> bool {
        self.rec("anim_queue_empty".to_string());
        self.queue.is_empty()
    }
    fn post_debug_string(&mut self, row: i32, text: &str) {
        self.rec(format!("post_debug_string({row:?}, {text:?})"));
    }
    fn anim_is_looping(&mut self, number: u16) -> u32 {
        self.rec(format!("anim_is_looping({number:?})"));
        self.val("anim_is_looping") as u32
    }
    fn creature_play_once(&mut self, number: u16) {
        self.rec(format!("creature_play_once({number:?})"));
    }
    fn creature_play_loop(&mut self, number: u16) {
        self.rec(format!("creature_play_loop({number:?})"));
    }
    fn animation_length_ms(&mut self, number: u16) -> f32 {
        self.rec(format!("animation_length_ms({number:?})"));
        self.val("animation_length_ms") as f32
    }
    fn anim_base_play(&mut self, name: &str, flag: u32) {
        self.rec(format!("anim_base_play({name:?}, {flag:?})"));
    }
    fn party_character(&mut self) -> u32 {
        self.rec("party_character".to_string());
        self.val("party_character") as u32
    }
    fn client_world_time(&mut self) {
        self.rec("client_world_time".to_string());
    }
    fn area_sound_object(&mut self) -> u32 {
        self.rec("area_sound_object".to_string());
        self.val("area_sound_object") as u32
    }
    fn set_listener(&mut self, character: u32, dialogue: bool) {
        self.rec(format!("set_listener({character:?}, {dialogue:?})"));
    }
    fn world_render_tick(&mut self, dt: f32) {
        self.rec(format!("internal"));
    }
    fn world_render_finish(&mut self) {
        self.rec("internal".to_string());
    }
    fn client_ai_update_state(&mut self) {
        self.rec("client_ai_update_state".to_string());
    }
    fn client_option_75(&mut self) -> u8 {
        self.rec("client_option_75".to_string());
        self.val("client_option_75") as u8
    }
    fn module_exists(&mut self) -> u32 {
        self.rec("module_exists".to_string());
        self.val("module_exists") as u32
    }
    fn module_f40(&mut self) -> u32 {
        self.rec("module_f40".to_string());
        self.val("module_f40") as u32
    }
    fn update_room_from_module(&mut self) {
        self.rec("update_room_from_module".to_string());
    }
    fn update_room_character(&mut self, character: u32, dialogue: bool) {
        self.rec(format!("update_room_character({character:?}, {dialogue:?})"));
    }
    fn void_return(&mut self) {
        self.rec("void_return".to_string());
    }
    fn gui_speaker(&mut self) -> u32 {
        self.rec("gui_speaker".to_string());
        self.val("gui_speaker") as u32
    }
    fn server_object_of_client(&mut self, client_id: u32) -> u32 {
        self.rec(format!("server_object_of_client({client_id:?})"));
        self.val("server_object_of_client") as u32
    }
    fn as_creature(&mut self, object: u32) -> u32 {
        self.rec(format!("as_creature({object:?})"));
        self.val("as_creature") as u32
    }
    fn server_update_dialog(&mut self, creature: u32) {
        self.rec(format!("server_update_dialog({creature:?})"));
    }
    fn creature_dialog_0x240(&mut self, creature: u32) -> u32 {
        self.rec(format!("creature_dialog_0x240({creature:?})"));
        self.val("creature_dialog_0x240") as u32
    }
    fn server_delete_dialog(&mut self, creature: u32) {
        self.rec(format!("server_delete_dialog({creature:?})"));
    }
    fn gui_update_dialog(&mut self) {
        self.rec("gui_update_dialog".to_string());
    }
    fn gui_update_area_transition(&mut self) {
        self.rec("gui_update_area_transition".to_string());
    }
    fn gui_is_global_fading(&mut self) -> u32 {
        self.rec("gui_is_global_fading".to_string());
        self.val("gui_is_global_fading") as u32
    }
    fn gui_is_global_fade_obscuring(&mut self) -> u32 {
        self.rec("gui_is_global_fade_obscuring".to_string());
        self.val("gui_is_global_fade_obscuring") as u32
    }
    fn do_passive_selection(&mut self, dt: f32) {
        self.rec(format!("do_passive_selection({dt:?})"));
    }
    fn update_combat_mode(&mut self) {
        self.rec("update_combat_mode".to_string());
    }
    fn update_hostile_hilite(&mut self, dt: f32) {
        self.rec(format!("update_hostile_hilite({dt:?})"));
    }
    fn gui_pending_status_summary(&mut self) -> u32 {
        self.rec("gui_pending_status_summary".to_string());
        self.val("gui_pending_status_summary") as u32
    }
    fn gui_show_status_summary(&mut self) {
        self.rec("gui_show_status_summary".to_string());
    }
    fn gui_manager_update(&mut self, dt: f32) {
        self.rec(format!("gui_manager_update({dt:?})"));
    }
    fn gui_manager_update(&mut self, dt: f32) {
        self.rec(format!("internal"));
    }
    fn gui_repopulate_main_interface(&mut self) {
        self.rec("gui_repopulate_main_interface".to_string());
    }
    fn update_rumble(&mut self, dt: f32) {
        self.rec(format!("update_rumble({dt:?})"));
    }
    fn gui_update_controller_pause_state(&mut self) -> u32 {
        self.rec("gui_update_controller_pause_state".to_string());
        self.val("gui_update_controller_pause_state") as u32
    }
    fn gui_tick_hook(&mut self) {
        self.rec("internal".to_string());
    }
    fn update_sound_engine(&mut self) {
        self.rec("update_sound_engine".to_string());
    }
    fn aur_snapshot(&mut self) {
        self.rec("aur_snapshot".to_string());
    }
    fn set_auto_paused(&mut self, a: u32, b: u32) {
        self.rec(format!("set_auto_paused({a:?}, {b:?})"));
    }
    fn server_area_blocks_pause(&mut self) -> u32 {
        self.rec("server_area_blocks_pause".to_string());
        self.val("server_area_blocks_pause") as u32
    }
    fn paused_by_combat(&mut self) -> u32 {
        self.rec("paused_by_combat".to_string());
        self.val("paused_by_combat") as u32
    }
    fn send_toggle_pause_request(&mut self) {
        self.rec("send_toggle_pause_request".to_string());
    }
    fn gui_pause_notify(&mut self, paused: u32, byte: u32) {
        self.rec(format!("internal"));
    }
    fn gui_dispatch_event(&mut self, kind: u8, a: u32, b: u32, c: u32) {
        self.rec(format!("internal"));
    }
}

fn host() -> Host {
    let mut h = Host { diff_world: 16667, diff_pause: 20000, ..Host::default() };
    h.defaults.insert("player_anim_base", 1);
    h
}

fn run(h: &mut Host, f: &mut Fields) -> u32 {
    let mut g = Globals::default();
    main_loop(h, f, &mut g)
}

/// A frame with nothing going on, in the order of : the GUI's transition position, the three
/// timer snapshots (the world timer when no pause is on, the time-stop timer unless a player's pause
/// is), the world timer's difference as dt, the AI master's pre-step, the context, input
/// the death sequence, the frame timers at scale 1, the net layer, the party character, the dialogue
/// and transition updates, passive selection and combat mode, the pause timer's difference for the
/// hostile highlight and (after the GUI manager) as the new dt, the repopulation of the main interface
/// rumble, the controller pause (no server), the sound step and the screenshot test.
#[test]
fn a_quiet_frame_runs_in_order() {
    let mut h = host();
    let mut f = Fields::default();
    let r = run(&mut h, &mut f);
    assert_eq!(r, 0);
    assert_eq!(
        h.calls(),
        [
            "area_transition_position",
            "active_pause_state",
            "set_snapshot_time(World)",
            "active_pause_state",
            "set_snapshot_time(Timestop)",
            "set_snapshot_time(Pause)",
            "load_state",
            "snapshot_difference(World)",
            "internal",
            "aur_make_current",
            "process_input(0.016667)",
            "update_death_sequence",
            "frame_timers(1.0)",
            "capture_playback",
            "net_process_received_frames(1)",
            "net_update_status_loop",
            "party_character",
            "client_world_time",
            "void_return",
            "gui_update_dialog",
            "gui_update_area_transition",
            "gui_is_global_fading",
            "gui_is_global_fade_obscuring",
            "do_passive_selection(0.016667)",
            "update_combat_mode",
            "snapshot_difference(Pause)",
            "update_hostile_hilite(0.02)",
            "high_resolution_timer",
            "gui_pending_status_summary",
            "gui_manager_update(0.016667)",
            "gui_manager_scratch_dt(Some(0.016667))",
            "snapshot_difference(Pause)",
            "internal",
            "panel_visible(152)",
            "gui_repopulate_main_interface",
            "gui_manager_scratch_dt(None)",
            "high_resolution_timer",
            "high_resolution_timer",
            "update_rumble(0.016667)",
            "internal",
            "high_resolution_timer",
        ]
    );
}

#[test]
fn a_module_just_loaded_is_set_up_before_the_frame() {
    let mut h = host();
    let mut f = Fields { just_loaded: 1, player_id: 5, ..Fields::default() };
    h.script("creature_by_id", &[0x40]);
    let mut g = Globals { load_screen: 1, ..Globals::default() };
    main_loop(&mut h, &mut f, &mut g);
    let calls = h.calls();
    let end = calls.iter().position(|c| *c == "clear_log_counters(0)").expect("cleared");
    assert_eq!(
        &calls[..=end],
        [
            "area_transition_position",
            "creature_by_id(5)",
            "mini_game",
            "mini_game",
            "set_input_class(0, 1)",
            "gui_set_status(1, 1)",
            "gui_initialize_map",
            "enable_input",
            "module_name",
            "wait_for_movie(1)",
            "is_movie_playing",
            "hide_load_screen(1, 1, 1)",
            "is_movie_playing",
            "internal",
            "mini_game",
            "show_mouse(1)",
            "internal",
            "hide_fade_panel",
            "hide_load_screen(1, 1, 1)",
            "pause_timer(Timestop)",
            "pause_timer(Pause)",
            "pause_timer(Fourth)",
            "reset_timer(Timestop, World)",
            "reset_timer(Pause, World)",
            "reset_timer(Fourth, World)",
            "set_snapshot_time(World)",
            "set_snapshot_time(Timestop)",
            "set_snapshot_time(Pause)",
            "set_snapshot_time(Fourth)",
            "snapshot_time(Pause)",
            "set_last_snapshot(Pause, 119)",
            "snapshot_time(Fourth)",
            "set_last_snapshot(Fourth, 119)",
            "snapshot_time(Timestop)",
            "set_last_snapshot(Timestop, 119)",
            "snapshot_time(World)",
            "set_last_snapshot(World, 119)",
            "unpause_timer(World)",
            "unpause_timer(Timestop)",
            "unpause_timer(Pause)",
            "unpause_timer(Fourth)",
            "server_timer_set_snapshot",
            "server_timer_unpause",
            "auto_save_pending",
            "start_sounds",
            "gui_start_global_fade",
            "set_can_send_dialog(1)",
            "void_return_this_4",
            "gui_set_global_unpauseable_state(0)",
            "internal",
            "clear_log_counters(0)",
        ]
    );
    assert!(!calls.contains(&"do_passive_selection(0.016667)"));
    assert_eq!(f.just_loaded, 0);
}

/// A saved game's leader gone (state 1): the player's creature is parked and unset.
#[test]
fn a_state_1_load_parks_the_player() {
    let mut h = host();
    let mut f = Fields { just_loaded: 1, player_id: 5, state: 1, ..Fields::default() };
    h.defaults.insert("creature_by_id", 0x40);
    h.defaults.insert("creature_id", 5);
    let mut g = Globals { load_screen: 1, ..Globals::default() };
    main_loop(&mut h, &mut f, &mut g);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "player_creature_vfunc_94(0)").expect("vfunc 0x94");
    assert_eq!(&calls[at..at + 3], ["player_creature_vfunc_94(0)", "creature_id(64)", "set_player_creature(2130706432)"]);
    assert_eq!(f.parked_player, 5);
}

#[test]
fn a_loading_module_ends_the_frame_early() {
    let mut h = host();
    h.load = LoadState { loading: 1, kind: 1, f38: 4, ..LoadState::default() };
    let mut f = Fields { f250: 1, f254: 2, ..Fields::default() };
    assert_eq!(run(&mut h, &mut f), 1);
    assert_eq!(f.just_loaded, 1);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "load_state").unwrap();
    assert_eq!(
        &calls[..at],
        ["area_transition_position", "active_pause_state", "set_snapshot_time(World)", "active_pause_state", "set_snapshot_time(Timestop)", "set_snapshot_time(Pause)"]
    );
    assert_eq!(
        &calls[at..],
        [
            "load_state",
            "capture_playback",
            "net_process_received_frames(1)",
            "net_update_status_loop",
            "load_state",
            "load_state",
            "snapshot_difference(World)",
            "process_input(0.016667)"
        ]
    );
    // Without at 4 nothing is processed; with only one of the two set the answer is 0.
    let mut h = host();
    h.load = LoadState { loading: 1, kind: 3, ..LoadState::default() };
    let mut f = Fields { f250: 1, ..Fields::default() };
    assert_eq!(run(&mut h, &mut f), 0);
    assert!(!h.calls().iter().any(|c| c.starts_with("process_input")));
}

#[test]
fn the_load_step_answers_its_two_requests() {
    let mut h = host();
    h.load = LoadState { loading: 1, kind: 1, f10: 1, f14: 1, ..LoadState::default() };
    let mut f = Fields { f264: 2, ..Fields::default() };
    load_step(&mut h, &mut f);
    assert_eq!(h.calls(), ["load_state", "load_step_return_zero", "set_load_state(1,1)"]);
    assert_eq!(h.load.f10, 0);
    let mut h = host();
    h.load = LoadState { loading: 1, kind: 1, f14: 1, ..LoadState::default() };
    load_step(&mut h, &mut f);
    assert_eq!(h.calls(), ["load_state", "load_step_void_return", "set_load_state(0,0)", "shut_down_to_main_menu"]);
    assert_eq!(f.f264, 0);
    // A saved state's module (kind 3) does not call void_return.
    let mut h = host();
    h.load = LoadState { loading: 1, kind: 3, f14: 1, ..LoadState::default() };
    load_step(&mut h, &mut f);
    assert_eq!(h.calls(), ["load_state", "set_load_state(0,0)"]);
}

#[test]
fn the_dt_is_the_snapshot_difference_over_a_million() {
    assert_eq!(dt_from_low(0x1_0000_0000 + 5), 5.0e-6_f32);
    assert_eq!(dt_from_low(-250_000), -0.25);
    assert_eq!(dt_from_full(0x1_0000_0000 + 5), (4294967301.0_f64 / 1e6) as f32);
    assert_eq!(dt_from_full(16667), 0.016667_f32);
}

/// GetPlayerCreature: one lookup per change of the id.
#[test]
fn the_player_creature_is_cached_by_id() {
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    let mut f = Fields { player_id: 9, ..Fields::default() };
    assert_eq!((get_player_creature(&mut h, &mut f), get_player_creature(&mut h, &mut f)), (0x40, 0x40));
    assert_eq!(h.log, ["creature_by_id(9)"]);
    f.player_id = 10;
    h.defaults.insert("creature_by_id", 0x50);
    assert_eq!(get_player_creature(&mut h, &mut f), 0x50);
}

/// The player's animation queue: the time of the animation playing is counted down; when it is out the
/// head is played, and the entries that are not found (-1) are skipped; a found one is started with
/// the anim base and its length becomes the wait.
#[test]
fn the_animation_queue_skips_what_is_not_found() {
    let mut h = host();
    h.script("creature_by_id", &[0x40]);
    h.queue = [
        Some(QueuedAnim { name: "a".into(), seconds: 1.0, looping: 0, number: 0 }),
        Some(QueuedAnim { name: "b".into(), seconds: 2.5, looping: 0, number: 0 }),
    ]
    .into();
    h.lengths.insert("b".into(), 1.5);
    let mut f = Fields { player_id: 5, ..Fields::default() };
    run(&mut h, &mut f);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "creature_by_id(5)").unwrap();
    assert_eq!(
        &calls[at..at + 9],
        [
            "creature_by_id(5)",
            "anim_queue_empty",
            "anim_queue_pop",
            "anim_play_named_length(a)",
            "anim_queue_empty",
            "anim_queue_pop",
            "anim_play_named_length(b)",
            "anim_queue_empty",
            "anim_base_play(\"b\", 1)"
        ]
    );
    assert_eq!(f.anim_left, 1.5);
    // Time left: counted down by dt, nothing played.
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    let mut f = Fields { player_id: 5, anim_left: 1.0, ..Fields::default() };
    run(&mut h, &mut f);
    assert_eq!(f.anim_left, 1.0 - 0.016667_f32);
    assert!(!h.calls().iter().any(|c| c.starts_with("anim_queue")));
    // An entry without a name plays by number: once, for the animation's length in seconds.
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    h.defaults.insert("animation_length_ms", 1500);
    h.queue = [Some(QueuedAnim { name: String::new(), seconds: 9.0, looping: 0, number: 7 })].into();
    let mut f = Fields { player_id: 5, ..Fields::default() };
    run(&mut h, &mut f);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "anim_name_for(7)").unwrap();
    assert_eq!(&calls[at..at + 5], ["anim_name_for(7)", "anim_play_named_length(anim7)", "anim_queue_empty", "anim_is_looping(7)", "creature_play_once(7)"]);
    assert_eq!(f.anim_left, 1.5);
    // The queue empty: the debug line counter restarts.
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    let mut g = Globals { debug_line: 4, ..Globals::default() };
    let mut f = Fields { player_id: 5, ..Fields::default() };
    main_loop(&mut h, &mut f, &mut g);
    assert_eq!(g.debug_line, 0);
}

/// The shutdown to the main menu: with set, the GUI's clear, the countdown out and
/// clear.
#[test]
fn the_shutdown_to_the_main_menu_runs_in_order() {
    let mut h = host();
    h.defaults.insert("server_exists", 1);
    let mut f = Fields { f1a8: 1, ..Fields::default() };
    run(&mut h, &mut f);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "internal").unwrap();
    assert_eq!(
        &calls[at..at + 9],
        [
            "internal",
            "internal",
            "internal",
            "destroy_server",
            "display_main_menu(0)",
            "gui_shut_down",
            "internal",
            "start_menu_music(1, 127, 2)",
            "gui_set_status(2, 1)"
        ]
    );
    assert_eq!((f.f1a8, f.f1ac, f.f1ec, f.shutdown_left), (0, 1, 1, 0.0));
    // With the countdown still running the GUI is asked for its panel instead.
    let mut h = host();
    let mut f = Fields { f1a8: 1, shutdown_left: 1.0, f1ac: 1, ..Fields::default() };
    run(&mut h, &mut f);
    assert!(h.calls().contains(&"internal") && !h.calls().contains(&"destroy_server"));
}

/// The slow frame timers: gets 0.25 (0x3e800000) when or is set
/// 1.0 otherwise.
#[test]
fn the_frame_timers_slow_down_with_the_flag() {
    assert_eq!((frame_timers_scale(true), frame_timers_scale(false)), (0.25, 1.0));
    let mut h = host();
    let mut f = Fields { f1b0: 1, ..Fields::default() };
    run(&mut h, &mut f);
    assert!(h.calls().contains(&"frame_timers(0.25)"));
}

#[test]
fn the_waiting_pause_and_the_toggle_request() {
    let mut h = host();
    let mut f = Fields { f390: 0.01, f398: 2, flags_37c: 4 | 1, f388: 3, ..Fields::default() };
    h.defaults.insert("paused_by_combat", 1);
    run(&mut h, &mut f);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "set_auto_paused(1, 1)").unwrap();
    assert_eq!(
        &calls[at..],
        ["set_auto_paused(1, 1)", "set_auto_paused(1, 2)", "paused_by_combat", "send_toggle_pause_request", "paused_by_combat", "internal"]
    );
    assert_eq!((f.f398, f.flags_37c), (0xff, 1));
    // A request byte is handed on and set back to -1.
    let mut h = host();
    let mut f = Fields { f3b8: 4, f3ac: 1, f3b0: 2, f3b4: 3, ..Fields::default() };
    run(&mut h, &mut f);
    assert_eq!(h.calls().last(), Some(&"internal"));
    assert_eq!(f.f3b8, 0xff);
}

/// The status summary: the countdown starts at 0.25 once nothing else is going on, runs down by dt and
/// shows the summary when it passes zero; anything going on resets it.
#[test]
fn the_status_summary_waits_a_quarter_second() {
    let mut h = host();
    h.defaults.insert("gui_pending_status_summary", 1);
    let mut f = Fields::default();
    run(&mut h, &mut f);
    assert_eq!(f.status_summary_left, 0.25);
    let mut h = host();
    h.defaults.insert("gui_pending_status_summary", 1);
    f.status_summary_left = 0.01;
    run(&mut h, &mut f);
    assert_eq!(f.status_summary_left, 0.0);
    assert!(h.calls().contains(&"gui_show_status_summary"));
    let mut h = host();
    h.defaults.insert("gui_pending_status_summary", 1);
    h.defaults.insert("gui_is_global_fading", 1);
    f.status_summary_left = 0.1;
    run(&mut h, &mut f);
    assert_eq!(f.status_summary_left, 0.0);
}

#[test]
fn a_countdown_that_reaches_exactly_zero_fires() {
    let dt = dt_from_low(16667);
    let mut h = host();
    h.defaults.insert("gui_pending_status_summary", 1);
    let mut f = Fields { status_summary_left: dt, ..Fields::default() };
    run(&mut h, &mut f);
    assert!(h.calls().contains(&"gui_show_status_summary"));
    // The mouse hide counts down by the pause timer's dt (20,000 us here).
    let mut h = host();
    let mut f = Fields { mouse_hide_left: dt_from_full(20000), ..Fields::default() };
    run(&mut h, &mut f);
    assert!(h.calls().contains(&"show_mouse(0)"));
    assert_eq!(f.mouse_hide_left, 0.0);
    let mut h = host();
    let mut f = Fields { f390: dt, f398: 2, ..Fields::default() };
    run(&mut h, &mut f);
    assert!(h.calls().contains(&"set_auto_paused(1, 2)"));
}

#[test]
fn a_nan_goes_where_expected_flags_send_it() {
    let nan = f32::from_bits(0x7fc0_0000);
    let mut h = host();
    let mut f = Fields { f1a8: 1, shutdown_left: nan, ..Fields::default() };
    run(&mut h, &mut f);
    assert!(h.calls().contains(&"destroy_server") && !h.calls().contains(&"internal"));
    let mut h = host();
    let mut f = Fields { f390: nan, f38c: 1.0, ..Fields::default() };
    run(&mut h, &mut f);
    assert_eq!(f.f38c, 1.0 - dt_from_low(16667));
    assert!(f.f390.is_nan());
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    h.queue = [Some(QueuedAnim { name: "a".into(), seconds: 1.0, looping: 0, number: 0 })].into();
    let mut f = Fields { player_id: 5, anim_left: nan, ..Fields::default() };
    run(&mut h, &mut f);
    assert!(f.anim_left.is_nan() && h.queue.len() == 1);
}

/// The wait loses the frame's milliseconds truncated:
/// 16.667 ms takes 16, not 17.
#[test]
fn the_wait_loses_the_milliseconds_truncated() {
    let mut h = host();
    let mut f = Fields { f3e0: 100, ..Fields::default() };
    run(&mut h, &mut f);
    assert_eq!(f.f3e0, 84);
    assert_eq!((fistp_chop(-0.9), fistp_chop(f64::NAN), fistp_chop(1e300)), (0, i64::MIN, i64::MIN));
}

/// The step times multiply by the qword at, which is the f32 0.001 widened (0.0010000000474974513): 10 ms of
/// the clock is 0.010000000707805157 as the engine stores it, where the double 0.001 would give 0.009999999776482582.
#[test]
fn the_step_times_use_the_f32_thousandth() {
    assert_eq!(f64::from(0.001f32), 0.0010000000474974513);
    assert_eq!(step_ms(0, 10).to_bits(), 0.010000000707805157f32.to_bits());
    assert_ne!(step_ms(0, 10), (10.0 * 0.001f64) as f32);
    assert_eq!(step_ms(0, 12_345), (12_345.0 * 0.0010000000474974513f64) as f32);
}

/// The queue's loop takes a null entry as the engine does (RemoveHead's 0: the length stays, the loop goes on, and a
/// null last entry plays nothing and prints nothing); the debug line names an unnamed entry by the name the first
/// entry's number looked up (local_3c), without a second lookup.
#[test]
fn the_queue_passes_null_entries_and_names_from_the_first_lookup() {
    let a = |name: &str, number: u16| Some(QueuedAnim { name: name.into(), seconds: 3.0, looping: 1, number });
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    h.queue = [a("x", 0), None].into();
    let mut g = Globals { anim_debug: 1, ..Globals::default() };
    let mut f = Fields { player_id: 5, ..Fields::default() };
    main_loop(&mut h, &mut f, &mut g);
    assert!(!h.log.iter().any(|c| c.starts_with("post_debug_string")));
    assert_eq!(g.debug_line, 0);
    // An unnamed first entry not found, then an unnamed one found: the debug line names the first's lookup.
    let mut h = host();
    h.defaults.insert("creature_by_id", 0x40);
    h.lengths.insert(String::new(), 2.0);
    h.queue = [a("", 7), a("", 9)].into();
    let mut g = Globals { anim_debug: 1, ..Globals::default() };
    let mut f = Fields { player_id: 5, ..Fields::default() };
    main_loop(&mut h, &mut f, &mut g);
    let calls = h.calls();
    let at = calls.iter().position(|c| *c == "anim_name_for(7)").unwrap();
    assert_eq!(
        &calls[at..at + 7],
        [
            "anim_name_for(7)",
            "anim_play_named_length(anim7)",
            "anim_queue_empty",
            "anim_queue_pop",
            "anim_play_named_length()",
            "anim_queue_empty",
            "post_debug_string(0, \"Playing next anim in queue: anim7\")"
        ]
    );
    assert!(!calls.contains(&"anim_name_for(9)"));
}
