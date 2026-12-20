use crate::follow_state::{Q, Rk4, V3, d};
use crate::head_turn::{quaternion_yaw, yaw_pitch_roll};

/// The block's size in words.
pub const FREE_LOOK_WORDS: usize = 0xc4 / 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeLookCamera {
    pub followed: bool,
    /// : the camera object the behaviour was built on (its address or the saved block's +8).
    pub object: u32,
    pub f1c: u32,
    /// : the pitch, degrees from level (held to −look down..look up).
    pub pitch: f32,
    /// : AcclTiltCamera's tilt (the RK4's input; Control clears it).
    pub tilt_keys: f32,
    pub rotate_speed: f32,
    pub tilt_speed: f32,
    pub look_up: f32,
    pub look_down: f32,
    pub mouse_tilt: f32,
    pub f3c: Q,
    pub f4c: V3,
    pub f58: V3,
    pub f64: V3,
    pub yaw_offset: f32,
    pub pitch_offset: f32,
    /// : the creature's free look video effect (CSWCCreature::GetFreeLookVideoEffect).
    pub video_effect: u32,
    /// : the tilt keys' CSWRK4Acceleration (max 200, accel 500).
    pub rk4: Rk4,
}

/// What the free look camera asks of the world, in the game's order.
pub trait FreeLookHost {
    /// CAurBehavior::CAurBehavior's dependency on the followed part (AddDependency, the first
    /// constructor only).
    fn add_dependency(&mut self);
    fn style_table(&mut self) -> bool;
    fn module_style(&mut self) -> i32;
    /// C2DA::GetFLOATEntry by column name on camerastyle.2da: the float it stores.
    fn style_float(&mut self, row: i32, column: &str) -> f32;
    fn video_effect(&mut self, effect: u32);
    /// CAurBehavior::Control: false once the camera object is gone or runs another
    /// behaviour.
    fn behavior_control(&mut self, dt: f32) -> bool;
    /// CClientExoApp::HideMouse(0x20).
    fn hide_mouse(&mut self);
    /// The followed part's dispatch table (the node `name`'s position and orientation into the
    /// two, which hold (0, 0, 0) and (1, 0, 0, 0) at the first call): whether it found it.
    fn node(&mut self, name: &str, position: &mut V3, orientation: &mut Q) -> bool;
    fn set_camera_position(&mut self, p: V3);
    fn set_camera_orientation(&mut self, q: Q);
}

/// The saved settings the second constructor reads: +8 the camera object
/// the followed part, the video effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeLookSaved {
    pub object: u32,
    pub followed: bool,
    pub video_effect: u32,
}

impl FreeLookCamera {
    /// The fields of a block holding `fresh` (the allocation's leftovers) before a constructor.
    fn fresh(fresh: &[u32; FREE_LOOK_WORDS]) -> FreeLookCamera {
        FreeLookCamera::from_words(fresh)
    }

    pub fn new(fresh: &[u32; FREE_LOOK_WORDS], object: u32, effect: u32, host: &mut impl FreeLookHost) -> FreeLookCamera {
        let mut c = FreeLookCamera::fresh(fresh);
        c.followed = false;
        c.f3c = [1.0, 0.0, 0.0, 0.0];
        c.f4c = [0.0; 3];
        c.f58 = [0.0; 3];
        c.f64 = [0.0; 3];
        c.rk4 = Rk4::plain();
        c.object = object;
        host.add_dependency();
        c.followed = true;
        c.mouse_tilt = 0.0;
        c.tilt_keys = 0.0;
        c.pitch = 0.0;
        c.yaw_offset = 0.0;
        c.pitch_offset = 0.0;
        c.load_numbers(host);
        c.video_effect = effect;
        host.video_effect(effect);
        c.rk4.max = 200.0;
        c.rk4.accel = 500.0;
        c
    }

