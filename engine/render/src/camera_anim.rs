//! A conversation's animated camera: the DLG's CameraModel (001ebocam, a model
//! of two dummies) is loaded and its animation "cutNNN" (name by groups:
//! dialog_camera.rs `camera_animation_name`) played on it; the camera rides the model's "camerahook"
//! node (the call `virtual method(model, "camerahook", 0)`), so each frame the camera is that node's
//! transform in the model, which the module places at the origin (position 0, orientation the identity).
//! The animation loops for the "l" groups (flag 2) and plays once otherwise (flag 3); its length
//! is what the wait flag 1 (IsCameraAnimated) holds the next line for.

use std::rc::Rc;

use glam::{Mat4, Vec3};
use tsl_formats::mdl::Model;

use crate::anim::{self, Pose};
use crate::camera::Camera;

/// The animation being played.
pub struct CameraAnim {
    pub model: Rc<Model>,
    pub name: String,
    pub looping: bool,
    /// Seconds into it.
    pub time: f32,
    rest: Pose,
    hook: usize,
}

impl CameraAnim {
    /// setup: the model, its animation for the camera animation `id`, and the
    /// camerahook node. None when the model lacks the animation or the node.
    pub fn new(model: Rc<Model>, id: u16) -> Option<CameraAnim> {
        let name = crate::dialog_camera::camera_animation_name(id);
        let found = anim::find_animation(std::slice::from_ref(&model), &name)?.name.clone();
        let hook = model.find("camerahook")?;
        let rest = Pose::rest(&model);
        Some(CameraAnim { name: found, looping: crate::dialog_camera::camera_animation_loops(id), time: 0.0, rest, hook, model })
    }

    /// The animation's length, seconds.
    pub fn length(&self) -> f32 {
        anim::find_animation(std::slice::from_ref(&self.model), &self.name).map_or(0.0, |a| a.length)
    }

    /// Still playing: a looping one always, a one-shot until its length.
    pub fn playing(&self) -> bool {
        self.looping || self.time < self.length()
    }

    pub fn advance(&mut self, dt: f32) {
        self.time += dt;
    }

    /// The camera at the current time: the hook's world position, looking where the hook's
    /// orientation points (the hook's local -Z axis, as a camera Gob's own: Camera::orientation).
    pub fn camera(&self, fov: f32) -> Option<Camera> {
        let a = anim::find_animation(std::slice::from_ref(&self.model), &self.name)?;
        let mut pose = self.rest.clone();
        let t = if self.looping { self.time } else { self.time.min(a.length) };
        if self.looping {
            pose.animate(&self.rest, &self.model, a, t, 1.0);
        } else {
            pose.animate_at(&self.rest, &self.model, a, t, 1.0);
        }
        let world: Mat4 = pose.world(&self.model)[self.hook];
        let position = world.w_axis.truncate();
        let forward = world.transform_vector3(Vec3::NEG_Z).normalize_or_zero();
        let mut c = Camera::looking_at(position, position + forward);
        c.fov = fov;
        Some(c)
    }
}
