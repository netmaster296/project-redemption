//! The Aurora camera Gob as the engine keeps it: its own
//! fields at their offsets, the constructor's defaults, the accessors, the field-of-view tween, the
//! world-to-screen projection, the segment's entry into the view frustum
//! and the segment the pick through a pixel hands the scene. The ray
//! through a pixel itself is pick.rs's `ray_direction`; the draw is
//! gpu.rs's view and projection.

// The negated compares are the game's: a NaN takes the branch the x87 flags send it down.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::aur_math::{Q4, V3, add, conjugate, dot, rotate, scale, segment_plane, sub};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// The field of view the constructor sets and the tween calls go back to.
pub const DEFAULT_FOV: f32 = 45.0;
pub const DEFAULT_NEAR: f32 = 0.1;
pub const DEFAULT_FAR: f32 = 100.0;
/// The degrees-to-radians double virtual method multiplies by.
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
/// pi as a float, as a double: the tween's curves.
const PI_F: f64 = 3.141_592_741_012_573_2;

/// The field-of-view tween: its length, the time run, the field of view it
/// starts from and goes to, and its curve (0 straight, 1 eased both ends by a cosine, 2 eased in
/// (1 - cos), 3 eased out (sin)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FovTween {
    pub duration: f32,
    pub elapsed: f32,
    pub from: f32,
    pub to: f32,
    pub kind: u32,
}

/// The camera's own fields.
#[derive(Clone, Debug, PartialEq)]
pub struct AurCamera {
    /// and (w first): the Gob's position and orientation, as the camera reads them.
    pub position: V3,
    pub orientation: Q4,
    /// : the vertical field of view in degrees; 0 or less draws and picks orthographically.
    pub fov: f32,
    pub tween: Option<FovTween>,
    /// : the orthographic half height (1 at construction).
    pub ortho: f32,
    pub near: f32,
    pub far: f32,
    pub viewport: [i32; 4],
    pub field_228: u32,
    /// : the view frustum's six planes (normal, distance), filled by the draw.
    pub planes: Vec<[f32; 4]>,
    pub field_238: [f32; 4],
    pub field_248: [f32; 4],
    pub field_258: [f32; 4],
}

impl Default for AurCamera {
    fn default() -> AurCamera {
        AurCamera::new()
    }
}

impl AurCamera {
    /// Camera::Camera past Gob::Gob: the three vectors zeroed, field of view 45, near
    /// 0.1, far 100, 1, no tween, no viewport, six frustum planes (their contents as the
    /// allocator left them: zero here).
    pub fn new() -> AurCamera {
        AurCamera {
            position: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            fov: DEFAULT_FOV,
            tween: None,
            ortho: 1.0,
            near: DEFAULT_NEAR,
            far: DEFAULT_FAR,
            viewport: [0; 4],
            field_228: 0,
            planes: vec![[0.0; 4]; 6],
            field_238: [0.0; 4],
            field_248: [0.0; 4],
            field_258: [0.0; 4],
        }
    }

    /// virtual method: sets the position, answers it.
    pub fn set_position(&mut self, p: V3) -> V3 {
        self.position = p;
        self.position
    }

    /// virtual method: sets the orientation, answers it.
    pub fn set_orientation(&mut self, q: Q4) -> Q4 {
        self.orientation = q;
        self.orientation
    }

    /// virtual method.
    pub fn get_position(&self) -> V3 {
        self.position
    }

    /// virtual method.
    pub fn get_orientation(&self) -> Q4 {
        self.orientation
    }

