use super::*;
use crate::client_input_script::{Objects, Scripted, View, f};

fn client(view: View) -> Scripted {
    let mut s = Scripted::new(App::default(), Globals::default(), view, Objects::test());
    s.stub_set_input_class = true;
    s
}

fn calls(s: &Scripted) -> Vec<(u32, u32, Vec<u32>)> {
    s.calls.iter().map(|c| (c.function, c.this, c.args.clone())).collect()
}

const APP: u32 = 0x1000;
const GUI: u32 = 0x2000;
const MI: u32 = 0x2100;
const MANAGER: u32 = 0x3000;
const INPUT: u32 = 0x4000;
const MODULE: u32 = 0x5000;
const PC: u32 = 0x6200;

#[test]
fn q_and_e_cycle_and_ask_the_new_target_pause() {
    let mut s = client(View::default());
    input_event(&mut s, 0xcc, 1);
    assert_eq!(calls(&s), vec![(f::CYCLE_TARGET, APP, vec![0, 0])]);
    assert_eq!(s.writes.len(), 1);
    assert_eq!((s.writes[0].object, s.writes[0].offset, s.writes[0].value), (MI, 0x15230, 0));
    let mut s = client(View { options_feedback: 1 << 16, ..View::default() });
    s.app.combat_mode = 1;
    input_event(&mut s, 0xcd, 1);
    assert_eq!(calls(&s), vec![(f::CYCLE_TARGET, APP, vec![1, 2]), (f::SET_AUTO_PAUSED, APP, vec![1, 8])]);
    // Released: nothing.
    let mut s = client(View::default());
    input_event(&mut s, 0xcc, 0);
    assert!(s.calls.is_empty() && s.writes.is_empty());
}

/// In the free look (camera mode 5) the keys that test for it put the camera back:
/// = 1, RestoreCamera, SetInputClass(0, 1); Q then cycles nothing.
#[test]
fn the_free_look_is_left_by_the_keys() {
    let mut s = client(View { camera_mode: 5, ..View::default() });
    input_event(&mut s, 0xcc, 1);
    assert_eq!(calls(&s), vec![(f::RESTORE_CAMERA, MODULE, vec![]), (f::SET_INPUT_CLASS, APP, vec![0, 1])]);
    assert_eq!(s.globals.reset_camera, 1);
    // Tab: the camera back, no party change, but the GUI sound all the same.
    let mut s = client(View { camera_mode: 5, ..View::default() });
    input_event(&mut s, 0xce, 1);
    assert_eq!(s.functions(), vec![f::RESTORE_CAMERA, f::SET_INPUT_CLASS, f::PLAY_GUI_SOUND]);
    // The pad's 3 and 4 test the death screen first.
    let mut s = client(View { camera_mode: 5, ..View::default() });
    s.app.death = 1;
    input_event(&mut s, 3, 1);
    assert!(s.calls.is_empty());
}

/// Tab (0xce): ChangeCharacterToNextLivingPartyMember(0, 1, 1) (the pushes 1, 1, 0), the main
/// interface's refresh, GUI sound 6.
#[test]
fn tab_changes_the_character_with_sound_6() {
    let mut s = client(View::default());
    input_event(&mut s, 0xce, 1);
    assert_eq!(calls(&s), vec![(f::CHANGE_CHARACTER, APP, vec![0, 1, 1]), (f::PARTY_CHANGED, GUI, vec![]), (f::PLAY_GUI_SOUND, MANAGER, vec![6])]);
}

