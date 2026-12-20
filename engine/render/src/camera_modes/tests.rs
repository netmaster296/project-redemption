use super::*;
use crate::follow_state::SavedCamera;

/// A host logging every call that changes something.
struct Host {
    mode: u8,
    camera: bool,
    node: bool,
    creature: bool,
    current: bool,
    data: Option<CameraFollow>,
    distance: f32,
    yaw: f32,
    pitch: f32,
    orientation: Q,
    position: V3,
    globals: MoveGlobals,
    scene: bool,
    player: Option<PlayerView>,
    stick: Option<StickCamera>,
    holder: Option<V3>,
    animating: bool,
    calls: Vec<String>,
}

impl Default for Host {
    fn default() -> Host {
        Host {
            mode: 3,
            camera: true,
            node: true,
            creature: true,
            current: true,
            data: None,
            distance: 8.0,
            yaw: 10.0,
            pitch: 45.0,
            orientation: [1.0, 0.0, 0.0, 0.0],
            position: [0.0; 3],
            globals: MoveGlobals::default(),
            scene: true,
            player: None,
            stick: None,
            holder: None,
            animating: false,
            calls: Vec::new(),
        }
    }
}

impl ModesHost for Host {
    fn options_camera_mode(&mut self) -> u8 {
        self.mode
    }
    fn set_camera_mode(&mut self, mode: u8) {
        self.mode = mode;
        self.calls.push(format!("SetCameraMode {mode}"));
    }
    fn has_camera(&mut self) -> bool {
        self.camera
    }
    fn view_node(&mut self, _id: u32) -> bool {
        self.node
    }
    fn view_creature(&mut self, _id: u32) -> bool {
        self.creature
    }
    fn creature_parts(&mut self, _id: u32) -> CameraCreatureParts {
        CameraCreatureParts { f68: 7, head: 1.5, offset: 0.25 }
    }
    fn clear_behaviour(&mut self) {
        self.calls.push("SetBehaviour none".into());
    }
    fn build(&mut self, built: Built) {
        self.calls.push(format!("build {built:?}"));
    }
    fn set_current(&mut self) {
        self.calls.push("SetBehaviour built".into());
    }
    fn follow_node(&mut self) {
        self.calls.push("follow node".into());
    }
    fn has_current(&mut self) -> bool {
        self.current
    }
    fn follow_data(&mut self) -> Option<&mut CameraFollow> {
        self.data.as_mut()
    }
    fn camera_distance(&mut self) -> f32 {
        self.distance
    }
    fn camera_yaw(&mut self) -> f32 {
        self.yaw
    }
    fn camera_pitch(&mut self) -> f32 {
        self.pitch
    }
    fn camera_orientation(&mut self) -> Q {
        self.orientation
    }
    fn camera_position(&mut self) -> V3 {
        self.position
    }
    fn set_camera_position(&mut self, p: V3) {
        self.position = p;
        self.calls.push(format!("SetPosition {p:?}"));
    }
    fn clip(&mut self) -> (f32, f32) {
        (0.1, 1000.0)
    }
    fn set_clip(&mut self, near: f32, far: f32) {
        self.calls.push(format!("clip {near} {far}"));
    }
    fn globals(&mut self) -> &mut MoveGlobals {
        &mut self.globals
    }
    fn has_area(&mut self) -> bool {
        self.scene
    }
    fn has_scene(&mut self) -> bool {
        self.scene
    }
    fn player(&mut self) -> Option<PlayerView> {
        self.player
    }
    fn has_stick(&mut self) -> bool {
        self.stick.is_some()
    }
    fn stick(&mut self) -> Option<&mut StickCamera> {
        self.stick.as_mut()
    }
    fn holder_position(&mut self) -> Option<V3> {
        self.holder
    }
    fn creature_position(&mut self, _id: u32) -> V3 {
        [3.0, 4.0, 9.0]
    }
    fn set_creature_direction(&mut self, _id: u32, direction: V3) {
        self.calls.push(format!("SetDirection {direction:?}"));
    }
    fn delete_hook(&mut self) {
        self.calls.push("delete hook".into());
    }
    fn hook_animating(&mut self) -> bool {
        self.animating
    }
}

