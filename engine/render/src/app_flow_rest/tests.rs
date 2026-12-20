use super::*;

/// One host for every trait here: logs each call as text, answers from its fields.
#[derive(Default)]
pub struct Log {
    pub calls: Vec<String>,
    pub server_player: u32,
    pub client_of: u32,
    pub app_manager: bool,
    pub client: bool,
    pub server: bool,
    pub player: u32,
    pub movies: u32,
    pub module: u32,
    pub area: u32,
    pub scene: u32,
    pub busy: u32,
    pub room: i32,
    pub record: Option<RoomInfo>,
    pub camera: u32,
    pub drive: u32,
    pub fields: PlayerCreature,
    pub new_control: u32,
    pub debug: bool,
    pub speaker: u32,
    pub playing: u32,
    pub voice: u32,
}

impl PlayerTest for Log {
    fn server_player_creature_id(&mut self) -> u32 {
        self.calls.push("player id".into());
        self.server_player
    }
    fn server_to_client_object_id(&mut self, id: u32) -> u32 {
        self.calls.push(format!("to client {id:#x}"));
        self.client_of
    }
}

impl Timers for Log {
    fn app_manager(&self) -> bool {
        self.app_manager
    }
    fn client_app(&self) -> bool {
        self.client
    }
    fn server_app(&self) -> bool {
        self.server
    }
    fn set_timer(&mut self, timer: Timer, dt: f32) {
        self.calls.push(format!("{timer:?} {:#x}", dt.to_bits()));
    }
}

impl WeaponSwap for Log {
    fn player_creature(&mut self) -> u32 {
        self.calls.push("player creature".into());
        self.player
    }
    fn swap_weapons(&mut self, creature: u32, a: u32, b: u32) {
        self.calls.push(format!("swap {creature:#x} {a} {b}"));
    }
}

impl QuickSave for Log {
    fn save_request(&mut self, number: u32, name: &[u8], other: &[u8]) {
        self.calls.push(format!("save {number} {} {}", String::from_utf8_lossy(name), String::from_utf8_lossy(other)));
    }
}

impl MoviesRestart for Log {
    fn movies_to_play(&mut self) -> u32 {
        self.calls.push("count".into());
        self.movies
    }
    fn hide_mouse(&mut self, kind: u32) {
        self.calls.push(format!("hide mouse {kind}"));
    }
    fn show_mouse(&mut self, kind: u32) {
        self.calls.push(format!("show mouse {kind}"));
    }
    fn change_resolution_for_movie(&mut self) {
        self.calls.push("movie resolution".into());
    }
    fn restart_movies_async(&mut self) {
        self.calls.push("restart".into());
    }
    fn wait_for_movie(&mut self, arg: u32) {
        self.calls.push(format!("wait {arg}"));
    }
    fn restore_resolution(&mut self) {
        self.calls.push("restore resolution".into());
    }
    fn hide_fade_panel(&mut self) {
        self.calls.push("hide fade".into());
    }
}

impl RoomUpdate for Log {
    fn client_module(&mut self) -> u32 {
        self.module
    }
    fn module_area(&mut self, _: u32) -> u32 {
        self.area
    }
    fn area_scene(&mut self, _: u32) -> u32 {
        self.scene
    }
    fn scene_busy(&mut self, scene: u32) -> u32 {
        self.calls.push(format!("busy {scene:#x}"));
        self.busy
    }
    fn room_index(&mut self, area: u32, param: u32, zero: u32) -> i32 {
        self.calls.push(format!("room {area:#x} {param} {zero}"));
        self.room
    }
    fn room_record(&mut self, _: u32, index: i32) -> Option<RoomInfo> {
        self.calls.push(format!("record {index}"));
        self.record
    }
    fn in_game_gui(&mut self) {
        self.calls.push("gui".into());
    }
    fn scene_set_room(&mut self, scene: u32, room: u32) {
        self.calls.push(format!("scene room {scene:#x} {room}"));
    }
    fn set_desired_environment(&mut self, environment: u32) {
        self.calls.push(format!("environment {environment}"));
    }
    fn set_desired_ambient_scale(&mut self, scale: f32) {
        self.calls.push(format!("scale {:#x}", scale.to_bits()));
    }
}

impl Attach for Log {
    fn player_creature(&mut self) -> u32 {
        self.calls.push("player creature".into());
        self.player
    }
    fn client_module(&mut self) -> u32 {
        self.module
    }
    fn module_area(&mut self, _: u32) -> u32 {
        self.area
    }
    fn area_scene(&mut self, _: u32) -> u32 {
        self.scene
    }
    fn module_camera(&mut self, _: u32) -> u32 {
        self.camera
    }
    fn creature_attach(&mut self, creature: u32, scene: u32) {
        self.calls.push(format!("attach {creature:#x} {scene:#x}"));
    }
    fn drive_mode(&mut self) -> u32 {
        self.drive
    }
    fn set_camera_follow(&mut self, module: u32, id: u32, on: u32) {
        self.calls.push(format!("follow {module:#x} {id:#x} {on}"));
    }
    fn control_set_creature(&mut self, control: u32, id: u32) {
        self.calls.push(format!("control creature {control:#x} {id:#x}"));
    }
    fn control_set_camera(&mut self, control: u32, camera: u32) {
        self.calls.push(format!("control camera {control:#x} {camera:#x}"));
    }
    fn new_control(&mut self, id: u32, camera: u32) -> u32 {
        self.calls.push(format!("new control {id:#x} {camera:#x}"));
        self.new_control
    }
    fn creature_fields(&mut self, _: u32) -> PlayerCreature {
        self.fields.clone()
    }
    fn set_creature_flags(&mut self, creature: u32) {
        self.calls.push(format!("flags {creature:#x}"));
    }
}

impl DialogueSoundHost for Log {
    fn debug_byte(&mut self) -> bool {
        self.debug
    }
    fn probe_file_playing(&mut self, source: u32) {
        self.calls.push(format!("file playing {source:#x}"));
    }
    fn probe_sound_engine(&mut self) {
        self.calls.push("probe".into());
    }
    fn speaker_creature(&mut self, id: u32) -> u32 {
        self.calls.push(format!("speaker {id:#x}"));
        self.speaker
    }
    fn is_playing(&mut self, source: u32) -> u32 {
        self.calls.push(format!("is playing {source:#x}"));
        self.playing
    }
    fn stop(&mut self, source: u32, arg: u32) {
        self.calls.push(format!("stop {source:#x} {arg}"));
    }
    fn creature_voice(&mut self, creature: u32) -> u32 {
        self.calls.push(format!("voice {creature:#x}"));
        self.voice
    }
    fn stop_voice(&mut self, voice: u32) {
        self.calls.push(format!("stop voice {voice:#x}"));
    }
}

#[test]
fn is_player_creature_compares_the_ids() {
    // : a null pointer answers false before anything else; : a set player id (not 0x7f000000) is compared with +4.
    let mut l = Log::default();
    assert!(!is_player_creature(0x7f00_0000, None, &mut l));
    assert!(is_player_creature(0x44, Some(0x44), &mut l));
    assert!(!is_player_creature(0x44, Some(0x45), &mut l));
    assert!(l.calls.is_empty());
    // : with the id unset the server's player creature id is mapped to the client's and compared.
    l.server_player = 0x99;
    l.client_of = 0x1234;
    assert!(is_player_creature(0x7f00_0000, Some(0x1234), &mut l));
    assert!(!is_player_creature(0x7f00_0000, Some(0x1235), &mut l));
    assert_eq!(l.calls[..2], ["player id", "to client 0x99"]);
}

