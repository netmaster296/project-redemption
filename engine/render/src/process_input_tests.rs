use super::*;
use crate::client_input::{App, Globals};
use crate::client_input_script::{Objects, Scene, Scripted, View, f, pf};

const APP: u32 = 0x1000;
const MANAGER: u32 = 0x3000;
const INPUT: u32 = 0x4000;
const CONTROL: u32 = 0x7000;
const PAD: u32 = 0x5600;

fn client(view: View) -> Scripted {
    let mut s = Scripted::new(App::default(), Globals::default(), view, Objects::test());
    s.stub_set_input_class = true;
    s
}

fn calls(s: &Scripted) -> Vec<(u32, u32, Vec<u32>)> {
    s.calls.iter().map(|c| (c.function, c.this, c.args.clone())).collect()
}

/// The f32 the engine stores for (53 bits, then rounded).
fn sub32(a: f32, b: f32) -> f32 {
    (f64::from(a) - f64::from(b)) as f32
}

/// : a pad menu's event 1 first (the flag cleared); : a hold
/// above 0 counts down by the frame time and ends the frame (no frame time to CExoInput, nothing
/// polled); a hold of 0 or NaN (`test ah, 0x41`) lets the frame go on.
#[test]
fn the_pad_event_then_the_hold_off() {
    let mut s = client(View::default());
    s.globals.pad_event = 1;
    s.globals.hold = 0.5;
    process_input(&mut s, 0.1);
    assert_eq!(calls(&s), vec![(pf::HANDLER, APP, vec![1, 0x80])]);
    assert_eq!(s.globals.pad_event, 0);
    assert_eq!(s.globals.hold.to_bits(), sub32(0.5, 0.1).to_bits());
    for hold in [0.0f32, -1.0, f32::NAN] {
        let mut s = client(View { player_creature: false, ..View::default() });
        s.globals.hold = hold;
        s.scene.snapshot_difference = 33_000;
        process_input(&mut s, 0.1);
        // fild 33000; fdiv 1e6; fstp dword: to on CExoInput.
        assert_eq!(s.calls.first().map(|c| (c.function, c.this, c.args.clone())), Some((pf::INPUT_FRAME_TIME, INPUT, vec![((33_000f64 / 1e6) as f32).to_bits()])));
        assert_eq!(s.globals.hold.to_bits(), hold.to_bits());
    }
}

#[test]
fn the_frozen_flag_and_the_playback_end_the_frame() {
    let mut s = client(View::default());
    s.process.frozen = 1;
    process_input(&mut s, 0.1);
    assert!(s.calls.is_empty() && s.writes.is_empty());
    let mut s = client(View::default());
    s.scene.capture_playback = true;
    process_input(&mut s, 0.1);
    assert_eq!(calls(&s), vec![(pf::PLAY_BACK, APP, vec![])]);
}

#[test]
fn the_gui_state_s_history_and_order() {
    let mut s = client(View { gui_mode: 1, player_creature: false, module: false, module_camera: false, ..View::default() });
    let e = |event: u32, value: u32| crate::client_input::EventEntry { value, a: 0, b: 0, event };
    s.scene.events_pending = true;
    s.scene.events = vec![e(1, 1), e(2, 1), e(0x31, 1), e(0x2f, 1), e(0x30, 0)];
    process_input(&mut s, 0.1);
    assert_eq!(s.process.history_len, 4);
    assert_eq!(&s.process.history[..4], &[1, 2, 0x31, 0x31]);
    let events: Vec<(u32, Vec<u32>)> = s.calls.iter().filter(|c| matches!(c.function, pf::HANDLER | f::MANAGER_EVENT)).map(|c| (c.function, c.args.clone())).collect();
    assert_eq!(events, vec![(pf::HANDLER, vec![1, 1]), (f::MANAGER_EVENT, vec![0x2f, 1]), (f::MANAGER_EVENT, vec![0x31, 1]), (f::MANAGER_EVENT, vec![0x30, 0])]);
    // A full history drops its oldest.
    let mut s = client(View { gui_mode: 1, player_creature: false, module: false, ..View::default() });
    s.process.history = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19];
    s.process.history_len = 10;
    s.scene.events_pending = true;
    s.scene.events = vec![e(0x40, 1)];
    process_input(&mut s, 0.1);
    assert_eq!((s.process.history, s.process.history_len), ([11, 12, 13, 14, 15, 16, 17, 18, 19, 0x40], 10));
}

#[test]
fn a_gui_event_ends_the_free_look() {
    let mut s = client(View { camera_mode: 5, gui_mode: 1, player_creature: false, module: false, ..View::default() });
    s.app.mouse_x = 300;
    s.app.mouse_y = 200;
    s.scene.events_pending = true;
    s.scene.mouse_in_window = true;
    s.scene.events = vec![crate::client_input::EventEntry { value: 1, a: 0, b: 0, event: 0x27 }];
    process_input(&mut s, 0.1);
    assert_eq!(s.globals.reset_camera, 1);
    let mine: Vec<u32> = s.functions().into_iter().filter(|&x| x != pf::GET_EVENTS && x != pf::INPUT_FRAME_TIME).collect();
    assert_eq!(&mine[..4], &[f::RESTORE_CAMERA, f::SET_INPUT_CLASS, pf::MOUSE_MOVE, pf::MOUSE_OVER]);
    assert!(s.calls.iter().any(|c| c.function == pf::MOUSE_MOVE && c.this == MANAGER && c.args == vec![300, 200]));
}