    pub fn restored(fresh: &[u32; FREE_LOOK_WORDS], saved: &FreeLookSaved, host: &mut impl FreeLookHost) -> FreeLookCamera {
        let mut c = FreeLookCamera::fresh(fresh);
        c.followed = false;
        c.f3c = [1.0, 0.0, 0.0, 0.0];
        c.f4c = [0.0; 3];
        c.f58 = [0.0; 3];
        c.f64 = [0.0; 3];
        c.rk4 = Rk4::plain();
        c.followed = saved.followed;
        c.object = saved.object;
        c.pitch = 0.0;
        c.mouse_tilt = 0.0;
        c.tilt_keys = 0.0;
        c.load_numbers(host);
        c.video_effect = saved.video_effect;
        host.video_effect(saved.video_effect);
        c.rk4.max = 200.0;
        c.rk4.accel = 500.0;
        c
    }

    pub fn load_numbers(&mut self, host: &mut impl FreeLookHost) {
        if !host.style_table() {
            self.rotate_speed = 60.0;
            self.tilt_speed = 60.0;
        }
        let row = host.module_style();
        self.tilt_speed = host.style_float(row, "FL_PC_TiltSpeed");
        self.rotate_speed = host.style_float(row, "FL_PC_RotateSpeed");
        self.look_up = host.style_float(row, "FL_LOOKUP");
        self.look_down = host.style_float(row, "FL_LOOKDOWN");
        self.rk4.max = if self.look_down < self.look_up { self.look_up } else { self.look_down };
    }

    pub fn control(&mut self, dt: f32, host: &mut impl FreeLookHost) -> u32 {
        if !host.behavior_control(dt) {
            return 1;
        }
        host.hide_mouse();
        let mut position: V3 = [0.0; 3];
        let mut orientation: Q = [1.0, 0.0, 0.0, 0.0];
        if !host.node("FreeLookHook", &mut position, &mut orientation) && !host.node("CameraHook", &mut position, &mut orientation) {
            host.node("root", &mut position, &mut orientation);
            position[2] = (d(position[2]) + 2.0) as f32;
        }
        host.set_camera_position(position);
        if self.mouse_tilt == 0.0 {
            let (_, displacement) = self.rk4.update([0.0, self.tilt_keys, 0.0], dt, [true, false, false, false]);
            self.pitch = (d(self.pitch) + d(displacement[1])) as f32;
            self.tilt_keys = 0.0;
        } else {
            self.pitch = (d(self.tilt_speed) * d(dt) * d(self.mouse_tilt) + d(self.pitch)) as f32;
            self.rk4.next_position = [0.0; 3];
            self.rk4.next_velocity = [0.0; 3];
            self.rk4.position = [0.0; 3];
            self.rk4.velocity = [0.0; 3];
        }
        let up = if d(self.pitch) < -180.0 { 360.0 } else { 0.0 };
        self.pitch = (up + d(self.pitch)) as f32;
        let down = if d(self.pitch) > 180.0 { 360.0 } else { 0.0 };
        self.pitch = (d(self.pitch) - down) as f32;
        if self.pitch < -self.look_down {
            self.pitch = -self.look_down;
        }
        if self.look_up < self.pitch {
            self.pitch = self.look_up;
        }
        let pitch = (d(self.pitch) + 90.0 + d(self.pitch_offset)) as f32;
        let yaw = (d(quaternion_yaw(orientation)) + d(self.yaw_offset)) as f32;
        host.set_camera_orientation(yaw_pitch_roll(yaw, pitch, 0.0));
        1
    }

    /// The fields as the block's words (the base, pointer and the RK4's dispatch table are the
    /// host's: is 1 when set, the others 0).
    pub fn words(&self) -> [u32; FREE_LOOK_WORDS] {
        let mut w = [0u32; FREE_LOOK_WORDS];
        let f = |x: f32| x.to_bits();
        let mut put = |offset: usize, value: u32| w[offset / 4] = value;
        put(0x14, self.followed as u32);
        put(0x18, self.object);
        put(0x1c, self.f1c);
        put(0x20, f(self.pitch));
        put(0x24, f(self.tilt_keys));
        put(0x28, f(self.rotate_speed));
        put(0x2c, f(self.tilt_speed));
        put(0x30, f(self.look_up));
        put(0x34, f(self.look_down));
        put(0x38, f(self.mouse_tilt));
        for i in 0..4 {
            put(0x3c + 4 * i, f(self.f3c[i]));
        }
        for i in 0..3 {
            put(0x4c + 4 * i, f(self.f4c[i]));
            put(0x58 + 4 * i, f(self.f58[i]));
            put(0x64 + 4 * i, f(self.f64[i]));
        }
        put(0x70, f(self.yaw_offset));
        put(0x74, f(self.pitch_offset));
        put(0x78, self.video_effect);
        put_rk4(&mut w, 0x7c, &self.rk4);
        w
    }