#[test]
fn the_timers_follow_the_two_apps() {
    let dt = 0.5f32;
    let mut l = Log::default();
    update_timers(dt, &mut l);
    assert!(l.calls.is_empty());
    l.app_manager = true;
    update_timers(dt, &mut l);
    assert!(l.calls.is_empty());
    l.client = true;
    update_timers(dt, &mut l);
    let bits = dt.to_bits();
    assert_eq!(l.calls, [format!("ClientWorld {bits:#x}"), format!("ClientPause {bits:#x}"), format!("ClientAnimation {bits:#x}")]);
    l.calls.clear();
    l.client = false;
    l.server = true;
    update_timers(dt, &mut l);
    assert_eq!(l.calls, [format!("ServerWorld {bits:#x}"), format!("ServerPause {bits:#x}")]);
    // fld dword / fstp dword: a signalling NaN goes through quiet.
    l.calls.clear();
    update_timers(f32::from_bits(0x7f80_0001), &mut l);
    assert_eq!(l.calls[0], "ServerWorld 0x7fc00001");
}

#[test]
fn the_weapon_swap_key_needs_a_player() {
    let mut l = Log::default();
    weapon_swap_key(&mut l);
    assert_eq!(l.calls, ["player creature"]);
    l.calls.clear();
    l.player = 0xabc;
    weapon_swap_key(&mut l);
    assert_eq!(l.calls, ["player creature", "swap 0xabc 0 0"]);
}

#[test]
fn the_quick_save_asks_for_the_quicksave_slot_twice() {
    let mut l = Log::default();
    quick_save(&mut l);
    assert_eq!(l.calls, ["save 0 QUICKSAVE QUICKSAVE"]);
}

#[test]
fn the_movies_restart_in_order() {
    let mut l = Log::default();
    restart_movies_if_necessary(0, &mut l);
    assert!(l.calls.is_empty());
    restart_movies_if_necessary(7, &mut l);
    assert_eq!(l.calls, ["count"]);
    l.calls.clear();
    l.movies = 2;
    restart_movies_if_necessary(7, &mut l);
    assert_eq!(l.calls, ["count", "hide mouse 8", "movie resolution", "restart", "wait 1", "restore resolution", "show mouse 8", "hide fade"]);
}

#[test]
fn the_room_update_stops_at_each_missing_piece() {
    let info = RoomInfo { scene_room: 9, environment: 4, ambient_scale: 0.25 };
    let mut l = Log { module: 1, area: 2, scene: 3, room: 5, record: Some(info), ..Default::default() };
    update_room(77, &mut l);
    let scale = format!("scale {:#x}", 0.25f32.to_bits());
    assert_eq!(l.calls, ["busy 0x3", "room 0x2 77 0", "record 5", "scene room 0x3 9", "environment 4", scale.as_str()]);
    for mut l in [Log { module: 0, ..Default::default() }, Log { module: 1, area: 0, ..Default::default() }, Log { module: 1, area: 2, scene: 0, ..Default::default() }] {
        update_room(77, &mut l);
        assert!(l.calls.is_empty());
    }
    let mut l = Log { module: 1, area: 2, scene: 3, busy: 1, ..Default::default() };
    update_room(77, &mut l);
    assert_eq!(l.calls, ["busy 0x3"]);
    let mut l = Log { module: 1, area: 2, scene: 3, room: -1, ..Default::default() };
    update_room(77, &mut l);
    assert_eq!(l.calls, ["busy 0x3", "room 0x2 77 0", "record -1", "gui"]);
}

#[test]
fn the_player_is_attached_and_followed() {
    let fields = PlayerCreature { id: 0x77, f328: 5, f32c: 0, f330: 0 };
    // : the follow-camera path without the drive mode; : a control object exists, so it is retargeted.
    let mut l = Log { player: 0x10, module: 0x20, area: 0x30, scene: 0x40, camera: 0x50, fields: fields.clone(), ..Default::default() };
    assert_eq!(attach_player_game_object_to_area(0x60, &mut l), 0x60);
    assert_eq!(l.calls, ["player creature", "attach 0x10 0x40", "follow 0x20 0x77 1", "control creature 0x60 0x77", "control camera 0x60 0x50"]);
    // The drive mode flags the creature when its is set; without a control object one is made.
    let mut l = Log { player: 0x10, module: 0x20, drive: 1, camera: 0x50, new_control: 0x99, fields: fields.clone(), ..Default::default() };
    assert_eq!(attach_player_game_object_to_area(0, &mut l), 0x99);
    assert_eq!(l.calls, ["player creature", "attach 0x10 0x0", "flags 0x10", "new control 0x77 0x50"]);
    let mut l = Log { player: 0x10, drive: 1, fields: PlayerCreature { f328: 0, ..fields }, ..Default::default() };
    attach_player_game_object_to_area(0, &mut l);
    assert!(!l.calls.iter().any(|c| c.starts_with("flags")));
    // : no player creature, nothing happens.
    let mut l = Log::default();
    assert_eq!(attach_player_game_object_to_area(0x60, &mut l), 0x60);
    assert_eq!(l.calls, ["player creature"]);
}

#[test]
fn the_dialogue_sound_starts_once_and_then_asks_the_source() {
    // clear: the debug probe (with a source: its file first) and the flag set, answering 1.
    let mut g = DialogueSound { started: 0, source: 0, speaker: 5 };
    let mut l = Log { debug: true, ..Default::default() };
    assert_eq!(dialogue_sound_playing(&mut g, &mut l), 1);
    assert_eq!(g.started, 1);
    assert_eq!(l.calls, ["probe"]);
    let mut g = DialogueSound { started: 0, source: 0x66, speaker: 5 };
    let mut l = Log { debug: true, ..Default::default() };
    dialogue_sound_playing(&mut g, &mut l);
    assert_eq!(l.calls, ["file playing 0x66", "probe"]);
    let mut g = DialogueSound { started: 0, source: 0x66, speaker: 5 };
    let mut l = Log::default();
    assert_eq!(dialogue_sound_playing(&mut g, &mut l), 1);
    assert!(l.calls.is_empty());
    // : started; the speaker's creature, a source, then IsPlaying's answer; either missing gives 0.
    let mut g = DialogueSound { started: 1, source: 0x66, speaker: 5 };
    let mut l = Log { speaker: 0x88, playing: 3, ..Default::default() };
    assert_eq!(dialogue_sound_playing(&mut g, &mut l), 3);
    assert_eq!(l.calls, ["speaker 0x5", "is playing 0x66"]);
    let mut l = Log { speaker: 0, playing: 3, ..Default::default() };
    assert_eq!(dialogue_sound_playing(&mut g, &mut l), 0);
    g.source = 0;
    let mut l = Log { speaker: 0x88, playing: 3, ..Default::default() };
    assert_eq!(dialogue_sound_playing(&mut g, &mut l), 0);
    // The debug probe sits between the creature test and IsPlaying.
    g.source = 0x66;
    let mut l = Log { speaker: 0x88, playing: 1, debug: true, ..Default::default() };
    dialogue_sound_playing(&mut g, &mut l);
    assert_eq!(l.calls, ["speaker 0x5", "file playing 0x66", "probe", "is playing 0x66"]);
}

#[test]
fn the_dialogue_sound_stops_voice_then_source() {
    // the voice is called twice when there is one, the source's Stop(0).
    let g = DialogueSound { started: 1, source: 0x66, speaker: 5 };
    let mut l = Log { speaker: 0x88, voice: 0x99, ..Default::default() };
    dialogue_sound_stop(&g, &mut l);
    assert_eq!(l.calls, ["speaker 0x5", "voice 0x88", "voice 0x88", "stop voice 0x99", "stop 0x66 0"]);
    let mut l = Log { speaker: 0x88, voice: 0, ..Default::default() };
    dialogue_sound_stop(&DialogueSound { source: 0, ..g }, &mut l);
    assert_eq!(l.calls, ["speaker 0x5", "voice 0x88"]);
    let mut l = Log::default();
    dialogue_sound_stop(&g, &mut l);
    assert_eq!(l.calls, ["speaker 0x5"]);
}

