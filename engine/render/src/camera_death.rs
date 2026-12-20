//! CSWCameraDeath: the camera that circles the
//! fallen leader. It swings round the target at m_speedYaw degrees a second, easing its yaw, pitch
//! and distance toward the wanted ones by a share of the gap each frame (m_logYaw, m_logPitch
//! m_logDistance), its eye rising to 0.75 m and easing toward; a wall between the eye and
//! the camera pulls it in to the wall a quarter metre off.

use crate::follow_state::{Q, V3, d, zdir};
use crate::head_turn::{quaternion_pitch, quaternion_yaw, yaw_pitch_roll};

/// The block's size in words.
pub const DEATH_WORDS: usize = 0x40 / 4;

/// The death camera's fields. The CAurBehavior base and the SafePointer
/// pointer are the host's; `target` says whether is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathCamera {
    /// set: the target (the dead leader's part).
    pub target: bool,
    pub yaw: f32,
    pub speed_yaw: f32,
    pub desired_pitch: f32,
    pub desired_distance: f32,
    /// m_logYaw (0.5), m_logPitch (0.01), m_logDistance (0.5): the share of the
    /// gap each frame closes.
    pub log_yaw: f32,
    pub log_pitch: f32,
    pub log_distance: f32,
    /// : the eye's height over the target (0.75 at SetTarget), easing toward (0) by
    /// (0.01) a frame.
    pub height: f32,
    pub desired_height: f32,
    pub log_height: f32,
}

/// What the death camera asks of the world, in the game's order.
pub trait DeathHost {
    /// CAurBehavior::RemoveDependency on the old target, AddDependency on the new.
    fn remove_dependency(&mut self);
    fn add_dependency(&mut self);
    fn camera_position(&mut self) -> V3;
    fn camera_orientation(&mut self) -> Q;
    /// The target's dispatch table (its position).
    fn target_position(&mut self) -> V3;
    /// CAurBehavior::Control: false once the camera object is gone.
    fn behavior_control(&mut self, dt: f32) -> bool;
    /// The camera object's current behaviour is this camera.
    fn current(&mut self) -> bool;
    /// The scene's ray test from `from` to
    /// `to` with a CHitInfo of mask 0xbfffffff that ignores the target: the hit point and the
    /// CHitInfo's (the hit's normal).
    fn ray(&mut self, from: V3, to: V3) -> Option<(V3, V3)>;
    fn set_camera_position(&mut self, p: V3);
    fn set_camera_orientation(&mut self, q: Q);
}

fn sub(a: V3, b: V3) -> V3 {
    [(d(a[0]) - d(b[0])) as f32, (d(a[1]) - d(b[1])) as f32, (d(a[2]) - d(b[2])) as f32]
}

fn add(a: V3, b: V3) -> V3 {
    [(d(a[0]) + d(b[0])) as f32, (d(a[1]) + d(b[1])) as f32, (d(a[2]) + d(b[2])) as f32]
}

fn scale(s: f32, v: V3) -> V3 {
    v.map(|x| (d(s) * d(x)) as f32)
}

impl DeathCamera {
    pub fn new(target: Option<()>, host: &mut impl DeathHost) -> DeathCamera {
        let mut c = DeathCamera {
            target: false,
            yaw: 0.0,
            speed_yaw: 30.0,
            desired_pitch: 90.0,
            desired_distance: 3.0,
            log_yaw: 0.5,
            log_pitch: 0.01,
            log_distance: 0.5,
            height: 0.75,
            desired_height: 0.0,
            log_height: 0.01,
        };
        c.set_target(target.is_some(), host);
        c
    }

    pub fn set_target(&mut self, target: bool, host: &mut impl DeathHost) {
        if self.target {
            host.remove_dependency();
        }
        if target {
            host.add_dependency();
            let camera = host.camera_position();
            let to = host.target_position();
            let line = tsl_world::object::normalize(sub(to, camera));
            self.yaw = tsl_world::object::yaw(line);
            self.height = 0.75;
        }
        self.target = target;
    }

