use crate::client_input::{App, ClientApp, Globals, Minigame};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Objects {
    /// CClientExoAppInternal (`this`).
    pub app: u32,
    pub gui: u32,
    pub main_interface: u32,
    pub message_box: u32,
    pub manager: u32,
    pub manager_global: u32,
    /// CExoInput.
    pub input: u32,
    pub module: u32,
    pub camera: u32,
    pub behaviour: u32,
    pub area: u32,
    pub minigame: u32,
    pub minigame_player: u32,
    /// The player creature, its server creature, the party's player character.
    pub creature: u32,
    pub server_creature: u32,
    pub player_character: u32,
    pub player_control: u32,
    pub drive_150: u32,
    /// The server's global variable table.
    pub globals_table: u32,
    /// The first default action's object as its virtual method answers it, and its callback's
    /// this adjustment.
    pub action_object: u32,
    pub action_adjust: u32,
}

/// What the getters answer and the calls return.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub options_flags: u32,
    pub options_game: u32,
    pub options_feedback: u32,
    pub camera_mode: u8,
    pub gui: bool,
    pub gui_mode: i32,
    pub gui_screen: i32,
    pub gui_menu_up: u32,
    pub gui_busy: u32,
    pub main_interface: bool,
    pub manager: bool,
    pub manager_modal: u32,
    pub exo_input: bool,
    pub screen: (i32, i32),
    pub module: bool,
    pub module_camera: bool,
    /// The camera's virtual method answers the behaviour.
    pub behaviour: bool,
    pub area: bool,
    pub minigame: Option<Minigame>,
    pub player_creature: bool,
    pub creature_138: u32,
    pub creature_30: [f32; 3],
    pub server_creature: bool,
    pub server_actions_empty: bool,
    pub player_character: bool,
    /// The player character's id (+4).
    pub player_character_id: u32,
    pub can_stealth: bool,
    /// The server's player creature (its +4), when there is one.
    pub server_player: Option<u32>,
    /// What ServerToClientObjectId answers.
    pub client_id: u32,
    pub player_control: bool,
    pub paused: bool,
    pub dead: bool,
    pub auto_paused: bool,
    pub quickload_blocked: bool,
    /// The first default action: its object id and argument (+8).
    pub default_action: Option<(u32, u32)>,
    pub object_found: bool,
    pub show_gui: u32,
    pub close_gui: u32,
    pub tutorial: u32,
    /// What CExoInput::SetMouseCursor answers.
    pub cursor: u32,
}

impl Default for View {
    fn default() -> View {
        View {
            options_flags: 0,
            options_game: 0,
            options_feedback: 0,
            camera_mode: 3,
            gui: true,
            gui_mode: 1,
            gui_screen: 0,
            gui_menu_up: 0,
            gui_busy: 0,
            main_interface: true,
            manager: true,
            manager_modal: 0,
            exo_input: true,
            screen: (800, 600),
            module: true,
            module_camera: true,
            behaviour: true,
            area: true,
            minigame: None,
            player_creature: true,
            creature_138: 0,
            creature_30: [0.0; 3],
            server_creature: true,
            server_actions_empty: true,
            player_character: true,
            player_character_id: 0x7ff0_0001,
            can_stealth: false,
            server_player: None,
            client_id: 0x7ff0_0001,
            player_control: true,
            paused: false,
            dead: false,
            auto_paused: false,
            quickload_blocked: false,
            default_action: None,
            object_found: true,
            show_gui: 1,
            close_gui: 1,
            tutorial: 0,
            cursor: 1,
        }
    }
}

impl Objects {
    /// Made-up addresses for the tests (each object its own).
    pub fn test() -> Objects {
        Objects {
            app: 0x1000,
            gui: 0x2000,
            main_interface: 0x2100,
            message_box: 0x2200,
            manager: 0x3000,
            manager_global: 0x3000,
            input: 0x4000,
            module: 0x5000,
            camera: 0x5100,
            behaviour: 0x5200,
            area: 0x5300,
            minigame: 0x5400,
            minigame_player: 0x5500,
            creature: 0x6000,
            server_creature: 0x6100,
            player_character: 0x6200,
            player_control: 0x7000,
            drive_150: 0x7100,
            globals_table: 0x8000,
            action_object: 0x9000,
            action_adjust: 0x10,
        }
    }
}