/// Esc (0xdf): the GUI manager's event first; in input class 0 with the player character there
/// ShowSWInGameGui(7), SetInputClass(2, 1) and the tutorial 7 ((7, INVALID, INVALID
/// 0)); in another class nothing takes it and the manager gets 0xb4; a menu up (state 3) closes
/// a swallowed Esc only clears the flag; dead, the death screen goes on or the box 0xa684 shows.
#[test]
fn escape_opens_the_options_or_hands_the_gui_0xb4() {
    let mut s = client(View::default());
    input_event(&mut s, 0xdf, 1);
    assert_eq!(
        calls(&s),
        vec![(f::MANAGER_EVENT, MANAGER, vec![0xdf, 1]), (f::SHOW_GUI, GUI, vec![7]), (f::SET_INPUT_CLASS, APP, vec![2, 1]), (f::TUTORIAL, APP, vec![7, INVALID, INVALID, 0])]
    );
    let mut s = client(View::default());
    s.app.input_class = 2;
    input_event(&mut s, 0xdf, 1);
    assert_eq!(calls(&s), vec![(f::MANAGER_EVENT, MANAGER, vec![0xdf, 1]), (f::MANAGER_EVENT, MANAGER, vec![0xb4, 1])]);
    let mut s = client(View { gui_mode: 3, ..View::default() });
    input_event(&mut s, 0xdf, 1);
    assert_eq!(s.functions(), vec![f::MANAGER_EVENT, f::CLOSE_GUI, f::SET_INPUT_CLASS]);
    let mut s = client(View::default());
    s.globals.swallow_escape = 1;
    input_event(&mut s, 0xdf, 1);
    assert_eq!(s.functions(), vec![f::MANAGER_EVENT]);
    assert_eq!(s.globals.swallow_escape, 0);
    let mut s = client(View { dead: true, ..View::default() });
    input_event(&mut s, 0xdf, 1);
    assert_eq!(s.functions(), vec![f::MANAGER_EVENT, f::ALLOW_CANCEL, f::SET_CALLBACK, f::BOX_TEXT, f::ADD_PANEL]);
    assert_eq!(s.calls[3].args, vec![0xa684]);
    let mut s = client(View { dead: true, ..View::default() });
    s.app.death = 1;
    input_event(&mut s, 0xb, 1);
    assert_eq!(s.functions(), vec![f::MANAGER_EVENT, f::DEATH_CONTINUE]);
}

/// The pause key and Space: SetPausedByCombat(!paused, 4, 0), SetAutoPaused(0, 0) when the
/// automatic pause's bit is set, then GUI sound 6 unless the pause went on and the tutorial 6
/// showed.
#[test]
fn the_pause_toggles_with_the_tutorial_or_sound_6() {
    let mut s = client(View::default());
    input_event(&mut s, 0xf1, 1);
    assert_eq!(calls(&s), vec![(f::SET_PAUSED_BY_COMBAT, APP, vec![1, 4, 0]), (f::TUTORIAL, APP, vec![6, INVALID, INVALID, 0]), (f::PLAY_GUI_SOUND, MANAGER, vec![6])]);
    let mut s = client(View { tutorial: 1, ..View::default() });
    input_event(&mut s, 0xe0, 1);
    assert_eq!(s.functions(), vec![f::SET_PAUSED_BY_COMBAT, f::TUTORIAL]);
    let mut s = client(View { paused: true, auto_paused: true, ..View::default() });
    input_event(&mut s, 0xfd, 1);
    assert_eq!(calls(&s), vec![(f::SET_PAUSED_BY_COMBAT, APP, vec![0, 4, 0]), (f::SET_AUTO_PAUSED, APP, vec![0, 0]), (f::PLAY_GUI_SOUND, MANAGER, vec![6])]);
}

#[test]
fn caps_lock_starts_the_free_look() {
    let mut s = client(View::default());
    s.globals.reset_camera = 1;
    input_event(&mut s, 0xd0, 1);
    assert_eq!(calls(&s), vec![(f::START_FREE_LOOK, MODULE, vec![0x7ff0_0001]), (f::SET_INPUT_CLASS, APP, vec![4, 1])]);
    assert_eq!(s.globals.reset_camera, 0);
    let mut s = client(View::default());
    s.globals.navigate = 1;
    input_event(&mut s, 1, 1);
    assert_eq!(s.functions(), vec![f::START_NAVIGATE]);
    assert_eq!(s.globals.navigate, 2);
    for view in [View { server_actions_empty: false, ..View::default() }, View { paused: true, ..View::default() }, View { creature_138: 1, ..View::default() }, View { player_creature: false, ..View::default() }] {
        let mut s = client(view);
        input_event(&mut s, 0xd0, 1);
        assert!(s.calls.is_empty(), "{view:?}");
    }
    let mut s = client(View::default());
    input_event(&mut s, 0xd0, 0);
    assert!(s.calls.is_empty());
    // In the free look, Caps Lock puts the camera back.
    let mut s = client(View { camera_mode: 5, ..View::default() });
    input_event(&mut s, 0xd0, 1);
    assert_eq!(s.functions(), vec![f::RESTORE_CAMERA, f::SET_INPUT_CLASS]);
}