/// The host of the second group: the start-up, the load screen, the death sequence, the pazaak finish and the quit box.
#[derive(Default)]
pub struct Log2 {
    pub calls: Vec<String>,
    pub engine: bool,
    pub panel: u32,
    pub cached: bool,
    pub timer: u32,
    pub removed: u32,
    pub clear: [f32; 4],
    pub rules: bool,
    pub rows: i32,
    pub walk: Vec<i32>,
    pub movie: u32,
    pub creature: u32,
    pub module: u32,
    pub camera: u32,
    pub gold: u32,
    pub script_host: bool,
    pub gui: u32,
    pub busy: u32,
    pub player: u32,
    pub f138: u32,
    pub minigame: u32,
}

impl StartUp for Log2 {
    fn new_load_screen(&mut self, manager: u32) -> u32 {
        self.calls.push(format!("new load screen {manager:#x}"));
        self.panel
    }
    fn rules_exist(&mut self) -> bool {
        self.rules
    }
    fn new_rules(&mut self) {
        self.calls.push("new rules".into());
        self.rules = true;
    }
    fn surface_rows(&mut self) -> i32 {
        self.rows
    }
    fn surface_walk(&mut self, row: u8) -> i32 {
        self.calls.push(format!("walk {row}"));
        self.walk[usize::from(row)]
    }
    fn gui_start_up(&mut self) {
        self.calls.push("gui start".into());
    }
    fn set_event_descriptions(&mut self) {
        self.calls.push("events".into());
    }
    fn is_movie_playing(&mut self) -> u32 {
        self.movie
    }
    fn set_global_unpauseable_state(&mut self, state: u32) {
        self.calls.push(format!("unpauseable {state}"));
    }
    fn clear_input_events(&mut self) {
        self.calls.push("clear events".into());
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.calls.push(format!("state {state} {flag}"));
    }
}

impl LoadScreenHost for Log2 {
    fn sound_engine(&mut self) -> bool {
        self.engine
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.calls.push(format!("state {state} {flag}"));
    }
    fn new_load_screen(&mut self, manager: u32) -> u32 {
        self.calls.push(format!("new load screen {manager:#x}"));
        self.panel
    }
    fn set_image(&mut self, panel: u32, resref: &[u8]) {
        self.calls.push(format!("image {panel:#x} {}", String::from_utf8_lossy(resref)));
    }
    fn set_label(&mut self, panel: u32, strref: u32) {
        self.calls.push(format!("label {panel:#x} {strref:#x}"));
    }
    fn is_cached(&mut self, _: u32, _: u32) -> bool {
        self.cached
    }
    fn low_res_timer(&mut self) -> u32 {
        self.timer
    }
    fn start_global_fade(&mut self, gui: u32, kind: u32, duration: f32, delay: f32, colour: [f32; 3]) {
        self.calls.push(format!("fade {gui:#x} {kind} {:#x} {:#x} {colour:?}", duration.to_bits(), delay.to_bits()));
    }
    fn add_panel(&mut self, manager: u32, panel: u32, a: u32, b: u32) {
        self.calls.push(format!("add panel {manager:#x} {panel:#x} {a} {b}"));
    }
    fn input_active(&mut self, active: u32, clear: u32) {
        self.calls.push(format!("input {active} {clear}"));
    }
    fn hide_mouse(&mut self, kind: u32) {
        self.calls.push(format!("hide mouse {kind}"));
    }
    fn show_mouse(&mut self, kind: u32) {
        self.calls.push(format!("show mouse {kind}"));
    }
    fn start_load_music(&mut self) {
        self.calls.push("load music".into());
    }
    fn pop_modal_panel(&mut self, manager: u32) {
        self.calls.push(format!("pop modal {manager:#x}"));
    }
    fn remove_panel(&mut self, _: u32, panel: u32) -> u32 {
        self.calls.push(format!("remove panel {panel:#x}"));
        self.removed
    }
    fn add_hint_to_message_buffer(&mut self, panel: u32) {
        self.calls.push(format!("hint {panel:#x}"));
    }
    fn progress_reset(&mut self, panel: u32) {
        self.calls.push(format!("progress {panel:#x}"));
    }
    fn clear_background(&mut self, panel: u32) {
        self.calls.push(format!("background {panel:#x}"));
    }
    fn get_clear_color(&mut self) -> [f32; 4] {
        self.calls.push("get clear".into());
        self.clear
    }
    fn set_clear_color(&mut self, color: [f32; 4]) {
        self.calls.push(format!("set clear {:?}", color.map(f32::to_bits)));
    }
    fn update_screen(&mut self, dt: f32, a: u32, b: u32) {
        self.calls.push(format!("update screen {:#x} {a} {b}", dt.to_bits()));
    }
}

impl DeathHost for Log2 {
    fn death_state(&mut self, arg: u32) {
        self.calls.push(format!("death state {arg}"));
    }
    fn gui_manager_reset(&mut self, manager: u32) {
        self.calls.push(format!("manager reset {manager:#x}"));
    }
    fn gui_death_start(&mut self, gui: u32) {
        self.calls.push(format!("gui death {gui:#x}"));
    }
    fn creature_by_id(&mut self, id: u32) -> u32 {
        self.calls.push(format!("creature {id:#x}"));
        self.creature
    }
    fn client_module(&mut self) -> u32 {
        self.module
    }
    fn module_camera(&mut self, _: u32) -> u32 {
        self.camera
    }
    fn new_camera_death(&mut self, creature: u32, camera: u32) -> u32 {
        self.calls.push(format!("new death camera {creature:#x} {camera:#x}"));
        0x5000
    }
    fn camera_install(&mut self, camera: u32, object: u32) {
        self.calls.push(format!("install {camera:#x} {object:#x}"));
    }
    fn start_global_fade(&mut self, gui: u32, kind: u32, duration: f32, delay: f32, colour: [f32; 3]) {
        self.calls.push(format!("fade {gui:#x} {kind} {:#x} {:#x} {colour:?}", duration.to_bits(), delay.to_bits()));
    }
}

impl PazaakHost for Log2 {
    fn set_input_class(&mut self, a: u32, b: u32) {
        self.calls.push(format!("input class {a} {b}"));
    }
    fn player_character_id(&mut self) -> u32 {
        self.calls.push("player character".into());
        0x11
    }
    fn client_to_server_id(&mut self, id: u32) -> u32 {
        self.calls.push(format!("to server {id:#x}"));
        0x22
    }
    fn server_creature(&mut self, id: u32) -> u32 {
        self.calls.push(format!("server creature {id:#x}"));
        self.creature
    }
    fn gold(&mut self, _: u32) -> u32 {
        self.calls.push("gold".into());
        self.gold
    }
    fn set_gold(&mut self, _: u32, gold: u32) {
        self.calls.push(format!("set gold {gold}"));
    }
    fn show_credits_change(&mut self, change: u32) {
        self.calls.push(format!("credits {}", change as i32));
    }
    fn rematch(&mut self, handle: u32, end_script: &[u8], argument: u32) {
        self.calls.push(format!("rematch {handle:#x} {} {argument}", String::from_utf8_lossy(end_script)));
    }
    fn script_host(&mut self) -> bool {
        self.script_host
    }
    fn run_end_script(&mut self, name: &[u8], object: u32, extra: u32) {
        self.calls.push(format!("script {} {object:#x} {extra}", String::from_utf8_lossy(name)));
    }
    fn play_gui_sound(&mut self, manager: u32, sound: u32) {
        self.calls.push(format!("gui sound {manager:#x} {sound}"));
    }
    fn sound_state(&mut self, state: u32, flag: u32) {
        self.calls.push(format!("state {state} {flag}"));
    }
}