    /// When it is the current behaviour and has a target: the eye's height eased
    /// the yaw swung (`speed × dt + yaw`, 360 added below 0 or taken
    /// off from 360 up); the camera's own Yaw raised by 360 while that plus 360 is below the yaw
    /// the wanted pitch `90 − m_desiredPitch` (360 added below 0) and the camera's Pitch raised by
    /// 360 while below it; YawPitchRoll(yaw0 + (yaw − yaw0) × logYaw, pitch0 + (wanted − pitch0) ×
    /// logPitch, 0); the distance from the camera to the target eased toward m_desiredDistance
    /// the eye the target's position plus (0, 0, height), the camera the eye plus the distance
    /// along the orientation's z axis; a ray from the eye to a quarter metre past it, and on a hit
    /// the camera the hit plus a quarter of its normal; the camera placed and turned.
    pub fn control(&mut self, dt: f32, host: &mut impl DeathHost) -> u32 {
        if !host.behavior_control(dt) {
            return 0;
        }
        if !host.current() || !self.target {
            return 1;
        }
        self.height = ((d(self.desired_height) - d(self.height)) * d(self.log_height) + d(self.height)) as f32;
        self.yaw = (d(self.speed_yaw) * d(dt) + d(self.yaw)) as f32;
        if self.yaw < 0.0 {
            self.yaw = (d(self.yaw) + 360.0) as f32;
        } else if d(self.yaw) >= 360.0 {
            self.yaw = (d(self.yaw) - 360.0) as f32;
        }
        let mut yaw0 = quaternion_yaw(host.camera_orientation());
        while d(self.yaw) > d(yaw0) + 360.0 {
            yaw0 = (d(yaw0) + 360.0) as f32;
        }
        let mut wanted = (90.0 - d(self.desired_pitch)) as f32;
        if wanted < 0.0 {
            wanted = (d(wanted) + 360.0) as f32;
        }
        let mut pitch0 = quaternion_pitch(host.camera_orientation());
        while wanted > pitch0 {
            pitch0 = (d(pitch0) + 360.0) as f32;
        }
        let yaw = ((d(self.yaw) - d(yaw0)) * d(self.log_yaw) + d(yaw0)) as f32;
        let pitch = ((d(wanted) - d(pitch0)) * d(self.log_pitch) + d(pitch0)) as f32;
        let q = yaw_pitch_roll(yaw, pitch, 0.0);
        let camera = host.camera_position();
        let target = host.target_position();
        let gap = sub(target, camera);
        let distance = crate::aur_math::magnitude(gap);
        let distance = ((d(self.desired_distance) - d(distance)) * d(self.log_distance) + d(distance)) as f32;
        let target = host.target_position();
        let eye = add([0.0, 0.0, self.height], target);
        let mut spot = add(scale(distance, zdir(q)), eye);
        let past = scale(0.25, tsl_world::object::normalize(sub(spot, eye)));
        if let Some((hit, normal)) = host.ray(eye, add(past, spot)) {
            spot = add(scale(0.25, normal), hit);
        }
        host.set_camera_position(spot);
        host.set_camera_orientation(q);
        1
    }

    pub fn message(&mut self, text: &[u8]) {
        let keys: [(&[u8], &mut f32); 7] = [
            (b"m_yaw", &mut self.yaw),
            (b"m_speedYaw", &mut self.speed_yaw),
            (b"m_desiredPitch", &mut self.desired_pitch),
            (b"m_desiredDistance", &mut self.desired_distance),
            (b"m_logYaw", &mut self.log_yaw),
            (b"m_logPitch", &mut self.log_pitch),
            (b"m_logDistance", &mut self.log_distance),
        ];
        message_floats(text, keys);
    }

    /// The fields as the block's words (the base and pointer the host's: is 1 when
    /// set).
    pub fn words(&self) -> [u32; DEATH_WORDS] {
        let mut w = [0u32; DEATH_WORDS];
        w[0x14 / 4] = self.target as u32;
        for (i, x) in [self.yaw, self.speed_yaw, self.desired_pitch, self.desired_distance, self.log_yaw, self.log_pitch, self.log_distance, self.height, self.desired_height, self.log_height].into_iter().enumerate() {
            w[0x18 / 4 + i] = x.to_bits();
        }
        w
    }

    /// The fields from a block's words.
    pub fn from_words(w: &[u32; DEATH_WORDS]) -> DeathCamera {
        let f = |offset: usize| f32::from_bits(w[offset / 4]);
        DeathCamera {
            target: w[0x14 / 4] != 0,
            yaw: f(0x18),
            speed_yaw: f(0x1c),
            desired_pitch: f(0x20),
            desired_distance: f(0x24),
            log_yaw: f(0x28),
            log_pitch: f(0x2c),
            log_distance: f(0x30),
            height: f(0x34),
            desired_height: f(0x38),
            log_height: f(0x3c),
        }
    }
}