/// Ctrl (0xdb/0xdc) and Shift (0xdd/0xde) store the value as it comes; T (0xe1) passes 1 or 0.
#[test]
fn the_held_keys_store_their_state() {
    let mut s = client(View::default());
    input_event(&mut s, 0xdb, 1);
    input_event(&mut s, 0xde, 7);
    assert_eq!((s.globals.mouse_look, s.globals.alternate), (1, 7));
    input_event(&mut s, 0xdc, 0);
    assert_eq!(s.globals.mouse_look, 0);
    input_event(&mut s, 0xe1, 5);
    input_event(&mut s, 0xe1, 0);
    assert_eq!(calls(&s), vec![(f::TOOLTIPS, APP, vec![1]), (f::TOOLTIPS, APP, vec![0])]);
}

/// F4 (0xda): ClearEvents, ResetDriveAcceleration, the quick save, the quick load held off 1 s
/// F5 (0x107): ClearEvents, the left button and mouse look cleared
/// ResetDriveAcceleration, the quick load, refused while the app manager's says so.
#[test]
fn quicksave_and_quickload() {
    let mut s = client(View::default());
    input_event(&mut s, 0xda, 1);
    assert_eq!(calls(&s), vec![(f::CLEAR_EVENTS, INPUT, vec![]), (f::RESET_DRIVE, APP, vec![]), (f::QUICKSAVE, APP, vec![]), (f::HOLD_EVENT, INPUT, vec![0x107, 1000])]);
    let mut s = client(View::default());
    s.globals.mouse_look = 1;
    s.globals.left_held = 1;
    input_event(&mut s, 0x107, 1);
    assert_eq!(s.functions(), vec![f::CLEAR_EVENTS, f::RESET_DRIVE, f::QUICKLOAD]);
    assert_eq!((s.globals.mouse_look, s.globals.left_held), (0, 0));
    let mut s = client(View { quickload_blocked: true, ..View::default() });
    input_event(&mut s, 0x107, 1);
    assert!(s.calls.is_empty());
}

/// The menu keys (0xd1 .. 0xd8): ShowSWInGameGui(n) and SetInputClass(2, 1); with a menu up its
/// own key closes it, another switches; nothing with a modal GUI or a manager panel.
#[test]
fn the_menu_keys() {
    let mut s = client(View::default());
    input_event(&mut s, 0xd3, 1);
    assert_eq!(calls(&s), vec![(f::SHOW_GUI, GUI, vec![2]), (f::SET_INPUT_CLASS, APP, vec![2, 1])]);
    let mut s = client(View { gui_mode: 3, gui_screen: 2, ..View::default() });
    input_event(&mut s, 0xd3, 1);
    assert_eq!(s.functions(), vec![f::CLOSE_GUI, f::SET_INPUT_CLASS]);
    let mut s = client(View { gui_mode: 3, gui_screen: 1, ..View::default() });
    input_event(&mut s, 0xd8, 1);
    assert_eq!(calls(&s), vec![(f::SWITCH_GUI, GUI, vec![7])]);
    for view in [View { gui_busy: 1, ..View::default() }, View { manager_modal: 1, ..View::default() }] {
        let mut s = client(view);
        input_event(&mut s, 0xd1, 1);
        assert!(s.calls.is_empty());
    }
}

/// R (0xef): with a target, GetDefaultActions, then the first entry's callback on its object
/// with its argument and the player character.
#[test]
fn r_runs_the_first_default_action() {
    let mut s = client(View { default_action: Some((0x55, 0x3ea)), ..View::default() });
    s.app.target = 0x55;
    input_event(&mut s, 0xef, 1);
    assert_eq!(calls(&s), vec![(f::GET_DEFAULT_ACTIONS, APP, vec![]), (f::DEFAULT_ACTION_CALLBACK, 0x9010, vec![0x3ea, PC])]);
    let mut s = client(View { default_action: Some((0x55, 0x3ea)), object_found: false, ..View::default() });
    s.app.target = 0x55;
    input_event(&mut s, 0xef, 1);
    assert_eq!(s.functions(), vec![f::GET_DEFAULT_ACTIONS]);
    let mut s = client(View::default());
    input_event(&mut s, 0xef, 1);
    assert!(s.calls.is_empty());
}