pub mod f {
    pub const RESTORE_CAMERA: u32 = 0x007f_7220;
    pub const START_FREE_LOOK: u32 = 0x007f_6dd0;
    pub const START_NAVIGATE: u32 = 0x007f_70e0;
    pub const SET_INPUT_CLASS: u32 = 0x007b_3050;
    pub const CHANGE_CHARACTER: u32 = 0x0079_f770;
    pub const PARTY_CHANGED: u32 = 0x007d_02b0;
    pub const PLAY_GUI_SOUND: u32 = 0x0041_22a0;
    pub const SOLO_MODE: u32 = 0x007c_d510;
    pub const MANAGER_EVENT: u32 = 0x0041_0aa0;
    pub const CLOSE_GUI: u32 = 0x007c_a060;
    pub const SHOW_GUI: u32 = 0x007c_9df0;
    pub const SWITCH_GUI: u32 = 0x007c_a550;
    pub const TUTORIAL: u32 = 0x0079_e9d0;
    pub const DEATH_CONTINUE: u32 = 0x0079_c3b0;
    pub const ALLOW_CANCEL: u32 = 0x0075_bb00;
    pub const SET_CALLBACK: u32 = 0x0075_ca30;
    /// The message box's virtual method.
    pub const BOX_TEXT: u32 = 0xf000_0070;
    pub const ADD_PANEL: u32 = 0x0041_0530;
    pub const SCREENSHOT: u32 = 0x007a_14c0;
    pub const SET_PAUSED_BY_COMBAT: u32 = 0x0079_bf40;
    pub const SET_AUTO_PAUSED: u32 = 0x0079_e420;
    pub const CYCLE_TARGET: u32 = 0x0079_b700;
    pub const CLEAR_EVENTS: u32 = 0x0072_f9f0;
    pub const RESET_DRIVE: u32 = 0x0078_c300;
    pub const QUICKSAVE: u32 = 0x007a_06b0;
    pub const HOLD_EVENT: u32 = 0x0072_f990;
    pub const QUICKLOAD: u32 = 0x007d_0f50;
    pub const STEALTH: u32 = 0x0077_b020;
    pub const FLOURISH: u32 = 0x0079_f430;
    pub const SWITCH_WEAPONS: u32 = 0x0075_4db0;
    pub const MINIGAME_INPUT_A: u32 = 0x0083_8380;
    pub const MINIGAME_INPUT_C: u32 = 0x0083_8ec0;
    pub const MINIGAME_INPUT_B: u32 = 0x0083_8e10;
    pub const TOOLTIPS: u32 = 0x007a_0750;
    pub const ACTION_SLOT: u32 = 0x0075_1750;
    pub const ACTION_SLOT_NEXT: u32 = 0x0075_2450;
    pub const TARGET_SLOT: u32 = 0x0075_1710;
    pub const TARGET_SLOT_NEXT: u32 = 0x0074_4260;
    pub const GET_DEFAULT_ACTIONS: u32 = 0x007b_40f0;
    /// The default action's callback.
    pub const DEFAULT_ACTION_CALLBACK: u32 = 0xe000_0000;
    pub const SET_VALUE_BOOLEAN: u32 = 0x0065_4bb0;
    pub const SET_COMBAT_MODE: u32 = 0x0077_fd20;
    pub const CLEAR_ALL_ACTIONS: u32 = 0x007f_24c0;
    pub const CLEAR_ONE_ACTION: u32 = 0x0075_2360;
    pub const VOID_RETURN: u32 = 0x0062_3320;
    /// The main interface's virtual method.
    pub const MAIN_INTERFACE_EVENT: u32 = 0xf000_003c;
    pub const MANAGER_RIGHT_DOWN: u32 = 0x0041_3350;
    pub const MANAGER_RIGHT_UP: u32 = 0x0041_33c0;
    pub const MANAGER_WHEEL: u32 = 0x0041_34a0;
    pub const LEFT_DOWN: u32 = 0x007b_3560;
    pub const LEFT_UP: u32 = 0x007b_3680;
    pub const SET_PLAYER_CREATURE: u32 = 0x0079_8660;
    pub const ATTACH_PLAYER: u32 = 0x0078_c170;
    pub const SWITCH_MODE: u32 = 0x0077_6db0;
    pub const SET_ENABLED: u32 = 0x0086_5250;
    pub const SET_GUI_STATUS: u32 = 0x007c_9c40;
    pub const INDICATE_OBJECT: u32 = 0x0079_6b50;
    pub const MINIGAME_SET_CAMERA: u32 = 0x0083_bbb0;
    pub const MINIGAME_GO: u32 = 0x0083_98f0;
    pub const EXO_SHOW_MOUSE: u32 = 0x0072_fcd0;
    pub const EXO_HIDE_MOUSE: u32 = 0x0072_fcb0;
    pub const EXO_REFRESH_CURSOR: u32 = 0x0072_fc30;
    pub const EXO_SET_CURSOR: u32 = 0x0072_fc50;
    pub const EXO_SET_ACTIVE: u32 = 0x0072_fb20;
    pub const SHOW_SOFTWARE_MOUSE: u32 = 0x0041_3a60;
    pub const HIDE_SOFTWARE_MOUSE: u32 = 0x0041_3a40;
    pub const SET_SOFTWARE_CURSOR: u32 = 0x0041_3a80;
    pub const DRIVE_STOP: u32 = 0x0087_9e60;
    pub const AREA_INPUT_TICK: u32 = 0x007a_a460;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub function: u32,
    pub this: u32,
    pub args: Vec<u32>,
    /// A text argument (SetValueBoolean's variable name).
    pub text: Option<Vec<u8>>,
}

impl std::fmt::Display for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let args: Vec<String> = self.args.iter().map(|a| format!("{a:#x}")).collect();
        write!(f, "{:#x}@{:#x}({}){}", self.function, self.this, args.join(", "), self.text.as_ref().map_or(String::new(), |t| format!(" {:?}", String::from_utf8_lossy(t))))
    }
}

/// A write to another object: the object, the offset and the dword.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write {
    pub object: u32,
    pub offset: u32,
    pub value: u32,
}

/// The scripted client.
#[derive(Clone, Debug, PartialEq)]
pub struct Scripted {
    pub app: App,
    pub globals: Globals,
    pub view: View,
    pub objects: Objects,
    pub calls: Vec<Call>,
    pub writes: Vec<Write>,
    pub stub_set_input_class: bool,
    /// ProcessInput's own fields, what its getters answer and the scene's objects (see
    /// [`Scene`]).
    pub process: crate::process_input::Process,
    pub scene: Scene,
}

impl Scripted {
    pub fn new(app: App, globals: Globals, view: View, objects: Objects) -> Scripted {
        Scripted {
            app,
            globals,
            view,
            objects,
            calls: Vec::new(),
            writes: Vec::new(),
            stub_set_input_class: false,
            process: crate::process_input::Process::default(),
            scene: Scene::default(),
        }
    }

    fn call(&mut self, function: u32, this: u32, args: &[u32]) {
        self.calls.push(Call { function, this, args: args.to_vec(), text: None });
    }

    /// The functions called, in order (for the tests).
    pub fn functions(&self) -> Vec<u32> {
        self.calls.iter().map(|c| c.function).collect()
    }

