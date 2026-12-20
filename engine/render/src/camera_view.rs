//! What the viewer stands in for: the free look's hook node is the player model's posed
//! "freelookhook" / "camerahook" node (else the creature's position 2 m up, as the game's "root"
//! fallback); the creature's turn under the free look is step (follow_module.rs
//! `free_look_step`) applied to the player's facing; the death camera's ray is the area's rays
//! (follow.rs `CameraRays`), whose hit has no normal: a quarter metre back toward the eye stands
//! in for the CHitInfo's. Leaving a camera puts the follow camera back as it was (the game's
//! RestoreCamera rebuilds the stick camera from its saved settings, follow_module.rs, which the
//! viewer doesn't run yet).

use glam::Vec3;
use tsl_formats::twoda::TwoDA;

use crate::camera::Camera;
use crate::camera_death::{DeathCamera, DeathHost};
use crate::camera_free::{FREE_LOOK_WORDS, FreeLookCamera, FreeLookHost};
use crate::camera_navigate::{NavigateCamera, NavigateHost};
use crate::follow::CameraRays;
use crate::follow_state::{Q, V3};
use crate::scene::Scene;

/// The camera up instead of the follow camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Other {
    FreeLook(FreeLookCamera),
    Death(DeathCamera),
    Navigate(NavigateCamera),
}

/// The other cameras' state: the camera up, its camera object (position and orientation, the
/// game's w-first quaternion), and the death seen (the death camera starts once a death).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeCameras {
    pub other: Option<Other>,
    pub position: V3,
    pub orientation: Q,
    pub death_seen: bool,
    pub death_subject: Option<(usize, Vec3, f32)>,
}

/// The player as the cameras see it: its model's posed node by name ([`model_node`]).
pub struct Subject<'a> {
    pub node: &'a dyn Fn(&str) -> Option<(V3, Q)>,
    pub position: Vec3,
    /// The player's facing, radians counterclockwise from +X.
    pub facing: f32,
    pub table: Option<&'a TwoDA>,
    pub row: usize,
}

struct ViewHost<'a, R: CameraRays> {
    subject: &'a Subject<'a>,
    rays: &'a R,
    position: &'a mut V3,
    orientation: &'a mut Q,
}

/// The game's heading quaternion for a facing (radians from +X): Yaw 0 looks along +Y.
fn facing_quaternion(facing: f32) -> Q {
    crate::head_turn::yaw_pitch_roll(facing.to_degrees() - 90.0, 0.0, 0.0)
}

/// The scene instance's posed node `name` (lower-cased first) in the world: its position and
/// orientation (w first).
pub fn model_node(scene: &Scene, instance: Option<usize>, name: &str) -> Option<(V3, Q)> {
    let instance = scene.instances.get(instance?)?;
    let index = instance.model.find(&name.to_ascii_lowercase()).or_else(|| instance.model.find(name))?;
    let pose = instance.pose.as_ref().unwrap_or(&instance.rest);
    let world = instance.base * *pose.world(&instance.model).get(index)?;
    let (_, rotation, translation) = world.to_scale_rotation_translation();
    Some((translation.to_array(), [rotation.w, rotation.x, rotation.y, rotation.z]))
}

impl<R: CameraRays> ViewHost<'_, R> {
    fn node(&self, name: &str) -> Option<(V3, Q)> {
        let s = self.subject;
        if name == "root" {
            return Some((s.position.to_array(), facing_quaternion(s.facing)));
        }
        (s.node)(name)
    }
}

impl<R: CameraRays> FreeLookHost for ViewHost<'_, R> {
    fn add_dependency(&mut self) {}
    fn style_table(&mut self) -> bool {
        self.subject.table.is_some()
    }
    fn module_style(&mut self) -> i32 {
        self.subject.row as i32
    }
    fn style_float(&mut self, row: i32, column: &str) -> f32 {
        self.subject.table.and_then(|t| t.get(row.max(0) as usize, &column.to_ascii_lowercase())).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
    }
    fn video_effect(&mut self, _effect: u32) {}
    fn behavior_control(&mut self, _dt: f32) -> bool {
        true
    }
    fn hide_mouse(&mut self) {}
    fn node(&mut self, name: &str, position: &mut V3, orientation: &mut Q) -> bool {
        match ViewHost::node(self, name) {
            Some((p, q)) => {
                *position = p;
                *orientation = q;
                true
            }
            None => false,
        }
    }
    fn set_camera_position(&mut self, p: V3) {
        *self.position = p;
    }
    fn set_camera_orientation(&mut self, q: Q) {
        *self.orientation = q;
    }
}