/// A camera's Message: for each key in order, when the text's first word (up to a space, tab, CR
/// or LF; firstword ) is the key ignoring case (_stricmp), sscanf "%f" from the text past
/// the key's length into its field (left as it was when nothing converts).
pub(crate) fn message_floats<const N: usize>(text: &[u8], keys: [(&[u8], &mut f32); N]) {
    let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
    let word_end = text.iter().position(|&b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')).unwrap_or(text.len());
    let word = &text[..word_end];
    for (key, field) in keys {
        if !word.eq_ignore_ascii_case(key) {
            continue;
        }
        let rest = text.get(key.len()..).unwrap_or(&[]);
        if let Some(value) = tsl_world::crt::scan_float(rest) {
            *field = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        camera: V3,
        orientation: Q,
        target: V3,
        wall: Option<(V3, V3)>,
        not_current: bool,
        calls: Vec<String>,
    }

    impl DeathHost for Host {
        fn remove_dependency(&mut self) {
            self.calls.push("remove".into());
        }
        fn add_dependency(&mut self) {
            self.calls.push("add".into());
        }
        fn camera_position(&mut self) -> V3 {
            self.camera
        }
        fn camera_orientation(&mut self) -> Q {
            self.orientation
        }
        fn target_position(&mut self) -> V3 {
            self.target
        }
        fn behavior_control(&mut self, _dt: f32) -> bool {
            true
        }
        fn current(&mut self) -> bool {
            !self.not_current
        }
        fn ray(&mut self, _from: V3, _to: V3) -> Option<(V3, V3)> {
            self.calls.push("ray".into());
            self.wall
        }
        fn set_camera_position(&mut self, p: V3) {
            self.camera = p;
            self.calls.push("position".into());
        }
        fn set_camera_orientation(&mut self, q: Q) {
            self.orientation = q;
            self.calls.push("orientation".into());
        }
    }

    #[test]
    fn set_target_aims_the_yaw_along_the_line() {
        let mut h = Host { camera: [0.0, -3.0, 0.0], orientation: [1.0, 0.0, 0.0, 0.0], ..Host::default() };
        let c = DeathCamera::new(Some(()), &mut h);
        assert_eq!(h.calls, ["add"]);
        // The line along +Y: Yaw 0.
        assert_eq!(c.yaw, 0.0);
        assert_eq!(c.height, 0.75);
        let mut c = c;
        c.set_target(false, &mut h);
        assert_eq!(h.calls, ["add", "remove"]);
        assert!(!c.target);
    }

    #[test]
    fn the_yaw_swings_and_wraps() {
        let mut h = Host { camera: [0.0, -3.0, 1.0], orientation: yaw_pitch_roll(0.0, 90.0, 0.0), ..Host::default() };
        let mut c = DeathCamera::new(Some(()), &mut h);
        c.yaw = 359.0;
        c.control(0.1, &mut h);
        assert_eq!(c.yaw, 2.0);
        assert_eq!(h.calls[1..], ["ray", "position", "orientation"]);
        // The eye eases down toward 0 by a hundredth.
        assert_eq!(c.height, (0.75f64 - 0.75 * 0.01f32 as f64) as f32);
    }

    #[test]
    fn a_wall_pulls_the_camera_in() {
        let mut h = Host { camera: [0.0, -3.0, 1.0], orientation: yaw_pitch_roll(0.0, 90.0, 0.0), wall: Some(([0.0, -1.0, 1.0], [0.0, 1.0, 0.0])), ..Host::default() };
        let mut c = DeathCamera::new(Some(()), &mut h);
        c.control(0.1, &mut h);
        assert_eq!(h.camera, [0.0, -0.75, 1.0]);
    }

    #[test]
    fn not_current_or_no_target_leaves_it() {
        let mut h = Host { not_current: true, ..Host::default() };
        let mut c = DeathCamera::new(Some(()), &mut h);
        let before = c;
        assert_eq!(c.control(0.1, &mut h), 1);
        assert_eq!(c, before);
    }

    #[test]
    fn message_sets_the_keyed_field() {
        let mut h = Host::default();
        let mut c = DeathCamera::new(None, &mut h);
        c.message(b"M_SPEEDYAW 45");
        c.message(b"m_logDistance 0.25\0junk");
        c.message(b"m_yaw x");
        assert_eq!((c.speed_yaw, c.log_distance, c.yaw), (45.0, 0.25, 0.0));
    }
}
