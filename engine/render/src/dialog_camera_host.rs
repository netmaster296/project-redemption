//! This file decides nothing. It holds what the engine holds (the module camera object's position, orientation and field of
//! view; the behaviour built on it) and answers the behaviour's questions from the viewer's things:
//!
//! - a talker's model: any object of the simulation's area
//! its part is the object itself, at its position (--play's for the player); its height offset
//! the model's CAMERAHOOK at rest, else appearance.2da HEIGHT, else 0 (the follow
//! camera's eye height without CameraHeightOffset: follow.rs `eye_height`)
//! - the part's CAMERAHOOK: the scene instance's camerahook node where it is now
//! - the scene's segment test: the follow camera's rays (the walkmeshes, the doors and the
//! placeables: follow.rs `AreaRays`), the talkers left out as the game's CHitInfo leaves out their parts
//! - the view: the camera object looks down its own -Z with +Y up, at the field of view the behaviour or
//! the placed camera set.

use glam::Vec3;
use tsl_render::camera::Camera;
use tsl_render::camera_dialog_ctl::{CameraDialog, DialogCameraHost, ShotHost, Talker};
use tsl_render::follow::CameraRays;
use tsl_render::scene::Scene;
use tsl_render::window::Play;

use crate::playsim::PlaySim;

/// The module's camera object while a conversation is up and its dialogue behaviour.
#[derive(Clone, Debug, Default)]
pub struct ConversationCamera {
    /// The CSWBehaviorCameraDialog put on the camera object (a new one each time it is called).
    pub behaviour: Option<CameraDialog>,
    /// The camera object: set once the behaviour or the placed camera put it somewhere.
    pub object: CameraObject,
    /// What the line asked of the video effect ( Some(row), DisableVideoEffect None), for play_ui to carry out.
    pub effects: Vec<Option<i32>>,
    /// The DLG's CameraModel made the hook from (lower case; empty for none).
    pub model: String,
}

/// The camera object: where it is, how it is turned (w, x, y, z), its lens, and whether anything has put it anywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraObject {
    pub placed: bool,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub fov: f32,
}

impl CameraObject {
    /// The view of the object: down its own -Z, +Y up (the roll is not kept: tsl-render's Camera has none).
    pub fn view(&self) -> Option<Camera> {
        if !self.placed {
            return None;
        }
        let q = tsl_render::head_turn::to_quat(self.orientation);
        let at = Vec3::from(self.position);
        let mut c = Camera::looking_at(at, at + q * Vec3::NEG_Z);
        if self.fov > 0.0 {
            c.fov = self.fov;
        }
        Some(c)
    }
}

/// The behaviour's world: the simulation, the scene and --play (the player and the area's rays).
pub struct CameraWorld<'a> {
    pub sim: &'a PlaySim,
    pub scene: &'a Scene,
    pub play: Option<&'a Play>,
    pub object: &'a mut CameraObject,
    /// The talkers last took (the speaker's, the listener's ids).
    pub talkers: (u32, u32),
    /// The rays counted, for the log.
    pub rays: u32,
    pub blocked: u32,
}

impl<'a> CameraWorld<'a> {
    pub fn new(sim: &'a PlaySim, scene: &'a Scene, play: Option<&'a Play>, object: &'a mut CameraObject, talkers: (u32, u32)) -> CameraWorld<'a> {
        CameraWorld { sim, scene, play, object, talkers, rays: 0, blocked: 0 }
    }

    fn exists(&self, id: u32) -> bool {
        id != tsl_render::dialog_look::INVALID && self.sim.runner.server.area.as_ref().is_some_and(|a| a.get(tsl_world::ObjectId(id)).is_some())
    }

    fn id(&self, who: Talker) -> u32 {
        match who {
            Talker::Speaker => self.talkers.0,
            Talker::Listener => self.talkers.1,
        }
    }

    /// The object's position: --play's player where the player is, else the simulation's.
    fn position(&self, id: u32) -> [f32; 3] {
        match self.play {
            Some(p) if id == self.sim.pc => p.player.pos.to_array(),
            _ => self.sim.position(id).map_or([0.0; 3], |v| v.to_array()),
        }
    }

    fn instance(&self, id: u32) -> Option<&tsl_render::scene::Instance> {
        self.sim.instance_of_object(id).and_then(|i| self.scene.instances.get(i))
    }

    /// virtual method: the head's height over the model's root (module comment).
    fn head_height(&self, id: u32) -> f32 {
        let hook = self.instance(id).and_then(|inst| {
            let node = inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("camerahook"))?;
            inst.rest_model.get(node).map(|m| m.w_axis.z)
        });
        let height = || {
            let row = self.sim.runner.creature_of(id).map(|c| c.data.stats.appearance_type as usize)?;
            let table = self.play.and_then(|p| p.motion.appearance.as_deref())?;
            table.get(row, "height").and_then(|v| v.trim().parse::<f32>().ok())
        };
        hook.or_else(height).unwrap_or(0.0)
    }
}