impl<R: CameraRays> DeathHost for ViewHost<'_, R> {
    fn remove_dependency(&mut self) {}
    fn add_dependency(&mut self) {}
    fn camera_position(&mut self) -> V3 {
        *self.position
    }
    fn camera_orientation(&mut self) -> Q {
        *self.orientation
    }
    fn target_position(&mut self) -> V3 {
        self.subject.position.to_array()
    }
    fn behavior_control(&mut self, _dt: f32) -> bool {
        true
    }
    fn current(&mut self) -> bool {
        true
    }
    fn ray(&mut self, from: V3, to: V3) -> Option<(V3, V3)> {
        let hit = self.rays.first_hit(Vec3::from(from), Vec3::from(to))?;
        let back = (Vec3::from(from) - Vec3::from(to)).normalize_or_zero();
        Some((hit.to_array(), back.to_array()))
    }
    fn set_camera_position(&mut self, p: V3) {
        *self.position = p;
    }
    fn set_camera_orientation(&mut self, q: Q) {
        *self.orientation = q;
    }
}

impl<R: CameraRays> NavigateHost for ViewHost<'_, R> {
    fn behavior_control(&mut self, _dt: f32) -> bool {
        true
    }
    fn fly(&mut self) -> bool {
        false
    }
    fn snap(&mut self) -> bool {
        true
    }
    fn camera_position(&mut self) -> V3 {
        *self.position
    }
    fn camera_orientation(&mut self) -> Q {
        *self.orientation
    }
    fn set_camera_position(&mut self, p: V3) {
        *self.position = p;
    }
    fn set_camera_orientation(&mut self, q: Q) {
        *self.orientation = q;
    }
}

impl ModeCameras {
    /// Whether a camera other than the follow camera is up.
    pub fn active(&self) -> bool {
        self.other.is_some()
    }

    /// The camera up, as the viewer draws it, with `fov`.
    pub fn camera(&self, fov: f32) -> Option<Camera> {
        self.other?;
        let [w, x, y, z] = self.orientation;
        Some(Camera { fov, ..Camera::from_game(Vec3::from(self.position), w, x, y, z) })
    }

    /// Caps Lock: the free look on the player, from where
    /// the follow camera stands; pressed again (or under another camera), back to the follow
    /// camera. Returns the line to print.
    pub fn caps_lock(&mut self, subject: &Subject, from: &Camera, rays: &impl CameraRays) -> String {
        if self.other.is_some() {
            self.other = None;
            return "free look off: the follow camera".into();
        }
        self.position = from.position.to_array();
        let mut host = ViewHost { subject, rays, position: &mut self.position, orientation: &mut self.orientation };
        let camera = FreeLookCamera::new(&[0; FREE_LOOK_WORDS], 0, 0, &mut host);
        let line = format!("free look (Caps Lock): look up {}, down {}, tilt speed {}, rotate speed {}", camera.look_up, camera.look_down, camera.tilt_speed, camera.rotate_speed);
        self.other = Some(Other::FreeLook(camera));
        self.frame(subject, 0.0, 0.0, 0.0, rays);
        line
    }

    /// : the death camera on the dying leader, from where the camera stands.
    pub fn start_death(&mut self, subject: &Subject, from: &Camera, rays: &impl CameraRays) -> String {
        self.position = from.position.to_array();
        self.orientation = crate::head_turn::yaw_pitch_roll(from.yaw - 90.0, from.pitch + 90.0, 0.0);
        let mut host = ViewHost { subject, rays, position: &mut self.position, orientation: &mut self.orientation };
        let camera = DeathCamera::new(Some(()), &mut host);
        self.other = Some(Other::Death(camera));
        format!("death camera on the leader: yaw {:.1}", camera.yaw)
    }

    /// : the navigate camera from where the camera stands.
    pub fn start_navigate(&mut self, from: &Camera) {
        self.position = from.position.to_array();
        self.orientation = crate::head_turn::yaw_pitch_roll(from.yaw - 90.0, from.pitch + 90.0, 0.0);
        self.other = Some(Other::Navigate(NavigateCamera::new()));
    }

    /// One frame of the camera up: the free look takes the mouse's tilt
    /// and the tilt keys before its Control.
    pub fn frame(&mut self, subject: &Subject, dt: f32, mouse_tilt: f32, tilt_keys: f32, rays: &impl CameraRays) {
        let mut host = ViewHost { subject, rays, position: &mut self.position, orientation: &mut self.orientation };
        match &mut self.other {
            Some(Other::FreeLook(c)) => {
                c.mouse_tilt = tsl_world::crt::through_x87(mouse_tilt);
                c.tilt_keys = tsl_world::crt::through_x87(-tilt_keys);
                c.control(dt, &mut host);
                if std::env::var_os("TSL_CAMERA_DEBUG").is_some() {
                    eprintln!("free look: pitch {} (mouse {mouse_tilt}, keys {tilt_keys}), at {:?} {:?}", c.pitch, self.position, self.orientation);
                }
            }
            Some(Other::Death(c)) => {
                c.control(dt, &mut host);
            }
            Some(Other::Navigate(c)) => {
                c.control(dt, &mut host);
            }
            None => {}
        }
    }

