//! A free camera in the game's coordinates: Z up, yaw measured counterclockwise from +X
//! (90 degrees looks along +Y), pitch up from the horizontal.
//!
//! The projection is OpenGL-style perspective with the vertical field of view the area's
//! camera style gives (camerastyle.2da "viewangle", 55 degrees for every style but the Ebon
//! Hawk's 60).

use glam::{Mat4, Vec3};

pub const DEFAULT_FOV: f32 = 55.0;

#[derive(Clone, Debug)]
pub struct Camera {
    pub position: Vec3,
    /// Degrees.
    pub yaw: f32,
    pub pitch: f32,
    /// Vertical, degrees.
    pub fov: f32,
    pub near: f32,
    pub far: f32,
    /// The camera Gob's whole orientation where yaw and pitch can't say it: a
    /// GUI scene's camera hanging on a hook of its lights model (CAurBehaviorAttach::Control hands the camera
    /// the node's position and orientation, roll and all; gui_scene.rs `rig_camera`). Then the view is
    /// ([`gob_view`]) and forward, right and the orientation are the quaternion's; yaw and pitch stay the forward
    /// direction's. None for every other camera (the areas', the dialogue's, the free one): their view is the yaw and
    /// pitch's, as before.
    pub rotation: Option<[f32; 4]>,
}

impl Camera {
    pub fn new(position: Vec3, yaw: f32, pitch: f32) -> Camera {
        Camera { position, yaw, pitch, fov: DEFAULT_FOV, near: 0.1, far: 5000.0, rotation: None }
    }

    /// Looking from `eye` at `target`.
    pub fn looking_at(eye: Vec3, target: Vec3) -> Camera {
        let d = (target - eye).normalize_or_zero();
        let yaw = d.y.atan2(d.x).to_degrees();
        let pitch = d.z.clamp(-1.0, 1.0).asin().to_degrees();
        Camera::new(eye, yaw, pitch)
    }

    pub fn forward(&self) -> Vec3 {
        if let Some(q) = self.rotation {
            return gob_quat(q) * Vec3::NEG_Z;
        }
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        Vec3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), pitch.sin())
    }

    pub fn right(&self) -> Vec3 {
        if let Some(q) = self.rotation {
            return gob_quat(q) * Vec3::X;
        }
        self.forward().cross(Vec3::Z).normalize_or(Vec3::X)
    }

    /// The camera's orientation as the game's camera Gob holds it: local -Z forward, +Y up.
    pub fn orientation(&self) -> glam::Quat {
        if let Some(q) = self.rotation {
            return gob_quat(q);
        }
        let forward = self.forward();
        let right = self.right();
        let up = right.cross(forward);
        glam::Quat::from_mat3(&glam::Mat3::from_cols(right, up, -forward)).normalize()
    }

    pub fn view(&self) -> Mat4 {
        match self.rotation {
            Some(q) => gob_view(self.position, q),
            None => Mat4::look_to_rh(self.position, self.forward(), Vec3::Z),
        }
    }

    /// Depth 0..1 (wgpu), as glFrustum's -1..1 remapped.
    pub fn projection(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov.to_radians(), aspect, self.near, self.far)
    }

    pub fn from_game(position: Vec3, w: f32, x: f32, y: f32, z: f32) -> Camera {
        let q = glam::Quat::from_xyzw(x, y, z, w).normalize();
        let forward = q * Vec3::NEG_Z;
        let yaw = forward.y.atan2(forward.x).to_degrees();
        let pitch = forward.z.clamp(-1.0, 1.0).asin().to_degrees();
        Camera::new(position, yaw, pitch)
    }

    /// "x,y,z,yaw,pitch", the form --camera takes.
    pub fn describe(&self) -> String {
        format!("{:.3},{:.3},{:.3},{:.2},{:.2}", self.position.x, self.position.y, self.position.z, self.yaw, self.pitch)
    }

    pub fn parse(text: &str) -> Result<Camera, String> {
        let v: Vec<f32> = text.split(',').map(|n| n.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|e| format!("--camera {text}: {e}"))?;
        match v.as_slice() {
            [x, y, z, yaw, pitch] => Ok(Camera::new(Vec3::new(*x, *y, *z), *yaw, *pitch)),
            [x, y, z, yaw] => Ok(Camera::new(Vec3::new(*x, *y, *z), *yaw, 0.0)),
            _ => Err(format!("--camera wants x,y,z,yaw,pitch, got {text}")),
        }
    }
}

/// A Gob orientation (w, x, y, z) as glam's quaternion.
pub fn gob_quat(q: [f32; 4]) -> glam::Quat {
    glam::Quat::from_xyzw(q[1], q[2], q[3], q[0])
}