    /// The objects as the game's pointers hold them: null when the view says there is none (the
    /// exe passes a null `this` on where it doesn't test it).
    fn gui_this(&self) -> u32 {
        if self.view.gui { self.objects.gui } else { 0 }
    }
    fn mi_this(&self) -> u32 {
        if self.view.main_interface { self.objects.main_interface } else { 0 }
    }
    fn module_this(&self) -> u32 {
        if self.view.module { self.objects.module } else { 0 }
    }
    fn camera_this(&self) -> u32 {
        if self.view.module_camera { self.objects.camera } else { 0 }
    }
    fn input_this(&self) -> u32 {
        if self.view.exo_input { self.objects.input } else { 0 }
    }
    fn manager_this(&self) -> u32 {
        if self.view.manager { self.objects.manager } else { 0 }
    }
}

impl ClientApp for Scripted {
    fn app(&mut self) -> &mut App {
        &mut self.app
    }
    fn globals(&mut self) -> &mut Globals {
        &mut self.globals
    }
    fn options_flags(&self) -> u32 {
        self.view.options_flags
    }
    fn options_game(&self) -> u32 {
        self.view.options_game
    }
    fn options_feedback(&self) -> u32 {
        self.view.options_feedback
    }
    fn camera_mode(&self) -> u8 {
        self.view.camera_mode
    }
    fn gui(&self) -> bool {
        self.view.gui
    }
    fn gui_mode(&self) -> i32 {
        self.view.gui_mode
    }
    fn gui_screen(&self) -> i32 {
        self.view.gui_screen
    }
    fn gui_menu_up(&self) -> u32 {
        self.view.gui_menu_up
    }
    fn set_gui_menu_up(&mut self, value: u32) {
        self.view.gui_menu_up = value;
        self.writes.push(Write { object: self.objects.gui, offset: 0x30, value });
    }
    fn gui_busy(&self) -> u32 {
        self.view.gui_busy
    }
    fn main_interface(&self) -> bool {
        self.view.main_interface
    }
    fn clear_use_item_prompt(&mut self) {
        self.writes.push(Write { object: self.objects.main_interface, offset: 0x15230, value: 0 });
    }
    fn main_interface_event(&mut self, event: u32, value: u32) {
        self.call(f::MAIN_INTERFACE_EVENT, self.mi_this(), &[event, value]);
    }
    fn show_in_game_gui(&mut self, screen: u32) -> u32 {
        self.call(f::SHOW_GUI, self.gui_this(), &[screen]);
        self.view.show_gui
    }
    fn close_in_game_gui(&mut self, arg: u32) -> u32 {
        self.call(f::CLOSE_GUI, self.gui_this(), &[arg]);
        self.view.close_gui
    }
    fn switch_in_game_gui(&mut self, screen: u32) {
        self.call(f::SWITCH_GUI, self.gui_this(), &[screen]);
    }
    fn solo_mode(&mut self, arg: u32) {
        self.call(f::SOLO_MODE, self.gui_this(), &[arg]);
    }
    fn set_gui_status(&mut self, status: u32, flag: u32) {
        self.call(f::SET_GUI_STATUS, self.gui_this(), &[status, flag]);
    }
    fn party_changed(&mut self) {
        self.call(f::PARTY_CHANGED, self.gui_this(), &[]);
    }
    fn quickload(&mut self) {
        self.call(f::QUICKLOAD, self.gui_this(), &[]);
    }
    fn target_slot(&mut self, slot: u32, flag: u32) {
        self.call(f::TARGET_SLOT, self.mi_this(), &[slot, flag]);
    }
    fn target_slot_next(&mut self, slot: u32) {
        self.call(f::TARGET_SLOT_NEXT, self.mi_this().wrapping_add(0xcc), &[slot]);
    }
    fn action_slot(&mut self, slot: u32, flag: u32) {
        self.call(f::ACTION_SLOT, self.mi_this(), &[slot, flag]);
    }
    fn action_slot_next(&mut self, slot: u32) {
        self.call(f::ACTION_SLOT_NEXT, self.mi_this(), &[slot]);
    }
    fn clear_one_action(&mut self) {
        self.call(f::CLEAR_ONE_ACTION, self.mi_this(), &[]);
    }
    fn switch_weapons(&mut self, arg: u32) {
        self.call(f::SWITCH_WEAPONS, self.mi_this(), &[arg]);
    }
    fn main_interface_noop(&mut self) {
        self.call(f::VOID_RETURN, self.mi_this(), &[]);
    }
    fn message_box_allow_cancel(&mut self, allow: u32) {
        self.call(f::ALLOW_CANCEL, self.objects.message_box, &[allow]);
    }
    fn message_box_callback(&mut self, a: u32, b: u32, c: u32) {
        self.call(f::SET_CALLBACK, self.objects.message_box, &[a, b, c]);
    }
    fn message_box_text(&mut self, strref: u32) {
        self.call(f::BOX_TEXT, self.objects.message_box, &[strref]);
    }
    fn add_message_box_panel(&mut self, a: u32, b: u32) {
        self.call(f::ADD_PANEL, self.manager_this(), &[self.objects.message_box, a, b]);
    }
    fn manager(&self) -> bool {
        self.view.manager
    }
    fn manager_modal(&self) -> u32 {
        self.view.manager_modal
    }
    fn manager_event(&mut self, event: u32, value: u32) {
        self.call(f::MANAGER_EVENT, self.manager_this(), &[event, value]);
    }
    fn play_gui_sound(&mut self, sound: u32) {
        self.call(f::PLAY_GUI_SOUND, self.manager_this(), &[sound]);
    }
    fn manager_right_down(&mut self) {
        self.call(f::MANAGER_RIGHT_DOWN, self.objects.manager_global, &[]);
    }
    fn manager_right_up(&mut self) {
        self.call(f::MANAGER_RIGHT_UP, self.objects.manager_global, &[]);
    }
    fn manager_wheel(&mut self, value: u32) {
        self.call(f::MANAGER_WHEEL, self.objects.manager_global, &[value]);
    }
    fn set_software_cursor(&mut self, cursor: u32, a: u32, pressed: u32) {
        self.call(f::SET_SOFTWARE_CURSOR, self.manager_this(), &[cursor, a, pressed]);
    }
    fn hide_software_mouse(&mut self) {
        self.call(f::HIDE_SOFTWARE_MOUSE, self.manager_this(), &[]);
    }
    fn show_software_mouse(&mut self) {
        self.call(f::SHOW_SOFTWARE_MOUSE, self.manager_this(), &[]);
    }
    fn exo_input(&self) -> bool {
        self.view.exo_input
    }
    fn clear_events(&mut self) {
        self.call(f::CLEAR_EVENTS, self.input_this(), &[]);
    }
    fn hold_event(&mut self, event: u32, ms: u32) {
        self.call(f::HOLD_EVENT, self.input_this(), &[event, ms]);
    }
    fn exo_set_mouse_cursor(&mut self, cursor: u32, a: u32, pressed: u32) -> u32 {
        self.call(f::EXO_SET_CURSOR, self.input_this(), &[cursor, a, pressed]);
        self.view.cursor
    }
    fn exo_hide_mouse(&mut self) {
        self.call(f::EXO_HIDE_MOUSE, self.input_this(), &[]);
    }
    fn exo_show_mouse(&mut self) {
        self.call(f::EXO_SHOW_MOUSE, self.input_this(), &[]);
    }
    fn exo_refresh_mouse_cursor(&mut self, pressed: u32) {
        self.call(f::EXO_REFRESH_CURSOR, self.input_this(), &[pressed]);
    }
    fn exo_set_active(&mut self, active: u32) {
        self.call(f::EXO_SET_ACTIVE, self.input_this(), &[active]);
    }
    fn screen_size(&self) -> (i32, i32) {
        self.view.screen
    }
    fn module(&self) -> bool {
        self.view.module
    }
    fn restore_camera(&mut self) {
        self.call(f::RESTORE_CAMERA, self.module_this(), &[]);
    }
    fn start_free_look(&mut self, object: u32) {
        self.call(f::START_FREE_LOOK, self.module_this(), &[object]);
    }
    fn start_navigate(&mut self) {
        self.call(f::START_NAVIGATE, self.module_this(), &[]);
    }
    fn module_camera(&self) -> bool {
        self.view.module_camera
    }
    fn reset_follow_behaviour(&mut self, position: [f32; 3]) -> bool {
        if !self.view.behaviour {
            return false;
        }
        let b = self.objects.behaviour;
        self.writes.push(Write { object: b, offset: 0x180, value: 0 });
        for (i, p) in position.iter().enumerate() {
            self.writes.push(Write { object: b, offset: 0x184 + 4 * i as u32, value: p.to_bits() });
        }
        true
    }
    fn area(&self) -> bool {
        self.view.area
    }
    fn minigame(&self) -> Option<Minigame> {
        self.view.minigame
    }
    fn minigame_input_a(&mut self) {
        self.call(f::MINIGAME_INPUT_A, self.objects.minigame_player, &[]);
    }
    fn minigame_input_c(&mut self, arg: u32) {
        self.call(f::MINIGAME_INPUT_C, self.objects.minigame_player, &[arg]);
    }
    fn minigame_input_b(&mut self, arg: u32) {
        self.call(f::MINIGAME_INPUT_B, self.objects.minigame_player, &[arg]);
    }
    fn minigame_set_camera(&mut self) {
        self.call(f::MINIGAME_SET_CAMERA, self.objects.minigame, &[self.camera_this()]);
    }
    fn minigame_go(&mut self) {
        self.call(f::MINIGAME_GO, self.objects.minigame, &[]);
    }
    fn area_input_tick(&mut self, arg: u32) {
        self.call(f::AREA_INPUT_TICK, self.objects.area, &[arg]);
    }
    fn app_minigame(&self) -> Option<u32> {
        if !self.view.module || !self.view.area {
            return None;
        }
        self.view.minigame.map(|m| m.kind)
    }
    fn player_creature(&self) -> Option<u32> {
        self.view.player_creature.then_some(self.objects.creature)
    }
    fn creature_138(&self, _creature: u32) -> u32 {
        self.view.creature_138
    }
    fn creature_30(&self, _creature: u32) -> [f32; 3] {
        self.view.creature_30
    }
    fn server_creature(&self, _creature: u32) -> Option<u32> {
        self.view.server_creature.then_some(self.objects.server_creature)
    }
    fn server_actions_empty(&self, _server: u32) -> bool {
        self.view.server_actions_empty
    }
    fn party_player_character(&self) -> Option<u32> {
        self.view.player_character.then_some(self.objects.player_character)
    }
    fn object_id(&self, _object: u32) -> u32 {
        self.view.player_character_id
    }
    fn switch_mode(&mut self, creature: u32, mode: u32) {
        self.call(f::SWITCH_MODE, creature, &[mode]);
    }
    fn creature_set_combat_mode(&mut self, creature: u32, on: u32) {
        self.call(f::SET_COMBAT_MODE, creature, &[on]);
    }
    fn creature_clear_all_actions(&mut self, creature: u32) {
        self.call(f::CLEAR_ALL_ACTIONS, creature, &[]);
    }
    fn can_stealth(&self, _creature: u32) -> bool {
        self.view.can_stealth
    }
    fn stealth(&mut self, creature: u32, a: u32, b: u32) {
        self.call(f::STEALTH, creature, &[a, b]);
    }
    fn change_character(&mut self, a: u32, b: u32, c: u32) {
        self.call(f::CHANGE_CHARACTER, self.objects.app, &[a, b, c]);
    }
    fn server_player_creature(&self) -> Option<u32> {
        self.view.server_player
    }
    fn server_to_client_id(&self, _id: u32) -> u32 {
        self.view.client_id
    }
    fn set_player_creature(&mut self, id: u32) {
        self.call(f::SET_PLAYER_CREATURE, self.objects.app, &[id]);
    }
    fn attach_player_to_area(&mut self) {
        self.call(f::ATTACH_PLAYER, self.objects.app, &[]);
    }
    fn player_control(&self) -> bool {
        self.view.player_control
    }
    fn player_control_set_enabled(&mut self, on: u32) {
        self.call(f::SET_ENABLED, self.objects.player_control, &[on]);
    }
    fn paused_by_combat(&self) -> bool {
        self.view.paused
    }
    fn controlled_character_dead(&self) -> bool {
        self.view.dead
    }
    fn auto_paused(&self) -> bool {
        self.view.auto_paused
    }
    fn set_paused_by_combat(&mut self, on: u32, reason: u32, c: u32) {
        self.call(f::SET_PAUSED_BY_COMBAT, self.objects.app, &[on, reason, c]);
    }
    fn set_auto_paused(&mut self, on: u32, reason: u32) {
        self.call(f::SET_AUTO_PAUSED, self.objects.app, &[on, reason]);
    }
    fn cycle_target(&mut self, back: u32, filter: u32) {
        self.call(f::CYCLE_TARGET, self.objects.app, &[back, filter]);
    }
    fn tutorial(&mut self, kind: u32, a: u32, b: u32, c: u32) -> u32 {
        self.call(f::TUTORIAL, self.objects.app, &[kind & 0xff, a, b, c]);
        self.view.tutorial
    }
    fn death_continue(&mut self) {
        self.call(f::DEATH_CONTINUE, self.objects.app, &[]);
    }
    fn screenshot(&mut self) {
        self.call(f::SCREENSHOT, self.objects.app, &[]);
    }
    fn quicksave(&mut self) {
        self.call(f::QUICKSAVE, self.objects.app, &[]);
    }
    fn tooltips(&mut self, on: u32) {
        self.call(f::TOOLTIPS, self.objects.app, &[on]);
    }
    fn flourish(&mut self) {
        self.call(f::FLOURISH, self.objects.app, &[]);
    }
    fn reset_drive_acceleration(&mut self) {
        self.call(f::RESET_DRIVE, self.objects.app, &[]);
    }
    fn quickload_blocked(&self) -> bool {
        self.view.quickload_blocked
    }
    fn get_default_actions(&mut self) {
        self.call(f::GET_DEFAULT_ACTIONS, self.objects.app, &[]);
    }
    fn first_default_action(&self) -> Option<(u32, u32)> {
        self.view.default_action
    }
    fn object_of(&self, _id: u32) -> Option<u32> {
        self.view.object_found.then_some(self.objects.action_object)
    }
    fn run_default_action(&mut self, object: u32, arg: u32, player: u32) {
        self.call(f::DEFAULT_ACTION_CALLBACK, object.wrapping_add(self.objects.action_adjust), &[arg, player]);
    }
    fn quit_swoop(&mut self) {
        self.calls.push(Call { function: f::SET_VALUE_BOOLEAN, this: self.objects.globals_table, args: vec![1], text: Some(b"GBL_QUIT_SWOOP".to_vec()) });
    }
    fn left_down(&mut self, double: u32) {
        self.call(f::LEFT_DOWN, self.objects.app, &[double]);
    }
    fn left_up(&mut self) {
        self.call(f::LEFT_UP, self.objects.app, &[]);
    }
    fn indicate_object(&mut self, object: u32, flag: u32) {
        self.call(f::INDICATE_OBJECT, self.objects.app, &[object, flag]);
    }
    fn drive_stop(&mut self) {
        self.call(f::DRIVE_STOP, self.objects.drive_150, &[]);
    }
    fn set_input_class(&mut self, class: i32, flag: u32) {
        if self.stub_set_input_class {
            self.call(f::SET_INPUT_CLASS, self.objects.app, &[class as u32, flag]);
        } else {
            crate::client_input::set_input_class(self, class, flag);
        }
    }
    fn middle_button(&mut self, _down: bool) {
        self.call(f::VOID_RETURN, self.objects.app, &[]);
    }
}