/// F (0xf0): in combat mode, the player character's SetCombatMode(0) and ClearAllActions; paused
/// in the swoop race, GBL_QUIT_SWOOP, SetPausedByCombat(0, 4, 0) and SetAutoPaused(0, 0).
#[test]
fn f_ends_combat_mode_or_quits_the_race() {
    let mut s = client(View::default());
    s.app.combat_mode = 1;
    input_event(&mut s, 0xf0, 1);
    assert_eq!(calls(&s), vec![(f::SET_COMBAT_MODE, PC, vec![0]), (f::CLEAR_ALL_ACTIONS, PC, vec![])]);
    let mut s = client(View { paused: true, minigame: Some(Minigame { player: true, kind: 1 }), ..View::default() });
    s.app.combat_mode = 1;
    input_event(&mut s, 0xf0, 1);
    assert_eq!(s.functions(), vec![f::SET_VALUE_BOOLEAN, f::SET_PAUSED_BY_COMBAT, f::SET_AUTO_PAUSED]);
    assert_eq!(s.calls[0].text.as_deref(), Some(&b"GBL_QUIT_SWOOP"[..]));
    let mut s = client(View { paused: true, minigame: Some(Minigame { player: true, kind: 2 }), ..View::default() });
    input_event(&mut s, 0xf0, 1);
    assert!(s.calls.is_empty());
}

#[test]
fn the_slot_keys() {
    let mut s = client(View::default());
    for e in [0xe2, 0xe4, 0xe6, 0xe8, 0xea, 0xec, 0xee] {
        input_event(&mut s, e, 1);
    }
    let want: Vec<(u32, u32, Vec<u32>)> = vec![
        (f::TARGET_SLOT, MI, vec![0, 1]),
        (f::TARGET_SLOT, MI, vec![1, 1]),
        (f::TARGET_SLOT, MI, vec![2, 1]),
        (f::ACTION_SLOT, MI, vec![0, 1]),
        (f::ACTION_SLOT, MI, vec![1, 1]),
        (f::ACTION_SLOT, MI, vec![3, 1]),
        (f::ACTION_SLOT, MI, vec![2, 1]),
    ];
    assert_eq!(calls(&s), want);
    let mut s = client(View::default());
    s.globals.alternate = 1;
    input_event(&mut s, 0xe4, 1);
    input_event(&mut s, 0xee, 1);
    assert_eq!(calls(&s), vec![(f::TARGET_SLOT_NEXT, MI + 0xcc, vec![1]), (f::ACTION_SLOT_NEXT, MI, vec![2])]);
}

/// / : the position held to the screen (y flipped: height - y - 1)
/// "moved" only on a change.
#[test]
fn the_mouse_position_is_held_to_the_screen() {
    let mut s = client(View { screen: (800, 600), ..View::default() });
    assert_eq!(input_event(&mut s, 0x41, 100), 1);
    assert_eq!(input_event(&mut s, 0x41, 100), 0);
    assert_eq!(input_event(&mut s, 0x41, 5000), 1);
    assert_eq!(s.app.mouse_x, 799);
    assert_eq!(input_event(&mut s, 0x41, (-3i32) as u32), 1);
    assert_eq!(s.app.mouse_x, 0);
    assert_eq!(input_event(&mut s, 0x42, 0), 1);
    assert_eq!(s.app.mouse_y, 599);
    assert_eq!(input_event(&mut s, 0x42, 0), 0);
    assert_eq!(input_event(&mut s, 0x42, 700), 1);
    assert_eq!(s.app.mouse_y, 0);
    // The comparison is with the stored value before the clamp: x stored 799, 5000 again moves.
    assert_eq!(input_event(&mut s, 0x41, 5000), 1);
}