impl QuitHost for Log2 {
    fn client_app(&mut self) -> bool {
        self.module != 99
    }
    fn in_game_gui(&mut self) -> u32 {
        self.calls.push("gui".into());
        self.gui
    }
    fn gui_busy(&mut self, _: u32) -> u32 {
        self.busy
    }
    fn void_return(&mut self) {
        self.calls.push("void".into());
    }
    fn player_creature(&mut self) -> u32 {
        self.calls.push("player".into());
        self.player
    }
    fn creature_f138(&mut self, _: u32) -> u32 {
        self.f138
    }
    fn client_module(&mut self) -> u32 {
        self.module
    }
    fn set_camera_restored(&mut self) {
        self.calls.push("camera flag".into());
    }
    fn restore_camera(&mut self, module: u32) {
        self.calls.push(format!("restore camera {module:#x}"));
    }
    fn set_input_class(&mut self, a: u32, b: u32) {
        self.calls.push(format!("input class {a} {b}"));
    }
    fn set_paused_by_combat(&mut self, a: u32, b: u32, c: u32) {
        self.calls.push(format!("paused by combat {a} {b} {c}"));
    }
    fn set_auto_paused(&mut self, a: u32, b: u32) {
        self.calls.push(format!("auto paused {a} {b}"));
    }
    fn minigame(&mut self, _: u32) -> u32 {
        self.minigame
    }
    fn show_mouse(&mut self, kind: u32) {
        self.calls.push(format!("show mouse {kind}"));
    }
    fn message_box(&mut self, _: u32) -> u32 {
        0xb0
    }
    fn set_allow_cancel(&mut self, message_box: u32, allow: u32) {
        self.calls.push(format!("allow cancel {message_box:#x} {allow}"));
    }
    fn set_box_text(&mut self, message_box: u32, strref: u32) {
        self.calls.push(format!("text {message_box:#x} {strref:#x}"));
    }
    fn add_panel(&mut self, panel: u32, a: u32, b: u32) {
        self.calls.push(format!("add panel {panel:#x} {a} {b}"));
    }
    fn set_callback(&mut self, message_box: u32, target: u32, function: u32, argument: u32) {
        self.calls.push(format!("callback {message_box:#x} {target:#x} {function:#x} {argument}"));
    }
    fn input_set_active(&mut self, active: u32) {
        self.calls.push(format!("input active {active}"));
    }
    fn client_stage_helper(&mut self) {
        self.calls.push("7402f0".into());
    }
    fn client_set_input_class(&mut self, a: u32, b: u32) {
        self.calls.push(format!("client input class {a} {b}"));
    }
}

#[test]
fn the_start_up_step_builds_the_walk_mask() {
    // the load screen, the rules, the row loop (a byte counter, the row count re-read each pass).
    let mut f = StartFields { gui_manager: 0x10, load_screen: 0, walk_mask: 0x100, started: 0 };
    let mut l = Log2 { panel: 0x77, rules: false, rows: 3, walk: vec![1, 0, 1], ..Default::default() };
    assert_eq!(start_up(&mut f, &mut l), 1);
    assert_eq!(f.load_screen, 0x77);
    assert_eq!(f.walk_mask, 0x105);
    assert_eq!(f.started, 1);
    assert_eq!(l.calls, ["new load screen 0x10", "new rules", "walk 0", "walk 1", "walk 2", "gui start", "events"]);
    // The panel and the rules there already are left alone; a movie playing holds the unpauseable state, clears the events
    // and picks the sound state 3.
    let mut f = StartFields { gui_manager: 0x10, load_screen: 0x55, walk_mask: 0, started: 0 };
    let mut l = Log2 { rules: true, rows: 0, movie: 1, ..Default::default() };
    start_up(&mut f, &mut l);
    assert_eq!(f.load_screen, 0x55);
    assert_eq!(l.calls, ["gui start", "events", "unpauseable 1", "clear events", "state 3 0"]);
    // A value shifts by the row's low five bits (shl by cl): row 33 of a long table shifts by 1.
    let mut f = StartFields { gui_manager: 0, load_screen: 1, walk_mask: 0, started: 0 };
    let mut l = Log2 { rules: true, rows: 34, walk: vec![0; 34], ..Default::default() };
    l.walk[33] = 3;
    start_up(&mut f, &mut l);
    assert_eq!(f.walk_mask, 6);
}

#[test]
fn the_load_screen_shows_in_order() {
    let base = LoadFields { in_game_gui: 0x40, gui_manager: 0x50, load_screen: 0, picture: b"Load_Peragus".to_vec(), picture_set: 1, music_name: b"mus_load".to_vec(), hint_timer: 0 };
    let mut f = base.clone();
    let mut l = Log2 { engine: true, panel: 0x60, timer: 1234, ..Default::default() };
    show_load_screen(&mut f, &mut l, 1, 1, 0);
    assert_eq!(
        l.calls,
        [
            "state 4 0",
            "new load screen 0x50",
            "image 0x60 load_peragus",
            "label 0x60 0xa5fd",
            "fade 0x40 0 0x0 0x0 [0.0, 0.0, 0.0]",
            "add panel 0x50 0x60 1 1",
            "input 0 0",
            "hide mouse 2",
            "load music"
        ]
    );
    assert_eq!(f.hint_timer, 1234);
    assert_eq!(f.load_screen, 0x60);
    // Saving: state 3, the label 0xa620, no music; the panel the manager holds is not added again.
    let mut f = LoadFields { load_screen: 0x60, ..base.clone() };
    let mut l = Log2 { engine: true, cached: true, ..Default::default() };
    show_load_screen(&mut f, &mut l, 0, 0, 1);
    assert_eq!(l.calls, ["state 3 0", "image 0x60 load_peragus", "label 0x60 0xa620", "input 0 0", "hide mouse 2"]);
    // No picture, or no name: nothing but the sound state.
    for mut f in [LoadFields { picture_set: 0, ..base.clone() }, LoadFields { picture: Vec::new(), ..base.clone() }, LoadFields { picture: vec![0, 1], ..base.clone() }] {
        let mut l = Log2 { engine: true, ..Default::default() };
        show_load_screen(&mut f, &mut l, 1, 1, 0);
        assert_eq!(l.calls, ["state 4 0"]);
    }
    // No music name: the state is left; no engine: no state at all.
    let mut f = LoadFields { music_name: Vec::new(), picture_set: 0, ..base.clone() };
    let mut l = Log2 { engine: true, ..Default::default() };
    show_load_screen(&mut f, &mut l, 1, 1, 0);
    assert!(l.calls.is_empty());
    // The fade needs the in-game GUI; the manager's absence skips the cache test and the panel.
    let mut f = LoadFields { in_game_gui: 0, gui_manager: 0, load_screen: 0x60, ..base };
    let mut l = Log2::default();
    show_load_screen(&mut f, &mut l, 1, 0, 0);
    assert_eq!(l.calls, ["image 0x60 load_peragus", "label 0x60 0xa5fd", "input 0 0", "hide mouse 2"]);
}

#[test]
fn the_load_screen_hides_in_order() {
    let f = LoadFields { in_game_gui: 0x40, gui_manager: 0x50, load_screen: 0x60, ..Default::default() };
    let mut l = Log2 { removed: 1, clear: [0.25, 0.5, 0.75, 1.0], ..Default::default() };
    hide_load_screen(&f, &mut l, 1, 1);
    assert_eq!(l.calls, ["show mouse 2", "fade 0x40 0 0x0 0x0 [0.0, 0.0, 0.0]", "pop modal 0x50", "remove panel 0x60", "hint 0x60", "progress 0x60", "background 0x60", "input 1 0"]);
    let mut l = Log2 { removed: 0, clear: [0.25, 0.5, 0.75, 1.0], ..Default::default() };
    hide_load_screen(&f, &mut l, 0, 1);
    let black = format!("set clear {:?}", [0.0f32, 0.0, 0.0, 1.0].map(f32::to_bits));
    let back = format!("set clear {:?}", [0.25f32, 0.5, 0.75, 1.0].map(f32::to_bits));
    assert_eq!(l.calls, ["show mouse 2", "pop modal 0x50", "remove panel 0x60", "progress 0x60", "background 0x60", "input 1 0", "get clear", black.as_str(), "update screen 0x3d088889 0 0", back.as_str()]);
    let mut l = Log2::default();
    hide_load_screen(&f, &mut l, 0, 0);
    assert_eq!(l.calls.len(), 6);
    // No panel or no manager: only the mouse.
    for f in [LoadFields { load_screen: 0, ..f.clone() }, LoadFields { gui_manager: 0, ..f.clone() }] {
        let mut l = Log2::default();
        hide_load_screen(&f, &mut l, 1, 1);
        assert_eq!(l.calls, ["show mouse 2"]);
    }
}

