//! The x87 runs at 53 bits: each expression is a double, each store a float (`w` widens, `r`
//! stores). The CRT's tan, acos and sin are the platform's.

// The negated compares are the game's: a NaN takes the branch the x87 flags send it down; the
// multiplications by -1 keep a NaN's sign as the game's `fmul -1.0` does.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply)]

use crate::aur_camera::AurCamera;
use crate::aur_math::{Q4, V3, add, cross, dot, rotate, scale, segment_plane, sub, triangle_normal};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// GL_PROJECTION and GL_MODELVIEW.
pub const GL_PROJECTION: u32 = 0x1701;
pub const GL_MODELVIEW: u32 = 0x1700;
pub const GL_FRONT_AND_BACK: u32 = 0x408;
pub const GL_LINE: u32 = 0x1b01;
pub const GL_FILL: u32 = 0x1b02;
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
const RAD_TO_DEG: f64 = 57.295_776_367_187_5;
/// The float 0.01 as a double: the orthographic half height per pixel of height.
const ORTHO_PER_PIXEL: f64 = 0.009_999_999_776_482_582;
const SMALLEST_ANGLE: f64 = 1e-7;

/// One OpenGL call of the draw, with its arguments as the engine passes them.
#[derive(Clone, Debug, PartialEq)]
pub enum Gl {
    /// glPolygonMode(face, mode).
    PolygonMode(u32, u32),
    /// glMatrixMode(mode).
    MatrixMode(u32),
    PushMatrix,
    PopMatrix,
    /// glGetIntegerv(GL_VIEWPORT, ...).
    GetViewport,
    /// glViewport(x, y, width, height).
    Viewport([i32; 4]),
    LoadIdentity,
    /// glOrtho(left, right, bottom, top, near, far).
    Ortho([f64; 6]),
    /// gluPerspective(fov, aspect, near, far).
    Perspective([f64; 4]),
    /// glMultMatrixf.
    MultMatrix([f32; 16]),
    /// glTranslatef(x, y, z).
    Translate([f32; 3]),
    /// glRotatef(angle, x, y, z).
    Rotate([f32; 4]),
    /// The scene's draw, with this camera current.
    DrawScene,
}

pub fn quaternion_matrix(t: V3, q: Q4) -> [f32; 16] {
    crate::aur_math::quaternion_matrix(t, q)
}

pub fn quaternion_axis(q: Q4) -> V3 {
    let half = r(w(q[0]).acos());
    let angle = r(w(half) + w(half));
    let size = if angle < 0.0 { r(-w(angle)) } else { angle };
    if w(size) < SMALLEST_ANGLE {
        return [1.0, 0.0, 0.0];
    }
    let half = r(w(q[0]).acos());
    let angle = r(w(half) + w(half));
    let inverse = r(1.0 / (w(angle) / 2.0).sin());
    scale(inverse, [q[1], q[2], q[3]])
}

pub fn view_load(position: V3, orientation: Q4, matrix: bool, calls: &mut Vec<Gl>) {
    calls.push(Gl::MatrixMode(GL_MODELVIEW));
    calls.push(Gl::LoadIdentity);
    calls.push(Gl::MatrixMode(GL_MODELVIEW));
    if matrix {
        let q = [r(w(orientation[0]) * -1.0), orientation[1], orientation[2], orientation[3]];
        calls.push(Gl::MultMatrix(quaternion_matrix([0.0; 3], q)));
    } else {
        let axis = quaternion_axis(orientation);
        let half = r(w(orientation[0]).acos());
        let angle = r(w(half) + w(half));
        calls.push(Gl::Rotate([r(-w(angle) * RAD_TO_DEG), axis[0], axis[1], axis[2]]));
    }
    calls.push(Gl::Translate(position.map(|c| r(-w(c)))));
}

/// The globals the draw reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawGlobals {
    /// : the wireframe switch (glPolygonMode's line mode when set).
    pub wireframe: u32,
    pub screen: [i32; 2],
    /// : the view loaded as a matrix (1 in the image) or as a rotation.
    pub view_matrix: u32,
    pub view_override: Option<(V3, Q4)>,
    pub plane_index: usize,
    /// : a w of exactly ±1 skips the planes' turn.
    pub snap: bool,
}

/// What the draw did besides its GL calls.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    /// No scene: nothing at all.
    NoScene,
    /// The camera's viewport is off the screen: the scene's counter goes up by one and the
    /// draw stops there (the matrices pushed are not popped).
    OffScreen,
    /// The scene was drawn; the plane the globals got (normal, distance) when the index is one
    /// of the camera's planes.
    Drawn(Option<([f32; 3], f32)>),
}