    /// virtual method: the viewport; a width or height under 1 is taken as 1.
    pub fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.viewport = [x, y, if width > 0 { width } else { 1 }, if height > 0 { height } else { 1 }];
    }

    /// virtual method: the viewport's height.
    pub fn viewport_height(&self) -> i32 {
        self.viewport[3]
    }

    /// virtual method.
    pub fn clip(&self) -> (f32, f32) {
        (self.near, self.far)
    }

    /// virtual method.
    pub fn set_clip(&mut self, near: f32, far: f32) {
        self.near = near;
        self.far = far;
    }

    /// virtual method.
    pub fn set_fov(&mut self, fov: f32) {
        self.fov = fov;
    }

    /// virtual method.
    pub fn get_fov(&self) -> f32 {
        self.fov
    }

    /// virtual method.
    pub fn get_field_228(&self) -> u32 {
        self.field_228
    }

    /// virtual method: frustum plane `i`.
    pub fn plane(&self, i: usize) -> Option<[f32; 4]> {
        self.planes.get(i).copied()
    }

    pub fn set_vectors(&mut self, a: [f32; 4], b: [f32; 4]) {
        self.field_248 = a;
        self.field_258 = b;
    }

    /// virtual method: a new tween from the current field of view to `to` over `duration`
    /// seconds; one already running is dropped and the field of view goes back to 45 first.
    pub fn start_fov_tween(&mut self, to: f32, duration: f32, kind: u32) {
        if self.tween.take().is_some() {
            self.fov = DEFAULT_FOV;
        }
        self.tween = Some(FovTween { duration, elapsed: 0.0, from: self.fov, to, kind });
    }

    /// virtual method: drops the tween; `reset` puts the field of view back to 45.
    pub fn stop_fov_tween(&mut self, reset: bool) {
        self.tween = None;
        if reset {
            self.fov = DEFAULT_FOV;
        }
    }

    /// virtual method before its Gob::Animate: the tween's time runs on by `dt` (a float)
    /// past its length it is dropped (the field of view stays where the last step left it), else
    /// `t = elapsed / duration` through its curve sets `fov = t' to + (1 - t') from`.
    pub fn step_fov(&mut self, dt: f32) {
        let Some(tween) = self.tween.as_mut() else {
            return;
        };
        tween.elapsed = r(w(tween.elapsed) + w(dt));
        if !(tween.elapsed <= tween.duration) {
            self.tween = None;
            return;
        }
        let t = r(w(tween.elapsed) / w(tween.duration));
        let eased = match tween.kind {
            0 => t,
            1 => {
                let c = r(w(r(w(t) * PI_F)).cos());
                r(1.0 - (w(c) + 1.0) / 2.0)
            }
            2 => r(1.0 - w(r(w(r((w(t) * PI_F) / 2.0)).cos()))),
            3 => r(w(r((w(t) * PI_F) / 2.0)).sin()),
            _ => return,
        };
        self.fov = r(w(eased) * w(tween.to) + (1.0 - w(eased)) * w(tween.from));
    }

    /// The viewport the projection uses: the camera's, or `gl` (glGetIntegerv(GL_VIEWPORT)) when
    /// its width or height is 0.
    pub fn effective_viewport(&self, gl: [i32; 4]) -> [i32; 4] {
        if self.viewport[2] == 0 || self.viewport[3] == 0 { gl } else { self.viewport }
    }

    pub fn world_to_screen(&self, p: V3, normalized: bool, gl: [i32; 4], snap: bool) -> V3 {
        let [vx, vy, vw, vh] = self.effective_viewport(gl);
        if !(self.fov > 0.0) {
            return [0.0; 3];
        }
        let v = rotate(conjugate(self.orientation), sub(p, self.position), snap);
        let on = segment_plane([0.0, 0.0, 1.0], 1.0, [0.0; 3], v);
        let half = r((w(self.fov) / 2.0) * DEG_TO_RAD);
        let t = r(w(half).tan());
        let (hw, hh) = (f64::from(vw) / 2.0, f64::from(vh) / 2.0);
        let mut x = r(((hh * w(on[0])) / w(t) + hw) + f64::from(vx));
        let mut y = r(((hh * w(on[1])) / w(t) + hh) + f64::from(vy));
        if normalized {
            x = r(w(x) / f64::from(vw));
            y = r(1.0 - w(y) / f64::from(vh));
        }
        [x, y, 0.0]
    }

    pub fn segment_frustum(&self, a: V3, b: V3) -> (f32, Option<V3>) {
        let mut best = self.far;
        let mut found = None;
        let planes = &self.planes;
        if planes.len() < 6 {
            return (best, None);
        }
        for i in 2..6 {
            let pi = planes[i];
            let p = segment_plane([pi[0], pi[1], pi[2]], pi[3], a, b);
            if p == [0.0, 0.0, 0.0] {
                continue;
            }
            let inside = (0..6).filter(|&j| j != i).all(|j| {
                let pj = planes[j];
                !(w(dot(p, [pj[0], pj[1], pj[2]])) + w(pj[3]) > 0.0)
            });
            if !inside {
                continue;
            }
            let rel = sub(p, self.position);
            let n1 = planes[1];
            let d = dot(rel, [n1[0], n1[1], n1[2]]);
            if best > d && d > 0.0 {
                best = d;
                found = Some(rel);
            }
        }
        (best, found)
    }

    /// virtual method's segment through pixel (`x`, `y`) (y up), which it hands the scene's
    /// ray test. Perspective: `position + near·dir` to `position + far·dir`
    /// along virtual method's ray. Orthographic (field of view 0 or less): none outside the viewport
    /// else the pixel's centre `ortho (p + 0.5) / height` on each axis at depth `-near` and
    /// `-near - far`, in world space as they are (no turn), plus the position.
    pub fn pick_segment(&self, x: i32, y: i32, gl: [i32; 4], snap: bool) -> Option<(V3, V3)> {
        if self.fov > 0.0 {
            let dir = crate::pick::ray_direction(self.fov, self.orientation, snap, self.effective_viewport(gl), x, y);
            let far = add(self.position, scale(self.far, dir));
            let near = add(self.position, scale(self.near, dir));
            return Some((near, far));
        }
        let [vx, vy, vw, vh] = self.effective_viewport(gl);
        let (ix, iy) = (x.wrapping_sub(vx), y.wrapping_sub(vy));
        if ix < 0 || iy < 0 || vw <= ix || vh <= iy {
            return None;
        }
        let px = r(w(self.ortho) * ((f64::from(ix) + 0.5) / f64::from(vh)));
        let py = r(w(self.ortho) * ((f64::from(iy) + 0.5) / f64::from(vh)));
        let depth = r(-w(self.near));
        let deep = r(w(depth) - w(self.far));
        let far = add(self.position, [px, py, deep]);
        let near = add(self.position, [px, py, depth]);
        Some((near, far))
    }
}

