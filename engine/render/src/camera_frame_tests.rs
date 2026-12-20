use super::*;
use crate::client_input::{App, Globals};
use crate::client_input_script::{CameraScene, Objects, Scripted, View, cf, pf};

const MODULE: u32 = 0x5000;
const INPUT: u32 = 0x4000;

fn client() -> Scripted {
    let mut s = Scripted::new(App::default(), Globals::default(), View::default(), Objects::test());
    s.scene.manager_size = (800, 600);
    s.scene.manager_mouse = (400, 300);
    s.scene.mouse_in_window = true;
    s.camera = CameraScene { pause_difference: 33_333, sensitivity: 50, edge: f32::from_bits(0x3a83_126f), window_active: true, fov: 55.0, ..CameraScene::default() };
    s
}

/// The calls on the module and the input, without the polls.
fn calls(s: &Scripted) -> Vec<(u32, u32, Vec<u32>)> {
    s.calls.iter().filter(|c| c.function != pf::POLL).map(|c| (c.function, c.this, c.args.clone())).collect()
}

fn bits(v: f32) -> u32 {
    v.to_bits()
}

/// : no client module, nothing.
#[test]
fn no_module_no_frame() {
    let mut s = client();
    s.view.module = false;
    camera_frame(&mut s, 0.1);
    assert!(s.calls.is_empty() && s.writes.is_empty());
}

#[test]
fn the_turn_axis_turns_the_camera() {
    let mut s = client();
    s.scene.polls.insert((0x11c, 0), 0.5);
    s.camera.look_axes = (0.0, 0.25);
    s.frame.b0 = 3.0;
    camera_frame(&mut s, 0.1);
    let pause = bits((33_333f64 / 1e6) as f32);
    assert_eq!(s.calls.iter().filter(|c| c.function == pf::POLL).count(), 4);
    assert_eq!(
        calls(&s),
        vec![
            (pf::MOUSE_TRAVEL, INPUT, vec![]),
            (cf::LOOK_AXES, INPUT, vec![]),
            (pf::ACCEL_TILT, MODULE, vec![bits(-0.25)]),
            (cf::TURN, MODULE, vec![bits(0.5), bits(0.1)]),
            (cf::MOVE, MODULE, vec![0, 0, 0]),
            (cf::SHAKE, MODULE, vec![pause]),
            (cf::COMBAT_CAMERA, MODULE, vec![pause]),
            (cf::ZOOM_STEP, MODULE, vec![pause, 0]),
        ]
    );
    assert_eq!((s.frame.b0, s.frame.zoom), (0.0, 0.0));
    assert!(s.writes.iter().any(|w| (w.object, w.offset, w.value) == (MODULE, 0x80, 0)));
    // The look x above -1 and not 0 replaces the turn axis (-1 at or below -1).
    let mut s = client();
    s.scene.polls.insert((0x11c, 0), 0.5);
    s.camera.look_axes = (-3.0, 0.0);
    s.camera.turn_sign = 1;
    camera_frame(&mut s, 0.1);
    assert!(s.calls.iter().any(|c| c.function == cf::TURN && c.args == vec![bits(1.0), bits(0.1)]));
}

/// The screen's edges: the mouse at x 2 (at or
/// left of the edge: +1) turns by sign (clear: -1) x 1, at y 599 (the bottom: -1)
/// tilts by sign x -1; at x 798 and y 1 the other way; not in mouse look; none while
/// the window isn't in front.
#[test]
fn the_mouse_at_the_edges() {
    let mut s = client();
    s.scene.manager_mouse = (2, 599);
    camera_frame(&mut s, 0.1);
    let mine: Vec<(u32, Vec<u32>)> = calls(&s).into_iter().filter(|c| matches!(c.0, cf::TURN | pf::ACCEL_TILT)).map(|c| (c.0, c.2)).collect();
    assert_eq!(mine, vec![(pf::ACCEL_TILT, vec![0x8000_0000]), (cf::TURN, vec![bits(-1.0), bits(0.1)]), (pf::ACCEL_TILT, vec![bits(1.0)])]);
    let mut s = client();
    s.scene.manager_mouse = (798, 1);
    s.camera.tilt_sign = 1;
    camera_frame(&mut s, 0.1);
    let mine: Vec<(u32, Vec<u32>)> = calls(&s).into_iter().filter(|c| matches!(c.0, cf::TURN | pf::ACCEL_TILT)).map(|c| (c.0, c.2)).collect();
    assert_eq!(mine, vec![(pf::ACCEL_TILT, vec![0x8000_0000]), (cf::TURN, vec![bits(1.0), bits(0.1)]), (pf::ACCEL_TILT, vec![bits(1.0)])]);
    let mut s = client();
    s.scene.manager_mouse = (2, 599);
    s.camera.window_active = false;
    camera_frame(&mut s, 0.1);
    assert!(s.calls.iter().any(|c| c.function == cf::MOUSE_TURN && c.args == vec![0, bits(0.1)]));
    assert!(!s.calls.iter().any(|c| c.function == cf::TURN));
}

