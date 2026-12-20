//! CClientExoAppInternal's input code as the game has it, offset for offset and step by step
//! : the events' handler
//! SetInputClass, the mouse's position, buttons, wheel and cursor, HideMouse and
//! ShowMouse, SetInputActive, and the event list's insert and delete that ProcessInput uses.

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The globals the input code shares (their addresses in the comments).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Globals {
    /// : mouse look, the right button (0x44) or Ctrl (0xdb / 0xdc) held.
    pub mouse_look: u32,
    pub left_held: u32,
    /// : Shift (0xdd / 0xde) held, the alternate actions.
    pub alternate: u32,
    /// : the pad's radial menu asked that the next Esc (0xdf) only clear it.
    pub swallow_escape: u8,
    pub pad_event: u8,
    pub hold: f32,
    /// : the camera is to go back to following (1); the free look's start clears it.
    pub reset_camera: u32,
    /// : the navigate camera's count (CSWGuiInGameMessages sets 1; Caps Lock starts
    /// the navigate camera instead of the free look while it is 1, then counts it up).
    pub navigate: u32,
    pub tilt_up: f32,
    pub tilt_down: f32,
}

/// CClientExoAppInternal's fields the ported functions read and write.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// : the input class (0 the scene, 1 a minigame, 2 a GUI, 3 a conversation, 4 the free
    /// look).
    pub input_class: i32,
    /// : the server creature waiting to become the player creature (SetInputClass(0)).
    pub pending_player: u32,
    /// : the target (SetLastTarget).
    pub target: u32,
    /// : the death sequence runs (GetControlledCharacterDead's screen).
    pub death: u32,
    /// : the client's combat mode.
    pub combat_mode: u32,
    pub mouse_x: i32,
    pub mouse_y: i32,
    /// : HideMouse's bits (the mouse is hidden while any is set).
    pub mouse_hidden: u32,
    /// : ShowMouse's wait (0.5 after bits 0x4a, -1 after 0x14; the cursor shows only at or
    /// below 0).
    pub mouse_wait: f32,
    pub drive_f8: u32,
    pub drive_fc: u32,
    pub drive_100: u32,
    pub drive_keys: [u32; 7],
}