/// The camera object's Gob is 4 bytes in (the CAurCamera interface's dispatch table is at +0, the Gob's
/// at +4): the camera's own fields above are offsets from the camera, a Gob field +k is at +4+k.
pub const GOB_IN_CAMERA: u32 = 4;

pub trait CameraGob {
    fn gob_draw(&mut self, gob: u32, flag: u8);
    fn set_scene(&mut self, gob: u32, scene: u32);
    fn gob_camera_update(&mut self, gob: u32, a: u32) -> u32;
    fn gob_attach(&mut self, gob: u32, a: u32, b: u32, c: u32) -> u32;
    fn gob_attach_part(&mut self, gob: u32, a: u32, b: u32, c: u32) -> u32;
    fn gob_set_behaviour(&mut self, gob: u32, behaviour: u32) -> u32;
    fn gob_67(&mut self, gob: u32, a: u32) -> u32;
    /// Gob::virtual method (the Gob's hit check: the segment's ends by value, the record
    /// and a last argument the camera passes as 0).
    fn gob_hit_check(&mut self, gob: u32, a: V3, b: V3, info: u32, last: u32) -> u32;
    /// allocator of 0x70 bytes, and CAurBehaviorCameraFollow's constructor
    /// on it when it is not 0.
    fn new_block(&mut self, size: u32) -> u32;
    fn follow_construct(&mut self, at: u32, owner: u32, target: u32) -> u32;
    /// The camera's dispatch table.
    fn camera_set_behaviour(&mut self, camera: u32, behaviour: u32);
    /// The camera's behaviour, its dispatch table (whether it is a follow behaviour), and
    /// a float field of it.
    fn behaviour(&self, camera: u32) -> u32;
    fn behaviour_follows(&mut self, behaviour: u32) -> u32;
    fn behaviour_float(&self, behaviour: u32, offset: u32) -> f32;
}

/// virtual method: the camera's Gob (`this + 4`), 0 for a null camera.
pub fn camera_gob(this: u32) -> u32 {
    if this == 0 { 0 } else { this.wrapping_add(GOB_IN_CAMERA) }
}

pub fn draw_camera_gob(host: &mut impl CameraGob, gob: u32, flag: u8, current_camera: u32) {
    if current_camera != gob.wrapping_sub(GOB_IN_CAMERA) && current_camera != 0 {
        host.gob_draw(gob, flag);
    }
}

pub fn camera_set_scene(host: &mut impl CameraGob, this: u32, scene: u32) -> u32 {
    host.set_scene(this.wrapping_add(GOB_IN_CAMERA), scene);
    1
}

pub fn camera_follow(host: &mut impl CameraGob, this: u32, target: u32) {
    if target == 0 {
        host.camera_set_behaviour(this, 0);
        return;
    }
    let at = host.new_block(0x70);
    let behaviour = if at == 0 { 0 } else { host.follow_construct(at, camera_gob(this), target) };
    host.camera_set_behaviour(this, behaviour);
}