// --- ProcessInput's side ---------------------------------------------------------------------

/// The more function addresses ProcessInput's calls are logged under.
pub mod pf {
    pub const HANDLER: u32 = 0x007b_12c0;
    pub const PLAY_BACK: u32 = 0x007b_0e90;
    pub const INPUT_FRAME_TIME: u32 = 0x0072_fd90;
    pub const GET_EVENTS: u32 = 0x0072_fa80;
    pub const MOUSE_MOVE: u32 = 0x0041_2c00;
    pub const TOOLTIP_TIMER: u32 = 0x0041_3f90;
    pub const MOUSE_OVER: u32 = 0x007b_3a00;
    pub const EMPTY_IGNORE: u32 = 0x0078_d220;
    pub const ADD_IGNORE: u32 = 0x0078_d100;
    pub const SET_IGNORE: u32 = 0x0078_d280;
    pub const ABORT_FIRE_FORGET: u32 = 0x007f_0300;
    pub const LOCK_ORIENTATION: u32 = 0x0077_fc10;
    pub const ENGAGED_STATE: u32 = 0x0077_6ec0;
    pub const CLEAR_COMBAT_CAMERA: u32 = 0x007e_1630;
    pub const CREATURE_INPUT_STEP: u32 = 0x0076_cff0;
    pub const COMBAT_MESSAGE: u32 = 0x007e_5120;
    pub const ACCEL_TILT: u32 = 0x007f_3de0;
    pub const MINIGAME_AXES: u32 = 0x0083_d3b0;
    pub const MINIGAME_520: u32 = 0x0083_d520;
    pub const MINIGAME_4E0: u32 = 0x0083_d4e0;
    pub const MINIGAME_650: u32 = 0x0083_d650;
    pub const SET_MOUSE_POS: u32 = 0x0072_fc80;
    pub const POLL: u32 = 0x0072_f9d0;
    pub const MOUSE_TRAVEL: u32 = 0x0072_fd70;
    pub const MOUSE_RELATIVE: u32 = 0x0072_fdb0;
    pub const CONTROL_X: u32 = 0xf000_0000;
    pub const CONTROL_Y: u32 = 0xf000_0008;
    pub const CONTROL_WALK: u32 = 0xf000_0010;
    pub const CONTROL_FRAME: u32 = 0xf000_0028;
    pub const GUI_CONTROL_C: u32 = 0xf000_000c;
    pub const GUI_CONTROL_7C: u32 = 0xf000_007c;
}