#[test]
fn the_death_sequence_makes_the_camera_and_the_twelve_second_fade() {
    let f = DeathFields { gui_manager: 0x10, in_game_gui: 0x20, creature_id: 0x30 };
    let fade = format!("fade 0x20 0 {:#x} {:#x} [0.0, 0.0, 0.0]", 12.0f32.to_bits(), 1.0f32.to_bits());
    let mut l = Log2 { creature: 0x88, module: 0x99, camera: 0xaa, ..Default::default() };
    death_sequence(&f, &mut l);
    assert_eq!(l.calls, ["death state 1", "manager reset 0x10", "gui death 0x20", "creature 0x30", "new death camera 0x88 0xaa", "install 0xaa 0x5000", fade.as_str()]);
    // Each of the creature, the module and its camera missing leaves the fade alone.
    for mut l in [Log2 { creature: 0, module: 1, camera: 1, ..Default::default() }, Log2 { creature: 1, module: 0, camera: 1, ..Default::default() }, Log2 { creature: 1, module: 1, camera: 0, ..Default::default() }] {
        death_sequence(&f, &mut l);
        assert_eq!(l.calls, ["death state 1", "manager reset 0x10", "gui death 0x20", "creature 0x30", fade.as_str()]);
    }
}

#[test]
fn the_pazaak_finish_moves_the_credits_and_ends() {
    let mut f = PazaakFields { end_script: b"k_end".to_vec(), f84: 0x84, gui_manager: 0x274, ..Default::default() };
    // A win adds the wager, shows it, runs the end script and plays sound 5 with the state 0.
    let mut l = Log2 { creature: 0x9, gold: 100, script_host: true, ..Default::default() };
    pazaak_finish(&mut f, &mut l, 1, 30, 0, 0);
    assert_eq!((f.result, f.wager, f.f70), (1, 30, 0));
    assert_eq!(
        l.calls,
        ["input class 0 1", "player character", "to server 0x11", "server creature 0x22", "gold", "set gold 130", "credits 30", "script k_end 0x7f000000 0", "gui sound 0x274 5", "state 0 0"]
    );
    // A loss takes it but stops at 0 (a signed compare); no credit change when the credits stay.
    let mut l = Log2 { creature: 0x9, gold: 20, ..Default::default() };
    pazaak_finish(&mut f, &mut l, 0, 30, 0, 0);
    assert!(l.calls.contains(&"set gold 0".to_string()) && l.calls.contains(&"credits -20".to_string()));
    let mut l = Log2 { creature: 0x9, gold: 0, ..Default::default() };
    pazaak_finish(&mut f, &mut l, 0, 30, 0, 0);
    assert!(!l.calls.iter().any(|c| c.starts_with("set gold")));
    // A rematch skips the script and the sound (and no wager means no gold calls).
    let mut l = Log2 { creature: 0x9, gold: 5, ..Default::default() };
    pazaak_finish(&mut f, &mut l, 1, 0, 1, 7);
    assert_eq!(l.calls, ["input class 0 1", "player character", "to server 0x11", "server creature 0x22", "rematch 0x84 k_end 7"]);
    // No creature: no gold calls.
    let mut l = Log2 { creature: 0, script_host: true, ..Default::default() };
    pazaak_finish(&mut f, &mut l, 1, 10, 0, 0);
    assert!(!l.calls.iter().any(|c| c == "gold"));
    // An empty end script runs nothing but still plays the sound.
    f.end_script.clear();
    let mut l = Log2 { creature: 0, script_host: true, ..Default::default() };
    pazaak_finish(&mut f, &mut l, 1, 0, 0, 0);
    assert!(!l.calls.iter().any(|c| c.starts_with("script")) && l.calls.contains(&"gui sound 0x274 5".to_string()));
}

#[test]
fn the_quit_box_pauses_and_asks() {
    let f = QuitFields { input_class: 5, f2c0: 0, f384: 0, module: 0x18 };
    let mut l = Log2 { gui: 0x70, module: 0x18, player: 0x44, minigame: 1, ..Default::default() };
    quit_box(&f, &mut l, 0xa0);
    assert_eq!(
        l.calls,
        [
            "gui",
            "gui",
            "void",
            "player",
            "player",
            "camera flag",
            "restore camera 0x18",
            "input class 0 1",
            "paused by combat 1 4 0",
            "auto paused 1 0",
            "show mouse 1",
            "gui",
            "allow cancel 0xb0 1",
            "text 0xb0 0xa56c",
            "add panel 0xb0 1 1",
            "callback 0xb0 0xa0 0",
            "input active 1",
            "7402f0",
            "client input class 2 1"
        ]
    );
    // bit 0 keeps the pause away; another input class skips the camera; a busy GUI or none stops at once.
    let mut l = Log2 { gui: 0x70, module: 0, player: 0x44, ..Default::default() };
    quit_box(&QuitFields { input_class: 1, f384: 1, module: 0, ..f }, &mut l, 0xa0);
    assert!(!l.calls.iter().any(|c| c.starts_with("paused") || c.starts_with("camera") || c.starts_with("show mouse")));
    assert_eq!(l.calls.last().unwrap(), "client input class 2 1");
    let mut l = Log2 { gui: 0x70, busy: 1, ..Default::default() };
    quit_box(&f, &mut l, 0xa0);
    assert_eq!(l.calls, ["gui", "gui"]);
    let mut l = Log2 { gui: 0, ..Default::default() };
    quit_box(&f, &mut l, 0xa0);
    assert_eq!(l.calls, ["gui"]);
    // A creature that is busy or set keeps the camera where it is.
    let mut l = Log2 { gui: 0x70, module: 0x18, player: 0x44, f138: 1, ..Default::default() };
    quit_box(&f, &mut l, 0xa0);
    assert!(!l.calls.iter().any(|c| c.starts_with("camera")));
    let mut l = Log2 { gui: 0x70, module: 0x18, player: 0x44, ..Default::default() };
    quit_box(&QuitFields { f2c0: 1, ..f }, &mut l, 0xa0);
    assert!(!l.calls.iter().any(|c| c.starts_with("camera")));
}