/// The buttons: 0x43 down, up; 0x44 mouse look and the
/// manager's right button; 0x46 the manager's wheel.
#[test]
fn the_buttons_and_the_wheel() {
    let mut s = client(View::default());
    input_event(&mut s, 0x43, u32::MAX);
    input_event(&mut s, 0x43, 1);
    input_event(&mut s, 0x43, 0);
    input_event(&mut s, 0x44, 1);
    assert_eq!(s.globals.mouse_look, 1);
    input_event(&mut s, 0x44, 0);
    input_event(&mut s, 0x46, 0x78);
    assert_eq!(
        calls(&s),
        vec![
            (f::LEFT_DOWN, APP, vec![1]),
            (f::LEFT_DOWN, APP, vec![0]),
            (f::LEFT_UP, APP, vec![]),
            (f::MANAGER_RIGHT_DOWN, MANAGER, vec![]),
            (f::MANAGER_RIGHT_UP, MANAGER, vec![]),
            (f::MANAGER_WHEEL, MANAGER, vec![0x78]),
        ]
    );
    assert_eq!(s.globals.mouse_look, 0);
}

#[test]
fn set_input_class_by_class() {
    let mut s = client(View { server_player: Some(0x44), creature_30: [1.0, 2.0, 3.0], ..View::default() });
    s.stub_set_input_class = false;
    s.app.input_class = 2;
    s.app.pending_player = 0x12;
    set_input_class(&mut s, 0, 1);
    assert_eq!(s.app.input_class, 0);
    assert_eq!(s.app.pending_player, INVALID);
    assert_eq!(
        s.functions(),
        vec![f::CLEAR_EVENTS, f::SET_PLAYER_CREATURE, f::ATTACH_PLAYER, f::SWITCH_MODE, f::SET_ENABLED, f::EXO_SHOW_MOUSE, f::SHOW_SOFTWARE_MOUSE, f::EXO_REFRESH_CURSOR, f::SET_GUI_STATUS]
    );
    let behaviour: Vec<(u32, u32)> = s.writes.iter().filter(|w| w.object == 0x5200).map(|w| (w.offset, w.value)).collect();
    assert_eq!(behaviour, vec![(0x180, 0), (0x184, 1.0f32.to_bits()), (0x188, 2.0f32.to_bits()), (0x18c, 3.0f32.to_bits())]);
    assert_eq!(s.view.gui_menu_up, 0);
    // The same class: nothing.
    let n = s.calls.len();
    set_input_class(&mut s, 0, 1);
    assert_eq!(s.calls.len(), n);
    // Class 2 from the HUD.
    let mut s = client(View::default());
    s.stub_set_input_class = false;
    set_input_class(&mut s, 2, 1);
    assert_eq!(s.functions(), vec![f::CLEAR_EVENTS, f::SET_GUI_STATUS, f::EXO_SHOW_MOUSE, f::SHOW_SOFTWARE_MOUSE, f::EXO_REFRESH_CURSOR]);
    assert_eq!(s.calls[1].args, vec![3, 1]);
    assert_eq!(s.view.gui_menu_up, 1);
    // Class 1 without a minigame: back to the class before (the recursion's own ClearEvents).
    let mut s = client(View::default());
    s.stub_set_input_class = false;
    s.app.input_class = 3;
    set_input_class(&mut s, 1, 0);
    assert_eq!(s.app.input_class, 3);
    assert_eq!(s.functions(), vec![f::CLEAR_EVENTS, f::CLEAR_EVENTS, f::INDICATE_OBJECT]);
    // Class 1 with one: IndicateObject(0, 0), HideMouse(1), SetSWGuiStatus(2, 0), the camera, Go.
    let mut s = client(View { minigame: Some(Minigame { player: true, kind: 1 }), ..View::default() });
    s.stub_set_input_class = false;
    set_input_class(&mut s, 1, 1);
    assert_eq!(s.functions(), vec![f::CLEAR_EVENTS, f::INDICATE_OBJECT, f::EXO_HIDE_MOUSE, f::HIDE_SOFTWARE_MOUSE, f::SET_GUI_STATUS, f::MINIGAME_SET_CAMERA, f::MINIGAME_GO]);
    assert_eq!(s.app.mouse_hidden, 1);
}