impl AurCamera {
    pub fn draw(&mut self, has_scene: bool, gl_viewport: [i32; 4], g: &DrawGlobals, calls: &mut Vec<Gl>) -> Drawn {
        if !has_scene {
            return Drawn::NoScene;
        }
        calls.push(Gl::PolygonMode(GL_FRONT_AND_BACK, if g.wireframe != 0 { GL_LINE } else { GL_FILL }));
        calls.push(Gl::MatrixMode(GL_MODELVIEW));
        calls.push(Gl::PushMatrix);
        calls.push(Gl::MatrixMode(GL_PROJECTION));
        calls.push(Gl::PushMatrix);
        calls.push(Gl::GetViewport);
        let [x, y, width, height] = self.viewport;
        let own = width != 0 || height != 0;
        let aspect = if own {
            let off = x >= g.screen[0] || x.wrapping_add(width) < 0 || y >= g.screen[1] || y.wrapping_add(height) < 0;
            if off {
                return Drawn::OffScreen;
            }
            calls.push(Gl::Viewport(self.viewport));
            self.ortho = r(f64::from(height) * ORTHO_PER_PIXEL);
            r(f64::from(width) / f64::from(height))
        } else {
            self.ortho = r(f64::from(gl_viewport[3]) * ORTHO_PER_PIXEL);
            r(f64::from(gl_viewport[2]) / f64::from(gl_viewport[3]))
        };
        calls.push(Gl::MatrixMode(GL_PROJECTION));
        calls.push(Gl::LoadIdentity);
        if self.planes.len() < 6 {
            self.planes.resize(6, [0.0; 4]);
        }
        self.planes[0] = [0.0, 0.0, 1.0, self.near];
        self.planes[1] = [0.0, 0.0, -1.0, r(-w(self.far))];
        if self.fov > 0.0 {
            calls.push(Gl::Perspective([w(self.fov), w(aspect), w(self.near), w(self.far)]));
            let t = || r(w(r(w(r(w(self.fov) / 2.0)) * DEG_TO_RAD)).tan());
            let left = r(-w(t()) * w(aspect));
            let right = r(w(t()) * w(aspect));
            let bottom = r(-w(t()));
            let top = t();
            let o = [0.0; 3];
            let side = |a: V3, b: V3| {
                let n = triangle_normal(o, a, b);
                [n[0], n[1], n[2], 0.0]
            };
            self.planes[2] = side([left, top, -1.0], [left, bottom, -1.0]);
            self.planes[3] = side([right, bottom, -1.0], [right, top, -1.0]);
            self.planes[4] = side([right, top, -1.0], [left, top, -1.0]);
            self.planes[5] = side([left, bottom, -1.0], [right, bottom, -1.0]);
        } else {
            let wide = w(aspect) * w(self.ortho);
            calls.push(Gl::Ortho([0.0, wide, 0.0, w(self.ortho), w(self.near), w(self.far)]));
            self.planes[2] = [-1.0, 0.0, 0.0, 0.0];
            self.planes[3] = [1.0, 0.0, 0.0, r(w(r(-w(self.ortho))) * w(aspect))];
            self.planes[4] = [0.0, -1.0, 0.0, 0.0];
            self.planes[5] = [0.0, 1.0, 0.0, r(-w(self.ortho))];
        }
        match g.view_override {
            Some((p, q)) => view_load(p, q, g.view_matrix != 0, calls),
            None => view_load(self.position, self.orientation, g.view_matrix != 0, calls),
        }
        for k in 0..6 {
            let p = self.planes[k];
            let n = rotate(self.orientation, [p[0], p[1], p[2]], g.snap);
            let d = r(-w(dot(n, self.position)) + w(p[3]));
            self.planes[k] = [n[0], n[1], n[2], d];
        }
        let chosen = self.planes.get(g.plane_index).map(|p| ([p[0], p[1], p[2]], p[3]));
        self.field_228 = 1;
        calls.push(Gl::MatrixMode(GL_MODELVIEW));
        calls.push(Gl::DrawScene);
        calls.push(Gl::MatrixMode(GL_PROJECTION));
        calls.push(Gl::PopMatrix);
        calls.push(Gl::MatrixMode(GL_MODELVIEW));
        calls.push(Gl::PopMatrix);
        if own {
            calls.push(Gl::Viewport(gl_viewport));
        }
        Drawn::Drawn(chosen)
    }