/// The host of the third group: the video effects and the texture pack.
#[derive(Default)]
pub struct Log3 {
    pub calls: Vec<String>,
    pub table: u32,
    pub ints: Vec<(&'static str, Option<i32>, bool)>,
    pub floats: Vec<(&'static str, Option<f32>)>,
    pub rules: Option<u32>,
    pub loaded: u32,
    pub rows: i32,
    pub strings: Vec<(&'static str, &'static str)>,
    pub mem: Option<i32>,
    pub ratio: Option<f32>,
}

impl VideoEffectHost for Log3 {
    fn effects_table(&mut self) -> u32 {
        self.table
    }
    fn disable_video_effect(&mut self) {
        self.calls.push("disable".into());
    }
    fn int_entry(&mut self, _: u32, row: i32, column: &[u8]) -> (Option<i32>, bool) {
        self.calls.push(format!("int {row} {}", String::from_utf8_lossy(column)));
        let c = String::from_utf8_lossy(column).to_string();
        self.ints.iter().find(|(n, _, _)| *n == c).map_or((None, false), |&(_, v, f)| (v, f))
    }
    fn float_entry(&mut self, _: u32, row: i32, column: &[u8]) -> Option<f32> {
        self.calls.push(format!("float {row} {}", String::from_utf8_lossy(column)));
        let c = String::from_utf8_lossy(column).to_string();
        self.floats.iter().find(|(n, _)| *n == c).and_then(|&(_, v)| v)
    }
    fn scan_noise(&mut self) {
        self.calls.push("scan noise".into());
    }
    fn saturation_on(&mut self) {
        self.calls.push("saturation on".into());
    }
    fn saturation(&mut self, modulation: [f32; 3], saturation: f32) {
        self.calls.push(format!("saturation {:?} {:#x}", modulation.map(f32::to_bits), saturation.to_bits()));
    }
    fn clairvoyance(&mut self, gradient: u32) {
        self.calls.push(format!("clairvoyance {gradient}"));
    }
    fn force_sight(&mut self) {
        self.calls.push("force sight".into());
    }
    fn fury(&mut self, mask: u32) {
        self.calls.push(format!("fury {mask:#x}"));
    }
}

impl TexturePackHost for Log3 {
    fn rules_table(&mut self) -> Option<u32> {
        self.rules
    }
    fn load_table(&mut self) -> u32 {
        self.calls.push("load table".into());
        self.loaded
    }
    fn rows(&mut self, _: u32) -> i32 {
        self.rows
    }
    fn unload_and_delete(&mut self, table: u32) {
        self.calls.push(format!("unload and delete {table:#x}"));
    }
    fn string_entry(&mut self, _: u32, row: u8, column: &[u8]) -> Vec<u8> {
        self.calls.push(format!("string {row} {}", String::from_utf8_lossy(column)));
        let c = String::from_utf8_lossy(column).to_string();
        self.strings.iter().find(|(n, _)| *n == c).map_or(Vec::new(), |(_, v)| v.as_bytes().to_vec())
    }
    fn float_entry(&mut self, _: u32, row: u8, column: &[u8]) -> Option<f32> {
        self.calls.push(format!("float {row} {}", String::from_utf8_lossy(column)));
        self.ratio
    }
    fn int_entry(&mut self, _: u32, row: u8, column: &[u8]) -> Option<i32> {
        self.calls.push(format!("int {row} {}", String::from_utf8_lossy(column)));
        self.mem
    }
    fn texture_reset_all(&mut self) {
        self.calls.push("reset all".into());
    }
    fn set_texture_pack(&mut self, kind: u32, name: &[u8]) {
        self.calls.push(format!("pack {kind} {}", String::from_utf8_lossy(name)));
    }
    fn set_dynamic_memory_ratio(&mut self, ratio: f32) {
        self.calls.push(format!("ratio {:#x}", ratio.to_bits()));
    }
    fn set_mem(&mut self, mem: i32) {
        self.calls.push(format!("mem {mem}"));
    }
}

#[test]
fn a_video_effect_runs_each_switch_that_is_on() {
    // the table, DisableVideoEffect, the table and the row, then the six switches in order.
    let mut effect = 7;
    let mut l = Log3 { table: 1, ..Default::default() };
    enable_video_effect(&mut effect, 4, &mut l);
    assert_eq!(effect, 7);
    assert_eq!(l.calls, ["disable", "int 4 EnableScanNoise", "int 4 EnableSaturation", "int 4 EnableClairvoyance", "int 4 EnableForceSight", "int 4 EnableClairvoyanceFull", "int 4 EnableFury"]);
    // A found, non-zero switch stores the row and runs; found with zero, or a number not found, does not.
    let mut l = Log3 {
        table: 1,
        ints: vec![("EnableScanNoise", Some(1), true), ("EnableSaturation", Some(0), true), ("EnableClairvoyance", Some(5), false), ("EnableForceSight", Some(1), true), ("EnableClairvoyanceFull", None, true), ("EnableFury", Some(0x1_2345), true)],
        ..Default::default()
    };
    enable_video_effect(&mut effect, 4, &mut l);
    assert_eq!(effect, 4);
    assert_eq!(
        l.calls,
        ["disable", "int 4 EnableScanNoise", "scan noise", "int 4 EnableSaturation", "int 4 EnableClairvoyance", "int 4 EnableForceSight", "force sight", "int 4 EnableClairvoyanceFull", "int 4 EnableFury", "fury 0x2345"]
    );
    // The saturation reads its four floats in order (0 where nothing was written), turns on, and sets them: the colour raw
    // the saturation through the x87 unit (a signalling NaN comes out quiet).
    let mut l = Log3 {
        table: 1,
        ints: vec![("EnableSaturation", Some(1), true), ("EnableClairvoyance", Some(1), true), ("EnableClairvoyanceFull", Some(1), true)],
        floats: vec![("ModulationRed_PC", Some(0.5)), ("ModulationGreen_PC", None), ("ModulationBlue_PC", Some(f32::from_bits(0x7f80_0001))), ("Saturation_PC", Some(f32::from_bits(0x7f80_0002)))],
        ..Default::default()
    };
    enable_video_effect(&mut effect, 9, &mut l);
    assert_eq!(effect, 9);
    let saturation = format!("saturation {:?} 0x7fc00002", [0.5f32.to_bits(), 0, 0x7f80_0001]);
    assert_eq!(
        l.calls,
        [
            "disable",
            "int 9 EnableScanNoise",
            "int 9 EnableSaturation",
            "float 9 ModulationRed_PC",
            "float 9 ModulationGreen_PC",
            "float 9 ModulationBlue_PC",
            "float 9 Saturation_PC",
            "saturation on",
            saturation.as_str(),
            "int 9 EnableClairvoyance",
            "clairvoyance 1",
            "int 9 EnableForceSight",
            "int 9 EnableClairvoyanceFull",
            "clairvoyance 0",
            "int 9 EnableFury"
        ]
    );
    // No table, or a negative row (a signed compare): the old effect is disabled and nothing else.
    for (table, row) in [(0, 3), (1, -1)] {
        let mut l = Log3 { table, ..Default::default() };
        enable_video_effect(&mut effect, row, &mut l);
        assert_eq!(l.calls, ["disable"]);
    }
}

#[test]
fn the_texture_pack_reads_its_row_and_sets_two_packs() {
    let mut l = Log3 { rules: Some(0x77), rows: 3, strings: vec![("Texture", "tpa"), ("Gui", "tpb")], ratio: Some(0.25), mem: Some(512), ..Default::default() };
    let mut option = 0u8;
    assert_eq!(set_texture_pack(&mut option, 0, &mut l), 1);
    assert!(l.calls.is_empty());
    assert_eq!(set_texture_pack(&mut option, 2, &mut l), 1);
    assert_eq!(option, 2);
    assert_eq!(
        l.calls,
        ["string 2 Texture", "string 2 Gui", "float 2 DynMemRatio", "int 2 Mem", "reset all", "pack 1 TEXTUREPACKS:tpa", "pack 2 TEXTUREPACKS:tpb", format!("ratio {:#x}", 0.25f32.to_bits()).as_str(), "mem 512"]
    );
    // The rules' table is not freed at the end; a loaded one is.
    let mut l = Log3 { rules: None, loaded: 0x55, rows: 3, ..Default::default() };
    let mut option = 0u8;
    assert_eq!(set_texture_pack(&mut option, 1, &mut l), 1);
    assert_eq!(l.calls.first().unwrap(), "load table");
    assert_eq!(l.calls.last().unwrap(), "unload and delete 0x55");
    // Without a table, with no rows or past them: 0, the option stays set, a table that exists is unloaded and deleted.
    let mut l = Log3 { rules: None, loaded: 0, ..Default::default() };
    let mut option = 0u8;
    assert_eq!(set_texture_pack(&mut option, 1, &mut l), 0);
    assert_eq!((option, l.calls.as_slice()), (1, ["load table".to_string()].as_slice()));
    let mut l = Log3 { rules: Some(0x77), rows: 0, ..Default::default() };
    assert_eq!(set_texture_pack(&mut option, 2, &mut l), 0);
    assert_eq!(l.calls, ["unload and delete 0x77"]);
    let mut l = Log3 { rules: Some(0x77), rows: 2, ..Default::default() };
    assert_eq!(set_texture_pack(&mut option, 3, &mut l), 0);
    assert_eq!(l.calls, ["unload and delete 0x77"]);
    // The rules' table pointer itself may be 0: nothing to delete.
    let mut l = Log3 { rules: Some(0), ..Default::default() };
    assert_eq!(set_texture_pack(&mut option, 4, &mut l), 0);
    assert!(l.calls.is_empty());
    // A row without a ratio or a memory size reads 0 for them.
    let mut l = Log3 { rules: Some(0x77), rows: 9, ..Default::default() };
    set_texture_pack(&mut option, 5, &mut l);
    assert!(l.calls.contains(&"ratio 0x0".to_string()) && l.calls.contains(&"mem 0".to_string()));
}

/// The host of InitializeSoundOptions: the ini as a table, the sound system as numbers.
#[derive(Default)]
pub struct Log4 {
    pub calls: Vec<String>,
    pub ini: Vec<(&'static str, (bool, &'static str))>,
    pub eax: u32,
    pub bias: f32,
    pub voices: (u8, u8),
}

impl SoundOptionsHost for Log4 {
    fn ini_open(&mut self) {
        self.calls.push("open".into());
    }
    fn ini_close(&mut self) {
        self.calls.push("close".into());
    }
    fn ini_read(&mut self, key: &[u8]) -> (bool, Vec<u8>) {
        let k = String::from_utf8_lossy(key).to_string();
        self.calls.push(format!("read {k}"));
        self.ini.iter().find(|(n, _)| *n == k).map_or((false, Vec::new()), |(_, (f, t))| (*f, t.as_bytes().to_vec()))
    }
    fn ini_write(&mut self, value: &[u8], key: &[u8]) {
        self.calls.push(format!("write {} = {}", String::from_utf8_lossy(key), String::from_utf8_lossy(value)));
    }
    fn set_options_force_software(&mut self, value: i32) {
        self.calls.push(format!("options = {value}"));
    }
    fn set_options_eax(&mut self, value: u8) {
        self.calls.push(format!("options = {value}"));
    }
    fn new_sound(&mut self, voices_2d: u8, voices_3d: u8, eax: i32, software: bool) {
        self.calls.push(format!("sound {voices_2d} {voices_3d} {eax} {software}"));
    }
    fn enable_nonstreaming_environment_effects(&mut self, on: i32) {
        self.calls.push(format!("nonstreaming {on}"));
    }
    fn enable_streaming_environment_effects(&mut self, on: i32) {
        self.calls.push(format!("streaming {on}"));
    }
    fn set_2d3d_bias(&mut self, bias: f32) {
        self.calls.push(format!("bias {:#x}", bias.to_bits()));
    }
    fn eax(&mut self) -> u32 {
        self.calls.push("eax".into());
        self.eax
    }
    fn bias(&mut self) -> f32 {
        self.calls.push("get bias".into());
        self.bias
    }
    fn voices_2d(&mut self) -> u8 {
        self.voices.0
    }
    fn voices_3d(&mut self) -> u8 {
        self.voices.1
    }
}

#[test]
fn the_sound_options_start_from_defaults_and_write_back_what_the_system_uses() {
    // An empty ini: Sound Init 0 is assumed, so return value and Force Software are read too.
    let mut l = Log4 { eax: 2, bias: 0.5, voices: (32, 24), ..Default::default() };
    initialize_sound_options(&mut l);
    assert_eq!(
        l.calls,
        [
            "open",
            "read Sound Init",
            "write Sound Init = 1",
            "read Number 2D Voices",
            "read Number 3D Voices",
            "read EAX",
            "read Force Software",
            "sound 64 64 3 true",
            "read Environment Effects Nonstreaming",
            "read Environment Effects Streaming",
            "read 2D3D Bias",
            "eax",
            "write EAX = 2",
            "eax",
            "options = 2",
            "write Force Software = 0",
            "get bias",
            "write 2D3D Bias = 0.50",
            "write Number 2D Voices = 32",
            "write Number 3D Voices = 24",
            "write Sound Init = 0",
            "close"
        ]
    );
}

#[test]
fn the_sound_options_read_what_the_ini_has() {
    let mut l = Log4 {
        ini: vec![
            ("Sound Init", (true, "0")),
            ("Number 2D Voices", (true, "300")),
            ("Number 3D Voices", (true, "-1")),
            ("EAX", (true, "5")),
            ("Force Software", (true, "1")),
            ("Environment Effects Nonstreaming", (true, "7")),
            ("Environment Effects Streaming", (true, "")),
            ("2D3D Bias", (true, "0.125")),
        ],
        eax: 0xffff_fffe,
        bias: 0.125,
        voices: (200, 1),
        ..Default::default()
    };
    initialize_sound_options(&mut l);
    // 300 and -1 are stored in a byte (0x2c, 0xff); Force Software 1 reaches the client options and makes the flag false.
    assert!(l.calls.contains(&"options = 1".to_string()));
    assert!(l.calls.contains(&"sound 44 255 5 false".to_string()));
    assert!(l.calls.contains(&"nonstreaming 7".to_string()) && l.calls.contains(&"streaming 0".to_string()));
    assert!(l.calls.contains(&format!("bias {:#x}", 0.125f32.to_bits())));
    assert!(l.calls.contains(&"write EAX = -2".to_string()) && l.calls.contains(&"options = 254".to_string()));
    assert!(l.calls.contains(&"write Force Software = 1".to_string()));
    assert!(l.calls.contains(&"write 2D3D Bias = 0.13".to_string()));
}

#[test]
fn percent_point_two_f_rounds_the_way_the_old_runtime_does() {
    assert_eq!(format_two_decimals(0.125), "0.13");
    assert_eq!(format_two_decimals(0.12), "0.12");
    assert_eq!(format_two_decimals(f64::from(0.12f32)), "0.12");
    assert_eq!(format_two_decimals(2.5), "2.50");
    // 0.995 is a hair below the tie, but the runtime rounds its 17 digits (0.99500000000000000) half up first.
    assert_eq!(format_two_decimals(0.995), "1.00");
    assert_eq!(format_two_decimals(f64::INFINITY), "1.#J");
    assert_eq!(format_two_decimals(9.999), "10.00");
    assert_eq!(format_two_decimals(-0.375), "-0.38");
    assert_eq!(format_two_decimals(0.0), "0.00");
    assert_eq!(format_two_decimals(1234.5678), "1234.57");
}

#[test]
fn a_start_that_never_finished_forces_the_software_path() {
    let mut l = Log4 { ini: vec![("Sound Init", (true, "1")), ("EAX", (true, "5")), ("Force Software", (true, "0"))], ..Default::default() };
    initialize_sound_options(&mut l);
    assert!(!l.calls.contains(&"read EAX".to_string()) && !l.calls.contains(&"read Force Software".to_string()));
    assert!(l.calls.contains(&"sound 64 64 0 false".to_string()));
    assert!(l.calls.contains(&"write Force Software = 1".to_string()));
    // A key that is there but not found is left alone; a text that is not a number reads as 0.
    let mut l = Log4 { ini: vec![("Sound Init", (false, "9")), ("Number 2D Voices", (true, "x"))], ..Default::default() };
    initialize_sound_options(&mut l);
    assert!(l.calls.contains(&"sound 0 64 3 true".to_string()));
}

/// The host of UpdateSoundEngine.
#[derive(Default)]
pub struct Log5 {
    pub calls: Vec<String>,
    pub module: u32,
    pub camera: u32,
    pub player: u32,
    pub follower: u32,
    pub position: [f32; 3],
    pub orientation: [u32; 4],
    pub blend: u32,
    pub object: u32,
    pub leader_kind: u32,
    pub anchor: [f32; 3],
    pub height: f32,
    pub character: u32,
    pub character_position: [f32; 3],
    pub gui: u32,
    pub gui_cc: u32,
    pub gui_fc: u32,
    pub gui_scale: f32,
}

fn bits3(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

impl SoundEngineHost for Log5 {
    fn client_module(&mut self) -> u32 {
        self.module
    }
    fn module_camera(&mut self, _: u32) -> u32 {
        self.camera
    }
    fn player_creature(&mut self) -> u32 {
        self.player
    }
    fn minigame_follower(&mut self) -> u32 {
        self.follower
    }
    fn follower_position(&mut self, follower: u32) {
        self.calls.push(format!("follower position {follower:#x}"));
    }
    fn camera_position(&mut self, _: u32) -> [u32; 3] {
        self.calls.push("camera position".into());
        bits3(self.position)
    }
    fn camera_orientation(&mut self, _: u32) -> [u32; 4] {
        self.calls.push("camera orientation".into());
        self.orientation
    }
    fn camera_kind(&mut self, _: u32, kind: u32) -> u32 {
        self.calls.push(format!("kind {kind:#x}"));
        if kind == CAMERA_KIND_OBJECT { self.object } else { self.leader_kind }
    }
    fn blend_bits(&mut self) -> u32 {
        self.blend
    }
    fn set_blend_bits(&mut self, bits: u32) {
        self.calls.push(format!("blend := {bits:#x}"));
        self.blend = bits;
    }
    fn anchor_position(&mut self, _: u32) -> [u32; 3] {
        self.calls.push("anchor position".into());
        bits3(self.anchor)
    }
    fn anchor_height(&mut self, _: u32) -> u32 {
        self.height.to_bits()
    }
    fn party_character(&mut self) -> u32 {
        self.calls.push("character 0".into());
        self.character
    }
    fn character_position(&mut self, _: u32) -> [u32; 3] {
        bits3(self.character_position)
    }
    fn character_height(&mut self, _: u32) -> u32 {
        self.calls.push("character height".into());
        self.height.to_bits()
    }
    fn in_game_gui(&mut self) -> u32 {
        self.calls.push("gui".into());
        self.gui
    }
    fn gui_word(&mut self, _: u32, offset: u32) -> u32 {
        match offset {
            0xcc => self.gui_cc,
            0xfc => self.gui_fc,
            _ => self.gui_scale.to_bits(),
        }
    }
    fn vector_difference(&mut self, a: [u32; 3], b: [u32; 3], scale: f32) -> [u32; 3] {
        self.calls.push(format!("difference {:?} {:?} {:#x}", a, b, scale.to_bits()));
        [0x3f80_0000, 0x4000_0000, 0x4040_0000]
    }
    fn vector_scale(&mut self, vector: [u32; 3], scale: f32) -> [u32; 3] {
        self.calls.push(format!("scale {vector:?} {:#x}", scale.to_bits()));
        [0x3f00_0000, 0x3f00_0000, 0x3f00_0000]
    }
    fn zdir(&mut self, _: [u32; 4]) -> [u32; 3] {
        self.calls.push("zdir".into());
        bits3([0.0, 1.0, 2.0])
    }
    fn ydir(&mut self, _: [u32; 4]) -> [u32; 3] {
        self.calls.push("ydir".into());
        bits3([5.0, 6.0, 7.0])
    }
    fn set_listener_position(&mut self, position: [u32; 3]) {
        self.calls.push(format!("listener {:?}", position.map(f32::from_bits)));
    }
    fn set_listener_orientation(&mut self, direction: [u32; 3], up: [u32; 3]) {
        self.calls.push(format!("orientation {:?} {:?}", direction.map(f32::from_bits), up.map(f32::from_bits)));
    }
    fn render(&mut self) {
        self.calls.push("render".into());
    }
}

#[test]
fn the_sound_engine_always_renders_and_the_listener_needs_a_camera_and_an_ear() {
    // no module, no camera: only the render. No ear (no player, no minigame): the same.
    for mut l in [Log5::default(), Log5 { module: 1, ..Default::default() }, Log5 { module: 1, camera: 2, ..Default::default() }] {
        update_sound_engine(&mut l);
        assert_eq!(l.calls, ["render"]);
    }
    let mut l = Log5 { module: 1, camera: 2, follower: 3, ..Default::default() };
    update_sound_engine(&mut l);
    assert_eq!(l.calls[0], "follower position 0x3");
}

#[test]
fn the_listener_is_the_cameras_unless_the_blend_pulls_it() {
    // The GUI branch without : the camera's position, the direction negated, the up vector.
    let mut l = Log5 { module: 1, camera: 2, player: 4, position: [1.0, 2.0, 3.0], gui: 5, ..Default::default() };
    update_sound_engine(&mut l);
    assert_eq!(
        l.calls,
        ["camera position", "camera orientation", "kind 0x106a", "kind 0x1070", "gui", "listener [1.0, 2.0, 3.0]", "zdir", "ydir", "orientation [-0.0, -1.0, -2.0] [5.0, 6.0, 7.0]", "render"]
    );
    // and set: it moves back along the z direction by (the scale through the x87 unit).
    let mut l = Log5 { module: 1, camera: 2, player: 4, position: [1.0, 2.0, 3.0], gui: 5, gui_cc: 1, gui_fc: 1, gui_scale: 0.5, ..Default::default() };
    update_sound_engine(&mut l);
    assert_eq!(l.calls[4..9], ["gui", "gui", "gui", "zdir", format!("scale {:?} {:#x}", bits3([0.0, 1.0, 2.0]), 0.5f32.to_bits()).as_str()]);
    assert_eq!(l.calls[9], "listener [0.5, 1.5, 2.5]");
}

#[test]
fn the_blend_is_clamped_and_pulls_toward_the_object_or_the_leader() {
    // A blend below 0 is set to 0, above 1 to 1.0 (a NaN is left alone); the object's anchor gets its height added.
    for (before, after) in [(0xbf80_0000u32, Some(0u32)), (0x4000_0000, Some(0x3f80_0000)), (0x3f00_0000, None), (0x7fc0_0000, None)] {
        let mut l = Log5 { module: 1, camera: 2, player: 4, blend: before, ..Default::default() };
        update_sound_engine(&mut l);
        assert_eq!(l.calls.iter().any(|c| c.starts_with("blend :=")), after.is_some(), "{before:#x}");
        if let Some(bits) = after {
            assert_eq!(l.blend, bits);
        }
    }
    let mut l = Log5 { module: 1, camera: 2, player: 4, blend: 0x3f00_0000, object: 6, anchor: [1.0, 1.0, 1.0], height: 0.5, position: [4.0, 4.0, 4.0], ..Default::default() };
    update_sound_engine(&mut l);
    // The anchor's z is 1.5, the difference and the scaled difference come from the host (1, 2, 3 and 0.5 each): 4.5, 4.5, 4.5.
    assert_eq!(l.calls[3], "anchor position");
    assert!(l.calls[4].starts_with("difference [1065353216, 1065353216, 1069547520] [1082130432, 1082130432, 1082130432] 0x3f000000"));
    assert!(l.calls.contains(&"listener [4.5, 4.5, 4.5]".to_string()));
    // The leader: the character's position with the height added first.
    let mut l = Log5 { module: 1, camera: 2, player: 4, blend: 0x3f00_0000, leader_kind: 7, character: 8, character_position: [1.0, 1.0, 1.0], height: 2.0, position: [4.0, 4.0, 4.0], ..Default::default() };
    update_sound_engine(&mut l);
    assert!(l.calls.contains(&"character 0".to_string()) && l.calls.contains(&"character height".to_string()));
    assert!(l.calls.iter().any(|c| c.starts_with("difference [1065353216, 1065353216, 1077936128]")));
    // No leader character: the listener stays at the camera.
    let mut l = Log5 { module: 1, camera: 2, player: 4, leader_kind: 7, position: [4.0, 4.0, 4.0], ..Default::default() };
    update_sound_engine(&mut l);
    assert!(l.calls.contains(&"listener [4.0, 4.0, 4.0]".to_string()));
}