/// What ProcessInput's getters answer: the scene's objects (their virtual methods by slot and their
/// fields by offset), the polls and the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub events_pending: bool,
    pub events: Vec<crate::client_input::EventEntry>,
    /// answer.
    pub moved: u32,
    pub capture_playback: bool,
    pub snapshot_difference: i32,
    pub module_107per: Option<bool>,
    pub gui_f4: u32,
    pub mouse_in_window: bool,
    pub manager_global: bool,
    pub control_under_mouse: u32,
    pub target_menu_part: u8,
    /// The GUI manager's mouse x and y (+0, +4) and its width and height.
    pub manager_mouse: (i32, i32),
    pub manager_size: (i16, i16),
    /// The camera's rays, one per call: the Gob and the point written; past the last, nothing hit
    /// and the point left (a placeable the ray ignores is behind it the next time).
    pub hits: Vec<(u32, [f32; 3])>,
    pub vcalls: std::collections::BTreeMap<(u32, u32), u32>,
    pub fields: std::collections::BTreeMap<(u32, u32), u32>,
    pub positions: std::collections::BTreeMap<u32, [f32; 3]>,
    pub reticles: std::collections::BTreeMap<u32, [f32; 3]>,
    pub thresholds: std::collections::BTreeMap<u32, f32>,
    pub animations: std::collections::BTreeMap<u32, u16>,
    pub server_placeables: std::collections::BTreeMap<u32, u32>,
    pub ignore_static: std::collections::BTreeMap<u32, u32>,
    pub servers: std::collections::BTreeMap<u32, u32>,
    pub hit_points: std::collections::BTreeMap<u32, i16>,
    pub corpses: Vec<u32>,
    /// The client objects by id.
    pub objects_by_id: std::collections::BTreeMap<u32, u32>,
    pub equipped_by: std::collections::BTreeMap<u32, u32>,
    pub module_minigame: u32,
    pub party_character: u32,
    pub sight: std::collections::BTreeMap<u32, u8>,
    pub camera_position: [f32; 3],
    pub main_interface_7c: (i32, u32),
    pub selectable_parents: std::collections::BTreeMap<u32, u32>,
    pub polls: std::collections::BTreeMap<(u32, u32), f32>,
    pub gui_holds_drive: bool,
    pub control_c: u32,
    pub behaviours: std::collections::BTreeMap<i32, u32>,
    pub behaviour_kinds: std::collections::BTreeMap<u32, u32>,
    pub camera_style: std::collections::BTreeMap<String, f32>,
    pub behaviour_floats: std::collections::BTreeMap<(u32, u32), f32>,
    pub drive_animation_blocked: u32,
    pub control_speed: f32,
    pub party_index: i32,
    pub member_message: u32,
    pub member_data: u32,
    pub mouse_travel: (f32, f32),
    pub aiming: bool,
    pub mouse_relative: (f32, f32),
    pub minigame_kind: u32,
    pub mouse_divisor: f32,
    pub capturing: bool,
}