impl Default for App {
    fn default() -> App {
        App {
            input_class: 0,
            pending_player: INVALID,
            target: INVALID,
            death: 0,
            combat_mode: 0,
            mouse_x: 0,
            mouse_y: 0,
            mouse_hidden: 0,
            mouse_wait: 0.0,
            drive_f8: 0,
            drive_fc: 0,
            drive_100: 0,
            drive_keys: [0; 7],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Minigame {
    pub player: bool,
    pub kind: u32,
}

/// What the input code reads of the client's other objects and calls on them. Getters (no
/// side effects in the engine) return the state they read; every other method is a call the engine
/// makes, in the order it makes it.
pub trait ClientApp {
    fn app(&mut self) -> &mut App;
    fn globals(&mut self) -> &mut Globals;

    // --- CClientOptions (this+4) ------------------------------------------------------------
    /// +0: bit 1 the hardware cursor (ShowMouse leaves the software one hidden then).
    fn options_flags(&self) -> u32;
    /// +8: the gameplay bits (bit 1 mouse look inverted, 3 and 4 the reversed Y axes).
    fn options_game(&self) -> u32;
    /// : the feedback and autopause bits (bit 16 "New Target Selected").
    fn options_feedback(&self) -> u32;
    /// : the camera mode (5 the free look, 7 the pad's).
    fn camera_mode(&self) -> u8;

    // --- CGuiInGame (internal field) and its main interface -------------------------------
    /// internal field isn't null.
    fn gui(&self) -> bool;
    /// : the in-game GUI's state (1 the HUD, 3 a menu screen up).
    fn gui_mode(&self) -> i32;
    /// : the menu screen up.
    fn gui_screen(&self) -> i32;
    /// : SetInputClass's flag (1 in class 2).
    fn gui_menu_up(&self) -> u32;
    fn set_gui_menu_up(&mut self, value: u32);
    /// : the GUI holds the keys (a modal screen).
    fn gui_busy(&self) -> u32;
    /// isn't null.
    fn main_interface(&self) -> bool;
    /// The main interface's (the "use this item on a party member" prompt) = 0.
    fn clear_use_item_prompt(&mut self);
    /// The main interface's virtual method (its input event: 0x3d for event 200, 0x3e for 0xc9).
    fn main_interface_event(&mut self, event: u32, value: u32);
    /// CGuiInGame::ShowSWInGameGui: nonzero when shown.
    fn show_in_game_gui(&mut self, screen: u32) -> u32;
    fn close_in_game_gui(&mut self, arg: u32) -> u32;
    fn switch_in_game_gui(&mut self, screen: u32);
    fn solo_mode(&mut self, arg: u32);
    /// CGuiInGame::SetSWGuiStatus.
    fn set_gui_status(&mut self, status: u32, flag: u32);
    fn party_changed(&mut self);
    fn quickload(&mut self);
    fn target_slot(&mut self, slot: u32, flag: u32);
    fn target_slot_next(&mut self, slot: u32);
    fn action_slot(&mut self, slot: u32, flag: u32);
    fn action_slot_next(&mut self, slot: u32);
    fn clear_one_action(&mut self);
    fn switch_weapons(&mut self, arg: u32);
    /// void_return on the main interface (event 0xfa).
    fn main_interface_noop(&mut self);
    fn message_box_allow_cancel(&mut self, allow: u32);
    fn message_box_callback(&mut self, a: u32, b: u32, c: u32);
    fn message_box_text(&mut self, strref: u32);
    fn add_message_box_panel(&mut self, a: u32, b: u32);

    // --- the GUI manager -------------------------------
    /// internal field isn't null.
    fn manager(&self) -> bool;
    /// : a modal panel up.
    fn manager_modal(&self) -> u32;
    fn manager_event(&mut self, event: u32, value: u32);
    /// CSWGuiManager::PlayGuiSound.
    fn play_gui_sound(&mut self, sound: u32);
    fn manager_right_down(&mut self);
    fn manager_right_up(&mut self);
    fn manager_wheel(&mut self, value: u32);
    fn set_software_cursor(&mut self, cursor: u32, a: u32, pressed: u32);
    fn hide_software_mouse(&mut self);
    fn show_software_mouse(&mut self);

    // --- CExoInput -------------------------------------------------------------
    /// isn't null.
    fn exo_input(&self) -> bool;
    /// CExoInput::ClearEvents.
    fn clear_events(&mut self);
    fn hold_event(&mut self, event: u32, ms: u32);
    /// CExoInput::SetMouseCursor: the hardware cursor; the cursor id the software one
    /// shows (an odd one's "down" image while pressed).
    fn exo_set_mouse_cursor(&mut self, cursor: u32, a: u32, pressed: u32) -> u32;
    fn exo_hide_mouse(&mut self);
    fn exo_show_mouse(&mut self);
    fn exo_refresh_mouse_cursor(&mut self, pressed: u32);
    fn exo_set_active(&mut self, active: u32);
    fn screen_size(&self) -> (i32, i32);

    fn module(&self) -> bool;
    /// CSWCModule::RestoreCamera (0x7f7220).
    fn restore_camera(&mut self);
    /// : the free look camera on the object.
    fn start_free_look(&mut self, object: u32);
    /// : the navigate camera.
    fn start_navigate(&mut self);
    /// The module's camera isn't null.
    fn module_camera(&self) -> bool;
    fn reset_follow_behaviour(&mut self, position: [f32; 3]) -> bool;
    /// The area isn't null.
    fn area(&self) -> bool;
    /// The area's minigame.
    fn minigame(&self) -> Option<Minigame>;
    fn minigame_input_a(&mut self);
    fn minigame_input_c(&mut self, arg: u32);
    fn minigame_input_b(&mut self, arg: u32);
    fn minigame_set_camera(&mut self);
    fn minigame_go(&mut self);
    fn area_input_tick(&mut self, arg: u32);
    fn app_minigame(&self) -> Option<u32>;

    // --- the player and the party ---------------------------------------------------------------
    /// CClientExoAppInternal::GetPlayerCreature.
    fn player_creature(&self) -> Option<u32>;
    /// The client creature's.
    fn creature_138(&self, creature: u32) -> u32;
    fn creature_30(&self, creature: u32) -> [f32; 3];
    /// CSWCCreature::GetServerCreature.
    fn server_creature(&self, creature: u32) -> Option<u32>;
    fn server_actions_empty(&self, server: u32) -> bool;
    /// CSWParty::GetPlayerCharacter of internal field (and of CClientExoApp::GetSWParty
    /// the same party).
    fn party_player_character(&self) -> Option<u32>;
    /// The client object's id (+4).
    fn object_id(&self, object: u32) -> u32;
    /// CSWCCreature::SwitchMode.
    fn switch_mode(&mut self, creature: u32, mode: u32);
    /// CSWCCreature::SetCombatMode.
    fn creature_set_combat_mode(&mut self, creature: u32, on: u32);
    /// CSWCObject::ClearAllActions (0x7f24c0).
    fn creature_clear_all_actions(&mut self, creature: u32);
    fn can_stealth(&self, creature: u32) -> bool;
    fn stealth(&mut self, creature: u32, a: u32, b: u32);
    /// CClientExoAppInternal::ChangeCharacterToNextLivingPartyMember.
    fn change_character(&mut self, a: u32, b: u32, c: u32);
    /// The server's player creature (CServerExoApp::GetPlayerCreatureId, then
    /// GetCreatureByGameObjectID ): its server id (+4), None for none.
    fn server_player_creature(&self) -> Option<u32>;
    /// ServerToClientObjectId.
    fn server_to_client_id(&self, id: u32) -> u32;
    fn set_player_creature(&mut self, id: u32);
    fn attach_player_to_area(&mut self);
    fn player_control(&self) -> bool;
    fn player_control_set_enabled(&mut self, on: u32);

    // --- the app's own calls ----------------------------------------------------------------------
    /// CClientExoAppInternal::GetPausedByCombat.
    fn paused_by_combat(&self) -> bool;
    /// CClientExoAppInternal::GetControlledCharacterDead.
    fn controlled_character_dead(&self) -> bool;
    fn auto_paused(&self) -> bool;
    fn set_paused_by_combat(&mut self, on: u32, reason: u32, c: u32);
    fn set_auto_paused(&mut self, on: u32, reason: u32);
    fn cycle_target(&mut self, back: u32, filter: u32);
    fn tutorial(&mut self, kind: u32, a: u32, b: u32, c: u32) -> u32;
    fn death_continue(&mut self);
    fn screenshot(&mut self);
    fn quicksave(&mut self);
    fn tooltips(&mut self, on: u32);
    fn flourish(&mut self);
    fn reset_drive_acceleration(&mut self);
    /// The app manager's first dword: the quick load is refused while it is set.
    fn quickload_blocked(&self) -> bool;
    fn get_default_actions(&mut self);
    fn first_default_action(&self) -> Option<(u32, u32)>;
    fn object_of(&self, id: u32) -> Option<u32>;
    /// The first default action's callback with its
    /// argument and the player character.
    fn run_default_action(&mut self, object: u32, arg: u32, player: u32);
    /// The module's GBL_QUIT_SWOOP set.
    fn quit_swoop(&mut self);
    fn left_down(&mut self, double: u32);
    fn left_up(&mut self);
    /// CClientExoAppInternal::IndicateObject.
    fn indicate_object(&mut self, object: u32, flag: u32);
    fn drive_stop(&mut self);

    /// CClientExoAppInternal::SetInputClass.
    fn set_input_class(&mut self, class: i32, flag: u32) {
        set_input_class(self, class, flag);
    }
    fn show_mouse(&mut self, bits: u32) {
        show_mouse(self, bits);
    }
    fn hide_mouse(&mut self, bits: u32) {
        hide_mouse(self, bits);
    }
    fn mouse_x_event(&mut self, x: i32) -> u32 {
        mouse_x(self, x)
    }
    fn mouse_y_event(&mut self, y: i32) -> u32 {
        mouse_y(self, y)
    }
    fn right_down(&mut self) {
        right_down(self);
    }
    fn right_up(&mut self) {
        right_up(self);
    }
    fn wheel(&mut self, value: u32) {
        wheel(self, value);
    }
    /// void_return on the app (the middle button's 0x45).
    fn middle_button(&mut self, _down: bool) {}
}

/// The block that recurs through : in the free look (the camera mode 5) the camera
/// goes back ( = 1, RestoreCamera, SetInputClass(0, 1)). True when it did.
fn leave_free_look<C: ClientApp + ?Sized>(c: &mut C) -> bool {
    if c.camera_mode() != 5 {
        return false;
    }
    c.globals().reset_camera = 1;
    c.restore_camera();
    c.set_input_class(0, 1);
    true
}

pub fn input_event<C: ClientApp + ?Sized>(c: &mut C, event: u32, value: u32) -> u32 {
    let mut out = 0u32;
    let on = value != 0;
    match event {
        // 200: the main interface's event 0x3d (the arrows' up, disabled in TSL's table).
        200 => {
            if c.gui() && c.gui_mode() == 1 && c.main_interface() {
                c.main_interface_event(0x3d, value);
            }
        }
        0xc9 => {
            if c.gui() && c.gui_mode() == 1 && c.main_interface() {
                c.main_interface_event(0x3e, value);
            }
        }
        3 | 4 | 0x49..=0x4c => {
            if on && c.app().death == 0 {
                leave_free_look(c);
            }
        }
        0xf | 0x48 => {
            if on {
                leave_free_look(c);
            }
        }
        // Tab (and the pad's 9): the next living party member.
        0xce | 9 => {
            if on {
                if !leave_free_look(c) {
                    c.change_character(0, 1, 1);
                    c.party_changed();
                }
                c.play_gui_sound(6);
            }
        }
        // V (and 0xa): the solo mode.
        0xcf | 0xa => {
            if on && !leave_free_look(c) && c.gui() && c.gui_menu_up() == 0 {
                c.solo_mode(0);
            }
        }
        // Esc (and 0xb): the GUI's event first, then the options.
        0xdf | 0xb => {
            if on {
                escape(c, event, value);
            }
        }
        0x50 => {
            if on {
                c.screenshot();
            }
        }
        // The pause key, 0xfd (and the pad's 2): the pause toggled.
        0xe0 | 0xfd | 2 => {
            if on {
                pause_key(c);
            }
        }
        // Caps Lock (and the pad's 1): the free look.
        0xd0 | 1 => free_look_key(c, value),
        // E (and 5) and Q (and 6).
        0xcd | 5 => {
            if on {
                select_key(c, 1, false);
            }
        }
        0xcc | 6 => {
            if on {
                select_key(c, 0, true);
            }
        }
        // U I P K L J M O: the in-game menu's screens.
        0xd1..=0xd8 => {
            if on {
                menu_key(c, event);
            }
        }
        // F4: the quick save.
        0xda => {
            if on {
                c.clear_events();
                c.reset_drive_acceleration();
                c.quicksave();
                c.hold_event(0x107, 1000);
            }
        }
        // F5: the quick load.
        0x107 => {
            if on && !c.quickload_blocked() {
                c.clear_events();
                let g = c.globals();
                g.left_held = 0;
                g.mouse_look = 0;
                c.reset_drive_acceleration();
                c.quickload();
            }
        }
        // G: stealth (on the party's player character as GetPlayerCharacter answers it, unchecked:
        // the engine calls on a null one too).
        0x108 => {
            if on
                && let Some(creature) = c.player_creature()
                && c.can_stealth(creature)
            {
                let pc = c.party_player_character().unwrap_or(0);
                c.stealth(pc, 0, 0);
            }
        }
        // Space: the pause toggled.
        0xf1 => {
            if on {
                pause_key(c);
            }
        }
        // X: the flourish.
        0xf2 => {
            if on {
                c.flourish();
            }
        }
        // H: switch weapons.
        0x109 => {
            if on {
                c.switch_weapons(0);
            }
        }
        // 0xd9 and 0x1a, 0x16 and 0x19: the minigame's buttons.
        0xd9 | 0x1a => {
            if on && let Some(m) = minigame_unpaused(c) {
                if m.kind == 2 {
                    c.minigame_input_a();
                } else {
                    c.minigame_input_c(0);
                }
            }
        }
        0x16 | 0x19 => {
            if on && let Some(m) = minigame_unpaused(c) {
                if m.kind == 2 {
                    c.minigame_input_a();
                } else {
                    c.minigame_input_b(0);
                }
            }
        }
        // Ctrl: mouse look while held.
        0xdb | 0xdc => c.globals().mouse_look = value,
        // Shift: the alternate actions while held.
        0xdd | 0xde => c.globals().alternate = value,
        // T: the tooltips while held.
        0xe1 => c.tooltips(u32::from(on)),
        // 4 5 7 6: the personal slots (Shift: their next entries).
        0xe8 | 0xea | 0xec | 0xee => {
            if on {
                let slot = match event {
                    0xe8 => 0,
                    0xea => 1,
                    0xec => 3,
                    _ => 2,
                };
                if c.globals().alternate == 0 {
                    c.action_slot(slot, 1);
                } else {
                    c.action_slot_next(slot);
                }
            }
        }
        // 1 2 3: the target menu's slots (Shift: their next entries).
        0xe2 | 0xe4 | 0xe6 => {
            if on {
                let slot = (event - 0xe2) / 2;
                if c.globals().alternate == 0 {
                    c.target_slot(slot, 1);
                } else {
                    c.target_slot_next(slot);
                }
            }
        }
        // R: the target's first default action.
        0xef => {
            if on && c.app().target != INVALID {
                c.get_default_actions();
                if let Some((object, arg)) = c.first_default_action() {
                    let pc = c.party_player_character().unwrap_or(0);
                    if let Some(o) = c.object_of(object) {
                        c.run_default_action(o, arg, pc);
                    }
                }
            }
        }
        // F: combat mode off (or the swoop race quit while paused in one).
        0xf0 => {
            if on {
                cancel_combat(c);
            }
        }
        // Y: one action off the queue; 0xfb the same; 0xfa nothing; 0xf6 .. 0xf9 and 0xfc only
        // read the main interface.
        0xf5 | 0xfb => {
            if on && c.gui() && c.main_interface() {
                c.clear_one_action();
            }
        }
        0xfa => {
            if on && c.gui() && c.main_interface() {
                c.main_interface_noop();
            }
        }
        // The mouse.
        0x41 => out |= c.mouse_x_event(value as i32),
        0x42 => out |= c.mouse_y_event(value as i32),
        0x43 => {
            if value == 0 {
                c.left_up();
            } else {
                c.left_down(u32::from(value == u32::MAX));
            }
        }
        0x44 => {
            if value == 0 {
                c.right_up();
            } else {
                c.right_down();
            }
        }
        0x45 => c.middle_button(value != 0),
        0x46 => c.wheel(value),
        // 0xb5: the GUI's own event, in input class 2.
        0xb5 if on && c.app().input_class == 2 => c.manager_event(event, value),
        _ => {}
    }
    out
}

/// The minigame cases' test: the module's area's minigame with its player, not paused.
fn minigame_unpaused<C: ClientApp + ?Sized>(c: &mut C) -> Option<Minigame> {
    if !c.module() || !c.area() || c.paused_by_combat() {
        return None;
    }
    c.minigame().filter(|m| m.player)
}

/// Esc (0xdf, 0xb): the GUI manager's event first; a swallowed one only clears the flag; out
/// of the free look, with the controlled character alive and no modal GUI, the menu up closes or
/// the options open (ShowSWInGameGui(7) in input class 0, with SetInputClass(2, 1) and the
/// tutorial 7); dead, the death screen goes on, or (no death screen) the "you are dead" box
/// 0xa684; when nothing took it, the manager's 0xb4.
fn escape<C: ClientApp + ?Sized>(c: &mut C, event: u32, value: u32) {
    let mut taken = false;
    c.manager_event(event, value);
    if c.globals().swallow_escape != 0 {
        c.globals().swallow_escape = 0;
        return;
    }
    if leave_free_look(c) {
        taken = true;
    }
    if !c.controlled_character_dead() {
        if c.gui_busy() == 0 && c.party_player_character().is_some() {
            if c.gui_mode() == 3 {
                if c.close_in_game_gui(0) != 0 {
                    c.set_input_class(0, 1);
                    taken = true;
                }
            } else if c.app().input_class == 0 && c.show_in_game_gui(7) != 0 {
                c.set_input_class(2, 1);
                c.tutorial(7, INVALID, INVALID, 0);
                taken = true;
            }
        }
    } else if c.app().death == 0 {
        c.message_box_allow_cancel(0);
        c.message_box_callback(0, 0, 0);
        c.message_box_text(0xa684);
        c.add_message_box_panel(1, 1);
        taken = true;
    } else {
        c.death_continue();
        taken = true;
    }
    if !taken {
        c.manager_event(0xb4, 1);
    }
}

/// The pause key and Space (0xe0, 0xfd, 2, 0xf1): out of the free look, SetPausedByCombat
/// toggled (reason 4), the automatic pause's bit cleared, and GUI sound 6 unless the pause just
/// went on and the tutorial 6 showed.
fn pause_key<C: ClientApp + ?Sized>(c: &mut C) {
    leave_free_look(c);
    let paused = c.paused_by_combat();
    c.set_paused_by_combat(u32::from(!paused), 4, 0);
    if c.auto_paused() {
        c.set_auto_paused(0, 0);
    }
    if paused || c.tutorial(6, INVALID, INVALID, 0) == 0 {
        c.play_gui_sound(6);
    }
}

/// Caps Lock (0xd0, the pad's 1): with a player creature whose is clear, the key down and
/// no death screen: out of the free look, with a server creature whose actions are done and the
/// game not paused, the free look starts on the player character (SetInputClass(4, 1)), or the
/// navigate camera while is 1; otherwise (or in the free look) the camera goes back.
fn free_look_key<C: ClientApp + ?Sized>(c: &mut C, value: u32) {
    let Some(creature) = c.player_creature() else { return };
    if c.creature_138(creature) != 0 || value == 0 || c.app().death != 0 {
        return;
    }
    if c.camera_mode() != 5
        && let Some(server) = c.server_creature(creature)
        && c.server_actions_empty(server)
        && !c.paused_by_combat()
    {
        c.globals().reset_camera = 0;
        if c.globals().navigate != 1 {
            let id = c.party_player_character().map_or(0, |pc| c.object_id(pc));
            c.start_free_look(id);
            c.set_input_class(4, 1);
        } else {
            c.start_navigate();
            c.globals().navigate += 1;
        }
        return;
    }
    leave_free_look(c);
}

/// Q (0xcc) and E (0xcd, (1,..)): the "use this item" prompt off, then out
/// of the free look the passive list cycled (filter 2 in combat mode), with SetAutoPaused(1, 8)
/// in combat mode under "New Target Selected". Q reads the main interface without testing the
/// in-game GUI (`q`): with none the engine would fault, here nothing is cleared.
fn select_key<C: ClientApp + ?Sized>(c: &mut C, back: u32, q: bool) {
    if (q || c.gui()) && c.main_interface() {
        c.clear_use_item_prompt();
    }
    if leave_free_look(c) {
        return;
    }
    let combat = c.app().combat_mode != 0;
    c.cycle_target(back, if combat { 2 } else { 0 });
    if c.app().combat_mode != 0 && c.options_feedback() >> 16 & 1 != 0 {
        c.set_auto_paused(1, 8);
    }
}

/// U I P K L J M O (0xd1 .. 0xd8): out of the free look, with the controlled character alive, no
/// modal GUI and no manager panel: in a menu (state 3) its own screen closes it (SetInputClass(0,
/// 1)) and another switches to that one; else the screen opens (SetInputClass(2, 1)). Dead, the
/// death screen goes on.
fn menu_key<C: ClientApp + ?Sized>(c: &mut C, event: u32) {
    leave_free_look(c);
    if !c.controlled_character_dead() {
        if c.gui_busy() == 0 && c.manager_modal() == 0 {
            let screen = event - 0xd1;
            if c.gui_mode() == 3 {
                if c.gui_screen() == screen as i32 {
                    if c.close_in_game_gui(0) != 0 {
                        c.set_input_class(0, 1);
                    }
                } else {
                    c.switch_in_game_gui(screen);
                }
            } else if c.show_in_game_gui(screen) != 0 {
                c.set_input_class(2, 1);
            }
        }
    } else if c.app().death != 0 {
        c.death_continue();
    }
}

/// F (0xf0): with no minigame, or one not paused, combat mode off and the player character's
/// actions cleared when the client is in combat mode; paused in the swoop race (kind 1), the race
/// quits (GBL_QUIT_SWOOP), the pause and the automatic pause off.
fn cancel_combat<C: ClientApp + ?Sized>(c: &mut C) {
    let minigame = c.app_minigame();
    if minigame.is_none() || !c.paused_by_combat() {
        if c.app().combat_mode != 0
            && let Some(pc) = c.party_player_character()
        {
            c.creature_set_combat_mode(pc, 0);
            c.creature_clear_all_actions(pc);
        }
    } else if minigame == Some(1) {
        c.quit_swoop();
        c.set_paused_by_combat(0, 4, 0);
        c.set_auto_paused(0, 0);
    }
}

pub fn mouse_x<C: ClientApp + ?Sized>(c: &mut C, x: i32) -> u32 {
    if c.app().mouse_x == x {
        return 0;
    }
    let (w, _) = c.screen_size();
    let a = c.app();
    a.mouse_x = x;
    a.mouse_x = if a.mouse_x < 0 { 0 } else { a.mouse_x };
    a.mouse_x = if a.mouse_x < w.wrapping_sub(1) { a.mouse_x } else { w.wrapping_sub(1) };
    1
}

pub fn mouse_y<C: ClientApp + ?Sized>(c: &mut C, y: i32) -> u32 {
    let (_, h) = c.screen_size();
    let flipped = h.wrapping_sub(y).wrapping_sub(1);
    let a = c.app();
    if a.mouse_y == flipped {
        return 0;
    }
    a.mouse_y = flipped;
    a.mouse_y = if a.mouse_y < 0 { 0 } else { a.mouse_y };
    a.mouse_y = if a.mouse_y < h.wrapping_sub(1) { a.mouse_y } else { h.wrapping_sub(1) };
    1
}

/// : the right button down: mouse look, the GUI
/// manager's right button down.
pub fn right_down<C: ClientApp + ?Sized>(c: &mut C) {
    c.globals().mouse_look = 1;
    c.manager_right_down();
}

pub fn right_up<C: ClientApp + ?Sized>(c: &mut C) {
    c.globals().mouse_look = 0;
    c.manager_right_up();
}

pub fn wheel<C: ClientApp + ?Sized>(c: &mut C, value: u32) {
    c.manager_wheel(value);
}

pub fn set_mouse_cursor<C: ClientApp + ?Sized>(c: &mut C, cursor: u32, a: u32, pressed: u32) {
    let mut cursor = cursor;
    if c.exo_input() {
        cursor = c.exo_set_mouse_cursor(cursor, a, pressed);
    }
    if c.manager() {
        c.set_software_cursor(cursor, a, pressed);
    }
}

pub fn hide_mouse<C: ClientApp + ?Sized>(c: &mut C, bits: u32) {
    let a = c.app();
    a.mouse_hidden |= bits;
    if a.mouse_hidden != 0 {
        if c.exo_input() {
            c.exo_hide_mouse();
        }
        if c.manager() {
            c.hide_software_mouse();
        }
    }
}

pub fn show_mouse<C: ClientApp + ?Sized>(c: &mut C, bits: u32) {
    let a = c.app();
    a.mouse_hidden &= !bits;
    if a.mouse_hidden != 0 {
        return;
    }
    if bits & 0x4a != 0 {
        a.mouse_wait = 0.5;
    }
    if bits & 0x14 != 0 {
        a.mouse_wait = -1.0;
    }
    // Not at or below 0 (a NaN wait too): the cursor stays hidden.
    let w = a.mouse_wait;
    if w > 0.0 || w.is_nan() {
        return;
    }
    c.exo_show_mouse();
    if c.manager() && c.options_flags() >> 1 & 1 == 0 {
        c.show_software_mouse();
    }
    let pressed = c.globals().left_held;
    c.exo_refresh_mouse_cursor(pressed);
}

pub fn restore_mouse_position_to(app: &mut App, x: i32, y: i32) {
    app.mouse_x = x;
    app.mouse_y = y;
}

/// - 1 (a minigame): with no minigame, the class before is set again; else IndicateObject(0, 0)
/// HideMouse(1), SetSWGuiStatus(2, 0), the minigame's camera and Go
/// - 2 (a GUI): with the HUD up, SetSWGuiStatus(3, 1) for `flag` and ShowMouse(1)
/// the in-game GUI's = 1
/// - 3 (a conversation): IndicateObject(0, 0).
pub fn set_input_class<C: ClientApp + ?Sized>(c: &mut C, class: i32, flag: u32) {
    if c.app().input_class == class {
        return;
    }
    let before = c.app().input_class;
    c.app().input_class = class;
    c.clear_events();
    match class {
        0 => {
            if c.app().pending_player != INVALID
                && let Some(server_id) = c.server_player_creature()
            {
                let id = c.server_to_client_id(server_id);
                c.set_player_creature(id);
                c.app().pending_player = INVALID;
                c.attach_player_to_area();
            }
            if c.module() && c.module_camera() {
                let position = match c.player_creature() {
                    Some(p) => c.creature_30(p),
                    None => [0.0; 3],
                };
                c.reset_follow_behaviour(position);
            }
            if let Some(p) = c.player_creature() {
                c.switch_mode(p, 1);
            }
            if c.player_control() {
                c.player_control_set_enabled(1);
            }
            c.show_mouse(1);
            if c.gui() {
                c.set_gui_status(4, 1);
            }
            c.set_gui_menu_up(0);
        }
        1 => {
            let minigame = if c.module() && c.area() { c.minigame() } else { None };
            if minigame.is_none() {
                c.set_input_class(before, 1);
            } else {
                c.indicate_object(0, 0);
                c.hide_mouse(1);
                if c.gui() {
                    c.set_gui_status(2, 0);
                }
                c.minigame_set_camera();
                c.minigame_go();
            }
        }
        2 => {
            if c.gui() && c.gui_mode() == 1 {
                if flag != 0 {
                    c.set_gui_status(3, 1);
                }
                c.show_mouse(1);
            }
            c.set_gui_menu_up(1);
        }
        3 => c.indicate_object(0, 0),
        _ => {}
    }
}

pub fn set_input_active<C: ClientApp + ?Sized>(c: &mut C, active: u32, clear: u32) {
    if c.exo_input() {
        c.exo_set_active(active);
    }
    if active == 0 {
        drop_drive_keys(c);
    }
    if clear != 0 {
        c.clear_events();
    }
    if active != 0 {
        c.show_mouse(0);
    }
}

pub fn drop_drive_keys<C: ClientApp + ?Sized>(c: &mut C) {
    let a = c.app();
    if a.drive_keys.iter().any(|&k| k != 0) {
        a.drive_keys = [0; 7];
        a.drive_100 = 1;
        a.drive_f8 = 0;
        a.drive_fc = 0;
        c.drive_stop();
    }
    if c.module() && c.area() {
        c.area_input_tick(0);
    }
}

pub fn find_entry<T>(list: &[T], test: Option<&dyn Fn(&T) -> bool>) -> i32 {
    let Some(test) = test else { return -1 };
    list.iter().position(test).map_or(-1, |i| i as i32)
}

/// One entry of GetEvents' list (16 bytes: the value at +0, two dwords, the event descriptor at
/// whose is the event).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventEntry {
    pub value: u32,
    pub a: u32,
    pub b: u32,
    pub event: u32,
}

pub fn insert_event(list: &mut Vec<EventEntry>, entry: EventEntry, at: usize) {
    let at = at.min(list.len());
    list.insert(at, entry);
}

pub fn remove_event(list: &mut Vec<EventEntry>, at: usize) {
    if at < list.len() {
        list.remove(at);
    }
}

#[cfg(test)]
#[path = "client_input_tests.rs"]
mod tests;