/// Mouse look or the free look (camera mode 5): (sign x (sensitivity x
/// the mouse's x), dt) and (sign x (sensitivity x its y / 10)); the sensitivity 50 is
/// 50 / 100 x 45 + 10; the y reversed by the gameplay bit 4 (`fmul -1.0`), which also turns the
/// look y's tilt's sign; the gameplay bit 1 turns mouse look off again.
#[test]
fn mouse_look_turns_by_the_sensitivity() {
    let mut s = client();
    s.globals.mouse_look = 1;
    s.scene.mouse_travel = (2.0, -4.0);
    camera_frame(&mut s, 0.1);
    let sens = 50f64 / 100.0 * 45.0 + 10.0;
    let x = bits((-1.0 * (sens * 2.0)) as f32);
    let y = bits((-1.0 * (sens * -4.0 / 10.0)) as f32);
    assert!(s.calls.iter().any(|c| c.function == cf::MOUSE_TURN && c.args == vec![x, bits(0.1)]));
    assert!(s.calls.iter().any(|c| c.function == cf::MOUSE_TILT && c.args == vec![y]));
    let mut s = client();
    s.view.options_game = 1 << 4;
    s.view.camera_mode = 5;
    s.scene.mouse_travel = (0.0, -4.0);
    s.camera.look_axes = (0.0, 0.5);
    camera_frame(&mut s, 0.1);
    assert!(s.calls.iter().any(|c| c.function == pf::ACCEL_TILT && c.args == vec![bits(0.5)]));
    assert!(s.calls.iter().any(|c| c.function == cf::MOUSE_TILT && c.args == vec![bits((-1.0 * (sens * 4.0 / 10.0)) as f32)]));
    let mut s = client();
    s.globals.mouse_look = 1;
    s.view.options_game = 1 << 1;
    camera_frame(&mut s, 0.1);
    assert!(s.calls.iter().any(|c| c.function == cf::MOUSE_TURN && c.args == vec![0, bits(0.1)]));
    assert!(!s.calls.iter().any(|c| c.function == cf::MOUSE_TILT));
}

#[test]
fn the_zoom_the_fov_and_the_move_keys() {
    let mut s = client();
    s.frame.zoom = 1.0;
    s.camera.zoom_left = 0.5;
    s.frame.move_x = 1;
    s.frame.move_y = -2;
    s.camera.axes = [[0.25, 9.0, 9.0], [9.0, 0.75, 9.0]];
    s.app.combat_mode = 1;
    camera_frame(&mut s, 0.1);
    assert!(s.writes.iter().any(|w| (w.object, w.offset, w.value) == (MODULE, 0x104, 1)));
    let fov = (f64::from(55.0f32) * 0.200_000_002_980_232_24 / 15.0) as f32;
    assert_eq!(s.camera.fov_scale.map(bits), Some(bits(fov)));
    let mine: Vec<(u32, Vec<u32>)> = calls(&s).into_iter().filter(|c| matches!(c.0, cf::CAMERA_AXIS | cf::MOVE | cf::ZOOM_STEP | cf::APPLY_ZOOM | cf::COMBAT_CAMERA)).map(|c| (c.0, c.2)).collect();
    let pause = bits((33_333f64 / 1e6) as f32);
    assert_eq!(
        mine,
        vec![
            (cf::CAMERA_AXIS, vec![0x28, 0]),
            (cf::CAMERA_AXIS, vec![0, 0x28]),
            (cf::MOVE, vec![bits(0.25), bits(-1.5), 0]),
            (cf::ZOOM_STEP, vec![pause, bits(1.0)]),
            (cf::APPLY_ZOOM, vec![bits(0.5)]),
        ]
    );
    assert_eq!(s.frame.zoom, 0.0);
    // 0.0001 or less left: no.
    let mut s = client();
    s.frame.zoom = -1.0;
    s.camera.zoom_left = -0.0001;
    camera_frame(&mut s, 0.1);
    assert!(!s.calls.iter().any(|c| c.function == cf::APPLY_ZOOM));
}