impl crate::process_input::ProcessHost for Scripted {
    fn process(&mut self) -> &mut crate::process_input::Process {
        &mut self.process
    }
    fn vcall(&mut self, object: u32, slot: u32) -> u32 {
        self.scene.vcalls.get(&(object, slot)).copied().unwrap_or(0)
    }
    fn field(&self, object: u32, offset: u32) -> u32 {
        self.scene.fields.get(&(object, offset)).copied().unwrap_or(0)
    }
    fn handle_event(&mut self, event: u32, value: u32) -> u32 {
        self.call(pf::HANDLER, self.objects.app, &[event, value]);
        self.scene.moved
    }
    fn capture_playback(&self) -> bool {
        self.scene.capture_playback
    }
    fn play_back(&mut self) {
        self.call(pf::PLAY_BACK, self.objects.app, &[]);
    }
    fn snapshot_difference(&self) -> i32 {
        self.scene.snapshot_difference
    }
    fn input_frame_time(&mut self, seconds: f32) {
        self.call(pf::INPUT_FRAME_TIME, self.input_this(), &[seconds.to_bits()]);
    }
    fn module_is_107per(&self) -> Option<bool> {
        self.scene.module_107per
    }
    fn events_pending(&self) -> bool {
        self.scene.events_pending
    }
    fn get_events(&mut self, class: i32) -> Vec<crate::client_input::EventEntry> {
        self.call(pf::GET_EVENTS, self.input_this(), &[class as u32]);
        self.scene.events.clone()
    }
    fn capturing(&self) -> bool {
        self.scene.capturing
    }
    fn capture_event(&mut self, _index: u32) {}
    fn gui_f4(&self) -> u32 {
        self.scene.gui_f4
    }
    fn mouse_in_window(&self) -> bool {
        self.scene.mouse_in_window
    }
    fn manager_mouse_move(&mut self, x: i32, y: i32) {
        self.call(pf::MOUSE_MOVE, self.manager_this(), &[x as u32, y as u32]);
    }
    fn manager_global(&self) -> bool {
        self.scene.manager_global
    }
    fn reset_tooltip_timer(&mut self) {
        self.call(pf::TOOLTIP_TIMER, self.objects.manager_global, &[]);
    }
    fn control_under_mouse(&self) -> u32 {
        self.scene.control_under_mouse
    }
    fn set_control_under_mouse(&mut self, control: u32) {
        self.scene.control_under_mouse = control;
        self.writes.push(Write { object: self.objects.manager, offset: 8, value: control });
    }
    fn target_menu_part(&mut self, _control: u32) -> u8 {
        self.scene.target_menu_part
    }
    fn handle_mouse_over(&mut self, object: u32, point: [f32; 3], flag: u32) {
        let p = point.map(f32::to_bits);
        self.call(pf::MOUSE_OVER, self.objects.app, &[object, p[0], p[1], p[2], flag]);
    }
    fn set_sticky_target(&mut self, id: u32) {
        self.writes.push(Write { object: self.objects.main_interface, offset: 0x5958, value: id });
    }
    fn manager_mouse(&self) -> (i32, i32, i16) {
        (self.scene.manager_mouse.0, self.scene.manager_mouse.1, self.scene.manager_size.1)
    }
    fn empty_hit_ignore(&mut self) {
        self.call(pf::EMPTY_IGNORE, self.objects.app, &[]);
    }
    fn add_hit_ignore(&mut self, id: u32) {
        self.call(pf::ADD_IGNORE, self.objects.app, &[id]);
    }
    fn set_hit_ignore(&mut self) {
        self.call(pf::SET_IGNORE, self.objects.app, &[]);
    }
    fn camera_hit(&mut self, _x: i32, _y: i32, point: &mut [f32; 3]) -> u32 {
        if self.scene.hits.is_empty() {
            return 0;
        }
        let (gob, at) = self.scene.hits.remove(0);
        *point = at;
        gob
    }
    fn camera_position(&mut self) -> [f32; 3] {
        self.scene.camera_position
    }
    fn server_placeable(&self, placeable: u32) -> u32 {
        self.scene.server_placeables.get(&placeable).copied().unwrap_or(0)
    }
    fn ignore_static_hitcheck(&self, row: u32) -> u32 {
        self.scene.ignore_static.get(&row).copied().unwrap_or(0)
    }
    fn current_animation(&self, object: u32) -> u16 {
        self.scene.animations.get(&object).copied().unwrap_or(0)
    }
    fn server_of(&self, creature: u32) -> u32 {
        self.scene.servers.get(&creature).copied().unwrap_or(0)
    }
    fn hit_points(&mut self, server: u32) -> i16 {
        self.scene.hit_points.get(&server).copied().unwrap_or(0)
    }
    fn is_corpse(&self, id: u32) -> bool {
        self.scene.corpses.contains(&id)
    }
    fn object_by_id(&self, id: u32) -> u32 {
        self.scene.objects_by_id.get(&id).copied().unwrap_or(0)
    }
    fn equipped_by(&self, item: u32) -> u32 {
        self.scene.equipped_by.get(&item).copied().unwrap_or(0)
    }
    fn module_minigame(&self) -> u32 {
        self.scene.module_minigame
    }
    fn party_character(&self, _index: u32) -> u32 {
        self.scene.party_character
    }
    fn game_object(&self, id: u32) -> u32 {
        self.scene.objects_by_id.get(&id).copied().unwrap_or(0)
    }
    fn line_of_sight(&mut self, object: u32) -> u8 {
        self.scene.sight.get(&object).copied().unwrap_or(0)
    }
    fn reticle_point(&mut self, object: u32) -> [f32; 3] {
        self.scene.reticles.get(&object).copied().unwrap_or([0.0; 3])
    }
    fn sticky_threshold(&mut self, object: u32) -> f32 {
        self.scene.thresholds.get(&object).copied().unwrap_or(0.0)
    }
    fn position(&self, object: u32) -> [f32; 3] {
        self.scene.positions.get(&object).copied().unwrap_or([0.0; 3])
    }
    fn main_interface_7c(&self) -> (i32, u32) {
        self.scene.main_interface_7c
    }
    fn selectable_parent(&self, control: u32) -> u32 {
        self.scene.selectable_parents.get(&control).copied().unwrap_or(0)
    }
    fn control_deselect(&mut self, control: u32) {
        self.call(pf::GUI_CONTROL_C, control, &[0]);
        self.call(pf::GUI_CONTROL_7C, control, &[0]);
    }
    fn capture_position(&mut self, _position: [f32; 3]) {}
    fn poll(&mut self, event: u32, class: u32) -> f32 {
        self.call(pf::POLL, self.input_this(), &[event, class]);
        self.scene.polls.get(&(event, class)).copied().unwrap_or(0.0)
    }
    fn gui_holds_drive(&mut self) -> bool {
        self.scene.gui_holds_drive
    }
    fn control_c(&self) -> u32 {
        self.scene.control_c
    }
    fn camera_behaviour(&mut self, kind: i32) -> u32 {
        self.scene.behaviours.get(&kind).copied().unwrap_or(0)
    }
    fn behaviour_kind(&mut self, behaviour: u32) -> u32 {
        self.scene.behaviour_kinds.get(&behaviour).copied().unwrap_or(0)
    }
    fn set_pad_camera(&mut self, behaviour: u32, targets: [f32; 5]) {
        for (offset, value) in [(0x1c, targets[2]), (0x24, targets[3]), (0x18, targets[1]), (0x14, targets[0]), (0x28, targets[4])] {
            self.writes.push(Write { object: behaviour, offset, value: value.to_bits() });
        }
    }
    fn accel_tilt_camera(&mut self, amount: f32) {
        self.call(pf::ACCEL_TILT, self.module_this(), &[amount.to_bits()]);
    }
    fn control_x(&mut self, x: f32) {
        self.call(pf::CONTROL_X, self.objects.player_control, &[x.to_bits()]);
    }
    fn control_y(&mut self, y: f32) {
        self.call(pf::CONTROL_Y, self.objects.player_control, &[y.to_bits()]);
    }
    fn control_walk(&mut self, walk: u32) {
        self.call(pf::CONTROL_WALK, self.objects.player_control, &[walk]);
    }
    fn control_speed(&mut self) -> f32 {
        self.scene.control_speed
    }
    fn control_frame(&mut self, dt: f32) {
        self.call(pf::CONTROL_FRAME, self.objects.player_control, &[dt.to_bits()]);
    }
    fn mouse_travel(&mut self) -> (f32, f32) {
        self.call(pf::MOUSE_TRAVEL, self.input_this(), &[]);
        self.scene.mouse_travel
    }
    fn aiming(&self) -> bool {
        self.scene.aiming
    }
    fn camera_style(&self, column: &str) -> f32 {
        self.scene.camera_style.get(column).copied().unwrap_or(0.0)
    }
    fn behaviour_190(&self, behaviour: u32) -> f32 {
        self.scene.behaviour_floats.get(&(behaviour, 0x190)).copied().unwrap_or(0.0)
    }
    fn behaviour_194(&self, behaviour: u32) -> f32 {
        self.scene.behaviour_floats.get(&(behaviour, 0x194)).copied().unwrap_or(0.0)
    }
    fn set_behaviour_190(&mut self, behaviour: u32, value: f32) {
        self.scene.behaviour_floats.insert((behaviour, 0x190), value);
        self.writes.push(Write { object: behaviour, offset: 0x190, value: value.to_bits() });
    }
    fn set_behaviour_194(&mut self, behaviour: u32, value: f32) {
        self.scene.behaviour_floats.insert((behaviour, 0x194), value);
        self.writes.push(Write { object: behaviour, offset: 0x194, value: value.to_bits() });
    }
    fn drive_animation_blocked(&self, _creature: u32) -> u32 {
        self.scene.drive_animation_blocked
    }
    fn interrupt_actions(&mut self, creature: u32) {
        self.call(f::CLEAR_ALL_ACTIONS, creature, &[]);
        self.call(pf::ABORT_FIRE_FORGET, creature, &[0]);
        self.call(pf::LOCK_ORIENTATION, creature, &[crate::client_input::INVALID, 0]);
        self.call(pf::ENGAGED_STATE, creature, &[0]);
    }
    fn clear_combat_camera(&mut self, behaviour: u32) {
        self.call(pf::CLEAR_COMBAT_CAMERA, behaviour, &[]);
    }
    fn creature_input_step(&mut self, creature: u32) {
        self.call(pf::CREATURE_INPUT_STEP, creature, &[0, 0]);
    }
    fn party_index(&self, _id: u32) -> i32 {
        self.scene.party_index
    }
    fn member_message(&self, _index: i32) -> u32 {
        self.scene.member_message
    }
    fn set_combat_message(&mut self, _index: i32, message: u32) {
        self.call(pf::COMBAT_MESSAGE, self.scene.member_data, &[message]);
    }
    fn mouse_relative(&mut self) -> (f32, f32) {
        self.call(pf::MOUSE_RELATIVE, self.input_this(), &[0]);
        self.scene.mouse_relative
    }
    fn minigame_kind(&self, _minigame: u32) -> u32 {
        self.scene.minigame_kind
    }
    fn minigame_axes(&mut self, minigame: u32, axes: [f32; 3], dt: f32) {
        let a = axes.map(f32::to_bits);
        self.call(pf::MINIGAME_AXES, minigame, &[a[0], a[1], a[2], dt.to_bits()]);
    }
    fn minigame_520(&mut self, minigame: u32, a: f32, b: f32, dt: f32) {
        self.call(pf::MINIGAME_520, minigame, &[a.to_bits(), b.to_bits(), dt.to_bits()]);
    }
    fn minigame_4e0(&mut self, minigame: u32, a: f32, b: f32, dt: f32) {
        self.call(pf::MINIGAME_4E0, minigame, &[a.to_bits(), b.to_bits(), dt.to_bits()]);
    }
    fn minigame_650(&mut self, minigame: u32, dt: f32) {
        self.call(pf::MINIGAME_650, minigame, &[dt.to_bits()]);
    }
    fn mouse_divisor(&self) -> f32 {
        self.scene.mouse_divisor
    }
    fn input_class_now(&self) -> i32 {
        self.app.input_class
    }
    fn manager_size(&self) -> (i16, i16) {
        self.scene.manager_size
    }
    fn set_mouse_pos(&mut self, x: i32, y: i32, flag: u32) {
        self.call(pf::SET_MOUSE_POS, self.input_this(), &[x as u32, y as u32, flag]);
    }
}