    /// The free look's turn of the player this frame ( free look path: the mouse's
    /// travel `turn`, the rotate speed ): the new facing, radians.
    pub fn turned_facing(&self, facing: f32, turn: f32, dt: f32) -> f32 {
        match &self.other {
            Some(Other::FreeLook(c)) => {
                let step = crate::follow_module::free_look_step(turn, c.rotate_speed, dt);
                facing + step.to_radians()
            }
            _ => facing,
        }
    }
}

/// The death camera when the leader dies (the sim's creature `pc` at under 1 hit point), once a
/// death; the line to print. play_ui.rs calls it each frame.
pub fn leader_death(play: &mut crate::window::Play, scene: &Scene, dead: bool, target: Option<(usize, Vec3, f32)>, server: Option<&crate::area::SimArea>) -> Option<String> {
    if !dead {
        // Back on its feet: the death camera it had goes.
        if play.modes.death_seen {
            play.modes.death_seen = false;
            play.modes.death_subject = None;
            if matches!(play.modes.other, Some(Other::Death(_))) {
                play.modes.other = None;
            }
        }
        return None;
    }
    if play.modes.death_seen {
        return None;
    }
    play.modes.death_seen = true;
    Some(death_on(play, scene, target, server))
}

/// The death camera on the leader now, from where the follow camera stands (
/// CSWCameraDeath); the line to print. `server`: the server's area, which `World::Server` walks on.
pub fn death_on_leader(play: &mut crate::window::Play, scene: &Scene, server: Option<&crate::area::SimArea>) -> String {
    death_on(play, scene, None, server)
}

/// The same on `target` (its scene instance, position and facing) when it is not the player's: the creature the client's names, the
/// last party member the death effect killed, which is not always the player.
pub fn death_on(play: &mut crate::window::Play, scene: &Scene, target: Option<(usize, Vec3, f32)>, server: Option<&crate::area::SimArea>) -> String {
    let from = play.follow.camera(crate::camera::DEFAULT_FOV);
    let rays = play.world.ground(server).rays_in(scene, play.motion.appearance.as_deref());
    let table = play.motion.camerastyle.clone();
    let (instance, position, facing) = match target {
        Some((instance, position, facing)) => (Some(instance), position, facing),
        None => (play.instance, play.player.pos, play.player.facing),
    };
    play.modes.death_subject = target;
    let node = |name: &str| model_node(scene, instance, name);
    let subject = Subject { node: &node, position, facing, table: table.as_deref(), row: play.motion.style };
    let line = play.modes.start_death(&subject, &from, &rays);
    if target.is_some() { line.replace("on the leader", "on the last party member killed") } else { line }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_death_camera_circles_its_target() {
        let node = |_: &str| None;
        let subject = Subject { node: &node, position: Vec3::new(1.0, 2.0, 0.0), facing: 0.0, table: None, row: 0 };
        let mut m = ModeCameras::default();
        let from = Camera::new(Vec3::new(1.0, -1.0, 1.5), 90.0, -10.0);
        m.start_death(&subject, &from, &crate::follow::NoRays);
        for _ in 0..300 {
            m.frame(&subject, 1.0 / 30.0, 0.0, 0.0, &crate::follow::NoRays);
        }
        let p = Vec3::from(m.position);
        // Eased to about 3 m from the eye (0.75 m eased toward the feet), the pitch toward 0
        // (90 - m_desiredPitch): looking down on the body from above.
        let gap = (p - subject.position).length();
        assert!((gap - 3.0).abs() < 0.5 && p.z > 2.5, "{p:?}");
        assert!(m.camera(55.0).is_some());
    }

    #[test]
    fn caps_lock_toggles_the_free_look_on_the_creature() {
        let node = |_: &str| None;
        let subject = Subject { node: &node, position: Vec3::new(0.0, 0.0, 0.0), facing: std::f32::consts::FRAC_PI_2, table: None, row: 0 };
        let mut m = ModeCameras::default();
        let from = Camera::new(Vec3::new(0.0, -3.0, 2.0), 90.0, -10.0);
        let line = m.caps_lock(&subject, &from, &crate::follow::NoRays);
        assert!(line.starts_with("free look"), "{line}");
        // No hook nodes: the root, 2 m up, looking the creature's way (+Y).
        assert_eq!(m.position, [0.0, 0.0, 2.0]);
        let c = m.camera(55.0).unwrap();
        assert!((c.yaw - 90.0).abs() < 0.01 && c.pitch.abs() < 0.01, "{c:?}");
        // The turn turns the creature (step = -(turn / 2) × speed × dt; no table: speed 0).
        assert_eq!(m.turned_facing(1.0, 10.0, 0.1), 1.0);
        m.caps_lock(&subject, &from, &crate::follow::NoRays);
        assert!(!m.active());
    }
}
