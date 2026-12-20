use crate::aur_math::{dot, rotate};
use crate::behaviors::normalized;
use crate::camera_death::message_floats;
use crate::follow_state::{Q, V3, d, zdir};
use crate::head_turn::{fixed_order_mul, quaternion_pitch, quaternion_yaw, yaw_pitch_roll};

/// The block's size in words.
pub const NAVIGATE_WORDS: usize = 0x30 / 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NavigateCamera {
    /// : the turn, degrees a second (Message "turn"; the input functions −yaw × 60).
    pub turn: f32,
    /// : the tilt, degrees a second ("tilt").
    pub tilt: f32,
    pub speed: f32,
    pub raise: f32,
    pub strafe: f32,
    pub roll: f32,
    pub eased_roll: f32,
}

/// What the navigate camera asks of the world, in the game's order.
pub trait NavigateHost {
    /// CAurBehavior::Control.
    fn behavior_control(&mut self, dt: f32) -> bool;
    /// : the fly mode.
    fn fly(&mut self) -> bool;
    /// : the quaternion code's w = ±1 shortcut (1 in the game).
    fn snap(&mut self) -> bool;
    fn camera_position(&mut self) -> V3;
    fn camera_orientation(&mut self) -> Q;
    fn set_camera_position(&mut self, p: V3);
    fn set_camera_orientation(&mut self, q: Q);
}

/// vectorComponentMult: each component times `s`, a float.
fn times(v: V3, s: f32) -> V3 {
    v.map(|c| (d(s) * d(c)) as f32)
}

/// operator*: the sum of two vectors, each component a float.
fn plus(a: V3, b: V3) -> V3 {
    [(d(b[0]) + d(a[0])) as f32, (d(b[1]) + d(a[1])) as f32, (d(b[2]) + d(a[2])) as f32]
}

fn zero(v: V3) -> bool {
    v[0] == 0.0 && v[1] == 0.0 && v[2] == 0.0
}

impl NavigateCamera {
    pub fn new() -> NavigateCamera {
        NavigateCamera::default()
    }

    pub fn message(&mut self, text: &[u8]) {
        let keys: [(&[u8], &mut f32); 6] = [
            (b"turn", &mut self.turn),
            (b"tilt", &mut self.tilt),
            (b"speed", &mut self.speed),
            (b"raise", &mut self.raise),
            (b"strafe", &mut self.strafe),
            (b"roll", &mut self.roll),
        ];
        message_floats(text, keys);
    }

    /// The walk: the camera's Yaw and Pitch; a sign of −1 when the camera's z
    /// axis points up (its dot with Z at least 0), else 1; the yaw `turn × dt + yaw`, the pitch
    /// `tilt × sign × dt + pitch` (0 below 0), the two inputs cleared; with a speed or strafe the
    /// camera moves by YawPitchRoll(yaw, pitch − 90, Roll) turning (strafe, sign × speed, 0), times
    /// dt; then it turns to YawPitchRoll(yaw, pitch, Roll of its orientation now).
    pub fn control(&mut self, dt: f32, host: &mut impl NavigateHost) -> u32 {
        if !host.behavior_control(dt) {
            return 0;
        }
        if host.fly() {
            self.fly(dt, host);
            return 1;
        }
        let mut yaw = quaternion_yaw(host.camera_orientation());
        let mut pitch = quaternion_pitch(host.camera_orientation());
        let mut sign = 1.0f32;
        if dot(zdir(host.camera_orientation()), [0.0, 0.0, 1.0]) >= 0.0 {
            // `fmul -1.0`: an exact negation.
            sign = -sign;
        }
        yaw = (d(self.turn) * d(dt) + d(yaw)) as f32;
        self.turn = 0.0;
        let t = d(self.tilt) * d(sign) * d(dt) + d(pitch);
        pitch = if t < 0.0 { 0.0 } else { t as f32 };
        self.tilt = 0.0;
        let roll = crate::aur_math::roll(host.camera_orientation());
        let q = yaw_pitch_roll(yaw, (d(pitch) - 90.0) as f32, roll);
        let v = [self.strafe, (d(sign) * d(self.speed)) as f32, 0.0];
        if !zero(v) {
            let snap = host.snap();
            let moved = times(rotate(q, v, snap), dt);
            let at = plus(moved, host.camera_position());
            host.set_camera_position(at);
        }
        let roll = crate::aur_math::roll(host.camera_orientation());
        host.set_camera_orientation(yaw_pitch_roll(yaw, pitch, roll));
        1
    }