    /// The fields from a block's words (the inverse of [`FreeLookCamera::words`]).
    pub fn from_words(w: &[u32; FREE_LOOK_WORDS]) -> FreeLookCamera {
        let at = |offset: usize| w[offset / 4];
        let f = |offset: usize| f32::from_bits(at(offset));
        let v3 = |offset: usize| [f(offset), f(offset + 4), f(offset + 8)];
        FreeLookCamera {
            followed: at(0x14) != 0,
            object: at(0x18),
            f1c: at(0x1c),
            pitch: f(0x20),
            tilt_keys: f(0x24),
            rotate_speed: f(0x28),
            tilt_speed: f(0x2c),
            look_up: f(0x30),
            look_down: f(0x34),
            mouse_tilt: f(0x38),
            f3c: [f(0x3c), f(0x40), f(0x44), f(0x48)],
            f4c: v3(0x4c),
            f58: v3(0x58),
            f64: v3(0x64),
            yaw_offset: f(0x70),
            pitch_offset: f(0x74),
            video_effect: at(0x78),
            rk4: rk4_from(w, 0x7c),
        }
    }
}

/// An RK4's fields into a block's words at `at`.
pub(crate) fn put_rk4(w: &mut [u32], at: usize, r: &Rk4) {
    let mut put = |offset: usize, value: f32| w[(at + offset) / 4] = value.to_bits();
    for i in 0..3 {
        put(0x04 + 4 * i, r.last_input[i]);
        put(0x10 + 4 * i, r.velocity[i]);
        put(0x1c + 4 * i, r.position[i]);
        put(0x28 + 4 * i, r.next_velocity[i]);
        put(0x34 + 4 * i, r.next_position[i]);
    }
    put(0x40, r.max);
    put(0x44, r.accel);
}