/// The follow behaviour's field virtual method, 27 and 28 read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowField {
    Yaw,
    Pitch,
    Distance,
}

impl FollowField {
    pub fn offset(self) -> u32 {
        match self {
            FollowField::Yaw => 0x3c,
            FollowField::Pitch => 0x44,
            FollowField::Distance => 0x30,
        }
    }
}

/// virtual methods (return value): the field of the camera's behaviour when it has one
/// and its dispatch table answers non-zero (it is a follow behaviour), else 0.
pub fn camera_follow_value(host: &mut impl CameraGob, this: u32, field: FollowField) -> f32 {
    let behaviour = host.behaviour(this);
    if behaviour != 0 && host.behaviour_follows(behaviour) != 0 {
        return host.behaviour_float(behaviour, field.offset());
    }
    0.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Forward {
    V25(u32),
    V30(u32, u32, u32),
    V31(u32, u32, u32),
    V32(u32),
    V33(u32),
    V36(V3, V3, u32),
}

pub fn camera_forward(host: &mut impl CameraGob, this: u32, call: Forward) -> u32 {
    let gob = this.wrapping_add(GOB_IN_CAMERA);
    match call {
        Forward::V25(a) => host.gob_camera_update(gob, a),
        Forward::V30(a, b, c) => host.gob_attach(gob, a, b, c),
        Forward::V31(a, b, c) => host.gob_attach_part(gob, a, b, c),
        Forward::V32(a) => host.gob_set_behaviour(gob, a),
        Forward::V33(a) => host.gob_67(gob, a),
        Forward::V36(a, b, info) => host.gob_hit_check(gob, a, b, info, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructors_defaults() {
        let c = AurCamera::new();
        assert_eq!((c.fov, c.near, c.far, c.ortho, c.viewport, c.planes.len()), (45.0, 0.1, 100.0, 1.0, [0; 4], 6));
    }

    #[test]
    fn a_point_ahead_lands_mid_screen() {
        let mut c = AurCamera::new();
        c.set_viewport(0, 0, 800, 600);
        // The camera looks down its -Z: a point straight ahead is the viewport's middle.
        let s = c.world_to_screen([0.0, 0.0, -5.0], false, [0; 4], true);
        assert_eq!(s, [400.0, 300.0, 0.0]);
        let n = c.world_to_screen([0.0, 0.0, -5.0], true, [0; 4], true);
        assert_eq!(n, [0.5, 0.5, 0.0]);
        // The top edge: tan(22.5) up at distance 1 is the viewport's top (y up).
        let top = (22.5f32.to_radians()).tan();
        let s = c.world_to_screen([0.0, top, -1.0], false, [0; 4], true);
        assert!((s[1] - 600.0).abs() < 1e-3, "{s:?}");
        // No field of view: nothing.
        c.set_fov(0.0);
        assert_eq!(c.world_to_screen([1.0, 2.0, -3.0], false, [0; 4], true), [0.0; 3]);
    }

    #[test]
    fn the_viewport_size_is_at_least_one() {
        let mut c = AurCamera::new();
        c.set_viewport(5, 6, 0, -3);
        assert_eq!(c.viewport, [5, 6, 1, 1]);
    }

    #[test]
    fn the_tween_runs_and_ends() {
        let mut c = AurCamera::new();
        c.start_fov_tween(55.0, 2.0, 0);
        c.step_fov(1.0);
        assert_eq!(c.fov, 50.0);
        c.step_fov(1.0);
        assert_eq!(c.fov, 55.0);
        c.step_fov(0.5);
        assert_eq!((c.fov, c.tween), (55.0, None));
        // A second tween while one runs starts from 45.
        c.start_fov_tween(60.0, 1.0, 1);
        c.start_fov_tween(30.0, 1.0, 1);
        assert_eq!(c.tween.unwrap().from, 45.0);
    }

    #[test]
    fn the_orthographic_pick_is_unturned() {
        let mut c = AurCamera::new();
        c.set_fov(0.0);
        c.set_viewport(0, 0, 2, 2);
        c.position = [10.0, 20.0, 30.0];
        let (near, far) = c.pick_segment(0, 1, [0; 4], true).unwrap();
        assert_eq!((near[0], near[1], far[0], far[1]), (10.25, 20.75, 10.25, 20.75));
        assert!((near[2] - 29.9).abs() < 1e-4 && (far[2] + 70.1).abs() < 1e-4, "{near:?} {far:?}");
        assert_eq!(c.pick_segment(2, 0, [0; 4], true), None);
    }
}