fn player(facing: V3, animation: u16) -> PlayerView {
    PlayerView { position: [1.0, 2.0, 3.0], facing, f138: 0, animation }
}

#[test]
fn the_switch_builds_the_asked_camera_once() {
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields { last_mode: 3, ..ModeFields::default() });
    let mut h = Host { mode: 5, ..Host::default() };
    f.switch(&mut m, 0.03, &mut h);
    assert_eq!(h.calls, ["SetBehaviour none", "build FreeLook", "SetBehaviour built"]);
    assert_eq!(m.mode, 5);
    // Modes past 4 reach the copies of the camera's numbers.
    assert_eq!(m.f74, [8.0, 10.0, 45.0]);
    assert_eq!((f.last_mode, f.setup), (5, 1));
    // The same mode again builds nothing.
    h.calls.clear();
    f.switch(&mut m, 0.03, &mut h);
    assert!(h.calls.is_empty());
    // Back to the stick: the creature's parts, the eye height head + offset.
    h.mode = 3;
    f.switch(&mut m, 0.03, &mut h);
    assert_eq!(h.calls, ["build Stick(CameraCreatureParts { f68: 7, head: 1.5, offset: 0.25 })", "SetBehaviour built"]);
    // The stick mode stops before the copies.
    assert_eq!(f.last_mode, 5);
}

#[test]
fn the_switch_waits_for_the_node_and_skips_the_dialogue() {
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    let mut h = Host { mode: 7, node: false, ..Host::default() };
    f.switch(&mut m, 0.03, &mut h);
    assert!(h.calls.is_empty());
    assert_eq!(m.mode, 3);
    let mut h = Host { mode: 4, ..Host::default() };
    f.switch(&mut m, 0.03, &mut h);
    assert!(h.calls.is_empty());
    m.f8c = 1;
    let mut h = Host { mode: 7, ..Host::default() };
    f.switch(&mut m, 0.03, &mut h);
    assert!(h.calls.is_empty());
}

#[test]
fn the_follow_modes_follow_the_node_and_set_up_once() {
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    let mut h = Host { mode: 1, data: Some(CameraFollow::new([0.0; 3])), ..Host::default() };
    f.last_mode = 3;
    f.switch(&mut m, 0.03, &mut h);
    assert_eq!(h.calls, ["SetBehaviour none", "follow node", "clip 0.1 45"]);
    let data = h.data.unwrap();
    assert_eq!((data.min_dist, data.max_dist, data.min_pitch, data.max_pitch), (5.0, 20.0, 1.0, 50.0));
    assert_eq!((data.distance, data.pitch, data.offset), (20.0, 50.0, [0.0, 0.0, 1.0]));
    assert_eq!(h.globals.max_pitch, 50.0);
    assert_eq!(m.f64, [0.0, 0.0, 1.0]);
    assert_eq!(f.setup, 0);
    // Mode 2's numbers.
    let mut h = Host { mode: 2, data: Some(CameraFollow::new([0.0; 3])), player: Some(player([0.0, 1.0, 0.0], 0)), ..Host::default() };
    f.switch(&mut m, 0.03, &mut h);
    let data = h.data.unwrap();
    assert_eq!((data.min_dist, data.max_dist, data.max_pitch, m.f64[2]), (6.0, 6.0, 62.0, 2.0));
}

#[test]
fn mode_zero_swings_past_thirty_degrees() {
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    // The camera looks along +Y (Yaw 0), the player faces +X (Yaw -90): a gap of -90.
    let mut h = Host { mode: 0, data: Some(CameraFollow::new([0.0; 3])), player: Some(player([1.0, 0.0, 0.0], 0)), ..Host::default() };
    f.setup_near(&mut m, &mut h);
    assert_eq!(f.player_spot, [1.0, 2.0, 3.0]);
    assert_eq!(h.data.unwrap().turn, -90.0);
    assert_eq!((m.flags, f.swinging), (1, 1));
    // The turn this frame holds it.
    h.data.as_mut().unwrap().turn = 0.0;
    f.setup_near(&mut m, &mut h);
    assert_eq!((f.hold, f.swinging, h.data.unwrap().turn), (1, 0, 0.0));
    // A still animation lets the kept spot go and the hold with it.
    m.flags = 0;
    h.player = Some(player([1.0, 0.0, 0.0], 0x2712));
    f.setup_near(&mut m, &mut h);
    assert_eq!((f.keeping, f.swinging), (0, 1));
    // Twenty degrees doesn't start a swing.
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    let facing = [-(20f32.to_radians().sin()), 20f32.to_radians().cos(), 0.0];
    let mut h = Host { mode: 0, data: Some(CameraFollow::new([0.0; 3])), player: Some(player(facing, 0)), ..Host::default() };
    f.setup_near(&mut m, &mut h);
    assert_eq!((m.flags, f.swinging), (0, 0));
}