    /// The fly mode: the speed ×5, the strafe ×3, the tilt ×3.33 and the turn
    /// ×2.67 (floats); the orientation turned by YawPitchRoll(dt × turn, 0, 0) on its right, the
    /// turn cleared; by YawPitchRoll(0, −90, 0) on its left; the roll eased ((dt × 2 + 0.033) ×
    /// roll + (0.967 − dt × 2) × eased, both fields) and the orientation rolled by the eased roll
    /// less its Roll; tilted by −tilt × dt unless that would take its Pitch out of (−90, 90); the
    /// tilt cleared; that turn kept, then turned by YawPitchRoll(0, 90, 0), made unit
    /// and set; the camera moved by the kept turn of (strafe, −speed, 0) times dt, the two cleared.
    fn fly(&mut self, dt: f32, host: &mut impl NavigateHost) {
        self.speed = (d(self.speed) * 5.0) as f32;
        self.strafe = (d(self.strafe) * 3.0) as f32;
        self.tilt = (d(self.tilt) * 3.329_999_923_706_054_7) as f32;
        self.turn = (d(self.turn) * 2.670_000_076_293_945_3) as f32;
        let mut q = host.camera_orientation();
        q = fixed_order_mul(q, yaw_pitch_roll((d(dt) * d(self.turn)) as f32, 0.0, 0.0));
        self.turn = 0.0;
        q = fixed_order_mul(yaw_pitch_roll(0.0, -90.0, 0.0), q);
        let a = (d(dt) * 2.0 + 0.032_999_999_821_186_066) * d(self.roll);
        let b = (0.967_000_007_629_394_5 - d(dt) * 2.0) * d(self.eased_roll);
        self.roll = (a + b) as f32;
        self.eased_roll = self.roll;
        let roll = crate::aur_math::roll(q);
        q = fixed_order_mul(yaw_pitch_roll(0.0, 0.0, (d(self.roll) - d(roll)) as f32), q);
        let pitch = (d(quaternion_pitch(q)) - d(self.tilt) * d(dt)) as f32;
        if d(pitch) > -90.0 && d(pitch) < 90.0 {
            q = fixed_order_mul(yaw_pitch_roll(0.0, (d(dt) * -d(self.tilt)) as f32, 0.0), q);
        }
        self.tilt = 0.0;
        let kept = q;
        q = fixed_order_mul(yaw_pitch_roll(0.0, 90.0, 0.0), q);
        host.set_camera_orientation(normalized(q));
        let v = [self.strafe, -self.speed, 0.0];
        self.strafe = 0.0;
        self.speed = 0.0;
        if !zero(v) {
            let snap = host.snap();
            let moved = times(rotate(kept, v, snap), dt);
            let at = plus(moved, host.camera_position());
            host.set_camera_position(at);
        }
    }

    /// The fields as the block's words (the base the host's, 0).
    pub fn words(&self) -> [u32; NAVIGATE_WORDS] {
        let mut w = [0u32; NAVIGATE_WORDS];
        for (i, x) in [self.turn, self.tilt, self.speed, self.raise, self.strafe, self.roll, self.eased_roll].into_iter().enumerate() {
            w[0x14 / 4 + i] = x.to_bits();
        }
        w
    }

    /// The fields from a block's words.
    pub fn from_words(w: &[u32; NAVIGATE_WORDS]) -> NavigateCamera {
        let f = |offset: usize| f32::from_bits(w[offset / 4]);
        NavigateCamera { turn: f(0x14), tilt: f(0x18), speed: f(0x1c), raise: f(0x20), strafe: f(0x24), roll: f(0x28), eased_roll: f(0x2c) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        position: V3,
        orientation: Q,
        fly: bool,
        calls: Vec<&'static str>,
    }

    impl NavigateHost for Host {
        fn behavior_control(&mut self, _dt: f32) -> bool {
            true
        }
        fn fly(&mut self) -> bool {
            self.fly
        }
        fn snap(&mut self) -> bool {
            true
        }
        fn camera_position(&mut self) -> V3 {
            self.position
        }
        fn camera_orientation(&mut self) -> Q {
            self.orientation
        }
        fn set_camera_position(&mut self, p: V3) {
            self.position = p;
            self.calls.push("position");
        }
        fn set_camera_orientation(&mut self, q: Q) {
            self.orientation = q;
            self.calls.push("orientation");
        }
    }

    fn host(fly: bool) -> Host {
        Host { position: [0.0; 3], orientation: yaw_pitch_roll(0.0, 80.0, 0.0), fly, calls: Vec::new() }
    }

    #[test]
    fn the_turn_and_tilt_are_used_once() {
        let mut h = host(false);
        let mut c = NavigateCamera { turn: 30.0, tilt: 10.0, ..NavigateCamera::new() };
        c.control(0.5, &mut h);
        assert_eq!((c.turn, c.tilt), (0.0, 0.0));
        assert_eq!(h.calls, ["orientation"]);
        assert!((quaternion_yaw(h.orientation) - 15.0).abs() < 1e-3);
    }

    #[test]
    fn the_speed_moves_it_and_stays() {
        let mut h = host(false);
        let mut c = NavigateCamera { speed: 2.0, ..NavigateCamera::new() };
        c.control(0.5, &mut h);
        assert_eq!(h.calls, ["position", "orientation"]);
        assert_eq!(c.speed, 2.0);
        assert!(h.position.iter().map(|x| x * x).sum::<f32>() > 0.9);
    }

    #[test]
    fn the_fly_mode_clears_its_inputs() {
        let mut h = host(true);
        let mut c = NavigateCamera { turn: 10.0, tilt: 5.0, speed: 1.0, strafe: 1.0, roll: 20.0, ..NavigateCamera::new() };
        c.control(0.1, &mut h);
        assert_eq!((c.turn, c.tilt, c.speed, c.strafe), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(c.roll, c.eased_roll);
        assert_eq!(h.calls, ["orientation", "position"]);
    }

    #[test]
    fn message_keys() {
        let mut c = NavigateCamera::new();
        c.message(b"strafe 2.5");
        c.message(b"ROLL -4");
        assert_eq!((c.strafe, c.roll), (2.5, -4.0));
        assert_eq!(NavigateCamera::from_words(&c.words()), c);
    }
}