/// The view the Aurora camera's draw loads for a camera Gob at `position` with orientation `q` ( with
/// set, as in the image: aur_camera_draw.rs `view_load`): the model view made the identity, multiplied by
/// matrix of the quaternion with its w times -1 (the transpose of the orientation's own matrix, bit for
/// bit), then translated by the position negated (GL's order: each on the right).
pub fn gob_view(position: Vec3, q: [f32; 4]) -> Mat4 {
    use crate::aur_camera_draw::{Gl, view_load};
    let mut calls = Vec::new();
    view_load(position.to_array(), q, true, &mut calls);
    let mut m = Mat4::IDENTITY;
    for call in calls {
        match call {
            Gl::LoadIdentity => m = Mat4::IDENTITY,
            // glMultMatrixf on the identity the load left is the matrix itself.
            Gl::MultMatrix(a) => m = if m == Mat4::IDENTITY { Mat4::from_cols_array(&a) } else { m * Mat4::from_cols_array(&a) },
            // glTranslatef: the current matrix times the translation, whose only new column is C0 x + C1 y + C2 z + C3.
            Gl::Translate([x, y, z]) => m.w_axis = m.x_axis * x + m.y_axis * y + m.z_axis * z + m.w_axis,
            _ => {}
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventions() {
        let c = Camera::new(Vec3::ZERO, 90.0, 0.0);
        assert!((c.forward() - Vec3::Y).length() < 1e-6);
        assert!((c.right() - Vec3::X).length() < 1e-6);
        let up = Camera::new(Vec3::ZERO, 0.0, 90.0);
        assert!((up.forward() - Vec3::Z).length() < 1e-6);
        // A point straight ahead lands in the middle of the screen.
        let c = Camera::new(Vec3::new(1.0, 2.0, 3.0), 30.0, -10.0);
        let p = c.position + c.forward() * 5.0;
        let clip = c.projection(1.5) * c.view() * p.extend(1.0);
        assert!((clip.x / clip.w).abs() < 1e-5 && (clip.y / clip.w).abs() < 1e-5);
        let looking = Camera::looking_at(c.position, p);
        assert!((looking.yaw - 30.0).abs() < 1e-3 && (looking.pitch + 10.0).abs() < 1e-3);
        assert_eq!(Camera::parse("1,2,3,90,-5").unwrap().describe(), "1.000,2.000,3.000,90.00,-5.00");
        // A GL camera turned to look along +X: -Z onto +X is -90 degrees about +Y.
        let q = glam::Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
        let c = Camera::from_game(Vec3::ZERO, q.w, q.x, q.y, q.z);
        assert!(c.yaw.abs() < 1e-3 && c.pitch.abs() < 1e-3, "{c:?}");
    }

    /// Every way an area's camera is made leaves the rotation off, and its view is the yaw and pitch's as it was
    /// (look_to_rh, bit for bit).
    #[test]
    fn an_area_camera_keeps_its_yaw_and_pitch_view() {
        let p = Vec3::new(1.0, 2.0, 3.0);
        let made = [Camera::new(p, 30.0, -10.0), Camera::looking_at(p, Vec3::new(4.0, -1.0, 2.5)), Camera::from_game(p, 0.9, 0.1, 0.3, 0.2), Camera::parse("1,2,3,30,-10").unwrap()];
        for c in made {
            assert!(c.rotation.is_none(), "{c:?}");
            let want = Mat4::look_to_rh(c.position, c.forward(), Vec3::Z);
            assert_eq!(c.view().to_cols_array().map(f32::to_bits), want.to_cols_array().map(f32::to_bits));
        }
    }

    /// A camera with a Gob orientation (a GUI scene's on its hook): the view's rotation is the transpose of
    /// matrix of the orientation, bit for bit ( multiplies by the matrix of (-w, x, y, z))
    /// the position goes to the origin, forward is the orientation's -Z and up its +Y, roll included; for an orientation
    /// with no roll the view is the yaw and pitch camera's.
    #[test]
    fn a_gob_orientation_gives_the_whole_view() {
        // Looking along +X, rolled 130 degrees about the forward axis.
        let base = glam::Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2) * glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let rolled = glam::Quat::from_axis_angle(Vec3::X, 130f32.to_radians()) * base;
        for q in [base, rolled, glam::Quat::from_xyzw(0.123, -0.456, 0.789, 0.391).normalize()] {
            let g = [q.w, q.x, q.y, q.z];
            let mut c = Camera::new(Vec3::new(4.0, -2.0, 1.5), 0.0, 0.0);
            c.rotation = Some(g);
            let v = c.view();
            let r = crate::aur_math::quaternion_matrix([0.0; 3], g);
            for col in 0..3 {
                for row in 0..3 {
                    assert_eq!(v.col(col)[row].to_bits(), r[row * 4 + col].to_bits(), "view[{col}][{row}]");
                }
            }
            assert!((v.transform_point3(c.position)).length() < 1e-5);
            assert!((c.forward() - q * Vec3::NEG_Z).length() < 1e-6 && (c.right() - q * Vec3::X).length() < 1e-6);
            assert_eq!(c.orientation(), q);
            // The eye's up in the world is the orientation's +Y.
            let up = v.inverse().transform_vector3(Vec3::Y);
            assert!((up - q * Vec3::Y).length() < 1e-5, "{up:?}");
        }
        // No roll: the yaw and pitch camera's view.
        let plain = Camera::looking_at(Vec3::new(4.0, -2.0, 1.5), Vec3::new(0.0, 0.0, 1.0));
        let mut gob = plain.clone();
        gob.rotation = Some({
            let q = plain.orientation();
            [q.w, q.x, q.y, q.z]
        });
        let (a, b) = (plain.view().to_cols_array(), gob.view().to_cols_array());
        assert!(a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-5), "{a:?} {b:?}");
    }
}