// --- side ---------------------------------------------------------------------

/// The more function addresses calls are logged under.
pub mod cf {
    pub const LOOK_AXES: u32 = 0x0072_fde0;
    pub const TURN: u32 = 0x007f_4220;
    pub const MOUSE_TURN: u32 = 0x007f_3ea0;
    pub const MOUSE_TILT: u32 = 0x007f_3c70;
    pub const MOVE: u32 = 0x007f_4550;
    pub const SHAKE: u32 = 0x007f_aae0;
    pub const COMBAT_CAMERA: u32 = 0x007f_4610;
    pub const ZOOM_STEP: u32 = 0x007f_4c30;
    pub const APPLY_ZOOM: u32 = 0x007f_44b0;
    /// The module camera's virtual method (an axis: its two numbers logged).
    pub const CAMERA_AXIS: u32 = 0xf000_002c;
}

/// What getters answer (besides [`Scene`]'s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraScene {
    pub pause_difference: i64,
    /// (as the run leaves it).
    pub lock: u8,
    pub sensitivity: u8,
    pub edge: f32,
    pub window_active: bool,
    pub look_axes: (f32, f32),
    pub turn_sign: u32,
    pub tilt_sign: u32,
    pub fov: f32,
    /// as the run leaves it (None: not written).
    pub fov_scale: Option<f32>,
    /// The camera's virtual method answers: after (0x28, 0), after (0, 0x28).
    pub axes: [[f32; 3]; 2],
    /// answer.
    pub zoom_left: f32,
}