    pub fn ground_corner_point(&self, a: V3, b: V3, plane: [f32; 4]) -> Option<V3> {
        const NEIGHBOUR: [usize; 4] = [4, 5, 3, 2];
        let pl = |i: usize| self.planes.get(i).copied().unwrap_or([0.0; 4]);
        let mut corners = [[0.0f32; 3]; 4];
        let mut best = 0.0f32;
        let mut index = 0;
        for i in 0..4 {
            let n = pl(NEIGHBOUR[i]);
            let s = pl(i + 2);
            let edge = cross([s[0], s[1], s[2]], [n[0], n[1], n[2]]);
            let along = add(self.position, edge);
            corners[i] = segment_plane([0.0, 0.0, 1.0], 0.0, self.position, along);
            let v = r(w(dot(corners[i], [plane[0], plane[1], plane[2]])) + w(plane[3]));
            if best < v {
                best = v;
                index = i;
            }
        }
        if best == 0.0 {
            return None;
        }
        let back = sub(self.position, corners[index]);
        let d = sub(b, a);
        let n = tsl_world::object::normalize(cross(back, d));
        let distance = r(-w(dot(n, a)));
        let p1 = pl(1);
        let ahead = add(self.position, [p1[0], p1[1], p1[2]]);
        Some(segment_plane(n, distance, self.position, ahead))
    }
}