impl DialogCameraHost for CameraWorld<'_> {
    fn behavior_control(&mut self, _dt: f32) -> bool {
        true
    }
    fn part_position(&mut self, who: Talker) -> [f32; 3] {
        self.position(self.id(who))
    }
    fn camera_hook(&mut self, who: Talker) -> Option<[f32; 3]> {
        let inst = self.instance(self.id(who))?;
        let node = inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("camerahook"))?;
        inst.world.get(node).map(|m| m.w_axis.truncate().to_array())
    }
    fn set_object_position(&mut self, p: [f32; 3]) {
        self.object.position = p;
        self.object.placed = true;
    }
    fn set_object_orientation(&mut self, q: [f32; 4]) {
        self.object.orientation = q;
    }
    fn segment_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<[f32; 3]> {
        let p = self.play?;
        // The walking world's rays (the server's area when --play walks on it, `World::Server`).
        let rays = p.world.ground(self.sim.runner.server.area.as_ref()).rays_in(self.scene, p.motion.appearance.as_deref());
        self.rays += 1;
        let hit = rays.first_hit(Vec3::from(from), Vec3::from(to)).map(|v| v.to_array());
        self.blocked += hit.is_some() as u32;
        hit
    }
    fn set_view_angle(&mut self, fov: f32) {
        self.object.fov = fov;
    }
}

impl ShotHost for CameraWorld<'_> {
    fn talker_model(&mut self, id: u32) -> Option<Option<(bool, f32)>> {
        if !self.exists(id) {
            return None;
        }
        Some(Some((true, self.head_height(id))))
    }
    /// The parts are the talkers' objects themselves.
    fn set_part(&mut self, _who: Talker, _present: bool) {}
    fn add_dependency(&mut self, _who: Talker) {}
}

/// One line for the log: where the object is and where it looks.
pub fn describe(o: &CameraObject) -> String {
    match o.view() {
        Some(c) => {
            let f = c.forward();
            format!("at {:.2},{:.2},{:.2} looking {:.2},{:.2},{:.2} (yaw {:.1} pitch {:.1}) fov {:.0}", o.position[0], o.position[1], o.position[2], f.x, f.y, f.z, c.yaw, c.pitch, o.fov)
        }
        None => "not placed".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The object's view looks down its -Z: no turn is straight down; a placed camera's pitch of 90 about X levels it
    /// along +Y (dialog_orient's CameraList convention, report 12).
    #[test]
    fn the_camera_object_looks_down_its_own_z() {
        let mut o = CameraObject { placed: true, position: [1.0, 2.0, 3.0], orientation: [1.0, 0.0, 0.0, 0.0], fov: 40.0 };
        let c = o.view().unwrap();
        assert!((c.forward() - Vec3::NEG_Z).length() < 1e-4, "{:?}", c.forward());
        assert_eq!(c.fov, 40.0);
        o.orientation = tsl_render::head_turn::yaw_pitch_roll(0.0, 90.0, 0.0);
        let f = o.view().unwrap().forward();
        assert!((f - Vec3::Y).length() < 1e-3, "{f:?}");
        assert!(CameraObject::default().view().is_none());
    }

    /// Report 12's case, now through the standalone rule (dialog_orient.rs `camera_slot_view`: YawPitchRoll(Yaw(q), Pitch(q) +
    /// the entry's pitch, Roll(q)), the height added to z): 001EBO's CameraList entry 6, a turn of 156 degrees about Z
    /// with pitch 63.1, looks 26.9 degrees below the horizon toward 156 degrees from +Y, not 63 degrees up.
    #[test]
    fn the_prologues_cockpit_camera_looks_down_at_the_cockpit() {
        use tsl_render::head_turn::{quaternion_pitch, quaternion_yaw, yaw_pitch_roll};
        let q = [0.20748486f32, 0.0, 0.0, 0.9782382];
        let orientation = yaw_pitch_roll(quaternion_yaw(q), quaternion_pitch(q) + 63.1, 0.0);
        let o = CameraObject { placed: true, position: [55.021023, 81.6775, 1.8000414 + 2.75], orientation, fov: 80.0 };
        let c = o.view().unwrap();
        assert!((c.pitch + 26.9).abs() < 0.05, "{}", c.pitch);
        let heading = 2.0 * 0.20748486f32.acos();
        let f = c.forward();
        let level = Vec3::new(-heading.sin(), heading.cos(), 0.0);
        assert!((Vec3::new(f.x, f.y, 0.0).normalize() - level).length() < 1e-3, "{f:?} {level:?}");
    }
}