#[test]
fn driving_drops_the_target_after_half_a_second() {
    let mut s = client(View { player_creature: false, ..View::default() });
    s.app.target = 5;
    s.process.drive_timer = 0.3;
    s.scene.control_c = 1;
    s.scene.control_speed = 0.25;
    process_input(&mut s, 0.1);
    assert_eq!((s.app.target, s.process.drive_timer.to_bits()), (5, ((f64::from(0.3f32) + f64::from(0.1f32)) as f32).to_bits()));
    process_input(&mut s, 0.1);
    assert_eq!((s.app.target, s.process.drive_timer), (INVALID, 0.0));
    let tail: Vec<(u32, u32, Vec<u32>)> = calls(&s).into_iter().rev().take(2).collect();
    assert_eq!(tail, vec![(pf::CONTROL_Y, CONTROL, vec![0]), (pf::CONTROL_X, CONTROL, vec![0])]);
    // Slower than 0.25, in combat mode or with the auto-pause's delay above 0: back to 0.
    for (speed, combat, delay) in [(0.2f32, 0, 0.0f32), (1.0, 1, 0.0), (1.0, 0, 0.5)] {
        let mut s = client(View { player_creature: false, ..View::default() });
        s.app.target = 5;
        s.app.combat_mode = combat;
        s.process.drive_timer = 0.45;
        s.process.auto_pause_delay = delay;
        s.scene.control_c = 1;
        s.scene.control_speed = speed;
        process_input(&mut s, 0.1);
        assert_eq!((s.app.target, s.process.drive_timer), (5, 0.0));
    }
}

#[test]
fn the_pad_camera_s_five_floats() {
    let mut s = client(View { camera_mode: 7, player_creature: false, ..View::default() });
    s.scene.control_c = 1;
    for (event, v) in [(7u32, 0.5f32), (8, -0.25), (0xc, 0.1), (0xd, 0.2)] {
        s.scene.polls.insert((event, 0), v);
    }
    s.scene.behaviours.insert(-1, PAD);
    s.scene.behaviour_kinds.insert(PAD, 0x1071);
    process_input(&mut s, 0.1);
    let (x, y, a, b) = (0.5f64, -0.25f64, f64::from(0.1f32), f64::from(0.2f32));
    let want = [(0x1c, (x * 10.0) as f32), (0x24, (y * 10.0) as f32), (0x18, (-a * 30.0) as f32), (0x14, (-b * 60.0) as f32), (0x28, (-x * b * 90.0) as f32)];
    let got: Vec<(u32, u32)> = s.writes.iter().filter(|w| w.object == PAD).map(|w| (w.offset, w.value)).collect();
    assert_eq!(got, want.iter().map(|&(o, v)| (o, v.to_bits())).collect::<Vec<_>>());
    let tail: Vec<(u32, Vec<u32>)> = s.calls.iter().rev().take(2).map(|c| (c.function, c.args.clone())).collect();
    assert_eq!(tail, vec![(pf::CONTROL_Y, vec![0]), (pf::CONTROL_X, vec![0])]);
}

/// The x87 unit's NaNs (the pad camera's floats with a NaN axis, the turret's `fmul -1.0`): `fchs`
/// flips a NaN's sign, `fmul` keeps the NaN operand's, of two NaNs with equal significands the
/// positive one, an invalid product of numbers the negative indefinite; keeps the
/// sign.
#[test]
fn the_x87_nan_rules() {
    use super::x87::{load, mul, neg, store};
    let nan = f32::from_bits(0x7fc0_0000);
    assert_eq!(store(mul(neg(load(nan)), 60.0)).to_bits(), 0xffc0_0000);
    assert_eq!(store(mul(load(nan), -1.0)).to_bits(), 0x7fc0_0000);
    assert_eq!(store(mul(mul(neg(load(0.5)), load(nan)), 90.0)).to_bits(), 0x7fc0_0000);
    assert_eq!(store(mul(neg(load(nan)), load(nan))).to_bits(), 0x7fc0_0000);
    assert_eq!(store(mul(f64::INFINITY, 0.0)).to_bits(), 0xffc0_0000);
    assert_eq!(store(load(f32::from_bits(0xffc0_0001))).to_bits(), 0xffc0_0001);
}

#[test]
fn the_swoop_s_axis() {
    let mut s = client(View { player_creature: false, player_control: false, ..View::default() });
    s.app.input_class = 1;
    s.scene.module_minigame = 0x5400;
    s.scene.minigame_kind = 1;
    s.scene.mouse_relative = (0.25, 0.0);
    s.scene.mouse_divisor = 30.0;
    s.scene.polls.insert((0x17, 1), 3.0);
    s.scene.manager_size = (800, 600);
    process_input(&mut s, 0.05);
    let axis = ((3.0f64 / 30.0 + 0.25) as f32).to_bits();
    let dt = 0.05f32.to_bits();
    let mine: Vec<(u32, Vec<u32>)> = s.calls.iter().filter(|c| c.this == 0x5400 || c.function == pf::SET_MOUSE_POS).map(|c| (c.function, c.args.clone())).collect();
    assert_eq!(mine, vec![(pf::MINIGAME_AXES, vec![axis, 0, 0, dt]), (pf::MINIGAME_520, vec![axis, 0, dt]), (pf::SET_MOUSE_POS, vec![400, 300, 1]), (pf::MINIGAME_650, vec![dt])]);
    // Beyond 1: 1.
    let mut s = client(View { player_creature: false, player_control: false, ..View::default() });
    s.scene = Scene { module_minigame: 0x5400, minigame_kind: 1, mouse_relative: (0.9, 0.0), mouse_divisor: 1.0, ..Scene::default() };
    s.scene.polls.insert((0x17, 1), 3.0);
    process_input(&mut s, 0.05);
    assert!(s.calls.iter().any(|c| c.function == pf::MINIGAME_AXES && c.args[0] == 1.0f32.to_bits()));
}