#[test]
fn mode_two_swings_five_times_the_gap() {
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    let facing = [-(20f32.to_radians().sin()), 20f32.to_radians().cos(), 0.0];
    let mut h = Host { mode: 2, yaw: 0.0, data: Some(CameraFollow::new([0.0; 3])), player: Some(player(facing, 0)), ..Host::default() };
    f.setup_close(&mut m, 0.01, &mut h);
    let turn = h.data.unwrap().turn;
    assert!((turn - 100.0).abs() < 1e-3, "{turn}");
    // A long frame would overshoot: the whole gap over dt.
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    let mut h = Host { mode: 2, yaw: 0.0, data: Some(CameraFollow::new([0.0; 3])), player: Some(player(facing, 0)), ..Host::default() };
    f.setup_close(&mut m, 1.0, &mut h);
    let turn = h.data.unwrap().turn;
    assert!((turn - 20.0).abs() < 1e-3, "{turn}");
}

#[test]
fn the_side_rule_turns_the_gap_back() {
    let f = ModeFields { side: 2, ..ModeFields::default() };
    let p = player([0.0, 1.0, 0.0], 0);
    assert_eq!(f.gap(100.0, 0.0, &p), -90.0);
    assert_eq!(f.gap(-100.0, 0.0, &p), -100.0);
    let f = ModeFields { side: 1, ..f };
    assert_eq!(f.gap(-100.0, 0.0, &p), 90.0);
    assert_eq!(f.gap(270.0, 0.0, &p), -90.0);
    let p = PlayerView { f138: 1, ..p };
    assert_eq!(f.gap(-100.0, 0.0, &p), -100.0);
}

#[test]
fn the_free_look_starts_from_the_stick() {
    let mut m = ModuleCamera::default();
    let mut stick = StickCamera::from_words(&[0; crate::follow_state::WORDS]);
    stick.style_row = 4;
    let mut h = Host { stick: Some(stick), holder: Some([3.0, 0.0, 1.0]), ..Host::default() };
    assert_eq!(start_free_look(&mut m, 9, &mut h), 1);
    assert_eq!(h.calls, ["SetDirection [0.0, 1.0, 0.0]", "build FreeLook", "SetCameraMode 5", "SetBehaviour built"]);
    assert_eq!(m.mode, 5);
    assert_eq!(m.saved.style_row, 4);
    // Without the creature, nothing.
    let mut h = Host { creature: false, ..Host::default() };
    assert_eq!(start_free_look(&mut m, 9, &mut h), 0);
    assert!(h.calls.is_empty());
}

#[test]
fn the_navigate_camera_needs_the_stick_in_the_stick_mode() {
    let mut m = ModuleCamera::default();
    let mut h = Host::default();
    assert_eq!(start_navigate(&mut m, &mut h), 0);
    let mut h = Host { stick: Some(StickCamera::from_words(&[0; crate::follow_state::WORDS])), ..Host::default() };
    assert_eq!(start_navigate(&mut m, &mut h), 1);
    assert_eq!(h.calls, ["build Navigate", "SetCameraMode 7", "SetBehaviour built"]);
    assert_ne!(m.saved, SavedCamera { ..ModuleCamera::default().saved });
    // In another mode it starts at once; stays for the switch.
    let mut h = Host { mode: 5, ..Host::default() };
    let mut m = ModuleCamera::default();
    assert_eq!(start_navigate(&mut m, &mut h), 1);
    assert_eq!(m.mode, 3);
}