/// ShowMouse: the bits cleared; 0x4a sets the wait 0.5 (no showing), 0x14 -1; the software mouse
/// stays hidden with the hardware cursor (CClientOptions +0 bit 1); HideMouse hides while any bit
/// is set.
#[test]
fn show_and_hide_mouse() {
    let mut s = client(View::default());
    hide_mouse(&mut s, 4);
    assert_eq!(s.functions(), vec![f::EXO_HIDE_MOUSE, f::HIDE_SOFTWARE_MOUSE]);
    s.calls.clear();
    show_mouse(&mut s, 2);
    assert!(s.calls.is_empty(), "bit 4 still set");
    show_mouse(&mut s, 4);
    assert_eq!(s.functions(), vec![f::EXO_SHOW_MOUSE, f::SHOW_SOFTWARE_MOUSE, f::EXO_REFRESH_CURSOR]);
    s.calls.clear();
    show_mouse(&mut s, 2);
    assert_eq!(s.app.mouse_wait, 0.5);
    assert!(s.calls.is_empty());
    show_mouse(&mut s, 0x10);
    assert_eq!(s.app.mouse_wait, -1.0);
    let mut s = client(View { options_flags: 2, ..View::default() });
    s.globals.left_held = 1;
    show_mouse(&mut s, 1);
    assert_eq!(calls(&s), vec![(f::EXO_SHOW_MOUSE, INPUT, vec![]), (f::EXO_REFRESH_CURSOR, INPUT, vec![1])]);
    // NaN never shows.
    let mut s = client(View::default());
    s.app.mouse_wait = f32::NAN;
    show_mouse(&mut s, 1);
    assert!(s.calls.is_empty());
}

/// SetMouseCursor: the hardware cursor answers the id the software one gets.
#[test]
fn set_mouse_cursor_hands_the_hardware_answer_on() {
    let mut s = client(View { cursor: 0x0c, ..View::default() });
    set_mouse_cursor(&mut s, 0x0b, 0, 1);
    assert_eq!(calls(&s), vec![(f::EXO_SET_CURSOR, INPUT, vec![0x0b, 0, 1]), (f::SET_SOFTWARE_CURSOR, MANAGER, vec![0x0c, 0, 1])]);
    let mut s = client(View { exo_input: false, ..View::default() });
    set_mouse_cursor(&mut s, 0x0b, 0, 1);
    assert_eq!(calls(&s), vec![(f::SET_SOFTWARE_CURSOR, MANAGER, vec![0x0b, 0, 1])]);
}

/// SetInputActive's pair: inactive, the drive keys dropped (with the drive's stop message only
/// when one was down) and the area's; active, ShowMouse(0).
#[test]
fn set_input_active_drops_the_drive_keys() {
    let mut s = client(View::default());
    s.app.drive_keys[3] = 1;
    s.app.drive_f8 = 9;
    set_input_active(&mut s, 0, 1);
    assert_eq!(s.app.drive_keys, [0; 7]);
    assert_eq!((s.app.drive_100, s.app.drive_f8), (1, 0));
    assert_eq!(s.functions(), vec![f::EXO_SET_ACTIVE, f::DRIVE_STOP, f::AREA_INPUT_TICK, f::CLEAR_EVENTS]);
    let mut s = client(View::default());
    set_input_active(&mut s, 1, 0);
    assert_eq!(s.functions(), vec![f::EXO_SET_ACTIVE, f::EXO_SHOW_MOUSE, f::SHOW_SOFTWARE_MOUSE, f::EXO_REFRESH_CURSOR]);
}

#[test]
fn the_event_list_and_the_search() {
    let e = |n| EventEntry { value: n, a: 0, b: 0, event: n };
    let mut list = vec![e(1), e(2), e(3)];
    insert_event(&mut list, e(9), 1);
    assert_eq!(list.iter().map(|x| x.event).collect::<Vec<_>>(), vec![1, 9, 2, 3]);
    remove_event(&mut list, 0);
    assert_eq!(list.iter().map(|x| x.event).collect::<Vec<_>>(), vec![9, 2, 3]);
    assert_eq!(find_entry(&list, Some(&|x: &EventEntry| x.event == 2)), 1);
    assert_eq!(find_entry(&list, Some(&|x: &EventEntry| x.event == 7)), -1);
    assert_eq!(find_entry::<EventEntry>(&list, None), -1);
}