/// What the projection the draw loads is, as a matrix (column-major), for the renderer:
/// gluPerspective's or glOrtho's, from the same arguments.
pub fn projection_matrix(call: &Gl) -> Option<[f64; 16]> {
    match *call {
        Gl::Perspective([fov, aspect, near, far]) => {
            let f = 1.0 / (fov.to_radians() / 2.0).tan();
            let mut m = [0.0; 16];
            m[0] = f / aspect;
            m[5] = f;
            m[10] = (far + near) / (near - far);
            m[11] = -1.0;
            m[14] = 2.0 * far * near / (near - far);
            Some(m)
        }
        Gl::Ortho([l, rt, b, t, n, f]) => {
            let mut m = [0.0; 16];
            m[0] = 2.0 / (rt - l);
            m[5] = 2.0 / (t - b);
            m[10] = -2.0 / (f - n);
            m[12] = -(rt + l) / (rt - l);
            m[13] = -(t + b) / (t - b);
            m[14] = -(f + n) / (f - n);
            m[15] = 1.0;
            Some(m)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> AurCamera {
        let mut c = AurCamera::new();
        c.position = [1.0, 2.0, 3.0];
        c
    }

    fn globals() -> DrawGlobals {
        DrawGlobals { screen: [800, 600], view_matrix: 1, snap: true, ..DrawGlobals::default() }
    }

    #[test]
    fn the_draw_calls_in_order() {
        let mut c = camera();
        let mut calls = Vec::new();
        let drawn = c.draw(true, [0, 0, 800, 600], &globals(), &mut calls);
        assert!(matches!(drawn, Drawn::Drawn(Some(_))));
        let kinds: Vec<&str> = calls
            .iter()
            .map(|c| match c {
                Gl::PolygonMode(..) => "mode",
                Gl::MatrixMode(GL_PROJECTION) => "P",
                Gl::MatrixMode(_) => "M",
                Gl::PushMatrix => "push",
                Gl::PopMatrix => "pop",
                Gl::GetViewport => "get",
                Gl::Viewport(_) => "viewport",
                Gl::LoadIdentity => "identity",
                Gl::Ortho(_) => "ortho",
                Gl::Perspective(_) => "perspective",
                Gl::MultMatrix(_) => "mult",
                Gl::Translate(_) => "translate",
                Gl::Rotate(_) => "rotate",
                Gl::DrawScene => "scene",
            })
            .collect();
        assert_eq!(
            kinds,
            ["mode", "M", "push", "P", "push", "get", "P", "identity", "perspective", "M", "identity", "M", "mult", "translate", "M", "scene", "P", "pop", "M", "pop"]
        );
        assert_eq!(calls[0], Gl::PolygonMode(0x408, 0x1b02));
        assert_eq!(c.field_228, 1);
        // 600 pixels high: the orthographic half height is 6.
        assert_eq!(c.ortho, 6.0);
        // Its own viewport is set and GL's put back; one off the screen stops after the ask.
        let mut c = camera();
        c.set_viewport(10, 20, 300, 200);
        let mut calls = Vec::new();
        c.draw(true, [0, 0, 800, 600], &globals(), &mut calls);
        assert_eq!(calls[6], Gl::Viewport([10, 20, 300, 200]));
        assert_eq!(calls.last(), Some(&Gl::Viewport([0, 0, 800, 600])));
        c.set_viewport(800, 0, 10, 10);
        let mut calls = Vec::new();
        assert_eq!(c.draw(true, [0, 0, 800, 600], &globals(), &mut calls), Drawn::OffScreen);
        assert_eq!(calls.len(), 6);
        assert_eq!(camera().draw(false, [0; 4], &globals(), &mut Vec::new()), Drawn::NoScene);
    }

    /// An unturned camera at the origin looking down -Z: the near plane keeps z <= -near, the
    /// far plane z >= -far, and the side planes face out (a point straight ahead is inside every
    /// plane: n · p + d <= 0).
    #[test]
    fn the_planes_of_an_unturned_camera() {
        let mut c = AurCamera::new();
        let mut calls = Vec::new();
        c.draw(true, [0, 0, 800, 600], &globals(), &mut calls);
        assert_eq!(c.planes[0], [0.0, 0.0, 1.0, 0.1]);
        assert_eq!(c.planes[1], [0.0, 0.0, -1.0, -100.0]);
        for p in &c.planes {
            let ahead = p[0] * 0.0 + p[1] * 0.0 + p[2] * -10.0 + p[3];
            assert!(ahead <= 0.0, "{p:?}");
        }
        // Left and right planes are mirror images, as are the top and bottom ones.
        assert_eq!(c.planes[2][0], -c.planes[3][0]);
        assert_eq!(c.planes[4][1], -c.planes[5][1]);
        assert!(c.planes[2][0] < 0.0 && c.planes[4][1] > 0.0);
        // The orthographic camera's planes: x from 0 to aspect × half height, y from 0 to it.
        let mut c = AurCamera::new();
        c.set_fov(0.0);
        let mut calls = Vec::new();
        c.draw(true, [0, 0, 800, 600], &globals(), &mut calls);
        // The width is the float aspect times the half height in doubles, not rounded: 8.0000002...
        let wide = f64::from((800.0f64 / 600.0) as f32) * 6.0;
        assert!(calls.contains(&Gl::Ortho([0.0, wide, 0.0, 6.0, 0.10000000149011612, 100.0])), "{calls:?}");
        assert_eq!(c.planes[3], [1.0, 0.0, 0.0, -8.0]);
        assert_eq!(c.planes[5], [0.0, 1.0, 0.0, -6.0]);
    }

    /// of the identity is the identity with the translation in the last column; a
    /// half turn about Z negates x and y.
    #[test]
    fn the_quaternion_matrix() {
        let m = quaternion_matrix([4.0, 5.0, 6.0], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(m, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 4.0, 5.0, 6.0, 1.0]);
        let m = quaternion_matrix([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!((m[0], m[5], m[10]), (-1.0, -1.0, 1.0));
    }

    /// : the identity's axis is (1, 0, 0); a quarter turn about Y has the axis Y.
    #[test]
    fn the_quaternion_axis() {
        assert_eq!(quaternion_axis([1.0, 0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        let h = std::f32::consts::FRAC_PI_4;
        let a = quaternion_axis([h.cos(), 0.0, h.sin(), 0.0]);
        assert!((a[1] - 1.0).abs() < 1e-6 && a[0] == 0.0 && a[2] == 0.0, "{a:?}");
        // The rotation path: one Rotate of -90 degrees about it.
        let mut calls = Vec::new();
        view_load([0.0; 3], [h.cos(), 0.0, h.sin(), 0.0], false, &mut calls);
        match calls[3] {
            Gl::Rotate([angle, ..]) => assert!((angle + 90.0).abs() < 1e-3, "{angle}"),
            ref other => panic!("{other:?}"),
        }
    }

    /// virtual method: a camera above the ground looking down at it has every corner edge reach the
    /// ground; a plane none of them is in front of answers nothing.
    #[test]
    fn the_ground_corner_point() {
        let mut c = AurCamera::new();
        c.position = [0.0, 0.0, 10.0];
        let mut calls = Vec::new();
        c.draw(true, [0, 0, 800, 600], &globals(), &mut calls);
        // Looking down -Z from z = 10: the plane x <= 100 has every corner behind it.
        assert_eq!(c.ground_corner_point([0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0, -100.0]), None);
        // x >= -100 (normal -x): every corner in front; the answer lies on the camera's axis.
        let p = c.ground_corner_point([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0, 100.0]).expect("a corner in front");
        assert!(p[0].abs() < 1e-4 && p[1].abs() < 1e-4, "{p:?}");
    }

    #[test]
    fn the_projection_matrix_of_a_perspective() {
        let m = projection_matrix(&Gl::Perspective([90.0, 2.0, 1.0, 3.0])).unwrap();
        assert!((m[5] - 1.0).abs() < 1e-12 && (m[0] - 0.5).abs() < 1e-12 && m[11] == -1.0);
        assert_eq!(projection_matrix(&Gl::PushMatrix), None);
    }
}