#[test]
fn the_zoom_and_the_move() {
    let (mut m, mut f) = (ModuleCamera::default(), ModeFields::default());
    let mut h = Host { data: Some(CameraFollow::new([0.0; 3])), ..Host::default() };
    f.apply_zoom(&mut m, 2.0, &mut h);
    assert_eq!((h.data.unwrap().zoom, f.zoom, f.zooming, m.flags), (2.0, 2.0, 1, 1));
    let mut h = Host::default();
    let mut m = ModuleCamera::default();
    move_camera(&mut m, [0.001, 0.0, 0.0], &mut h);
    assert!(h.calls.is_empty());
    move_camera(&mut m, [0.1, 0.0, 0.0], &mut h);
    assert_eq!(h.calls, ["SetPosition [0.1, 0.0, 0.0]"]);
    assert_eq!(m.flags, 1);
}

#[test]
fn the_hook_helpers() {
    let mut m = ModuleCamera { hook: true, ..ModuleCamera::default() };
    let mut h = Host { animating: true, ..Host::default() };
    assert!(is_camera_animated(&m, &mut h));
    drop_hook(&mut m, &mut h);
    assert_eq!(h.calls, ["delete hook"]);
    assert!(!is_camera_animated(&m, &mut h));
    assert_eq!(holder_spot(&mut h), [0.0; 3]);
}

struct Bytes(Vec<u8>);

impl ServerCameraReader for Bytes {
    fn byte(&mut self) -> Option<u8> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }
    fn float(&mut self) -> Option<f32> {
        (self.0.len() >= 4).then(|| f32::from_le_bytes([self.0.remove(0), self.0.remove(0), self.0.remove(0), self.0.remove(0)]))
    }
}

#[test]
fn the_server_camera_message() {
    let mut body = vec![5u8];
    body.extend(std::f32::consts::FRAC_PI_2.to_le_bytes());
    body.extend(30f32.to_le_bytes());
    let message = read_server_camera(1, &mut Bytes(body)).unwrap();
    assert_eq!(message, ServerCamera::Facing { yaw: Some(std::f32::consts::FRAC_PI_2), distance: None, pitch: Some(30.0) });
    let texts = message.messages();
    assert_eq!(texts[1], "pitch 30.000000");
    assert!(texts[0].starts_with("yaw 0.0000") || texts[0].starts_with("yaw -0.0000"), "{texts:?}");
    assert_eq!(read_server_camera(2, &mut Bytes(vec![7])), Some(ServerCamera::Mode(7)));
    assert_eq!(read_server_camera(1, &mut Bytes(vec![1, 0])), None);
    // sprintf's %f (the Visual C runtime's) for an infinity and a NaN.
    let odd = ServerCamera::Facing { yaw: None, distance: Some(f32::INFINITY), pitch: Some(f32::NAN) };
    assert_eq!(odd.messages(), ["dist 1.#INF00", "pitch 1.#QNAN0"]);
}

/// A part swap's host.
struct Swap {
    calls: Vec<String>,
}

impl SwapHost for Swap {
    fn swap_dependency(&mut self) {
        self.calls.push("swap".into());
    }
    fn part_orientation(&mut self) -> Q {
        [1.0, 0.0, 0.0, 0.0]
    }
    fn camera_orientation(&mut self) -> Q {
        crate::head_turn::yaw_pitch_roll(40.0, 80.0, 0.0)
    }
    fn set_camera_orientation(&mut self, q: Q) {
        self.calls.push(format!("orientation yaw {:.3}", quaternion_yaw(q).abs()));
    }
    fn part_position(&mut self) -> V3 {
        [10.0, 20.0, 0.5]
    }
}

#[test]
fn the_stick_follows_another_part_behind_it() {
    let mut s = StickCamera::from_words(&[0; crate::follow_state::WORDS]);
    s.distance = 3.2;
    s.height = 0.45;
    s.turn = 5.0;
    let mut h = Swap { calls: Vec::new() };
    swap_followed(&mut s, true, &mut h);
    assert_eq!(h.calls, ["swap", "orientation yaw 0.000"]);
    // The part faces +Y: the spot 3.2 m along -Y from it, at HEIGHT itself.
    assert_eq!(s.last, [10.0, 16.8, 0.45]);
    assert_eq!(s.p50, s.last);
    assert_eq!(s.turn, 0.0);
    clear_stick_target(&mut s);
    assert_eq!(s.target, crate::follow_state::NO_TARGET);
}