/// A plain RK4 from a block's words at `at`.
pub(crate) fn rk4_from(w: &[u32], at: usize) -> Rk4 {
    let f = |offset: usize| f32::from_bits(w[(at + offset) / 4]);
    let v3 = |offset: usize| [f(offset), f(offset + 4), f(offset + 8)];
    Rk4 { last_input: v3(0x04), velocity: v3(0x10), position: v3(0x1c), next_velocity: v3(0x28), next_position: v3(0x34), max: f(0x40), accel: f(0x44), decel: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host with a creature whose nodes are listed, logging the calls.
    #[derive(Default)]
    struct Host {
        nodes: Vec<(&'static str, V3, Q)>,
        table: bool,
        calls: Vec<String>,
        other: bool,
    }

    impl FreeLookHost for Host {
        fn add_dependency(&mut self) {
            self.calls.push("depend".into());
        }
        fn style_table(&mut self) -> bool {
            self.table
        }
        fn module_style(&mut self) -> i32 {
            0
        }
        fn style_float(&mut self, _row: i32, column: &str) -> f32 {
            match column {
                "FL_PC_TiltSpeed" => 45.0,
                "FL_PC_RotateSpeed" => 90.0,
                "FL_LOOKUP" => 60.0,
                "FL_LOOKDOWN" => 70.0,
                _ => 0.0,
            }
        }
        fn video_effect(&mut self, effect: u32) {
            self.calls.push(format!("effect {effect}"));
        }
        fn behavior_control(&mut self, _dt: f32) -> bool {
            !self.other
        }
        fn hide_mouse(&mut self) {
            self.calls.push("hide".into());
        }
        fn node(&mut self, name: &str, position: &mut V3, orientation: &mut Q) -> bool {
            self.calls.push(format!("node {name}"));
            match self.nodes.iter().find(|n| n.0 == name) {
                Some(n) => {
                    *position = n.1;
                    *orientation = n.2;
                    true
                }
                None => false,
            }
        }
        fn set_camera_position(&mut self, p: V3) {
            self.calls.push(format!("position {p:?}"));
        }
        fn set_camera_orientation(&mut self, _q: Q) {
            self.calls.push("orientation".into());
        }
    }

    #[test]
    fn the_constructor_reads_the_style_and_sets_the_rk4() {
        let mut h = Host { table: true, ..Host::default() };
        let c = FreeLookCamera::new(&[0xcdcd_cdcd; FREE_LOOK_WORDS], 0x1234, 7, &mut h);
        assert_eq!(h.calls, ["depend", "effect 7"]);
        assert_eq!((c.tilt_speed, c.rotate_speed, c.look_up, c.look_down), (45.0, 90.0, 60.0, 70.0));
        // larger look is overwritten by the constructor's 200.
        assert_eq!((c.rk4.max, c.rk4.accel), (200.0, 500.0));
        assert_eq!(c.f1c, 0xcdcd_cdcd);
        assert_eq!(c.f3c, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(c.words()[0x1c / 4], 0xcdcd_cdcd);
    }

    #[test]
    fn the_restoring_constructor_leaves_the_offsets() {
        let mut h = Host::default();
        let mut fresh = [0u32; FREE_LOOK_WORDS];
        fresh[0x70 / 4] = 5f32.to_bits();
        let saved = FreeLookSaved { object: 9, followed: true, video_effect: 3 };
        let c = FreeLookCamera::restored(&fresh, &saved, &mut h);
        assert_eq!(h.calls, ["effect 3"]);
        assert_eq!(c.yaw_offset, 5.0);
        assert!(c.followed);
    }

    #[test]
    fn control_falls_back_to_the_root_two_metres_up() {
        let mut h = Host { nodes: vec![("root", [1.0, 2.0, 3.0], [1.0, 0.0, 0.0, 0.0])], ..Host::default() };
        let mut c = FreeLookCamera::new(&[0; FREE_LOOK_WORDS], 0, 0, &mut h);
        h.calls.clear();
        c.control(0.03, &mut h);
        assert_eq!(h.calls, ["hide", "node FreeLookHook", "node CameraHook", "node root", "position [1.0, 2.0, 5.0]", "orientation"]);
    }

    #[test]
    fn the_mouse_tilt_pitches_and_the_looks_hold_it() {
        let mut h = Host { nodes: vec![("FreeLookHook", [0.0; 3], [1.0, 0.0, 0.0, 0.0])], ..Host::default() };
        let mut c = FreeLookCamera::new(&[0; FREE_LOOK_WORDS], 0, 0, &mut h);
        c.mouse_tilt = 10.0;
        c.rk4.velocity = [1.0; 3];
        c.control(0.1, &mut h);
        // 45 × 0.1 × 10 = 45, held to the 60 up.
        assert_eq!(c.pitch, 45.0);
        assert_eq!(c.rk4.velocity, [0.0; 3]);
        c.control(0.1, &mut h);
        assert_eq!(c.pitch, 60.0);
        // -390 wraps to -30 (one 360 only); -1065 to -705, held to the 70 down.
        c.mouse_tilt = -100.0;
        c.control(0.1, &mut h);
        assert_eq!(c.pitch, -30.0);
        c.pitch = 60.0;
        c.mouse_tilt = -250.0;
        c.control(0.1, &mut h);
        assert_eq!(c.pitch, -70.0);
    }

    #[test]
    fn the_wrap_turns_a_negative_zero_positive() {
        let mut h = Host::default();
        let mut c = FreeLookCamera::new(&[0; FREE_LOOK_WORDS], 0, 0, &mut h);
        c.pitch = -0.0;
        c.look_down = 10.0;
        c.look_up = 10.0;
        c.control(0.0, &mut h);
        assert_eq!(c.pitch.to_bits(), 0);
    }

    #[test]
    fn another_behaviour_does_nothing() {
        let mut h = Host { other: true, ..Host::default() };
        let mut c = FreeLookCamera::new(&[0; FREE_LOOK_WORDS], 0, 0, &mut h);
        h.calls.clear();
        assert_eq!(c.control(0.1, &mut h), 1);
        assert!(h.calls.is_empty());
    }
}
